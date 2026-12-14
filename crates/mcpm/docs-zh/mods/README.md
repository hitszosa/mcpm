# Mod 命令族（`mcpm-tools mods`）

`mcpm-tools mods` 用于独立检查、启停、删除、校验、缓存与备份 Minecraft Mod 归档，并查询或下载远程 Mod 来源。若要结合已登记服务端的加载器、Minecraft 版本与 `mods/` 目录执行对应操作，请参见 [服务端 Mod 管理](../server/mods/README.md)。通用选项、退出码与输出模式优先级见 [总览](../README.md)。

[English](../../docs/mods/README.md)

## 命令入口

```text
mcpm-tools mods [OPTIONS] <COMMAND>
```

全局选项（`--format` / `--tui` / `--console` / `--tsv` / `--json`、`--ssh`、`--ssh-daemon`、`--log-level`、`--remote-logs`）适用于全部 `mods` 子命令（仅离线执行的 `dep-graph stats` 与 `dep-graph view -i` 除外）。

## 命令总览

### 检查与查看（Inspection）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `list` | 交互式浏览或列出 Mod 声明、版本、状态与加载器 | [Mod 列表](list.md) |
| `info` | 查看一个或多个 Mod 文件的元数据、嵌套声明与依赖 | [Mod 详情](info.md) |
| `deps` | 列出 Mod 的直接依赖声明与版本约束 | [依赖声明](deps.md) |
| `digest` | 计算文件大小、SHA-1 与可选 Murmur2 指纹 | [文件摘要](digest.md) |

### Mod 管理（Mod Management）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `enable` | 将 `.jar.disabled` 启用为 `.jar`，启前检查新增依赖与冲突 | [启停与删除](lifecycle.md#mcpm-tools-mods-enable) |
| `disable` | 将 `.jar` 禁用为 `.jar.disabled`，禁前检查剩余 Mod 必选前置 | [启停与删除](lifecycle.md#mcpm-tools-mods-disable) |
| `remove`（`rm`） | 安全删除外层 Mod 常规文件，支持依赖预检与全删确认 | [启停与删除](lifecycle.md#mcpm-tools-mods-remove) |

### 校验与依赖图（Verification & Graph）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `check` | 检查目录中的依赖缺失、版本不兼容、冲突声明与重复顶层 Mod | [依赖检查](check.md) |
| `dep-graph` | 构建依赖图快照、实时或离线查看依赖树，以及统计快照规模 | [依赖图](dep-graph.md) |

### 远程来源（Remote Sources）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `source` | 远程 Mod 来源配置、搜索表达式参考与多来源规则 | [远程来源总览](source/README.md) |
| `source search` | 在 Modrinth / CurseForge 按关键词与兼容性条件搜索项目 | [搜索项目](source/search.md) |
| `source files` | 浏览项目发布文件、版本与依赖声明 | [发布文件](source/files.md) |
| `source download` | 下载并校验指定项目或版本的 Mod 归档 | [下载归档](source/download.md) |
| `source identify` | 按文件内容摘要识别本地或远端 Mod 归档 | [内容识别](source/identify.md) |

### 缓存与备份（Caching & Backup）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `cache` | 显式导入 Mod 归档并缓存加载器元数据与来源识别结果 | [Mod 缓存](cache.md) |
| `backup` | 创建、应用、校验、比较、计算摘要与删除只读目录备份 | [文件备份](backup.md) |

### 语法与配置参考

| 文档 | 内容 |
| --- | --- |
| [Filter 筛选语法](filter.md) | `mods list -F` 与 TUI Filter 卡片的完整字段、运算符与示例参考 |
| [远程来源与搜索表达式](source/README.md) | `sources.toml` 完整配置参考与 `source search` 搜索表达式语法 |

## 常见使用流

### 浏览目录与依赖排查

```sh
mcpm-tools mods list ./mods
mcpm-tools mods check ./mods -l fabric --external fabric:minecraft:1.21.1
mcpm-tools mods dep-graph view -d ./mods -l fabric --external fabric:minecraft:1.21.1 -p
```

### 远程检索并下载 Mod

```sh
mcpm-tools mods source search 'sodium @version 1.21.1 @loader fabric'
mcpm-tools mods source files sodium -g 1.21.1 -l fabric
mcpm-tools mods source download sodium -g 1.21.1 -l fabric -O ./mods
```

### 变更前备份与校验

```sh
mcpm-tools mods backup create ./mods ./backups/before-update
mcpm-tools mods disable sodium -d ./mods
mcpm-tools mods backup verify-with ./mods --backup ./backups/before-update
```

## 共用约定

### 远程执行（`--ssh`）

指定 `--ssh <COMMAND>`（可选 `--ssh-daemon <PATH>`）后，目标目录、文件路径、缓存读写、依赖分析与远程来源请求均在目标主机上执行，本机负责交互与结果展示。

```sh
mcpm-tools --ssh 'ssh -i key -p 2222 user@host' mods list /srv/mods --console
mcpm-tools --ssh 'ssh user@host' --json mods info -d /srv/mods -a
```

### 目标选择规则

按项操作的命令（`info`、`deps`、`enable`、`disable`、`remove`、`cache`）共用以下目标选择选项：

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` | 位置参数，依次按文件名、精确 Mod ID、精确显示名称匹配 |
| `--file <FILE>` | 仅按文件路径匹配，可重复指定 |
| `--modid <MODID>` | 仅按精确 Mod ID 匹配，可重复指定 |
| `--name <NAME>` | 仅按精确显示名称匹配，可重复指定 |
| `-a`, `--all` | 选中目标目录下的全部 `.jar` 与 `.jar.disabled` 文件；与显式查询互斥 |
| `--input <TYPE>` | 控制重定向 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |
| `-d`, `--directory <PATH>` | 相对文件名、`modid` / `name` 查找及 `-a` 的目标目录，默认 `.` |

上述按项命令至少需要通过位置参数、显式选项、非空 stdin 或 `-a` / `--all` 指定一项目标；未提供任何目标时以退出码 `1` 退出。`list` 省略输入时默认扫描当前目录 `.`。

### Loader 选择

`list`、`info`、`deps`、`enable`、`disable`、`remove`、`cache`、`check` 与 `dep-graph`（`build` 与实时 `view`）支持限定参与识别的加载器：

| 选项 | 说明 |
| --- | --- |
| `-l`, `--loader <LOADER>` | 选择加载器（`forge`、`neoforge`、`fabric`），可逗号分隔或重复指定 |
| `-L`, `--loaders <LOADERS>` | 逗号分隔的多个加载器，与 `--loader` 取并集 |

省略时依次尝试全部三个加载器，并按 Forge、NeoForge、Fabric 顺序呈现。同一归档被多个加载器识别时，各加载器的声明分别保留。

### 归档路径样式（`--path-style`）

`list` 与 `deps` 支持 `--path-style <STYLE>` 控制嵌套归档路径的展示形式。以 `mods/example.jar` 内嵌 `META-INF/jars/child.jar` 为例：

| 样式 | 显示结果 |
| --- | --- |
| `full`（默认） | `mods/example.jar!META-INF/jars/child.jar` |
| `inner` | `child.jar` |
| `outer` | `example.jar` |

### 只读元数据缓存

`list`、`info`、`deps`、`enable`、`disable`、`remove`、`check`、`dep-graph`（`build` 与实时 `view`）与 `source identify` 默认以只读方式查询 `~/.mcpm/cache/mods` 中的已缓存数据，命中时直接复用，未命中时读取原文件解析。

| 选项 | 说明 |
| --- | --- |
| `--no-cache` | 跳过缓存查询，直接解析目标归档 |
| `--cache-dir <PATH>` | 使用指定的已初始化缓存目录，与 `--no-cache` 互斥 |

### 镜像路由与超时

联网命令（`source`、`cache` 及进入 TUI 的 `list`）支持指定镜像路由与超时选项：

| 选项 | 说明 |
| --- | --- |
| `--mirrors <MIRRORS>` | 执行主机按顺序尝试的镜像或下载源（如 `bmclapi,mcim,official` 或 `official`），覆盖默认配置 |
| `--mirror-timeout <CONNECT[:READ]>` | 连接与单次响应读取超时（正整数秒）；省略 `READ` 时默认取 `CONNECT` 的 3 倍 |

### 输出模式

全部子命令均使用标准四态输出模式（`tui`、`console`、`tsv`、`json`）。表格查询与校验类命令（`list`、`deps`、`digest`、`check`、`dep-graph stats`、`source search`、`source files`、`source identify`、`backup verify`、`backup checksum`、`backup verify-with`）在重定向时默认输出 `tsv`（受 `non_tty_format` 配置影响）；其余写操作与层次化视图命令在终端与重定向下均默认输出 `console`。
