# 远程 Mod 来源（`mcpm-tools mods source`）

`mcpm-tools mods source` 用于在 Modrinth、CurseForge 等远程平台搜索项目、浏览发布文件、下载经校验的归档，以及按文件内容摘要识别本地或远端 Mod。需要自动带入已登记服务端的 Minecraft 版本与加载器默认值时，参见 [服务端 Mod 来源](../../server/mods/source/README.md)。

[English](../../../docs/mods/source/README.md)

## 命令总览

```text
mcpm-tools mods source <COMMAND> [OPTIONS]
```

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `search` | 按关键词与兼容性表达式在远程平台搜索项目 | [搜索项目](search.md) |
| `files`（`file`） | 按 Project ID 或精确 slug 浏览单个或多个项目的发布文件 | [发布文件](files.md) |
| `download` | 下载并校验指定项目、版本或文件 ID 的 Mod 归档 | [下载归档](download.md) |
| `identify` | 按文件内容摘要识别本地或远端 Mod 的远程项目与发布文件 | [内容识别](identify.md) |

全部四个子命令支持通过 `--ssh <COMMAND>`（及可选 `--ssh-daemon <PATH>`）在远端主机执行路径解析、缓存访问、平台请求与下载校验，交互式 TUI 与渲染结果留在本机。

## `sources.toml` 配置参考

当命令行未显式指定 `--source` / `--sources`、`--sort` 或 `--limit` 时，mcpm 读取位于配置目录（默认 `~/.mcpm`，可通过 `$MCPM_CONFIG_DIR` 覆盖，与 `cli.toml` 同级）中的 `sources.toml`。文件不存在时使用内置默认值。

### 完整模板

```toml
version = 1

[query]
default_sources = ["modrinth", "curseforge"]
search_sort = "downloads"
page_limit = 20

[curseforge]
api_key = ""
```

### 字段说明

| 键 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `version` | 整数 | `1` | 配置文件版本号，当前固定为 `1` |
| `query.default_sources` | 字符串数组 | `["modrinth", "curseforge"]` | 未传 `--source` / `--sources` 时默认查询的来源列表（需非空，且每项不可为空） |
| `query.search_sort` | 字符串 | `"downloads"` | `source search` 默认排序方式：`"default"`、`"downloads"`、`"updated"` 或 `"newest"` |
| `query.page_limit` | 整数 | `20` | `source search` 与 `source files` 的默认每页结果数（范围 `1`–`100`；CurseForge 单页上限 `50`） |
| `curseforge.api_key` | 字符串 | `""` | 可选的个人 CurseForge 官方 API Key；非空时 `curseforge` 来源自动使用官方 API，留空时使用 Curse.tools |

## 多来源选择与镜像路由

### 来源选择（`--source` / `--sources`）

全部 `mods source` 命令、`mods cache` 与进入 TUI 的 `mods list` 共用以下来源选项（显式指定时替换 `sources.toml` 中的 `default_sources`）：

| 取值 | 说明 |
| --- | --- |
| `modrinth` | Modrinth API |
| `curseforge` | CurseForge 来源：配置了 `curseforge.api_key` 时使用官方 API，否则使用 Curse.tools |
| `curseforge@KEY` | 使用指定官方 API Key 直接访问 CurseForge API |

- 同一规范来源不能重复指定；凭据值不会出现在错误消息或日志中。
- 在 `files` 与 `download` 中，目标可带 `<source>:` 前缀锁定查询来源（如 `modrinth:sodium`、`curseforge:238222`），前缀对应的来源须位于当前已选来源列表中；省略前缀时按已选来源顺序依次解析，命中首个来源后固定在该来源继续后续查询。

### 镜像路由与超时

联网的 `mods source` 命令支持与 `--source` 相互独立的镜像选项：

| 选项 | 说明 |
| --- | --- |
| `--mirrors <MIRROR1,MIRROR2,...>` | 执行主机按顺序尝试的镜像或下载源（如 `bmclapi,mcim,official` 或 `official`），覆盖默认配置 |
| `--mirror-timeout <CONNECT[:READ]>` | 连接与单次响应读取超时（正整数秒）；仅提供 `CONNECT` 时 `READ` 默认取其 3 倍 |

个人凭据与 API Key 仅在直连官方上游时附加。

## 搜索表达式语法

`mcpm-tools mods source search` 与 `mcpm mods source search` 共用同一套搜索表达式语法（在 Shell 中请用引号将整条表达式作为一个参数传入）。

### 基本结构

```text
[关键词...] [@version <值或OR分组>] [@loader <值或OR分组>]
```

关键词放在字段条件之前；省略整个表达式时按当前筛选条件浏览热门项目。

### 可用字段

| 字段 | 说明 | 取值示例 |
| --- | --- | --- |
| `@version` | 精确匹配 Minecraft 版本 | `@version 1.21.1`、`@version (1.20.1 \| 1.21.1)` |
| `@loader` | 精确匹配加载器名称（大小写不敏感；`forge` 与 `neoforge` 相互独立） | `@loader fabric`、`@loader (forge \| neoforge)` |

### 运算符与特殊值

| 语法 | 说明 |
| --- | --- |
| `create railways` | 多个关键词词项按空格拼接并原样提交给平台 |
| `(A \| B)` | 同一字段内的逻辑或（OR）分组，自动去重 |
| `@version *` / `@loader *` | 清除对应字段的筛选条件（包括 CLI `-g` / `-l` 与服务端默认值） |
| `'...'` / `"..."` | 包裹包含 `@`、`(`、`)`、`\|`、`&` 或空格的字面关键词短语 |
| `\x` | 转义单个语法字符；字面反斜杠写作 `\\` |

### 组合与优先级规则

- **隐式与（AND）**：不同字段之间自动以 AND 组合，无需书写 `&`；每个字段在表达式中最多出现一次，多值请写在 `(A | B)` 分组内。
- **条件优先级**：表达式字段 > CLI `-g` / `-l` 选项 > 服务端默认值。未写入表达式的字段继续继承 CLI 或服务端默认值；需要放宽默认筛选时显式使用 `*`。
- **值格式与平台上限**：版本与加载器值仅支持 ASCII 字母、数字与 `.`、`-`、`_`、`+`，不支持正则表达式、范围区间、取反或嵌套括号。CurseForge 单次搜索最多支持 4 个版本与 5 个加载器。
- **错误定位**：表达式语法错误会报告基于 1 的字符列号。

### 搜索表达式示例

```text
# 按关键词与单个版本、加载器搜索
create @version 1.20.1 @loader fabric

# 同一字段匹配多个候选版本或加载器
create @version (1.20.1 | 1.21.1) @loader (forge | neoforge)

# 包含引号与特殊字符的关键词短语
"Steam 'n' Rails" @loader forge

# 清除默认版本限制，仅按加载器筛选
sodium @version * @loader fabric
```
