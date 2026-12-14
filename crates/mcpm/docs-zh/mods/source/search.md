# 搜索远程项目（`mcpm-tools mods source search`）

用于按关键词与兼容性表达式在 Modrinth、CurseForge 等远程平台搜索 Minecraft Mod 项目。需要自动带入已登记服务端的 Minecraft 版本与加载器时，参见 [`mcpm mods source search`](../../server/mods/source/search.md)。

[English](../../../docs/mods/source/search.md)

---

## `mcpm-tools mods source search`

并发查询全部已选远程来源并展示各平台的搜索结果，支持交互式 TUI 浏览、搜索表达式自动补全与直接钻取发布文件。

```text
mcpm-tools mods source search [OPTIONS] [QUERY]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[QUERY]` | 搜索表达式，关键词在前、可选 `@version` / `@loader` 字段在后，详见 [搜索表达式语法](README.md#搜索表达式语法)；省略时按默认条件浏览 |
| `--source <SOURCE>` | 指定来源（`modrinth`、`curseforge`、`curseforge@KEY`），可重复或逗号分隔，替换默认来源 |
| `--sources <SOURCES>` | 逗号分隔的来源列表，与 `--source` 合并并替换默认来源 |
| `-g`, `--game-version <GAME_VERSION>` | 按 Minecraft 版本筛选项目 |
| `-l`, `--loader <LOADER>` | 按加载器筛选项目（如 `forge`、`neoforge`、`fabric`、`quilt`） |
| `--sort <SORT>` | 排序方式：`default`、`downloads`、`updated`、`newest`（仅 Modrinth）；默认取 `sources.toml` 的 `search_sort`（初始 `downloads`） |
| `--offset <OFFSET>` | 跳过的项目数，默认 `0` |
| `--limit <LIMIT>` | 每页结果数（`1`–`100`；CurseForge 上限 `50`）；默认取 `sources.toml` 的 `page_limit`（初始 `20`） |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `-C <IONSPDU>` | 按字母选列：`I`=index、`O`=source、`N`=name、`S`=slug、`P`=id、`D`=summary、`U`=url；显式选列时终端默认进入 `console` |
| `--columns <COLUMNS>` | 逗号分隔的列名（`index`、`source`、`name`、`slug`、`id`、`summary`、`url`），与 `-C`、`--column` 合并 |
| `--column <COLUMN>` | 选择单个列名，可重复指定 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 在交互式 TUI 中搜索 create
mcpm-tools mods source search create

# 使用搜索表达式组合版本与加载器条件
mcpm-tools mods source search 'create @version 1.20.1 @loader fabric'

# 在指定来源上匹配多个版本与加载器
mcpm-tools mods source search 'create @version (1.20.1 | 1.21.1) @loader (forge | neoforge)' --source curseforge

# 显式选列并以 Console 表格输出
mcpm-tools mods source search create -g 1.21.1 -l fabric --console -C IONP

# 输出带表头的 TSV
mcpm-tools mods source search create --tsv -H --limit 10

# 输出结构化 JSON 报告
mcpm-tools mods source search create --json --limit 10
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `tui` | 交互终端默认（未显式选列时）、`--tui` | 多来源标签页交互浏览，支持搜索栏编辑与发布文件钻取 |
| `console` | `--console`、显式选列时终端默认、或非交互降级 | 终端下按来源输出自适应宽度表格；重定向下输出缩进记录块或指定列 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 默认全量 7 列制表符分隔表，支持 `-H` 与选列 |
| `json` | `--json` / `--format json` | 输出包含查询分页元信息、逐来源状态与 `items` 的单个 JSON 对象 |

### 输出格式

#### TUI

顶部显示来源标签栏与搜索表达式输入框，中部为结果列表，下方为项目详情面板。

| 按键 | 行为 |
| --- | --- |
| `[` / `]` / `1`–`9` | 在多个来源标签间切换（各标签独立保存分页与选中位置） |
| `/` | 编辑搜索表达式（`Enter` 执行搜索，`Esc` 放弃修改） |
| `↑` / `↓` / `PgUp` / `PgDn` | 移动结果选中项或在 `@loader` / `@version` 补全弹窗中选择候选项 |
| `Tab` / `Shift+Tab` | 在搜索框、结果表与详情面板间切换焦点；补全弹窗中确认插入 |
| `Ctrl+R` | 重试失败的版本目录加载 |
| `Enter` | 在结果表打开当前项目的发布文件列表（`Esc` 返回）；在详情面板展开或折叠字段 |
| `c` | 复制详情面板中当前选中的字段值 |
| `q` / `Esc` | 退出 TUI |

#### Console

终端下按来源顺序展示结果表（单来源时默认隐藏 `source` 列，多来源时显示来源标题与分页计数）：

```text
Modrinth · 1–2 / 123
1  Create                 create   LNytGWDc  Aesthetic Technology
2  Create: Steam 'n' Rails  railways  ZzjhlDgM  Adding depth to Create's trains
```

重定向下显式传入 `--console`（未显式选列时）输出缩进记录块：

```text
Modrinth (1-1 / 123)
1. Create [modrinth / LNytGWDc] (slug: create)
  Summary: Aesthetic Technology
  URL: https://modrinth.com/mod/create
```

#### TSV

默认输出全部 7 列，顺序为 `index`、`source`、`name`、`slug`、`id`、`summary`、`url`：

```text
index	source	name	slug	id	summary	url
1	modrinth	Create	create	LNytGWDc	Aesthetic Technology	https://modrinth.com/mod/create
```

| 字母 | 列名 | 说明 |
| --- | --- | --- |
| `I` | `index` | 平台分页内的 1 起始序号（`offset + 1` 起） |
| `O` | `source` | 来源 ID（如 `modrinth`、`curseforge`） |
| `N` | `name` | 项目显示名称 |
| `S` | `slug` | 项目 slug；缺失为空串 |
| `P` | `id` | 平台 Project ID |
| `D` | `summary` | 项目简介 |
| `U` | `url` | 项目主页 URL；缺失为空串 |

#### JSON

结构定义（`ErrorObject` 定义见 [`mods cache`](../cache.md#json)）：

```ts
type SourceSearchOutput = {
  query: string;
  offset: number;
  limit: number;
  sources: {
    source: string;
    offset: number;
    limit: number;
    count: number;
    total: number | null;
    error: ErrorObject | null;
  }[];
  items: {
    index: number;
    source: string;
    id: string;
    slug: string | null;
    name: string;
    summary: string;
    loaders: string[];
    game_versions: string[];
    categories: string[];
    url: string | null;
    icon_url: string | null;
  }[];
};
```

示例：

```json
{
  "query": "create",
  "offset": 0,
  "limit": 20,
  "sources": [
    {
      "source": "modrinth",
      "offset": 0,
      "limit": 20,
      "count": 1,
      "total": 123,
      "error": null
    }
  ],
  "items": [
    {
      "index": 1,
      "source": "modrinth",
      "id": "LNytGWDc",
      "slug": "create",
      "name": "Create",
      "summary": "Aesthetic Technology",
      "loaders": ["forge", "neoforge"],
      "game_versions": ["1.20.1"],
      "categories": ["technology"],
      "url": "https://modrinth.com/mod/create",
      "icon_url": null
    }
  ]
}
```

### 备注

- **多来源独立排序**：全部已选来源并发查询，各自保留排序与分页，不跨平台合并去重。
- **部分来源失败**：若部分来源失败，成功来源的结果正常展示，非交互模式下最终以退出码 `1` 退出；JSON 模式下失败明细记录在 `sources[].error` 中。TSV 模式下至少有一个来源成功时才输出表头行。
