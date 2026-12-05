# 服务端 Mod 来源

结合已登记服务端的 Minecraft 版本、Loader 与 `mods/` 目录，在远程平台搜索项目、浏览发布文件、下载归档以及识别服务端 Mod。通用的来源配置、搜索表达式语法、多来源解析、TUI 操作与列定义参见[远程 Mod 来源](../mods/source.md)，服务端目标选择见 [Server 总览](README.md)。

[English](../../docs/server/mods-source.md)

## 命令族入口

```text
mcpm mods source <COMMAND> [OPTIONS]
```

所有子命令均支持 `-s` / `--server <PATH>` 指定已登记的服务端目录或 Remote workspace（省略时默认为当前目录 `.`），且要求服务端已声明受支持的 Mod Loader（`fabric`、`forge`、`neoforge`）。

---

## `mcpm mods source search`

以服务端的 Minecraft 版本与 Loader 作为默认兼容性条件，在远程平台搜索兼容的 Mod 项目。

```text
mcpm mods source search [OPTIONS] [QUERY]
```

### 选项

除[独立 `mods source search`](../mods/source.md#mcpm-tools-mods-source-search) 的全部选项外，新增以下服务端选项：

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote workspace，默认 `.`。 |
| `--all-versions` | 关闭自动带入的服务端 Minecraft 版本与 Loader 默认筛选；不清除显式传入的 `-g`、`-l` 或表达式字段。 |

### 示例

```sh
mcpm mods source search create -s ./my-server
mcpm mods source search "Steam 'n' Rails" --source curseforge -N
mcpm mods source search create --all-versions
mcpm mods source search create -g 1.21.1 -H --raw --columns source,name,id
```

### 行为说明

- 默认使用服务端的 Minecraft 版本与 Loader 作为筛选条件；这些条件筛选平台声明的兼容性，不检查 Mod 之间的依赖关系。
- 筛选优先级为：搜索表达式中的 `@version` / `@loader` > `-g` / `-l` 选项 > 服务端默认值。在表达式中使用 `@version *` 或 `@loader *` 可单独清除某一项默认条件。
- TUI 中在搜索结果上按 `Enter` 会沿用当前来源标签与筛选条件打开该项目的发布文件列表，按 `Esc` 返回搜索。

---

## `mcpm mods source files`

以服务端的 Minecraft 版本与 Loader 作为默认兼容性条件，浏览远程 Mod 项目的发布文件（别名：`file`）。

```text
mcpm mods source files [OPTIONS] [[SOURCE:]PROJECT]...
```

### 选项

除[独立 `mods source files`](../mods/source.md#mcpm-tools-mods-source-files) 的全部选项外，新增以下服务端选项：

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote workspace，默认 `.`。 |
| `--all-versions` | 关闭自动带入的服务端 Minecraft 版本与 Loader 默认筛选；不清除显式传入的 `-g` 或 `-l`。 |

### 示例

```sh
mcpm mods source files sodium -s ./my-server
mcpm mods source files 688231 --all-versions
mcpm mods source files create -N --columns id,filename,dependencies
printf '%s\n' modrinth:sodium curseforge:238222 | mcpm mods source files -H --raw
```

### 行为说明

- 位置参数与 stdin 中的目标是远程项目的 Project ID 或精确 slug（可带 `<source>:` 前缀），不是本地 Mod ID。
- 传入单个项目且未指定 `-N` 或显式列时默认进入 TUI；传入多个项目时自动转为列表输出。

---

## `mcpm mods source download`

以服务端的 Minecraft 版本与 Loader 作为默认兼容性条件，将远程 Mod 文件下载到指定路径或目录。

```text
mcpm mods source download [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### 选项

除[独立 `mods source download`](../mods/source.md#mcpm-tools-mods-source-download) 的全部选项外，新增以下服务端选项：

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote workspace，默认 `.`。 |
| `--all-versions` | 关闭自动带入的服务端 Minecraft 版本与 Loader 默认筛选；不清除显式传入的 `-g` 或 `-l`。 |

### 示例

```sh
mcpm mods source download sodium -s ./my-server -O ./downloads
mcpm mods source download sodium@mc1.21.1-0.6.0-fabric -o ./sodium.jar
mcpm mods source download curseforge:238222@file:5846710 -O ./downloads -f
```

### 行为说明

- `mods source download` 将文件保存到 `-o` 指定的路径或 `-O` 指定的目录（默认当前目录 `.`），支持 `-n` / `--dry-run` 预演，不会写入服务端的 `mods/` 目录。
- 如需直接下载并安装到服务端的 `mods/` 目录，请使用下方的 `mcpm mods install`。

---

## `mcpm mods install`

直接将兼容的远程 Mod 下载并安装到已登记服务端的 `mods/` 目录，始终按服务端声明的 Loader 筛选。

```text
mcpm mods install [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### 选项

除[独立 `mods source download`](../mods/source.md#mcpm-tools-mods-source-download) 的来源、版本选择器、`-f`/`--force`、`-n`/`--dry-run` 与 `-H`/`--headers` 选项外，提供以下服务端安装选项：

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote workspace，默认 `.`。 |
| `-g`, `--game-version <VERSION>` | 覆盖服务端的默认 Minecraft 版本筛选。 |
| `--all-versions` | 取消自动带入的服务端 Minecraft 版本筛选，仍强制匹配服务端声明的 Loader。 |
| `--name <FILENAME>` | 指定保存到 `mods/` 内的自定义文件名（仅限单目标）。 |

### 示例

```sh
mcpm mods install sodium lithium -s ./my-server
mcpm mods install sodium@mc1.21.1-0.6.0-fabric --name sodium.jar -n
mcpm mods install curseforge:238222 -s ./my-server -f
printf '%s\n' sodium lithium | mcpm mods install -s ./my-server -H --raw
```

### 行为说明

- **预演模式（`-n` / `--dry-run`）**：完整执行多来源解析、版本消歧与本地同名冲突检查（未传 `-f` 时同名文件仍报错），保持磁盘目录与文件不变。
- **装后必选前置提示**：若解析或安装的发布文件在上游声明了 `Required` 前置项目，且该项目未在同批次请求中，则在 stderr 提示 `<source>:<project_id>` 及需要它的 Mod。
- **装后重复 Mod ID 警告**：实际落盘完成后，若服务端 `mods/` 目录中存在另一不同文件名的启用态 `.jar` 声明了相同的顶层 `(loader, modid)`，则在 stderr 输出冲突文件名警告，提醒清理旧版本文件。
- 上述提示与警告仅写入 stderr，保持命令退出码与 stdout 数据不变。`install` 不会隐式删除目录中已有的旧版本文件。

---

## `mcpm mods source identify`

根据服务端 `mods/` 目录中选中归档的内容摘要，在远程平台识别其对应的项目与发布文件。

```text
mcpm mods source identify [OPTIONS] [ITEM]...
```

### 选项

除[独立 `mods source identify`](../mods/source.md#mcpm-tools-mods-source-identify) 的来源、并发、列选择、`-f`/`--force`、`-H`/`--headers` 与 `--no-cache` 选项外，支持服务端 Mod 选择选项（不支持 `--cache-dir`）：

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote workspace，默认 `.`。 |
| `[ITEM]...` | 自动匹配项：依次尝试文件名、精确 Mod ID、精确显示名。 |
| `-a`, `--all` | 选中服务端 `mods/` 目录下全部 `.jar` 与 `.jar.disabled` 文件。 |
| `--file <PATH>` | 显式按相对于 `mods/` 的文件路径选择（接受 `mods/` 前缀），可重复。 |
| `--modid <ID>` | 显式按精确 Mod ID 选择，可重复。 |
| `--name <NAME>` | 显式按精确 Mod 名称选择，可重复。 |
| `--input <KIND>` | 指定重定向 stdin 每行的解释方式：`unspecified`（默认，自动匹配）、`file`、`modid`、`name`。 |

### 示例

```sh
mcpm mods source identify -s ./my-server -a
mcpm mods source identify create.jar --sources modrinth,curseforge -f
mcpm mods source identify --modid create --source modrinth --columns path,source,project,id,status
printf '%s\n' create | mcpm mods source identify --input modid -H --raw
```

### 行为说明

- **选择与空输入**：至少需通过参数、stdin 或 `-a` / `--all` 指定一项选择；未提供任何选择时直接报错并以非零状态退出。文件路径仅允许位于服务端 `mods/` 目录内，拒绝绝对路径与父路径穿越；需识别任意路径时使用 `mcpm-tools mods source identify`。
- **嵌套与去重**：按文件内容计算哈希，不受服务端 Minecraft 版本或 Loader 兼容性限制。仅当使用 Mod ID 或名称选择时才会解析 Mod 元数据；命中嵌套 Mod 声明时会识别其所在的外层归档。同一文件被多次选中时仅识别一次。
- **服务端缓存**：默认只读查询服务端运行环境的 Mod 缓存；传入 `--no-cache` 禁用本次缓存查询，传入 `-f` / `--force` 绕过已有缓存命中并强制向已选来源重查。若需写入识别缓存，使用 `mcpm mods cache --metas ident`。
- **部分失败**：选择、文件读取或单个来源请求失败会输出到 stderr，其余有效项继续处理，命令最终以非零状态退出。

---

## 共用行为

### 兼容性默认值

`search`、`files` 与 `download` 均自动读取已登记服务端的 Minecraft 版本与 Loader：

| 条件 | 生效方式 |
| --- | --- |
| 默认情况 | 同时带入服务端的 Minecraft 版本与 Loader。 |
| 显式指定 `-g` 或 `-l` | 仅覆盖对应的那一项默认值，另一项仍沿用服务端配置。 |
| 指定 `--all-versions` | 取消两项服务端默认筛选；显式传入的 `-g`、`-l` 或搜索表达式字段依然生效。 |

### 远端执行（SSH 与 Remote workspace）

全部服务端 `mods source` 子命令均支持 Local Server、显式 `--ssh` 以及已登记的 Remote workspace：

```sh
mcpm --ssh 'ssh user@host' mods source search create -s /srv/minecraft
mcpm --ssh 'ssh user@host' mods source identify -s /srv/minecraft -a
```

当目标为远端服务端或显式传入 `--ssh` 时，服务端元数据读取、Mod 选择、文件读写、缓存查询、远程来源请求与下载校验均在远端主机完成；交互式 TUI、终端渲染与日志展示保留在本机。
