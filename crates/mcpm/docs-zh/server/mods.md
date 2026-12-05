# 服务端 Mod 管理（`mcpm mods`）

基于已登记服务端的 `mods/` 目录、声明加载器、Minecraft 版本与运行环境组件，执行 Mod 浏览、依赖检查、依赖图分析、摘要计算、显式缓存与远程安装管理。本地服务端、显式 `--ssh` 与已登记的 Remote workspace 使用完全一致的命令界面与行为。目标选择见[服务端概览](README.md)。

[English](../../docs/server/mods.md)

> 所有服务端入口（`mcpm mods`、`mcpm-server mods`、`mcpm-tools server mods`）提供完全相同的子命令；本文档以 `mcpm mods` 为例。

## 命令分组总览

命令按 `mcpm mods --help` 的功能分组组织：

| 分组 | 命令 | 说明 |
| --- | --- | --- |
| **Inspection** | `list`、`info`、`deps`、`digest` | 浏览、查询元数据与依赖声明、计算归档摘要。 |
| **Mod Management** | `install`、`enable`、`disable`、`remove`（`rm`） | 安装远程 Mod（详见[服务端 Mod 来源](mods-source.md#mcpm-mods-install)），以及带依赖预检的启停与安全删除。 |
| **Verification & Graph** | `check`、`dep-graph` | 检查依赖健康与重复 Mod 声明、构建并查看依赖图。 |
| **Remote Sources** | `source` | 结合服务端版本与加载器搜索、浏览、下载与识别远程 Mod（详见[服务端 Mod 来源](mods-source.md)）。 |
| **Caching & Backup** | `cache` | 按服务端声明的加载器显式缓存归档与识别摘要。 |

> 对使用插件核心（`paper`、`purpur`、`folia`、`leaves`）的服务端执行 `mods` 命令会返回明确错误。

## `mcpm mods list`

浏览或列出已登记服务端 `mods/` 目录中的 Mod 声明、版本、启用状态与加载器。

```text
mcpm mods list [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录，默认 `.`。 |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` | 可选过滤输入文件；未传任何输入时默认列出全部 Mod。文件路径相对于服务端 `mods/`（接受 `mods/` 前缀）。 |
| `-N`, `--no-ui` | 禁用 TUI，输出格式化 Console 列表。 |
| `-F`, `--filter <FILTER>` | 按 [Filter 语法](../mods/filter.md) 筛选显示行（支持 `@name`、`@modid`、`@version`、`@file`、`@status`、`@loaders`）。 |
| `-E`, `--expanded` | 展开全部分支或输出全部声明（含嵌套 Mod）。 |
| `-C <INMVFSL>` / `--columns` / `--column` | 选择列（默认：`index`、`name`、`modid`、`version`、`filename`、`loaders`；按需追加 `status`）。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出表头。 |
| `-p`, `--parallelism <COUNT>` | 并发读取外层归档的最大数量，默认 `10`。 |
| `--no-cache` | 跳过默认只读缓存，直接解析文件。 |

### 示例

```sh
mcpm mods list -s ./server
mcpm mods list -s ./server -N -C INMVFSL -F "@status =disabled"
mcpm mods list -s ./server --raw -H -E --index-type tree
mcpm --ssh 'ssh user@host' mods list -s /srv/minecraft -N -p 4
```

### 行为说明

- 仅使用服务端声明的加载器识别 Mod，不提供加载器覆盖选项。
- Raw 模式输出纯净 TSV（省略树缩进与 `[Fabric]` / `(+N mods)` 等装饰文本），详细列定义见 [`mcpm-tools mods list`](../mods/list.md)。

---

## `mcpm mods info`

检查服务端中选定 Mod 的详细元数据、启用状态、嵌套声明与依赖。

```text
mcpm mods info [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录，默认 `.`。 |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod；未提供任何选择且未传 `-a` 时以非零状态退出。 |
| `-p`, `--parallelism <COUNT>` | `--all` 与名称/ID 索引时的并发读取数，默认 `10`。 |
| `--no-cache` | 跳过默认只读缓存，直接解析归档。 |

### 示例

```sh
mcpm mods info -s ./server --modid create
mcpm mods info -s ./server -a --raw | jq -r '.path'
```

### 行为说明

- Console 模式输出可读详情与末尾只读缓存命中汇总；Raw 模式输出每文件一行的紧凑 **NDJSON**（含 `path`、`filename`、`enabled`、`metadata`、`failed_loaders`），格式详见 [`mcpm-tools mods info`](../mods/info.md)。

---

## `mcpm mods deps`

列出服务端中选定 Mod 的直接依赖声明与版本要求。

```text
mcpm mods deps [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录，默认 `.`。 |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod；空选择以非零状态退出。 |
| `-p`, `--parallelism <COUNT>` | `--all` 与名称/ID 索引时的并发读取数，默认 `10`。 |
| `--no-cache` | 跳过默认只读缓存，直接解析归档。 |
| `--path-style <STYLE>` | 来源归档路径格式：`full`（默认）、`inner` 或 `outer`。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出 9 列表头。 |

### 示例

```sh
mcpm mods deps -s ./server --modid create
mcpm mods deps -s ./server -a --raw -H
```

### 行为说明

- 默认以只读方式复用已缓存的加载器元数据（可传 `--no-cache` 关闭）。
- Raw 模式输出 9 列扁平 TSV：`path`、`source`、`loader`、`modid`、`version`、`dep_kind`、`dep_modid`、`version_req`、`side`；字段语义见 [`mcpm-tools mods deps`](../mods/deps.md)。

---

## `mcpm mods digest`

计算服务端中选定外层 Mod 归档的文件大小、SHA-1 及可选 CurseForge 兼容 Murmur2 指纹。独立路径版本 `mcpm-tools mods digest <FILE>...` 接收字面文件路径并共享相同输出格式。

```text
mcpm mods digest [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录，默认 `.`。 |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod；空选择以非零状态退出。 |
| `--murmur2` | 额外计算 CurseForge 兼容 Murmur2 指纹。 |
| `-p`, `--parallelism <COUNT>` | 并发索引与计算摘要的最大文件数，默认 `10`。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出 `file	size	sha1	murmur2` 表头。 |

### 示例

```sh
mcpm mods digest -s ./server create --murmur2
mcpm mods digest -s ./server -a --raw -H -p 4
printf '%s\n' create jei | mcpm mods digest -s ./server --input modid
```

### 行为说明

- 按文件路径或 `-a` / `--all` 选择时不解析 Mod 元数据，损坏或无法识别的归档也可计算摘要；按 `--modid` / `--name` 选择时使用服务端声明的加载器建立索引。
- 重复命中的物理外层文件仅输出一次，保留首次选中顺序；单文件失败后继续计算其余文件，并在最后以非零状态退出。
- Raw 模式输出固定 4 列 TSV：`file`、`size`、`sha1`、`murmur2`（未请求或失败字段留空）。

---

## `mcpm mods enable`

启用服务端 `mods/` 目录中的 `.jar.disabled` 文件（重命名为 `.jar`），启前结合服务端声明的加载器与运行组件检查是否引入缺失前置、版本不兼容、冲突声明或重复顶层 Mod ID。

```text
mcpm mods enable [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote workspace，默认 `.`。 |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod；空选择以非零状态退出。 |
| `-f`, `--force` | 忽略检出的依赖影响继续执行，并允许覆盖已存在的同名常规文件。 |
| `-n`, `--dry-run` | 预览状态变更与检出的依赖影响，不修改磁盘文件。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出 `source_path	target_path	status	dry_run` 表头。 |
| `-p`, `--parallelism <COUNT>` | 依赖影响分析时的最大并发识别数。 |
| `--no-cache` | 跳过默认只读缓存，直接解析归档。 |

### 示例

```sh
mcpm mods enable -s ./server sodium
mcpm mods enable -s ./server --file sodium-fabric.jar.disabled -n
mcpm mods enable -s ./server -a -f
```

### 行为说明

- 自动使用服务端声明的加载器与运行环境组件（Minecraft 与 Loader 版本）进行增量依赖检查，仅拦截本次操作新引发的问题；目录中原本存在的无关坏包不会阻拦当前操作。
- 幂等性、同名文件冲突保护、嵌套子 Mod 防误伤保护、交互确认以及 Raw 4 列 TSV 格式与 [`mcpm-tools mods enable`](../mods/lifecycle.md#mcpm-tools-mods-enable) 一致。

---

## `mcpm mods disable`

禁用服务端 `mods/` 目录中的 `.jar` 文件（重命名为 `.jar.disabled`），禁前检查剩余启用态 Mod 是否会因此失去必选前置依赖。

```text
mcpm mods disable [OPTIONS] [INPUT]...
```

### 选项

选项与 `mcpm mods enable` 一致。

### 示例

```sh
mcpm mods disable -s ./server sodium
mcpm mods disable -s ./server --modid iris -n
printf '%s\n' sodium iris | mcpm mods disable -s ./server --input modid -f
```

### 行为说明

- 仅拦截剩余启用态 Mod 因本次禁用新失去的必选前置依赖；详细交互确认、安全边界与 Raw 4 列 TSV 格式见 [`mcpm-tools mods disable`](../mods/lifecycle.md#mcpm-tools-mods-disable)。

---

## `mcpm mods remove`

安全删除服务端 `mods/` 目录中的外层 Mod 常规文件（含 `.jar` 与 `.jar.disabled`），别名 `rm`。删除过程不会改动服务端或用户的 Mod 缓存。

```text
mcpm mods remove [OPTIONS] [INPUT]...
mcpm mods rm [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote workspace，默认 `.`。 |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod；空选择以非零状态退出。 |
| `-y`, `--yes` | 确认 `-a` / `--all` 清空全目录操作（Raw 或非交互模式下必需）。 |
| `-f`, `--force` | 忽略检出的依赖影响继续删除，并同时满足 `-a` / `--all` 确认。 |
| `-n`, `--dry-run` | 预览待删除文件与依赖影响，不删除任何文件。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出 `path	filename	size	status` 表头。 |
| `-p`, `--parallelism <COUNT>` | 依赖影响分析时的最大并发识别数。 |
| `--no-cache` | 跳过默认只读缓存，直接解析归档。 |

### 示例

```sh
mcpm mods remove -s ./server sodium
mcpm mods rm -s ./server --file fabric-api.jar -n
mcpm mods remove -s ./server -a -y
```

### 行为说明

- 删除启用态 `.jar` 时自动结合服务端运行环境检查剩余启用态 Mod 的必选依赖；仅删除 `.jar.disabled` 或通过 `-a` 清空目录时不触发依赖拦截。
- 确认握手、外层归档保护、符号链接拒绝与 Raw 4 列 TSV 格式见 [`mcpm-tools mods remove`](../mods/lifecycle.md#mcpm-tools-mods-remove)。

---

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

---

## `mcpm mods cache`

按服务端声明的加载器显式导入 Mod 归档，并生成或刷新加载器元数据（`meta`）与远程来源识别缓存（`ident`）。

```text
mcpm mods cache [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录，默认 `.`。 |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod；空选择以非零状态退出。 |
| `--mode <MODE>` | 新增对象的导入方式：`copy`（默认）、`hard-link` 或 `prefer-hard-link`。 |
| `--metas <METAS>` / `--meta <META>` / `--no-metas` | 选择要生成的元数据类别（默认 `meta,ident`）。 |
| `--sources <SOURCES>` / `--source <SOURCE>` | 选择 `ident` 阶段查询的远程来源（默认 `modrinth,curseforge`）。 |
| `-f`, `--force` | 强制重新识别所选结果。 |
| `-p`, `--parallelism <COUNT>` | 并发扫描、导入与识别的最大文件数，默认 `10`。 |
| `--details` | 在 Console 模式下显示逐文件详情。 |

### 示例

```sh
mcpm mods cache -s ./server -a -p 4
mcpm mods cache -s ./server --modid create --metas meta
mcpm --ssh 'ssh user@host' mods cache -s /srv/minecraft -a -f
```

### 行为说明

- 仅针对服务端声明的加载器计算元数据，并始终缓存完整外层归档；详细缓存语义与输出格式见 [`mcpm-tools mods cache`](../mods/cache.md)。
- 配合 `--ssh` 或已登记的 Remote workspace 时，文件访问、缓存写入、远程来源请求与 API Key 均在目标主机执行。

---

## 远程来源与安装

- **远程来源与安装（`source`、`install`）**：参见[服务端 Mod 来源](mods-source.md)。

## 共用行为

- **目标路径解析**：文件输入相对于服务端 `mods/` 目录，接受 `mods/` 前缀，拒绝绝对路径与父路径穿越（`..`）。
- **空选择约定**：`info`、`deps`、`digest`、`enable`、`disable`、`remove`、`cache` 要求通过位置参数、显式选项、非空 stdin 或 `-a` / `--all` 至少指定一项输入；缺少目标时会向 stderr 提示用法并以非零退出。`list` 省略输入时列出全部 Mod。
- **远程执行**：显式 `--ssh` 或已登记的 Remote workspace 会将服务端元数据读取、文件扫描、缓存访问、依赖分析与来源请求留在目标主机执行，本机仅负责展示与交互。
- **通用选项**：全局输出、颜色与日志开关见[通用选项](../README.md#通用选项)。
