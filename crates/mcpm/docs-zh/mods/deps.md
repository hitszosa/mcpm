# `mcpm-tools mods deps`

列出一个或多个 Mod 文件中每个已识别 Mod 的直接依赖声明（含版本要求、运行端与来源归档路径）。此命令仅展示静态声明，不执行依赖求解或冲突检查。

[English](../../docs/mods/deps.md)

## 命令形式

```text
mcpm-tools mods deps [OPTIONS] [INPUT]...
```

## 参数与选项

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项。 |
| `--file <FILE>` | 仅按文件路径选择；可重复指定。 |
| `--modid <MODID>` | 仅按精确 Mod ID 选择；可重复指定。 |
| `--name <NAME>` | 仅按精确显示名称选择；可重复指定。 |
| `-a`, `--all` | 检查目标目录中的全部 `.jar` 与 `.jar.disabled` 文件；与查询参数互斥。 |
| `--input <TYPE>` | 控制 stdin 行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name`。 |
| `-d`, `--directory <PATH>` | 相对文件名、`modid` / `name` 查找及 `--all` 的目标目录，默认 `.`。 |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别的加载器（`forge`、`neoforge`、`fabric`）。 |
| `-p`, `--parallelism <COUNT>` | `--all` 与按 Mod ID / 名称建立索引时的并发读取数，默认 `10`。 |
| `--no-cache` | 跳过默认只读缓存，直接解析归档。 |
| `--cache-dir <PATH>` | 使用指定的已初始化缓存目录；与 `--no-cache` 互斥。 |
| `--path-style <STYLE>` | 控制来源归档路径格式：`full`（默认）、`inner` 或 `outer`。 |
| `-H`, `--headers` | 在 Raw TSV 模式下首行输出列名表头；Console 模式忽略此选项。 |

## 示例

```sh
# 以可读格式查看单个 Mod 的依赖声明
mcpm-tools mods deps ./mods/create.jar

# 输出目录下所有 Mod 的 9 列 Raw TSV（含表头）
mcpm-tools mods deps -d ./mods -a --raw -H

# 跳过缓存并使用最内层文件名展示嵌套来源
mcpm-tools mods deps ./mods/example.jar --no-cache --path-style inner

# 通过 SSH 在远端主机查询
mcpm-tools --ssh 'ssh user@host' mods deps -d /srv/mods --modid create -H --raw
```

## 输出模式

### Console 模式（终端默认）

按外层文件、加载器与 Mod 分组展示名称、ID、版本、归档来源以及所有声明的依赖条目。无依赖声明的 Mod 显示 `Dependencies: none declared`。若部分加载器解析失败，文件顶部标记 `Identification: incomplete` 并列出失败的加载器 ID。

### Raw 模式（`--raw` 或 stdout 重定向）

每条依赖声明输出一行 9 列 TSV（所有字段内的制表符、换行符与反斜杠均转义）。没有任何依赖声明的 Mod 不输出空行或占位行；传入 `-H` / `--headers` 时在首行输出以下表头：

```text
path	source	loader	modid	version	dep_kind	dep_modid	version_req	side
```

| 列名 | 说明 |
| --- | --- |
| `path` | 外层归档路径。 |
| `source` | 声明所在的归档路径，遵循 `--path-style`（`full` 下嵌套归档以 `!` 拼接，`inner` 取最内层文件名，`outer` 取外层文件名）。 |
| `loader` | 小写加载器 ID（`forge`、`neoforge`、`fabric`）。 |
| `modid` | 声明方的 Mod ID。 |
| `version` | 声明方的版本号。 |
| `dep_kind` | 小写依赖类型：`required`、`optional`、`recommended`、`suggested`、`breaks` 或 `conflicts`。 |
| `dep_modid` | 目标依赖的 Mod ID。 |
| `version_req` | 格式化后的版本约束（如 `*`、`>=1.20.1`、`(^1.0.0 && <2.0.0)`）。 |
| `side` | 小写运行端限定：`client`、`server`、`both`；未声明时为空串。 |

## 缓存与错误处理

- 默认以只读方式复用 `~/.mcpm/cache/mods` 中的已缓存加载器元数据；传入 `--no-cache` 可强制直接解析归档。
- 未提供任何选择目标且未传 `-a` / `--all` 时，向 stderr 提示用法并以非零状态退出。
- 单个文件或加载器解析失败时，错误写入 stderr 并继续处理后续文件，最终以非零状态退出。

## 共用行为

目标选择、Loader 选择、归档路径样式、只读缓存与 SSH 执行规则见 [Mod 命令族概览](README.md#共用行为)。
