# Node operations

Node operations 在目标 Host 上管理本机 Velocity 代理节点工作区（`Kind::Node`）。`kacco_lib::local::node` 与 `kacco_lib::local::mc::server` 完全平级、互不引用；共用的 Java 运行时原语沉淀在 `kacco_lib::local::managed` 与 `kacco::shim`（见[托管 Shim 与运行时](../shim.md)）。

## 操作总览

| Operation | 分类 | 输入 | 输出 |
| --- | --- | --- | --- |
| `node.new` | Host | `NewInput::{Prepare, Install}` | `StreamingOutput<NewEvent>` |
| `node.init` | Host | `Initialize { path, metadata, force, no_git, git, full_command, config }` | `StreamingOutput<InitEvent>` |
| `node.init.prepare_remote` | Host | `PrepareRemoteInput { path, no_git, git, full_command }` | `Initialized` |
| `node.info` | Host | `InfoInput { path, full_command }` | `NodeInfo` |

面向 `Server` 与 `Node` 自动路由的统一检查操作见 [`info`](../workspace.md#统一-host-infooperationsinfoinfo)。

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
| `start` | `Option<StartCommand>` | 当 `full_command = true` 且 `node.toml` 存在时填充 |

## `kacco_lib::local::node` 模块结构

| 模块 | 职责 |
| --- | --- |
| `local::node`（`mod.rs`） | `NodeWorkspace`（`load`、`inspect`、`create`、`replace`、`save_locked`）、`VELOCITY_JAR = "velocity.jar"`、`inspect_metadata`、`require_current_metadata`。 |
| `local::node::metadata` | `<meta_dir>/node.json` v1 唯一编解码器（`NodeMetadata`、`NodeIdentity::{Velocity { version, build }, Unrecognized}`）。拒绝未知字段、未知类型、空/首尾空白/含 NUL 字符串，以及 `unrecognized` 携带 `version`/`build`。 |
| `local::node::config` | `node.toml` v1 唯一编解码器（`NodeConfig`、`NodeJvm`、`NodeProxy`）、`NodeOverrides`（`ConfigFields`）、基于 `toml_edit` AST 的 `node.template.toml` 渲染器、经 `local::managed::journal` 的 2 文件原子发布（`commit`）、`prepare_launch_with_defaults` 与 `describe_with_java`。 |
| `local::node::velocity_toml` | 最小容错只读检查器（`read_summary`、`read_bind_port`），仅提取 `bind`/`bind_port`、`player-info-forwarding-mode`、`forwarding-secret-file` 存在状态（`ForwardingSecretStatus::{Present, Missing, OutsideWorkspace}`，含规范路径与符号链接越界检测，绝不读取密钥内容）以及 `[servers]` 子服名与 `try` 顺序。 |

### `NodeConfig` 校验与发布不变量

- `NodeConfig` 直接复用共享的 `RestartPolicy`（`[[restart_on]]`），不侵入 `local::managed::restart`，仅在 `NodeConfig::validate()` 内静态拒绝 `ExitMatcher::Watchdog` 与 `ExitMatcher::OtherCrash`。
- 省略或注释的可选字段绝不生成隐式 JVM 或代理命令行参数。
- 除非 `jvm.extraArguments` 包含 `--disable-@files`，否则拒绝 `[entry]` 中的实机 Java `@argument` 文件。
- `node::config::commit` 复用共享 `WorkspaceLock`（`.mcpm/server.lock`）与恢复日志（`.mcpm/launch-publication.json`）完成 `.mcpm/node.json` 与 `node.toml` 的 2 文件原子发布。

[Backend 模块](../README.md) · [托管 Shim 与运行时](../shim.md) · [English](../../docs/node/README.md)
