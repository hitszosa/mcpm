# Node operations

Node operations manage local Velocity proxy workspaces (`Kind::Node`) on their owning Host. They sit beside `server` operations with no cross-domain imports between `kacco_lib::local::node` and `kacco_lib::local::mc::server`; shared Java runtime primitives live in `kacco_lib::local::managed` and `kacco::shim` (see [Managed shim & runtime](../shim.md)).

## Operations

| Operation | Classification | Input | Output |
| --- | --- | --- | --- |
| `node.new` | Host | `NewInput::{Prepare, Install}` | `StreamingOutput<NewEvent>` |
| `node.init` | Host | `Initialize { path, metadata, force, no_git, git, full_command, config }` | `StreamingOutput<InitEvent>` |
| `node.init.prepare_remote` | Host | `PrepareRemoteInput { path, no_git, git, full_command }` | `Initialized` |
| `node.info` | Host | `InfoInput { path, full_command }` | `NodeInfo` |
| `node.reload` | Host | `ReloadInput { server, expected_domain, no_start }` | `ReloadOutput` |
| `cluster.resolve_child` | Host | `ResolveChildInput { root, raw, segments }` | `ResolvedClusterChild { target, parent, route }` |
| `status.query` | Host (unified) | `StatusQueryInput { server, expected_domain, no_graph }` | `StatusQueryOutput::{Single, Cluster}` |

For auto-routing `info` across `Server` and `Node` workspaces, see unified [`info`](../workspace.md#unified-host-info-operationsinfoinfo). For managed launch (`shim.launch`, including `no_cluster` and `LaunchEvent::ClusterIssue`), see [Managed shim & runtime](../shim.md).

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
| `cluster` | `Option<NodeClusterSummary>` | Static `[cluster]` summary from `node.toml` (`port_range`, `auto_start`, `override_auth`, `on_stop`, `host`, `try_order`, `servers`); never probes processes |
| `start` | `Option<StartCommand>` | Populated when `full_command = true` and `node.toml` is present |

## Velocity cluster orchestration (`kacco::cluster`)

When a Velocity Node's `node.toml` declares `[cluster]` and `shim.launch` is called with `no_cluster = false`, `kacco::cluster` performs strictly single-hop (1-hop) recursive orchestration entirely inside the Host call before spawning the parent Velocity shim:

| Module | Responsibility |
| --- | --- |
| `cluster::port` | Strict child runtime gate (`Running(planned_port)` or `Stopped`; rejects `Restarting`, `Stopping`, `Killing`, and `Running` without `planned_port`), deterministic cold-state port extraction (`read_configured_port` for Server/Node), and OS TCP listener snapshots (`TcpListeners::listening_ports`) for in-memory `auto` port selection without host port locks. |
| `cluster::launch` | In-memory `ClusterLaunchCtx { ancestors, used_ports }`, zero-side-effect `ensure_inactive_readonly` entry gate, `Kind::Remote` and same-layer same-path `port`/`overrideAuth`/`onStop` conflict rejection, 4-tier priority ordering (`(0) fixed/inherit Server` → `(1) fixed/inherit Node` → `(2) auto Node` → `(3) auto Server`), on-the-fly child status evaluation, lossless `sync_velocity_toml`, `.mcpm/run/cluster-state.json` persistence (including active `auth_api_url`), cycle interception (including read-only check on running child nodes), non-rollback partial failure bubbling via `LaunchEvent::ClusterIssue`, single-layer `reload_node`, and cluster-aware single-child `launch_cluster_child` (invoked when `LaunchInput.cluster_child` is set). |
| `cluster::resolve` | `@route[/subroute...]` syntax parsing (`parse_child_selector`) and Host-side read-only topology traversal (`resolve_child`), requiring every ancestor Velocity node along the route chain to be `State::Running` while guarding against missing routes, non-Node intermediates, external targets, and cycles. |
| `cluster::graph` | On-demand read-only DFS topology collector building `ClusterStatusGraph` (`root_path`, `root_loader`, `root_routes`, `children`, `shared_targets`) with cycle detection (`GraphNodeFlag::Cycle`), shared DAG target folding (`GraphNodeFlag::Shared`), planned-vs-routed address drift detection (`GraphNodeFlag::Drift`), offline/error states, loader identification, `spawned_by_parent`, and child `LaunchOrigin`. |
| `cluster::stop` | Concurrent recursive shutdown waiter for `shim.stop` (`StopWaitMode::All`): consumes finalized `ClusterShutdownReceipt` target lists persisted in `cluster-state.json` by exiting Velocity shims, deduplicates shared DAG nodes and guards against cycles, streams `StopEvent::{Waiting, TargetExited, EscalatingKill}`, and reports unexited targets or escalates to kill on `--timeout`. |

## `node.reload`

Single-layer Velocity Node reload (`operations::node::reload::Reload`, `ID = "node.reload"`):

- Strictly requires `HostDomain::Node` (rejects Minecraft Server workspaces with `WorkspaceError::DomainMismatch`).
- **Without `[cluster]`**: requires the Velocity node to be `State::Running` and delivers `velocity reload` to its `stdin`.
- **With `[cluster]`**:
  - Reconciles only direct `[cluster.servers]` children using the same single-layer port/gate/priority pipeline (never cascades `reload` to already-running child Velocity nodes; newly started child Velocity nodes launch recursively).
  - Respects `no_start = true` (skips stopped children and only reuses running ones).
  - Synchronizes `velocity.toml` + `.mcpm/cluster-routes.json` via `sync_velocity_toml` while protecting unmanaged hand-written routes.
  - Updates `.mcpm/run/cluster-state.json` when the parent run is active (preserving prior `spawned_run_id` ownership and `auth_api_url`, and dropping removed routes).
  - Sends `velocity reload` to `stdin` when the proxy is `State::Running` and returns `ReloadOutput { server, cluster_configured, proxy_running, reloaded_proxy, routes, issues }`.

## `status.query`

Unified Host status operation (`operations::status::Query`, `ID = "status.query"`) keeping `shim.full_status` strictly single-instance while completing auto-routed single or cluster status in one Host round-trip:

- Rejects `no_graph = true` on `HostDomain::Server`.
- Returns `StatusQueryOutput::Single(FullStatusOutput)` for Minecraft Servers, Velocity Nodes without `[cluster]`, or when `no_graph = true`.
- Returns `StatusQueryOutput::Cluster(ClusterStatusOutput { root, graph })` for Velocity Nodes with `[cluster]` and `no_graph = false`.

## `kacco_lib::local::node` architecture

| Module | Responsibility |
| --- | --- |
| `local::node` (`mod.rs`) | `NodeWorkspace` (`load`, `inspect`, `create`, `replace`, `save_locked`), `VELOCITY_JAR = "velocity.jar"`, `inspect_metadata`, `require_current_metadata`. |
| `local::node::metadata` | Sole codec for `<meta_dir>/node.json` v1 (`NodeMetadata`, `NodeIdentity::{Velocity { version, build }, Unrecognized}`). Rejects unknown fields, unknown types, whitespace-padded/empty/NUL strings, and `version`/`build` on `unrecognized`. |
| `local::node::config` | Sole codec for `node.toml` v1 (`NodeConfig`, `NodeJvm`, `NodeProxy`, shared `AuthlibInjector`, domain-neutral `ClusterConfig` / `ClusterPortPolicy` / `OnStopPolicy` in `config/cluster.rs`), `NodeOverrides` (`ConfigFields`), `toml_edit` AST renderer for `node.template.toml`, 2-file atomic journaled publication (`commit`), `prepare_launch_with_defaults`, `preflight_auth`, `describe_with_java`, and deterministic cold-state `read_configured_port`. |
| `local::node::velocity_toml` | Fault-tolerant read-only inspector (`read_summary`, `read_servers`, `read_configured_bind_port`, `read_bind_port`) and unified lossless synchronizer (`velocity_toml/sync.rs`: JAR `default-velocity.toml` extraction clearing bundled example `[servers]`/`[forced-hosts]`, `<meta_dir>/cluster-routes.json` codec, case-insensitive unmanaged-key protection, IPv6 `[host]:port` formatting, and `[servers].try` convergence under `WorkspaceLock`). |

### `NodeConfig` validation & publication invariants

- `NodeConfig` embeds the shared `RestartPolicy` (`[[restart_on]]`) without modifying `local::managed::restart`, and adds a static validation gate in `NodeConfig::validate()` rejecting `ExitMatcher::Watchdog` and `ExitMatcher::OtherCrash`.
- Omitted optional fields emit no implicit JVM or proxy CLI flags.
- Live Java `@argument` files in `[entry]` are forbidden unless `--disable-@files` is present in `jvm.extraArguments`.
- `node::config::commit` uses the shared `WorkspaceLock` (`.mcpm/server.lock`) and recovery journal (`.mcpm/launch-publication.json`) for atomic 2-file updates of `.mcpm/node.json` and `node.toml`.

[Backend modules](../README.md) · [Managed shim & runtime](../shim.md) · [简体中文](../../docs-zh/node/README.md)
