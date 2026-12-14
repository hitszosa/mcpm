> 尚未迁移到新文档体系。此处保留旧文档；已迁移命令以文档根目录中的新版本为准。

# mcpm 命令参考

所有入口共享同一套实现和配置：

| 可执行文件 | 命令 |
| --- | --- |
| `mcpm`、`mcpm-server` | 服务端命令（`new`、`init`、`info`、`config`、`launch`、`attach`、`status`、`reload`、`logs`、`exec`、`stop`、`kill`、`wait`、`add-loader`、`mods`、`stash`）、`node`、`crash-report`、`debug` |
| `mcpmc`、`mcpm-client` | `list`、`check`、`launch` |
| `mcpm-tools` | `cache`、`crash-report`、`customize`、`debug`、`mods`、`server`、`node`、`client` |

长短名称行为一致，帮助使用所选名称。Tools 暴露完整命令树，包含 server、node 与 client 命令根。所有支持远端执行的命令（`server`、`node`、`mods`、`cache`、`crash-report`、`debug lock`）均通过可复用的 `kaccod` link 运行。

检查命令只读取 Mod 归档；`mcpm-tools mods cache` 显式存储文件与摘要，可选择硬链接保护。依赖图可另存为文件。

[客户端列表](client/list.md) · [完整性检查](client/check.md) · [启动客户端](client/launch.md)

[初始化服务端](../server/basics.md#mcpm-init) · [服务端信息](../server/basics.md#mcpm-info) · [服务端 Mod 管理](../server/mods.md) · [服务端 Mod 来源](../server/mods-source.md)

[Mod 命令](../mods/README.md)：[list](../mods/list.md) · [info](../mods/info.md) · [cache](../mods/cache.md) · [deps](../mods/deps.md) · [dep-graph](../mods/dep-graph.md)

[自定义界面](customize.md) · [崩溃报告解析](#crash-report-info) · [调试命令](#debug-命令)（[调色板](debug/palette.md) · [递归帮助](../debug/all-help.md)）

[远程执行与旧会话协议](remote.md)

[Mod 缓存管理](cache.md) · [Mod 文件备份](../mods/backup.md)

[English](../../docs/legacy/README.md)

## 快速开始

```sh
mcpmc list "$HOME/Downloads/.minecraft"
mcpmc launch 1.18.1 --directory "$HOME/Downloads/.minecraft" --java /path/to/java
mcpm-tools mods list
mcpm-tools mods list mods/ example.jar other-mods/
mcpm-tools mods info example.jar another.jar.disabled
mcpm-tools mods deps example.jar --loader fabric
mcpm-tools mods list mods/ --tsv -C MF > mods.tsv
```

使用 `cargo build --manifest-path crates/mcpm/Cargo.toml --release --bins` 构建全部程序。
`cargo run --manifest-path crates/mcpm/Cargo.toml -- info` 默认启动 `mcpm`。
其他入口使用 `--bin` 选择：

```sh
cargo run --manifest-path crates/mcpm/Cargo.toml --bin mcpmc -- list
cargo run --manifest-path crates/mcpm/Cargo.toml --bin mcpm-tools -- mods list
```

## 全局选项

`--ssh`、`--ssh-daemon`、`--remote-logs` 是服务端和 Tools 的全局选项。显式 `--ssh` 始终优先于 workspace 登记。所有支持远端执行的命令均通过可复用 `kaccod` link 运行。参见[远程执行](remote.md)。

```text
mcpm-tools [OPTIONS] <COMMAND>
```

| 选项 | 说明 |
| --- | --- |
| `--format <tui\|console\|tsv\|json>` | 选择输出格式（位于 `Output options` 分组）；另有互斥快捷开关 `--tui`、`--console`、`--tsv`、`--json`。 |
| `--log-level LEVEL` | 控制 stderr 诊断日志级别：off、error、warn（默认）、info、debug、trace。可放在子命令之前或之后。 |
| `--remote-logs` | 在 stderr 显示远端日志，默认隐藏，并遵循 `--log-level`；远端错误始终显示。 |
| `-h`、`--help` | 显示当前命令的帮助。 |
| `-V` | 在顶层显示程序版本。 |
| `--version` | 显示版本、构建身份（`official` / `unofficial`）、构建配置、Git commit ID 和构建时记录的贡献者（提交数、姓名、邮箱）；无法读取 Git 信息时标明对应信息不可用。 |

详细信息展示完整 Commit ID；受跟踪文件存在已暂存或未暂存的变更时追加 ` + modified`，未跟踪文件不计入。信息在构建时记录，不受运行目录影响。

非正式构建的版本号追加 `+<commit 前六位>`；有受跟踪文件变更时使用 `+<commit 前六位>.modified`；无法读取 Git 信息时追加 `+unknown`。`-V` 与 `--version` 使用同一版本号，官方构建保留 Cargo 包版本。

非正式发布的 release 构建在执行命令时向 stderr 提示：该程序可能来自第三方构建，或包含尚未正式发布的改动。提示不改变命令结果和退出状态；在 `json` 模式下默认静默以免污染 `stderr` JSON 通道（其余模式下 `--log-level off` 不隐藏它）。Debug 构建不显示启动提示，`-V` 仅显示程序名称和版本。

全局输出选项可放在子命令之前或之后：

```sh
mcpm-tools --tsv mods deps example.jar
mcpm-tools mods list mods/ --json
```

使用各命令的帮助查看可用参数：

```sh
mcpm --help
mcpmc list --help
mcpmc check --help
mcpmc launch --help
mcpm-tools mods list --help
mcpm-tools mods info --help
mcpm-tools mods cache --help
mcpm-tools mods deps --help
mcpm-tools mods dep-graph build --help
mcpm-tools mods dep-graph stats --help
mcpm-tools mods dep-graph view --help
```

## `crash-report info`

`crash-report info <FILE>`（`mcpm`、`mcpm-server`、`mcpm-tools` 均提供，支持 `--ssh`）解析 Minecraft 崩溃报告文件头，提取崩溃类型、时间与描述。

```sh
mcpm crash-report info ./crash-reports/crash-2026-05-01_14.30.00-server.txt
mcpm crash-report info --tsv -H --columns type,time,description,path ./crash-reports/crash.txt
mcpm crash-report info --json ./crash-reports/crash.txt
```

- **模式**：`console`、`tsv`、`json` | 终端默认：`console` | 非终端默认：`tsv`（受 `cli.toml` `[output] non_tty_format` 影响）。请求 `--tui` 以退出码 `2` 报错。
- **Console**：`Interactive` 彩色输出 `Crash Report at <path>` 与 `Type`、`Time`、`Description`（缺失值灰显为 `unknown`）；`Plain` 输出同样内容的无 ANSI 纯文本且不截断。
- **TSV**（`Output options`：`-H`/`--headers`、`--columns`、`--column`）：
  - 默认列（3 列）：`type`、`time`、`description`
  - 全部可选列（4 列，规范顺序）：`type`、`time`、`description`、`path`
  - `type` 为 `watchdog`、`others` 或 `unknown`；`time` 为 `YYYY-MM-DD HH:MM:SS`（非零纳秒附加小数位）或空串；缺失的 `description` 为空串。
- **JSON**（`--json`）：顶层 JSON **Object**（`time` 为 ISO 8601 本地时间 `YYYY-MM-DDTHH:MM:SS[.fff]` 或 `null`；`description` 为 `string | null`）：
  ```json
  {"path":"./crash-reports/crash-2026-05-01_14.30.00-server.txt","type":"watchdog","time":"2026-05-01T14:30:00","description":"Watching Server"}
  ```
- **退出码**：成功退 `0`；文件不存在、非有效崩溃报告或 SSH 失败退 `1`；用法错误或 `--tui` 退 `2`。

## `debug` 命令

`mcpm`、`mcpm-server`、`mcpm-tools` 均提供。仅 `debug lock` 支持 `--ssh`；其余所有 `debug` 子命令均为纯本机命令，传入 `--ssh` 以退出码 `1` 报错。

| 命令 | 支持模式 | 终端默认（TTY） | 重定向默认（非 TTY） | 受 `cli.toml` `non_tty_format` 影响 | JSON 顶层形态 |
| --- | --- | --- | --- | --- | --- |
| `debug hello` | `console`, `json` | `console` | `console`（Plain） | 否 | Object |
| `debug palette` | `tui`, `console`, `json` | `tui` | `console`（Plain） | 否 | Object |
| `debug all-help` | `console`, `json` | `console` | `console`（Plain） | 否 | Object |
| `debug lock server` | `console`, `json` | `console` | `console`（Plain） | 否 | NDJSON |
| `debug validate` | `console`, `tsv`, `json` | `console` | `tsv` | 是 | Object |

- **`debug hello`**：输出当前安装版本信息与服务端管理快速入门（`Console`、`JSON`；不支持 `TSV`）。JSON 顶层 Object 字段：`message`、`version`、`channel`、`profile`、`commit`、`unofficial`（`boolean`）、`executables`（`{server, tools, client}`）与 `quick_start`（`[{title, command, notes}]`）。
- **`debug palette`**：预览 17 种终端颜色与当前激活主题角色映射（`TUI`、`Console`、`JSON`；不支持 `TSV`）。详见[调试调色板](debug/palette.md)。
- **`debug all-help`**：先序递归导出当前可执行文件的全部命令长帮助（`Console`、`JSON`；不支持 `TSV`）。详见 [`debug all-help`](../debug/all-help.md)。
- **`debug lock server <SERVER> --name <server|running> --type <shared|exclusive>`**：获取并持有本机或远端（`--ssh`）服务器 OS 文件锁，直至收到 `Ctrl+C` 后释放（`Console`、`JSON`；不支持 `TSV`）。
  - `Console`：获锁与释放各立即刷出一行通知（`Interactive` 附 `Press Ctrl+C to release` 提示；`Plain` 省略该提示行）。
  - `JSON`（`--json`）：输出**两阶段实时 NDJSON** 事件流，每行立即刷新：
    ```json
    {"event":"acquired","name":"server","mode":"exclusive","path":"/srv/my-server/.mcpm/server.lock"}
    {"event":"released","name":"server","mode":"exclusive","path":"/srv/my-server/.mcpm/server.lock"}
    ```
  - 退出码：`Ctrl+C` 正常释放退 `0`（`--json` 下 `stderr` 0 字节）；无法获锁、`shared` 锁文件缺失或 SSH/流异常退 `1`；传 `--tsv` 或 `--tui` 退 `2`。
- **`debug validate [--exact]`**：核验当前运行的发行版安装目录（`<installation>/bin/<executable>` + `<installation>/manifest.json`）及全部已登记文件的 SHA-256；`--exact` 同时拒绝 `bin/` 下未列入清单的多余条目（`Console`、`TSV`、`JSON`）。
  - `Console`：逐项输出 `ok` / `failed` / `extra` 及底部汇总（`Plain` 输出无 ANSI 的 `<status> <path>[: <error>]` 与 `summary: valid=... root=... exact=... checked=... failed=... extra=...`）。
  - `TSV`（`Output options`：`-H`/`--headers`、`--columns`、`--column`）：全部 4 列默认输出：`file`、`status`（`ok` / `failed` / `extra`）、`sha256`（`extra` 行为空串）、`error`（`ok` 行为空串）。
  - `JSON`（`--json`）：顶层 Object `{valid, root, exact, checked, failed, extra: string[], files: [{path, sha256, status: "ok" | "failed", error: string | null}]}`。
  - 退出码与 `stderr`：全部通过退 `0`（`stderr` 0 字节）。当文件校验失败或 `--exact` 发现多余文件时，完整报告输出到 `stdout`，**`stderr` 保持 0 字节**，返回退出码 `1`。前置致命错误（非标准安装目录、缺少或无效 `manifest.json`）保持 `stdout` 0 字节、向 `stderr` 输出错误并退 `1`。传 `--tui` 退 `2`。

## 终端输出

当标准输出连接到终端时，`list` 根据终端宽度对齐列并换行。Mod 名等关键内容使用主色加粗，二级信息使用附色，路径和补充说明使用白色弱化；警告、成功、错误分别使用亮黄、亮绿、亮红。Loader 使用配置中的专属颜色。通过 [`mcpm-tools customize`](customize.md) 调整主题。依赖类型 `required` 使用白色加粗，`recommended` 使用附色，`suggested` 使用普通白色，`optional` 使用弱化文字，`breaks` 使用错误色，`conflicts` 使用警告色。

当 Loader 筛选跳过文件时，`list` 和 `info` 会在输出结束后空一行显示忽略文件的提示。`list --expanded` 还会列出被跳过的文件名。这些提示仅在 `Console` 模式下显示，在 `TSV` / `JSON` 模式下隐藏。

所有命令和诊断使用统一的四态输出模型（`tui`、`console`、`tsv`、`json`），详见[根文档](../README.md)：
- 显式传入当前命令不支持的输出模式时，立即报用法错误并以退出码 `2` 退出。
- 当 `stdout` 被重定向（非 TTY）时，支持 TSV 的命令默认输出 `tsv`，不支持 TSV 的命令默认输出无 ANSI 的纯文本 `console`（绝不默认 `json`）。
- `TSV` 使用制表符分列，不对齐和换行，所有支持 `tsv` 的命令均在 `Output options` 分组下提供 `-H`/`--headers` 与 `--columns`/`--column`；字段中的 `\`、`\t`、`\n`、`\r` 统一反斜杠转义。
- `JSON` 在 `stdout` 直接输出无顶层信封的业务 Object / Array / NDJSON；发生致命错误时 `stdout` 保持 0 字节，`stderr` 输出单行紧凑 `{"error": ...}` JSON 对象。
- 客户端命令在非交互或机器输出模式下需显式指定版本 ID（或对 `check` 使用 `--all`）。

设置 `NO_COLOR` 可禁用颜色，同时保留终端排版和提示：

```sh
NO_COLOR=1 mcpm-tools mods list mods/
```

## 退出状态

| 状态码 | 含义 |
| --- | --- |
| `0` | 成功完成，包括空结果或因 Loader 筛选而跳过文件。帮助和版本请求也返回成功。 |
| `1` | 发生操作或校验错误，例如路径无效、归档不可读、识别失败、校验不通过或输出失败。 |
| `2` | 命令行解析或输出模式用法错误，例如未知选项、互斥冲突、命令不支持所请求的模式、非终端强开 `--tui` 或非法 `MCPM_FORMAT`。 |
| `130` | 用户通过 `Ctrl+C` 中断阻塞操作。 |

## 诊断日志

全局 `--log-level` 使用 `tracing-subscriber` 控制 stderr 日志，默认 `warn`。
`info` 显示当前步骤及游戏进程启动、退出等重要事件；普通完成提示、会话清理、传输统计、
库选择、路径和最终脱敏 Java 参数列表使用 `debug`，
`trace` 增加每个 native 条目和必需文件检查的详情。

```sh
mcpmc --log-level info launch 1.18.1 --no-logging-config
mcpmc launch 1.18.1 --no-logging-config --log-level debug
```

日志写入 stderr，并与进度条协调显示。颜色遵循 `stderr` 终端状态、`NO_COLOR` 及输出模式（`json` 模式下默认静默非显式日志且禁用 ANSI 着色）。
日志级别不控制普通命令结果、操作失败诊断或游戏 stdout/stderr。
同时，每次运行会自动创建 `~/.mcpm/logs/YYYY-MM-DD/HH-MM-SS.nnnnnnnnn.log`，
日期和时间取程序启动时的本地时间，文件名兼容 Windows。同一时刻启动的进程在文件名冲突时追加 UUID，避免覆盖；跨午夜后继续写入同一文件。
文件固定记录到 `debug`（包括 error、warn、info、debug），独立于 `--log-level`；
即使 `--log-level off` 也会保留文件日志。文件包含时间戳、模块和错误链，不含颜色。
远端日志默认不在 stderr 显示，添加全局参数 `--remote-logs` 后才显示，并遵循 `--log-level`。远端操作错误始终以 `remote error:` 显示，不受这两个选项影响。文件日志和失败退出码不受此开关影响。
Remote 进程同样在远端用户的主目录保存日志。
启动命令日志对身份 token 和已知凭据参数脱敏，不记录环境变量的值。
