# kacco

[简体中文](./README-zh.md) · [Operations Reference](./docs/README.md) · [Execution Layer (`kacco-exec`)](../kacco-exec/README.md) · [Daemon (`kaccod`)](../kaccod/docs/README.md)

`kacco` is a general-purpose, headless Rust backend for Minecraft server management, mod & dependency analysis, content-addressed caching, and remote execution over SSH; `mcpm` is its CLI frontend. Frontends (CLIs, TUIs, GUIs, web panels, or automation tools) handle presentation and configuration discovery while delegating domain logic to `kacco`.

## Crate Architecture

`kacco` is structured as a unidirectional crate stack with strict layer boundaries:

```text
kacco-rich-macros -> kacco-rich -> kacco-exec -> kacco-lib -> kacco -> { kaccod, mcpm, frontends }
                                                    ^
                                             kacco-lib-macros
```

| Crate | Responsibility |
| --- | --- |
| `kacco-rich-macros` | Procedural macro (`rich!`) for compile-time semantic rich text. |
| `kacco-rich` | Unstyled semantic rich text (`Rich`, `Role`) for diagnostics, tips, and broadcasts. |
| `kacco-exec` | Transport-neutral `Operation` trait, multiplexed `Session`, `Executor` (local or SSH link), structured `ErrorReport` trees, and local `kaccod` discovery. |
| `kacco-lib-macros` | Internal procedural macros (`#[derive(ConfigFields)]`, `#[derive(ConfigSchema)]`) for `kacco-lib`. |
| `kacco-lib` | Core domain library: server/client inspection & launching, mod/loader parsing, dependency graph, content-addressed cache, stash, mirrors/downloads, mod sources, and `AppLayout`. |
| `kacco` | High-level typed business `Operation`s, `registry()`, `BackendConfig`, workspace codecs, bundled artifact verification, and Host-side Server Shim runtime. |
| `kaccod` | Companion daemon binary: `kaccod serve` (remote stdio host), `kaccod link` (per-user reusable SSH multiplexer), and `kaccod shim` (detached Java server supervisor). |

### Core Design Guarantees

- **Location-transparent execution**: Operations never decide whether they run locally or remotely. `kacco_exec::service::Executor` executes locally in-process without serialization (`Target::Local`) or transparently over SSH via `kaccod` (`Target::Remote`).
- **No implicit config or env-var side effects**: `kacco` never reads `~/.config` or custom environment variables on its own; callers explicitly inject `AppLayout` and `BackendConfig`.
- **Self-contained builds**: `cargo build` compiles `kacco` with pure Rust — no Python toolchain, custom build scripts, or build-time environment variables required (`crates/kacco/kacco/artifacts.toml` is embedded directly via `include_str!`).

## Operation Families

All operations live under `kacco::operations` and are registered in `kacco::operations::registry()`:

| Module | Capabilities |
| --- | --- |
| `workspace` | Inspect local/remote workspace markers (`Inspect`) and write remote connection stubs (`RegisterRemote`). |
| `server` | Server inspection (`info`), recognition & initialization (`init`), creation (`new`), in-place mod loader installation (`loader`), metadata upgrade (`upgrade`), detachable process supervision & RCON (`shim`), and mod snapshots (`stash`). |
| `mods` | Mod scanning & metadata (`list`, `info`, `deps`, `digest`), enable/disable/remove (`lifecycle`), dependency graph & conflict analysis (`dep_graph`), Modrinth/CurseForge queries & downloads (`source`), cache integration (`cache`), and backups (`backup`). |
| `cache` | Content-addressed mod cache management (`Init`, `List`, `Info`, `Import`, `Export`, `Remove`, `Verify`, `RebuildIndex`, `refresh::{Meta, Ident}`). |
| `crashreport` | Minecraft crash report parsing and analysis (`Analyse`). |
| `debug` | Server coordination lock diagnostics (`lock::LockServer`). |

## How to Integrate

### 1. Add Dependencies

Add `kacco` and `kacco-exec` (plus `tokio` and `anyhow`) to `Cargo.toml`. Add `kacco-lib` or `kacco-rich` only when constructing low-level domain types or rendering semantic `Rich` diagnostics directly.

```toml
[dependencies]
anyhow = "1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
kacco = { path = "../path/to/crates/kacco/kacco" }
kacco-exec = { path = "../path/to/crates/kacco/kacco-exec" }
```

### 2. Initialize `AppLayout` and `BackendConfig`

Configure both once at process startup:

1. **`AppLayout` (optional, defaults to `"kacco"`)**:
   - Controls metadata directory and manifest names (`<root>/.<app>/`, `<app>.json`, `.<app>-cache-init.lock`, default mods cache `~/.<app>/cache/mods`, and default client launcher name).
   - Call `kacco::config::layout::init(AppLayout::from_app_name("mytool")?)?` to isolate an application namespace, or pass `"mcpm"` to interoperate with existing `mcpm` workspaces.
2. **`BackendConfig`**:
   - Construct via `BackendConfig::default()` or `BackendConfig::load_dir(&config_dir)?`.
   - Call `.with_default_user_agent("mytool/0.1 (+https://example.com)")` so outbound HTTP requests have a valid `User-Agent` when `download.toml` leaves `user_agent` unset. If neither sets a non-empty `User-Agent`, HTTP operations fail immediately with `UserAgentNotSpecified` (the runtime fallback is never persisted to disk).
   - Optionally call `.with_daemon_executable(path)` or `.with_artifacts_dir(dir)` when bundling `kaccod` or release artifacts in a custom location.
   - Install process-wide via `kacco::config::init(config)?` (or per async task via `kacco::config::scope(Arc::new(config), fut)`).

### 3. Resolve Target and Execute Operations

- Use `kacco::workspace::resolve(path, explicit_connection).await?` to select `Target::Local` or `Target::Remote(Connection)` (an explicit SSH connection always takes precedence over a workspace stub).
- On remote targets, ensure `Connection` carries the caller's `user_agent` (and `app_name` for explicit `--ssh` connections; `workspace::resolve` populates non-default `app_name` automatically).
- Open an `Executor` with `Executor::open(target).await?` (or `Executor::open_with_config(target, &link_config).await?`).
- Call `executor.call::<Op>(input).await?` for both single-response operations and streaming operations (`StreamingOutput<E>`, consumed via `stream.next().await`).

### 4. Runtime Companion Requirements

Not every operation needs external runtime files:

| Feature | Additional Runtime Requirement | Lookup Order |
| --- | --- | --- |
| Local read/inspect/init/mods/cache/downloads | None (runs completely in-process) | — |
| Remote SSH execution & `server.shim.*` | `kaccod` binary | 1. `BackendConfig.daemon_executable` (shim) / sibling `kaccod` next to `current_exe()`<br>2. `~/.kacco/daemon.path` (`%LOCALAPPDATA%\kacco\daemon.path` on Windows)<br>3. `kaccod` on `PATH` |
| `server.loader.add` & modded `server.new` | `mcloader-injector-agent.jar` (SHA-256 verified against embedded `artifacts.toml`) | 1. `BackendConfig.artifacts_dir`<br>2. `current_exe()` directory<br>3. `daemon_executable` / discovered `kaccod` directory |

- **Staging artifacts during local development**: run `python3 scripts/prepare_artifacts.py target/debug`.
- **Two-tier version check (remote SSH)**: `Executor` validates the local `kaccod link` against `kacco_exec::service::control::PROTOCOL_VERSION`, while `kaccod link` validates the remote `kaccod serve` internally against `kaccod`'s own build version. Frontends never need to pass or check daemon build versions.

### 5. Handling Errors and Broadcasts

- `kacco-exec` preserves multi-branch failures and remote provenance across process boundaries via `kacco_exec::error::{ErrorReport, RemoteError, CombinedError, contains}`.
- Render user-facing errors through `ErrorReport::capture(&err)` (which expands `CombinedError` branches and preserves `TippedError` guidance). Check `kacco_exec::error::contains::<RemoteError>(&err)` to distinguish remote failures.
- For remote mirror notices and host logs, subscribe via `executor.subscribe_logs("info".into()).await?`; for local mirror notices, register a listener via `kacco_exec::broadcast`.

## Minimal Rust Integration Example

### `Cargo.toml`

```toml
[package]
name = "kacco-minimal"
version = "0.1.0"
edition = "2024"

[dependencies]
anyhow = "1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
kacco = { path = "../crates/kacco/kacco" }
kacco-exec = { path = "../crates/kacco/kacco-exec" }
```

### `src/main.rs`

```rust
use std::path::PathBuf;

use anyhow::Result;
use kacco::{
    config::{self, AppLayout, BackendConfig},
    operations::server::info::{Info, InfoInput},
    workspace,
};
use kacco_exec::service::Executor;

#[tokio::main]
async fn main() -> Result<()> {
    // 1. Optional: configure metadata namespace (`.mytool/`, `mytool.json`, `~/.mytool/cache/mods`).
    //    Omit to use the default `"kacco"` layout, or pass `"mcpm"` to share mcpm workspaces.
    config::layout::init(AppLayout::from_app_name("mytool")?)?;

    // 2. Initialize Host config and supply the fallback HTTP User-Agent for outbound requests.
    config::init(BackendConfig::default().with_default_user_agent("mytool/0.1"))?;

    // 3. Resolve local path or remote workspace stub, then open an Executor.
    let (target, path) = workspace::resolve(PathBuf::from("./server"), None).await?;
    let executor = Executor::open(target).await?;

    // 4. Call a typed Operation (transparently local or remote via kaccod).
    let info = executor
        .call::<Info>(InfoInput {
            path,
            full_command: false,
            allow_legacy: false,
        })
        .await?;
    println!("{} (MC {})", info.name, info.minecraft_version);
    Ok(())
}
```

- **Explicit remote SSH target**: replace `None` with `Some(Connection::new("ssh user@host", None).with_app_name("mytool").with_user_agent("mytool/0.1"))`.
- **Streaming operations** (such as `RecognizeServer`, `AddLoader`, `SubscribeLogs`): call `executor.call::<Op>(input).await?` and consume `StreamingOutput<E>` with `while let Some(item) = stream.next().await`.
