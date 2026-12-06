# `mcpm new`

在新目录或空目录创建 Minecraft 服务端：支持原版服务端（可选立即安装 Mod 加载器）或独立服务端核心（`paper`、`purpur`、`folia`、`leaves`）。创建 Velocity 代理节点请使用 [`mcpm node new`](../node/setup.md#mcpm-node-new)。

```text
mcpm new [OPTIONS] [DIR_PATH]
```

## 参数和选项

| 参数或选项 | 说明 |
| --- | --- |
| `[DIR_PATH]` | 目标目录，默认 `.`。必须不存在或为空目录，且父目录已存在；不接受文件和符号链接。 |
| `-v`, `--version <VERSION>` | Minecraft 版本 ID、`latest` 或 `latest-snapshot`。默认 `latest`。原版与 Mod 加载器下 `latest` 为 Mojang 最新正式版且支持 `latest-snapshot`；服务端核心下 `latest` 解析为该核心已发布的最新正式版 Minecraft 版本，拒绝 `latest-snapshot`。 |
| `-l`, `--loader <LOADER[:VERSION]>` | 可选 Mod 加载器（`forge`、`fabric`、`neoforge`）或独立服务端核心（`paper`、`purpur`、`folia`、`leaves`），可附带 `:<version>`（加载器版本或核心构建号）。 |
| `-L`, `--loader-version <VERSION>` | 精确加载器版本或核心构建号。需配合 `--loader`，与内联 `:<version>` 互斥。 |
| `--mirrors <MIRROR1,MIRROR2,...>` | 按顺序尝试的镜像/下载源：`bmclapi`、`mcim`、`official`（或 `backend/mirrors.toml` 中的自定义镜像）。显式传入时替换 Host 配置的默认顺序（初始为 `bmclapi,mcim,official`）。 |
| `--mirror-timeout <CONNECT[:READ]>` | 正整数秒。仅填 `CONNECT` 时 `READ` 为其 3 倍；默认 `10:30`。`READ` 针对单次响应读取，而非整个下载时长。 |
| `-e`, `--eula` | 拉取当前 Minecraft EULA 并提示确认，默认拒绝。 |
| `--rcon-port <PORT>` | 生成的 RCON 端口，默认 `25575`。 |
| `--rcon-password <PASSWORD>` | RCON 密码。省略时在服务端主机生成随机 UUID/GUID，创建完成后显示。 |
| `-R`, `--no-rcon` | 不生成 `server.properties`。与 `--rcon-port`、`--rcon-password` 互斥。 |
| `-G`, `--no-git` | 跳过服务端主机上的 Git 检查与仓库创建。 |
| `-g`, `--git` | 确保服务端目录自身存在 Git 仓库。与 `--no-git` 互斥。 |
| `--full-command` | 安装后显示完整启动命令。 |

## 示例

```sh
mcpm new ./server --version 1.20.1
mcpm new ./server --version 1.21.1 --loader fabric
mcpm new ./server --version 1.20.1 --loader forge:47.3.0 --eula
mcpm new ./server --loader paper --eula
mcpm new ./server --version 1.21.4 --loader purpur:2416
mcpm new ./server --version 1.20.1 --mirrors official --mirror-timeout 5:20
mcpm --ssh 'ssh user@host' new /srv/minecraft --version 1.21.1 --loader neoforge
```

## 生成的文件

```text
server/
├── server.jar          # 原版服务端或独立服务端核心 JAR
├── cache/              # 预置的 Paperclip 原版补丁缓存（服务端核心声明时生成）
├── eula.txt            # EULA 状态
├── server.properties   # RCON 配置（1.9-pre4+，未指定 --no-rcon 时）
├── launch.toml         # 启动入口
├── conf.toml           # 用户配置（默认开启 nogui）
└── .mcpm/
    ├── server.json     # 服务端身份登记（版本 5）
    └── mcpm.json       # 工作区登记（版本 2，type: "server"）
```

- **Mod 加载器（`forge`、`fabric`、`neoforge`）**：在新建的原版服务端上继续安装加载器，写入运行所需文件（如 `libraries/` 与启动 JAR），并更新 `.mcpm/server.json` 和 `launch.toml`。
- **服务端核心（`paper`、`purpur`、`folia`、`leaves`）**：直接下载校验后的核心 JAR 为 `server.jar` 并写入 `.mcpm/server.json`，不创建 `mods/` 目录。

下载或初始化中途失败时，已写入的文件会留在目录中。

## Mod 加载器

- 指定 `--loader <forge|fabric|neoforge>` 时，加载器版本和下载源在 `--eula` 确认前完成校验，此阶段不写磁盘。
- 原版创建并登记完成后，加载器安装沿用 [`mcpm add-loader`](add-loader.md) 的隔离安装、镜像和中断行为。
- 若原版创建成功但加载器安装失败，原版服务端保持完整可用，stderr 输出错误和 `mcpm add-loader` 重试命令，进程以非零状态退出。

## 服务端核心

支持以下独立服务端核心：`paper`、`purpur`、`folia`、`leaves`。

- **版本与构建解析**：在 `--eula` 确认前完成解析与校验，此阶段不写磁盘。
  - `--version latest`（默认）解析为该核心已发布的最新正式版 Minecraft 版本（上游声明当前版本时优先采用）；传入 `latest-snapshot` 时报错拒绝。
  - 省略构建号（或传入 `:latest`）时，按该核心的发布通道偏好选择对应 Minecraft 版本的最新构建；指定构建号（通过 `:<build>` 或 `--loader-version <build>`）时须为正整数。
- **完整性校验**：核心 JAR 落盘前按上游摘要校验（Paper、Folia、Leaves 校验 SHA-256；Purpur 校验官方 MD5）。
- **Paperclip 原版缓存预置**：`server.jar` 下载完成后，mcpm 静态检查其 Paperclip 元数据；若声明了原版服务端依赖，则按配置的 `--mirrors` 顺序下载并通过 SHA-256 校验，预置到 Paperclip 预期的相对缓存路径，避免首次开服时直连 Mojang 下载。
- **不创建 `mods/` 目录**：插件服务端核心不会创建 `mods/` 目录。

## RCON

原版（含 Mod 加载器）与服务端核心遵循相同的 RCON 规则：发布时间不早于 `1.9-pre4` 的 Minecraft 版本默认在 `server.properties` 中写入 RCON 配置：

```properties
enable-rcon=true
rcon.port=25575
rcon.password=<生成的随机 UUID>
```

- 更早版本（例如 Paper `1.8.8`）显式指定 `--rcon-port` 或 `--rcon-password` 会在版本校验阶段报错；`--no-rcon` 可正常使用。
- Unix 下生成的 `server.properties` 仅限当前用户读写。
- 创建结果会显示完整 RCON 密码，注意保护终端记录或重定向输出。

## EULA

- mcpm 先完成 Minecraft 版本（及可选 `--loader`）校验，再由执行主机拉取 <https://www.minecraft.net/en-us/eula>。
- EULA 始终直连 `www.minecraft.net`（使用 `--mirror-timeout`），不受 `--mirrors` 限制。
- 输入 `y` 或 `yes`（不区分大小写）写入 `eula=true`，其余输入取消创建。
- 未指定 `--eula` 时写入 `eula=false`。
- `--eula` 需要交互终端，与 `--raw` 互斥。

## 远端执行与 Git

默认在本机创建。传入 `--ssh` 时，目录检查、版本解析、EULA 拉取、下载、Paperclip 缓存预置、加载器安装、Git 和登记均在远端主机执行，沿用本次的 `--mirrors` 与 `--mirror-timeout`；交互式 EULA 确认仍在本机进行。

默认复用目标或上级目录的 Git 仓库，无仓库时在服务端目录初始化。Git 细节见 [`init`](basics.md#git)，通用选项与输出模式见 [README](../README.md)。
