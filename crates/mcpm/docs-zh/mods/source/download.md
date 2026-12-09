# 下载远程归档（`mcpm-tools mods source download`）

用于从远程平台下载一个或多个 Mod 文件到本机或 `--ssh` 远端主机，并在落盘前校验文件大小与哈希摘要。需要自动带入服务端默认值时，参见 [`mcpm mods source download`](../../server/mods/source/download.md)；直接安装到服务端 `mods/` 目录请使用 [`mcpm mods install`](../../server/mods/install.md)。

[English](../../../docs/mods/source/download.md)

---

## `mcpm-tools mods source download`

解析项目或精确版本/文件选择器，校验同名冲突与文件完整性后将 Mod 归档写入指定目录或路径。

```text
mcpm-tools mods source download [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[[SOURCE:]PROJECT[@VERSION\|@file:FILE_ID]]...` | 下载目标，支持来源前缀与内联版本或文件 ID 定位；重定向 stdin 每行追加一个目标 |
| `--source <SOURCE>` / `--sources <SOURCES>` | 指定来源列表，替换 `sources.toml` 默认来源 |
| `--mod-version <VERSION>` | 按作者声明的版本号精确匹配（仅限单目标，与 `--file-id` 及内联 `@` 互斥） |
| `--file-id <FILE_ID>` | 直接下载指定平台文件 ID（仅限单目标，与 `--mod-version` 及内联 `@` 互斥） |
| `--release-type <CHANNEL>` | 未指定文件 ID 时按发布渠道筛选：`release`、`beta`、`alpha` |
| `-g`, `--game-version <GAME_VERSION>` | 未指定文件 ID 时按 Minecraft 版本筛选 |
| `-l`, `--loader <LOADER>` | 未指定文件 ID 时按加载器筛选（别名 `--loaders`），可重复或逗号分隔 |
| `-o`, `--output <FILE>` | 写入指定文件路径（仅限单目标，与 `-O` 互斥） |
| `-O`, `--output-dir <DIR>` | 写入目标目录（与 `-o` 互斥）；省略 `-o` 与 `-O` 时默认写入当前目录 `.` |
| `-f`, `--force` | 校验通过后覆盖已存在的同名目标文件 |
| `-n`, `--dry-run` | 仅解析目标、执行版本消歧与同名冲突检查，不创建目录或写入文件 |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 下载适配 1.21.1 Fabric 的最新 Sodium 到指定目录
mcpm-tools mods source download sodium -g 1.21.1 -l fabric -O ./downloads

# 试运行预览精确版本下载与自定义输出路径
mcpm-tools mods source download sodium@mc1.21.1-0.6.0-fabric -g 1.21.1 -l fabric -o ./sodium.jar -n

# 直接按平台与文件 ID 下载
mcpm-tools mods source download curseforge:238222@file:5846710 -O ./downloads

# 通过 stdin 批量下载多个 Mod
printf '%s\n' sodium lithium | mcpm-tools mods source download -g 1.21.1 -l fabric -O ./downloads

# 输出 JSON 下载报告
mcpm-tools mods source download sodium -g 1.21.1 -l fabric -O ./downloads --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 展示逐文件下载详情与底部汇总行 |
| `json` | `--json` / `--format json` | 输出包含 `summary` 与 `items` 的单个 JSON 对象 |

### 输出格式

#### Console

终端下在 `stderr` 显示下载进度条，并在 `stdout` 输出逐文件详情与汇总：

```text
Sodium (mc1.21.1-0.6.0-fabric)
  File: sodium-fabric-0.6.0+mc1.21.1.jar
  Source: modrinth AANobbMI @file:yaoBL9D9
  Size: 120.56KiB (123456 bytes)
  Path: ./downloads/sodium-fabric-0.6.0+mc1.21.1.jar

Downloaded 1 mod file(s).
```

重定向下文件大小以精确字节数 `<N> bytes` 输出；传入 `-n` / `--dry-run` 时标题附带 `[dry-run]` 标记且汇总显示 `Dry run: would download ...`。

#### JSON

结构定义（`ErrorObject` 定义见 [`mods cache`](../cache.md#json)）：

```ts
type SourceDownloadOutput = {
  destination: string;
  dry_run: boolean;
  summary: {
    total: number;
    succeeded: number;
    failed: number;
    ambiguous: number;
  };
  items: {
    index: number;
    input: string;
    status: "completed" | "failed" | "ambiguous";
    source: string | null;
    project_id: string | null;
    project_name: string | null;
    file_id: string | null;
    name: string | null;
    version: string | null;
    filename: string | null;
    size: number | null;
    path: string | null;
    dry_run: boolean;
    error: ErrorObject | null;
    candidates:
      | {
          file_id: string;
          name: string;
          filename: string;
          release_type: "release" | "beta" | "alpha" | "unknown";
          game_versions: string[];
          loaders: string[];
          size: number;
          exact_target: string;
        }[]
      | null;
  }[];
  notices: {
    required_dependencies: {
      source: string;
      project_id: string;
      required_by: string[];
    }[];
    duplicate_modids: {
      loader: string;
      modid: string;
      installed_filename: string;
      existing_filenames: string[];
    }[];
  } | null;
};
```

示例：

```json
{
  "destination": "./downloads",
  "dry_run": false,
  "summary": {
    "total": 1,
    "succeeded": 1,
    "failed": 0,
    "ambiguous": 0
  },
  "items": [
    {
      "index": 1,
      "input": "sodium",
      "status": "completed",
      "source": "modrinth",
      "project_id": "AANobbMI",
      "project_name": "Sodium",
      "file_id": "yaoBL9D9",
      "name": "Sodium 0.6.0",
      "version": "mc1.21.1-0.6.0-fabric",
      "filename": "sodium-fabric-0.6.0+mc1.21.1.jar",
      "size": 123456,
      "path": "./downloads/sodium-fabric-0.6.0+mc1.21.1.jar",
      "dry_run": false,
      "error": null,
      "candidates": null
    }
  ],
  "notices": null
}
```

### 备注

- **目标选择器**：省略 `@` 选择器时下载最新的兼容发布文件；`@<version>`（或 `--mod-version`）按精确版本号匹配；`@file:<file_id>`（或 `--file-id`）直接定位具体文件。
- **版本歧义处理**：精确版本号命中多个候选文件时，在交互终端下提示手动选择；非交互终端与 JSON 模式下记为 `ambiguous`，并在候选项中给出可直接使用的 `exact_target`（`<source>:<project_id>@file:<file_id>`）。
- **校验与覆盖**：正式下载在落盘前校验文件大小与 SHA-1 / SHA-256 / SHA-512 摘要；未传 `-f` 时目标文件已存在则报错。存在失败或歧义项时返回退出码 `1`；`notices` 在 `source download` 中始终为 `null`（仅 `mcpm mods install` 填充装后提示）。
