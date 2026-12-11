mod setup_protoc;

/// Token used for workflow operations that need write access.
///
/// `ACTIONS_TOKEN` is an optional fine-grained personal access token. When it
/// is absent, workflows fall back to the repository `GITHUB_TOKEN`.
pub const GITHUB_TOKEN: &str = "${{ secrets.ACTIONS_TOKEN || secrets.GITHUB_TOKEN }}";

pub use setup_protoc::setup_protoc;
