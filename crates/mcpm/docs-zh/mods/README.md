# Mod 命令族（`mcpm-tools mods`）

检查、缓存、备份 Minecraft Mod 归档，并查询远程 Mod 来源。若要结合已登记服务端的 Loader 与 `mods/` 目录执行对应操作，请参见[服务端 Mod 管理](../server/mods.md)。

[English](../../docs/mods/README.md)

## 命令形式

```text
mcpm-tools mods [OPTIONS] <COMMAND>
```

## 命令总览

命令按 `mcpm-tools mods --help` 的功能分组组织：

### 检查与查看（Inspection）

| 命令 | 说明 | 文档 |
| --- | --- | --- |
| `list` | 交互式浏览或列出 Mod 声明、版本、状态与加载器。 | [Mod 列表](list.md) |
| `info` | 查看一个或多个 Mod 文件的元数据、嵌套声明与依赖。 | [Mod 详情](info.md) |
| `deps` | 列出 Mod 的直接依赖声明与版本约束。 | [依赖声明](deps.md) |
| `digest` | 计算文件的大小、SHA-1 及可选 Murmur2 摘要。 | [服务端 Mod：摘要](../server/mods.md#mcpm-mods-digest) |

### Mod 管理（Mod Management）

| 命令 | 说明 | 文档 |
| --- | --- | --- |
| `enable` | 将 `.jar.disabled` 启用为 `.jar`，启前检查新增依赖与冲突。 | [Mod 启停与删除](lifecycle.md#mcpm-tools-mods-enable) |
| `disable` | 将 `.jar` 禁用为 `.jar.disabled`，禁前检查剩余 Mod 必选前置。 | [Mod 启停与删除](lifecycle.md#mcpm-tools-mods-disable) |
| `remove`（`rm`） | 安全删除外层 Mod 文件，支持依赖预检与全删确认。 | [Mod 启停与删除](lifecycle.md#mcpm-tools-mods-remove) |

### 校验与依赖图（Verification & Graph）

| 命令 | 说明 | 文档 |
| --- | --- | --- |
| `check` | 检查目录中的 Mod 依赖关系、冲突声明与重复顶层 Mod。 | [Mod 依赖检查](check.md) |
| `dep-graph` | 构建目录依赖图、查看依赖树或统计已保存快照的结构信息。 | [Mod 依赖图](dep-graph.md) |

### 远程来源（Remote Sources）

| 命令 | 说明 | 文档 |
| --- | --- | --- |
| `source` | 在 Modrinth / CurseForge 搜索项目、浏览发布文件、下载归档并按内容识别 Mod。 | [远程 Mod 来源](source.md) |

### 缓存与备份（Caching & Backup）

| 命令 | 说明 | 文档 |
| --- | --- | --- |
| `cache` | 显式导入 Mod 归档并缓存加载器元数据与来源识别结果。 | [Mod 缓存](cache.md) |
| `backup` | 创建、校验、比较、计算摘要、应用和删除完整目录备份。 | [Mod 文件备份](backup.md) |

## 共用行为

### 远程执行（`--ssh`）

全局选项 `--ssh <COMMAND>` 与 `--ssh-daemon <PATH>` 可放在子命令之前或之后。指定 `--ssh` 后，目标目录、文件路径、缓存读写与远程来源查询均在目标主机上执行，本机仅负责交互与结果展示。

```sh
mcpm-tools --ssh 'ssh -i key -p 2222 user@host' mods list /srv/mods -N
mcpm-tools --ssh 'ssh user@host' --raw mods info -d /srv/mods -a
```

### 选择目标与空输入约定

按项操作的命令（`info`、`deps`、`enable`、`disable`、`remove`、`cache`）共用同一套目标选择规则：

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` | 位置参数，依次按文件名、精确 Mod ID、精确显示名称匹配。 |
| `--file <FILE>` | 仅按文件路径匹配；可重复指定。 |
| `--modid <MODID>` | 仅按精确 Mod ID 匹配；可重复指定。 |
| `--name <NAME>` | 仅按精确显示名称匹配；可重复指定。 |
| `-a`, `--all` | 选中目标目录下的全部 `.jar` 与 `.jar.disabled` 文件；与显式查询互斥。 |
| `--input <TYPE>` | 控制重定向 stdin 每行的解释方式：`unspecified`（默认，自动匹配）、`file`、`modid` 或 `name`。 |
| `-d`, `--directory <PATH>` | 相对文件名、`modid` / `name` 查找及 `--all` 的目标目录，默认 `.`。 |

按项命令要求通过位置参数、显式选项、非空 stdin 或 `-a` / `--all` 至少指定一项输入；缺少目标时会向 stderr 输出用法提示并以非零状态退出。`list` 例外：省略输入时默认列出当前目录（`.`）中的全部 Mod。

### Loader 选择

`list`、`info`、`deps`、`enable`、`disable`、`remove`、`cache`、`check` 与 `dep-graph`（`build` / 实时 `view`）支持限制参与识别的加载器：

| 选项 | 说明 |
| --- | --- |
| `-l`, `--loader <LOADER>` | 选择一个加载器（可逗号分隔或重复指定）。 |
| `-L`, `--loaders <LOADERS>` | 选择逗号分隔的多个加载器，与 `--loader` 取并集。 |

可选值为 `forge`、`neoforge`、`fabric`。省略时依次尝试全部三个加载器，结果按 Forge、NeoForge、Fabric 顺序呈现。同一归档被多个加载器识别时，各加载器的声明分别保留。

### 归档路径样式（`--path-style`）

`list` 与 `deps` 支持 `--path-style <STYLE>` 控制嵌套归档来源路径的展示格式。以 `mods/example.jar` 内嵌 `META-INF/jars/child.jar` 为例：

| 样式 | 显示内容 |
| --- | --- |
| `full`（默认） | `mods/example.jar!META-INF/jars/child.jar` |
| `inner` | `child.jar` |
| `outer` | `example.jar` |

### 只读元数据缓存

`list`、`info`、`deps`、`enable`、`disable`、`remove`、`check` 与 `dep-graph`（`build` / 实时 `view`）默认以只读方式查询 `~/.mcpm/cache/mods` 中的已缓存加载器元数据，命中时直接复用，未命中时读取原文件解析。只读查询不会向缓存写入新文件或修改已有缓存项。

| 选项 | 说明 |
| --- | --- |
| `--no-cache` | 跳过缓存查询，直接解析目标归档。 |
| `--cache-dir <PATH>` | 改用指定的已初始化缓存目录；与 `--no-cache` 互斥。 |
