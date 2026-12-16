# Managed shim & runtime

`kacco::shim`, `kacco::operations::shim`, and `kacco_lib::local::managed` form the domain-neutral managed Java runtime shared by Minecraft Server (`HostDomain::Server`) and Velocity Node (`HostDomain::Node`) workspaces, using domain-typed two-variant enums (`Server` / `Node`) at every boundary where the two runtimes diverge.

## Shared library infrastructure (`kacco_lib::local::managed`)

| Module | Responsibility |
| --- | --- |
| `managed::authlib_injector` | Workspace-local `authlib-injector` JAR management (`JarPolicy`, `Event`, `prepare_with_progress`, lock/staging/SHA-256 publication), duplicate `-javaagent:` checks, and the shared `AuthlibInjector` / `FeatureOption` TOML schema. |
| `managed::process` | `JavaProcess`, `ProcessTree`, `LaunchExit`, `LaunchPlan`, `Stage`, `PrepareEvent`, `JavaConfig`, `ArgumentPort` (including `velocity_argument_port`, which scans `proxy.port` and `proxy.extraArguments` together and returns `ArgumentPort::Unknown` on duplicate `-p`/`--port` or unrecognized options), and `network::TcpListeners`. |
| `managed::jvm` | Shared schema primitives: `Java`, `Platform`, `Process`, `Arguments`, `Collector` (`serial`, `parallel`, `g1`, `zgc`, `shenandoah`, `epsilon`), and string/argument validators. |
| `managed::overrides` | Generic typed configuration override framework (`ConfigFields`, `ConfigurationOverrides<C>`, `ConfigurationShortcut`) instantiated for both `ServerConfig` and `NodeConfig`. |
| `managed::journal` | Shared workspace lock (`WorkspaceLock` on `<meta_dir>/server.lock`) and atomic multi-file publication/recovery journal (`<meta_dir>/launch-publication.json`). |
| `managed::restart` | Conditional auto-restart policy (`RestartPolicy`, `SimpleRule`, `BackoffRule`, `CustomRule` CEL engine, `ExitKind`, `ExitMatcher`, `RestartHistory`). |
| `managed::log` | ANSI/CR cleaning, console header parsing (`parse_header`), and incremental `ConsoleLogScanner` parameterized by `LogDialect`. |

### Console log dialects (`LogDialect`)

| Dialect | Ready milestone (`Done`) | Stopping milestone (`Stopping`) | Spawn chunks & crash reports |
| --- | --- | --- | --- |
| `LogDialect::MinecraftServer` | `Done (<time>s)! For help, type "help"` (plus legacy `or "?"`) | `Stopping server` | Recognizes `Preparing spawn area: <N>%` and `This crash report has been saved to:` |
| `LogDialect::Velocity` | `Done (<time>s)!` (integer or `.`/`,` decimal seconds, e.g. `Done (1s)!`, `Done (0.52s)!`) | `Shutting down the proxy...` | Not scanned (no chunk pre-generation or Minecraft crash reports) |

## Host shim operations (`kacco::operations::shim`)

Non-launch shim operations accept `expected_domain: Option<HostDomain>` (`None` for top-level auto-routing via `workspace::resolve_host_domain`; `Some(HostDomain::Node)` for explicit `node` subcommands, failing with `WorkspaceError::DomainMismatch` on a Server workspace). `shim.launch` encodes both routing mode and domain-specific options in `LaunchTarget`:

| Operation | Input | Output |
| --- | --- | --- |
| `shim.launch` | `LaunchInput { server, target: LaunchTarget, overrides: LaunchOverrides, auth: AuthLaunchOptions, launch_request_id, no_cluster, cluster_child }` | `StreamingOutput<LaunchEvent>` |
| `shim.inspect` | `InspectInput { server, run_id, expected_domain }` | `Snapshot` |
| `shim.full_status` | `FullStatusInput { server, expected_domain }` | `FullStatusOutput::{NoManagedRun, Managed}` |
| `shim.status` | `StatusInput { reference, expected_domain, interval_ms }` | `StreamingOutput<Snapshot>` |
| `shim.command` | `CommandInput { reference, expected_domain, listener_id, visibility, command_id, payload, require_rcon }` | `CommandResult` |
| `shim.logs` | `LogsInput { reference, expected_domain, cursor, tail, max_bytes, max_items }` | `StreamingOutput<LogBatch>` |
| `shim.commands` | `CommandsInput { reference, expected_domain }` | `StreamingOutput<CommandEvent>` |
| `shim.stop` | `StopInput { server, expected_domain, wait, timeout_ms, kill_on_timeout }` | `StreamingOutput<StopEvent>` |
| `shim.kill` | `ControlInput { reference, expected_domain, listener_id, command_id }` | `KillResult::{Accepted, AlreadyExited}` |

### Launch targeting (`LaunchTarget`, `AuthLaunchOptions`, & `ServerLaunchOptions`)

- **`AuthLaunchOptions`**: shared launch options on `LaunchInput` for both Minecraft Server and Velocity Node workspaces: `auth_jar_policy` (`--auth-jar-policy`) and `mirror_overrides` (`--mirrors` / `--mirror-timeout`).
- **`ServerLaunchOptions`**: holds Minecraft Server-only launch options: `communication` and `require_rcon_support`.
- **`LaunchTarget`**:
  - `LaunchTarget::Auto { server_options }` (`expected_domain() == None`): used by top-level `mcpm launch`; resolves the domain on the owning Host and explicitly rejects every non-empty Server-only option (`communication` and `require_rcon_support`) when the target resolves to `HostDomain::Node`.
  - `LaunchTarget::Server { options }` (`expected_domain() == Some(HostDomain::Server)`): explicit Minecraft Server launch.
  - `LaunchTarget::Node` (`expected_domain() == Some(HostDomain::Node)`): explicit Velocity Node launch, structurally unable to carry Server-only options.

### Typed state, channel, and endpoint models

Every response carries its domain cleanly without duplicating domain flags across structs:

- **`State` & `RuntimeState`**: `State::Running { runtime }` and `State::Stopping { runtime }` hold a domain-tagged `RuntimeState`:
  - `RuntimeState::Server { stage: ServerStage, rcon: RconStatus }`
  - `RuntimeState::Node { stage: NodeStage }` (`Starting`, `Done`, `Stopping`, `Exited`)
- **`RuntimeChannel` (single source of truth for `Snapshot::domain()`)**:
  - `Snapshot { reference, state, channel: RuntimeChannel, logs, origin: LaunchOrigin }` derives `Snapshot::domain()` (and `FullStatusOutput::domain()`) directly from `RuntimeChannel`:
  - `RuntimeChannel::Server { communication: Communication, actual: Channel }`
  - `RuntimeChannel::Node` (always `Channel::Stdin`)
- **`LaunchOrigin` (immutable per run, preserved across respawns)**:
  - `LaunchOrigin::Direct` (default for standalone launches and legacy receipts without an `origin` field).
  - `LaunchOrigin::Cluster { parent, parent_run_id, route }` (set when a Velocity cluster orchestration spawns a direct managed child).
  - Stored as an immutable field on `shim::Runtime`, projected into every `Snapshot` and persisted in `finished.json`; unchanged across `restart_on` respawns.
- **`LiveProcessStatus` & `LiveEndpoints`**: `LiveProcessStatus { pid, uptime_ms, endpoints: LiveEndpoints }` separates Server and Node ports, RCON metadata, and observed sockets by type:
  - `LiveEndpoints::Server { game_port: Option<PlannedPort<ServerPortSource>>, rcon_config: RconEndpointConfig, network: NetworkStatus<ServerObservedEndpoints> }`
  - `LiveEndpoints::Node { proxy_port: Option<PlannedPort<NodePortSource>>, network: NetworkStatus<NodeObservedEndpoints> }`
  - `PlannedPort<S> { port: NonZeroU16, source: S }` uses `ServerPortSource::{Argument, Properties}` and `NodePortSource::{Argument, VelocityToml}`.
  - `NetworkStatus<E>::{Observed { endpoints: E, java_listen }, Unavailable}` pairs `java_listen` with `ServerObservedEndpoints { game_listen, rcon_listen }` or `NodeObservedEndpoints { proxy_listen }`.

## Internal runtime architecture & `RuntimeProfile`

Inside `kacco::shim`, `Bootstrap` receives `PreparedLaunch` with `mode: LaunchMode::{Server { communication }, Node}` and keeps Server and Node runtime paths isolated:

| Component | `Server` variant | `Node` variant |
| --- | --- | --- |
| `GenerationConfiguration` | `Server { endpoints, rcon_settings, configuration_error }` | `Node { endpoints }` |
| `GenerationEndpoints` | `Server { game_port, rcon_config }` | `Node { proxy_port }` |
| `CommandTransport` | `Server { stdin, rcon_settings, configuration_error, connection, ever_connected }` | `Node { stdin }` (dispatches directly to `stdin` with zero RCON code paths) |
| Log dialect (`RuntimeProfile`) | `LogDialect::MinecraftServer` | `LogDialect::Velocity` |
| `CommandPayload::GracefulStop` | Resolves to `"stop"` | Resolves to `"shutdown"` |
| Literal stop recognition (`is_stop_command`) | `stop` / `/stop` | `shutdown` / `/shutdown` / `end` / `/end` (case-insensitive, optional trailing reason) |
| Exit classification | `ExitKind::classify` with scanned crash reports | `ExitKind::classify` with empty crash reports (`exit`, `crash`, `killed_by_kacco`, `killed_by_user`) |

### Receipts (`finished.json` v3)

Durable exit receipts are written as **version 3** (`Receipt { version: 3, snapshot: RunSnapshot }`), where `RunSnapshot { reference, state, channel: RuntimeChannel, logs, origin: LaunchOrigin }` uses `channel` as the single source of truth for the run's `HostDomain`. The receipt reader remains backward-compatible with legacy **v1**, **v2**, and older **v3** receipts (missing `origin` defaults to `LaunchOrigin::Direct`).

### Pre-assigned `run_id` & cluster child shutdown (`cluster-state.json`)

- **`PreparedLaunch::run_id`**: optional caller-supplied run identifier (`1..=128` ASCII `[A-Za-z0-9_-]`) used directly as `Record.reference.run_id` when present; otherwise `shim::spawn_prepared` generates a UUID v4. Before starting a new run, `spawn_prepared` removes any stale `<meta_dir>/run/cluster-state.json` whose `run_id` does not match the new run.
- **`cluster-state.json` v1 (`kacco::shim::cluster_state`)**: single codec for `<meta_dir>/run/cluster-state.json` recording `{ version: 1, run_id, auth_api_url?, children: [{ path, routes, action }], shutdown?: { triggered, dispatched, failures } }` with per-child `ChildStopAction::{Keep, Owned { spawned_run_id }, Always}`.
- **Parent `Node` graceful-shutdown teardown**: when a `Node` shim exits, after publishing `finished.json` and dropping its IPC listener, it runs `finalize_shutdown`: if the exit was triggered by graceful shutdown (`stop_requested` clean exit, or pending `Restarting` / `Draining` cancelled by `@stop` / `GracefulStop` — strictly excluding `KilledByKacco`, `KilledByUser`, and unrequested crashes), it reads its own `cluster-state.json` (never `node.toml`), concurrently dispatches bounded non-blocking `CommandPayload::GracefulStop` IPC commands (`Keep`: skipped; `Owned`: targeted by `spawned_run_id`; `Always`: queried via `full_status` and stopped when `Running` or `Restarting`), atomically writes back `ClusterShutdownReceipt`, and signals `teardown_done` before emitting the final `Exited` snapshot to active `SubscribeStatus` streams.

### First-boot lazy port refresh

When a managed process starts with `argument_port == ArgumentPort::NotSpecified` and its initial planned port is `None` (for example, a newly created Velocity node whose `velocity.toml` does not exist before first launch, or a fresh Minecraft server before `server.properties` is written):

- Subsequent `shim.full_status` queries check `GenerationEndpoints::needs_port_refresh(argument_port)` and lazily re-read the config-file port on a blocking task (`velocity.toml` `bind` port for `Node`, or `server-port` from `server.properties` for `Server`).
- Once a valid port is found, `apply_refreshed_port` fills the live generation's planned port for the remainder of that generation so TCP listening checks match immediately.
- For `Server`, lazy port refresh reads `server-port` only and never mutates `rcon_config` mid-generation.
- Lazy refresh never overrides `ArgumentPort::Specified` and never guesses a port when `ArgumentPort::Unknown` (such as duplicate `-p`/`--port` or unrecognized extra proxy options).

## Structured command payload (`CommandPayload`)

`shim.command` takes `payload: CommandPayload`:

- `CommandPayload::Literal(String)` — single-line command up to 16 KiB without NUL or line breaks.
- `CommandPayload::GracefulStop` — domain-neutral graceful shutdown request used by `stop`, `@stop`, and interactive `Ctrl+C`. The owning Host shim translates it according to its `RuntimeProfile`, keeping shutdown command spelling in one place.

## Host-bound launch overrides (`LaunchOverrides`)

`LaunchInput.overrides` carries domain-neutral overrides (`assignments`, `memory: Option<MemorySpec>`, `shortcuts: Vec<ShortcutOverride>`) so top-level `mcpm launch` can forward CLI options without pre-probing the target Host:

- `LaunchOverrides::bind_server()` binds to `ServerConfig` (`conf.toml`), mapping `memory` to `jvm.heap.initial` / `jvm.heap.maximum`.
- `LaunchOverrides::bind_node()` binds to `NodeConfig` (`node.toml`), mapping `memory` to `jvm.initialHeap` / `jvm.maximumHeap` and explicitly rejecting Minecraft Server-only shortcuts (such as `--world`) and unknown schema paths.

[Backend modules](README.md) · [Workspace & routing](workspace.md) · [Node operations](node/README.md) · [简体中文](../docs-zh/shim.md)
