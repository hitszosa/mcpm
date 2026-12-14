# 服务端内容识别（`mcpm mods source identify`）

用于根据已登记服务端 `mods/` 目录中选中归档的内容摘要，在远程平台并发识别其对应的项目与发布文件。针对任意字面路径识别时，参见 [`mcpm-tools mods source identify`](../../../mods/source/identify.md)。

[English](../../../../docs/server/mods/source/identify.md)

---

## `mcpm mods source identify`

按文件名、Mod ID、显示名称或 `-a` / `--all` 选中服务端 `mods/` 中的 Mod 归档，按文件内容哈希在已选远程来源并发查询匹配项。

```text
mcpm mods source identify [OPTIONS] [ITEM]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `[ITEM]...` | 自动匹配项，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项 |
| `--file <PATH>` / `--modid <ID>` / `--name <NAME>` | 分别按相对 `mods/` 路径（接受 `mods/` 前缀）、精确 Mod ID 或精确显示名称选择，可重复指定 |
| `-a`, `--all` | 选中服务端 `mods/` 目录下全部 `.jar` 与 `.jar.disabled` 文件，与显式查询互斥 |
| `--input <KIND>` | 控制重定向 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |
| `--source <SOURCE>` / `--sources <SOURCES>` | 指定来源列表，替换默认来源 |
| `-f`, `--force` | 跳过只读识别缓存命中，向全部已选来源重新发起远程查询 |
| `-p`, `--parallelism <COUNT>` | 最大并发文件识别数（默认 `10`）；输出保持选中顺序 |
| `--no-cache` | 禁用本次识别的缓存查询 |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `-C <IPOJFABRSQCG>` / `--columns <COLUMNS>` / `--column <COLUMN>` | 选择输出列（默认前 9 列，可选 `query_status`、`cache_coverage`、`origin`） |

全局选项见 [总览](../../../README.md)。

### 示例

```sh
# 识别服务端 mods/ 目录中的全部归档
mcpm mods source identify -s ./my-server -a

# 强制向 Modrinth 与 CurseForge 重查指定文件
mcpm mods source identify create.jar --sources modrinth,curseforge -f

# 按 Mod ID 选择并仅输出关键列
mcpm mods source identify --modid create --source modrinth --columns path,source,project,id,status

# 通过 stdin 按 Mod ID 批量识别并输出带表头 TSV
printf '%s\n' create | mcpm mods source identify --input modid --tsv -H

# 输出 JSON 识别报告
mcpm mods source identify -a --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 按选定列逐来源分组输出 `Label: value` 字段块 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 每（文件, 来源）一行，默认 9 列（共 12 列可选） |
| `json` | `--json` / `--format json` | 输出包含 `summary`、`diagnostics` 与嵌套 `items` 的单个 JSON 对象 |

### 输出格式

#### Console

```text
Index: 1
Path: mods/create.jar
Source: modrinth
Project ID: LNytGWDc
File ID: abc123
Filename: create-1.20.1.jar
Size: 12345678 bytes
Role: primary
Status: matched
```

#### TSV

共 12 列，默认输出前 9 列（`index`、`path`、`source`、`project`、`id`、`filename`、`size`、`role`、`status`），可选 `query_status`、`cache_coverage`、`origin`；完整列定义见 [`mcpm-tools mods source identify`](../../../mods/source/identify.md#tsv)：

```text
index	path	source	project	id	filename	size	role	status
1	mods/create.jar	modrinth	LNytGWDc	abc123	create-1.20.1.jar	12345678	primary	matched
```

#### JSON

结构定义（`ErrorObject` 定义见 [`mods cache`](../../../mods/cache.md#json)）：

```ts
type ServerSourceIdentifyOutput = {
  summary: {
    total: number;
    success: number;
    partial_failed: number;
    failed: number;
    preparation_failed: number;
    selection_failed: number;
  };
  diagnostics: ErrorObject[];
  items: {
    index: number;
    path: string;
    query_status: "success" | "partial_failed" | "failed" | null;
    cache_coverage: "all" | "partial" | "none" | null;
    error: ErrorObject | null;
    sources: {
      source: string;
      status: "matched" | "unmatched" | "failed" | "skipped";
      origin: "cache" | "query" | null;
      project_id: string | null;
      file_id: string | null;
      filename: string | null;
      size: number | null;
      role: "primary" | "additional" | null;
      hashes:
        | {
            algorithm: "sha1" | "sha256" | "sha512" | "md5";
            value: string;
          }[]
        | null;
      error: ErrorObject | null;
    }[];
  }[];
};
```

示例：

```json
{
  "summary": {
    "total": 1,
    "success": 1,
    "partial_failed": 0,
    "failed": 0,
    "preparation_failed": 0,
    "selection_failed": 0
  },
  "diagnostics": [],
  "items": [
    {
      "index": 1,
      "path": "mods/create.jar",
      "query_status": "success",
      "cache_coverage": "none",
      "error": null,
      "sources": [
        {
          "source": "modrinth",
          "status": "matched",
          "origin": "query",
          "project_id": "LNytGWDc",
          "file_id": "abc123",
          "filename": "create-1.20.1.jar",
          "size": 12345678,
          "role": "primary",
          "hashes": [
            {
              "algorithm": "sha1",
              "value": "a9993e364706816aba3e25717850c26c9cd0d89d"
            }
          ],
          "error": null
        }
      ]
    }
  ]
}
```

### 备注

- **内容匹配与去重**：匹配依据文件内容哈希，不限制服务端 Minecraft 版本或加载器兼容性；命中嵌套 Mod 声明时识别其外层归档，重复选中的同一文件仅识别一次。默认以只读方式复用服务端运行环境的 Mod 缓存。
- **部分失败处理**：存在选择、文件准备或来源查询失败时继续处理其余目标并输出可用结果，最终以退出码 `1` 退出。
