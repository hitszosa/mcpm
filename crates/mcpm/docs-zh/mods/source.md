# 远程 Mod 来源

在 Modrinth 与 CurseForge 上搜索项目、浏览发布文件、下载归档，以及按文件内容识别本地 Mod 的远程来源。需要结合已登记服务端的 Minecraft 版本与 Loader 默认值时，参见[服务端 Mod 来源](../server/mods-source.md)。

[English](../../docs/mods/source.md)

## `mcpm-tools mods source search`

按关键词与兼容性条件在远程平台搜索 Mod 项目。

```text
mcpm-tools mods source search [OPTIONS] [QUERY]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[QUERY]` | 搜索表达式，关键词在前，后接可选的 `@version` / `@loader` 条件；省略时按默认条件浏览。 |
| `--source <SOURCE>` | 指定来源（`modrinth`、`curseforge` 或 `curseforge@KEY`），可重复指定或用逗号分隔；指定后替换默认来源列表。 |
| `--sources <SOURCES>` | 以逗号分隔的来源列表；指定后替换默认来源列表，可与 `--source` 组合。 |
| `-g`, `--game-version <GAME_VERSION>` | 按 Minecraft 版本筛选项目。 |
| `-l`, `--loader <LOADER>` | 按 Loader 筛选项目（例如 `forge`、`neoforge`、`fabric`、`quilt`）。 |
| `--sort <SORT>` | 排序方式：`default`（平台默认排序）、`downloads`、`updated`、`newest`（仅 Modrinth）。默认取配置文件中的 `search_sort`（初始为 `downloads`）。 |
| `--offset <OFFSET>` | 跳过的项目数，默认 `0`。 |
| `--limit <LIMIT>` | 每页结果数（`1..=100`；CurseForge 限制 `1..=50`）。默认取配置文件中的 `page_limit`（初始为 `20`）。 |
| `-N`, `--no-ui` | 禁用 TUI，直接以 Console 列表输出。 |
| `-H`, `--headers` | Raw 模式下输出一行 TSV 表头；Console 与 TUI 下忽略。 |
| `-C <IONSPDU>` | 按紧凑字母选择列，并禁用 TUI：`I`=index、`O`=source、`N`=name、`S`=slug、`P`=id、`D`=summary、`U`=url。 |
| `--columns <COLUMNS>` | 以逗号分隔的列名（`index`、`source`、`name`、`slug`、`id`、`summary`、`url`），与 `-C` 合并生效，并禁用 TUI。 |

### 示例

```sh
mcpm-tools mods source search create
mcpm-tools mods source search 'create @version 1.20.1 @loader fabric'
mcpm-tools mods source search 'create @version (1.20.1 | 1.21.1) @loader (forge | neoforge)' --source curseforge
mcpm-tools mods source search "\"Steam 'n' Rails\" @loader forge" --sources modrinth,curseforge
mcpm-tools mods source search create -g 1.21.1 -l fabric -N -C IONP
mcpm-tools --raw mods source search create -H --limit 10
```

### 搜索表达式

`mcpm-tools mods source search` 与 `mcpm mods source search` 共用同一套搜索表达式语法。关键词放在字段条件之前；在 Shell 中需将整条表达式用引号括起。

| 语法 | 含义 |
| --- | --- |
| `create railways` | 将整段关键词原样提交给平台，不按布尔 AND 拆分。 |
| `@version 1.20.1` | 精确匹配 Minecraft 版本。 |
| `@loader fabric` | 精确匹配 Loader 名称（不区分大小写）；`forge` 不会匹配 `neoforge`。 |
| `@version (1.20.1 \| 1.21.1)` | 匹配组内任意一个版本（OR）。 |
| `@loader (forge \| neoforge)` | 匹配组内任意一个 Loader（OR）。 |
| `@version *` / `@loader *` | 清除对应筛选条件，包括 CLI 选项与服务端默认值。 |

- 不同字段之间为 AND，同一分组内各项为 OR；重复候选项自动去重。每个字段只能出现一次，多值需写入分组。
- 优先级为：表达式字段 > `-g` / `-l` 选项 > 服务端默认值。移除字段后恢复默认筛选；需放宽默认筛选时使用 `*`。
- 关键词包含 `@`、`(`、`)`、`|` 或 `&` 时，用单引号或双引号括起，或用反斜杠转义；字面反斜杠写作 `\\`。
- 不支持正则表达式、取反、版本区间或一般嵌套布尔表达式。语法错误会指出基于 1 的字符列号。
- 关键词匹配与排序由各平台自行决定。CurseForge 单次搜索最多支持 4 个版本和 5 个 Loader，传入不支持的 Loader 会直接报错。

### 多来源结果与交互浏览

所有选中的来源会并发查询，各平台保留自身的排序与分页，结果不会跨平台合并或去重。部分来源查询失败时，成功来源的结果照常展示，错误输出至 stderr；若全部来源失败或非交互模式下存在失败来源，命令以非零状态退出。

- **TUI（终端默认）**：
  - 当选中多个来源时，顶部显示来源标签栏，按 `[` / `]`、数字键 `1`–`9` 或鼠标点击切换来源，不重启界面。每个来源标签独立保存自身的分页偏移、选中项与详情位置。
  - 按 `/` 编辑顶部搜索表达式，按 `Enter` 向全部已选来源重新发起搜索，按 `Esc` 放弃修改。编辑草稿中的语法错误以红色下划线标出，提交出错时将光标定位到出错列并保留已有结果。
  - 在 `@loader` 或 `@version` 位置自动弹出候选补全框。Loader 候选为 `forge`、`neoforge`、`fabric`；Minecraft 版本目录按当前来源标签后台加载并缓存于本次会话，加载失败时允许手动输入并按 `Ctrl-R` 重试。用 `Up`/`Down` 或 `PageUp`/`PageDown` 选择，`Enter`/`Tab` 或点击插入草稿；插入后需再次按 `Enter` 执行搜索。按 `Esc` 先关闭补全框，再按一次放弃编辑。
  - 按 `Tab` / `Shift-Tab` 在搜索框、结果表和详情面板间切换，支持鼠标点击与滚轮。在结果表中按 `Enter` 打开当前项目的发布文件列表（沿用当前来源与所有版本/Loader 筛选条件），按 `Esc` 返回搜索。
  - 在详情面板中，按 `Up`/`Down` 或 `j`/`k` 选择字段，`c` 复制完整字段值，`Enter` 展开或折叠详情。
  - 版本列表在结果行中按主次版本倒序展示，最多显示三组缩写项并附 `(all N versions)`；详情面板换行展示完整列表。元数据取自平台返回值，CurseForge 可能仅返回近期文件的版本信息。
- **Console（`-N` / `--no-ui`）**：仅选中一个来源时默认隐藏 `source` 列；选中多个来源时，按来源顺序逐段输出带来源标题与分页计数的表格。
- **Raw（`--raw` 或重定向 stdout）**：默认包含 `source` 列（`index`、`source`、`name`、`slug`、`id`、`summary`、`url`），按来源顺序依次输出各平台结果行；传入 `-H` 且至少有一个来源成功时，在首行前输出一次表头。

---

## `mcpm-tools mods source files`

列出远程 Mod 项目的发布文件（别名：`file`），支持分页、兼容性筛选、固定查看指定文件与查看依赖声明。

```text
mcpm-tools mods source files [OPTIONS] [[SOURCE:]PROJECT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[[SOURCE:]PROJECT]...` | 目标项目，支持平台 Project ID 或精确 slug，可带 `<source>:` 前缀锁定来源。重定向 stdin 时，每行追加一个目标。 |
| `--source <SOURCE>` | 指定来源，可重复或逗号分隔；替换默认来源列表。 |
| `--sources <SOURCES>` | 逗号分隔的来源列表；替换默认来源列表。 |
| `--selected <FILE_ID>` | 将指定文件固定显示在列表首位，不受当前页码与筛选条件影响（仅限单个项目）。 |
| `-g`, `--game-version <GAME_VERSION>` | 按 Minecraft 版本筛选文件。 |
| `-l`, `--loader <LOADER>` | 按 Loader 筛选文件（别名 `--loaders`），可重复指定或用逗号分隔，命中任意一个即匹配。 |
| `--release-type <CHANNEL>` | 在分页前按发布渠道筛选：`release`、`beta`、`alpha`。 |
| `--offset <OFFSET>` | 每个项目跳过的匹配文件数，默认 `0`。 |
| `--limit <LIMIT>` | 每个项目返回的最大文件数（正整数，按最新优先）。默认取配置文件中的 `page_limit`。 |
| `-N`, `--no-ui` | 禁用 TUI，以列表形式输出。 |
| `-H`, `--headers` | Raw 模式下在首条结果前输出一次表头；Console 与 TUI 下忽略。 |
| `-C <ISOPFNVRGLABDU>` | 按紧凑字母选择列并禁用 TUI：`I`=index、`S`=selected、`O`=source、`P`=project、`F`=id、`N`=name、`V`=version、`R`=release、`G`=game-versions、`L`=loaders、`A`=filename、`B`=size、`D`=dependencies、`U`=url。 |
| `--columns <COLUMNS>` | 逗号分隔的列名，与 `-C` 合并生效，并禁用 TUI。 |

### 示例

```sh
mcpm-tools mods source files sodium
mcpm-tools mods source files 688231
mcpm-tools mods source files modrinth:sodium curseforge:238222 -N
mcpm-tools mods source files sodium --selected yaoBL9D9
mcpm-tools mods source files 688231 -l fabric -g 1.21.1 --columns id,filename,dependencies
printf '%s\n' create create-steam-n-rails | mcpm-tools mods source files -H --raw
```

### 多来源解析与目标前缀

- 目标不带 `<source>:` 前缀时，按已选来源顺序依次尝试解析项目，首个成功解析的来源成为该项目的命中来源。例如默认来源顺序为 `modrinth,curseforge` 时，传入 CurseForge 数字项目 ID `688231` 会自动回退到 CurseForge。
- 目标带 `<source>:` 前缀（例如 `modrinth:sodium`、`curseforge:238222`）时，锁定仅在该来源查询；前缀指定的来源必须位于当前已选来源列表中，否则在执行前立即报错。
- 当所有候选来源均无法解析该项目时，合并输出各来源的失败原因。一旦某个来源成功解析了项目，后续获取文件列表或指定文件均停留在该来源，不再静默回退到其他来源。

### 固定文件、依赖列与输出格式

- **固定文件（`--selected`）**：仅在传入单个项目时可用。文件不存在或不属于该项目时会报错。TUI 中固定文件置顶显示在 `Selected` 区域并在原列表位置保留条目（名称使用主色区分）；Console 与 Raw 中仅在首位输出一次。Raw 模式下固定文件的 `index` 为空、`selected` 为 `true`。
- **依赖列（`dependencies` / `-C D`）**：以逗号分隔的 `<类型>:<目标>` 列表输出文件声明的依赖，例如 `required:P7dR8mSH,optional:gvQqBUqZ`；指向具体文件时表示为 `<project>@file:<file_id>` 或 `file:<file_id>`。Console 卡片在存在依赖时额外展示 `Dependencies` 行。
- **统一列集合**：Raw 模式与显式选列使用同一组 14 列顺序：`index`、`selected`、`source`、`project`、`id`、`name`、`version`、`release`、`game_versions`、`loaders`、`filename`、`size`、`dependencies`、`url`（`--columns` 同时接受 `game-versions` 与 `game_versions`，Raw 表头输出 `game_versions`）。
- **TUI 浏览**：单项目且未指定 `-N` 或显式列时在终端默认进入 TUI，绑定到命中来源进行分页。按 `Tab` / `Shift-Tab` 在文件列表与详情间切换，`Up`/`Down` 或 `j`/`k` 移动选择，`PageUp`/`PageDown` 翻屏，`Left`/`Right` 或 `p`/`n` 请求上一页/下一页远程结果，`Home`/`End` 跳至首尾，`Enter` 展开/折叠详情，`c` 复制当前字段，`Esc` 或 `q` 退出。传入多个项目时自动使用列表输出。

---

## `mcpm-tools mods source download`

从远程平台下载一个或多个 Mod 文件到本地或远端执行主机，并在落盘前校验文件大小与哈希。

```text
mcpm-tools mods source download [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[[SOURCE:]PROJECT[@VERSION\|@file:FILE_ID]]...` | 下载目标，支持来源前缀与内联版本或文件 ID 定位。重定向 stdin 时每行追加一个目标。 |
| `--source <SOURCE>` | 指定来源，可重复或逗号分隔；替换默认来源列表。 |
| `--sources <SOURCES>` | 逗号分隔的来源列表；替换默认来源列表。 |
| `--mod-version <VERSION>` | 按作者声明的版本号精确匹配（仅单目标，与 `--file-id` 及内联 `@` 冲突）。 |
| `--file-id <FILE_ID>` | 直接下载指定平台文件 ID（仅单目标，与 `--mod-version` 及内联 `@` 冲突）。 |
| `--release-type <CHANNEL>` | 未指定文件 ID 时按发布渠道筛选：`release`、`beta`、`alpha`。 |
| `-g`, `--game-version <GAME_VERSION>` | 未指定文件 ID 时按 Minecraft 版本筛选。 |
| `-l`, `--loader <LOADER>` | 未指定文件 ID 时按 Loader 筛选（别名 `--loaders`），支持重复或逗号分隔。 |
| `-o`, `--output <FILE>` | 写入指定文件路径（仅单目标，与 `-O` 冲突）。 |
| `-O`, `--output-dir <DIR>` | 写入目标目录（与 `-o` 冲突）；省略 `-o` 与 `-O` 时默认写入当前目录 `.`。 |
| `-f`, `--force` | 校验通过后覆盖已存在的目标文件。 |
| `-n`, `--dry-run` | 仅解析目标、执行版本消歧与本地同名冲突检查，保持磁盘目录与文件不变。 |
| `-H`, `--headers` | Raw 模式下在首条完成记录前输出 TSV 表头；Console 下忽略。 |

### 示例

```sh
mcpm-tools mods source download sodium -g 1.21.1 -l fabric -O ./downloads
mcpm-tools mods source download sodium@mc1.21.1-0.6.0-fabric -g 1.21.1 -l fabric -o ./sodium.jar -n
mcpm-tools mods source download curseforge:238222@file:5846710 -O ./downloads
printf '%s\n' sodium lithium | mcpm-tools mods source download -g 1.21.1 -l fabric -O ./downloads -H --raw
```

### 版本定位、校验与输出

- **目标定位**：不带 `@` 选择器时下载最新的兼容发布文件；`@<version>`（或 `--mod-version`）按精确版本号匹配；`@file:<file_id>`（或 `--file-id`）直接定位具体发布文件。
- **多来源回退**：省略 `<source>:` 时按已选来源顺序尝试，若前一个来源未找到项目或没有匹配的发布文件则继续尝试下一个来源；显式 `<source>:` 锁定该来源且必须属于已选来源。
- **版本歧义处理**：精确版本号命中多个候选文件时，Console 模式会交互提示选择其一；Raw 模式输出候选列表至 stderr 并将该项记为失败。
- **预演模式（`-n` / `--dry-run`）**：完整执行多来源解析、版本消歧、批次内重名与本地目标冲突检查（未传 `-f` 时目标文件已存在仍报错），跳过字节传输与目录创建，输出预计落盘记录。
- **完整性校验**：下载完成后在执行主机上校验文件大小与平台提供的 SHA-1 / SHA-512 摘要，校验通过后才发布至最终路径。未传 `-f` 时目标文件已存在会报错且不覆盖。
- **Raw TSV 列**：固定为 `input`、`source`、`project_id`、`project_name`、`version`、`file_id`、`filename`、`size`、`path`。部分目标失败时会继续处理其余目标，全部结束后返回非零状态。

---

## `mcpm-tools mods source identify`

根据本地或远端文件的内容摘要在远程平台识别其对应的项目与发布文件。

```text
mcpm-tools mods source identify [OPTIONS] [PATH]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]...` | 待识别的字面文件路径（使用 `--ssh` 时为远端路径）。重定向 stdin 时每行追加一个路径。 |
| `--source <SOURCE>` | 指定来源，可重复或逗号分隔；替换默认来源列表。 |
| `--sources <SOURCES>` | 逗号分隔的来源列表；替换默认来源列表。 |
| `-f`, `--force` | 绕过只读识别缓存命中，强制向所有已选来源重新发起远程查询。 |
| `-p`, `--parallelism <COUNT>` | 最大并发文件识别数（正整数，默认取执行主机 `backend/runtime.toml` 的 `[execution].parallelism`，初始为 `10`）；输出仍保持输入顺序。 |
| `-C <IPOJFABRSQCG>` | 按紧凑字母选择列：默认 `IPOJFABRS`（`index`、`path`、`source`、`project`、`id`、`filename`、`size`、`role`、`status`），可选 `Q`=query_status、`C`=cache_coverage、`G`=origin。 |
| `--columns <COLUMNS>` | 逗号分隔的列名，与 `-C`、`--column` 合并生效。 |
| `--column <COLUMN>` | 单个列名，可重复指定。 |
| `-H`, `--headers` | Raw 模式下输出一行 TSV 表头；Console 下忽略。 |
| `--cache-dir <PATH>` | 指定执行主机上已初始化的 Mod 缓存目录（与 `--no-cache` 冲突）。 |
| `--no-cache` | 禁用本次识别的缓存查询（与 `--cache-dir` 冲突）。 |

### 示例

```sh
mcpm-tools mods source identify ./mods/create.jar
mcpm-tools mods source identify --sources modrinth,curseforge -p 4 ./mods/a.jar ./mods/b.jar
mcpm-tools mods source identify --source 'curseforge@KEY' -f ./mods/create.jar
printf '%s\n' ./mods/a.jar ./mods/b.jar | mcpm-tools mods source identify
mcpm-tools --raw mods source identify -H ./mods/create.jar --columns path,source,project,id,status,query_status,cache_coverage,origin
```

### 并发识别与只读缓存

- **多来源并发**：每个文件会并发查询全部已选来源，结果严格按输入文件顺序及来源选择顺序输出。重复传入同一物理文件会共享识别查询，并在每个原始输入位置分别输出结果。
- **匹配结果**：唯一校验通过的命中标记为 `matched`；未命中或存在多个无唯一结论的候选均标记为 `unmatched`。单个文件读取或某个来源请求失败不会中断后续文件，但命令最终以非零状态退出。
- **只读缓存**：默认先查询执行主机的 `~/.mcpm/cache/mods`（或 `--cache-dir` 指定目录）。命中有效缓存记录时跳过远程请求；未命中时直接查询远程来源且不会向缓存写入新记录。需要显式写入识别缓存时，使用 `mcpm-tools mods cache --metas ident`。
- **强制重查（`-f` / `--force`）**：跳过已缓存的识别命中结果，直接向已选来源发起实时查询。CurseForge 官方 API Key 与 Curse.tools 共享同一份 `curseforge` 缓存，凭据不会写入缓存。

---

## 共用行为

### 来源选择与配置

所有 `mods source` 命令共用 `--source` 与 `--sources`：

| 取值 | 含义 |
| --- | --- |
| `modrinth` | Modrinth API。 |
| `curseforge` | CurseForge 来源；若配置文件设置了 `curseforge.api_key` 则自动使用官方 API，否则使用 Curse.tools。 |
| `curseforge@KEY` | 使用指定官方 API Key 直接访问 CurseForge API。 |

- 未传入 `--source` 与 `--sources` 时，读取 `~/.mcpm/frontend/sources.toml`（或 `$MCPM_CONFIG_DIR/frontend/sources.toml`）中的默认来源列表；未配置时默认为 `["modrinth", "curseforge"]`。
- 同一规范来源不能重复指定（例如同时传入 `curseforge` 与 `curseforge@KEY`，或重复传入 `modrinth`），否则在发起网络请求前立即报错。凭据值不会出现在错误消息或日志中。
- `mods list` 也接受 `--source`、`--sources` 以及 `--mirrors`、`--mirror-timeout`，仅在进入交互式 TUI 时生效，用于自定义 TUI 内嵌识别的来源与镜像路由；在 Console（`--no-ui`）与 Raw 模式下完全忽略。

### 镜像路由与超时

所有联网的 Mod 与缓存命令（`mods source {search,files,download,identify}`、`mods install`、`mods list` TUI、`mods cache` 以及 `cache refresh ident`）均正交支持以下 Host 镜像选项（与指代 Mod 平台的 `--source`/`--sources` 严格分离）：

| 选项 | 说明 |
| --- | --- |
| `--mirrors <MIRROR1,MIRROR2,...>` | 执行主机在请求 Mod API 与下载文件时按顺序尝试的镜像/下载源（例如 `bmclapi,mcim,official` 或 `official`）；显式传入时替换 Host `backend/download.toml` 的默认顺序。 |
| `--mirror-timeout <CONNECT[:READ]>` | 连接与单次响应读取超时（正整数秒）；仅填 `CONNECT` 时 `READ` 为其 3 倍。 |

- 个人凭据与 API Key（如 `curseforge@KEY` 或 `frontend/sources.toml` 中的 `curseforge.api_key`）绝不会发往任何第三方镜像，仅在直连官方上游时附加。
- 当配置了版权声明的第三方镜像实际响应请求时，mcpm 会在单次进程内向 stderr 展示一次提示（兼容进度条、TUI 与 `--raw` 模式，绝不污染 stdout）。

配置文件 `~/.mcpm/frontend/sources.toml` 示例：

```toml
version = 1

[query]
default_sources = ["modrinth", "curseforge"]
search_sort = "downloads"
page_limit = 20

[curseforge]
api_key = ""
```

### 输出模式

- **TUI**：`search` 与单项目 `files` 在终端默认启用；传入 `-N` / `--no-ui` 或显式选择列时退出 TUI。
- **Console**：按主题配色输出可读文本，各来源与 Loader 使用各自配置的主题色；设置 `NO_COLOR` 关闭颜色并保留排版。
- **Raw**：传入 `--raw` 或重定向 stdout 时启用，输出无样式、转义后的制表符分隔（TSV）记录，并关闭进度指示器。进度、警告与错误始终写入 stderr。

### 远端执行（SSH）

全部四个 `mods source` 子命令均支持全局 `--ssh <COMMAND>` 与 `--ssh-daemon <PATH>` 选项：

```sh
mcpm-tools --ssh 'ssh user@host' mods source search sodium -N
mcpm-tools --ssh 'ssh user@host' mods source download sodium -g 1.21.1 -l fabric -O /srv/downloads
mcpm-tools --ssh 'ssh user@host' mods source identify /srv/mods/create.jar
```

启用 `--ssh` 后，目标路径解析、文件读写、哈希计算、缓存访问、远程平台请求与下载落盘校验均在远端主机执行，交互式 TUI、终端渲染与结果输出留在本机。
