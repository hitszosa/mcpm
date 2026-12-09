# 安装服务端 Mod（`mcpm mods install`）

用于从远程平台直接下载兼容 Mod 并安装到已登记服务端的 `mods/` 目录，自动使用服务端声明的加载器与 Minecraft 版本，并在安装后提示缺失的前置项目与重复顶层 Mod ID。若只需下载到任意目录而不写入 `mods/`，参见 [`mcpm mods source download`](source/download.md)。

[English](../../../docs/server/mods/install.md)

---

## `mcpm mods install`

解析远程项目或精确版本/文件选择器，校验文件大小与哈希后安装到服务端 `mods/` 目录，始终按服务端声明的加载器筛选。

```text
mcpm mods install [OPTIONS] [[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[[SOURCE:]PROJECT[@VERSION\|@file:FILE_ID]]...` | 安装目标（平台 Project ID 或精确 slug），支持来源前缀与 `@<version>` / `@file:<file_id>` 选择器；重定向 stdin 每行追加一项 |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `-g`, `--game-version <VERSION>` | 覆盖服务端的默认 Minecraft 版本筛选（未指定文件 ID 时生效） |
| `--all-versions` | 取消自动带入的服务端 Minecraft 版本筛选，仍按服务端声明的加载器筛选 |
| `--name <FILENAME>` | 指定保存到 `mods/` 内的自定义文件名（仅限单目标） |
| `--source <SOURCE>` / `--sources <SOURCES>` | 指定来源列表，替换 `sources.toml` 默认来源 |
| `--mod-version <VERSION>` | 按作者声明的版本号精确匹配（仅限单目标，与 `--file-id` 及内联 `@` 互斥） |
| `--file-id <FILE_ID>` | 直接安装指定平台文件 ID（仅限单目标，与 `--mod-version` 及内联 `@` 互斥） |
| `--release-type <CHANNEL>` | 未指定文件 ID 时按发布渠道筛选：`release`、`beta`、`alpha` |
| `-f`, `--force` | 校验通过后覆盖 `mods/` 中已存在的同名文件 |
| `-n`, `--dry-run` | 仅解析目标、执行版本消歧与同名冲突检查，不创建目录或写入文件 |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 一次安装多个适配当前服务端的最新 Mod
mcpm mods install sodium lithium -s ./my-server

# 试运行预览精确版本与自定义文件名
mcpm mods install sodium@mc1.21.1-0.6.0-fabric --name sodium.jar -n

# 指定来源安装并覆盖同名文件
mcpm mods install curseforge:238222 -s ./my-server -f

# 通过 stdin 批量安装
printf '%s\n' sodium lithium | mcpm mods install -s ./my-server

# 输出包含装后提示的 JSON 报告
mcpm mods install sodium -s ./my-server --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 展示逐文件安装详情、底部汇总行，以及 `stderr` 装后依赖与重复 ID 提示 |
| `json` | `--json` / `--format json` | 输出包含 `summary`、`items` 与 `notices` 的单个 JSON 对象 |

### 输出格式

#### Console

```text
Sodium (mc1.21.1-0.6.0-fabric)
  File: sodium-fabric-0.6.0+mc1.21.1.jar
  Source: modrinth AANobbMI @file:yaoBL9D9
  Size: 120.56KiB (123456 bytes)
  Path: /srv/my-server/mods/sodium-fabric-0.6.0+mc1.21.1.jar

Installed 1 mod file(s).
```

若所装文件声明了未包含在本批次中的必选前置项目，或 `mods/` 中另有不同文件名的启用态 `.jar` 声明了相同的顶层 `(loader, modid)`，会在 `stderr` 输出提示：

```text
Notice: upstream required dependencies were not requested in this batch:
  - modrinth:P7dR8mSH (required by Sodium)

Warning: duplicate enabled top-level mod IDs detected in `mods/`:
  - fabric:sodium in sodium-fabric-0.6.0+mc1.21.1.jar also declared by sodium-fabric-0.5.11.jar
```

#### JSON

结构定义（`ErrorObject` 定义见 [`mods cache`](../../mods/cache.md#json)）：

```ts
type ServerModsInstallOutput = {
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
  };
};
```

示例：

```json
{
  "destination": "/srv/my-server/mods",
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
      "path": "/srv/my-server/mods/sodium-fabric-0.6.0+mc1.21.1.jar",
      "dry_run": false,
      "error": null,
      "candidates": null
    }
  ],
  "notices": {
    "required_dependencies": [
      {
        "source": "modrinth",
        "project_id": "P7dR8mSH",
        "required_by": ["Sodium"]
      }
    ],
    "duplicate_modids": []
  }
}
```

### 备注

- **装后提示与旧版本保留**：装后前置依赖提示与重复顶层 Mod ID 警告不改变退出码；`install` 保留 `mods/` 中的旧版本文件，如需清理旧版可使用 [`mcpm mods remove`](lifecycle.md#mcpm-mods-remove)。
- **版本歧义与失败**：精确版本号匹配多个候选时，交互终端提示手动选择；非交互环境与 JSON 模式将候选及可直接使用的 `exact_target` 记入 `ambiguous` 并以退出码 `1` 退出。
