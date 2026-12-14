# 登记与信息（`init`、`info`）

用于手动登记已有 Velocity 目录、创建指向远端节点的 Remote 工作区，以及查看节点身份与配置摘要。

[English](../../docs/node/basics.md)

---

## `mcpm node init`

将已有的本机 Velocity 代理目录登记为 mcpm 节点工作区（写入 `.mcpm/node.json` 与 `.mcpm/mcpm.json`），可选按参数生成初始 [`node.toml`](config.md)。

```text
mcpm node init [OPTIONS] [PATH]
```

### 选项

#### 身份与覆盖

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已有的 Velocity 目录或 Remote 工作区，默认 `.` |
| `-v`, `--velocity-version <VERSION>` | Velocity 版本字符串（别名 `--version`），与 `--unrecognized` 互斥 |
| `-b`, `--build <BUILD>` | 可选 Velocity 构建号，需配合 `--velocity-version` |
| `--unrecognized` | 登记为未识别节点，与 `--velocity-version` 互斥 |
| `-f`, `--force` | 替换已有的 `.mcpm/node.json` 登记，默认保留已有 `node.toml` |
| `-F` | 等价于 `--force --foverride-node`，需配合 `--entry` |
| `--foverride-node` | 传入 `--entry` 时覆盖已有 `node.toml`，与 `--preserve-node` 互斥 |
| `--preserve-node` | 传入 `--entry` 时保留已有 `node.toml`，与 `--foverride-node` 互斥 |
| `-g`, `--git` | 确保节点目录自身包含 Git 仓库，与 `--no-git` 互斥 |
| `-G`, `--no-git` | 跳过 Git 检查与仓库创建，与 `--git` 互斥 |
| `--full-command` | 存在 `node.toml` 时输出完整启动命令 |

#### 可选 `node.toml` 生成

省略 `-e`/`--entry` 时仅登记元数据；传入 `-e`/`--entry` 时基于默认模板生成 [`node.toml`](config.md)：

| 选项 | 说明 |
| --- | --- |
| `-e`, `--entry <ENTRY>` | 启动入口：`jar@<path>`、`class@<mainClass>` 或 `module@<module>[:<mainClass>]` |
| `--launch-cwd <PATH>` | 相对节点根目录的 Java 工作目录，需配合 `--entry` |
| `--launch-env <NAME=VALUE>` | 设置进程环境变量（可重复，变量名唯一），需配合 `--entry` |
| `--java-args <ARGS>` / `--java-arg <ARG>` | JVM 参数组或单个原样参数（可重复），需配合 `--entry` |
| `--app-args <ARGS>` / `--app-arg <ARG>` | Velocity 参数组或单个原样参数（可重复），需配合 `--entry` |
| `-c`, `--conf <KEY=VALUE>` | 写入 `node.toml` 字段（支持 `=`、`+=`、`:=` 及简写），需配合 `--entry` |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 仅登记版本与构建号（不生成 node.toml）
mcpm node init ./proxy -v 4.3.1 -b 45

# 登记并生成 node.toml，同时配置堆内存与端口覆盖
mcpm node init ./proxy -v 4.3.1 -e jar@velocity.jar -c jvm.maximumHeap=1G -c p=25577

# 登记未识别节点并传入自定义环境变量与 JVM 参数
mcpm node init ./proxy --unrecognized -e jar@proxy.jar --launch-env TZ=UTC --java-args '-XX:+UseG1GC'

# 覆盖已有登记并重新生成 node.toml
mcpm node init ./proxy -v 4.3.1 -e jar@velocity.jar -F

# 在远端主机上登记节点
mcpm --ssh 'ssh user@host' node init /srv/velocity -v 4.3.1 -e jar@velocity.jar --no-git
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | `stdout` 输出节点摘要与状态，`stderr` 输出文件变更记录 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端交互模式下在 `stderr` 列出变更文件，在 `stdout` 输出节点摘要：

```text
Created .mcpm/node.json
Created node.toml
Created .mcpm/mcpm.json
```

```text
Using existing git repository at /srv/proxy
proxy at /srv/proxy
Velocity 4.3.1 (build 45)
velocity.toml: not generated yet (created on first boot)

metadata version 1 · node.toml configured

Initialized successfully.
```

重定向（非终端）下输出键值对格式（缺少 `node.toml` 时附加 `Node config: missing`）：

```text
Git: existing /srv/proxy
Domain: node
Name: proxy
Path: /srv/proxy
Metadata version: 1
Identity: velocity 4.3.1 (build 45)
Configuration: node.toml=configured
Velocity TOML: missing
Status: initialized
```

#### JSON

结构定义（`NodeSnapshot` 完整定义见 [`mcpm node info`](#json-2)）：

```ts
type InitOutput = {
  node: NodeSnapshot; // 传入 --full-command 时填充 node.start
  git: {
    status: "created" | "existing";
    path: string;
  } | null;
  publication: {
    created: string[];
    replaced: string[];
    preserved: string[];
    removed: string[];
    entry_configured: boolean;
  } | null;
  remote: {
    path: string;
    ssh: string;
    destination: string | null;
    executable: string;
  } | null;
};
```

示例：

```json
{
  "node": {
    "name": "proxy",
    "path": "/srv/proxy",
    "metadata_version": 1,
    "identity": {
      "type": "velocity",
      "version": "4.3.1",
      "build": "45"
    },
    "configuration": {
      "node_toml": true
    },
    "velocity_toml": {
      "status": "missing",
      "reason": null,
      "summary": null
    },
    "cluster": null,
    "start": null
  },
  "git": {
    "status": "existing",
    "path": "/srv/proxy"
  },
  "publication": {
    "created": [".mcpm/node.json", "node.toml", ".mcpm/mcpm.json"],
    "replaced": [],
    "preserved": [],
    "removed": [],
    "entry_configured": true
  },
  "remote": null
}
```

### 备注

- **以 `-` 开头的单个参数**：使用 `--java-arg=-Dkey=value` 等号形式传入。
- **标量字段唯一性**：同一标量字段在单次 `-c`/`--conf` 调用中指定一次。
- **已有 `node.toml` 处理**：目录已有 `node.toml` 且传入 `--entry` 时，配合 `--foverride-node`（或 `-F`）替换，或配合 `--preserve-node` 保留原文件。
- **默认 Git 行为**：自动复用节点目录、上级目录或 worktree 中的已有仓库；若均不存在则在节点目录初始化新仓库，文件保持未暂存状态。

---

## `mcpm node init --remote`

在本机创建指向 SSH 远端已有 Velocity 节点的 Remote 工作区（写入 `.mcpm/remote.json` 与 `.mcpm/mcpm.json`）。

```text
mcpm --ssh <SSH_CMD> node init --remote <REMOTE_PATH> [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | 已存在的本机工作区目录，默认 `.` |
| `-r`, `--remote <REMOTE_PATH>` | 必填，远端主机上已登记的本机 Velocity 节点目录 |
| `--ssh <COMMAND>` | 必填，连接远端主机的 SSH 命令 |
| `--ssh-daemon <PATH>` | 可选，远端 `kaccod` 可执行文件路径 |
| `-f`, `--force` | 更新已有 Remote 工作区的 SSH 连接与远端路径 |
| `-g`, `--git` | 确保远端节点目录自身包含 Git 仓库，与 `--no-git` 互斥 |
| `-G`, `--no-git` | 跳过远端 Git 检查与仓库创建，与 `--git` 互斥 |
| `--full-command` | 存在 `node.toml` 时输出远端节点的完整启动命令 |

### 示例

```sh
# 创建指向远端 Velocity 节点的 Remote 工作区
mcpm --ssh 'ssh user@host' node init ./proxy-stub --remote /srv/velocity

# 更新已有 Remote 工作区的连接目标并跳过远端 Git 准备
mcpm --ssh 'ssh user@new-host' node init ./proxy-stub --remote /srv/velocity-new --force --no-git
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 展示远端连接信息与节点摘要 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象（`publication` 为 `null`） |

### 输出格式

#### Console

终端下在顶部附带远端连接头并展示节点摘要：

```text
Remote: user@host:/srv/velocity
Using existing git repository at /srv/velocity
velocity at /srv/velocity
Velocity 4.3.1 (build 45)
Bind:       0.0.0.0:25577
Forwarding: modern · secret (forwarding.secret): present

metadata version 1 · node.toml configured

Initialized successfully.
```

重定向（非终端）下输出键值对格式并在末尾附加远端连接信息：

```text
Git: existing /srv/velocity
Domain: node
Name: velocity
Path: /srv/velocity
Metadata version: 1
Identity: velocity 4.3.1 (build 45)
Configuration: node.toml=configured
Velocity TOML: loaded
  Bind: 0.0.0.0:25577
  Forwarding mode: modern
  Forwarding secret: forwarding.secret (present)
Status: initialized
Remote path: /srv/velocity
Remote SSH: ssh user@host
Remote destination: user@host
Remote executable: kaccod
```

#### JSON

与 [`mcpm node init`](#json) 使用相同的 `InitOutput` 结构，此时 `publication` 为 `null`、`remote` 填充远端连接信息：

```json
{
  "node": {
    "name": "velocity",
    "path": "/srv/velocity",
    "metadata_version": 1,
    "identity": {
      "type": "velocity",
      "version": "4.3.1",
      "build": "45"
    },
    "configuration": {
      "node_toml": true
    },
    "velocity_toml": {
      "status": "loaded",
      "reason": null,
      "summary": {
        "bind": "0.0.0.0:25577",
        "bind_port": 25577,
        "forwarding_mode": "modern",
        "forwarding_secret_file": "forwarding.secret",
        "secret_status": "present",
        "servers": ["lobby"],
        "server_addresses": {
          "lobby": "127.0.0.1:25565"
        },
        "try_order": ["lobby"]
      }
    },
    "cluster": null,
    "start": null
  },
  "git": {
    "status": "existing",
    "path": "/srv/velocity"
  },
  "publication": null,
  "remote": {
    "path": "/srv/velocity",
    "ssh": "ssh user@host",
    "destination": "user@host",
    "executable": "kaccod"
  }
}
```

### 备注

- **登记顺序**：先在远端主机确认 `<REMOTE_PATH>` 为已登记的本机节点并完成 Git 准备，再在本机写入 `.mcpm/remote.json` 与 `.mcpm/mcpm.json`（`"type": "remote"`）。
- **后续操作**：创建完成后，对该目录运行 `mcpm node info`、`launch`、`status` 等命令时自动沿用已保存的 SSH 连接与远端路径。

---

## `mcpm node info`

查看 Velocity 节点身份、`node.toml` 配置状态、`velocity.toml` 只读摘要、`[cluster]` 静态摘要以及可选的完整启动命令。对 Velocity 节点目录执行顶层 `mcpm info` 会自动路由到此视图。

```text
mcpm node info [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | Velocity 节点目录或 Remote 工作区，默认 `.` |
| `--full-command` | 根据 `node.toml` 生成完整启动命令 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 查看节点信息
mcpm node info ./proxy

# 通过顶层命令查看并输出完整启动命令
mcpm info ./proxy --full-command

# 通过 Remote 工作区查看远端节点
mcpm node info ./proxy-stub

# 指定 SSH 查看远端节点并输出 JSON
mcpm --ssh 'ssh user@host' node info /srv/velocity --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 终端下展示彩色摘要；重定向下输出键值对树 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下输出节点身份、`velocity.toml` 摘要、可选 `[cluster]` 摘要与元数据状态：

```text
proxy at /srv/proxy
Velocity 4.3.1 (build 45)
Bind:       0.0.0.0:25577
Forwarding: modern · secret (forwarding.secret): present
Servers:    lobby, game
Try order:  lobby → game

Cluster:    2 servers · autoStart=true · overrideAuth=false · onStop=owned · host=127.0.0.1
Port range: 30000-31000
Try:        lobby → game
  lobby  ../lobby (port=inherit, onStop=owned)
  game   ../game (port=auto, onStop=owned)

metadata version 1 · node.toml configured
Start command: java -Xmx1G -jar velocity.jar
```

重定向（非终端）下输出键值对格式：

```text
Domain: node
Name: proxy
Path: /srv/proxy
Metadata version: 1
Identity: velocity 4.3.1 (build 45)
Configuration: node.toml=configured
Velocity TOML: loaded
  Bind: 0.0.0.0:25577
  Forwarding mode: modern
  Forwarding secret: forwarding.secret (present)
  Servers: lobby=127.0.0.1:25565, game=127.0.0.1:30000
  Try order: lobby, game
Cluster:
  Defaults: auto_start=true, override_auth=false, on_stop=owned, host=127.0.0.1, port_range=30000-31000
  Try order: lobby, game
  Servers:
    lobby: managed path=../lobby port=inherit auto_start=true override_auth=false on_stop=owned host=127.0.0.1
    game: managed path=../game port=auto auto_start=true override_auth=false on_stop=owned host=127.0.0.1
Start command: java -Xmx1G -jar velocity.jar
```

#### JSON

结构定义：

```ts
type NodeInfoOutput = {
  domain: "node";
} & NodeSnapshot & {
  remote: Remote | null;
};

type NodeSnapshot = {
  name: string;
  path: string;
  metadata_version: number;
  identity: {
    type: "velocity" | "unrecognized";
    version: string | null;
    build: string | null;
  };
  configuration: {
    node_toml: boolean;
  };
  velocity_toml: {
    status: "missing" | "invalid" | "loaded";
    reason: string | null;
    summary: {
      bind: string | null;
      bind_port: number | null;
      forwarding_mode: string | null;
      forwarding_secret_file: string;
      secret_status: "present" | "missing" | "outside_workspace";
      servers: string[];
      server_addresses: Record<string, string>;
      try_order: string[];
    } | null;
  };
  cluster: {
    port_range: string | null;
    auto_start: boolean;
    override_auth: boolean;
    on_stop: "keep" | "owned" | "always";
    host: string;
    try_order: string[] | null;
    servers: ClusterServerEntry[];
  } | null;
  start: StartCommand | null; // 传入 --full-command 时填充
};

type ClusterServerEntry = {
  route: string;
  target:
    | {
        kind: "managed";
        path: string;
        port: "inherit" | "auto" | number;
        auto_start: boolean;
        override_auth: boolean;
        on_stop: "keep" | "owned" | "always";
        host: string;
        port_range: string | null;
      }
    | {
        kind: "external";
        address: string;
      };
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
  "domain": "node",
  "name": "proxy",
  "path": "/srv/proxy",
  "metadata_version": 1,
  "identity": {
    "type": "velocity",
    "version": "4.3.1",
    "build": "45"
  },
  "configuration": {
    "node_toml": true
  },
  "velocity_toml": {
    "status": "loaded",
    "reason": null,
    "summary": {
      "bind": "0.0.0.0:25577",
      "bind_port": 25577,
      "forwarding_mode": "modern",
      "forwarding_secret_file": "forwarding.secret",
      "secret_status": "present",
      "servers": ["lobby"],
      "server_addresses": {
        "lobby": "127.0.0.1:25565"
      },
      "try_order": ["lobby"]
    }
  },
  "cluster": null,
  "start": null,
  "remote": null
}
```

### 备注

- **密钥文件处理**：`forwarding-secret-file` 仅检查文件在工作区内的存在状态，不读取密钥内容。
- **宽容解析**：`velocity.toml` 尚未生成或格式损坏时，`node info` 仍正常返回节点信息并在 `velocity_toml.status` 中标注 `missing` 或 `invalid`。
- **启动命令预览**：`--full-command` 仅按 `node.toml` 拼装命令，不检查 Java 或 JAR 是否存在。
