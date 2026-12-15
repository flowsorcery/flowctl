# `flowctl`

[![flowctl CI](https://github.com/flowsorcery/flowctl/actions/workflows/ci.yml/badge.svg)](https://github.com/flowsorcery/flowctl/actions/workflows/ci.yml)

The official command-line interface for the [FlowSorcery](https://flowsorcery.com) platform.

`flowctl` manages device registration, state machine compilation, and signed ELPK bytecode OTA deployment packaging and publishing over MQTT.

- **Web Tools:** [Studio](https://flowsorcery.com/studio) · [Web Compiler](https://flowsorcery.com/compiler) · [Guides](https://flowsorcery.com/guides) · [Books](https://flowsorcery.com/book)
- **Companion Repositories:** [fls-starter](https://github.com/flowsorcery/fls-starter) · [fls-cookbook-1](https://github.com/flowsorcery/fls-cookbook-1) · [fls-cookbook-2](https://github.com/flowsorcery/fls-cookbook-2)

## Features

- **Authentication (`auth`)**: Manage server endpoints and API key credentials (`~/.config/fls/credentials.json` with strict 0600 permissions).
- **Compile (`compile`)**: Send SMC state machine charts to the hosted compiler to generate Rust modules (`.rs` / `.smct`), binary statechart tables (`.smcb` via `--format smcb`), and SVG diagrams.
- **Device Management (`device`)**: Query signing public keys, register new silicon UIDs, list registered devices, and soft-remove devices to manage seat limits.
- **OTA Deploy (`deploy`)**: Compile 1–8 SMC charts into signed ELPK packages, export to local disk (`--out`), or publish chunked firmware directly to MQTT brokers (`--broker`) with retained chunk delivery preceding the manifest.

## Installation

### Prebuilt binaries (recommended)

Download the prebuilt archive for Linux (`x86_64`, `ARM64`), macOS (`Apple Silicon`, `Intel`), or Windows (`x86_64`) directly from:

- **FlowSorcery Downloads:** [flowsorcery.com/downloads](https://flowsorcery.com/downloads) (auto-detects your platform and includes SHA-256 checksums)
- **GitHub Releases (alternate):** [github.com/flowsorcery/flowctl/releases](https://github.com/flowsorcery/flowctl/releases)

### Build from source (Rust / Cargo)

```bash
cargo install --git https://github.com/flowsorcery/flowctl
# or from a local clone:
cargo install --path .
```

## Usage

```bash
# Authenticate
flowctl auth login --server https://flowsorcery.com --key <API_KEY>
flowctl auth status

# Compile state machine (Rust .smct default, or binary .smcb table)
flowctl compile machine.smc --out machine.rs --svg machine.svg
flowctl compile sensor.smc --format smcb -o smc/sensor.smcb

# Compile and wire into an existing or freshly cloned fls-starter project
flowctl compile alerter.smc --project ./my-project
flowctl compile alerter.smc --new-project ./my-new-project

# Device Fleet Management
flowctl device pubkey
flowctl device register --id pico-01 --board pico2w --uid 0123456789abcdef
flowctl device list
flowctl device remove pico-01

# OTA Deployment
flowctl deploy --device pico-01 --chart pump=pump.smc --out ./dist/
flowctl deploy --device pico-01 --chart pump=pump.smc --broker mqtt://broker.flowsorcery.local:1883
```

## Contributing

We welcome contributions to `flowctl`! Please run `cargo test` and ensure CLI help/manpage docs stay in sync before opening a pull request.

## License

Dual-licensed under **MIT OR Apache-2.0**. See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).
