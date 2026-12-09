# Mod 缓存（`mcpm-tools mods cache`）

用于显式将选中的 Mod 归档导入内容缓存，并按需计算与持久化加载器元数据（`meta`）及远程来源识别结果（`ident`）。针对已登记服务端的缓存命令见 [`mcpm mods cache`](../server/mods/cache.md)。

[English](../../docs/mods/cache.md)

---

## `mcpm-tools mods cache`

按内容 BLAKE3 哈希去重导入外层 Mod 归档，并生成或刷新加载器元数据与远程来源识别缓存，以加速后续查询与备份。

```text
mcpm-tools mods cache [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项 |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | 分别按文件路径、精确 Mod ID 或精确显示名称匹配，可重复指定 |
| `-a`, `--all` | 选中目标目录中的全部 `.jar` 与 `.jar.disabled` 文件，与显式查询互斥 |
| `--input <TYPE>` | 控制 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |
| `-d`, `--directory <PATH>` | 相对文件名、`modid` / `name` 查找及 `-a` 的源目录，默认 `.` |
| `--cache-dir <PATH>` | 指定已初始化的目标缓存目录；省略时使用 `~/.mcpm/cache/mods`（不存在或为空时自动初始化） |
| `--mode <MODE>` | 新增对象的导入方式：`copy`（默认，复制）、`hard-link`（要求硬链接）、`prefer-hard-link`（优先硬链接，不支持时回退复制） |
| `--metas <METAS>` / `--meta <META>` | 选择计算的元数据类别：`meta`（加载器元数据）、`ident`（远程来源匹配）；默认两类全选，显式指定覆盖默认值 |
| `--no-metas` | 仅导入归档内容，不计算任何元数据；与 `--metas`、`--meta` 互斥 |
| `--sources <SOURCES>` / `--source <SOURCE>` | 选择 `ident` 阶段查询的远程来源（如 `modrinth`、`curseforge`、`curseforge@KEY`） |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制 `meta` 阶段识别的加载器（`forge`、`neoforge`、`fabric`） |
| `-f`, `--force` | 强制重新计算所选类别，即使已有有效缓存结果 |
| `-p`, `--parallelism <COUNT>` | 并发扫描、导入与识别的最大文件数，默认 `10` |
| `--details` | 在 **Console** 模式下输出逐文件详情（**JSON** 始终包含完整逐文件记录） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 缓存整个目录的归档内容、加载器元数据与远程来源识别结果
mcpm-tools mods cache -d ./mods -a -p 4

# 仅计算加载器元数据并展示逐文件详情
mcpm-tools mods cache -d ./mods -a --metas meta --details

# 强制刷新指定文件的 Modrinth 来源识别并输出 JSON
mcpm-tools mods cache ./mods/sodium.jar --meta ident --source modrinth -f --json

# 仅导入归档内容，跳过元数据与网络识别
mcpm-tools mods cache -d ./mods -a --no-metas

# 通过 SSH 在远端主机上缓存 Mod
mcpm-tools --ssh 'ssh user@host' mods cache -d /srv/mods -a --details
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 输出各阶段完成提示与汇总行，传 `--details` 附加逐文件记录 |
| `json` | `--json` / `--format json` | 输出包含 `files`、`selection_errors` 与 `summary` 的单个 JSON 对象 |

### 输出格式

#### Console

终端下在各阶段结束时输出阶段完成提示与汇总行（带 `--details` 时附带逐文件块）：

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

重定向下汇总行以逗号分隔展示：

```text
Summary: 1 files, 1 objects added, 0 objects reused, 0 failed, 0 partial_failed, 0 selection_failures
```

#### JSON

结构定义：

```ts
type ModsCacheOutput = {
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

type CacheFileRecord = {
  path: string;
  id: string | null;
  published: boolean | null;
  method: "copy" | "hard_link" | null;
  status: "available" | "not_found" | "unavailable" | null;
  reason: string | null;
  data_path: string | null;
  digest_path: string | null;
  metadata_requested: boolean;
  overall_status: "success" | "partial_failed" | "failed";
  query_status: "success" | "partial_failed" | "failed" | null;
  cache_coverage: "all" | "partial" | "none" | null;
  identification: {
    sources: {
      source: string;
      cache_id: string | null;
      resolution: {
        kind: "cached" | "queried" | "failed" | "skipped";
        file: FileMatch | null;
        error: ErrorObject | null;
      };
    }[];
  } | null;
  failed_stage: "import" | "metadata" | "ident" | null;
  error: ErrorObject | null;
  identification_error: ErrorObject | null;
  publication_errors: {
    source: string | null;
    error: ErrorObject;
  }[];
};

type FileMatch = {
  source: string;
  project_id: string;
  file_id: string;
  filename: string;
  size: number;
  role: "primary" | "additional";
  hashes: {
    algorithm: "sha1" | "sha256" | "sha512" | "md5";
    value: string;
  }[];
};

type ErrorObject = {
  remote: boolean;
  message: string;
  causes: string[];
  branches: ErrorBranch[];
  tips: string[];
};

type ErrorBranch = {
  message: string;
  causes: string[];
  branches: ErrorBranch[];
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
      "query_status": "success",
      "cache_coverage": "none",
      "identification": {
        "sources": [
          {
            "source": "modrinth",
            "cache_id": "modrinth",
            "resolution": {
              "kind": "queried",
              "file": {
                "source": "modrinth",
                "project_id": "AANobbMI",
                "file_id": "yaoBL9D9",
                "filename": "sodium-fabric-0.6.0+mc1.21.1.jar",
                "size": 524288,
                "role": "primary",
                "hashes": [
                  {
                    "algorithm": "sha1",
                    "value": "a9993e364706816aba3e25717850c26c9cd0d89d"
                  }
                ]
              },
              "error": null
            }
          }
        ]
      },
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

- **整包去重与硬链接**：即使按嵌套 Mod 的 ID 或名称命中，也会导入完整外层 JAR。缓存按内容 BLAKE3 去重，已有对象直接复用；使用 `hard-link` 或 `prefer-hard-link` 导入新对象时，缓存启用写保护并与源文件共享，后续替换源文件时应改用新文件名而非原地覆盖。
- **独立复用与刷新**：`meta` 与 `ident` 分别独立存储与复用。所有请求项均命中有效缓存且未传 `-f` 时无需发起网络请求；远程来源仅持久化校验通过的匹配，未匹配属于正常完成且不写入缓存。
- **部分失败处理**：存在文件失败、部分失败或选择失败时继续处理其余文件，保留已完成写入并以退出码 `1` 退出；Console 模式将错误输出至 `stderr`，JSON 模式将全部错误记录在 `stdout` 对象中。如需表格查询缓存库内容，请使用 `mcpm-tools cache list --tsv`。
