# 递归命令帮助（`mcpm debug all-help`）

[English](../../docs/debug/all-help.md)

## `mcpm debug all-help`

按先序遍历递归输出当前可执行文件的完整命令树长帮助（包含根命令、所有父命令组与叶子命令），适用于离线查阅、文档核对或脚本化索引命令用法。

```text
mcpm debug all-help [OPTIONS]
mcpm-server debug all-help [OPTIONS]
mcpm-tools debug all-help [OPTIONS]
```

### 选项

本命令无专属选项，仅接受全局输出选项（支持 `console` 与 `json`）及 `--log-level`。全局选项见 [总览](../README.md)。

### 示例

```sh
# 在终端中查看当前入口的完整命令帮助
mcpm debug all-help

# 导出完整工具集帮助到文本文件
mcpm-tools debug all-help > all-help.txt

# 导出服务端入口帮助到文本文件
mcpm-server debug all-help --console > server-help.txt

# 导出结构化命令树 JSON
mcpm-tools debug all-help --json > all-help.json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐段以 `=== <完整命令路径> ===` 分隔并输出各命令的完整长帮助 |
| `json` | `--json` / `--format json` | 输出包含可执行程序名、版本号与先序命令节点数组的单个 JSON 对象 |

### 输出格式

#### Console

每条命令以 `=== <完整命令路径> ===` 开头，随后输出与直接运行 `<命令> --help` 一致的完整帮助文本（终端下带主题高亮，重定向下为纯文本）：

```text
=== mcpm-tools ===

Inspect and manage Minecraft clients, servers and mods

Usage: mcpm-tools [OPTIONS] <COMMAND>

Commands:
  cache         Manage explicitly stored cache objects
...

=== mcpm-tools debug ===

Inspect mcpm's terminal presentation and diagnostics

Usage: mcpm-tools debug [OPTIONS] <COMMAND>
...

=== mcpm-tools debug all-help ===

Print long help for the root, every command group, and every command (Console, JSON).

Usage: mcpm-tools debug all-help [OPTIONS]
...
```

#### JSON

结构定义：

```ts
type AllHelpOutput = {
  program: string; // "mcpm" | "mcpm-server" | "mcpm-tools"
  version: string;
  commands: {
    path: string;
    segments: string[];
    name: string;
    about: string | null;
    aliases: string[];
    hidden: boolean;
    subcommands: string[];
    help: string;
  }[];
};
```

示例：

```json
{
  "program": "mcpm-tools",
  "version": "0.4.0",
  "commands": [
    {
      "path": "mcpm-tools debug all-help",
      "segments": [
        "mcpm-tools",
        "debug",
        "all-help"
      ],
      "name": "all-help",
      "about": "Print long help for the root, every command group, and every command (Console, JSON).",
      "aliases": [],
      "hidden": false,
      "subcommands": [],
      "help": "Print long help for the root, every command group, and every command (Console, JSON).\n\nUsage: mcpm-tools debug all-help [OPTIONS]\n"
    }
  ]
}
```

### 备注

- **遍历顺序与范围**：按先序遍历输出根命令、每个命令组及其子命令，自动跳过重复的 `help` 子命令；命令别名记录在 JSON 的 `aliases` 数组中，只遍历规范名称一次。
- **入口差异**：`mcpm` 与 `mcpm-server` 导出服务端与节点命令树；`mcpm-tools` 导出完整工具集命令树（含服务端、节点、客户端、Mod、缓存、崩溃报告、主题定制与调试命令）。
- **本机执行**：本命令仅在本机运行，传入 `--ssh` 时以退出码 `1` 返回错误。
