use gh_workflow::*;

/// Self-hosted Linux runner used for trusted pushes, releases, and schedules.
///
/// The repository is public, so pull requests must never run on this runner:
/// fork code would execute on the homelab host.
pub const SELF_HOSTED_LINUX: &str = "self-hosted";

/// GitHub-hosted Linux runner used for pull requests.
pub const HOSTED_LINUX: &str = "ubuntu-latest";

/// `runs-on` expression for workflows triggered by both pull requests and
/// trusted pushes.
pub fn pull_request_safe_runner() -> &'static str {
    "${{ github.event_name == 'pull_request' && 'ubuntu-latest' || 'self-hosted' }}"
}

/// `runs-on` expression for the bounty workflow, which also handles
/// `pull_request_target`.
pub fn pull_request_target_safe_runner() -> &'static str {
    "${{ (github.event_name == 'pull_request' || github.event_name == 'pull_request_target') && 'ubuntu-latest' || 'self-hosted' }}"
}

/// `runs-on` expression for release matrix entries. Linux entries use the
/// homelab runner on trusted events; pull requests fall back to hosted Linux.
pub fn release_matrix_runner() -> &'static str {
    "${{ (github.event_name == 'pull_request' && matrix.self_hosted) && 'ubuntu-latest' || matrix.os }}"
}

/// Installs Node.js on the self-hosted runner image.
pub fn setup_node() -> Step<Use> {
    Step::new("Setup Node")
        .uses("actions", "setup-node", "v4")
        .add_with(("node-version", "20"))
}
