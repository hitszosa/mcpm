# Mod 文件备份（`mcpm-tools mods backup`）

创建、校验、比较、计算摘要、应用和删除完整目录的只读文件备份。备份递归收录所有普通文件（含 `.jar.disabled` 与其他扩展名），按原样归档且仅记录包含文件的路径。支持通过 `--ssh` 在目标主机上直接执行。

[English](../../docs/mods/backup.md)

## 命令形式

```text
mcpm-tools mods backup <create|apply|verify|checksum|verify-with|delete> [OPTIONS] ...
```

## `mcpm-tools mods backup create`

创建经过完整内容校验的目录备份。

```text
mcpm-tools mods backup create [OPTIONS] <SOURCE> <BACKUP>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<SOURCE>` | 待备份的源目录（必须存在）。 |
| `<BACKUP>` | 目标备份目录（必须不存在或为空，且其父目录必须存在）。 |
| `--mode <MODE>` | 从缓存导出至备份的方式：`hard-link`（默认）、`copy` 或 `prefer-hard-link`；与 `--cache-only` 互斥。 |
| `--cache-only` | 仅发布 `manifest.mcbackup`，不导出 `data/`；恢复时依赖对应缓存内容。 |
| `--cache-dir <PATH>` | 指定已初始化的内容缓存目录；默认 `~/.mcpm/cache/mods`。 |
| `-p`, `--parallelism <COUNT>` | 每阶段并发处理的最大文件数，默认 `10`。 |
| `--details` | 在 Console 模式下显示逐文件路径、BLAKE3、大小与传输方式。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出表头；Console 忽略此选项。 |

### 示例

```sh
mcpm-tools mods backup create ./mods ./backups/before-update
mcpm-tools mods backup create ./mods ./backups/portable --mode copy -p 4
mcpm-tools mods backup create ./mods ./backups/manifest-only --cache-only
```

### 行为说明

- 源文件先以复制方式导入缓存并通过完整校验，因此独立源文件不会被改成只读。
- 源目录、备份目录与缓存目录不得互相重叠；符号链接、特殊文件与非法路径会被拒绝。
- `--cache-only` 仍会完整校验所引用的缓存内容，并向 stderr 打印缓存依赖提示（包括 Raw 模式）。
- Raw 模式仅在成功后输出一行 9 列 TSV：`operation`、`destination`、`files`、`size`、`actual_size`、`shared_size`、`checksum`、`copied`、`hard_linked`。

---

## `mcpm-tools mods backup apply`

校验备份并将文件恢复到目标目录；当备份缺少部分或全部 `data/` 文件时，自动按清单 BLAKE3 从指定缓存回退补足。

```text
mcpm-tools mods backup apply [OPTIONS] <BACKUP> <TARGET>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<BACKUP>` | 包含 `manifest.mcbackup` 的备份目录。 |
| `<TARGET>` | 恢复目标目录（必须不存在或为空，除非指定 `-f` / `--force`；父目录必须存在）。 |
| `--cache-dir <PATH>` | 缺失文件回退使用的已有缓存目录；默认 `~/.mcpm/cache/mods`。完整备份无需打开缓存。 |
| `--mode <MODE>` | 导出到目标目录的方式：`copy`（默认，可写文件）、`hard-link` 或 `prefer-hard-link`。 |
| `-f`, `--force` | 校验通过后完整替换非空目标目录，并移除备份中不存在的多余文件；不会跳过校验。 |
| `-p`, `--parallelism <COUNT>` | 每阶段并发处理的最大文件数，默认 `10`。 |
| `--details` | 在 Console 模式下显示逐文件来源与传输方式。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出表头。 |

### 示例

```sh
mcpm-tools mods backup apply ./backups/before-update ./mods
mcpm-tools mods backup apply ./backups/before-update ./mods -f
mcpm-tools mods backup apply ./backups/manifest-only ./mods --cache-dir ./cache
```

### 行为说明

- 仅对**缺失**的备份文件触发缓存回退；损坏、不可读、类型非法或清单外的多余文件一律直接报错。
- 文件先在目标同级暂存目录生成并通过完整校验，再切换发布；发布失败时尝试回滚旧目录。
- Raw 模式输出与 `create` 相同的 9 列 TSV（`operation` 为 `apply`）。

---

## `mcpm-tools mods backup verify`

仅校验一个或多个备份自身的清单与 `data/` 文件完整性，跳过缓存访问与恢复应用。

```text
mcpm-tools mods backup verify [OPTIONS] [BACKUP]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[BACKUP]...` | 备份目录路径；重定向 stdin 每非空行追加一个字面路径（按首次出现顺序去重）。至少提供一个路径。 |
| `-p`, `--parallelism <COUNT>` | 单个备份内并发校验的最大文件数，默认 `10`。 |
| `--details` | 在 Console 模式下显示逐文件校验详情。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出表头。 |

### 示例

```sh
mcpm-tools mods backup verify ./backups/a ./backups/b -p 4
printf '%s\n' './backups/a' './backups/b' | mcpm-tools mods backup verify --raw -H
```

### 行为说明

- 严格检查清单与 `data/` 的完整文件集合、大小及完整 BLAKE3；非空的 `--cache-only` 备份因缺少 `data/` 会判定为 `invalid`。
- 单个备份失败后继续检查其余备份，任一失败返回非零退出码。
- Raw 模式按输入顺序每备份输出一行 5 列 TSV：`backup`、`status`（`valid` / `invalid`）、`files`、`size`、`checksum`（失败时后三列为空）。

---

## `mcpm-tools mods backup checksum`

按与备份清单完全相同的规则计算一个或多个目录的校验摘要，不创建备份或访问缓存。

```text
mcpm-tools mods backup checksum [OPTIONS] [DIRECTORY]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[DIRECTORY]...` | 目录路径；重定向 stdin 每非空行追加一个字面路径（按首次出现顺序去重）。至少提供一个路径。 |
| `-p`, `--parallelism <COUNT>` | 单个目录内并发哈希的最大文件数，默认 `10`。 |
| `--details` | 在 Console 模式下显示逐文件记录。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出 `directory	checksum` 表头。 |

### 示例

```sh
mcpm-tools mods backup checksum ./mods ./another-mods
printf '%s\n' './mods' './another-mods' | mcpm-tools mods backup checksum --raw -H
```

### 行为说明

- 每个目录独立计算一个 64 位小写十六进制 BLAKE3 语义摘要；路径分隔符统一归一化为 `/`，空目录不计入，符号链接与特殊文件会被拒绝。
- 目录按序处理并在失败后继续；任一目录失败返回非零退出码，错误写入 stderr。
- **Raw 模式**：每个目录输出一行 2 列 TSV：`directory` 与 `checksum`。当某目录计算失败时仍输出 `<directory>\t`（空校验和列），保证多目录批处理绝对行对齐。

---

## `mcpm-tools mods backup verify-with`

对目标目录只计算一次摘要，并与一个或多个备份清单或预期校验和比较。

```text
mcpm-tools mods backup verify-with [OPTIONS] <MODS_DIR>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<MODS_DIR>` | 待比较的目录路径。 |
| `--backup <BACKUP>` / `--backups <BACKUPS>` | 指定用于比较的备份目录（可重复或逗号分隔；仅验证清单，不读取 `data/`）。 |
| `--checksum <CHECKSUM>` / `--checksums <CHECKSUMS>` | 指定 64 位小写十六进制预期摘要（可重复或逗号分隔）。 |
| `--input <TYPE>` | 解释重定向 stdin 每行的目标类型：`backup` 或 `checksum`；非空 stdin 时必填。 |
| `-p`, `--parallelism <COUNT>` | 计算目录摘要时的并发文件数，默认 `10`。 |
| `--details` | 在 Console 模式下列出目录内全部文件记录。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出表头。 |

### 示例

```sh
mcpm-tools mods backup verify-with ./mods --backup ./backups/before-update
mcpm-tools mods backup verify-with ./mods --checksum <64-hex-checksum>
mcpm-tools mods backup checksum ./mods --raw | cut -f2 | mcpm-tools mods backup verify-with ./another-mods --input checksum
```

### 行为说明

- 与备份清单比较且不匹配时，Console 会列出缺失、多出及大小/内容发生变更的具体文件。
- 全部目标匹配返回 `0`，任一不匹配或比较失败返回非零退出码。
- Raw 模式输出 6 列 TSV：`target_type`、`target`、`directory`、`status`（`match` / `mismatch` / `failed`）、`expected_checksum`、`actual_checksum`。

---

## `mcpm-tools mods backup delete`

安全删除一个或多个只读备份目录（含 `manifest.mcbackup` 与 `data/`），同时保留缓存内容与其他硬链接的写保护权限。

```text
mcpm-tools mods backup delete [OPTIONS] [BACKUP]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[BACKUP]...` | 待删除的备份目录；重定向 stdin 每非空行追加一个字面路径（按首次出现顺序去重）。至少提供一个路径。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出 `backup	status` 表头。 |

### 示例

```sh
mcpm-tools mods backup delete ./backups/old-1 ./backups/old-2
printf '%s\n' './backups/old-1' | mcpm-tools mods backup delete --raw -H
```

### 行为说明

- 删除前验证清单合法性且拒绝包含 `data/` 和 `manifest.mcbackup` 以外顶层条目的目录；允许 `data/` 缺失或内容损坏以便清理残缺备份。
- 仅临时解除目录本身的删除保护，不改动共享文件或缓存项的权限；不跟随 `data/` 内的符号链接。
- Raw 模式每备份输出一行 2 列 TSV：`backup` 与 `status`（`deleted` 或 `failed`）。
