# 服务端 Mod 管理（`mcpm mods`）

基于已登记服务端的 `mods/` 目录与声明加载器执行 Mod 检查、依赖分析、摘要计算、显式缓存与远程安装管理。本地服务端、显式 `--ssh` 与已登记的 Remote workspace 使用完全一致的命令界面与行为。

[English](../../docs/server/mods.md)

> 所有服务端入口（`mcpm mods`、`mcpm-server mods`、`mcpm-tools server mods`）提供完全相同的子命令；本文档以 `mcpm mods` 为例。

## 命令分组总览

命令按 `mcpm mods --help` 的功能分组组织：

| 分组 | 命令 | 说明 |
| --- | --- | --- |
| **Inspection** | `list`、`info`、`deps`、`digest` | 浏览、查询元数据与依赖声明、计算归档摘要。 |
| **Mod Management** | `install` | 直接下载并安装远程 Mod 至服务端 `mods/` 目录（详见[服务端 Mod 来源](mods-source.md)）。 |
| **Verification & Graph** | `check`、`dep-graph` | 检查依赖问题与重复 Mod 声明、构建/查看依赖图。 |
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
- Raw 模式输出纯净 TSV（无树缩进、无 `[Fabric]` / `(+N mods)` 等装饰文本），详细列定义见 [`mcpm-tools mods list`](../mods/list.md)。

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

## 依赖检查、依赖图与远程来源

- **依赖检查与依赖图（`check`、`dep-graph`）**：参见 [服务端 Mod（旧文档）](../legacy/server/mods.md#依赖图与检查) 与 `mcpm mods check --help`、`mcpm mods dep-graph --help`。
- **远程来源与安装（`source`、`install`）**：参见 [服务端 Mod 来源](mods-source.md)。

## 共用行为

- **目标路径解析**：文件输入相对于服务端 `mods/` 目录，接受 `mods/` 前缀，拒绝绝对路径与父路径穿越（`..`）。
- **空选择约定**：`info`、`deps`、`digest`、`cache` 要求通过位置参数、显式选项、非空 stdin 或 `-a` / `--all` 至少指定一项输入；缺少目标时会向 stderr 提示用法并以非零退出。`list` 省略输入时列出全部 Mod。
- **远程执行**：显式 `--ssh` 或已登记的 Remote workspace 会将服务端元数据读取、文件扫描、缓存访问与来源请求留在目标主机执行，本机仅负责展示与交互。
