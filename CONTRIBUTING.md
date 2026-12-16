# Contributing

Follow the [README](README.md) for installation and the [usage guide](USAGE.md) for Modal configuration. The Rust executable implements the MagicMtn `SandboxBackend` interface using the official Modal Python SDK and `InferenceBackend` using OpenAI-compatible HTTPS endpoints. `InferenceDeploymentBackend` creates, inspects, and permanently deletes provider-owned endpoints. The adapter source is embedded in the executable.

## Development setup

Install [Bazelisk](https://github.com/bazelbuild/bazelisk#installation) and run:

```sh
bazel build //:provider //:bridge
bazel test //...
```

Bazel and Cargo use the published [MagicMtn SDK](https://crates.io/crates/magicmtn-sdk) and [provider framework](https://crates.io/crates/magicmtn-provider-framework). Bazel installs Python 3.13 and the hashed dependencies in `requirements.lock`. After changing Rust dependencies, update `Cargo.lock`, run `CARGO_BAZEL_REPIN=1 bazel build //:provider`, and commit both `Cargo.lock` and `Cargo.Bazel.lock`.

For local Cargo and Python checks, use Rust with edition 2024 support and Python 3.13.

```sh
python3.13 -m venv .venv
.venv/bin/python -m pip install --require-hashes -r requirements.lock
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo check --locked --lib --no-default-features
.venv/bin/python -m unittest discover -s tests
```

Bridge unit tests use fake Modal objects and mocked inference HTTP transport. Rust tests check chat schemas, tool calls, and executable discovery and dispatch. The SDK import test uses the pinned real SDK. All automated tests run without a Modal account. Use an independent Modal app for live verification. Prepare an image, launch a sandbox, run a command, rotate to a second token for the same app, run another command, and terminate the sandbox. Confirm cleanup in Modal.

## Build and install from source

Install Rust with edition 2024 support, Python 3, and `uv==0.13.10`. Packaging builds the private Python runtime and installs the hash-locked dependencies into it.

```sh
./package.sh
magic provider install --file PATH_TO_PACKAGE
```

Replace `PATH_TO_PACKAGE` with the path printed by `package.sh`. Start the local server, then configure the token with `magic provider configure modal --secret-file ./modal-credentials.json`. Follow the [setup guide](USAGE.md#prepare-images-with-magicmtn) for image preparation.

## Rust host integration

For Rust library embedding, use the crate with `default-features = false`. Construct `ModalProvider::new("/absolute/path/to/.venv/bin/python")` with the interpreter path and call `with_credential` with your token pair as `magicmtn_sdk::plugin::CredentialValues`. Set the app and image mapping in the host process before starting it. To create a sandbox, pass `image:<digest-pinned OCI reference>|<session UUID>` with the lifetime in seconds and an explicit egress policy to `SandboxBackend::create_with_ttl` and keep the returned `ProviderSandbox` for subsequent commands and termination.

The following example uses credentials supplied by the host broker. It creates a managed endpoint and sends a chat request. Save the connection settings and deployment reference in your host so you can manage and delete the endpoint.

```rust
use magicmtn_provider_modal::ModalProvider;
use magicmtn_sdk::{
    InferenceBackend, InferenceDeploymentBackend, InferenceDeploymentSpec,
    InferenceRequest, InferenceResponse, inference::ModelConfiguration, InferenceDeploymentState,
};
use magicmtn_sdk::plugin::CredentialValues;
use magicmtn_sdk::provider_setup::ProviderSetup;
use serde_json::json;

pub async fn chat(credentials: CredentialValues) -> anyhow::Result<InferenceResponse> {
    let provider = ModalProvider::new("/absolute/path/to/.venv/bin/python")
        .with_state_directory("/absolute/path/to/private/modal-state")
        .with_credential(credentials);
    let _connection = provider.configure(&std::collections::BTreeMap::new()).await?;
    // Persist the account connection settings for subsequent provider processes.
    let deployment = InferenceDeploymentBackend::create(&provider, &InferenceDeploymentSpec {
        name: "example-chat".into(),
        model: "moonshotai/Kimi-K3".into(),
        configuration: json!({}),
    }).await?;
    // Persist this resource reference for inspection and deletion.
    let resource = deployment.resource;
    tokio::time::timeout(std::time::Duration::from_secs(300), async {
        loop {
            let status = InferenceDeploymentBackend::status(&provider, &resource).await?;
            match status.state {
                InferenceDeploymentState::Ready => return Ok::<_, anyhow::Error>(()),
                InferenceDeploymentState::Failed | InferenceDeploymentState::Deleted => {
                    anyhow::bail!("Modal endpoint failed or was deleted");
                }
                _ => tokio::time::sleep(std::time::Duration::from_secs(2)).await,
            }
        }
    }).await??;
    provider.infer(&InferenceRequest {
        model: ModelConfiguration {
            model: deployment.inference_model,
            provider: Some("modal".into()),
            version: None,
            parameters: json!({"max_tokens": 512}),
        },
        task: "chat".into(),
        input: json!({"messages": [{"role": "user", "content": "Hello!"}]}),
    }).await
}
```

## Update Python dependencies

After editing `requirements.txt`, regenerate the lock with [uv](https://docs.astral.sh/uv/getting-started/installation/) and rerun the checks.

```sh
uv pip compile --universal --generate-hashes --python-version 3.13 requirements.txt -o requirements.lock
bazel test //...
```

## Provider behavior

Explicit provider setup creates or selects an app and returns its name and immutable ID. Read-only verification and workload operations look up the saved app without creating a replacement. The host passes the token in the selected credentialed startup exchange. Rust passes it to the Python adapter over stdin. On startup the provider can advertise its capabilities without credentials.

The adapter resolves each OCI digest to a prepared Modal image ID. It runs the lifetime process and commands as the `sandbox` user and probes the workspace and sandbox agent before returning a new sandbox. The returned metadata records the image, execution user, and VM runtime. Subsequent commands verify these values and the provider's ownership tags before executing. Termination checks ownership and can clean up older provider-owned sandboxes.

The adapter does not replay uncertain remote operations. If a create times out, inspect Modal for `magicmtn-session-<session UUID>` before making another request. The sandbox's wall-clock TTL continues while commands run.

## Managed endpoint verification

Use a private persistent directory and an independent Modal app for live checks. Configure account access and confirm that setup creates no endpoint or Proxy Token. Create a shared inference deployment with an explicit model, repeat creation to confirm endpoint and credential reuse, invoke a small chat request, request deletion, and poll until the remote lifecycle confirms teardown. Revoke the generated test Proxy Token after validation. Endpoint and Proxy Token creation receipts must be durable before remote mutation; a timed-out create must be reconciled by name rather than replayed.

The endpoint adapter uses the pinned SDK's endpoint and Proxy Token protobuf APIs through its synchronizer, keeping RPCs on the authenticated client's event loop. The import test checks the required protobuf fields. Extend the fake-client tests when changing RPC shapes or lifecycle mappings.

## Package a release

Install `uv==0.13.10` and run `./package.sh` on the intended target architecture. It writes a native archive to `dist/` containing the provider executable, the Apache License 2.0, and a relocatable Python runtime with the hash-locked Modal dependencies. `package.json` records the executable and runtime checksums, protocol version, interpreter path, and import check. The installer checks the complete runtime before activating the release. Install the archive with `magic provider install --file PATH_TO_PACKAGE`. Use a new package version for a changed release binary so existing sandboxes retain their pinned provider release.
