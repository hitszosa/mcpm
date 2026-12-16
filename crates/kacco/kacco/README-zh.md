# kacco

[English](./README.md) · [Operation 详细文档](./docs-zh/README.md) · [执行层 (`kacco-exec`)](../kacco-exec/README.md) · [守护进程 (`kaccod`)](../kaccod/docs-zh/README.md)

`kacco` 是一个面向 Minecraft 服务端管理、Mod 与依赖分析、内容寻址缓存及 SSH 远程执行的通用无界面 Rust 后端，`mcpm` 是其命令行前端。各类前端（CLI、TUI、GUI、Web 面板或自动化工具）负责参数解析与交互展示，将领域逻辑统一委托给 `kacco`。

## 架构与 Crate 分层

`kacco` 采用单向依赖的分层结构，边界清晰、职责独立：

```text
kacco-rich-macros -> kacco-rich -> kacco-exec -> kacco-lib -> kacco -> { kaccod, mcpm, 其他前端 }
                                                    ^
                                             kacco-lib-macros
```

| Crate | 职责 |
| --- | --- |
| `kacco-rich-macros` | 编译期语义富文本过程宏（`rich!`）。 |
| `kacco-rich` | 无样式语义富文本（`Rich`、`Role`），用于诊断信息、Tip 与广播消息。 |
| `kacco-exec` | 传输无关的 `Operation` 抽象、多路复用字节流 `Session`、`Executor`（本地直调或 SSH 复用连接）、结构化错误树 `ErrorReport` 及本机 `kaccod` 查找。 |
| `kacco-lib-macros` | `kacco-lib` 内部配置过程宏（`#[derive(ConfigFields)]`、`#[derive(ConfigSchema)]`）。 |
| `kacco-lib` | 核心领域库：服务端/客户端识别与启动、Mod/Loader 解析、依赖图、内容寻址缓存、Stash、镜像下载、来源查询与 `AppLayout`。 |
| `kacco` | 高层类型化业务 `Operation`、`registry()`、`BackendConfig`、Workspace Codec、随包产物校验与 Host 侧 Server Shim 运行时。 |
| `kaccod` | 配套守护进程二进制：`kaccod serve`（远端 stdio 执行宿主）、`kaccod link`（按用户复用的 SSH 连接代理）、`kaccod shim`（独立托管 Java 进程的监管器）。 |

### 核心设计保证

- **位置透明执行**：业务 `Operation` 不决定执行位置。`kacco_exec::service::Executor` 在本地直接进程内调用（零序列化，`Target::Local`），在远端经 `kaccod` 通过 SSH 透明转发（`Target::Remote`）。
- **零隐式配置与环境变量副作用**：`kacco` 绝不主动读取用户配置目录或自定义环境变量，由调用方显式注入 `AppLayout` 与 `BackendConfig`。
- **纯 Rust 零外部构建依赖**：直接 `cargo build` 即可编译，无需 Python、自定义 `build.rs` 或构建期环境变量（`crates/kacco/kacco/artifacts.toml` 通过 `include_str!` 直接内嵌）。

## 功能模块（Operation 家族）

全部业务操作位于 `kacco::operations` 下，并在 `kacco::operations::registry()` 中统一注册：

| 模块 | 能力范围 |
| --- | --- |
| `workspace` | 检查本地/远端工作区标记（`Inspect`）、登记远端连接存根（`RegisterRemote`）。 |
| `server` | 服务端信息查询（`info`）、识别与初始化（`init`）、新建服务端（`new`）、就地安装 Mod Loader（`loader`）、元数据升级（`upgrade`）、可分离进程监管与 RCON（`shim`）、Mod 快照（`stash`）。 |
| `mods` | Mod 扫描与元数据（`list`、`info`、`deps`、`digest`）、启用/禁用/删除（`lifecycle`）、依赖图与冲突检查（`dep_graph`）、Modrinth/CurseForge 检索下载（`source`）、缓存联动（`cache`）与备份（`backup`）。 |
| `cache` | 内容寻址 Mod 缓存管理（`Init`、`List`、`Info`、`Import`、`Export`、`Remove`、`Verify`、`RebuildIndex`、`refresh::{Meta, Ident}`）。 |
| `crashreport` | Minecraft 崩溃报告解析与诊断（`Analyse`）。 |
| `debug` | 服务端协调锁调试（`lock::LockServer`）。 |

## 如何接入

### 1. 添加依赖

在 `Cargo.toml` 中引入 `kacco`、`kacco-exec`、`tokio` 和 `anyhow`；仅当需要构造底层领域类型或自定义渲染语义富文本时，再按需引入 `kacco-lib` / `kacco-rich`。

```toml
[dependencies]
anyhow = "1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
kacco = { path = "../path/to/crates/kacco/kacco" }
kacco-exec = { path = "../path/to/crates/kacco/kacco-exec" }
```

### 2. 启动期初始化 `AppLayout` 与 `BackendConfig`

在程序启动阶段完成以下两步显式注入：

1. **`AppLayout`（可选，默认 `"kacco"`）**：
   - 统一决定元数据目录与清单命名（`<root>/.<app>/`、`<app>.json`、`.<app>-cache-init.lock`、默认 Mod 缓存 `~/.<app>/cache/mods` 及客户端默认启动器名称）。
   - 调用 `kacco::config::layout::init(AppLayout::from_app_name("mytool")?)?` 使用自有命名空间；若需与 `mcpm` 共享工作区，传入 `"mcpm"` 即可。
2. **`BackendConfig`**：
   - 通过 `BackendConfig::default()` 或 `BackendConfig::load_dir(&config_dir)?` 构造。
   - 调用 `.with_default_user_agent("mytool/0.1 (+https://example.com)")` 设置调用方回退 HTTP `User-Agent`。当 `download.toml` 未设置 `user_agent` 且调用方也未传入时，所有 HTTP 操作将立即返回 `UserAgentNotSpecified` 错误（运行期回退值绝不落盘）。
   - 如自定义分发 `kaccod` 或随包产物路径，可链式调用 `.with_daemon_executable(path)` 与 `.with_artifacts_dir(dir)`。
   - 调用 `kacco::config::init(config)?` 完成进程级安装（或按异步任务使用 `kacco::config::scope(Arc::new(config), fut)`）。

### 3. 解析目标并通过 `Executor` 调用

- 调用 `kacco::workspace::resolve(path, explicit_connection).await?` 解析本地目录、远端工作区存根或显式 SSH 目标（显式连接优先级最高）。
- 若目标为 `Target::Remote(conn)`，在打开 `Executor` 前为连接补充 `user_agent`（显式 `--ssh` 连接同时补充 `app_name`；经 `workspace::resolve` 解析的远端存根已自动携带非默认 `app_name`）。
- 调用 `Executor::open(target).await?`（或 `Executor::open_with_config(target, &link_config).await?`）创建执行会话。
- 通过 `executor.call::<Op>(input).await?` 执行任意操作；流式操作返回 `StreamingOutput<E>`，用 `stream.next().await` 消费事件。

### 4. 运行期配套文件说明

并非所有功能都需要外部二进制或产物：

| 功能场景 | 运行期额外依赖 | 查找顺序 |
| --- | --- | --- |
| 本地查询 / 初始化 / Mod / 缓存 / 下载 | 无（全部在当前进程内完成） | — |
| 远端 SSH 执行与 `server.shim.*` | `kaccod` 可执行文件 | 1. `BackendConfig.daemon_executable`（Shim）/ 当前程序同目录的 `kaccod`<br>2. `~/.kacco/daemon.path`（Windows 为 `%LOCALAPPDATA%\kacco\daemon.path`）<br>3. `PATH` 中的 `kaccod` |
| `server.loader.add` 与带 Loader 的 `server.new` | `mcloader-injector-agent.jar`（按内嵌 `artifacts.toml` 校验 SHA-256） | 1. `BackendConfig.artifacts_dir`<br>2. 当前程序所在目录<br>3. `daemon_executable` / 查找到的 `kaccod` 所在目录 |

- **本地开发准备随包产物**：执行 `python3 scripts/prepare_artifacts.py target/debug`。
- **双层版本校验（远端 SSH）**：调用方 `Executor` 与本机 `kaccod link` 校验 `kacco_exec::service::control::PROTOCOL_VERSION`；本机 `kaccod link` 与远端 `kaccod serve` 由 `kaccod` 内部自检构建版本，调用方无需介入。

### 5. 错误处理与广播订阅

- `kacco-exec` 通过 `kacco_exec::error::{ErrorReport, RemoteError, CombinedError, contains}` 跨进程完整保留多分支错误树与远端标记。
- 展示给用户时建议使用 `ErrorReport::capture(&err)` 展开 `CombinedError` 与 `TippedError` 建议，并用 `kacco_exec::error::contains::<RemoteError>(&err)` 判断失败是否来自远端。
- 远端镜像版权通知与宿主日志可通过 `executor.subscribe_logs("info".into()).await?` 订阅；本地通知通过 `kacco_exec::broadcast` 监听。

## Rust 最小接入示例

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
    // 1. 可选：设置元数据命名空间（`.mytool/`、`mytool.json`、`~/.mytool/cache/mods`）。
    //    省略时默认使用 `"kacco"`；传入 `"mcpm"` 可与 mcpm 共享工作区。
    config::layout::init(AppLayout::from_app_name("mytool")?)?;

    // 2. 初始化 Host 配置，并注入联网请求的回退 HTTP User-Agent。
    config::init(BackendConfig::default().with_default_user_agent("mytool/0.1"))?;

    // 3. 解析本地目录或远端工作区存根，并打开执行器。
    let (target, path) = workspace::resolve(PathBuf::from("./server"), None).await?;
    let executor = Executor::open(target).await?;

    // 4. 调用类型化 Operation（本地直调或经 kaccod 透明远端执行）。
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

- **显式指定远端 SSH 目标**：将 `None` 替换为 `Some(Connection::new("ssh user@host", None).with_app_name("mytool").with_user_agent("mytool/0.1"))`。
- **流式操作**（如 `RecognizeServer`、`AddLoader`、`SubscribeLogs`）：同样调用 `executor.call::<Op>(input).await?`，再通过 `while let Some(item) = stream.next().await` 消费 `StreamingOutput<E>`。
