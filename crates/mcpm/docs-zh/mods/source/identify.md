# 按内容识别 Mod（`mcpm-tools mods source identify`）

用于根据本机或 `--ssh` 远端主机上文件的内容摘要，在已配置的远程平台并发查询其对应的项目与发布文件。若要按已登记服务端的 Mod 名称或 Mod ID 选择文件识别，参见 [`mcpm mods source identify`](../../server/mods/source/identify.md)。

[English](../../../docs/mods/source/identify.md)

---

## `mcpm-tools mods source identify`

按文件内容的哈希摘要识别本地或远端 Mod 归档，默认以只读方式复用 Mod 缓存中的有效识别记录。

```text
mcpm-tools mods source identify [OPTIONS] [PATH]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]...` | 待识别的字面文件路径（启用 `--ssh` 时为远端路径）；重定向 stdin 每行追加一个路径 |
| `--source <SOURCE>` / `--sources <SOURCES>` | 指定来源列表，替换 `sources.toml` 默认来源 |
| `-f`, `--force` | 跳过只读识别缓存命中，向全部已选来源重新发起远程查询 |
| `-p`, `--parallelism <COUNT>` | 最大并发文件识别数（正整数，默认 `10`）；输出保持输入顺序 |
| `--cache-dir <PATH>` | 指定执行主机上已初始化的 Mod 缓存目录，与 `--no-cache` 互斥 |
| `--no-cache` | 禁用本次识别的缓存查询，与 `--cache-dir` 互斥 |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 覆盖执行主机的镜像路由顺序与超时 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `-C <IPOJFABRSQCG>` | 按字母选列：默认 `IPOJFABRS`（前 9 列），可选 `Q`=query_status、`C`=cache_coverage、`G`=origin |
| `--columns <COLUMNS>` / `--column <COLUMN>` | 选择输出列（支持 `query-status` 与 `cache-coverage` 别名），与 `-C` 合并 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 识别单个 Mod 文件
mcpm-tools mods source identify ./mods/create.jar

# 并发查询多个来源与多个文件
mcpm-tools mods source identify --sources modrinth,curseforge -p 4 ./mods/a.jar ./mods/b.jar

# 使用指定 API Key 强制重查
mcpm-tools mods source identify --source 'curseforge@KEY' -f ./mods/create.jar

# 通过 stdin 批量识别并输出含可选诊断列的 TSV
printf '%s\n' ./mods/a.jar ./mods/b.jar | mcpm-tools mods source identify --tsv -H --columns path,source,project,id,status,query_status,cache_coverage,origin

# 输出 JSON 识别报告
mcpm-tools mods source identify --json ./mods/create.jar
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 按选定列逐来源分组输出 `Label: value` 字段块 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 每（文件, 来源）输出一行，默认 9 列（共 12 列可选） |
| `json` | `--json` / `--format json` | 输出包含 `summary`、`diagnostics` 与嵌套 `items` 的单个 JSON 对象 |

### 输出格式

#### Console

```text
Index: 1
Path: ./mods/create.jar
Source: modrinth
Project ID: LNytGWDc
File ID: abc123
Filename: create-1.20.1.jar
Size: 12345678 bytes
Role: primary
Status: matched
```

多列模式下未命中来源自动省略空的详情字段。

#### TSV

共 12 列，默认输出前 9 列（`index`、`path`、`source`、`project`、`id`、`filename`、`size`、`role`、`status`），可选 `query_status`、`cache_coverage`、`origin`：

```text
index	path	source	project	id	filename	size	role	status
1	./mods/create.jar	modrinth	LNytGWDc	abc123	create-1.20.1.jar	12345678	primary	matched
```

| 字母 | 列名 | 默认包含 | 说明 |
| --- | --- | --- | --- |
| `I` | `index` | 是 | 1 起始输入序号 |
| `P` | `path` | 是 | 输入文件路径 |
| `O` | `source` | 是 | 来源 ID |
| `J` | `project` | 是 | 匹配的平台 Project ID；未命中为空串 |
| `F` | `id` | 是 | 匹配的平台 File ID；未命中为空串 |
| `A` | `filename` | 是 | 远端发布文件名；未命中为空串 |
| `B` | `size` | 是 | 远端文件字节数；未命中为空串 |
| `R` | `role` | 是 | 发布角色：`primary` / `additional`；未命中为空串 |
| `S` | `status` | 是 | 识别状态：`matched` / `unmatched` / `failed` / `skipped` |
| `Q` | `query_status` | 否 | 文件级查询状态：`success` / `partial_failed` / `failed` |
| `C` | `cache_coverage` | 否 | 缓存覆盖度：`all` / `partial` / `none` |
| `G` | `origin` | 否 | 该来源结果来源：`cache` / `query`；跳过为空串 |

#### JSON

结构定义（`ErrorObject` 定义见 [`mods cache`](../cache.md#json)）：

```ts
type SourceIdentifyOutput = {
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
      "path": "./mods/create.jar",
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

- **多来源并发与缓存复用**：每个文件并发查询全部已选来源并按输入与来源顺序输出。默认只读查询执行主机 `~/.mcpm/cache/mods`（或 `--cache-dir`），命中有效记录时跳过远程请求；未命中记录不写回缓存。
- **部分失败处理**：未命中标记为 `unmatched` 且属于正常完成；单个文件不可读或某来源请求失败时继续处理其余目标并输出可用结果，最终以退出码 `1` 退出。
