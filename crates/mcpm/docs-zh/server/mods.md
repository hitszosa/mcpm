# 服务端 Mod 检查与依赖图

针对已登记的 Mod 服务端执行依赖健康检查、依赖图导出与树形查看。命令自动使用服务端登记的 `mods/` 目录、Loader、Minecraft 版本及对应运行环境组件，同时支持本地服务端、显式 `--ssh` 与已登记的 Remote 工作区。目标选择见 [服务端概览](README.md)。

> 注：其余服务端 Mod 命令（`list`、`info`、`deps`、`digest`、`cache`）目前仍参见[旧版服务端 Mod 文档](../legacy/server/mods.md)；远程来源命令见[服务端 Mod 来源](mods-source.md)。

[English](../../docs/server/mods.md)

## `mcpm mods check`

检查已登记服务端的 Mod 依赖健康状态，检出缺失依赖、版本不兼容、冲突宣言、重复顶层 Mod 以及无法识别的归档，并通过退出码反馈结果。

```text
mcpm mods check [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.`。 |
| `--no-cache` | 禁用本次操作的 Mod 缓存查询，直接解析文件。 |
| `-p`, `--parallelism <COUNT>` | 并发识别 Mod 文件的最大数量，须为正整数。 |
| `--external <LOADER:MODID[:VERSION]>` | 追加额外的外部运行组件，可重复指定；与服务端自动注入的运行组件合并。 |
| `--include-disabled` | 将 `.jar.disabled` 文件一并纳入检查；默认仅检查启用的 `.jar` 文件。 |
| `--allow-incomplete` | 将识别失败视为警告，不因此返回非零退出码。 |
| `-H`, `--headers` | 在 Raw 模式下输出 TSV 列名表头；Console 模式下忽略。 |

### 示例

```sh
mcpm mods check -s ./server
mcpm mods check -s ./server --include-disabled --no-cache -p 4
mcpm --raw mods check -s ./server -H
mcpm --ssh 'ssh user@host' mods check -s /srv/minecraft
```

### 行为与退出码

- 自动根据服务端登记信息选择 Loader，并注入服务端对应的运行环境组件（如 Minecraft、Loader 版本），无需手动重复声明。
- 插件服务端核心（`paper`、`purpur`、`folia`、`leaves`）不包含 Mod 加载器，执行本命令时会明确报错。
- 问题类型、退出码规则（全部健康且识别完整时返回 `0`，否则返回 `1` 并在 stderr 输出摘要）以及 Console / Raw 7 列 TSV 格式与 [`mcpm-tools mods check`](../mods/check.md) 完全一致。

---

## `mcpm mods dep-graph`

为已登记服务端构建依赖图或查看依赖树。服务端仅提供 `build` 与 `view` 两个子命令（离线快照统计请使用独立端 [`mcpm-tools mods dep-graph stats`](../mods/dep-graph.md#mcpm-tools-mods-dep-graph-stats)）。

### `mcpm mods dep-graph build`

在目标服务端主机上构建依赖图并将 JSON 导出至本机。

```text
mcpm mods dep-graph build [OPTIONS]
```

#### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.`。 |
| `-o`, `--output <FILE>` | 将图 JSON 写入本地文件，已有文件会被覆盖。省略时写入 stdout。 |
| `--no-cache` | 禁用本次操作的 Mod 缓存查询，直接解析文件。 |
| `-p`, `--parallelism <COUNT>` | 并发识别 Mod 文件的最大数量，须为正整数。 |
| `--external <LOADER:MODID[:VERSION]>` | 追加额外的外部运行组件，可重复指定。 |
| `--include-disabled` | 将 `.jar.disabled` 文件一并纳入构图。 |

#### 示例

```sh
mcpm mods dep-graph build -s ./server -o graph.json
mcpm mods dep-graph build -s ./server --no-cache | mcpm-tools mods dep-graph stats
mcpm --ssh 'ssh user@host' mods dep-graph build -s /srv/minecraft -o remote-graph.json
```

省略 `-o` 且 stdout 为交互终端（未重定向且未传 `--raw`）时，命令会在构图前立即停止并报错，防止大体积 JSON 刷屏。

### `mcpm mods dep-graph view`

直接查看已登记服务端的彩色依赖树，或离线查看已导出的图 JSON。

```text
mcpm mods dep-graph view [OPTIONS] [LOADER:MODID]...
```

#### 选项

| 选项 | 说明 |
| --- | --- |
| `-i`, `--from-file <FILE>` | 离线读取本地保存的图 JSON（别名 `--input`）；传入 `-` 时从 stdin 读取。与 `--ssh`、`-s`、`--no-cache`、`--include-disabled`、`--external`、`--parallelism` 互斥。 |
| `-s`, `--server <PATH>` | 实时模式下指定的已登记服务端目录或 Remote 工作区，默认 `.`。 |
| `--no-cache` | 实时模式下禁用本次缓存查询。 |
| `--include-disabled` | 实时模式下包含 `.jar.disabled` 文件。 |
| `--external <LOADER:MODID[:VERSION]>` | 实时模式下追加外部运行组件，可重复指定。 |
| `--parallelism <COUNT>` | 实时模式下并发识别的最大数量（仅长选项，`-p` 保留给 `--problem`）。 |

筛选与展示选项（`[LOADER:MODID]...`、`-R`/`--reverse`、`-S`/`--ignore-isolated-root`、`-g`/`-G`/`-X`、`-t`/`-T`、`-r`/`--rule`、`-p`/`--problem`、`--duplicate-primary`/`--no-duplicate-primary`）与 [`mcpm-tools mods dep-graph view`](../mods/dep-graph.md#视图与筛选选项) 一致。

#### 示例

```sh
# 实时查看服务端问题树
mcpm mods dep-graph view -s ./server -p

# 实时查看某个 Mod 的反向被依赖关系
mcpm mods dep-graph view -s ./server fabric:fabric-api -R

# 离线查看已保存的快照或通过管道查看
mcpm mods dep-graph view -i graph.json --problem
mcpm mods dep-graph build -s ./server | mcpm mods dep-graph view -p
```

#### 实时与离线模式

- 显式传入 `-i` / `--from-file`（或 `--input`）时走本地离线模式。
- 未传入 `-i`，且未显式传入 `-s`、实时构建选项或 `--ssh`，同时 stdin 非终端且包含非空数据时，自动从 stdin 读取图 JSON 走离线模式。
- 其他情况均走实时模式，在目标服务端主机一次完成构图与筛选并返回结果树。

全局输出、颜色与日志开关见[通用选项](../README.md#通用选项)。
