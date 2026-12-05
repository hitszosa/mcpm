# `mcpm add-loader`

为已登记的 v5 原版（Vanilla）服务端原地安装 `forge`、`fabric` 或 `neoforge`。`add-loader` 不接受独立服务端核心（`paper`、`purpur`、`folia`、`leaves`）；请改用 [`mcpm new --loader <核心>`](new.md) 创建新服务端。

```text
mcpm add-loader <LOADER[:VERSION]> [OPTIONS]
```

## 参数和选项

| 参数或选项 | 说明 |
| --- | --- |
| `<LOADER[:VERSION]>` | Mod 加载器（`forge`、`fabric`、`neoforge`），可附带 `:<version>`（如 `fabric:0.16.10`）。独立服务端核心（`paper`、`purpur`、`folia`、`leaves`）会被拒绝。 |
| `-s`, `--server <PATH>` | 已登记的原版服务端目录，默认 `.`。 |
| `-L`, `--loader-version <VERSION>` | 精确加载器版本，与内联 `:<version>` 互斥。省略时选择当前 Minecraft 版本的推荐或最新版本。 |
| `--mirrors <MIRROR1,MIRROR2,...>` | 按顺序使用的镜像/下载源：`bmclapi`、`mcim`、`official`（或 `backend/mirrors.toml` 中的自定义镜像）。可重复传入或逗号分隔，替换 Host 配置的默认顺序（初始为 `bmclapi,mcim,official`）。 |
| `--mirror-timeout <CONNECT[:READ]>` | 正整数秒。仅填 `CONNECT` 时 `READ` 为其 3 倍；默认 `10:30`。作用于元数据、installer JAR 与 installer 内部多源下载。 |
| `-f`, `--force` | 替换冲突的非原版运行时文件（如已有库文件或旧版 Fabric 启动属性）。 |
| `--full-command` | 安装后显示完整启动命令。 |

## 示例

```sh
mcpm add-loader fabric
mcpm add-loader forge --server ./server --loader-version 47.3.0
mcpm add-loader neoforge:21.1.72 --server ./server --mirrors official
mcpm --ssh 'ssh user@host' add-loader fabric --server /srv/minecraft
```

## 适用条件

目标服务端需同时满足：

- 在 `.mcpm/server.json` 中登记为 v5 `Vanilla` 服务端（模组端、插件核心、Unrecognized 与旧版 v1–v4 登记均会被拒绝；旧版登记需先执行 `mcpm info --upgrade` 升级）。
- 当前未运行。
- `launch.toml` 适用于当前主机平台（或平台无关），使用 `-jar` 入口，且指向的原版 JAR 与登记的 Minecraft 版本一致。
- `process.workingDirectory` 位于服务端目录以内。

不满足条件时在预检阶段直接报错，不写磁盘。若检测到上次中断的配置发布日志，mcpm 会恢复旧配置并退出，检查后可重试。

## 文件变更与中断处理

| 范围 | 行为 |
| --- | --- |
| 更新 | `.mcpm/server.json`、`launch.toml`、加载器运行文件（如 `libraries/` 与启动 JAR），以及 Fabric `< 0.12.0` 的 `fabric-server-launcher.properties`（保留原有注释和其他键）。 |
| 保持不变 | `conf.toml`、原版服务端 JAR、旧启动脚本、`eula.txt`、`server.properties`、存档与 `mods/`。 |
| 暂存目录 | installer 在 `.mcpm/loader-install/<id>/` 中运行（自动加入 `.mcpm/.gitignore`），结束后清理。 |

- `--force` 仅允许覆盖冲突的非原版运行时文件，不放宽适用条件，也不会覆盖原版 JAR。
- 发布开始前收到中断（`Ctrl-C` 或 SSH 断开）会立即终止 installer 进程树并清理暂存目录，不改动服务端文件；进入发布阶段后会等待配置提交完成。

## 下载源与镜像

- **元数据与 installer JAR**：按 `--mirrors` 顺序依次尝试并应用 `--mirror-timeout`。若所有配置源均无法提供 `.sha1` 校验和（例如仅用 `--mirrors bmclapi`），mcpm 会在 stderr 发出警告并跳过校验继续下载。
- **installer 内部下载**：通过随 `mcpm` / `kaccod` 分发的代理按 `--mirrors` 中所有兼容源的顺序执行：
  - 单个文件遇到连接错误、超时、HTTP `4xx`/`5xx` 或传输截断时，自动回退到下一个已配置源。
  - 直连源（`official`）同样以直通模式经代理运行，以统一上报实时下载文件步骤。
  - 若代理文件缺失或损坏，可运行 `mcpm-tools debug validate` 检查或重新安装。

## 输出与执行位置

- **Console**：交互终端上运行 installer 时，在主进度条下方显示 4 行动态日志（前 3 行为最近下载与切源回退的文件，第 4 行以暗色显示最新 stdout 日志行）。完成后显示更新后的服务端摘要（与 `info`、`init`、`new` 一致，支持 `--full-command`）。进度、警告和错误输出到 stderr。
- **Raw**（`--raw` 或 stdout 重定向）：输出 6 列服务端快照 TSV（`name`、`path`、`mc_version`、`loader`、`loader_version`、`command`）。远端目标前置 `remote_path`、脱敏后的 `remote_ssh` 和 `remote_daemon` 3 列。

默认在本机执行，目标为 Remote workspace 或传入 `--ssh` 时经远端 `kaccod` 执行。通用选项与输出模式见 [README](../README.md)。
