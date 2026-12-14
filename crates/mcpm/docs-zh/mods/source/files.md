# 浏览发布文件（`mcpm-tools mods source files`）

用于按平台 Project ID 或精确 slug 列出远程 Mod 项目的发布文件（别名 `file`），支持兼容性筛选、分页、固定查看指定文件与展示依赖声明。需要自动带入已登记服务端的 Minecraft 版本与加载器时，参见 [`mcpm mods source files`](../../server/mods/source/files.md)。

[English](../../../docs/mods/source/files.md)

---

## `mcpm-tools mods source files <PROJECT>`

查询单个远程项目的发布文件，在交互终端默认打开 TUI 文件浏览器，支持 `--selected` 将指定文件固定置顶。

```text
mcpm-tools mods source files [OPTIONS] <[SOURCE:]PROJECT>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<[SOURCE:]PROJECT>` | 目标项目（平台 Project ID 或精确 slug），可带 `<source>:` 前缀锁定来源 |
| `--source <SOURCE>` / `--sources <SOURCES>` | 指定来源列表，替换 `sources.toml` 默认来源 |
| `--selected <FILE_ID>` | 将指定文件固定置顶在列表首位，不受当前页码与筛选条件影响（仅限单项目） |
| `-g`, `--game-version <GAME_VERSION>` | 按 Minecraft 版本筛选发布文件 |
| `-l`, `--loader <LOADER>` | 按加载器筛选发布文件（别名 `--loaders`），可逗号分隔或重复指定，命中任意一个即匹配 |
| `--release-type <CHANNEL>` | 分页前按发布渠道筛选：`release`、`beta`、`alpha` |
| `--offset <OFFSET>` | 跳过的匹配文件数，默认 `0` |
| `--limit <LIMIT>` | 返回的最大匹配文件数（按最新优先）；默认取 `sources.toml` 的 `page_limit`（初始 `20`） |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `-C <ISOPFNVRGLABDU>` | 按字母选列（见下方 TSV 列说明）；显式选列时终端默认进入 `console` |
| `--columns <COLUMNS>` / `--column <COLUMN>` | 选择输出列（支持 `game-versions` 与 `game_versions`），与 `-C` 合并 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 在交互式 TUI 中浏览 Sodium 发布文件
mcpm-tools mods source files sodium

# 固定展示指定文件 ID 并按版本与加载器筛选
mcpm-tools mods source files sodium --selected yaoBL9D9 -g 1.21.1 -l fabric

# 显式选列查看文件 ID、文件名与依赖关系
mcpm-tools mods source files 688231 -l fabric -g 1.21.1 --columns id,filename,dependencies

# 输出带表头的 TSV
mcpm-tools mods source files 688231 --tsv -H

# 输出 JSON 报告
mcpm-tools mods source files sodium --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `tui` | 交互终端默认（未显式选列时）、`--tui` | 文件列表与详情交互浏览，支持翻页与字段复制 |
| `console` | `--console`、显式选列时终端默认、或非交互降级 | 输出项目标题、分页计数与文件卡片或选定列 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 默认全量 14 列制表符分隔表，支持 `-H` 与选列 |
| `json` | `--json` / `--format json` | 输出包含分页元信息、`projects` 与 `items` 的单个 JSON 对象 |

### 输出格式

#### TUI

界面展示文件列表与详情面板；传入 `--selected` 时在顶部 `Selected` 区域固定显示对应文件。

| 按键 | 行为 |
| --- | --- |
| `↑` / `↓` / `j` / `k` / `PgUp` / `PgDn` / `Home` / `End` | 移动选中文件或滚动详情字段 |
| `←` / `→` / `p` / `n` | 上一页 / 下一页 |
| `Tab` / `Shift+Tab` | 在文件列表与详情面板间切换焦点 |
| `Enter` | 展开或折叠完整详情 |
| `c` | 复制详情面板中当前选中字段的值 |
| `q` / `Esc` | 退出 TUI |

#### Console

未显式选列时按文件卡片展示：

```text
modrinth / AANobbMI
1 files shown · offset 0 · 42 matching files

1. Sodium 0.6.0
  ID: yaoBL9D9 · Version: mc1.21.1-0.6.0-fabric · release
  Minecraft: 1.21.1
  Loaders: fabric
  File: sodium-fabric-0.6.0+mc1.21.1.jar (123456 bytes, 1 dependencies)
  Dependencies: required:P7dR8mSH
  URL: https://cdn.modrinth.com/sodium.jar
```

#### TSV

默认输出全部 14 列，顺序为 `index`、`selected`、`source`、`project`、`id`、`name`、`version`、`release`、`game_versions`、`loaders`、`filename`、`size`、`dependencies`、`url`：

```text
index	selected	source	project	id	name	version	release	game_versions	loaders	filename	size	dependencies	url
1	false	modrinth	AANobbMI	yaoBL9D9	Sodium 0.6.0	mc1.21.1-0.6.0-fabric	release	1.21.1	fabric	sodium-fabric-0.6.0+mc1.21.1.jar	123456	required:P7dR8mSH	https://cdn.modrinth.com/sodium.jar
```

| 字母 | 列名 | 说明 |
| --- | --- | --- |
| `I` | `index` | 页内 1 起始序号；`--selected` 置顶行为空串 |
| `S` | `selected` | 是否为 `--selected` 置顶文件（`true` / `false`） |
| `O` | `source` | 来源 ID |
| `P` | `project` | 平台 Project ID |
| `F` | `id` | 平台 File ID |
| `N` | `name` | 发布名称 |
| `V` | `version` | 版本号；缺失为空串 |
| `R` | `release` | 发布渠道：`release` / `beta` / `alpha` / `unknown` |
| `G` | `game_versions` | 支持的 Minecraft 版本（逗号分隔） |
| `L` | `loaders` | 支持的加载器（逗号分隔） |
| `A` | `filename` | 发布文件名 |
| `B` | `size` | 文件字节大小 |
| `D` | `dependencies` | 逗号分隔的 `<类型>:<目标>`（如 `required:P7dR8mSH`、`optional:gvQqBUqZ@file:file-9`） |
| `U` | `url` | 直接下载 URL；不可用为空串 |

#### JSON

结构定义（`ErrorObject` 与 `FileHash` 定义见 [`mods cache`](../cache.md#json)）：

```ts
type SourceFilesOutput = {
  offset: number;
  limit: number;
  projects: {
    input: string;
    source: string | null;
    project_id: string | null;
    offset: number;
    limit: number;
    count: number;
    total: number | null;
    error: ErrorObject | null;
  }[];
  items: {
    index: number | null;
    selected: boolean;
    source: string;
    project_id: string;
    file_id: string;
    name: string;
    version: string | null;
    release_type: "release" | "beta" | "alpha" | "unknown";
    game_versions: string[];
    loaders: string[];
    filename: string;
    size: number;
    download_url: string | null;
    hashes: {
      algorithm: "sha1" | "sha256" | "sha512" | "md5";
      value: string;
    }[];
    dependencies: {
      kind: "required" | "optional" | "incompatible" | "embedded" | "tool" | "include";
      target_type: "project" | "file" | "filename";
      source: string | null;
      project_id: string | null;
      file_id: string | null;
      filename: string | null;
    }[];
  }[];
};
```

示例：

```json
{
  "offset": 0,
  "limit": 20,
  "projects": [
    {
      "input": "sodium",
      "source": "modrinth",
      "project_id": "AANobbMI",
      "offset": 0,
      "limit": 20,
      "count": 1,
      "total": 42,
      "error": null
    }
  ],
  "items": [
    {
      "index": 1,
      "selected": false,
      "source": "modrinth",
      "project_id": "AANobbMI",
      "file_id": "yaoBL9D9",
      "name": "Sodium 0.6.0",
      "version": "mc1.21.1-0.6.0-fabric",
      "release_type": "release",
      "game_versions": ["1.21.1"],
      "loaders": ["fabric"],
      "filename": "sodium-fabric-0.6.0+mc1.21.1.jar",
      "size": 123456,
      "download_url": "https://cdn.modrinth.com/sodium.jar",
      "hashes": [
        {
          "algorithm": "sha1",
          "value": "a9993e364706816aba3e25717850c26c9cd0d89d"
        }
      ],
      "dependencies": [
        {
          "kind": "required",
          "target_type": "project",
          "source": "modrinth",
          "project_id": "P7dR8mSH",
          "file_id": null,
          "filename": null
        }
      ]
    }
  ]
}
```

### 备注

- **固定文件去重**：传入 `--selected <FILE_ID>` 时，该文件固定在首位输出一次（TSV 中 `index` 为空、`selected` 为 `true`；JSON 中 `index` 为 `null`、`selected` 为 `true`），当前页内若包含同一文件会自动去重。
- **来源锁定规则**：无 `<source>:` 前缀时按已选来源顺序尝试解析，首个成功解析该项目的来源将用于后续文件查询；显式 `<source>:` 锁定对应来源。

---

## `mcpm-tools mods source files <PROJECT>...`（多项目批量模式）

同时传入多个项目参数或通过重定向 stdin 逐行传入多个目标时，命令自动以列表形式依次输出全部项目的发布文件（不进入 TUI，不支持 `--selected`）。

```text
mcpm-tools mods source files [OPTIONS] <[SOURCE:]PROJECT> <[SOURCE:]PROJECT>...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<[SOURCE:]PROJECT>...` | 多个项目目标；重定向 stdin 每非空行追加一个目标 |
| `--source <SOURCE>` / `--sources <SOURCES>` | 指定来源列表，替换默认来源 |
| `-g`, `--game-version <GAME_VERSION>` / `-l`, `--loader <LOADER>` / `--release-type <CHANNEL>` | 统一应用于每个项目的兼容性与渠道筛选 |
| `--offset <OFFSET>` / `--limit <LIMIT>` | 独立应用于每个项目的分页偏移与上限 |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |
| `-H`, `--headers` / `-C <ISOPFNVRGLABDU>` / `--columns <COLUMNS>` / `--column <COLUMN>` | 控制输出列与 TSV 表头 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 批量查询不同来源上的多个项目
mcpm-tools mods source files modrinth:sodium curseforge:238222 --console

# 通过 stdin 批量查询并导出带表头 TSV
printf '%s\n' create create-steam-n-rails | mcpm-tools mods source files --tsv -H --limit 5

# 批量查询并输出合并的 JSON 报告
printf '%s\n' sodium lithium | mcpm-tools mods source files -g 1.21.1 -l fabric --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 按项目依次输出标题与文件列表 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 将全部项目的发布文件行汇总为 14 列 TSV |
| `json` | `--json` / `--format json` | 输出包含全部 `projects` 与 `items` 的单个 `SourceFilesOutput` JSON 对象 |

### 输出格式

#### Console

按输入顺序依次输出每个项目的区块：

```text
modrinth / AANobbMI
1 files shown · offset 0 · 42 matching files

1. Sodium 0.6.0
  ID: yaoBL9D9 · Version: mc1.21.1-0.6.0-fabric · release
  ...

curseforge / 238222
1 files shown · offset 0 · 180 matching files
...
```

#### TSV

与单项目模式共享相同的 14 列定义（通过 `source` 与 `project` 列区分所属项目）：

```text
index	selected	source	project	id	name	version	release	game_versions	loaders	filename	size	dependencies	url
1	false	modrinth	AANobbMI	yaoBL9D9	Sodium 0.6.0	mc1.21.1-0.6.0-fabric	release	1.21.1	fabric	sodium-fabric-0.6.0+mc1.21.1.jar	123456	required:P7dR8mSH	https://cdn.modrinth.com/sodium.jar
```

#### JSON

与单项目模式 [`files`](#json) 使用相同的 `SourceFilesOutput` 结构，其中 `projects` 数组按输入顺序记录每个目标的分页与失败信息，`items` 按项目顺序扁平展开：

```ts
type BatchSourceFilesOutput = SourceFilesOutput;
```

```json
{
  "offset": 0,
  "limit": 5,
  "projects": [
    {
      "input": "modrinth:sodium",
      "source": "modrinth",
      "project_id": "AANobbMI",
      "offset": 0,
      "limit": 5,
      "count": 1,
      "total": 42,
      "error": null
    },
    {
      "input": "modrinth:missing-project",
      "source": "modrinth",
      "project_id": null,
      "offset": 0,
      "limit": 5,
      "count": 0,
      "total": null,
      "error": {
        "remote": false,
        "message": "project not found",
        "causes": [],
        "branches": [],
        "tips": []
      }
    }
  ],
  "items": [
    {
      "index": 1,
      "selected": false,
      "source": "modrinth",
      "project_id": "AANobbMI",
      "file_id": "yaoBL9D9",
      "name": "Sodium 0.6.0",
      "version": "mc1.21.1-0.6.0-fabric",
      "release_type": "release",
      "game_versions": ["1.21.1"],
      "loaders": ["fabric"],
      "filename": "sodium-fabric-0.6.0+mc1.21.1.jar",
      "size": 123456,
      "download_url": "https://cdn.modrinth.com/sodium.jar",
      "hashes": [],
      "dependencies": []
    }
  ]
}
```

### 备注

- **部分失败处理**：批量模式中部分项目查询失败时继续处理其余项目并输出可用结果，最终以退出码 `1` 退出；JSON 模式下失败明细记录在对应 `projects[].error` 中。多项目模式下请求 `--tui` 返回退出码 `2`。
