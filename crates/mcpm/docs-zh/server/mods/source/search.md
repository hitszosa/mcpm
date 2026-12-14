# 服务端搜索远程项目（`mcpm mods source search`）

用于以已登记服务端的 Minecraft 版本与加载器作为默认兼容性条件，在 Modrinth、CurseForge 等远程平台搜索 Mod 项目。独立版本见 [`mcpm-tools mods source search`](../../../mods/source/search.md)，搜索表达式完整参考见 [搜索表达式语法](../../../mods/source/README.md#搜索表达式语法)。

[English](../../../../docs/server/mods/source/search.md)

---

## `mcpm mods source search`

自动带入服务端的 Minecraft 版本与加载器，在全部已选远程来源并发搜索兼容项目。

```text
mcpm mods source search [OPTIONS] [QUERY]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[QUERY]` | 搜索表达式（关键词在前，可选 `@version` / `@loader` 在后）；省略时按默认条件浏览 |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `--all-versions` | 关闭自动带入的服务端 Minecraft 版本与加载器默认筛选；不清除显式 `-g`、`-l` 或表达式字段 |
| `--source <SOURCE>` / `--sources <SOURCES>` | 指定来源列表（`modrinth`、`curseforge`、`curseforge@KEY`），替换默认来源 |
| `-g`, `--game-version <GAME_VERSION>` | 覆盖服务端的默认 Minecraft 版本筛选 |
| `-l`, `--loader <LOADER>` | 覆盖服务端的默认加载器筛选 |
| `--sort <SORT>` | 排序方式：`default`、`downloads`、`updated`、`newest`（仅 Modrinth）；默认取 `sources.toml` 的 `search_sort` |
| `--offset <OFFSET>` | 跳过的项目数，默认 `0` |
| `--limit <LIMIT>` | 每页结果数（`1`–`100`；CurseForge 上限 `50`）；默认取 `sources.toml` 的 `page_limit` |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `-C <IONSPDU>` / `--columns <COLUMNS>` / `--column <COLUMN>` | 选择输出列（`index`、`source`、`name`、`slug`、`id`、`summary`、`url`）；显式选列时终端默认进入 `console` |

全局选项见 [总览](../../../README.md)。

### 示例

```sh
# 按服务端版本与加载器在交互式 TUI 中搜索 create
mcpm mods source search create -s ./my-server

# 仅在 CurseForge 搜索并以 Console 输出
mcpm mods source search "Steam 'n' Rails" --source curseforge --console

# 放宽服务端默认版本与加载器筛选
mcpm mods source search create --all-versions

# 覆盖版本条件并输出指定列 TSV
mcpm mods source search create -g 1.21.1 --tsv -H --columns source,name,id

# 输出 JSON 报告
mcpm mods source search create --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `tui` | 交互终端默认（未显式选列时）、`--tui` | 多来源标签页交互浏览、搜索栏补全与发布文件钻取 |
| `console` | `--console`、显式选列时终端默认、或非交互降级 | 终端下输出自适应表格；重定向下输出缩进记录块或指定列 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 默认全量 7 列制表符分隔表，支持 `-H` 与选列 |
| `json` | `--json` / `--format json` | 输出包含查询分页元信息、`sources` 与 `items` 的单个 JSON 对象 |

### 输出格式

#### TUI

界面结构与快捷键（`[` / `]` 切换来源、`/` 编辑表达式、`Enter` 打开发布文件列表等）见 [`mcpm-tools mods source search`](../../../mods/source/search.md#tui)。

#### Console

```text
Modrinth · 1–1 / 123
1  Create  create  LNytGWDc  Aesthetic Technology
```

#### TSV

默认输出全部 7 列（`index`、`source`、`name`、`slug`、`id`、`summary`、`url`）：

```text
index	source	name	slug	id	summary	url
1	modrinth	Create	create	LNytGWDc	Aesthetic Technology	https://modrinth.com/mod/create
```

| 字母 | 列名 | 说明 |
| --- | --- | --- |
| `I` | `index` | 平台分页内 1 起始序号 |
| `O` | `source` | 来源 ID |
| `N` | `name` | 项目显示名称 |
| `S` | `slug` | 项目 slug；缺失为空串 |
| `P` | `id` | 平台 Project ID |
| `D` | `summary` | 项目简介 |
| `U` | `url` | 项目主页 URL；缺失为空串 |

#### JSON

结构定义（`ErrorObject` 定义见 [`mods cache`](../../../mods/cache.md#json)）：

```ts
type ServerSourceSearchOutput = {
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

- **筛选优先级**：表达式字段（`@version` / `@loader`）> 命令行 `-g` / `-l` > 服务端默认值。表达式中可用 `@version *` 或 `@loader *` 单独清除某一项默认条件。
- **部分来源失败**：若部分来源失败，成功来源结果正常展示，非交互模式下以退出码 `1` 退出；JSON 模式下失败明细记录在 `sources[].error` 中。
