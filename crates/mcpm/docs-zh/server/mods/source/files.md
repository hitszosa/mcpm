# 服务端浏览发布文件（`mcpm mods source files`）

用于以已登记服务端的 Minecraft 版本与加载器作为默认兼容性条件，浏览远程 Mod 项目的发布文件（别名 `file`）。独立版本见 [`mcpm-tools mods source files`](../../../mods/source/files.md)。

[English](../../../../docs/server/mods/source/files.md)

---

## `mcpm mods source files <PROJECT>`

查询单个远程项目兼容当前服务端的发布文件，交互终端默认打开 TUI 文件浏览器，支持 `--selected` 固定置顶指定文件。

```text
mcpm mods source files [OPTIONS] <[SOURCE:]PROJECT>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<[SOURCE:]PROJECT>` | 远程项目的平台 Project ID 或精确 slug（非本地 Mod ID），可带 `<source>:` 前缀锁定来源 |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `--all-versions` | 关闭自动带入的服务端 Minecraft 版本与加载器默认筛选；不清除显式 `-g` 或 `-l` |
| `--source <SOURCE>` / `--sources <SOURCES>` | 指定来源列表，替换默认来源 |
| `--selected <FILE_ID>` | 将指定文件固定置顶在列表首位，不受当前页码与筛选条件影响（仅限单项目） |
| `-g`, `--game-version <GAME_VERSION>` | 覆盖服务端的默认 Minecraft 版本筛选 |
| `-l`, `--loader <LOADER>` | 覆盖服务端的默认加载器筛选（别名 `--loaders`），可重复或逗号分隔 |
| `--release-type <CHANNEL>` | 分页前按发布渠道筛选：`release`、`beta`、`alpha` |
| `--offset <OFFSET>` | 跳过的匹配文件数，默认 `0` |
| `--limit <LIMIT>` | 返回的最大匹配文件数（按最新优先）；默认取 `sources.toml` 的 `page_limit` |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |
| `-H`, `--headers` / `-C <ISOPFNVRGLABDU>` / `--columns <COLUMNS>` / `--column <COLUMN>` | 控制输出列与 TSV 表头；显式选列时终端默认进入 `console` |

全局选项见 [总览](../../../README.md)。

### 示例

```sh
# 按服务端版本与加载器在交互式 TUI 中浏览 Sodium 发布文件
mcpm mods source files sodium -s ./my-server

# 取消服务端默认筛选以查看项目全部发布文件
mcpm mods source files 688231 --all-versions

# 显式选列输出文件 ID、文件名与依赖关系
mcpm mods source files create --console --columns id,filename,dependencies

# 输出 JSON 报告
mcpm mods source files sodium --json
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

界面区域与快捷键说明见 [`mcpm-tools mods source files`](../../../mods/source/files.md#tui)。

#### Console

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

默认输出全部 14 列（`index`、`selected`、`source`、`project`、`id`、`name`、`version`、`release`、`game_versions`、`loaders`、`filename`、`size`、`dependencies`、`url`），完整字母与列定义见 [`mcpm-tools mods source files`](../../../mods/source/files.md#tsv)：

```text
index	selected	source	project	id	name	version	release	game_versions	loaders	filename	size	dependencies	url
1	false	modrinth	AANobbMI	yaoBL9D9	Sodium 0.6.0	mc1.21.1-0.6.0-fabric	release	1.21.1	fabric	sodium-fabric-0.6.0+mc1.21.1.jar	123456	required:P7dR8mSH	https://cdn.modrinth.com/sodium.jar
```

#### JSON

结构定义（`ErrorObject` 定义见 [`mods cache`](../../../mods/cache.md#json)）：

```ts
type ServerSourceFilesOutput = {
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

- **远程标识约定**：目标参数接收的是平台 Project ID 或精确 slug，而非本地 Mod ID；需要反查本地 Mod 对应的远程 Project ID 时，先使用 [`mcpm mods source identify`](identify.md)。

---

## `mcpm mods source files <PROJECT>...`（多项目批量模式）

传入多个项目参数或通过重定向 stdin 逐行传入多个目标时，按顺序批量输出全部项目兼容当前服务端的发布文件列表（不进入 TUI，不支持 `--selected`）。

```text
mcpm mods source files [OPTIONS] <[SOURCE:]PROJECT> <[SOURCE:]PROJECT>...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<[SOURCE:]PROJECT>...` | 多个远程项目目标；重定向 stdin 每非空行追加一个目标 |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `--all-versions` | 关闭自动带入的服务端默认版本与加载器筛选 |
| `--source <SOURCE>` / `--sources <SOURCES>` | 指定来源列表，替换默认来源 |
| `-g`, `--game-version` / `-l`, `--loader` / `--release-type` | 统一应用于每个项目的兼容性与发布渠道筛选 |
| `--offset <OFFSET>` / `--limit <LIMIT>` | 独立应用于每个项目的分页偏移与上限 |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |
| `-H`, `--headers` / `-C <ISOPFNVRGLABDU>` / `--columns <COLUMNS>` / `--column <COLUMN>` | 控制输出列与 TSV 表头 |

全局选项见 [总览](../../../README.md)。

### 示例

```sh
# 通过 stdin 批量查询多个项目并输出带表头 TSV
printf '%s\n' modrinth:sodium curseforge:238222 | mcpm mods source files -s ./my-server --tsv -H

# 批量查询并输出合并 JSON
mcpm mods source files sodium lithium -s ./my-server --limit 5 --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 按项目依次输出标题与文件列表 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 合并输出 14 列 TSV |
| `json` | `--json` / `--format json` | 输出包含全部 `projects` 与 `items` 的单个 `ServerSourceFilesOutput` JSON 对象 |

### 输出格式

#### Console

按输入顺序逐项目输出文件区块，格式与单项目模式一致。

#### TSV

与单项目模式共享相同的 14 列定义（通过 `source` 与 `project` 区分所属项目）：

```text
index	selected	source	project	id	name	version	release	game_versions	loaders	filename	size	dependencies	url
1	false	modrinth	AANobbMI	yaoBL9D9	Sodium 0.6.0	mc1.21.1-0.6.0-fabric	release	1.21.1	fabric	sodium-fabric-0.6.0+mc1.21.1.jar	123456	required:P7dR8mSH	https://cdn.modrinth.com/sodium.jar
```

#### JSON

与单项目模式 [`files`](#json) 使用相同的 `ServerSourceFilesOutput` 结构：

```ts
type ServerBatchSourceFilesOutput = ServerSourceFilesOutput;
```

```json
{
  "offset": 0,
  "limit": 5,
  "projects": [
    {
      "input": "sodium",
      "source": "modrinth",
      "project_id": "AANobbMI",
      "offset": 0,
      "limit": 5,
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
      "hashes": [],
      "dependencies": []
    }
  ]
}
```

### 备注

- **部分失败与退出码**：部分项目解析失败时继续查询其余项目并输出可用结果，最终以退出码 `1` 退出；多项目模式下请求 `--tui` 返回退出码 `2`。
