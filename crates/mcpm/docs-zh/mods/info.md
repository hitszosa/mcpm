# `mcpm-tools mods info`

检查一个或多个 Mod 文件的元数据、启用状态、嵌套归档声明与依赖列表。在 Console 模式下呈现分级可读详情，在 Raw 模式下输出每文件一行的紧凑 NDJSON。

[English](../../docs/mods/info.md)

## 命令形式

```text
mcpm-tools mods info [OPTIONS] [INPUT]...
```

## 参数与选项

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项。 |
| `--file <FILE>` | 仅按文件路径选择，不回退到 Mod ID 或名称；可重复指定。 |
| `--modid <MODID>` | 仅按精确 Mod ID 选择；可重复指定。 |
| `--name <NAME>` | 仅按精确显示名称选择；可重复指定。 |
| `-a`, `--all` | 检查目标目录中的全部 `.jar` 与 `.jar.disabled` 文件；与查询参数互斥。 |
| `--input <TYPE>` | 控制 stdin 行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name`。 |
| `-d`, `--directory <PATH>` | 相对文件名、`modid` / `name` 查找及 `--all` 的目标目录，默认 `.`。 |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别的加载器（`forge`、`neoforge`、`fabric`）。 |
| `-p`, `--parallelism <COUNT>` | `--all` 与按 Mod ID / 名称建立索引时的并发读取数，默认 `10`；多个独立文件输入仍按序处理。 |
| `--no-cache` | 跳过只读缓存，直接解析归档。 |
| `--cache-dir <PATH>` | 使用指定的已初始化缓存目录；与 `--no-cache` 互斥。 |

## 示例

```sh
# 查看单个 Mod 文件的完整信息
mcpm-tools mods info ./mods/sodium.jar

# 在指定目录按 Mod ID 检查并限制加载器
mcpm-tools mods info -d ./mods --modid fabric-api -l fabric

# 输出目录下全部 Mod 的 Raw NDJSON，并用 jq 提取 modid 与版本
mcpm-tools mods info -d ./mods -a --raw | jq -r '.metadata[].records[].info | "\(.modid)\t\(.version)"'

# 通过 SSH 在远端主机查询
mcpm-tools --ssh 'ssh user@host' mods info -d /srv/mods --modid create
```

## 输出模式

### Console 模式（终端默认）

逐文件打印路径、启用状态（`enabled` / `disabled`）、各加载器下的 Mod 名称、ID、版本、嵌套声明与依赖详情；多个文件之间以空行分隔，末尾显示被加载器过滤的文件计数与只读缓存命中汇总。

### Raw 模式（`--raw` 或 stdout 重定向）

采用 **NDJSON**（每选中文件一行紧凑 JSON），不输出空行分隔符，也不输出末尾汇总行。每行 JSON 对象包含以下顶层字段：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `path` | string | 外层归档路径。 |
| `filename` | string | 外层归档文件名。 |
| `enabled` | boolean | 文件是否启用（`.jar` 为 `true`，`.jar.disabled` 为 `false`）。 |
| `metadata` | array | 各识别成功的加载器记录，每项含 `loader`、`loader_name` 与 `records`（每条记录含 `info` 与嵌套链 `source`）。 |
| `failed_loaders` | array | 识别失败的加载器 ID 列表；即便 `metadata` 为空，只要存在失败加载器仍会完整输出该文件记录。 |

## 选择与错误处理

- 未提供任何选择目标且未传 `-a` / `--all` 时，向 stderr 提示用法并以非零状态退出。
- 未限制加载器时，所有加载器均无法识别的文件视为错误；指定了 `-l` / `-L` 时，未被所选加载器识别且无错误的文件会被忽略。
- 单个文件或加载器解析失败时，错误写入 stderr 并继续处理后续文件，最终以非零状态退出。

## 共用行为

目标选择、Loader 选择、只读缓存与 SSH 执行规则见 [Mod 命令族概览](README.md#共用行为)。
