use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use forge_app::{HttpInfra, KVStore};
use forge_domain::{InputModality, Model, ModelId};
use forge_infra::CacacheStorage;
use reqwest::Url;
use serde::Deserialize;
use tracing::{debug, warn};

use crate::provider::utils::format_http_context;

/// Time that a provider shard is kept in memory before being fetched again.
const CACHE_TTL: Duration = Duration::from_secs(300);

/// Returns true when the URL points at a models.dev provider shard.
///
/// Models.dev shards use the experimental v2 API and expose a provider's
/// models under `/experimental/v2.0/providers/{provider}.json`.
pub(crate) fn is_models_dev_url(url: &Url) -> bool {
    url.host_str().is_some_and(|host| host == "models.dev")
        && url.path().starts_with("/experimental/v2.0/providers/")
        && url.path().ends_with(".json")
}

/// Applies the optional `filter` query parameter to a models.dev shard.
///
/// Some providers share a shard. Vertex, for example, exposes both Gemini and
/// Claude through `google-vertex`, while Forge keeps them as separate
/// providers. The filter keeps model IDs containing the value.
fn filter_models(models: Vec<Model>, url: &Url) -> Vec<Model> {
    let filter = url
        .query_pairs()
        .find(|(key, _)| key == "filter")
        .map(|(_, value)| value.into_owned());

    match filter {
        Some(filter) if !filter.is_empty() => models
            .into_iter()
            .filter(|model| model.id.as_str().contains(&filter))
            .collect(),
        _ => models,
    }
}

/// Repository for fetching model metadata directly from models.dev.
pub(crate) struct ModelsDevRepository<F> {
    infra: Arc<F>,
    cache: Mutex<BTreeMap<String, CachedModels>>,
    fallback: Arc<CacacheStorage>,
}

struct CachedModels {
    models: Vec<Model>,
    fetched_at: Instant,
}

impl<F> ModelsDevRepository<F> {
    /// Creates a new repository backed by the given infrastructure.
    ///
    /// # Arguments
    ///
    /// * `infra` - Infrastructure providing HTTP access.
    /// * `fallback` - Local cache used when models.dev cannot be reached.
    pub(crate) fn new(infra: Arc<F>, fallback: Arc<CacacheStorage>) -> Self {
        Self { infra, cache: Mutex::new(BTreeMap::new()), fallback }
    }
}

impl<F: HttpInfra> ModelsDevRepository<F> {
    /// Fetches the model list from a models.dev provider shard.
    ///
    /// Results are cached in memory for [`CACHE_TTL`] seconds. A successful
    /// fetch also updates an on-disk fallback used only when models.dev is
    /// unreachable, so a transient outage does not break model selection.
    ///
    /// # Arguments
    ///
    /// * `url` - The models.dev provider shard URL.
    ///
    /// # Errors
    ///
    /// Returns an error when the shard cannot be fetched or parsed.
    pub(crate) async fn models(&self, url: &Url) -> anyhow::Result<Vec<Model>> {
        let cache_key = url.to_string();

        if let Some(cached) = self
            .cache
            .lock()
            .expect("models.dev cache lock poisoned")
            .get(&cache_key)
            && cached.fetched_at.elapsed() < CACHE_TTL
        {
            return Ok(cached.models.clone());
        }

        match self.fetch(url).await {
            Ok(models) => {
                if let Err(error) = self.fallback.cache_set(&cache_key, &models).await {
                    warn!(%error, url = %url, "Failed to cache models.dev shard");
                }
                self.remember(cache_key, &models);
                Ok(models)
            }
            Err(error) => {
                // The shard is the source of truth, but a previously fetched
                // copy is better than breaking model selection entirely while
                // offline or during a models.dev outage.
                match self.fallback.cache_get::<_, Vec<Model>>(&cache_key).await {
                    Ok(Some(models)) => {
                        warn!(
                            %error,
                            url = %url,
                            "models.dev unavailable; using cached shard"
                        );
                        self.remember(cache_key, &models);
                        Ok(models)
                    }
                    _ => Err(error),
                }
            }
        }
    }

    async fn fetch(&self, url: &Url) -> anyhow::Result<Vec<Model>> {
        debug!(url = %url, "Fetching models from models.dev");

        let response = self
            .infra
            .http_get(url, None)
            .await
            .with_context(|| format_http_context(None, "GET", url))
            .with_context(|| "Failed to fetch models from models.dev")?;

        let status = response.status();
        let context = format_http_context(Some(status), "GET", url);
        let body = response
            .text()
            .await
            .with_context(|| context.clone())
            .with_context(|| "Failed to read models.dev response")?;

        if !status.is_success() {
            anyhow::bail!(context);
        }

        let catalog: Catalog = serde_json::from_str(&body)
            .with_context(|| context)
            .with_context(|| "Failed to parse models.dev response")?;
        Ok(filter_models(catalog.into_models(), url))
    }

    fn remember(&self, cache_key: String, models: &[Model]) {
        self.cache
            .lock()
            .expect("models.dev cache lock poisoned")
            .insert(
                cache_key,
                CachedModels { models: models.to_vec(), fetched_at: Instant::now() },
            );
    }
}

#[derive(Debug, Deserialize)]
struct Catalog {
    #[serde(default)]
    models: BTreeMap<String, CatalogModel>,
}

#[derive(Debug, Deserialize)]
struct CatalogModel {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    modalities: Option<Modalities>,
    #[serde(default)]
    capabilities: Option<Capabilities>,
    #[serde(default)]
    limit: Option<Limit>,
}

#[derive(Debug, Deserialize)]
struct Modalities {
    #[serde(default)]
    input: Option<Vec<String>>,
    #[serde(default)]
    output: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct Capabilities {
    #[serde(default)]
    tools: Option<Tools>,
    #[serde(default)]
    reasoning: Option<Reasoning>,
}

#[derive(Debug, Deserialize)]
struct Tools {
    #[serde(default)]
    supported: bool,
}

#[derive(Debug, Deserialize)]
struct Reasoning {
    #[serde(default)]
    supported: bool,
}

#[derive(Debug, Deserialize)]
struct Limit {
    #[serde(default)]
    context: Option<u64>,
}

impl Catalog {
    fn into_models(self) -> Vec<Model> {
        self.models
            .into_iter()
            .filter_map(|(fallback_id, model)| model.into_model(fallback_id))
            .collect()
    }
}

impl CatalogModel {
    fn into_model(self, fallback_id: String) -> Option<Model> {
        let CatalogModel { id, name, description, kind, modalities, capabilities, limit } = self;

        // Only chat models can be used by the Forge orchestrator. Realtime,
        // image, speech, transcription, embedding, and video models are not
        // compatible with the text/tool-call pipeline.
        if kind.as_deref() != Some("chat") {
            return None;
        }

        // Only text output is supported. Audio models such as gpt-audio also
        // expose text output but their primary output is audio.
        if let Some(outputs) = modalities.as_ref().and_then(|m| m.output.as_ref())
            && outputs.iter().any(|modality| modality != "text")
        {
            return None;
        }

        let context_length = limit.and_then(|limit| limit.context);
        if context_length == Some(0) {
            return None;
        }

        let mut input_modalities = vec![InputModality::Text];
        if modalities
            .as_ref()
            .and_then(|m| m.input.as_ref())
            .is_some_and(|inputs| inputs.iter().any(|modality| modality.starts_with("image")))
        {
            input_modalities.push(InputModality::Image);
        }

        let tools_supported = capabilities
            .as_ref()
            .and_then(|capabilities| capabilities.tools.as_ref())
            .map(|tools| tools.supported);
        let supports_reasoning = capabilities
            .as_ref()
            .and_then(|capabilities| capabilities.reasoning.as_ref())
            .map(|reasoning| reasoning.supported);

        Some(Model {
            id: ModelId::new(id.unwrap_or(fallback_id)),
            name,
            description,
            context_length,
            tools_supported,
            // models.dev does not expose parallel tool-call support. Forge
            // uses this flag to decide whether the agent may emit parallel
            // calls, so mirror tool support instead of disabling it for every
            // models.dev-backed provider.
            supports_parallel_tool_calls: tools_supported,
            supports_reasoning,
            input_modalities,
        })
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn fixture() -> Catalog {
        serde_json::from_str(
            r#"
            {
              "models": {
                "gpt-6.2-sol": {
                  "id": "gpt-6.2-sol",
                  "name": "GPT-6.2 Sol",
                  "description": "Frontier coding model",
                  "type": "chat",
                  "modalities": {
                    "input": ["text", "image/png", "application/pdf"],
                    "output": ["text"]
                  },
                  "capabilities": {
                    "tools": { "supported": true },
                    "reasoning": { "supported": true }
                  },
                  "limit": { "context": 1050000 }
                },
                "gpt-image-2": {
                  "id": "gpt-image-2",
                  "type": "image",
                  "limit": { "context": 0 }
                },
                "gpt-audio": {
                  "id": "gpt-audio",
                  "type": "chat",
                  "modalities": {
                    "input": ["text", "audio/wav"],
                    "output": ["text", "audio/wav"]
                  },
                  "limit": { "context": 128000 }
                },
                "moderation": {
                  "id": "moderation",
                  "type": "chat",
                  "modalities": {
                    "input": ["text"],
                    "output": ["text"]
                  },
                  "limit": { "context": 0 }
                }
              }
            }
            "#,
        )
        .unwrap()
    }

    #[test]
    fn test_converts_models_dev_catalog() {
        let fixture = fixture();

        let actual = fixture.into_models();

        let expected = vec![
            Model::new("gpt-6.2-sol")
                .name("GPT-6.2 Sol".to_string())
                .description("Frontier coding model".to_string())
                .context_length(1050000)
                .tools_supported(true)
                .supports_parallel_tool_calls(true)
                .supports_reasoning(true)
                .input_modalities(vec![InputModality::Text, InputModality::Image]),
        ];
        assert_eq!(actual, expected);
    }

    #[test]
    fn test_filter_models() {
        let fixture = vec![Model::new("gemini-4-neon"), Model::new("claude-opus-5-5")];
        let url = Url::parse(
            "https://models.dev/experimental/v2.0/providers/google-vertex.json?filter=claude-",
        )
        .unwrap();

        let actual = filter_models(fixture, &url);

        let expected = vec![Model::new("claude-opus-5-5")];
        assert_eq!(actual, expected);
    }

    #[test]
    fn test_is_models_dev_url() {
        let actual = is_models_dev_url(
            &Url::parse("https://models.dev/experimental/v2.0/providers/openai-codex.json")
                .unwrap(),
        );
        assert!(actual);

        let actual = is_models_dev_url(&Url::parse("https://api.openai.com/v1/models").unwrap());
        assert!(!actual);
    }
}
