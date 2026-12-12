use gh_workflow::*;

/// Creates a step to setup the Protobuf compiler.
///
/// This step is reusable across all CI workflows that need protobuf
/// compilation. The action is a drop-in replacement for the deprecated
/// `arduino/setup-protoc@v3` runtime and runs on Node.js 24.
pub fn setup_protoc() -> Step<Use> {
    Step::new("Setup Protobuf Compiler")
        .uses("eifinger", "setup-protoc", "v1.0.0")
        .add_with(("version", "28.3"))
        .add_with(("repo-token", "${{ secrets.GITHUB_TOKEN }}"))
}
