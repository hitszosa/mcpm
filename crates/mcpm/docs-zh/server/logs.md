# 日志查看

`mcpm logs` 以只读方式查看或持续跟随托管运行产生的日志，支持正在运行的服务端以及最近一次已退出的留存日志。

> **Velocity 节点自动路由**：当 `-s`/`--server` 在目标 Host 上解析为 Velocity 节点工作区时，`mcpm logs` 自动路由至 [Velocity 节点日志](../node/operations.md#mcpm-node-logs)。

目标选择见 [README](README.md)。

## 命令形式

```text
mcpm logs [OPTIONS]
```

## 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote workspace，默认当前目录 `.`。 |
| `-n`, `--lines <LINES>` | 显示最近若干逻辑行；未指定 `--all` 或 `--since-cursor` 时默认 `100`。 |
| `-a`, `--all` | 输出当前保留缓冲中的全部日志。 |
| `-f`, `--follow` | 持续跟随实时输出，直到 Java 退出或按下 Ctrl+C；默认不开启。 |
| `--source <SOURCE>` | 过滤输出流：`all`（默认）、`stdout`、`stderr`。 |
| `--since-cursor <SEQ>` | 仅输出大于等于指定单调字节游标 `SEQ` 的新增日志。 |
| `--print-cursor` | 结束后向 stderr 输出最终字节游标与运行 ID，供下次 `--since-cursor` 增量读取。 |

`-n`、`--all` 与 `--since-cursor` 三者互斥。通用选项 `--ssh`、`--ssh-daemon`、`--raw`、`--log-level`、`--remote-logs` 见 [README](../README.md#通用选项)。

## 示例

```sh
mcpm logs -s ./server
mcpm logs -s ./server -n 50 -f
mcpm logs -s ./server -a --source stderr
mcpm logs -s ./server -n 50 --print-cursor
mcpm logs -s ./server --since-cursor 1048576 --print-cursor
mcpm --ssh 'ssh user@host' logs -s /srv/minecraft -f
```

## 行为与数据源

- **只读**：该命令只读取日志，不更改服务端运行状态。在 `-f` 模式下按 Ctrl+C 退出当前客户端（退出码 `130`），运行中的服务端不受影响。
- **数据源**：读取托管运行维护的日志缓冲（stdout 与 stderr 各自最多保留 1 MiB）；最近一次已退出运行的留存日志同样可读。对已退出实例使用 `-f` 时，输出完留存日志后正常返回 `0`。
- **游标增量读取**：传入 `--since-cursor <SEQ>` 时，若 `SEQ` 超出当前运行已产生的最大字节游标，命令报错退出；若中间存在因超出保留上限而淘汰的日志，缺失区间（`Gap`）提示写入 stderr，不混入 stdout 日志内容。

## 输出模式

| 模式 | 选择方式 | 行为 |
| --- | --- | --- |
| Console | 终端 stdout 默认 | 对可识别的 Minecraft 日志头着色；Java stderr 标注 `[java stderr] `；`Gap` 与游标输出到 stderr。 |
| Raw | `--raw` 或 stdout 重定向 | stdout 直接输出原始字节，无颜色与前缀；`Gap` 与游标（`cursor=<SEQ>\trun_id=<ID>`）写入 stderr。 |
