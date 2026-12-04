# `server.loader.add`

Host 侧流式 operation，为已登记的 v5 原版（Vanilla）服务端原地安装 `forge`、`fabric` 或 `neoforge`（拒绝旧版 v1–v4 及非原版服务端，包括插件服务端核心）。

## 输入与结果

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `path` | `PathBuf` | 服务端所在 Host 上的目录路径。 |
| `family` | `InstallerKind` | `forge`、`fabric` 或 `neoforge`。 |
| `loader_version` | `Option<String>` | 精确加载器版本；`None` 表示自动选择当前 Minecraft 版本的推荐或最新版本。 |
| `download_config` | `Option<Vec<u8>>` | 经 `DownloadConfig` codec 编码的下载配置；省略时由 Host 结合 `BackendConfig` 与 `download_overrides` 解析。 |
| `download_overrides` | `DownloadOverrides` | 当 `download_config` 为 `None` 时，叠加到 Host `BackendConfig` 上的单次下载源与超时覆盖。 |
| `force` | `bool` | 允许覆盖冲突的非原版运行产物。 |

返回 `StreamingOutput<AddLoaderEvent>`：

| 事件 | 含义 |
| --- | --- |
| `Stage { stage, message }` | 阶段切换（`preflight`、`resolve`、`download`、`install`、`verify`、`publish`）。 |
| `DownloadProgress { message, received, total }` | 元数据或 installer JAR 下载进度。 |
| `InstallerStarted { sources }` | 传入 installer 代理的有序下载源链。 |
| `InstallerActivity(InstallerActivity)` | installer 运行期的实时下载/回退结构化事件及 stdout 日志行。 |
| `Notice(String)` | 警告或提示信息。 |
| `Completed(Box<ServerInfo>)` | 提交后的服务端摘要（只读 `inspect`，不创建 `mods/`）。 |

## 执行流程

1. **预检**：校验支持静态转发的下载源，按 SHA-256 校验 Host 可执行文件旁的 `mcloader-injector-agent.jar`，检查 `workspace::require_local` 与无活跃 `running.lock`，并快照 `.mcpm/server.json`、`launch.toml`、`conf.toml` 与原版 JAR。若存在未完成的 v1 发布日志，持 `.mcpm/server.lock` 恢复旧配置后报错退出。
2. **解析**：经 `download::loader` 解析并固定 installer 工件。阶段 1–2 不写磁盘（恢复残留发布日志除外）。
3. **下载与安装**：补齐 `.mcpm/.gitignore` 中的 `/loader-install`，创建 `.mcpm/loader-install/<id>/`（含隔离的 `tmp/` 溢写临时目录），下载 installer JAR，复制代理 JAR 到暂存目录，并在断流取消监听下执行 installer，同时流式推送结构化下载事件与 stdout 行。
4. **验证**：按需展开平台参数文件、合并 `launch.toml`（不修改 `conf.toml`），经 `LoaderKind` 验证加载器身份。
5. **发布**：进入不可中断窗口，持 `.mcpm/server.lock` 并确认无活跃 `running.lock`，复检快照与写前冲突后落盘白名单产物，经 `config::commit` 原子提交 `.mcpm/server.json` 与 `launch.toml`。
6. **清理**：删除暂存目录并发送 `Completed(ServerInfo)`。

## 下载源与错误

- **`.sha1` 缺失**：全部已配置源均无法获取 `.sha1` 且未取消时，发出 `Notice` 并跳过校验继续下载；只要获取到校验和，不匹配即失败。
- **多源代理转发与事件订阅**：按顺序收集全部导出 `StaticForwarding` 的配置源（`Tables` 编码为前缀改写表，`Direct` 编码为 `original`），跳过动态源并发出 `Notice`；同步透传连接/读取超时与隔离 `tmp/` 目录，并订阅结构化 stderr 事件（`-Dmcloader.injector.events=stderr`）。单个 HTTP 文件请求失败时由代理自动回退到下一源。
- **安装失败**：非零退出返回携带下载源链与日志尾部的 `InstallerFailed`（结构化事件行已从 `stderr_tail` 过滤，完整原始 stderr 保留于 `reports/`）。

[Server operations](README.md) · [English](../../docs/server/loader.md)
