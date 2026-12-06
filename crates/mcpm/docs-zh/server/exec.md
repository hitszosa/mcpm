# 执行命令

`mcpm exec` 在不进入 `attach` 界面的情况下向正在运行的服务端发送 Minecraft 命令，适合脚本编排与自动化运维。

> **Velocity 节点自动路由**：当 `-s`/`--server` 在目标 Host 上解析为 Velocity 节点工作区时，`mcpm exec` 自动路由至 [Velocity 节点命令执行](../node/operations.md#mcpm-node-exec)（通过 Java `stdin` 投递；传入 `-r`/`--require-rcon` 报错）。

目标选择见 [README](README.md)。

## 命令形式

```text
mcpm exec [OPTIONS] [--] <COMMAND...>
mcpm exec [OPTIONS] -i
```

## 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote workspace，默认当前目录 `.`。 |
| `-r`, `--require-rcon` | 要求必须通过 RCON 执行；若 RCON 不可用则直接报错，不降级写入 stdin。 |
| `-i`, `--stdin` | 从标准输入逐行读取命令并串行发送（忽略空白行）；与位置命令和 `--command-id` 互斥。 |
| `-f`, `--force` | 服务端尚未进入 `Done` 状态时允许强制发送。 |
| `--command-id <ID>` | 为单条命令指定幂等请求 ID（1–128 字节）；省略时自动生成 UUID。 |

通用选项 `--ssh`、`--ssh-daemon`、`--raw`、`--log-level`、`--remote-logs` 见 [README](../README.md#通用选项)。

## 示例

```sh
mcpm exec -s ./server "list"
mcpm exec -s ./server -r "gamerule keepInventory true"
mcpm exec -s ./server -- tp Steve -10 64 -20
printf 'say Maintenance soon\nsave-all\n' | mcpm exec -s ./server -r -i
mcpm --ssh 'ssh user@host' exec -s /srv/minecraft -r "list"
```

## 行为

- **就绪检查**：默认要求服务端处于 `Running · Done` 状态，否则拒绝发送并报错提示当前状态。使用 `-f` 可覆盖该限制；实例已退出时始终报错。
- **字面转发**：仅发送 Minecraft 服务端命令，不解析 `attach` 中的 `@stop`、`@kill`、`@detach` 等交互内置命令。启停操作请使用 [`mcpm stop` / `mcpm kill`](control.md)。
- **参数拼接**：传入单个参数时保留原样；传入多个参数时以单个空格拼接。命令包含负坐标或以 `-` 开头的参数时，使用 `--` 分隔。单条命令不能包含换行或空字节，最大 16 KiB。
- **批量执行**：使用 `-i` 时按行顺序发送非空命令，任一条失败立即中止并返回非零退出码。
- **跨进程幂等**：显式传入 `--command-id <ID>` 时，在同一次运行内使用相同 ID 与相同命令重试不会重复执行，而是返回已记录的结果；使用相同 ID 发送不同命令文本会报错拒绝。
- **多监听器可见**：命令以普通用户身份发送，已 `attach` 的终端会按既有规则收到其他监听器的执行回执。

## 输出模式与退出码

| 通道与结果 | Console | Raw（`--raw` 或 stdout 重定向） | 退出码 |
| --- | --- | --- | --- |
| RCON 成功 | stdout 输出清洗后的响应；空响应在 stderr 给出简短提示 | stdout 仅输出原始 RCON 响应正文；空响应无 stdout | `0` |
| stdin 发送 | stdout 为空；stderr 提示已通过 stdin 发送且无同步回执 | stdout 为空；stderr 提示已通过 stdin 发送 | `0` |
| 未就绪 / RCON 不可用（`-r`）/ 已退出 / 结果未知 | stderr 输出错误链 | stderr 输出错误链 | 非零 |
