# 登记与信息（`info`、`init`）

用于查看服务端身份与配置摘要、升级旧版（v1–v4）元数据登记、登记已有本机 Minecraft 服务端，以及创建指向远端服务端的 Remote 工作区。

[English](../../docs/server/basics.md)

---

## `mcpm info`

查看 Minecraft 服务端身份（`.mcpm/server.json` v5）、RCON 状态、`launch.toml` 与 `conf.toml` 配置状态以及可选的完整启动命令。对 Velocity 节点目录执行 `mcpm info` 会自动路由至 [Velocity 节点信息](../node/basics.md#mcpm-node-info)。

```text
mcpm info [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `--full-command` | 根据 `launch.toml` 与 `conf.toml` 生成完整启动命令 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 查看当前目录服务端信息
mcpm info

# 查看指定目录并输出完整启动命令
mcpm info ./server --full-command

# 通过 Remote 工作区查看远端服务端
mcpm info ./workspace

# 通过 SSH 查看远端服务端并输出 JSON
mcpm --ssh 'ssh user@host' info /srv/minecraft --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 终端下展示服务端摘要；重定向下输出键值对树 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象（按 `domain` 区分服务端或节点） |

### 输出格式

#### Console

终端下输出服务端身份、RCON 状态、元数据与配置摘要：

```text
survival at /srv/mc/survival
1.21.4 Fabric 0.16.10
RCON: 25575
RCON password: s****

metadata version 5 · launch.toml configured · conf.toml configured
Start command: java -Xmx4G -jar fabric-server-launch.jar nogui
```

重定向（非终端）下输出键值对格式：

```text
Domain: server
Name: survival
Path: /srv/mc/survival
Minecraft version: 1.21.4
Metadata version: 5
Loader: fabric 0.16.10 (Fabric)
Configuration: launch.toml=configured, conf.toml=configured
RCON: enabled (port=25575, password=s****)
Start command: java -Xmx4G -jar fabric-server-launch.jar nogui
```

#### JSON

结构定义（路由至 Velocity 节点时输出 `domain: "node"`，完整结构见 [`mcpm node info`](../node/basics.md#json-2)）：

```ts
type ServerInfoOutput = {
  domain: "server";
} & ServerSnapshot & {
  remote: Remote | null;
};

type ServerSnapshot = {
  name: string;
  path: string;
  minecraft_version: string;
  metadata_version: number;
  loader: {
    state: "vanilla" | "unrecognized" | "known";
    kind: string | null;
    name: string | null;
    version: string | null;
  };
  configuration: {
    launch: boolean;
    conf: boolean;
  } | null;
  rcon: {
    status: "disabled" | "enabled" | "parse_failed" | "properties_parse_failed";
    port: number | null;
    masked_password: string | null;
  };
  start: StartCommand | null; // 传入 --full-command 时填充
};

type StartCommand = {
  directory: string;
  executable: string;
  arguments: string[];
  windows: boolean;
};

type Remote = {
  path: string;
  ssh: string;
  destination: string | null;
  executable: string;
};
```

示例：

```json
{
  "domain": "server",
  "name": "survival",
  "path": "/srv/mc/survival",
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
    "masked_password": "s****"
  },
  "start": null,
  "remote": null
}
```

### 备注

- **RCON 状态读取**：从 Java 工作目录（`launch.toml` 的 `process.workingDirectory`，默认服务端根目录）下的 `server.properties` 读取。文件或配置缺失时显示 `disabled`；密码脱敏后仅保留首字符（单字符密码全部隐藏）。
- **旧版登记（v1–v4）**：Console 模式下在 `stderr` 输出升级提示、在 `stdout` 展示旧登记快照并以退出码 `1` 退出；JSON 模式下在 `stderr` 输出结构化错误并以退出码 `1` 退出。旧版登记请使用 [`mcpm info --upgrade`](#mcpm-info---upgrade) 升级。
- **启动命令预览**：`--full-command` 仅依据 `launch.toml` 与 `conf.toml` 拼装命令，不检查 Java 或 JAR 文件是否存在。

---

## `mcpm info --upgrade`

将本机 Minecraft 服务端登记（`.mcpm/server.json`）从旧版 v1–v4 升级至 v5。本模式仅适用于 Minecraft 服务端工作区与 Console 输出模式。

```text
mcpm info --upgrade [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 服务端目录或 Remote 工作区，默认 `.` |
| `-u`, `--upgrade` | 将 v1–v4 旧版登记升级至 v5（仅限 Console 模式，与 `--json` 互斥） |
| `--full-command` | 升级完成后根据当前配置生成完整启动命令 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 升级本机旧版服务端登记
mcpm info ./server --upgrade

# 使用短选项升级并查看完整启动命令
mcpm info ./server -u --full-command

# 升级远端主机上的旧版服务端登记
mcpm --ssh 'ssh user@host' info /srv/minecraft --upgrade
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 终端下执行必要确认并展示升级结果与摘要；重定向下自动完成无需确认的升级 |

### 输出格式

#### Console

需要确认原版入口时，在 `stderr` 提示选择：

```text
Detected Vanilla entry: net.minecraft.server.Main
Launch JAR: server.jar

`Yes` changes the loader to Vanilla; `no` keeps Unrecognized; Cancel leaves the registration unchanged.

Set loader to Vanilla? [y(es)/n(o)/C(ancel)]
```

升级完成后在 `stderr` 输出升级记录，在 `stdout` 输出 v5 服务端摘要：

```text
Upgraded server registration from version 4 to 5.
```

```text
survival at /srv/mc/survival
1.21.4 Vanilla
RCON: 25575
RCON password: s****

metadata version 5 · launch.toml configured · conf.toml configured
```

### 备注

- **v5 登记规范**：要求强类型 `loader` 对象，包括原版 `vanilla`、未识别 `unrecognized`（均不含 `version`）或受支持的已知类型（`forge`、`neoforge`、`fabric`、`paper`、`purpur`、`folia`、`leaves`，均带非空 `version`）。已是 v5 时直接展示信息而不改写文件。
- **原版入口确认**：对旧版 `Unrecognized` 登记，按 `launch.toml` 入口类型检查主类（JAR 读取 manifest，Class/Module 检查显式 `mainClass`）。检测到原版入口时提示 `y(es)` 写入 `Vanilla`、`n(o)` 写入 `Unrecognized`、`C(ancel)` / Enter / Esc / Ctrl-C 取消。
- **旧版未支持 Loader 确认**：若旧版登记声明了当前不再支持的 Loader 类型，提示确认是否替换为 `Unrecognized`（`y(es)` 升级并替换，其余输入取消）。
- **非交互终端与远端执行**：需要人工确认的升级在非交互终端下返回错误并保持原登记不变；无需确认的升级可直接完成。远端目标在远端主机完成检查与写盘，确认交互保留在本机终端；若登记或启动证据在确认期间发生变化，本次确认失效。
- **修改范围**：升级仅更新 `.mcpm/server.json`，Remote 工作区连接配置保持不变。Mod 加载器（`forge`、`neoforge`、`fabric`）支持 `mods` 命令并按需创建 `mods/`；插件核心（`paper`、`purpur`、`folia`、`leaves`）不包含 Mod 加载器。

---

## `mcpm init`

将已有的本机 Minecraft 服务端目录登记为 mcpm 工作区（写入 `.mcpm/server.json` 与 `.mcpm/mcpm.json`），支持自动扫描启动脚本导入配置，或手动指定服务端身份与启动参数。登记 Velocity 节点请使用 [`mcpm node init`](../node/basics.md#mcpm-node-init)。

```text
mcpm init [OPTIONS] [PATH]
```

### 选项

#### 启动脚本识别

省略身份选项时默认启用启动脚本识别：

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已存在的服务端目录或 Remote 工作区，默认 `.` |
| `-S`, `--start-script <FILE>` | 扫描指定的相对路径脚本（默认按平台依次尝试 `run.sh`/`start.sh` 或 `run.bat`/`start.bat`） |
| `-I`, `--ignore-unknown-vars` | 跳过无法解释的脚本语句并输出告警，沿用已知工作目录与变量 |

#### 手动指定身份与启动配置

传入 `-v`/`--minecraft-version` 与 `-l`/`--loader` 时进入手动初始化模式（与 `-S`、`-I`、`--remote` 互斥）：

| 选项 | 说明 |
| --- | --- |
| `-v`, `--minecraft-version <VERSION>` | Minecraft 版本字符串（别名 `--mc-version`） |
| `-l`, `--loader <LOADER>` | `vanilla`、`unrecognized`、`fabric`、`forge`、`neoforge`、`paper`、`purpur`、`folia` 或 `leaves` |
| `-L`, `--loader-version <VERSION>` | 已知 Loader 必填（加载器版本或核心构建号）；`vanilla` 与 `unrecognized` 省略 |
| `-e`, `--entry <ENTRY>` | 生成 `launch.toml`：`jar@<path>`、`class@<mainClass>` 或 `module@<module>[:<mainClass>]` |
| `--launch-platform <unix\|windows>` | 在 `launch.toml` 中记录来源平台（默认当前平台），需配合 `--entry` |
| `--launch-cwd <PATH>` | 相对服务端根目录的 Java 工作目录，需配合 `--entry` |
| `--launch-env <NAME=VALUE>` | 进程环境变量（可重复，变量名唯一），需配合 `--entry` |
| `--java-args <ARGS>` / `--java-arg <ARG>` | JVM 参数组或单个原样参数（可重复），需配合 `--entry` |
| `--app-args <ARGS>` / `--app-arg <ARG>` | 固定应用参数组或单个原样参数（可重复），需配合 `--entry` |
| `-c`, `--conf <KEY=VALUE>` | 写入 `conf.toml` 字段（支持 `=`、`+=`、`:=` 及快捷名，可重复） |

#### 覆盖、RCON、Git 与输出

| 选项 | 说明 |
| --- | --- |
| `-f`, `--force` | 替换已有登记与 `launch.toml`，默认保留已有 `conf.toml` |
| `-F` | 等价于 `--force --foverride-conf` |
| `--foverride-conf` | 重新生成 `conf.toml`（覆盖已有设置与注释），需配合 `--force` |
| `--preserve-conf` | 仅在生成新 `conf.toml` 时应用 `--conf`，保留已有 `conf.toml`，与 `--foverride-conf` 互斥 |
| `--rcon` | 无交互启用 `server.properties` 中的 RCON 配置 |
| `--rcon-port <PORT>` | 设置 `rcon.port`（`1`–`65535`），隐含 `--rcon` |
| `--rcon-password <PASSWORD>` | 设置 `rcon.password`，隐含 `--rcon` |
| `-g`, `--git` | 确保服务端目录自身包含 Git 仓库，与 `--no-git` 互斥 |
| `-G`, `--no-git` | 跳过 Git 检查与仓库创建，与 `--git` 互斥 |
| `--full-command` | 存在启动配置时输出完整启动命令 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 扫描默认启动脚本（run.sh / start.sh）自动识别并导入配置
mcpm init ./server

# 指定启动脚本路径并跳过无法解释的语句
mcpm init ./server --start-script scripts/start.sh -I

# 强制重新导入并覆盖 conf.toml，同时确保目录自身存在 Git 仓库
mcpm init -FIg ./server

# 仅手动登记身份
mcpm init ./server --minecraft-version 1.21.4 --loader vanilla

# 手动登记并生成 launch.toml 与 conf.toml
mcpm init ./server -v 1.21.4 -l vanilla \
  --entry jar@server.jar --launch-env TZ=UTC \
  --java-args '-Dfile.encoding=UTF-8' \
  --app-arg=--safeMode --conf jvm.heap.maximum=4G --conf p=25565

# 在远端主机上登记并输出 JSON
mcpm --ssh 'ssh user@host' init /srv/minecraft -v 1.21.4 -l vanilla --no-git --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | `stdout` 输出服务端摘要与状态，`stderr` 输出文件变更记录、跳过语句告警与 RCON 结果 |
| `json` | `--json` / `--format json` | 非交互执行，输出单个 JSON 对象 |

### 输出格式

#### Console

终端下在 `stderr` 列出变更文件与 RCON 结果，在 `stdout` 输出服务端摘要：

```text
Created .mcpm/server.json
Created launch.toml
Created conf.toml
```

```text
Created Git repository at /srv/mc/survival

survival at /srv/mc/survival
1.21.4 Vanilla
RCON: disabled

metadata version 5 · launch.toml configured · conf.toml configured

Initialized successfully.
```

重定向（非终端）下输出键值对格式（缺少 `launch.toml` 时附加 `Launch config: missing`）：

```text
Git: created (/srv/mc/survival)
Domain: server
Name: survival
Path: /srv/mc/survival
Minecraft version: 1.21.4
Metadata version: 5
Loader: vanilla
Configuration: launch.toml=configured, conf.toml=configured
RCON: disabled
Status: initialized
```

#### JSON

结构定义（`ServerSnapshot`、`Remote` 完整定义见 [`mcpm info`](#json)）：

```ts
type InitOutput = {
  server: ServerSnapshot; // 传入 --full-command 时填充 server.start
  git: {
    status: "created" | "existing";
    path: string;
  } | null;
  publication: {
    created: string[];
    replaced: string[];
    preserved: string[];
    removed: string[];
    imported: {
      field: string;
      value: string | boolean | number | string[];
    }[];
    entry_configured: boolean;
  } | null; // --remote 模式时为 null
  rcon_outcome: {
    status: "enabled" | "disabled" | "warning";
    port: number | null;
    generated_password: string | null;
    message: string | null;
  } | null;
  skipped_statements: {
    script: string;
    line: number;
    reason: string;
  }[];
  remote: Remote | null;
};
```

示例：

```json
{
  "server": {
    "name": "survival",
    "path": "/srv/mc/survival",
    "minecraft_version": "1.21.4",
    "metadata_version": 5,
    "loader": {
      "state": "vanilla",
      "kind": null,
      "name": null,
      "version": null
    },
    "configuration": {
      "launch": true,
      "conf": true
    },
    "rcon": {
      "status": "disabled",
      "port": null,
      "masked_password": null
    },
    "start": null
  },
  "git": {
    "status": "created",
    "path": "/srv/mc/survival"
  },
  "publication": {
    "created": [".mcpm/server.json", "launch.toml", "conf.toml"],
    "replaced": [],
    "preserved": [],
    "removed": [],
    "imported": [],
    "entry_configured": true
  },
  "rcon_outcome": null,
  "skipped_statements": [],
  "remote": null
}
```

### 备注

- **启动脚本识别与候选选择**：
  - 从入口脚本跟踪可静态解析的脚本调用（如 `sh scripts/launch.sh`、`call scripts\launch.bat`），展开 Java 参数文件并提取服务端身份与配置草稿。
  - Forge / NeoForge 依据启动声明与 Maven 路径识别（详见 [Forge 与 NeoForge 识别](../../../kacco/kacco-lib/docs-zh/server/forge.md)）；Paper / Purpur / Folia / Leaves 依据 JAR 内 Paperclip/Leavesclip 静态元数据识别；原版服务端依次按 `version.json`、`META-INF/versions.list` 与离线 SHA-1 表识别。
  - 仅发现一个候选时直接使用；发现多个候选时，终端 Console 提示按编号选择（并附带等效手动初始化命令），非终端 Console 与 JSON 模式列出候选后返回错误。
- **Java Agent 与 authlib-injector 导入**：识别到单个 `moe.yushi.authlibinjector.Premain` 时，将 JAR、API 地址与受支持的 `-Dauthlibinjector.*` 属性导入 `conf.toml` 的 `[authlib-injector]`；其余 Agent 与属性保留原 JVM 参数。
- **RCON 配置**：
  - 对 `1.9-pre4` 及以上版本，终端 Console 在 `server.properties` 未完整启用 RCON 时提示是否启用（默认 `Y`，默认端口 `25575`，缺失密码时自动生成 UUID）。
  - 非终端与 JSON 模式跳过询问，保持 `server.properties` 不变；显式传入 `--rcon`、`--rcon-port` 或 `--rcon-password` 时直接按参数更新（要求端口与密码均已指定或原文件已有合法值）。
- **手动参数写法**：以 `-` 开头的单个参数使用 `--java-arg=-Dkey=value` 等号形式传入；同一标量字段在单次 `-c`/`--conf` 调用中指定一次。
- **Git 与写入范围**：默认优先复用服务端目录、上级目录或 worktree 中的已有仓库，均不存在时在服务端目录初始化新仓库，文件保持未暂存状态。`--force` 保持原工作区类型不变；若配置发布中断，重新运行 `init` 即可恢复。

---

## `mcpm init --remote`

在本机创建指向 SSH 远端已有 Minecraft 服务端的 Remote 工作区（写入 `.mcpm/remote.json` 与 `.mcpm/mcpm.json`）。

```text
mcpm --ssh <SSH_CMD> init --remote <REMOTE_PATH> [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已存在的本机工作区目录，默认 `.` |
| `-r`, `--remote <REMOTE_PATH>` | 必填，远端主机上已登记的本机 Minecraft 服务端目录 |
| `--ssh <COMMAND>` | 必填，连接远端主机的 SSH 命令 |
| `--ssh-daemon <PATH>` | 可选，远端 `kaccod` 可执行文件路径 |
| `-f`, `--force` | 更新已有 Remote 工作区的 SSH 连接与远端路径 |
| `-g`, `--git` | 确保远端服务端目录自身包含 Git 仓库，与 `--no-git` 互斥 |
| `-G`, `--no-git` | 跳过远端 Git 检查与仓库创建，与 `--git` 互斥 |
| `--full-command` | 存在启动配置时输出远端服务端的完整启动命令 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 创建指向远端服务端的 Remote 工作区
mcpm --ssh 'ssh user@host' init ./workspace --remote /srv/minecraft --git

# 更新已有 Remote 工作区的连接目标并跳过远端 Git 检查
mcpm --ssh 'ssh user@new-host' init ./workspace --remote /srv/new-server --force --no-git

# 创建并输出 JSON
mcpm --ssh 'ssh user@host' init ./workspace --remote /srv/minecraft --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 展示远端连接信息与服务端摘要 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象（`publication` 为 `null`） |

### 输出格式

#### Console

终端下在顶部附带远端连接头并展示服务端摘要：

```text
Git repository already exists; skipped initialization for `/srv/minecraft`

Remote path: /srv/minecraft
Remote SSH: user@host (full command: ssh***ost)
Remote daemon: kaccod

────────────────────────────────

minecraft at /srv/minecraft
1.21.4 Fabric 0.16.10
RCON: 25575
RCON password: s****

metadata version 5 · launch.toml configured · conf.toml configured

Initialized successfully.
```

重定向（非终端）下输出键值对格式并附加 `Remote:` 信息：

```text
Git: existing (/srv/minecraft)
Domain: server
Name: minecraft
Path: /srv/minecraft
Minecraft version: 1.21.4
Metadata version: 5
Loader: fabric 0.16.10 (Fabric)
Configuration: launch.toml=configured, conf.toml=configured
RCON: enabled (port=25575, password=s****)
Remote:
  Path: /srv/minecraft
  SSH: user@host (ssh***ost)
  Executable: kaccod
Status: initialized
```

#### JSON

与 [`mcpm init`](#json-1) 使用相同的 `InitOutput` 结构，此时 `publication` 为 `null`、`remote` 填充远端连接信息：

```json
{
  "server": {
    "name": "minecraft",
    "path": "/srv/minecraft",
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
      "masked_password": "s****"
    },
    "start": null
  },
  "git": {
    "status": "existing",
    "path": "/srv/minecraft"
  },
  "publication": null,
  "rcon_outcome": null,
  "skipped_statements": [],
  "remote": {
    "path": "/srv/minecraft",
    "ssh": "ssh***ost",
    "destination": "user@host",
    "executable": "kaccod"
  }
}
```

### 备注

- **登记顺序**：先在远端主机确认 `<REMOTE_PATH>` 为已登记的本机服务端并完成 Git 准备，再在本机写入 `.mcpm/remote.json` 与 `.mcpm/mcpm.json`（`"type": "remote"`）。
- **后续操作**：创建完成后，对该目录执行 `mcpm info`、`launch`、`status`、`config` 等命令时自动沿用已保存的 SSH 连接与远端路径。
- **在远端初始化服务端**：若需沿用已有 Remote 连接重新初始化远端服务端本身，省略 `--remote` 直接使用脚本识别或手动初始化模式。
