# 安装 Mod 加载器（`mcpm add-loader`）

[English](../../docs/server/add-loader.md)

## `mcpm add-loader`

为已登记的 v5 原版（Vanilla）服务端原地安装 `forge`、`fabric` 或 `neoforge`。创建独立插件服务端核心（`paper`、`purpur`、`folia`、`leaves`）请使用 [`mcpm new --loader <核心>`](new.md)。

```text
mcpm add-loader <LOADER[:VERSION]> [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<LOADER[:VERSION]>` | 目标 Mod 加载器：`forge`、`fabric` 或 `neoforge`，可附 `:<version>`（如 `fabric:0.16.10`） |
| `-s`, `--server <PATH>` | 已登记的原版服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `-L`, `--loader-version <VERSION>` | 精确加载器版本，与内联 `:<version>` 互斥；省略时选择推荐或最新版本 |
| `--mirrors <MIRROR,...>` | 逗号分隔的镜像尝试顺序（如 `bmclapi,mcim,official`） |
| `--mirror-timeout <CONNECT[:READ]>` | 连接与单次响应读取超时（正整数秒），默认 `10:30` |
| `-f`, `--force` | 替换冲突的非原版运行时文件（如已有库文件或旧版 Fabric 启动属性） |
| `--full-command` | 安装完成后显示完整启动命令 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 为当前目录的原版服务端安装最新 Fabric
mcpm add-loader fabric

# 指定服务端目录与 Forge 版本
mcpm add-loader forge --server ./server --loader-version 47.3.0

# 使用内联版本并指定官方源安装 NeoForge
mcpm add-loader neoforge:21.1.72 --server ./server --mirrors official

# 在远端主机上安装 Fabric 并输出 JSON
mcpm --ssh 'ssh user@host' add-loader fabric --server /srv/minecraft --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 终端下展示安装进度、下载动态与转换后摘要；重定向下输出键值对摘要 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下在 `stderr` 显示安装阶段进度与最近下载活动，完成后在 `stdout` 输出更新后的服务端摘要：

```text
server at /srv/mc/server
1.21.4 Fabric 0.16.10
RCON: 25575
RCON password: a****

metadata version 5 · launch.toml configured · conf.toml configured
Start command: java -jar fabric-server-launch.jar nogui

Loader installed successfully.
```

重定向（非终端）下输出键值对格式：

```text
Domain: server
Name: server
Path: /srv/mc/server
Minecraft version: 1.21.4
Metadata version: 5
Loader: fabric 0.16.10 (Fabric)
Configuration: launch.toml=configured, conf.toml=configured
RCON: enabled (port=25575, password=a****)
Start command: java -jar fabric-server-launch.jar nogui
Status: loader_installed
```

#### JSON

结构定义（`ServerSnapshot`、`Remote` 完整定义见 [`mcpm info`](basics.md#json)）：

```ts
type AddLoaderOutput = {
  server: ServerSnapshot; // 默认填充 server.start
  notices: string[];
  remote: Remote | null; // 本机执行时为 null
};
```

示例：

```json
{
  "server": {
    "name": "server",
    "path": "/srv/mc/server",
    "minecraft_version": "1.21.4",
    "metadata_version": 5,
    "loader": {
      "state": "known",
      "kind": "fabric",
      "name": "Fabric",
      "version": "0.16.10"
    },
    "configuration": {
      "launch": true,
      "conf": true
    },
    "rcon": {
      "status": "enabled",
      "port": 25575,
      "masked_password": "a****"
    },
    "start": {
      "directory": "/srv/mc/server",
      "executable": "java",
      "arguments": ["-jar", "fabric-server-launch.jar", "nogui"],
      "windows": false
    }
  },
  "notices": [],
  "remote": null
}
```

### 备注

- **适用条件**：目标服务端需同时满足以下条件（预检未通过时直接返回错误，不改动文件）：
  - 在 `.mcpm/server.json` 中登记为 v5 `Vanilla` 服务端（旧版 v1–v4 登记需先执行 [`mcpm info --upgrade`](basics.md#mcpm-info---upgrade)）。
  - 当前未运行。
  - `launch.toml` 适用于当前主机平台、使用 `-jar` 入口，且原版 JAR 与登记的 Minecraft 版本一致。
  - `process.workingDirectory` 位于服务端目录以内。
- **文件变更范围**：
  - **更新**：`.mcpm/server.json`、`launch.toml`、加载器运行文件（如 `libraries/` 与启动 JAR），以及 Fabric `< 0.12.0` 的 `fabric-server-launcher.properties`（保留原有注释与其他键）。
  - **保留**：`conf.toml`、原版服务端 JAR、已有启动脚本、`eula.txt`、`server.properties`、存档与 `mods/`。`--force` 仅覆盖冲突的非原版运行时文件。
- **镜像与回退**：元数据、安装器 JAR 与安装器内部下载均按 `--mirrors` 顺序尝试并应用 `--mirror-timeout`。单个文件遇到连接超时或 HTTP 错误时自动切换至下一个已配置源。若已配置源均未提供 `.sha1` 校验和，命令在 `stderr` 提示并继续下载。
- **中断处理**：安装器在临时目录 `.mcpm/loader-install/<id>/` 中运行并在完成后清理。发布前按 `Ctrl+C` 或连接断开会终止安装器并清理临时目录，不改动服务端文件；进入发布阶段后会等待提交完成。
