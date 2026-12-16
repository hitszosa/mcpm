# `server.new`

## 输入与结果

`server.new` 接受两类输入，返回 `StreamingOutput<NewEvent>`：

| 输入 | 结果 |
| --- | --- |
| `NewInput::Prepare { path, version, mirror_overrides, fetch_eula, rcon_requested, target }` | 只读校验目录、目标版本/构建与 RCON 参数，不写磁盘（`fetch_eula = true` 时同时由 Host 直连拉取 EULA 预览），返回 `NewEvent::Prepared { prepared, eula }`。 |
| `NewInput::Install { prepared, accept_eula, no_git, git, rcon }` | 安装已冻结的准备工件，返回 `Installed { server, git, java_major, rcon, loader_error }`。 |

- `target: NewTarget` 为互斥枚举，从类型层面杜绝非法组合：
  - `NewTarget::Vanilla { loader: Option<LoaderRequest> }`：Mojang 原版服务端，可选附加基于安装器的 Mod 加载器（`forge`、`fabric`、`neoforge`）。
  - `NewTarget::Core(CoreRequest)`：独立服务端核心（`CoreKind::{Paper, Purpur, Folia, Leaves}`）及可选构建号。
- `mirror_overrides`（`MirrorOverrides`）叠加在 Host 的 `BackendConfig`（`backend/download.toml` 与 `backend/mirrors.toml`）之上，提供单次镜像顺序与连接/读取超时覆盖。
- 当 `fetch_eula` 为 `true` 时，`Prepare` 阶段由 Host 构造仅直连官方的 `Downloader`（沿用本次超时与 `user_agent`）拉取 EULA，并在 `NewEvent::Prepared` 中返回 `eula: Some(EulaPreview)`。
- `Prepared` 冻结解析后的 `download_config` 与不透明 `PreparedArtifact`（`Vanilla { release, loader }` 或 `Core { release, rcon_supported, java_major }`），供 `Install` 按已确认工件与镜像配置直接安装而不再重新查询目录。

## 创建行为

- 父目录必须已存在，目标必须不存在或为空目录；拒绝文件和符号链接。
- `Prepare` 不写磁盘，供调用方在安装前完成 EULA 确认。
- `Install` 下载并校验 `server.jar`，执行目标专属初始化，写入 `eula.txt`，按需生成 RCON 配置，准备 Git、发布启动配置，并登记 `.mcpm/server.json`（版本 5）与 `.mcpm/mcpm.json` v2（`"server"`）工作区清单。
- 下载或初始化失败时保留已写入的文件，并在错误中标明失败阶段。

## Mod 加载器（`NewTarget::Vanilla`）

- 指定 `loader` 时，`Prepare` 校验下载源兼容性（镜像源同时校验随包镜像代理）并固定规范化的 `PreparedLoader` 版本。
- 原版创建完成后，`Install` 复用 [`server.loader.add`](loader.md) 流程安装加载器。
- 加载器安装失败时，`Install` 仍返回携带原版 `ServerInfo`、RCON 信息和 `loader_error: Some(...)` 的 `Installed`；流取消则以 `Err` 中止。

## 服务端核心（`NewTarget::Core`）

- `Prepare` 经 `download::core` 解析 `CoreRelease`（`latest` 选定该核心最新正式版 Minecraft 版本，拒绝 `latest-snapshot`），通过 Mojang 元数据判定 RCON 可用性（Mojang 元数据不可达时回退到版本号判断），并冻结 `Core` 工件。
- `Install` 下载并校验核心 JAR 为 `server.jar`，随后静态检查其 Paperclip 原版补丁元数据（`paperclip::inspect_vanilla_patch_target`）。
- 若声明了原版补丁缓存目标，`Install` 在完成配置前通过 `Downloader`（沿用已配置下载源并严格校验 SHA-256）将所需原版服务端 JAR 预置到 Paperclip 预期的相对缓存路径。
- 最终以 `.mcpm/server.json`（版本 5）登记核心身份，不创建 `mods/` 目录。

## RCON

- 适用于原版与服务端核心：`releaseTime` 不早于 `1.9-pre4` 的 Minecraft 版本默认生成 RCON 配置，省略密码时生成 UUID v4。
- 更早版本（如 Paper `1.8.8`）拒绝显式端口或密码（`rcon_requested: true`）；`--no-rcon`（`rcon: None`）仍被接受。
- 返回状态为 `Created { port, password }`、`Disabled` 或 `UnsupportedVersion`。`Created` 返回明文密码供展示，并在 `Debug` 中脱敏。

[Server operations](README.md) · [English](../../docs/server/new.md)
