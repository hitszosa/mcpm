# Mod 文件备份（`mcpm-tools mods backup`）

用于创建、应用、校验、计算摘要、比较和删除完整目录的只读文件备份。备份递归收录全部普通文件（含 `.jar.disabled` 与非 JAR 文件），省略空目录，所有路径均在执行主机（本机或 `--ssh` 远端主机）上解析。

```text
mcpm-tools mods backup <create|apply|verify|checksum|verify-with|delete> [OPTIONS] ...
```

[English](../../docs/mods/backup.md)

---

## `mcpm-tools mods backup create`

创建经过完整内容校验的只读目录备份，生成清单 `manifest.mcbackup` 与可选 `data/` 目录。

```text
mcpm-tools mods backup create [OPTIONS] <SOURCE> <BACKUP>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<SOURCE>` | 待备份的源目录（必须存在） |
| `<BACKUP>` | 目标备份目录（须不存在或为空，且其父目录必须存在） |
| `--mode <MODE>` | 从缓存导出至备份的方式：`hard-link`（默认）、`copy` 或 `prefer-hard-link`；与 `--cache-only` 互斥 |
| `--cache-only` | 仅发布 `manifest.mcbackup`，不导出 `data/`；恢复时依赖缓存内容 |
| `--cache-dir <PATH>` | 指定已初始化的内容缓存目录，默认 `~/.mcpm/cache/mods` |
| `-p`, `--parallelism <COUNT>` | 每阶段并发处理的最大文件数，默认 `10` |
| `--details` | 在 **Console** 模式下显示逐文件路径、BLAKE3、大小与传输方式（**JSON** 始终包含 `files`） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 创建默认硬链接备份
mcpm-tools mods backup create ./mods ./backups/before-update

# 创建独立复制备份并限制并发数
mcpm-tools mods backup create ./mods ./backups/portable --mode copy -p 4

# 仅创建清单备份并输出 JSON
mcpm-tools mods backup create ./mods ./backups/manifest-only --cache-only --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 输出创建摘要、校验和与可选逐文件详情 |
| `json` | `--json` / `--format json` | 输出包含统计字段与 `files` 数组的 JSON 对象 |

### 输出格式

#### Console

```text
The backup was created successfully.
  Destination: ./backups/before-update
  Files: 1
  Size: 120.69KiB (123584 bytes)
  Actual Size: 128B (128 bytes) (120.56KiB cached)
  Copied: 0
  Hard linked: 1
  Checksum: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
```

传入 `--details` 时追加逐文件块（`File`、`BLAKE3`、`Size`、`Actual Size`、`Method`）。

#### JSON

结构定义：

```ts
type BackupCreateOutput = {
  operation: "create";
  storage: "full" | "cache_only";
  destination: string;
  cache_dir: string | null;
  checksum: string;
  file_count: number;
  manifest_size: number;
  size: number;
  actual_size: number;
  shared_size: number;
  copied: number;
  hard_linked: number;
  files: BackupFile[];
};

type BackupFile = {
  path: string;
  blake3: string;
  size: number;
  method: "copy" | "hard_link" | "cache_only";
  source: "backup" | "cache" | null;
};
```

示例：

```json
{
  "operation": "create",
  "storage": "full",
  "destination": "./backups/before-update",
  "cache_dir": null,
  "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "file_count": 1,
  "manifest_size": 128,
  "size": 123584,
  "actual_size": 128,
  "shared_size": 123456,
  "copied": 0,
  "hard_linked": 1,
  "files": [
    {
      "path": "sodium.jar",
      "blake3": "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
      "size": 123456,
      "method": "hard_link",
      "source": "cache"
    }
  ]
}
```

### 备注

- **源文件权限保护**：源文件先以复制方式导入缓存并通过校验，独立源文件权限保持不变。源目录、备份目录与缓存目录需互不重叠；符号链接与特殊文件不予收录。
- **仅清单备份（`--cache-only`）**：创建时仍会完整校验所引用的缓存内容；Console 模式向 `stderr` 输出缓存依赖提示，JSON 模式通过 `"storage": "cache_only"` 与 `cache_dir` 表达。

---

## `mcpm-tools mods backup apply`

校验备份并将文件恢复到目标目录；当备份缺少部分或全部 `data/` 文件时，按清单 BLAKE3 从指定缓存自动回退补足。

```text
mcpm-tools mods backup apply [OPTIONS] <BACKUP> <TARGET>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<BACKUP>` | 包含 `manifest.mcbackup` 的备份目录 |
| `<TARGET>` | 恢复目标目录（须不存在或为空，传入 `-f` 可替换非空目录；父目录必须存在） |
| `--cache-dir <PATH>` | 缺失文件回退使用的已有缓存目录，默认 `~/.mcpm/cache/mods`；完整备份无需打开缓存 |
| `--mode <MODE>` | 导出到目标目录的方式：`copy`（默认，可写文件）、`hard-link` 或 `prefer-hard-link` |
| `-f`, `--force` | 校验通过后完整替换非空目标目录，并移除备份中不存在的多余文件 |
| `-p`, `--parallelism <COUNT>` | 每阶段并发处理的最大文件数，默认 `10` |
| `--details` | 在 **Console** 模式下显示逐文件来源与传输方式（**JSON** 始终包含 `files`） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 将备份恢复到新目录或空目录
mcpm-tools mods backup apply ./backups/before-update ./mods

# 校验后完整替换已有 mods 目录
mcpm-tools mods backup apply ./backups/before-update ./mods -f

# 从自定义缓存目录恢复仅清单备份并输出 JSON
mcpm-tools mods backup apply ./backups/manifest-only ./mods --cache-dir ./cache --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 输出恢复摘要、来源计数（`From backup` / `From cache`）与可选逐文件详情 |
| `json` | `--json` / `--format json` | 输出包含恢复统计与 `files` 数组的 JSON 对象 |

### 输出格式

#### Console

```text
The backup was applied successfully.
  Destination: ./mods
  Files: 1
  Size: 120.69KiB (123584 bytes)
  Actual Size: 120.69KiB (123584 bytes)
  From backup: 1
  From cache: 0
  Copied: 1
  Hard linked: 0
  Checksum: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
```

#### JSON

结构定义（`BackupFile` 定义见 [`create`](#json)）：

```ts
type BackupApplyOutput = {
  operation: "apply";
  destination: string;
  checksum: string;
  file_count: number;
  manifest_size: number;
  size: number;
  actual_size: number;
  shared_size: number;
  copied: number;
  hard_linked: number;
  from_backup: number;
  from_cache: number;
  files: BackupFile[];
};
```

示例：

```json
{
  "operation": "apply",
  "destination": "./mods",
  "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "file_count": 1,
  "manifest_size": 128,
  "size": 123584,
  "actual_size": 123584,
  "shared_size": 0,
  "copied": 1,
  "hard_linked": 0,
  "from_backup": 1,
  "from_cache": 0,
  "files": [
    {
      "path": "sodium.jar",
      "blake3": "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
      "size": 123456,
      "method": "copy",
      "source": "backup"
    }
  ]
}
```

### 备注

- **缓存回退与原子发布**：仅对缺失的备份文件触发缓存回退；损坏、不可读、类型非法或清单外的多余文件直接报错退出。恢复内容先在同级暂存目录完成校验后再发布，失败时回滚原目录。

---

## `mcpm-tools mods backup verify`

只读校验一个或多个备份目录自身的清单与 `data/` 文件完整性，不访问缓存也不修改磁盘。

```text
mcpm-tools mods backup verify [OPTIONS] [BACKUP]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[BACKUP]...` | 备份目录路径；重定向 stdin 每非空行追加一个字面路径（按首次出现顺序去重），至少提供一个 |
| `-p`, `--parallelism <COUNT>` | 单个备份内并发校验的最大文件数，默认 `10` |
| `--details` | 在 **Console** 模式下显示逐文件清单记录（**JSON** 始终包含 `files`） |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLUMNS>` / `--column <COLUMN>` | 选择 **TSV** 输出列（支持 `manifest-size` 别名） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 校验多个备份目录
mcpm-tools mods backup verify ./backups/a ./backups/b -p 4

# 通过 stdin 批量传入备份路径并输出带表头的 TSV
printf '%s\n' './backups/a' './backups/b' | mcpm-tools mods backup verify --tsv -H

# 输出 JSON 校验报告
mcpm-tools mods backup verify ./backups/a ./backups/b --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 逐备份展示校验状态、文件数、大小与校验和 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 按输入顺序每备份一行，默认 5 列（共 7 列可选） |
| `json` | `--json` / `--format json` | 按输入去重顺序输出 JSON 数组 |

### 输出格式

#### Console

```text
Backup: ./backups/a
  Status: valid
  Files: 1
  Size: 1.15MiB (1201770 bytes)
  Checksum: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef

Backup: ./backups/b
  Status: invalid
```

#### TSV

共 7 列，默认输出前 5 列（`backup`、`status`、`files`、`size`、`checksum`），可选 `manifest_size`、`error`：

```text
backup	status	files	size	checksum
./backups/a	valid	1	1201770	0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
./backups/b	invalid			
```

| 列名 | 默认包含 | 说明 |
| --- | --- | --- |
| `backup` | 是 | 备份目录路径 |
| `status` | 是 | `valid` 或 `invalid` |
| `files` | 是 | 文件数；失败为空串 |
| `size` | 是 | 总字节数（`manifest_size` 加全部文件内容字节）；失败为空串 |
| `checksum` | 是 | 64 位小写十六进制 BLAKE3 清单校验和；失败为空串 |
| `manifest_size` | 否 | 清单文件字节数；失败为空串 |
| `error` | 否 | 校验失败时的单行错误链；通过为空串 |

#### JSON

结构定义（`ErrorObject` 定义见 [`mods cache`](cache.md#json)）：

```ts
type BackupVerifyOutput = BackupVerifyItem[];

type BackupVerifyItem = {
  backup: string;
  status: "valid" | "invalid";
  file_count: number | null;
  manifest_size: number | null;
  size: number | null;
  checksum: string | null;
  files: FileRecord[] | null;
  error: ErrorObject | null;
};

type FileRecord = {
  path: string;
  blake3: string;
  size: number;
};
```

示例：

```json
[
  {
    "backup": "./backups/a",
    "status": "valid",
    "file_count": 1,
    "manifest_size": 218,
    "size": 1201770,
    "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    "files": [
      {
        "path": "sodium.jar",
        "blake3": "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
        "size": 1201552
      }
    ],
    "error": null
  },
  {
    "backup": "./backups/b",
    "status": "invalid",
    "file_count": null,
    "manifest_size": null,
    "size": null,
    "checksum": null,
    "files": null,
    "error": {
      "remote": false,
      "message": "failed to verify backup \"./backups/b\"",
      "causes": ["backup manifest does not exist"],
      "branches": [],
      "tips": []
    }
  }
]
```

### 备注

- **校验标准**：检查清单与 `data/` 的完整文件集合、大小及 BLAKE3；非空的 `--cache-only` 备份因缺少 `data/` 判定为 `invalid`。
- **部分失败处理**：单个备份失败后继续校验其余路径，输出完整报告并以退出码 `1` 退出；未提供路径返回退出码 `2`。

---

## `mcpm-tools mods backup checksum`

按与备份清单一致的规则计算一个或多个目录的 64 位 BLAKE3 语义摘要，不创建备份也不访问缓存。

```text
mcpm-tools mods backup checksum [OPTIONS] [DIRECTORY]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[DIRECTORY]...` | 目录路径；重定向 stdin 每非空行追加一个字面路径（按首次出现顺序去重），至少提供一个 |
| `-p`, `--parallelism <COUNT>` | 单个目录内并发计算哈希的最大文件数，默认 `10` |
| `--details` | 在 **Console** 模式下显示逐文件记录（**JSON** 始终包含 `files`） |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLUMNS>` / `--column <COLUMN>` | 选择 **TSV** 输出列 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 计算一个或多个目录的备份兼容校验和
mcpm-tools mods backup checksum ./mods ./another-mods

# 通过 stdin 批量计算并输出带表头的 TSV
printf '%s\n' './mods' './another-mods' | mcpm-tools mods backup checksum --tsv -H

# 输出 JSON 数组
mcpm-tools mods backup checksum ./mods --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 逐目录展示状态、校验和、文件数与内容大小 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 默认 2 列（共 6 列可选） |
| `json` | `--json` / `--format json` | 按输入去重顺序输出 JSON 数组 |

### 输出格式

#### Console

```text
Directory: ./mods
  Status: ok
  Checksum: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
  Files: 1
  Size: 1.15MiB (1201552 bytes)
```

#### TSV

共 6 列，默认输出前 2 列（`directory`、`checksum`），可选 `status`、`files`、`size`、`error`：

```text
directory	checksum
./mods	0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
```

| 列名 | 默认包含 | 说明 |
| --- | --- | --- |
| `directory` | 是 | 目录路径 |
| `checksum` | 是 | 64 位小写十六进制 BLAKE3 摘要；失败为空串 |
| `status` | 否 | `ok` 或 `failed` |
| `files` | 否 | 普通文件总数；失败为空串 |
| `size` | 否 | 文件内容总字节数；失败为空串 |
| `error` | 否 | 失败时的单行错误链；成功为空串 |

#### JSON

结构定义（`FileRecord` 见 [`verify`](#json-2)，`ErrorObject` 见 [`mods cache`](cache.md#json)）：

```ts
type BackupChecksumOutput = BackupChecksumItem[];

type BackupChecksumItem = {
  directory: string;
  status: "ok" | "failed";
  checksum: string | null;
  file_count: number | null;
  size: number | null;
  files: FileRecord[] | null;
  error: ErrorObject | null;
};
```

示例：

```json
[
  {
    "directory": "./mods",
    "status": "ok",
    "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    "file_count": 1,
    "size": 1201552,
    "files": [
      {
        "path": "sodium.jar",
        "blake3": "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
        "size": 1201552
      }
    ],
    "error": null
  }
]
```

### 备注

- **计算规则**：路径分隔符统一归一化为 `/`，空目录不计入，符号链接与特殊文件导致该目录失败。任一目录失败时继续处理其余目录并以退出码 `1` 退出。

---

## `mcpm-tools mods backup verify-with`

对目标目录计算一次摘要，并与一个或多个备份清单或预期 64 位校验和逐一比较。

```text
mcpm-tools mods backup verify-with [OPTIONS] <MODS_DIR>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<MODS_DIR>` | 待比较的目录路径 |
| `--backup <BACKUP>` / `--backups <BACKUPS>` | 指定用于比较的备份目录（可重复或逗号分隔；仅读取清单） |
| `--checksum <CHECKSUM>` / `--checksums <CHECKSUMS>` | 指定 64 位小写十六进制预期摘要（可重复或逗号分隔） |
| `--input <TYPE>` | 解释重定向 stdin 每行的目标类型：`backup` 或 `checksum`；非空 stdin 时必填 |
| `-p`, `--parallelism <COUNT>` | 计算目录摘要时的并发文件数，默认 `10` |
| `--details` | 在 **Console** 模式下列出目录内全部文件记录 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLUMNS>` / `--column <COLUMN>` | 选择 **TSV** 输出列（支持 `target-type`、`expected-checksum`、`actual-checksum` 别名） |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 与备份清单比较并展示文件级差异
mcpm-tools mods backup verify-with ./mods --backup ./backups/before-update

# 与预期校验和比较
mcpm-tools mods backup verify-with ./mods --checksum 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef

# 管道复用 checksum 命令输出进行比较
mcpm-tools mods backup checksum ./mods --tsv | cut -f2 | mcpm-tools mods backup verify-with ./another-mods --input checksum

# 输出 JSON 比较结果
mcpm-tools mods backup verify-with ./mods --backup ./backups/before-update --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 展示每个目标的匹配状态、校验和及备份文件差异 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 默认 6 列（共 10 列可选） |
| `json` | `--json` / `--format json` | 按目标顺序输出 JSON 数组 |

### 输出格式

#### Console

```text
Target (backup): ./backups/before-update
  Directory: ./mods
  Status: mismatch
  Expected checksum: bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222
  Actual checksum: aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111
  Missing: old.jar
```

与备份清单比较出现差异时，逐条列出 `Missing`（缺失）、`Unexpected`（多出）与 `Changed`（变更，含期望与实际大小和 BLAKE3）。

#### TSV

共 10 列，默认输出前 6 列（`target_type`、`target`、`directory`、`status`、`expected_checksum`、`actual_checksum`），可选 `missing`、`unexpected`、`changed`、`error`：

```text
target_type	target	directory	status	expected_checksum	actual_checksum
backup	./backups/before-update	./mods	mismatch	bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222	aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111
```

| 列名 | 默认包含 | 说明 |
| --- | --- | --- |
| `target_type` | 是 | `backup` 或 `checksum` |
| `target` | 是 | 备份目录路径或预期校验和 |
| `directory` | 是 | 被比较目录路径 |
| `status` | 是 | `match`、`mismatch` 或 `failed` |
| `expected_checksum` | 是 | 预期校验和；失败为空串 |
| `actual_checksum` | 是 | 目录实际校验和；目录计算失败为空串 |
| `missing` | 否 | 缺失文件数（仅 `backup` 成功比较时为非负整数） |
| `unexpected` | 否 | 多出文件数（仅 `backup` 成功比较时为非负整数） |
| `changed` | 否 | 内容变更文件数（仅 `backup` 成功比较时为非负整数） |
| `error` | 否 | 失败时的单行错误链；其余为空串 |

#### JSON

结构定义（`FileRecord` 见 [`verify`](#json-2)，`ErrorObject` 见 [`mods cache`](cache.md#json)）：

```ts
type BackupVerifyWithOutput = BackupVerifyWithItem[];

type BackupVerifyWithItem = {
  target_type: "backup" | "checksum";
  target: string;
  directory: string;
  status: "match" | "mismatch" | "failed";
  expected_checksum: string | null;
  actual_checksum: string | null;
  differences:
    | {
        kind: "missing" | "unexpected" | "changed";
        path: string;
        expected: FileRecord | null;
        actual: FileRecord | null;
      }[]
    | null;
  error: ErrorObject | null;
};
```

示例：

```json
[
  {
    "target_type": "backup",
    "target": "./backups/before-update",
    "directory": "./mods",
    "status": "mismatch",
    "expected_checksum": "bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222",
    "actual_checksum": "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111",
    "differences": [
      {
        "kind": "missing",
        "path": "old.jar",
        "expected": {
          "path": "old.jar",
          "blake3": "cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333",
          "size": 4096
        },
        "actual": null
      }
    ],
    "error": null
  }
]
```

### 备注

- **退出码**：全部目标匹配返回 `0`；存在任意 `mismatch` 或 `failed` 时输出完整报告并以退出码 `1` 退出；未提供比较目标或非空 stdin 缺少 `--input` 时返回退出码 `2`。

---

## `mcpm-tools mods backup delete`

安全删除一个或多个只读备份目录（含 `manifest.mcbackup` 与 `data/`），同时保留内容缓存与其他硬链接的写保护权限。

```text
mcpm-tools mods backup delete [OPTIONS] [BACKUP]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[BACKUP]...` | 待删除的备份目录；重定向 stdin 每非空行追加一个字面路径（按首次出现顺序去重），至少提供一个 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 删除多个旧备份目录
mcpm-tools mods backup delete ./backups/old-1 ./backups/old-2

# 通过 stdin 批量传入待删除路径
printf '%s\n' './backups/old-1' | mcpm-tools mods backup delete

# 输出 JSON 删除结果
mcpm-tools mods backup delete ./backups/old-1 --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐备份输出删除成功或失败状态 |
| `json` | `--json` / `--format json` | 按输入去重顺序输出 JSON 数组 |

### 输出格式

#### Console

```text
Backup: ./backups/old-1
  The backup was deleted successfully.
```

#### JSON

结构定义（`ErrorObject` 见 [`mods cache`](cache.md#json)）：

```ts
type BackupDeleteOutput = {
  backup: string;
  status: "deleted" | "failed";
  error: ErrorObject | null;
}[];
```

示例：

```json
[
  {
    "backup": "./backups/old-1",
    "status": "deleted",
    "error": null
  }
]
```

### 备注

- **安全删除边界**：删除前校验清单格式，仅允许包含 `manifest.mcbackup` 与 `data/` 的备份目录（允许 `data/` 缺失或损坏以便清理残缺备份），并仅临时调整目录自身的删除保护而不修改共享对象或缓存权限。任一目录删除失败时输出完整报告并以退出码 `1` 退出。
