# 服务端下载远程归档（`mcpm mods source download`）

用于以已登记服务端的 Minecraft 版本与加载器作为默认兼容性条件，将远程 Mod 文件下载到指定的目录或文件路径（不写入服务端的 `mods/` 目录）。如需直接安装到服务端 `mods/` 目录，请使用 [`mcpm mods install`](../install.md)；独立版本见 [`mcpm-tools mods source download`](../../../mods/source/download.md)。

[English](../../../../docs/server/mods/source/download.md)

---

## `mcpm mods source download`

自动带入服务端的 Minecraft 版本与加载器，下载经大小与哈希校验的 Mod 文件到 `-o` 指定路径或 `-O` 指定目录。

```text
mcpm mods source download [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[[SOURCE:]PROJECT[@VERSION\|@file:FILE_ID]]...` | 下载目标（平台 Project ID 或精确 slug），支持来源前缀与 `@<version>` / `@file:<file_id>` 选择器；重定向 stdin 每行追加一项 |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `--all-versions` | 关闭自动带入的服务端 Minecraft 版本与加载器默认筛选；不清除显式 `-g` 或 `-l` |
| `--source <SOURCE>` / `--sources <SOURCES>` | 指定来源列表，替换默认来源 |
| `--mod-version <VERSION>` | 按作者声明的版本号精确匹配（仅限单目标，与 `--file-id` 及内联 `@` 互斥） |
| `--file-id <FILE_ID>` | 直接下载指定平台文件 ID（仅限单目标，与 `--mod-version` 及内联 `@` 互斥） |
| `--release-type <CHANNEL>` | 未指定文件 ID 时按发布渠道筛选：`release`、`beta`、`alpha` |
| `-g`, `--game-version <GAME_VERSION>` | 覆盖服务端的默认 Minecraft 版本筛选 |
| `-l`, `--loader <LOADER>` | 覆盖服务端的默认加载器筛选（别名 `--loaders`），可重复或逗号分隔 |
| `-o`, `--output <FILE>` | 写入指定文件路径（仅限单目标，与 `-O` 互斥） |
| `-O`, `--output-dir <DIR>` | 写入目标目录（与 `-o` 互斥）；省略 `-o` 与 `-O` 时默认写入当前目录 `.` |
| `-f`, `--force` | 校验通过后覆盖已存在的同名目标文件 |
| `-n`, `--dry-run` | 仅解析目标、执行版本消歧与同名冲突检查，不创建目录或写入文件 |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |

全局选项见 [总览](../../../README.md)。

### 示例

```sh
# 按服务端兼容性下载最新 Sodium 到指定目录
mcpm mods source download sodium -s ./my-server -O ./downloads

# 下载精确版本到指定文件路径
mcpm mods source download sodium@mc1.21.1-0.6.0-fabric -o ./sodium.jar

# 直接下载指定平台文件 ID 并允许覆盖
mcpm mods source download curseforge:238222@file:5846710 -O ./downloads -f

# 输出 JSON 下载报告
mcpm mods source download sodium -O ./downloads --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 展示逐文件下载详情与底部汇总行 |
| `json` | `--json` / `--format json` | 输出包含 `summary` 与 `items` 的单个 JSON 对象 |

### 输出格式

#### Console

```text
Sodium (mc1.21.1-0.6.0-fabric)
  File: sodium-fabric-0.6.0+mc1.21.1.jar
  Source: modrinth AANobbMI @file:yaoBL9D9
  Size: 120.56KiB (123456 bytes)
  Path: ./downloads/sodium-fabric-0.6.0+mc1.21.1.jar

Downloaded 1 mod file(s).
```

#### JSON

结构定义（`ErrorObject` 定义见 [`mods cache`](../../../mods/cache.md#json)）：

```ts
type ServerSourceDownloadOutput = {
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
  notices: null;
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

- **与 `mods install` 的区别**：`source download` 将文件保存到 `-o` / `-O` 指定位置（默认 `.`），且 JSON 中 `notices` 为 `null`；如需直接写入服务端 `mods/` 并获得装后前置依赖与重复 ID 提示，使用 [`mcpm mods install`](../install.md)。
- **版本歧义与失败**：精确版本命中多个候选时，交互终端提示选择；非交互环境与 JSON 模式将候选记入 `ambiguous` 并以退出码 `1` 退出。
