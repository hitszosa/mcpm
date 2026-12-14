# 集群重载（`mcpm node reload`）

本命令同样支持通过顶层 `mcpm reload` 调用。

[English](../../docs/node/reload.md)

## `mcpm node reload`

单层重载 Velocity 代理与直接 `[cluster.servers]` 子服：按最新 `node.toml` 对齐直接子服、同步 `velocity.toml` 路由表，并在代理处于运行态时向其发送 `velocity reload`。

```text
mcpm node reload [OPTIONS] [PATH]
mcpm reload [OPTIONS] [PATH]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]` | Velocity 节点目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.` |
| `--no-start` | 仅复用已在运行的子服并同步路由，不拉起已停止的子服 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 对齐直接集群子服、同步 velocity.toml 并热重载代理
mcpm node reload ./proxy

# 使用顶层命令并跳过拉起未运行的子服
mcpm reload ./proxy --no-start

# 输出 JSON 结果
mcpm node reload ./proxy --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 展示重载状态与直接路由明细，非致命告警输出到 `stderr` |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下输出摘要与 `Routes:` 列表：

```text
Velocity · Reloaded
Node:       /srv/proxy
Proxy:      velocity reload sent

Routes:
  lobby  reused   127.0.0.1:25565 (server)
  game   started  127.0.0.1:30000 (server, run f4e3d2c1)
```

重定向（非终端）下输出键值对与路由明细：

```text
status: reloaded
node: /srv/proxy
proxy: reloaded (running=true)
routes:
  - lobby: reused address=127.0.0.1:25565 port=25565 domain=server target=/srv/lobby
  - game: started address=127.0.0.1:30000 port=30000 domain=server target=/srv/game run_id=f4e3d2c1
```

#### JSON

结构定义：

```ts
type ReloadOutput = {
  server: string;
  cluster_configured: boolean;
  proxy_running: boolean;
  reloaded_proxy: boolean;
  remote: {
    path: string;
    ssh: string;
    destination: string | null;
    executable: string;
  } | null;
  routes: {
    route: string;
    address: string | null;
    action: "external" | "reused" | "started" | "skipped" | "failed";
    target: string | null;
    domain: "server" | "node" | null;
    port: number | null;
    run_id: string | null;
  }[];
  issues: {
    parent: string;
    route: string;
    target: string | null;
    message: string;
  }[];
};
```

示例：

```json
{
  "server": "/srv/proxy",
  "cluster_configured": true,
  "proxy_running": true,
  "reloaded_proxy": true,
  "remote": null,
  "routes": [
    {
      "route": "lobby",
      "address": "127.0.0.1:25565",
      "action": "reused",
      "target": "/srv/lobby",
      "domain": "server",
      "port": 25565,
      "run_id": null
    },
    {
      "route": "game",
      "address": "127.0.0.1:30000",
      "action": "started",
      "target": "/srv/game",
      "domain": "server",
      "port": 30000,
      "run_id": "f4e3d2c1"
    }
  ],
  "issues": []
}
```

### 备注

- **单实例节点**：未配置 `[cluster]` 时要求 Velocity 正在运行，直接发送 `velocity reload`。
- **单层作用域**：配置 `[cluster]` 时仅对齐当前节点的直接 `[cluster.servers]`，对嵌套子 Velocity 节点需单独执行 `reload`。
- **移除路由处理**：从 `[cluster.servers]` 中移除的子服会同步从 `velocity.toml` 与关服跟踪列表中移除。
- **代理未运行时**：集群模式下仍可对齐子服并更新 `velocity.toml`，输出结果标记为 `Cluster synced`。
