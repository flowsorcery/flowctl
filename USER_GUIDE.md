# `flowctl` User Guide

`flowctl` is the command-line interface for the **FlowSorcery** embedded Rust platform. It lets you authenticate with the hosted compiler and fleet service, compile `.smc` statecharts into Rust modules (`.smct`), binary statechart tables (`.smcb`), and SVG diagrams, register silicon-UID-locked devices, and package or publish signed **ELPK** over-the-air (OTA) policy updates over MQTT.

---

## 1. Installation

### Prebuilt Binary (Recommended)
Download the single self-contained binary for your platform from **https://flowsorcery.com** (or GitHub Releases), make it executable, and place it on your `PATH`:

```bash
# Linux / macOS example
chmod +x flowctl
sudo mv flowctl /usr/local/bin/flowctl
flowctl --version
```

### From Source
```bash
cargo install --path .
```

---

## 2. Configuration & Precedence

`flowctl` resolves connection settings in the following order (highest priority first):

1. **CLI flags:** `--server <URL>`, `--key <API_KEY>`, `--config <PATH>`
2. **Environment variables:** `FLS_SERVER_URL`, `FLS_API_KEY`
3. **Credentials file:** `$XDG_CONFIG_HOME/fls/credentials.json` (or OS config dir `fls/credentials.json`), saved with `0600` permissions on Unix.
4. **Default fallback:** `https://flowsorcery.com` (override with `--server http://127.0.0.1:8080` or `FLS_SERVER_URL` for local development)

---

## 3. Commands

### `flowctl auth` — Authentication

Log in and store your API key locally:

```bash
flowctl auth login --server https://flowsorcery.com --key <API_KEY>
```

Check your active server and authentication status:

```bash
flowctl auth status
```

---

### `flowctl compile` — Compile `.smc` Statecharts

Compile a `.smc` state machine chart using the hosted compiler to generate Rust (`statig` / `.smct`, default) output, a binary `.smcb` statechart table (`--format smcb`), and an optional SVG statechart diagram:

```bash
# Default format: Rust (.smct) module + SVG diagram
flowctl compile machine.smc \
  --board pico2w \
  --name machine \
  --out src/machine.rs \
  --svg docs/machine.svg

# Binary table format: .smcb (requires -o/--out or --json)
flowctl compile sensor.smc --format smcb -o smc/sensor.smcb

# Compile and wire into an existing fls-starter project
flowctl compile alerter.smc --project ./my-project

# Clone a fresh fls-starter project and wire the new HSM into it
flowctl compile alerter.smc --new-project ./my-new-project
```

**Options:**
- `<FILE>`: Path to the `.smc` file (required)
- `--format <smct|smcb>`: Output format (`smct` for Rust `statig` code, `smcb` for binary v2 statechart table; default: `smct`)
- `--board <SLUG>`: Target board slug (`pico2w`, `esp32s3`, `nucleo_u545`)
- `--name <NAME>`: State machine name (defaults to `<FILE>` stem)
- `-o`, `--out <PATH>`: Write compiled output (`.smct` Rust module or raw `.smcb` binary table) to `<PATH>`. Required with `--format smcb` unless `--json` is passed.
- `--svg <PATH>`: Write rendered SVG diagram to `<PATH>`
- `--json`: Output raw JSON response from the compiler API (includes base64-encoded `smcb_b64` when `--format smcb` is requested). When combined with `--project` or `--new-project`, wiring reminders print to `stderr` so `stdout` stays pure JSON.
- `--project <DIR>`: Wire the compiled `.smc` + `.smct` into an existing `fls-starter` project (updates `smc/`, `actors/src/lib.rs`, `actors/src/messages.rs`, `actors/tests/<name>_test.rs`, and `app/src/main.rs`, and prints a `TODO` reminder for connecting input events). Safe to run on projects that already have custom HSMs, and idempotent on re-compile. Requires `--format smct`; mutually exclusive with `--new-project`.
- `--new-project <DIR>`: Clone a fresh `fls-starter` into `<DIR>` (must not exist or be empty) and wire the compiled HSM into it. Requires `--format smct`; mutually exclusive with `--project`.
- `--starter-repo <URL|PATH>`: Override the git URL or local path cloned by `--new-project` (also configurable via `FLS_STARTER_REPO`; default: `https://github.com/flowsorcery/fls-starter.git`). Requires `--new-project`.

---

### `flowctl device` — Fleet & Silicon-UID Management

Retrieve your tenant's Ed25519 signing public key (embedded into device firmware for ELPK verification):

```bash
flowctl device pubkey
```

Register a device bound to its hardware silicon chip UID:

```bash
flowctl device register \
  --id pico-01 \
  --board pico2w \
  --uid 0123456789abcdef \
  --label "Greenhouse Node 1" \
  --site greenhouse
```

**`register` options:**
- `--id <SLUG>`: Unique device identifier (required)
- `--board <SLUG>`: Board slug (`pico2w`, `esp32s3`, `nucleo_u545`; default: `pico2w`)
- `--uid <HEX>`: Silicon chip UID in hexadecimal (required)
- `--label <TEXT>`: Optional human-readable label
- `--site <TAG>`: Optional site tag (default: `default`)

List active (or all) registered devices:

```bash
flowctl device list
flowctl device list --all
```

Soft-deactivate / remove a device (frees a fleet seat):

```bash
flowctl device remove pico-01
```

---

### `flowctl deploy` — Package & Publish Signed OTA Updates

Compile 1–8 `.smc` charts into a silicon-UID-locked, Ed25519-signed ELPK container. You can export the update artifacts to disk, publish chunked OTA payloads directly to an MQTT broker, or both.

```bash
# Export signed ELPK + chunked manifest to local disk
flowctl deploy \
  --device pico-01 \
  --chart pump=pump.smc \
  --out ./dist/

# Publish directly to an MQTT broker (retained chunks + manifest)
flowctl deploy \
  --device pico-01 \
  --chart pump=pump.smc \
  --chunk-size 1024 \
  --broker mqtt://broker.local:1883
```

**Options:**
- `--device <ID>`: Target registered device ID (required)
- `--chart <SPEC>`: Chart specification `name=path.smc` (repeatable, 1 to 8 charts)
- `--board <SLUG>`: Override target board slug
- `--chunk-size <BYTES>`: MQTT OTA chunk size in bytes (default: `1024`, valid range: `256..=16384`)
- `--broker <URL>`: MQTT broker URL (e.g., `mqtt://localhost:1883`)
- `--out <DIR>`: Export signed ELPK and chunk files to `<DIR>`

---

## 4. Global Flags

Available on all commands:
- `--server <URL>`: Override server API URL
- `--key <API_KEY>`: Override API key
- `--config <PATH>`: Use a custom credentials JSON file
- `-h`, `--help`: Print help
- `-V`, `--version`: Print version
