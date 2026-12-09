> 尚未迁移到新文档体系。此处保留旧文档；已迁移命令以文档根目录中的新版本为准。

# Mod 缓存管理

`mcpm-tools cache` 显式管理 `~/.mcpm/cache/mods` 中的内容和具名 metadata（支持通过 `--ssh` 经 `kaccod` 在远端主机执行）。

- 一个条目由完整的 64 位小写十六进制 BLAKE3 标识；相同内容只保存一次。
- `meta`、`ident` 是两个 metadata 名字，分别保存 Loader 声明和来源匹配。
- `import` 只存内容，不计算、刷新或读取这两个 metadata。
- `mods info/list` 和 `mods source identify` 默认只读查询缓存；显式写入也可使用 [`mods cache`](../mods/cache.md) 或 [`server mods cache`](../server/mods.md#mcpm-mods-cache)。

## 命令

```sh
mcpm-tools cache init --directory /path/to/cache
mcpm-tools cache import example.jar another.jar
mcpm-tools cache import example.jar --mode hard-link --json
mcpm-tools cache list
mcpm-tools cache list --tsv -H --columns blake3,size,metadatas
mcpm-tools cache list --details --json
mcpm-tools cache info HASH1 HASH2 --columns blake3,status,metadatas
mcpm-tools cache info --all --json
printf '%s\n' HASH1 HASH2 | mcpm-tools cache info --tsv -H
mcpm-tools cache refresh HASH1 HASH2 meta --loaders fabric,forge
mcpm-tools cache refresh HASH1 ident --source modrinth --source curseforge
mcpm-tools cache refresh --all meta --json
mcpm-tools cache refresh --all meta --parallelism 4
mcpm-tools cache refresh --all ident --details
mcpm-tools cache refresh HASH1 meta --short
printf '%s\n' HASH1 HASH2 | mcpm-tools cache refresh ident
mcpm-tools cache verify HASH1 HASH2
mcpm-tools cache verify --all --tsv -H
mcpm-tools cache verify --all --autoremove --tsv -H --columns blake3,status,reason,removal
mcpm-tools cache verify --all --parallelism 4 --json
mcpm-tools cache verify --all --details
mcpm-tools cache verify --all --autoremove
mcpm-tools cache export HASH1 restored.jar another-copy.jar
mcpm-tools cache remove HASH1
mcpm-tools cache remove --all --yes --json
mcpm-tools cache rebuild-index --json
```

| 命令 | 行为 |
| --- | --- |
| `init` | 初始化不存在或空目录，也接受合法的已有缓存 |
| `import PATH...` | 按内容导入或复用文件，不计算 metadata |
| `list` | 枚举条目，包括异常内容类型和孤立 metadata；默认只有 BLAKE3 |
| `info [HASH]...` | 查询内容信息及选中的 metadata，不执行识别或刷新 |
| `refresh [HASH]... meta` | 刷新选中的 Loader 结果 |
| `refresh [HASH]... ident` | 刷新选中的来源结果 |
| `verify [HASH]...` | 检查内容的 BLAKE3，不读取或验证 metadata |
| `export HASH PATH...` | 导出到不存在的目标，父目录必须已存在 |
| `remove [HASH]...` | 删除选中内容及其受管理的 metadata；`--all` 选择整个库存 |
| `rebuild-index` | 从验证通过的内容重建可选 imohash 索引 |

`--directory PATH` 可放在 cache 子命令前后。指定目录必须已初始化；默认目录不存在或为空时初始化。目录格式为 version 3；拒绝非空无标记目录、损坏 manifest 和不兼容版本，不自动迁移旧目录。

## Stash 缓存保护

- 服务器 `.mcpm/stash/blob` 保存快照依赖的内容，不应手动管理；删除或修改内容可能导致 stash 无法使用。
- `init`、`import`、`refresh meta/ident`、`remove`、`rebuild-index` 和 `verify --autoremove` 在识别到 stash 缓存后于执行前拒绝，即使选择为空或本次可能只会复用已有内容（`stdout` 保持 0 字节，`stderr` 输出错误，退出码 `1`）。
- `list`、`info`、普通 `verify` 及导出到 stash 缓存之外仍可使用。导出到另一服务器 stash 缓存也会在本次任何导出前被拒绝。
- `--no-protect-stash` 显式绕过保护，可放在子命令前后；缓存自身校验和原有导出限制仍然生效。
- `remove --all` 仅在交互式 `Console (Interactive)` 模式下于 `stderr` 弹出 `[y/N]` 确认（用户拒绝则不删除任何条目并返回 `0`）；非交互 `Console (Plain)` 或 `--json` 模式未传 `--yes` 时立即报错并返回 `1`。`--yes` 不绕过 stash 保护。

## 输入与列选择

- `info`、`verify`、`refresh`、`remove` 合并参数与重定向 stdin；每个非空行是一个完整 HASH。参数在前、stdin 在后，按首次出现顺序去重；不使用 `--all` 时合并后至少需要一个 HASH。
- `info`、`verify`、`refresh`、`remove` 支持 `--all`，按 BLAKE3 顺序选择完整缓存清单，包括孤立 metadata 和异常内容类型；与 HASH 参数及非空 stdin 输入互斥。空缓存成功结束，不处理任何条目。
- `refresh`、`verify` 使用 `--all` 时，可用 `--parallelism COUNT` 控制同时处理的条目数量，默认 `10`（`1` 为顺序处理；显式 HASH 输入仍顺序处理）。输出保持选择顺序（`--all` 时为 BLAKE3 顺序）。
- `refresh` 的 HASH 放在 `meta` 或 `ident` 前面。
- 仅支持 TSV 的 3 条子命令（`list`、`info`、`verify`）在 `Output options` 下暴露 `-H`/`--headers`、`--columns` 与 `--column`。
- `list` 与 `info` 可组合使用 `--columns A,B`、重复 `--column A` 和 `-C BFSHTM`；显式选择覆盖默认列。`list` 默认只有 `blake3`（`--details` 启用全部 6 列）；`info` 默认全部 6 列。
- 6 条写/维护子命令（`init`、`import`、`refresh`、`export`、`remove`、`rebuild-index`）不支持 TSV，也不提供 `-H`/`--headers`、`--columns` 或 `--column` 选项。

| 列 | `-C` | 含义 |
| --- | --- | --- |
| `blake3` | `B` | 完整 64 位小写十六进制 BLAKE3 内容 ID |
| `file` | `F` | 目标主机上的缓存内容路径，不是原始导入文件名 |
| `size` | `S` | 实际内容文件的字节大小（无普通文件时 TSV 为空串） |
| `sha256` | `H` | 有效 `meta` 已保存的 SHA-256；缺失时为空，不临时计算 |
| `status` | `T` | 内容结构状态（`available`、`not_found` 或 `unavailable`）；Console 在不可用时同时显示原因 |
| `metadatas` | `M` | TSV：逗号分隔的 metadata 名字（不解码内容）；Console 与 JSON（选中时）：已知名字的状态和完整解码详情 |

内容结构的 `available` 仅表示普通内容文件存在；`not_found` 表示没有内容文件。完整内容身份由 `verify` 检查。`meta`、`ident` 各自的状态独立，缺失或损坏不会使完整内容验证失败。`--structure-only` 只检查普通内容文件的存在，不能发现同尺寸内容损坏。

## 校验行为

- 默认只展示校验失败的条目（`unavailable` 或 `not_found`）；`--details` 在 `Console`、`TSV` 和 `JSON` 中均包含 `available` 条目，结果保持选择顺序。
- 单个条目失败不终止校验。只要存在任何校验失败，命令在向 `stdout` 输出完整校验报告后以退出码 `1` 退出（含 `--autoremove` 已删除的失败条目）。
- `--autoremove` 删除校验失败条目的内容及关联 metadata，保留校验通过条目、已导出副本及外部硬链接。
- 进度条遵循全局策略 B（`Console` 模式或未显式指定格式自动落入 `TSV` 且 `stderr` 为非 `dumb` 终端时在 `stderr` 显示；显式 `--tsv`、一切 `JSON` 模式、重定向 `stderr` 或 `TERM=dumb` 时禁用）。
- `Console` 模式下，检出条目与末尾统计汇总（`Verification: ...` / `Autoremove: ...`）输出到 `stdout`，逐项错误链同时报告到 `stderr`。`TSV` 模式下 `stdout` 仅输出纯 TSV 行，统计汇总与逐项错误输出到 `stderr`。`JSON` 模式下即使存在条目失败，`stderr` 也保持 0 字节，所有统计与错误均包含在 `stdout` JSON 对象中。

## 刷新行为

- `Console` 模式（含终端 `Interactive` 与非终端 `Plain`）在选中超过 3 个条目时默认使用 `short`（`<blake3>  <status>`，阈值可在 `frontend/cli.toml` 通过 `cache_refresh_short_threshold` 配置），不超过 3 条时默认 `details`；可用 `--short` / `--details` 覆盖。
- `Interactive` 与 `Plain` 两种 `Console` 均在末尾固定输出汇总行（`Refresh (meta): ...` / `Refresh (ident): ...`），包括空的 `--all` 选择。
- `meta` 默认选中 `forge`、`fabric`、`neoforge`；`--loaders` / `--loader` 选择子集，`--force` 强制重新识别。
- `ident` 默认依次选中 `modrinth`、`curseforge`；`--sources` / `--source` 选择子集（`curseforge@KEY` 使用官方 API；输出中会对密钥脱敏），仅保存验证通过的唯一正匹配，`--force` 跳过复用。
- 条目失败后停止启动其后的新任务；在途任务收尾且已完成写入保留，不回滚批次。若存在条目失败，`JSON` 向 `stdout` 输出完整报告、`stderr` 保持 0 字节并以退出码 `1` 退出；`Console` 将逐条错误链写入 `stderr`、`stdout` 输出条目与汇总并以退出码 `1` 退出。

## 传输策略

- `import`、`export` 按输入顺序逐项执行；首个失败后停止，已完成写入保留。
- `--mode copy` 默认复制；`hard-link` 要求硬链接；`prefer-hard-link` 仅在文件系统不支持时回退复制。
- 硬链接共享内容与写保护；导出不覆盖也不创建父目录；删除缓存不影响已导出副本或硬链接。
- 中途某项失败时，`Console` 保留此前已刷出到 `stdout` 的回执并将错误写入 `stderr`（退出码 `1`）；`JSON` 保持 `stdout` 为 0 字节并向 `stderr` 输出单行 `{"error": ...}` JSON 对象（退出码 `1`），磁盘上已完成写入仍保留。

## 输出模式

全局 `Output options`、优先级链与错误格式见 [README](../README.md)。

| 子命令 | 支持模式 | 终端默认（TTY） | 重定向默认（非 TTY） | 受 `cli.toml` `non_tty_format` 影响 | JSON 顶层形态 |
| --- | --- | --- | --- | --- | --- |
| `cache init` | `console`, `json` | `console` | `console`（Plain） | 否 | Object |
| `cache import` | `console`, `json` | `console` | `console`（Plain） | 否 | Array |
| `cache list` | `console`, `tsv`, `json` | `console` | `tsv` | 是 | Array |
| `cache info` | `console`, `tsv`, `json` | `console` | `tsv` | 是 | Array |
| `cache refresh meta` | `console`, `json` | `console` | `console`（Plain） | 否 | Object |
| `cache refresh ident` | `console`, `json` | `console` | `console`（Plain） | 否 | Object |
| `cache verify` | `console`, `tsv`, `json` | `console` | `tsv` | 是 | Object |
| `cache export` | `console`, `json` | `console` | `console`（Plain） | 否 | Array |
| `cache remove` | `console`, `json` | `console` | `console`（Plain） | 否 | Array |
| `cache rebuild-index` | `console`, `json` | `console` | `console`（Plain） | 否 | Object |

- 对任意 `cache` 子命令请求 `--tui`，或对 6 条写/维护子命令（`init`、`import`、`refresh`、`export`、`remove`、`rebuild-index`）请求 `--tsv`（或 `MCPM_FORMAT=tsv`），会在连接 Host 前立即报错并以退出码 `2` 退出。
- **退出码**：全部成功（含空 `--all` 与取消交互确认）退 `0`；运行时/I/O/SSH/Stash 保护错误或 `verify` / `refresh` 存在失败条目退 `1`；参数语法、互斥冲突或不支持的格式退 `2`。

### Console

- **`Interactive`（TTY）**：启用主题配色与 Loader/Source 语义色，`verify` 按策略 B 在 `stderr` 显示进度条，`list`（> 80 条）与 `remove --all` 允许交互确认。
- **`Plain`（非 TTY）**：严格无 ANSI 逃逸序列、无进度条、无交互提问（`list` 直接全量输出，`remove --all` 必须传 `--yes`），且绝不截断 64 位 BLAKE3/SHA-256、完整文件路径或错误原因。
- `list` 单列时每项一行（`Plain` 模式下省略装饰性列名），多列时按字段组展示并在条目间留空行。
- `info` 展示各字段与解码后的 `meta` / `ident` 详情；写/维护子命令逐条即时刷出回执或刷新汇总。

### TSV

仅 `list`、`info` 和 `verify` 支持 TSV，并在 `Output options` 下暴露 `-H`/`--headers`、`--columns` 与 `--column`（`list` 和 `info` 同时支持 `-C <BFSHTM>`）。开启 `-H`/`--headers` 时在首行输出表头（即使数据为 0 行）。空值输出为空字符串，字段内的 `\`、`\t`、`\n`、`\r` 统一反斜杠转义：

| 子命令 | 默认列 | 全部可选列（规范顺序及 `-H` 表头名） | 备注 |
| --- | --- | --- | --- |
| `list` | `blake3`（`--details` 为全部 6 列） | `blake3`, `file`, `size`, `sha256`, `status`, `metadatas` | `-C <BFSHTM>`；`metadatas` 为逗号分隔名称 |
| `info` | 全部 6 列 | `blake3`, `file`, `size`, `sha256`, `status`, `metadatas` | `-C <BFSHTM>`；`metadatas` 为逗号分隔名称 |
| `verify` | `blake3`, `status`, `reason` | `blake3`, `status`, `reason`, `removal` | 默认仅输出失败项（`--details` 含 `available`）；`reason` 为单行错误原因链（`available` 为空）；`removal` 为 `removed` / `absent` / `failed` / 空串；统计与错误写 `stderr` |

### JSON

各子命令在 `--json` 下的顶层形态与 `snake_case` 固定字段如下（可选值缺失统一为 `null`）：

1. **`cache init`** — 顶层 **Object**：`directory`（`string`）、`version`（`number`，当前为 `3`）。
   ```json
   {"directory":"/home/user/.mcpm/cache/mods","version":3}
   ```

2. **`cache import`** — 顶层 **Array**，每项含 `blake3`（`string`）、`file`（`string`，目标主机上的缓存对象路径）、`published`（`boolean`）、`method`（`"copy" | "hard_link" | null`，复用未传输时为 `null`）。
   ```json
   [{"blake3":"2cf24dba...","file":"/home/user/.mcpm/cache/mods/objects/2c/2cf24dba...","published":true,"method":"hard_link"}]
   ```

3. **`cache list` 与 `cache info`** — 顶层 **Array**（空结果输出 `[]`），每项含：
   - `blake3`（`string`）、`file`（`string`）、`size`（`number | null`）、`sha256`（`string | null`）、`status`（`"available" | "not_found" | "unavailable"`）、`reason`（`string | null`）
   - `metadata_names`（`string[]`）：始终完整填充当前存在的 metadata 名称列表
   - `metadatas`（`array | null`）：`cache list --json` 未带 `--details` 且未显式选 `metadatas` 列时为 `null`；解码后（`cache list --details --json` 或 `cache info --json`）为按 `kind` 区分的对象数组（空时为 `[]`）：
     - `"meta"`：`name`、`state`（`{status, reason}`）、`identifications`（loader ID 到递归 `{loader, mods, nested}` 或 `null` 的映射）
     - `"ident"`：`name`、`state`（`{status, reason}`）、`matches`（source ID 到 `FileMatch` 的映射）
     - `"other"`：`name`
   ```json
   [{"blake3":"2cf24dba...","file":"/home/user/.mcpm/cache/mods/objects/2c/2cf24dba...","size":1048576,"sha256":null,"status":"available","reason":null,"metadata_names":["ident","meta"],"metadatas":null}]
   ```

4. **`cache verify`** — 顶层 **Object**（检出失败项时仍向 `stdout` 输出完整对象、`stderr` 保持 0 字节并以退出码 `1` 退出）：
   - `ok`（`boolean`）、`structure_only`（`boolean`）、`autoremove`（`boolean`）
   - `summary`（`object`）：`checked`、`available`、`failed`（均为 `number`），以及 `removal`（开启 `--autoremove` 时为 `{removed, absent, failed}`，否则为 `null`）
   - `entries`（`array`）：默认仅含失败项（`--details` 含 `available`）；每项含 `blake3`（`string`）、`status`（`"available" | "not_found" | "unavailable"`）、`error`（`string | null`）、`removal`（`{status: "removed" | "absent" | "failed", error: string | null}` 或 `null`）。
   ```json
   {"ok":true,"structure_only":false,"autoremove":false,"summary":{"checked":12,"available":12,"failed":0,"removal":null},"entries":[]}
   ```

5. **`cache export`** — 顶层 **Array**，每项含 `blake3`（`string`）、`destination`（`string`）、`method`（`"copy" | "hard_link"`）。
   ```json
   [{"blake3":"2cf24dba...","destination":"./restored.jar","method":"copy"}]
   ```

6. **`cache remove`** — 顶层 **Array**（空 `--all --yes` 返回 `[]`），每项含 `blake3`（`string`）、`removed`（`boolean`）。
   ```json
   [{"blake3":"2cf24dba...","removed":true}]
   ```

7. **`cache rebuild-index`** — 顶层 **Object**：`indexed`（`number`）。
   ```json
   {"indexed":42}
   ```

8. **`cache refresh meta`** — 顶层 **Object**（存在条目失败时向 `stdout` 输出完整报告、`stderr` 保持 0 字节并以退出码 `1` 退出）：
   - `kind`（`"meta"`）、`loaders`（`string[]`）、`force`（`boolean`）
   - `summary`（`object`）：`total`、`succeeded`、`failed`（`number`；提前中止时 `succeeded + failed <= total`）
   - `entries`（`array`）：每项含 `blake3`、`status`（`"success" | "failed"`）、`content`（`{file, status, reason, size} | null`）、`digest`（`{size, sha256, metadata_version, identifications} | null`）、`error`（`ErrorJson | null`）。
   ```json
   {"kind":"meta","loaders":["fabric","forge","neoforge"],"force":false,"summary":{"total":1,"succeeded":1,"failed":0},"entries":[{"blake3":"2cf24dba...","status":"success","content":{"file":"/home/user/.mcpm/cache/mods/objects/2c/2cf24dba...","status":"available","reason":null,"size":1048576},"digest":{"size":1048576,"sha256":"9f86d081...","metadata_version":1,"identifications":{"fabric":{"loader":"fabric","mods":[{"name":"Sodium","modid":"sodium","version":"0.6.0","dependencies":[]}],"nested":[]},"forge":null,"neoforge":null}},"error":null}]}
   ```

9. **`cache refresh ident`** — 顶层 **Object**（存在条目失败时向 `stdout` 输出完整报告、`stderr` 保持 0 字节并以退出码 `1` 退出）：
   - `kind`（`"ident"`）、`sources`（`string[]`，脱敏后的源标识，不含密钥）、`force`（`boolean`）
   - `summary`（`object`）：`total`、`succeeded`、`partial_failed`、`failed`、`preparation_failed`、`publication_failed`（均为 `number`）
   - `entries`（`array`）：每项含 `blake3`、`overall_status`（`"success" | "partial_failed" | "failed"`）、`identification_status`（`"success" | "partial_failed" | "failed" | null`）、`sources`（`[{source, status, origin, file, error}]`）、`publication_errors`（`[{source, error}]`）、`stored`（`{content, metadata_path, state, matches} | null`）、`error`（`ErrorJson | null`）。
   ```json
   {"kind":"ident","sources":["modrinth","curseforge"],"force":false,"summary":{"total":1,"succeeded":1,"partial_failed":0,"failed":0,"preparation_failed":0,"publication_failed":0},"entries":[{"blake3":"2cf24dba...","overall_status":"success","identification_status":"success","sources":[{"source":"modrinth","status":"matched","origin":"cache","file":{"source":"modrinth","project_id":"AANobbMI","file_id":"yaoBL9D9","filename":"sodium-fabric-0.6.0.jar","size":1048576,"role":"primary","hashes":[{"algorithm":"sha1","value":"a9993e36..."}]},"error":null}],"publication_errors":[],"stored":{"content":{"file":"/home/user/.mcpm/cache/mods/objects/2c/2cf24dba...","status":"available","reason":null,"size":1048576},"metadata_path":"/home/user/.mcpm/cache/mods/meta/2c/2cf24dba.../ident","state":{"status":"available","reason":null},"matches":{"modrinth":{"source":"modrinth","project_id":"AANobbMI","file_id":"yaoBL9D9","filename":"sodium-fabric-0.6.0.jar","size":1048576,"role":"primary","hashes":[{"algorithm":"sha1","value":"a9993e36..."}]}}},"error":null}]}
   ```

## 并发

- 内容发布后不可变，metadata 按完整快照原子发布。
- 并发更新可能覆盖部分结果，不提供批次事务；孤立 metadata 可观察、删除，但不能复用。
- imohash 索引只提供候选，可随时通过 `rebuild-index` 重建。

[命令参考](README.md) · [English](../../docs/legacy/cache.md)
