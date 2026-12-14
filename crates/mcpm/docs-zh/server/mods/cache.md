# 服务端 Mod 缓存（`mcpm mods cache`）

用于按已登记服务端声明的加载器显式导入 `mods/` 中的 Mod 归档，并生成或刷新加载器元数据（`meta`）及远程来源识别缓存（`ident`）。独立目录版本参见 [`mcpm-tools mods cache`](../../mods/cache.md)。

[English](../../../docs/server/mods/cache.md)

---

## `mcpm mods cache`

按内容 BLAKE3 去重导入服务端中选中的外层 Mod 归档，并计算或刷新所选类别的元数据缓存。

```text
mcpm mods cache [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项 |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | 分别按相对 `mods/` 路径（接受 `mods/` 前缀）、精确 Mod ID 或精确显示名称匹配，可重复指定 |
| `-a`, `--all` | 选中服务端 `mods/` 中的全部 `.jar` 与 `.jar.disabled` 文件，与显式查询互斥 |
| `--input <TYPE>` | 控制 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |
| `--mode <MODE>` | 新增对象的导入方式：`copy`（默认）、`hard-link` 或 `prefer-hard-link` |
| `--metas <METAS>` / `--meta <META>` | 选择计算的元数据类别：`meta`、`ident`（默认两类全选，显式指定覆盖默认值） |
| `--no-metas` | 仅导入归档内容，不计算任何元数据；与 `--metas`、`--meta` 互斥 |
| `--sources <SOURCES>` / `--source <SOURCE>` | 选择 `ident` 阶段查询的远程来源（如 `modrinth`、`curseforge`、`curseforge@KEY`） |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |
| `-f`, `--force` | 强制重新计算所选类别，即使已有有效缓存结果 |
| `-p`, `--parallelism <COUNT>` | 并发扫描、导入与识别的最大文件数，默认 `10` |
| `--details` | 在 **Console** 模式下展示逐文件详情（**JSON** 始终包含逐文件记录） |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 缓存服务端全部 Mod 的归档、加载器元数据与来源识别结果
mcpm mods cache -s ./server -a -p 4

# 仅计算指定 Mod 的加载器元数据并展示逐文件详情
mcpm mods cache -s ./server --modid create --metas meta --details

# 输出 JSON 报告
mcpm mods cache -s ./server -a --json

# 强制刷新远端服务端的 Mod 缓存
mcpm --ssh 'ssh user@host' mods cache -s /srv/minecraft -a -f
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 输出阶段完成提示与汇总行，传 `--details` 附加逐文件记录 |
| `json` | `--json` / `--format json` | 输出包含 `files`、`selection_errors` 与 `summary` 的单个 JSON 对象 |

### 输出格式

#### Console

```text
File: mods/sodium.jar
  BLAKE3: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
  Object: added
  Method: copy
  Overall result: success
  Identification result: success
  Metadata: available
  Identification (modrinth): matched

1 files · 1 objects added · 0 objects reused · 0 files failed · 0 files partially failed · 0 selection failures
```

#### JSON

结构定义（`CacheFileRecord`、`FileMatch` 与 `ErrorObject` 完整定义见 [`mcpm-tools mods cache`](../../mods/cache.md#json)）：

```ts
type ServerModsCacheOutput = {
  files: CacheFileRecord[];
  selection_errors: ErrorObject[];
  summary: {
    files: number;
    failed_files: number;
    partial_failed_files: number;
    selection_failures: number;
    objects_added: number;
    objects_reused: number;
  };
};
```

示例：

```json
{
  "files": [
    {
      "path": "mods/sodium.jar",
      "id": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "published": true,
      "method": "copy",
      "status": "available",
      "reason": null,
      "data_path": "/home/user/.mcpm/cache/mods/objects/01/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "digest_path": "/home/user/.mcpm/cache/mods/meta/01/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "metadata_requested": true,
      "overall_status": "success",
      "query_status": null,
      "cache_coverage": null,
      "identification": null,
      "failed_stage": null,
      "error": null,
      "identification_error": null,
      "publication_errors": []
    }
  ],
  "selection_errors": [],
  "summary": {
    "files": 1,
    "failed_files": 0,
    "partial_failed_files": 0,
    "selection_failures": 0,
    "objects_added": 1,
    "objects_reused": 0
  }
}
```

### 备注

- **服务端作用域与加载器**：仅针对服务端声明的加载器计算元数据，并始终导入完整外层归档（按内容 BLAKE3 去重）。使用 `--ssh` 或已登记的 Remote 工作区时，文件读取、缓存写入、来源请求与 API Key 均在目标主机执行。
- **部分失败处理**：存在文件失败、部分失败或选择失败时继续处理其余文件并保留已完成写入，最终以退出码 `1` 退出。
