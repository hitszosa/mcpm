# 托管 Shim 与运行时

`kacco::shim`、`kacco::operations::shim` 与 `kacco_lib::local::managed` 构成领域中立的托管 Java 运行时基础设施，由 Minecraft 服务端（`HostDomain::Server`）与 Velocity 节点（`HostDomain::Node`）共同复用，并在两者存在差异的边界统一使用强类型双变体枚举（`Server` / `Node`）隔离。

## 中立基础库（`kacco_lib::local::managed`）

| 模块 | 职责 |
| --- | --- |
| `managed::authlib_injector` | 工作区本地 `authlib-injector` JAR 托管（`JarPolicy`、`Event`、`prepare_with_progress`、独立锁/暂存/SHA-256 校验发布）、重复 `-javaagent:` 冲突检查与共享 `AuthlibInjector` / `FeatureOption` 配置模型。 |
| `managed::process` | `JavaProcess`、`ProcessTree`、`LaunchExit`、`LaunchPlan`、`Stage`、`PrepareEvent`、`JavaConfig`、`ArgumentPort`（含合并扫描 `proxy.port` 与 `proxy.extraArguments` 并在出现重复 `-p`/`--port` 或未识别选项时返回 `ArgumentPort::Unknown` 的 `velocity_argument_port`）与 `network::TcpListeners`。 |
| `managed::jvm` | 共享配置模式原语：`Java`、`Platform`、`Process`、`Arguments`、`Collector`（`serial`、`parallel`、`g1`、`zgc`、`shenandoah`、`epsilon`）及字符串/参数校验函数。 |
| `managed::overrides` | 泛型强类型配置覆盖框架（`ConfigFields`、`ConfigurationOverrides<C>`、`ConfigurationShortcut`），分别实例化于 `ServerConfig` 与 `NodeConfig`。 |
| `managed::journal` | 共享工作区锁（`<meta_dir>/server.lock` 上的 `WorkspaceLock`）与多文件原子发布/恢复日志引擎（`<meta_dir>/launch-publication.json`）。 |
| `managed::restart` | 条件自动重启策略（`RestartPolicy`、`SimpleRule`、`BackoffRule`、`CustomRule` CEL 引擎、`ExitKind`、`ExitMatcher`、`RestartHistory`）。 |
| `managed::log` | ANSI/回车清洗、控制台日志头解析（`parse_header`）及按 `LogDialect` 分支的增量扫描器 `ConsoleLogScanner`。 |

### 日志方言（`LogDialect`）

| 方言 | 就绪里程碑（`Done`） | 停机里程碑（`Stopping`） | 区块生成与崩溃报告 |
| --- | --- | --- | --- |
| `LogDialect::MinecraftServer` | `Done (<time>s)! For help, type "help"`（兼容旧版 `or "?"`） | `Stopping server` | 识别 `Preparing spawn area: <N>%` 与 `This crash report has been saved to:` |
| `LogDialect::Velocity` | `Done (<time>s)!`（支持整数或 `.`/`,` 小数秒，如 `Done (1s)!`、`Done (0.52s)!`） | `Shutting down the proxy...` | 不扫描（无区块预生成与 Minecraft 崩溃报告） |

## Host Shim 操作（`kacco::operations::shim`）

非启动类 Shim 操作均接受 `expected_domain: Option<HostDomain>`（顶层自动路由传入 `None`，由目标 Host 经 `workspace::resolve_host_domain` 单次解析；显式 `node` 子命令传入 `Some(HostDomain::Node)`，命中服务端工作区时返回 `WorkspaceError::DomainMismatch`）。`shim.launch` 通过 `LaunchTarget` 同时表达路由模式与领域专属参数：

| Operation | 输入 | 输出 |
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

### 启动目标与领域选项（`LaunchTarget`、`AuthLaunchOptions` 与 `ServerLaunchOptions`）

- **`AuthLaunchOptions`**：位于 `LaunchInput` 上、由 Minecraft 服务端与 Velocity 节点共同复用的认证/镜像启动选项，包括 `auth_jar_policy`（`--auth-jar-policy`）与 `mirror_overrides`（`--mirrors` / `--mirror-timeout`）。
- **`ServerLaunchOptions`**：收口 Minecraft 服务端专属启动参数，包括 `communication` 与 `require_rcon_support`。
- **`LaunchTarget`**：
  - `LaunchTarget::Auto { server_options }`（`expected_domain() == None`）：供顶层 `mcpm launch` 使用；在目标 Host 解析领域，当解析结果为 `HostDomain::Node` 时显式拒绝所有非空服务端专属选项（`communication` 与 `require_rcon_support`）。
  - `LaunchTarget::Server { options }`（`expected_domain() == Some(HostDomain::Server)`）：显式 Minecraft 服务端启动。
  - `LaunchTarget::Node`（`expected_domain() == Some(HostDomain::Node)`）：显式 Velocity 节点启动，从类型层面无法携带服务端专属选项。

### 强类型状态、通道与端点模型

各类状态与启动响应严格按领域建模，不重复冗余存储领域标记：

- **`State` 与 `RuntimeState`**：`State::Running { runtime }` 与 `State::Stopping { runtime }` 携带按领域分型的 `RuntimeState`：
  - `RuntimeState::Server { stage: ServerStage, rcon: RconStatus }`
  - `RuntimeState::Node { stage: NodeStage }`（`Starting`、`Done`、`Stopping`、`Exited`）
- **`RuntimeChannel`（`Snapshot::domain()` 唯一真相）**：
  - `Snapshot { reference, state, channel: RuntimeChannel, logs, origin: LaunchOrigin }` 通过 `RuntimeChannel` 唯一派生 `Snapshot::domain()`（以及 `FullStatusOutput::domain()`）：
  - `RuntimeChannel::Server { communication: Communication, actual: Channel }`
  - `RuntimeChannel::Node`（固定走 `Channel::Stdin`）
- **`LaunchOrigin`（单次运行不可变，自动重启期间保持不变）**：
  - `LaunchOrigin::Direct`（默认，CLI 直接启动及不含 `origin` 字段的旧版收据）。
  - `LaunchOrigin::Cluster { parent, parent_run_id, route }`（由 Velocity 集群编排拉起直接受管子服时写入）。
  - 作为不可变字段保存在 `shim::Runtime`，随每次 `Snapshot` 返回并持久化至 `finished.json`；`restart_on` 多次 respawn 期间与 `run_id` 一同恒定不变。
- **`LiveProcessStatus` 与 `LiveEndpoints`**：`LiveProcessStatus { pid, uptime_ms, endpoints: LiveEndpoints }` 按类型拆分服务端与节点的端口、RCON 配置及套接字观测结果：
  - `LiveEndpoints::Server { game_port: Option<PlannedPort<ServerPortSource>>, rcon_config: RconEndpointConfig, network: NetworkStatus<ServerObservedEndpoints> }`
  - `LiveEndpoints::Node { proxy_port: Option<PlannedPort<NodePortSource>>, network: NetworkStatus<NodeObservedEndpoints> }`
  - `PlannedPort<S> { port: NonZeroU16, source: S }` 分别使用 `ServerPortSource::{Argument, Properties}` 与 `NodePortSource::{Argument, VelocityToml}`。
  - `NetworkStatus<E>::{Observed { endpoints: E, java_listen }, Unavailable}` 将 `java_listen` 与 `ServerObservedEndpoints { game_listen, rcon_listen }` 或 `NodeObservedEndpoints { proxy_listen }` 组合返回。

## 内部运行时架构与 `RuntimeProfile`

在 `kacco::shim` 内部，`Bootstrap` 接收携带 `mode: LaunchMode::{Server { communication }, Node}` 的 `PreparedLaunch`，并将服务端与节点路径彻底隔离：

| 组件 | `Server` 变体 | `Node` 变体 |
| --- | --- | --- |
| `GenerationConfiguration` | `Server { endpoints, rcon_settings, configuration_error }` | `Node { endpoints }` |
| `GenerationEndpoints` | `Server { game_port, rcon_config }` | `Node { proxy_port }` |
| `CommandTransport` | `Server { stdin, rcon_settings, configuration_error, connection, ever_connected }` | `Node { stdin }`（直投 `stdin`，零 RCON 代码路径） |
| 日志方言（`RuntimeProfile`） | `LogDialect::MinecraftServer` | `LogDialect::Velocity` |
| `CommandPayload::GracefulStop` | 解析为 `"stop"` | 解析为 `"shutdown"` |
| 显式停机指令识别（`is_stop_command`） | `stop` / `/stop` | `shutdown` / `/shutdown` / `end` / `/end`（大小写不敏感，允许附加原因参数） |
| 退出分类 | `ExitKind::classify` 结合崩溃报告扫描结果 | `ExitKind::classify` 传入空崩溃报告列表（`exit`、`crash`、`killed_by_kacco`、`killed_by_user`） |

### 退出收据（`finished.json` v3）

持久化退出收据写入 **版本 3**（`Receipt { version: 3, snapshot: RunSnapshot }`），其中 `RunSnapshot { reference, state, channel: RuntimeChannel, logs, origin: LaunchOrigin }` 以 `channel` 作为该次运行 `HostDomain` 的唯一真相；读取端向后兼容旧版 **v1**、**v2** 以及不含 `origin` 字段的既有 **v3** 收据（缺省反序列化为 `LaunchOrigin::Direct`）。

### 预指定 `run_id` 与集群子服关服账本（`cluster-state.json`）

- **`PreparedLaunch::run_id`**：支持调用方预指定 `1..=128` 字节的安全 ASCII（`[A-Za-z0-9_-]`）运行标识并直接作为 `Record.reference.run_id`；省略时仍由 `shim::spawn_prepared` 生成 UUID v4。启动新运行前，`spawn_prepared` 会清理 `run_id` 不匹配的过期 `<meta_dir>/run/cluster-state.json`。
- **`cluster-state.json` v1（`kacco::shim::cluster_state`）**：`<meta_dir>/run/cluster-state.json` 的唯一编解码入口，记录 `{ version: 1, run_id, auth_api_url?, children: [{ path, routes, action }], shutdown?: { triggered, dispatched, failures } }`，单条子服动作为 `ChildStopAction::{Keep, Owned { spawned_run_id }, Always}`。
- **父 `Node` 主动关服收尾**：`Node` shim 退出时在发布 `finished.json` 并释放监听套接字（`drop(listener)`）后执行 `finalize_shutdown`：若属于主动关服（`stop_requested` 导致的正常退出，或通过 `@stop`/`GracefulStop` 取消了待执行的 `Restarting`/`Draining`，严格排除 `KilledByKacco`、`KilledByUser` 及未触发主动关服的异常崩溃退出），则读取本运行的 `cluster-state.json`（绝不读取 `node.toml`），并发向直接子服投递带短超时的单次非阻塞 `CommandPayload::GracefulStop`（`Keep` 跳过；`Owned` 仅匹配 `spawned_run_id`；`Always` 查 `full_status` 并在 `Running`/`Restarting` 时投递），随后将 `ClusterShutdownReceipt` 原子写回 `cluster-state.json` 并释放 `teardown_done` 信号，最后才向已建立的 `SubscribeStatus` 连接推送最终 `Exited` 帧。

### 首次启动惰性端口刷新

当托管实例以 `argument_port == ArgumentPort::NotSpecified` 启动且初始计划端口为 `None` 时（例如新建 Velocity 节点首次启动前尚无 `velocity.toml`，或新建 Minecraft 服务端尚未生成 `server.properties`）：

- 后续 `shim.full_status` 调用会检查 `GenerationEndpoints::needs_port_refresh(argument_port)`，在阻塞任务中只读重查配置文件端口（`Node` 读取 `velocity.toml` 的 `bind` 端口；`Server` 读取 `server.properties` 的 `server-port`）。
- 读到有效端口后，通过 `apply_refreshed_port` 回填当前运行代次的计划端口，使后续 TCP 监听核验立即生效。
- 对 `Server` 而言，惰性刷新仅读取 `server-port`，绝不在运行代次中途改写 `rcon_config`。
- 惰性刷新绝不覆盖 `ArgumentPort::Specified`，在 `ArgumentPort::Unknown`（如重复 `-p`/`--port` 或未识别附加代理选项）时也绝不猜测端口。

## 结构化命令载荷（`CommandPayload`）

`shim.command` 接收 `payload: CommandPayload`：

- `CommandPayload::Literal(String)`：单行文本命令（不超过 16 KiB，不含 NUL 与换行）。
- `CommandPayload::GracefulStop`：用于 `stop`、`@stop` 与交互 `Ctrl+C` 的领域中立优雅停机请求，由目标 Host 上的 Shim 按 `RuntimeProfile` 唯一映射为 `"stop"` 或 `"shutdown"`。

## Host 侧延迟绑定的启动覆盖（`LaunchOverrides`）

`LaunchInput.overrides` 以领域中立形式携带覆盖参数（`assignments`、`memory: Option<MemorySpec>`、`shortcuts: Vec<ShortcutOverride>`），使顶层 `mcpm launch` 无需预先探测目标类型即可转发 CLI 参数：

- `LaunchOverrides::bind_server()` 绑定到 `ServerConfig`（`conf.toml`），将 `memory` 映射至 `jvm.heap.initial` / `jvm.heap.maximum`。
- `LaunchOverrides::bind_node()` 绑定到 `NodeConfig`（`node.toml`），将 `memory` 映射至 `jvm.initialHeap` / `jvm.maximumHeap`，并显式拒绝 Minecraft 服务端专属快捷选项（如 `--world`）及未知字段路径。

[Backend 模块](README.md) · [工作区与自动路由](workspace.md) · [Node operations](node/README.md) · [English](../docs/shim.md)
