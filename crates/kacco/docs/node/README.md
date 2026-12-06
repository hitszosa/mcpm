# Node operations

Node operations manage local Velocity proxy workspaces (`Kind::Node`) on their owning Host. They sit beside `server` operations with no cross-domain imports between `kacco_lib::local::node` and `kacco_lib::local::mc::server`; shared Java runtime primitives live in `kacco_lib::local::managed` and `kacco::shim` (see [Managed shim & runtime](../shim.md)).

## Operations

| Operation | Classification | Input | Output |
| --- | --- | --- | --- |
| `node.new` | Host | `NewInput::{Prepare, Install}` | `StreamingOutput<NewEvent>` |
| `node.init` | Host | `Initialize { path, metadata, force, no_git, git, full_command, config }` | `StreamingOutput<InitEvent>` |
| `node.init.prepare_remote` | Host | `PrepareRemoteInput { path, no_git, git, full_command }` | `Initialized` |
| `node.info` | Host | `InfoInput { path, full_command }` | `NodeInfo` |

For auto-routing `info` across `Server` and `Node` workspaces, see unified [`info`](../workspace.md#unified-host-info-operationsinfoinfo).

## `node.new`

Two-phase streaming Velocity creation backed by PaperMC Fill v3 (`kacco_lib::download::velocity`):

| Phase | Input | Result |
| --- | --- | --- |
| **Prepare** | `NewInput::Prepare { path, version, build, mirror_overrides }` | Validates an absent or empty non-symlink directory, resolves a fixed `VelocityRelease` without writing to disk, and emits `NewEvent::Prepared { prepared, summary }`. |
| **Install** | `NewInput::Install { prepared, no_git, git, full_command }` | Decodes the frozen `download_config` and `VelocityRelease`, downloads and SHA-256-verifies `velocity.jar`, prepares Git, commits `.mcpm/node.json` + `node.toml` atomically, writes `.mcpm/mcpm.json` v2 (`"node"`), and emits `NewEvent::Installed(Installed { node, git })`. |

### Version and build resolution (`kacco_lib::download::velocity`)

- Queries PaperMC Fill v3 `projects/velocity` and `projects/velocity/versions/{version}/builds` (reading `downloads["server:default"]` with mandatory HTTPS and SHA-256 verification), honoring per-invocation `MirrorOverrides` and Host `BackendConfig`.
- `version`:
  - `None` or `Some("latest")` — walks Fill v3 versions newest-first, skipping hyphenated `-SNAPSHOT` versions, preferring `STABLE`/`RECOMMENDED` builds (falling back to highest channel rank if no stable build exists).
  - `Some("latest-snapshot")` — walks newest-first including `-SNAPSHOT` versions.
  - Exact version string (e.g. `"4.3.1"`, `"3.5.1"`, `"3.3.0-SNAPSHOT"`, `"1.1.9"`).
- `build`: `None` or `Some("latest")` picks the highest build of the highest channel rank; a positive integer selects that exact build ID.
- `VelocityRelease` implements `kacco_lib::local::codec::Codec` so `Prepared` freezes the exact official URL and SHA-256 across the `Prepare` → `Install` boundary.
- `node.new` does not generate `velocity.toml` or `forwarding.secret`; Velocity creates them on first launch.

## `node.init` & `node.init.prepare_remote`

### `node.init`

Registers an existing local directory as a Velocity Node workspace (`Kind::Node`):

- Validates Git options, enforces `workspace::require_init_kind(path, Kind::Node)` (rejecting cross-type conversion from `Server` or `Remote` even when `force = true`), and checks existing registration replaceability (`force`).
- `config: Option<NodeConfigInit>`:
  - `None` — publishes `<meta_dir>/node.json` only and leaves any existing `node.toml` untouched (`NodeConfigAction::Keep`).
  - `Some(NodeConfigInit { entry, process, jvm_args, proxy_args, overrides, replace_node_toml, preserve_node_toml })` — renders `node.toml` from `node.template.toml` and publishes `.mcpm/node.json` + `node.toml` atomically via `node::config::commit`. When `node.toml` already exists, requires `replace_node_toml` (`--foverride-node` / `-F`) or `preserve_node_toml` (`--preserve-node`); setting both is rejected.
- Streams `InitEvent::Stage(Phase::{Validating, Writing})` followed by `InitEvent::Initialized(Initialized { node, git, publication })`.
- Acquires `Writer` (`.mcpm/server.lock`), prepares `.mcpm/.gitignore` and optional Git, commits the 2-file publication journal, and marks manifest v2 (`"node"`).

### `node.init.prepare_remote`

Host-side preflight before creating a local Remote stub pointing to a Velocity Node:

- Validates the target is an existing registered Local Node (`workspace::inspect_node`), prepares Git if not `no_git`, and returns `Initialized { node, git, publication: None }`.
- Local stub registration is then written by Shallow `workspace.register_remote`.

## `node.info`

Inspects a Velocity Node strictly via `workspace::inspect_node` and returns `NodeInfo`:

| Field | Type | Description |
| --- | --- | --- |
| `name`, `path` | `String` | Workspace directory name and Host path |
| `metadata_version` | `u32` | Currently `1` |
| `identity` | `NodeIdentity` | `Velocity { version, build }` or `Unrecognized` |
| `configuration` | `ConfigurationFiles` | `{ node_toml: bool }` |
| `velocity_toml` | `VelocityTomlStatus` | `Missing`, `Invalid { reason }`, or `Loaded(VelocityTomlSummary)` |
| `start` | `Option<StartCommand>` | Populated when `full_command = true` and `node.toml` is present |

## `kacco_lib::local::node` architecture

| Module | Responsibility |
| --- | --- |
| `local::node` (`mod.rs`) | `NodeWorkspace` (`load`, `inspect`, `create`, `replace`, `save_locked`), `VELOCITY_JAR = "velocity.jar"`, `inspect_metadata`, `require_current_metadata`. |
| `local::node::metadata` | Sole codec for `<meta_dir>/node.json` v1 (`NodeMetadata`, `NodeIdentity::{Velocity { version, build }, Unrecognized}`). Rejects unknown fields, unknown types, whitespace-padded/empty/NUL strings, and `version`/`build` on `unrecognized`. |
| `local::node::config` | Sole codec for `node.toml` v1 (`NodeConfig`, `NodeJvm`, `NodeProxy`), `NodeOverrides` (`ConfigFields`), `toml_edit` AST renderer for `node.template.toml`, 2-file atomic journaled publication (`commit` via `local::managed::journal`), `prepare_launch_with_defaults`, and `describe_with_java`. |
| `local::node::velocity_toml` | Fault-tolerant read-only inspector (`read_summary`, `read_bind_port`) extracting only `bind` / `bind_port`, `player-info-forwarding-mode`, `forwarding-secret-file` existence (`ForwardingSecretStatus::{Present, Missing, OutsideWorkspace}` with canonical/symlink escape checks — never reading secret bytes), and `[servers]` names / `try` list. |

### `NodeConfig` validation & publication invariants

- `NodeConfig` embeds the shared `RestartPolicy` (`[[restart_on]]`) without modifying `local::managed::restart`, and adds a static validation gate in `NodeConfig::validate()` rejecting `ExitMatcher::Watchdog` and `ExitMatcher::OtherCrash`.
- Omitted optional fields emit no implicit JVM or proxy CLI flags.
- Live Java `@argument` files in `[entry]` are forbidden unless `--disable-@files` is present in `jvm.extraArguments`.
- `node::config::commit` uses the shared `WorkspaceLock` (`.mcpm/server.lock`) and recovery journal (`.mcpm/launch-publication.json`) for atomic 2-file updates of `.mcpm/node.json` and `node.toml`.

[Backend modules](../README.md) · [Managed shim & runtime](../shim.md) · [简体中文](../../docs-zh/node/README.md)
