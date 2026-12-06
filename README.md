<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg">
    <img src=".github/assets/logo-light.svg" alt="MagicMtn logo" width="180" height="180">
  </picture>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/useMagicMtn/provider-modal" alt="Apache 2.0 license"></a>
  <a href="https://app.codecov.io/gh/useMagicMtn/provider-modal"><img src="https://codecov.io/gh/useMagicMtn/provider-modal/branch/main/graph/badge.svg" alt="Code coverage"></a>
</p>

<p align="center"><a href="https://magicmtn.ai/registry/modal">View in the Provider Registry</a> &nbsp;•&nbsp; <a href="CONTRIBUTING.md">Contributing</a></p>

# Modal provider for MagicMtn

Run MagicMtn sandboxes and chat inference on [Modal](https://modal.com/). Launch a Linux VM from a prepared image, run commands in its workspace, and terminate it from a standalone MagicMtn installation or a Rust SDK host.

## Set up Modal

Install the provider with `magic provider install modal` and configure a token for your Modal workspace. Installation includes a private Python runtime and the Modal SDK. Configuration creates or selects an app named `magicmtn` and establishes account access; use `--option app=NAME` to choose another app name. MagicMtn prepares Canonical or your custom Linux AMD64 image on Modal and saves the resulting image ID locally. See the [setup guide](USAGE.md#prepare-images-with-magicmtn).

## Run inference

Configure your workspace token with `magic provider configure modal --secret-file ./modal-credentials.json`. When the host creates an inference deployment for a selected model, the provider provisions its endpoint, discovers its URL, and manages the inference credentials. The provider implements `InferenceBackend` for chat, tool calls, and usage reporting, `InferenceDeploymentBackend` for endpoint creation, inspection, and deletion, and `SandboxBackend` for isolated compute. See the [inference setup and SDK example](USAGE.md#chat-inference).

## Computer offerings

The provider advertises these Linux configurations.

| vCPU | RAM   | Guaranteed disk |
| ---- | ----- | --------------- |
| 1    | 1 GiB | 25 GiB          |
| 2    | 4 GiB | 25 GiB          |
| 2    | 8 GiB | 25 GiB          |
| 4    | 8 GiB | 25 GiB          |

Disk requests set a minimum, so `--disk 10` qualifies against Modal's 25 GiB guarantee. A range such as `--disk 10..20` excludes these offerings.

## Run a sandbox

Prepare Canonical and create a sandbox from that catalog selection:

```sh
magic images prepare canonical --provider modal
sandbox_id=$(magic computer new --provider modal --image canonical)
magic computer exec "$sandbox_id" -- /bin/echo "Hello from Modal"
magic computer terminate "$sandbox_id" --yes
```

To select 2 vCPUs and 4 GiB of RAM, run:

```sh
magic computer new --provider modal --image canonical --vcpu 2 --ram 4 --disk 10
```

See the [usage guide](USAGE.md) for runtime behavior and [CONTRIBUTING.md](CONTRIBUTING.md) for source builds, SDK integration, tests, and packaging.

## License

[Apache License 2.0](LICENSE).
