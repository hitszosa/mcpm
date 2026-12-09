# 服务端 Mod 管理（`mcpm mods`）

`mcpm mods` 基于已登记服务端的 `mods/` 目录、声明加载器、Minecraft 版本与运行环境组件，提供 Mod 浏览、详情与依赖查询、安装、启停、删除、健康检查、依赖图分析、显式缓存与远程来源查询能力。针对普通目录执行独立操作时，参见 [独立 Mod 命令族](../../mods/README.md)。通用选项、退出码与输出模式优先级见 [总览](../../README.md)。

[English](../../../docs/server/mods/README.md)

## 命令入口

以下三种入口提供相同的服务端 `mods` 子命令，本目录文档以 `mcpm mods` 为例：

| 入口 | 形式 |
| --- | --- |
| `mcpm` | `mcpm mods <命令>` |
| `mcpm-server` | `mcpm-server mods <命令>` |
| `mcpm-tools` | `mcpm-tools server mods <命令>` |

全局选项（`--format` / `--tui` / `--console` / `--tsv` / `--json`、`--ssh`、`--ssh-daemon`、`--log-level`、`--remote-logs`）适用于全部服务端 `mods` 命令（仅离线执行的 `dep-graph view -i` 除外）。

## 命令总览

### 检查与查看（Inspection）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `list` | 交互式浏览或列出服务端 `mods/` 中的 Mod 声明、版本、状态与加载器 | [Mod 列表](list.md) |
| `info` | 查看服务端中选中 Mod 的完整元数据、嵌套声明与依赖 | [Mod 详情](info.md) |
| `deps` | 列出服务端中选中 Mod 的直接依赖声明与版本约束 | [依赖声明](deps.md) |
| `digest` | 计算服务端中选中外层 Mod 归档的大小、SHA-1 与可选 Murmur2 指纹 | [文件摘要](digest.md) |

### Mod 管理（Mod Management）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `install` | 从远程来源直接下载并安装兼容 Mod 到服务端 `mods/` 目录 | [安装 Mod](install.md) |
| `enable` | 启用服务端 `mods/` 中的 `.jar.disabled`，启前检查新增依赖与冲突 | [启停与删除](lifecycle.md#mcpm-mods-enable) |
| `disable` | 禁用服务端 `mods/` 中的 `.jar`，禁前检查剩余 Mod 必选前置 | [启停与删除](lifecycle.md#mcpm-mods-disable) |
| `remove`（`rm`） | 安全删除服务端 `mods/` 中的外层 Mod 常规文件，支持依赖预检与全删确认 | [启停与删除](lifecycle.md#mcpm-mods-remove) |

### 校验与依赖图（Verification & Graph）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `check` | 结合服务端运行环境检查依赖缺失、版本不兼容、冲突与重复顶层 Mod | [依赖检查](check.md) |
| `dep-graph` | 构建服务端依赖图快照，或实时/离线查看正反向依赖树 | [依赖图](dep-graph.md) |

### 远程来源（Remote Sources）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `source` | 服务端远程来源默认值规则与配置说明 | [服务端远程来源总览](source/README.md) |
| `source search` | 按服务端版本与加载器默认条件搜索远程项目 | [搜索项目](source/search.md) |
| `source files` | 按服务端版本与加载器默认条件浏览项目发布文件 | [发布文件](source/files.md) |
| `source download` | 按服务端默认值下载 Mod 文件到指定路径或目录 | [下载归档](source/download.md) |
| `source identify` | 按文件内容摘要识别服务端 `mods/` 中选中 Mod 的远程来源 | [内容识别](source/identify.md) |

### 缓存（Caching）

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `cache` | 按服务端声明的加载器显式缓存 Mod 归档、元数据与来源识别结果 | [Mod 缓存](cache.md) |

### 语法与配置参考

| 文档 | 内容 |
| --- | --- |
| [Filter 筛选语法](../../mods/filter.md) | `mcpm mods list -F` 与 TUI Filter 卡片的完整语法参考 |
| [远程来源与搜索表达式](../../mods/source/README.md) | `sources.toml` 配置格式与 `source search` 搜索表达式参考 |

## 常见使用流

### 搜索、安装并校验服务端 Mod

```sh
mcpm mods source search 'sodium' -s ./server
mcpm mods install sodium lithium -s ./server
mcpm mods check -s ./server
```

### 日常浏览与启停排查

```sh
mcpm mods list -s ./server
mcpm mods disable sodium -s ./server
mcpm mods dep-graph view -s ./server -p
```

### 远端服务端管理

```sh
mcpm --ssh 'ssh user@host' mods list -s /srv/minecraft --console
mcpm --ssh 'ssh user@host' mods install sodium -s /srv/minecraft --json
```

## 共用约定

### 服务端目标选择

全部服务端 `mods` 命令使用 `-s` / `--server <PATH>` 指定已登记的服务端目录或 Remote 工作区，省略时默认为当前目录 `.`。目标服务端须声明受支持的 Mod 加载器（`fabric`、`forge`、`neoforge`）；指向插件核心服务端（`paper`、`purpur`、`folia`、`leaves`）或原版服务端时返回错误。目标解析与工作区类型见 [Server 总览](../README.md)。

### Mod 文件选择规则

按项操作的命令（`info`、`deps`、`digest`、`enable`、`disable`、`remove`、`cache`、`source identify`）共用以下目标选择选项：

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` | 位置参数，依次按文件名、精确 Mod ID、精确显示名称匹配 |
| `--file <FILE>` | 仅按相对于 `mods/` 的文件路径匹配（接受 `mods/` 前缀），可重复指定 |
| `--modid <MODID>` | 仅按精确 Mod ID 匹配，可重复指定 |
| `--name <NAME>` | 仅按精确显示名称匹配，可重复指定 |
| `-a`, `--all` | 选中服务端 `mods/` 目录下的全部 `.jar` 与 `.jar.disabled` 文件；与显式查询互斥 |
| `--input <TYPE>` | 控制重定向 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |

文件路径须位于服务端 `mods/` 目录内，不接受绝对路径或父目录穿越（`..`）。上述按项命令至少需要通过位置参数、显式选项、非空 stdin 或 `-a` / `--all` 指定一项目标；`list` 省略输入时默认列出全部 Mod。

### 加载器、运行环境与缓存

- **自动加载器与运行组件**：`list`、`info`、`deps`、`enable`、`disable`、`remove`、`check`、`dep-graph` 与 `cache` 自动使用服务端声明的加载器，并由 `check`、`dep-graph` 与启停删除命令自动注入服务端 Minecraft 与 Loader 运行组件。
- **只读元数据缓存**：查询与检查命令默认以只读方式复用已配置的 Mod 缓存；传入 `--no-cache` 可跳过缓存直接解析归档。
- **远程执行**：目标为 Remote 工作区或显式传入 `--ssh` 时，服务端元数据读取、文件扫描、缓存读写、依赖分析与远程来源请求均在远端主机执行，本机负责交互与结果展示。
