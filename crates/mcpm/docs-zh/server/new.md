# 创建服务端（`mcpm new`）

[English](../../docs/server/new.md)

## `mcpm new`

在新目录或空目录中创建 Minecraft 服务端，支持原版服务端（可选立即安装 `forge`、`fabric`、`neoforge`）或独立插件服务端核心（`paper`、`purpur`、`folia`、`leaves`）。创建 Velocity 代理节点请使用 [`mcpm node new`](../node/new.md#mcpm-node-new)。

```text
mcpm new [OPTIONS] [DIR_PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[DIR_PATH]` | 目标目录，默认 `.`（需不存在或为空目录，且父目录已存在） |
| `-v`, `--version <VERSION>` | Minecraft 版本 ID、`latest`（默认）或 `latest-snapshot`（原版与 Mod 加载器可用） |
| `-l`, `--loader <LOADER[:VERSION]>` | Mod 加载器（`forge`、`fabric`、`neoforge`）或插件核心（`paper`、`purpur`、`folia`、`leaves`），可附 `:<version>` |
| `-L`, `--loader-version <VERSION>` | 精确加载器版本或核心构建号，需配合 `--loader`，与内联 `:<version>` 互斥 |
| `--mirrors <MIRROR,...>` | 逗号分隔的下载源尝试顺序（如 `bmclapi,mcim,official`） |
| `--mirror-timeout <CONNECT[:READ]>` | 连接与单次响应读取超时（正整数秒），默认 `10:30` |
| `-e`, `--eula` | 拉取当前 Minecraft EULA 并提示确认（仅终端 Console 可用，与 `--json` 互斥） |
| `--rcon-port <PORT>` | 生成的 RCON 端口，默认 `25575` |
| `--rcon-password <PASSWORD>` | RCON 密码；省略时生成随机 UUID 并在结果中显示 |
| `-R`, `--no-rcon` | 跳过 RCON `server.properties` 生成，与 `--rcon-port`、`--rcon-password` 互斥 |
| `-g`, `--git` | 确保服务端目录自身包含 Git 仓库，与 `--no-git` 互斥 |
| `-G`, `--no-git` | 跳过 Git 检查与仓库创建，与 `--git` 互斥 |
| `--full-command` | 创建完成后显示完整启动命令 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 创建指定版本的原版服务端
mcpm new ./server --version 1.21.4

# 创建 Fabric 服务端
mcpm new ./server --version 1.21.4 --loader fabric

# 创建指定 Forge 版本并交互确认 EULA
mcpm new ./server --version 1.20.1 --loader forge:47.3.0 --eula

# 创建最新正式版 Paper 服务端
mcpm new ./server --loader paper --eula

# 创建指定构建号的 Purpur 服务端
mcpm new ./server --version 1.21.4 --loader purpur:2416

# 指定下载源与超时
mcpm new ./server --version 1.21.4 --mirrors official --mirror-timeout 5:20

# 在远端主机上直接创建 NeoForge 服务端并输出 JSON
mcpm --ssh 'ssh user@host' new /srv/minecraft --version 1.21.1 --loader neoforge --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 终端下展示下载进度、服务端摘要与提示；重定向下输出键值对摘要 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象（含完整 RCON 凭据与可选 `loader_error`） |

### 输出格式

#### Console

终端下在 `stdout` 输出 Git 结果、服务端摘要与状态：

```text
Created Git repository at /srv/mc/server

server at /srv/mc/server
1.21.4 Fabric 0.16.10
RCON: 25575
RCON password: a****

metadata version 5 · launch.toml configured · conf.toml configured
Start command: java -jar fabric-server-launch.jar nogui

Server created successfully.
```

同时在 `stderr` 输出 RCON 完整凭据与未同意 EULA 时的提醒：

```text
Successfully configured RCON.
RCON port: 25575
RCON password: a1b2c3d4-e5f6-4789-abcd-ef0123456789
Minecraft EULA has not been accepted. Review `https://www.minecraft.net/en-us/eula` and edit the server's `eula.txt` before launching.
```

重定向（非终端）下 `stdout` 输出键值对格式（原版成功但 Mod 加载器失败时为 `Status: created_vanilla_loader_failed`）：

```text
Git: created (/srv/mc/server)
Domain: server
Name: server
Path: /srv/mc/server
Minecraft version: 1.21.4
Metadata version: 5
Loader: fabric 0.16.10 (Fabric)
Configuration: launch.toml=configured, conf.toml=configured
RCON: enabled (port=25575, password=a****)
Start command: java -jar fabric-server-launch.jar nogui
Status: created
```

#### JSON

结构定义（`ServerSnapshot`、`Remote` 完整定义见 [`mcpm info`](basics.md#json)）：

```ts
type NewOutput = {
  server: ServerSnapshot; // 默认填充 server.start
  git: {
    status: "created" | "existing";
    path: string;
  } | null; // 传入 --no-git 时为 null
  java_major: number | null;
  eula_accepted: boolean;
  rcon: {
    status: "created" | "disabled" | "unsupported_version";
    port: number | null;
    password: string | null; // status 为 "created" 时包含明文密码
  };
  notices: string[];
  loader_error: ErrorDetail | null; // 原版成功但 Mod 加载器失败时填充
  remote: Remote | null; // 本机执行时为 null
};

type ErrorDetail = {
  remote: boolean;
  message: string;
  causes: string[];
  branches: ErrorBranch[];
  tips: string[];
};

type ErrorBranch = {
  message: string;
  causes: string[];
  branches: ErrorBranch[];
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
  "git": {
    "status": "created",
    "path": "/srv/mc/server"
  },
  "java_major": 21,
  "eula_accepted": false,
  "rcon": {
    "status": "created",
    "port": 25575,
    "password": "a1b2c3d4-e5f6-4789-abcd-ef0123456789"
  },
  "notices": [],
  "loader_error": null,
  "remote": null
}
```

### 备注

- **生成的目录结构**：

```text
server/
├── server.jar          # 原版服务端或独立插件服务端核心 JAR
├── cache/              # 预置的 Paperclip 原版补丁缓存（核心声明时生成）
├── eula.txt            # EULA 状态
├── server.properties   # RCON 配置（1.9-pre4+，未指定 --no-rcon 时）
├── launch.toml         # 启动入口配置
├── conf.toml           # 用户配置（默认开启 nogui）
└── .mcpm/
    ├── .gitignore      # 元数据忽略规则
    ├── server.json     # 服务端身份登记（版本 5）
    └── mcpm.json       # 工作区清单（type: "server"）
```

- **Mod 加载器（`forge`、`fabric`、`neoforge`）**：在 `--eula` 确认前完成版本校验。先创建并登记原版服务端，再沿用 [`mcpm add-loader`](add-loader.md) 流程原地安装加载器。若原版创建成功但加载器安装失败，原版服务端保持完整可用，命令返回退出码 `1` 并提供重试指令（JSON 模式下通过 `loader_error` 返回错误详情）。
- **独立插件服务端核心（`paper`、`purpur`、`folia`、`leaves`）**：
  - `--version latest` 解析为该核心已发布的最新正式版 Minecraft 版本；核心构建号通过 `:<build>` 或 `--loader-version <build>` 指定（正整数），省略时按核心发布通道自动选择最新构建。
  - 核心 JAR 落盘前按上游摘要校验（Paper / Folia / Leaves 校验 SHA-256，Purpur 校验 MD5）。
  - 若核心 JAR 声明了 Paperclip 原版服务端依赖，mcpm 按 `--mirrors` 顺序预置并校验缓存，避免首次开服直连下载。插件核心不创建 `mods/` 目录。
- **RCON 配置**：`1.9-pre4` 及以上版本默认在 `server.properties` 中启用 RCON（Unix 下权限收敛为仅当前用户可读写）；更早版本省略 RCON 配置，显式指定 `--rcon-port` 或 `--rcon-password` 时返回错误。
- **EULA 确认**：版本校验通过后直连 `https://www.minecraft.net/en-us/eula` 拉取协议（应用 `--mirror-timeout`）。输入 `y` 或 `yes` 写入 `eula=true`，其余输入取消创建；未传 `--eula` 时写入 `eula=false`。
- **远端创建与 Git**：配合 `--ssh` 时，目录校验、版本解析、下载校验、Git 准备与写盘均在远端主机执行，交互式 EULA 确认保留在本机终端。默认复用目标或上级目录的已有 Git 仓库，无仓库时在服务端目录初始化新仓库，文件保持未暂存状态。创建中途失败时，已写入文件会保留在目录中。
