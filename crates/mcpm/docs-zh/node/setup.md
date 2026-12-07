# 搭建与查看（`new`、`init`、`info`）

用于创建、登记和查看 Velocity 代理节点工作区的命令。目标选择与工作区规则见 [Node 命令族](README.md)。

[English](../../docs/node/setup.md)

## `mcpm node new`

从 PaperMC Fill v3 下载经 SHA-256 校验的 Velocity 代理构建，并在新目录或空目录中初始化 `.mcpm/node.json` 与 [`node.toml`](config.md)。

```text
mcpm node new [OPTIONS] [DIR_PATH]
```

### 参数与选项

| 参数或选项 | 说明 |
| --- | --- |
| `[DIR_PATH]` | 目标目录，默认 `.`。必须不存在或为空目录，且父目录已存在；拒绝文件和符号链接。 |
| `-v`, `--version <VERSION>` | Velocity 版本：`latest`（默认，最新正式版，跳过快照）、`latest-snapshot`（包含 `-SNAPSHOT` 分支的最新构建），或精确版本号（如 `4.3.1`、`3.5.1`、`3.3.0-SNAPSHOT`）。 |
| `-b`, `--build <BUILD>` | 精确正整数构建号，或 `latest`（默认：最高通道优先级下的最新构建，优先 `STABLE`/`RECOMMENDED`）。 |
| `--mirrors <MIRROR1,MIRROR2,...>` | 按顺序尝试的镜像/下载源（如 `bmclapi`、`mcim`、`official` 或 `backend/mirrors.toml` 中的自定义镜像），覆盖 Host 默认顺序。 |
| `--mirror-timeout <CONNECT[:READ]>` | 连接与单次读取超时（正整数秒）；仅填 `CONNECT` 时 `READ` 为其 3 倍，默认 `10:30`。 |
| `-y`, `--yes` | 在 Console 模式下跳过交互确认。 |
| `-g`, `--git` | 确保节点目录自身包含 Git 仓库，与 `--no-git` 互斥。 |
| `-G`, `--no-git` | 跳过 Host 上的 Git 检查与仓库创建，与 `--git` 互斥。 |
| `--full-command` | 安装完成后显示生成的完整启动命令。 |

通用选项 `--ssh`、`--ssh-daemon`、`--raw`、`--log-level`、`--remote-logs` 见 [总览](../README.md#通用选项)。

### 示例

```sh
mcpm node new ./proxy
mcpm node new ./proxy --version 4.3.1 --build 45 -y
mcpm node new ./proxy --version latest-snapshot -y
mcpm node new ./proxy --mirrors official --mirror-timeout 5:20
mcpm --ssh 'ssh user@host' node new /srv/velocity -y --no-git
```

### 创建流程与生成文件

1. **解析与确认**：校验目标目录并从 PaperMC Fill v3 解析版本、构建号、发布通道、产物文件名、大小与 SHA-256 摘要，此阶段不写磁盘。Console 模式下（未传 `-y` 时）展示构建详情并请求确认。
2. **下载与初始化**：严格校验 SHA-256 下载并保存为 `velocity.jar`，写入 `.mcpm/node.json`、`node.toml`、`.mcpm/mcpm.json`（版本 2，`"type": "node"`）与 `.mcpm/.gitignore`，并按选项准备 Git。

```text
proxy/
├── velocity.jar        # 经 SHA-256 校验的 Velocity 代理 JAR
├── node.toml           # 单文件托管配置
└── .mcpm/
    ├── .gitignore      # 元数据忽略规则
    ├── node.json       # 节点身份（版本 1）
    └── mcpm.json       # 工作区清单（版本 2，type: "node"）
```

- **原生 Velocity 文件**：mcpm 不会合成 `velocity.toml` 或 `forwarding.secret`，两者由 Velocity 首次启动时自动生成。
- **无 EULA 与 RCON**：Velocity 代理无需 Minecraft EULA 确认文件，也不配置 RCON。
- **中途失败**：若 `velocity.jar` 写入后初始化失败，已完成文件会保留在目录中，重试前请先检查。
- **远端执行**：配合 `--ssh` 时，目录校验、版本解析、下载校验、Git 准备与写盘均在远端 Host 执行，交互确认保留在本机。
- **Raw 输出**：在 Raw 模式（`--raw` 或重定向 stdout）下，输出与 [`mcpm node info`](#raw-输出) 相同的 9 列 TSV 行。

---

## `mcpm node init`

手动登记已有的本机 Velocity 代理目录，或创建指向 SSH 远端已有 Velocity 节点的 Remote workspace。

```text
mcpm node init [OPTIONS] [PATH]
```

登记成功后，若目录缺少 `node.toml`，Console 模式会输出提示（Tip），提醒补充 `--entry` 或手动编写 `node.toml` 后再启动；Raw 模式不输出提示。

### 1. 手动登记本机节点

```sh
mcpm node init ./proxy -v 4.3.1 -b 45
mcpm node init ./proxy -v 4.3.1 -e jar@velocity.jar -c jvm.maximumHeap=1G -c p=25577
mcpm node init ./proxy --unrecognized -e jar@proxy.jar --launch-env TZ=UTC --java-args '-XX:+UseG1GC'
mcpm --ssh 'ssh user@host' node init /srv/velocity -v 4.3.1 -e jar@velocity.jar --no-git
```

#### 身份与目标选项

| 参数或选项 | 说明 |
| --- | --- |
| `[PATH]` | 已有的节点或工作区目录，默认 `.`。显式传入 `--ssh`（且未传 `--remote`）时按远端路径解析；否则若为 Remote workspace 则沿用已保存连接。 |
| `-v`, `--velocity-version <VERSION>` | 写入 `.mcpm/node.json` 的 Velocity 版本字符串（别名 `--version`）；与 `--unrecognized`、`--remote` 互斥。 |
| `-b`, `--build <BUILD>` | 可选 Velocity 构建号；要求配合 `--velocity-version`。 |
| `--unrecognized` | 将目录登记为未识别节点（不记录版本与构建号）；与 `--velocity-version`、`--remote` 互斥。 |
| `-f`, `--force` | 允许替换已有的 `.mcpm/node.json` 登记；默认保留已有 `node.toml`，除非同时传入 `--foverride-node`。 |
| `-F` | 等价于 `--force --foverride-node`：替换 `.mcpm/node.json` 并重新生成 `node.toml`；要求配合 `-e`/`--entry`。 |
| `--foverride-node` | 传入 `--entry` 时允许覆盖已有的 `node.toml`；与 `--preserve-node` 互斥。 |
| `--preserve-node` | 传入 `--entry` 时保留已有的 `node.toml` 不动（仅在不存在时生成）；与 `--foverride-node` 互斥。 |
| `-g`, `--git` / `-G`, `--no-git` | 要求节点目录自身有 Git 仓库，或完全跳过 Git；两者互斥。 |
| `--full-command` | 若存在 `node.toml`，输出生成的完整启动命令。 |

#### 可选 `node.toml` 生成选项

省略 `-e`/`--entry` 时，仅登记 `.mcpm/node.json` 并保留已有 `node.toml` 不动；传入 `-e`/`--entry` 时，基于默认模板生成带注释的 [`node.toml`](config.md)：

| 选项 | 说明 |
| --- | --- |
| `-e`, `--entry <ENTRY>` | 启动入口：`jar@<path>`、`class@<mainClass>` 或 `module@<module>[:<mainClass>]`。 |
| `--launch-cwd <PATH>` | 相对节点根目录的 Java 工作目录；要求 `--entry`。 |
| `--launch-env <NAME=VALUE>` | 设置一个环境变量，可重复指定；拒绝重名变量；要求 `--entry`。 |
| `--java-args <ARGS>` / `--java-arg <ARG>` | 按 Shell 引号拆分参数组或传入单个原样 JVM 参数；可重复并保持命令行顺序；要求 `--entry`。 |
| `--app-args <ARGS>` / `--app-arg <ARG>` | 同上，用于附加 Velocity 启动参数；要求 `--entry`。 |
| `-c`, `--conf <KEY=VALUE>` | 写入 `node.toml` 字段（`=` 设置标量或向列表追加，`+=`/`+` 追加列表项，`:=` 替换或清空列表）；支持完整路径或唯一简写（如 `jvm.maximumHeap=1G`、`proxy.port=25577`、`p=25577`）；要求 `--entry`。 |

- 参数组不展开环境变量、通配符或 `@argfile`。以 `-` 开头的单个参数请使用 `--java-arg=-Dkey=value`。
- 同一标量字段在 `--conf` 中只能设置一次。
- 当目录已存在 `node.toml` 且传入 `--entry` 时，需配合 `--foverride-node`（或 `-F`）替换，或传入 `--preserve-node` 保持原文件不变。

### 2. 登记指向节点的 Remote workspace

```sh
mcpm --ssh 'ssh user@host' node init ./proxy-stub --remote /srv/velocity
mcpm --ssh 'ssh user@new-host' node init ./proxy-stub --remote /srv/velocity-new --force --no-git
```

| 参数或选项 | 说明 |
| --- | --- |
| `[PATH]` | 已存在的本机工作区目录，默认 `.`。 |
| `-r`, `--remote <REMOTE_PATH>` | 必填。SSH 远端主机上已登记的 Local Node 目录。 |
| `--ssh <COMMAND>` / `--ssh-daemon <PATH>` | 必须显式提供 `--ssh`；远端 `kaccod` 路径可选。 |
| `-f`, `--force` | 替换已有 Remote workspace 中保存的连接与远端路径。 |
| `-g`, `--git` / `-G`, `--no-git` | 要求远端节点目录自身有 Git 仓库，或跳过远端 Git 准备；两者互斥。 |
| `--full-command` | 若可用，显示远端节点的完整启动命令。 |

登记顺序：

1. 在 SSH 远端校验 `<REMOTE_PATH>` 确为已登记的 Local Node，并完成 Git 准备。
2. 在本机写入 `.mcpm/remote.json`（版本 1）与 `.mcpm/mcpm.json`（版本 2，`"type": "remote"`）。

### 工作区与 Git 规则

- **默认 Git 行为**：复用节点目录、上级目录或 worktree 中的已有仓库；若均不存在则在节点目录初始化新仓库。`--force` 不会跳过 Git；文件不会被自动暂存或提交。
- **禁止跨类型转换**：`--force` 不能把已有的 Minecraft 服务端或 Remote workspace 转为 Node，也不能把本机工作区转为 Remote。
- **Raw 输出**：在 Raw 模式（`--raw` 或重定向 stdout）下，stdout 输出与 [`mcpm node info`](#raw-输出) 相同的 9 列 TSV 行，文件发布诊断写入 stderr。

---

## `mcpm node info`

查看 Velocity 节点身份、`node.toml` 配置状态、`velocity.toml` 只读摘要与可选启动命令。对 Velocity 节点目录执行顶层 [`mcpm info`](../server/basics.md#mcpm-info) 会自动路由到此视图。

```text
mcpm node info [OPTIONS] [PATH]
```

### 参数与选项

| 参数或选项 | 说明 |
| --- | --- |
| `[PATH]` | 节点目录或 Remote workspace，默认 `.`。 |
| `--full-command` | 根据 `node.toml` 生成完整启动命令。配置损坏时报错；不检查 Java 可执行文件或 JAR 是否存在。 |

通用选项 `--ssh`、`--ssh-daemon`、`--raw`、`--log-level`、`--remote-logs` 见 [总览](../README.md#通用选项)。

### 示例

```sh
mcpm node info ./proxy
mcpm info ./proxy --full-command
mcpm node info ./proxy-stub
mcpm --ssh 'ssh user@host' node info /srv/velocity
```

### Console 输出

- **远端连接**：通过 Remote workspace 查询时显示远端路径、脱敏后的 SSH 命令与 `kaccod` 路径。
- **节点身份**：节点名称、路径及登记身份（`Velocity <version>` 与可选构建号，或 `Unrecognized`）。
- **托管配置**：元数据版本（`1`）以及 `node.toml` 是否已配置。
- **`velocity.toml` 只读摘要**（读取自 `process.workingDirectory`，默认节点根目录）：
  - **缺失**：提示 `velocity.toml` 尚未生成（首次启动时由 Velocity 自动创建）。
  - **无效**：报告 TOML 语法或读取错误，不阻断摘要展示。
  - **已加载**：显示 `bind`、`player-info-forwarding-mode`、`forwarding-secret-file` 存在状态（`present`、`missing` 或 `outside workspace`，绝不读取密钥内容）、`[servers]` 子服名列表及 `try` 回退顺序。
- **集群静态摘要**：当 `node.toml` 配置了 `[cluster]` 时，展示静态默认策略（`portRange`、`autoStart`、`onStop`、`host`、`try`）及声明的直接子服列表，不启动也不探测任何子服进程。
- **启动命令**：传入 `--full-command` 时展示（缺少 `node.toml` 时为 `unavailable`）。

### Raw 输出

指定 `--raw` 或重定向 stdout 时，输出单行无表头 TSV，列顺序依次为：

```text
name	path	node_type	version	build	bind	forwarding_mode	secret_status	node_toml_configured
```

- 通过 Remote workspace 查询时，在前面附加远端路径、脱敏后的 SSH 命令与 `kaccod` 路径。
- `node_type` 为 `velocity` 或 `unrecognized`；未记录时 `version`、`build` 为空。
- `secret_status` 为 `present`、`missing`、`outside_workspace`，在 `velocity.toml` 缺失或损坏时为空。
- `node_toml_configured` 为 `true` 或 `false`。
