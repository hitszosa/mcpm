# Node operations

Node operations 在目标 Host 上管理本机 Velocity 代理节点工作区（`Kind::Node`）。`kacco_lib::local::node` 与 `kacco_lib::local::mc::server` 完全平级、互不引用；共用的 Java 运行时原语沉淀在 `kacco_lib::local::managed` 与 `kacco::shim`（见[托管 Shim 与运行时](../shim.md)）。

## 操作总览

| Operation | 分类 | 输入 | 输出 |
| --- | --- | --- | --- |
| `node.new` | Host | `NewInput::{Prepare, Install}` | `StreamingOutput<NewEvent>` |
| `node.init` | Host | `Initialize { path, metadata, force, no_git, git, full_command, config }` | `StreamingOutput<InitEvent>` |
| `node.init.prepare_remote` | Host | `PrepareRemoteInput { path, no_git, git, full_command }` | `Initialized` |
| `node.info` | Host | `InfoInput { path, full_command }` | `NodeInfo` |
| `node.reload` | Host | `ReloadInput { server, expected_domain, no_start }` | `ReloadOutput` |
| `cluster.resolve_child` | Host | `ResolveChildInput { root, raw, segments }` | `ResolvedClusterChild { target, parent, route }` |
| `status.query` | Host（统一路由） | `StatusQueryInput { server, expected_domain, no_graph }` | `StatusQueryOutput::{Single, Cluster}` |

面向 `Server` 与 `Node` 自动路由的统一检查操作见 [`info`](../workspace.md#统一-host-infooperationsinfoinfo)；托管启动（`shim.launch`，含 `no_cluster` 与 `LaunchEvent::ClusterIssue`）见[托管 Shim 与运行时](../shim.md)。

## `node.new`

基于 PaperMC Fill v3（`kacco_lib::download::velocity`）的两阶段流式 Velocity 创建操作：

| 阶段 | 输入 | 结果 |
| --- | --- | --- |
| **Prepare** | `NewInput::Prepare { path, version, build, mirror_overrides }` | 校验目录不存在或为空（拒绝符号链接），在不写磁盘的前提下解析并固定 `VelocityRelease`，发出 `NewEvent::Prepared { prepared, summary }`。 |
| **Install** | `NewInput::Install { prepared, no_git, git, full_command }` | 解码已冻结的 `download_config` 与 `VelocityRelease`，下载并按 SHA-256 校验 `velocity.jar`，准备 Git，原子提交 `.mcpm/node.json` 与 `node.toml`，写入 `.mcpm/mcpm.json` v2（`"node"`），发出 `NewEvent::Installed(Installed { node, git })`。 |

### 版本与构建解析（`kacco_lib::download::velocity`）

- 查询 PaperMC Fill v3 `projects/velocity` 与 `projects/velocity/versions/{version}/builds`（读取 `downloads["server:default"]`，强制 HTTPS 与 SHA-256 校验），遵循本次调用的 `MirrorOverrides` 与 Host `BackendConfig`。
- `version`：
  - `None` 或 `Some("latest")`：按 Fill v3 版本顺序从新到旧跳过带 `-` 的 `-SNAPSHOT` 版本，优先选择 `STABLE`/`RECOMMENDED` 构建（无稳定构建时按通道优先级回退）。
  - `Some("latest-snapshot")`：包含 `-SNAPSHOT` 版本从新到旧解析最新构建。
  - 精确版本字符串（如 `"4.3.1"`、`"3.5.1"`、`"3.3.0-SNAPSHOT"`、`"1.1.9"`）。
- `build`：`None` 或 `Some("latest")` 选定最高通道优先级下的最新构建；正整数选定该精确构建号。
- `VelocityRelease` 实现 `kacco_lib::local::codec::Codec`，确保 `Prepare` → `Install` 跨阶段固定同一官方地址与 SHA-256 摘要。
- `node.new` 不生成 `velocity.toml` 与 `forwarding.secret`，由 Velocity 首次启动原生创建。

## `node.init` 与 `node.init.prepare_remote`

### `node.init`

将已有本机目录手动登记为 Velocity 节点工作区（`Kind::Node`）：

- 校验 Git 选项，执行 `workspace::require_init_kind(path, Kind::Node)`（即使 `force = true` 也禁止从 `Server` 或 `Remote` 原地转换），并检查既有登记的覆盖许可（`force`）。
- `config: Option<NodeConfigInit>`：
  - `None`：仅发布 `<meta_dir>/node.json`，保留已有 `node.toml` 不动（`NodeConfigAction::Keep`）。
  - `Some(NodeConfigInit { entry, process, jvm_args, proxy_args, overrides, replace_node_toml, preserve_node_toml })`：基于 `node.template.toml` 渲染 `node.toml`，经 `node::config::commit` 原子发布 `.mcpm/node.json` 与 `node.toml`。若 `node.toml` 已存在，必须显式设置 `replace_node_toml`（`--foverride-node` / `-F`）或 `preserve_node_toml`（`--preserve-node`），两者互斥。
- 依次流式发出 `InitEvent::Stage(Phase::{Validating, Writing})` 与 `InitEvent::Initialized(Initialized { node, git, publication })`。
- 获取 `Writer`（`.mcpm/server.lock`），准备 `.mcpm/.gitignore` 与可选 Git，提交 2 文件发布日志后写入清单 v2（`"node"`）。

### `node.init.prepare_remote`

创建指向 Velocity 节点的本机 Remote stub 前的 Host 侧预检：

- 校验目标为已登记的本机 Local Node（`workspace::inspect_node`），在非 `no_git` 时准备 Git，返回 `Initialized { node, git, publication: None }`。
- 本机连接 stub 随后由 Shallow `workspace.register_remote` 写入。

## `node.info`

通过 `workspace::inspect_node` 严格检查 Velocity 节点工作区并返回 `NodeInfo`：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `name`、`path` | `String` | 工作区目录名与 Host 路径 |
| `metadata_version` | `u32` | 当前为 `1` |
| `identity` | `NodeIdentity` | `Velocity { version, build }` 或 `Unrecognized` |
| `configuration` | `ConfigurationFiles` | `{ node_toml: bool }` |
| `velocity_toml` | `VelocityTomlStatus` | `Missing`、`Invalid { reason }` 或 `Loaded(VelocityTomlSummary)` |
| `cluster` | `Option<NodeClusterSummary>` | 从 `node.toml` 静态提取的 `[cluster]` 摘要（`port_range`、`auto_start`、`override_auth`、`on_stop`、`host`、`try_order`、`servers`），不探测进程 |
| `start` | `Option<StartCommand>` | 当 `full_command = true` 且 `node.toml` 存在时填充 |

## Velocity 集群编排（`kacco::cluster`）

当 Velocity 节点的 `node.toml` 配置了 `[cluster]` 且 `shim.launch` 传入 `no_cluster = false` 时，`kacco::cluster` 在目标 Host 单次调用内完成严格单层自治（1-hop）的递归编排后再启动父节点独立 `shim`：

| 模块 | 职责 |
| --- | --- |
| `cluster::port` | 受管子服状态门禁（仅放行稳态 `Running(planned_port)` 与完全停止 `Stopped`，拒绝 `Restarting`/`Stopping`/`Killing` 及无 `planned_port` 的运行实例）、离线确定性端口读取（复用 Server/Node `read_configured_port`）以及基于 `TcpListeners::listening_ports` 的宿主机监听端口快照，供 `auto` 内存扣减挑选端口（零端口锁文件）。 |
| `cluster::launch` | 维护内存递归上下文 `ClusterLaunchCtx { ancestors, used_ports }`，执行零副作用 `ensure_inactive_readonly` 入口门禁、拒绝 `Kind::Remote` 与同层同路径 `port`/`overrideAuth`/`onStop` 冲突、按 4 级优先级键（`(0) 显式端口 Server` → `(1) 显式端口 Node` → `(2) auto Node` → `(3) auto Server`）随到随查处理直接子服、落盘 `sync_velocity_toml` 与 `.mcpm/run/cluster-state.json`（含活跃 `auth_api_url`）、拦截环路（含对已运行子 `Node` 的只读回环检查）、单子服失败不回滚并通过 `LaunchEvent::ClusterIssue` 向上冒泡，同时承载单层 `reload_node` 与面向 `LaunchInput.cluster_child` 的单子服集群感知启动 `launch_cluster_child`。 |
| `cluster::resolve` | 负责 `@route[/subroute...]` 语法解析（`parse_child_selector`）与 Host 侧只读逐跳寻址（`resolve_child`），强制校验沿途所有父级 Velocity 节点均处于 `State::Running`，并拦截不存在路由、非 Node 中间节点、External 路由与环路。 |
| `cluster::graph` | 按需只读 DFS 拓扑图采集器，构建 `ClusterStatusGraph`（`root_path`、`root_loader`、`root_routes`、`children`、`shared_targets`），识别环路（`GraphNodeFlag::Cycle`）、折叠共享 DAG 节点（`GraphNodeFlag::Shared`）、对比 `planned_addr` 与 `velocity.toml` 路由地址判定漂移（`GraphNodeFlag::Drift`），并汇总离线/错误状态、Loader 标识、`spawned_by_parent` 与子服 `LaunchOrigin`。 |
| `cluster::stop` | 面向 `shim.stop`（`StopWaitMode::All`）的并发递归关服等待协调器：消费各层 Velocity `shim` 退出时落盘至 `cluster-state.json` 的 `ClusterShutdownReceipt` 实际派发名单，去重共享 DAG 节点并防环，流式推送 `StopEvent::{Waiting, TargetExited, EscalatingKill}`，在 `--timeout` 下汇总所有未退出子服或并发升级强杀。 |

## `node.reload`

单层 Velocity 节点热重载（`operations::node::reload::Reload`，`ID = "node.reload"`）：

- 严格限定 `HostDomain::Node`（对 Minecraft 服务端工作区返回 `WorkspaceError::DomainMismatch`）。
- **未配 `[cluster]`**：要求代理当前处于 `State::Running`，直接向其 `stdin` 投递 `velocity reload`。
- **配置了 `[cluster]`**：
  - 复用同一套单层规则检查与拉起直接 `[cluster.servers]` 子服（不自动级联 `reload` 已运行的子 Velocity；新拉起的子 Velocity 按常规递归 `launch_node` 启动）。
  - 支持 `no_start = true`（跳过未运行子服，仅复用已运行子服）。
  - 经 `sync_velocity_toml` 更新 `velocity.toml` 与 `.mcpm/cluster-routes.json`，并保护用户手写的非托管路由键。
  - 若父节点当前处于活跃运行态，同步刷新 `.mcpm/run/cluster-state.json`（保留既有 `spawned_run_id` 归属与 `auth_api_url` 并移出已删配置项）；未运行时跳过写运行账本。
  - 若代理处于 `State::Running`，向 `stdin` 投递 `velocity reload` 并返回 `ReloadOutput { server, cluster_configured, proxy_running, reloaded_proxy, routes, issues }`。

## `status.query`

统一 Host 状态查询操作（`operations::status::Query`，`ID = "status.query"`），在保持 `shim.full_status` 严格单实例纯粹性的前提下，以单次 Host 往返完成单实例或集群拓扑状态查询：

- 对 `HostDomain::Server` 传入 `no_graph = true` 时直接报错拒绝。
- 面向 Minecraft 服务端、未配置 `[cluster]` 的 Velocity 节点或 `no_graph = true` 时返回 `StatusQueryOutput::Single(FullStatusOutput)`。
- 面向配置了 `[cluster]` 的 Velocity 节点且 `no_graph = false` 时返回 `StatusQueryOutput::Cluster(ClusterStatusOutput { root, graph })`。

## `kacco_lib::local::node` 模块结构

| 模块 | 职责 |
| --- | --- |
| `local::node`（`mod.rs`） | `NodeWorkspace`（`load`、`inspect`、`create`、`replace`、`save_locked`）、`VELOCITY_JAR = "velocity.jar"`、`inspect_metadata`、`require_current_metadata`。 |
| `local::node::metadata` | `<meta_dir>/node.json` v1 唯一编解码器（`NodeMetadata`、`NodeIdentity::{Velocity { version, build }, Unrecognized}`）。拒绝未知字段、未知类型、空/首尾空白/含 NUL 字符串，以及 `unrecognized` 携带 `version`/`build`。 |
| `local::node::config` | `node.toml` v1 唯一编解码器（`NodeConfig`、`NodeJvm`、`NodeProxy`、复用的 `AuthlibInjector` 及 `config/cluster.rs` 中领域中立的 `ClusterConfig`/`ClusterPortPolicy`/`OnStopPolicy`）、`NodeOverrides`（`ConfigFields`）、基于 `toml_edit` AST 的 `node.template.toml` 渲染器、2 文件原子发布（`commit`）、`prepare_launch_with_defaults`、`preflight_auth`、`describe_with_java` 与冷态确定性端口提取 `read_configured_port`。 |
| `local::node::velocity_toml` | 最小容错只读检查器（`read_summary`、`read_servers`、`read_configured_bind_port`、`read_bind_port`）及统一无损路由同步器（`velocity_toml/sync.rs`：首次缺失时从 JAR 提取 `default-velocity.toml` 并清默认示例 `[servers]`/`[forced-hosts]`、`<meta_dir>/cluster-routes.json` 唯一编解码、大小写不敏感保护非托管键、IPv6 `[host]:port` 格式化及 `WorkspaceLock` 写锁下的 `[servers].try` 收敛落盘）。 |

### `NodeConfig` 校验与发布不变量

- `NodeConfig` 直接复用共享的 `RestartPolicy`（`[[restart_on]]`），不侵入 `local::managed::restart`，仅在 `NodeConfig::validate()` 内静态拒绝 `ExitMatcher::Watchdog` 与 `ExitMatcher::OtherCrash`。
- 省略或注释的可选字段绝不生成隐式 JVM 或代理命令行参数。
- 除非 `jvm.extraArguments` 包含 `--disable-@files`，否则拒绝 `[entry]` 中的实机 Java `@argument` 文件。
- `node::config::commit` 复用共享 `WorkspaceLock`（`.mcpm/server.lock`）与恢复日志（`.mcpm/launch-publication.json`）完成 `.mcpm/node.json` 与 `node.toml` 的 2 文件原子发布。

[Backend 模块](../README.md) · [托管 Shim 与运行时](../shim.md) · [English](../../docs/node/README.md)
