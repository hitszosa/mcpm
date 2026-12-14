# 并发锁调试（`mcpm debug lock`）

用于手动获取并持续持有 mcpm 的操作系统文件锁，以便复现或验证并发读写、运行态互斥与远端锁争用场景。

[English](../../docs/debug/lock.md)

## `mcpm debug lock server`

在目标主机（本机或通过 `--ssh` 指定的远端主机）上获取指定服务端工作区的操作系统文件锁并保持持有，直到收到 `Ctrl+C` 后释放锁并退出。

```text
mcpm debug lock server [OPTIONS] <SERVER> --name <NAME> --type <TYPE>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<SERVER>` | 必填，目标主机上的服务端工作区目录路径 |
| `--name <NAME>` | 必填，锁类型：`server`（工作区协调锁 `.mcpm/server.lock`）或 `running`（运行态活跃锁 `.mcpm/run/running.lock`） |
| `--type <TYPE>` | 必填，锁模式：`shared`（共享读锁，要求锁文件已存在）或 `exclusive`（独占写锁，缺失时创建锁文件） |

全局选项（含 `--ssh`、`--ssh-daemon` 与 `--remote-logs`）见 [总览](../README.md)。

### 示例

```sh
# 获取并持有本机服务端工作区协调独占锁
mcpm debug lock server ./my-server --name server --type exclusive

# 获取并持有运行态共享锁
mcpm debug lock server ./my-server --name running --type shared

# 在远端主机上获取服务端独占锁
mcpm --ssh 'ssh user@host' debug lock server /srv/my-server --name server --type exclusive

# 以 NDJSON 事件流输出加锁与释放状态
mcpm debug lock server ./my-server --name server --type exclusive --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 获取锁与释放锁时各即时输出一次提示 |
| `json` | `--json` / `--format json` | 以两阶段 NDJSON 事件流输出（先 `acquired`，`Ctrl+C` 后输出 `released`） |

### 输出格式

#### Console

终端下输出带高亮的加锁提示与释放提示：

```text
Acquired exclusive server lock: `/srv/my-server/.mcpm/server.lock`
Press Ctrl+C to release
Released lock: `/srv/my-server/.mcpm/server.lock`
```

重定向（非终端）下逐行输出状态事件：

```text
acquired exclusive server lock: /srv/my-server/.mcpm/server.lock
released exclusive server lock: /srv/my-server/.mcpm/server.lock
```

#### JSON

结构定义（每阶段输出一行紧凑 NDJSON 对象并立即刷新）：

```ts
type ServerLockEvent = {
  event: "acquired" | "released";
  name: "server" | "running";
  mode: "shared" | "exclusive";
  path: string;
};
```

示例（加锁成功时）：

```json
{"event":"acquired","name":"server","mode":"exclusive","path":"/srv/my-server/.mcpm/server.lock"}
```

示例（按下 `Ctrl+C` 释放锁后）：

```json
{"event":"released","name":"server","mode":"exclusive","path":"/srv/my-server/.mcpm/server.lock"}
```

### 备注

- **立即失败**：当目标锁已被冲突持有者占用，或使用 `--type shared` 时对应锁文件尚不存在，命令立即返回错误并以退出码 `1` 退出；`shared` 模式失败时保持目标目录原状，不创建新文件。
- **正常释放退出码**：按下 `Ctrl+C` 释放锁并输出释放事件后，命令以退出码 `0` 正常结束；若持锁期间远端连接或锁流意外中断，返回退出码 `1`。
- **远端支持**：本命令是 `debug` 命令族中唯一支持 `--ssh` 的子命令，传入 `--ssh` 后通过远端 `kaccod` 在远端主机上持有锁，直至本机 `Ctrl+C` 中断后释放。
