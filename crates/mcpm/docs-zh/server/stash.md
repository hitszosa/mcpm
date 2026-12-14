# Mod 快照（`mcpm stash`）

保存、对比、校验与切换 Minecraft 服务端 `mods/` 目录的完整快照。每个快照记录名称、UUID、创建时间与 `mods/` 下全部常规文件的内容摘要。

```text
mcpm stash [OPTIONS] <COMMAND>
```

[English](../../docs/server/stash.md)

## 公共参数与规则

### 目标服务端

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 目标服务端目录、Remote 工作区或 `@route[/subroute...]` 集群子节点，默认 `.`（可置于子命令前后） |

全局选项见 [总览](../README.md)。

### 快照范围与存储

- 快照包含 `mods/` 下全部常规文件（含已禁用 Mod 与非 JAR 文件），省略空目录；世界、配置、启动脚本与服务端身份元数据不属于快照。
- 快照索引、HEAD 与服务端本地内容缓存在 `.mcpm/stash/` 下，备份清单在 `.mcpm/data/<备份 UUID>/` 下。迁移或备份服务端时需一并保留 `.mcpm/stash/` 与 `.mcpm/data/`。
- 校验与切换使用服务端本地 stash 缓存。备份格式与完整性校验见 [Mod 文件备份](../mods/backup.md)，缓存保护见 [stash 缓存保护](../legacy/cache.md)。

### HEAD 与工作区状态

**HEAD** 记录最近一次保存或切换到的快照，作为 `status` 与 `switch` 的比较基准：

| 状态 | 含义 | `switch` 是否需 `--force` |
| --- | --- | --- |
| `clean` | `mods/` 与 HEAD 一致 | 否 |
| `modified` | `mods/` 相对 HEAD 存在增删改 | 是 |
| `untracked` | 尚未创建 HEAD | 是 |

### 快照选择与命名

- 名称唯一且区分大小写，支持空格与 Unicode，需包含可见字符。
- 单选命令（`switch`、`rename`）传入 `--name <名称>` 或 `--id <UUID>` 之一。
- 多选命令（`info`、`delete`、`verify`）支持组合以下选项：

| 选项 | 说明 |
| --- | --- |
| `--name <名称>` | 精确名称，可重复（名称中的逗号按字面处理） |
| `--names <名称,名称>` | 逗号分隔的多个名称 |
| `--id <UUID>` | 完整 UUID，可重复 |
| `--ids <UUID,UUID>` | 逗号分隔的多个 UUID |
| `--input <name\|id>` | 将标准输入中的每个非空行按名称或 UUID 解析 |

多选处理按 `--name`、`--names`、`--id`、`--ids`、stdin 顺序执行，重复指向同一快照时自动去重。

---

## `mcpm stash create`

保存当前 `mods/` 目录为新快照，并将 HEAD 指向该快照。

```text
mcpm stash create [OPTIONS] <NAME>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `<NAME>` | 唯一、区分大小写的快照名称 |
| `--parallelism <N>` | 单阶段并发处理文件数上限（正整数，默认取主机运行时配置） |

### 示例

```sh
# 保存当前 mods/ 为快照
mcpm stash create "稳定版"

# 限制并发数并指定服务端目录
mcpm stash -s ./server create "实验版" --parallelism 4

# 创建并输出 JSON
mcpm stash create "稳定版" --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 终端下输出快照名、状态与 UUID；重定向下附带完整创建时间与备份 UUID |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下：

```text
create: 稳定版  created
  11111111-1111-4111-8111-111111111111
```

重定向（非终端）下：

```text
create: 稳定版  created
  ID: 11111111-1111-4111-8111-111111111111
  Created: 2026-12-08T08:00:00Z
  Backup: 22222222-2222-4222-8222-222222222222
```

#### JSON

结构定义：

```ts
type StashSnapshot = {
  id: string;
  name: string;
  created_at: string; // RFC 3339 UTC
  backup_id: string;
};
```

示例：

```json
{
  "id": "11111111-1111-4111-8111-111111111111",
  "name": "稳定版",
  "created_at": "2026-12-08T08:00:00Z",
  "backup_id": "22222222-2222-4222-8222-222222222222"
}
```

### 备注

- **变更前提**：当 `mods/` 与当前 HEAD 完全一致时返回错误；尚未建立 HEAD 时可直接创建。
- **并发与中断**：创建期间保持 `mods/` 稳定；写操作持有服务端 stash 锁，并发写命令会立即返回错误。

---

## `mcpm stash switch`

校验目标快照完整性后，将 `mods/` 恢复为该快照内容，并将 HEAD 更新为该快照。

```text
mcpm stash switch [OPTIONS] <--name <NAME>|--id <UUID>>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--name <NAME>` | 目标快照精确名称，与 `--id` 互斥 |
| `--id <UUID>` | 目标快照完整 UUID，与 `--name` 互斥 |
| `--force` | 允许丢弃 `modified` 或 `untracked` 状态下的当前 `mods/` 修改 |
| `--parallelism <N>` | 单阶段并发处理文件数上限（正整数，默认取主机运行时配置） |

### 示例

```sh
# 切换至指定名称的快照
mcpm stash switch --name 稳定版

# 按 UUID 切换
mcpm stash switch --id 11111111-1111-4111-8111-111111111111

# 丢弃当前未保存修改并强制切换，输出 JSON
mcpm stash switch --name 稳定版 --force --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 输出快照名、`switched` 或 `unchanged` 状态与标识信息 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下：

```text
switch: 稳定版  switched
  11111111-1111-4111-8111-111111111111
```

重定向（非终端）下：

```text
switch: 稳定版  switched
  ID: 11111111-1111-4111-8111-111111111111
  Created: 2026-12-08T08:00:00Z
  Backup: 22222222-2222-4222-8222-222222222222
```

#### JSON

结构定义（`StashSnapshot` 见 [`create`](#json)）：

```ts
type StashSwitchOutput = StashSnapshot & {
  changed: boolean; // 目标即为洁净 HEAD 时为 false
};
```

示例：

```json
{
  "id": "11111111-1111-4111-8111-111111111111",
  "name": "稳定版",
  "created_at": "2026-12-08T08:00:00Z",
  "backup_id": "22222222-2222-4222-8222-222222222222",
  "changed": true
}
```

### 备注

- **先校验后替换**：切换前完整校验目标快照清单与本地缓存文件（包含带 `--force` 或目标即为 HEAD 的情形）。切换会整体替换 `mods/` 并移除快照外文件；HEAD 在替换完成后更新。
- **中断检查**：若切换过程被中断，请先运行 [`mcpm stash status`](#mcpm-stash-status) 确认当前工作区状态。

---

## `mcpm stash status`

将当前 `mods/` 目录与 HEAD 对比，列出新增、删除与修改的文件差异。

```text
mcpm stash status [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--parallelism <N>` | 单阶段并发处理文件数上限（正整数，默认取主机运行时配置） |

### 示例

```sh
# 查看当前 mods/ 相对 HEAD 的状态
mcpm stash status

# 查看指定服务端状态并以 JSON 输出
mcpm stash -s ./server status --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 展示工作区状态、HEAD 信息、整体校验和与逐文件差异 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下：

```text
Status: modified
HEAD: 稳定版
  11111111-1111-4111-8111-111111111111
Expected checksum: aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111
Actual checksum: bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222
Added: lithium.jar
  Actual size: 53.0 KiB (54321 B)
  Actual BLAKE3: cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333
```

重定向（非终端）下：

```text
Status: modified
HEAD: 稳定版
  ID: 11111111-1111-4111-8111-111111111111
  Created: 2026-12-08T08:00:00Z
  Backup: 22222222-2222-4222-8222-222222222222
Expected checksum: aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111
Actual checksum: bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222
Differences (1):
  added: lithium.jar
    Actual: 54321 bytes, blake3=cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333
```

#### JSON

结构定义（`StashSnapshot` 见 [`create`](#json)）：

```ts
type StashStatusOutput = {
  state: "clean" | "modified" | "untracked";
  head: StashSnapshot | null; // untracked 时为 null
  expected_checksum: string | null;
  actual_checksum: string | null;
  differences: {
    change: "added" | "removed" | "modified";
    path: string;
    expected: FileDigest | null;
    actual: FileDigest | null;
  }[];
};

type FileDigest = {
  size: number;
  blake3: string;
};
```

示例：

```json
{
  "state": "modified",
  "head": {
    "id": "11111111-1111-4111-8111-111111111111",
    "name": "稳定版",
    "created_at": "2026-12-08T08:00:00Z",
    "backup_id": "22222222-2222-4222-8222-222222222222"
  },
  "expected_checksum": "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111",
  "actual_checksum": "bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222",
  "differences": [
    {
      "change": "added",
      "path": "lithium.jar",
      "expected": null,
      "actual": {
        "size": 54321,
        "blake3": "cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333"
      }
    }
  ]
}
```

### 备注

- **退出码**：`clean`、`modified` 与 `untracked` 均属于正常检查结果，以退出码 `0` 返回。

---

## `mcpm stash list`

按创建时间从新到旧（同时间按 UUID 升序）列出已保存的快照索引。

```text
mcpm stash list [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `-C <NITHB>` | 按单字母选择列：`N`=`name`、`I`=`id`、`T`=`time`、`H`=`head`、`B`=`backup` |
| `--columns <COLS>` | 逗号分隔选择输出列，可与 `-C`、`--column` 叠加 |
| `--column <COL>` | 选择单个输出列，可重复传入 |
| `--details` | 未显式选列时展示全部 5 个轻量字段 |

### 示例

```sh
# 列出所有快照
mcpm stash list

# 以 TSV 输出全部 5 列并带表头
mcpm stash list --details --tsv -H

# 仅输出名称与 UUID 列
mcpm stash list -C NI

# 输出 JSON 数组
mcpm stash list --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 默认每行展示名称、创建时间与 `HEAD` 标记；传 `--details` 或显式选列时展示带标签字段 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 默认输出 3 列（`name`、`time`、`head`），`--details` 输出全部 5 列 |
| `json` | `--json` / `--format json` | 输出 JSON 数组（无快照时为 `[]`） |

### 输出格式

#### Console

默认简洁列表：

```text
实验版  2026-12-08T09:30:00Z  HEAD
稳定版  2026-12-08T08:00:00Z
```

#### TSV

使用 `--details --tsv -H` 输出全部 5 列：

```text
name	id	time	head	backup
实验版	33333333-3333-4333-8333-333333333333	2026-12-08T09:30:00Z	true	44444444-4444-4444-8444-444444444444
稳定版	11111111-1111-4111-8111-111111111111	2026-12-08T08:00:00Z	false	22222222-2222-4222-8222-222222222222
```

| 字母 | 列名 | 说明 |
| --- | --- | --- |
| `N` | `name` | 快照名称 |
| `I` | `id` | 快照 UUID |
| `T` | `time` | 创建时间（RFC 3339 UTC） |
| `H` | `head` | 是否为 HEAD（`true` / `false`，HEAD 不可读时为空） |
| `B` | `backup` | 关联备份 UUID |

#### JSON

结构定义（`StashSnapshot` 见 [`create`](#json)）：

```ts
type StashListOutput = (StashSnapshot & {
  head: boolean | null; // HEAD 不可读时为 null
  backup_path: string;
})[];
```

示例：

```json
[
  {
    "id": "11111111-1111-4111-8111-111111111111",
    "name": "稳定版",
    "created_at": "2026-12-08T08:00:00Z",
    "backup_id": "22222222-2222-4222-8222-222222222222",
    "head": true,
    "backup_path": "/srv/mc/.mcpm/data/22222222-2222-4222-8222-222222222222"
  }
]
```

### 备注

- **轻量读取**：仅读取快照索引，不计算 `mods/` 哈希，也不读取备份清单。
- **数量确认与部分损坏**：终端 Console 超过 80 项时提示确认是否展开输出。若 HEAD 或部分快照索引损坏，`stdout` 仍输出其余可读条目，`stderr` 输出错误诊断并以退出码 `1` 退出。

---

## `mcpm stash info`

读取选中快照的索引与备份清单元数据，可选展开逐文件记录。

```text
mcpm stash info [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--name`、`--names`、`--id`、`--ids`、`--input` | 指定一个或多个快照，见 [快照选择与命名](#快照选择与命名) |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `-C <NITHBPCFS>` | 按单字母选择列（在 `list` 的 5 列基础上增加 `P`=`path`、`C`=`checksum`、`F`=`files`、`S`=`size`） |
| `--columns <COLS>` / `--column <COL>` | 按列名选择输出列，替换默认全量 9 列 |
| `--details` | 在 Console 中追加逐文件记录，在 JSON 中填充 `files` 数组 |

### 示例

```sh
# 查看单个快照摘要
mcpm stash info --name 稳定版

# 查看含逐文件清单的完整信息
mcpm stash info --name 稳定版 --details

# 批量查看并以带表头的 TSV 输出
mcpm stash info --names 稳定版,实验版 --tsv -H

# 通过 stdin 按名称批量查询并输出 JSON
printf '%s\n' 稳定版 实验版 | mcpm stash info --input name --details --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 输出带标签字段，`--details` 附加逐文件记录 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 默认输出全部 9 列，支持 `-H` 与列选择 |
| `json` | `--json` / `--format json` | 输出 JSON 数组，传入 `--details` 时填充 `files` |

### 输出格式

#### Console

```text
name: 稳定版
id: 11111111-1111-4111-8111-111111111111
time: 2026-12-08T08:00:00Z
head: true
backup: 22222222-2222-4222-8222-222222222222
path: /srv/mc/.mcpm/data/22222222-2222-4222-8222-222222222222
checksum: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
files: 1
size: 120.6 KiB (123456 B)
  File: sodium.jar
    BLAKE3: abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123
    Size: 120.6 KiB (123456 B)
```

#### TSV

默认输出全部 9 列（`size` 为精确字节整数）：

```text
name	id	time	head	backup	path	checksum	files	size
稳定版	11111111-1111-4111-8111-111111111111	2026-12-08T08:00:00Z	true	22222222-2222-4222-8222-222222222222	/srv/mc/.mcpm/data/22222222-2222-4222-8222-222222222222	0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef	1	123456
```

| 字母 | 列名 | 说明 |
| --- | --- | --- |
| `N` | `name` | 快照名称 |
| `I` | `id` | 快照 UUID |
| `T` | `time` | 创建时间（RFC 3339 UTC） |
| `H` | `head` | 是否为 HEAD（`true` / `false`，不可读时为空） |
| `B` | `backup` | 关联备份 UUID |
| `P` | `path` | 备份目录路径 |
| `C` | `checksum` | 快照整体校验和 |
| `F` | `files` | 清单文件数量 |
| `S` | `size` | 文件内容总字节数（不含清单） |

#### JSON

结构定义（`StashSnapshot` 见 [`create`](#json)）：

```ts
type StashInfoOutput = (StashSnapshot & {
  head: boolean | null;
  backup_path: string;
  checksum: string | null;
  file_count: number | null;
  size: number | null;
  files:
    | {
        path: string;
        size: number;
        blake3: string;
      }[]
    | null; // 仅传入 --details 时填充
})[];
```

示例：

```json
[
  {
    "id": "11111111-1111-4111-8111-111111111111",
    "name": "稳定版",
    "created_at": "2026-12-08T08:00:00Z",
    "backup_id": "22222222-2222-4222-8222-222222222222",
    "head": true,
    "backup_path": "/srv/mc/.mcpm/data/22222222-2222-4222-8222-222222222222",
    "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    "file_count": 1,
    "size": 123456,
    "files": [
      {
        "path": "sodium.jar",
        "size": 123456,
        "blake3": "abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123"
      }
    ]
  }
]
```

### 备注

- **只读检查**：仅读取索引与清单，不校验缓存文件内容；完整完整性校验请使用 [`mcpm stash verify`](#mcpm-stash-verify)。
- **部分失败**：若部分目标解析或读取失败，`stdout` 输出其余成功项，`stderr` 输出失败诊断并以退出码 `1` 退出。

---

## `mcpm stash rename`

修改指定快照的名称，保持其 UUID、创建时间、备份内容与 HEAD 归属不变。

```text
mcpm stash rename [OPTIONS] <--name <NAME>|--id <UUID>> <NEW_NAME>
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--name <NAME>` | 原快照精确名称，与 `--id` 互斥 |
| `--id <UUID>` | 原快照完整 UUID，与 `--name` 互斥 |
| `<NEW_NAME>` | 新的唯一快照名称 |

### 示例

```sh
# 按名称重命名快照
mcpm stash rename --name 稳定版 "长期稳定版"

# 按 UUID 重命名并输出 JSON
mcpm stash rename --id 11111111-1111-4111-8111-111111111111 "长期稳定版" --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 输出更新后的快照名称、`renamed` 状态与标识信息 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象 |

### 输出格式

#### Console

终端下：

```text
rename: 长期稳定版  renamed
  11111111-1111-4111-8111-111111111111
```

重定向（非终端）下：

```text
rename: 长期稳定版  renamed
  ID: 11111111-1111-4111-8111-111111111111
  Created: 2026-12-08T08:00:00Z
  Backup: 22222222-2222-4222-8222-222222222222
```

#### JSON

与 [`create`](#json) 使用相同的 `StashSnapshot` 结构：

```json
{
  "id": "11111111-1111-4111-8111-111111111111",
  "name": "长期稳定版",
  "created_at": "2026-12-08T08:00:00Z",
  "backup_id": "22222222-2222-4222-8222-222222222222"
}
```

### 备注

- **同名幂等**：新名称与该快照当前名称相同时直接成功返回，不改写磁盘。

---

## `mcpm stash delete`

删除选中的快照，同时保留 `mods/` 目录与服务端本地内容缓存（供其他快照共享的文件保持完好）。

```text
mcpm stash delete [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--name`、`--names`、`--id`、`--ids`、`--input` | 指定一个或多个待删除快照，见 [快照选择与命名](#快照选择与命名) |

### 示例

```sh
# 删除单个快照
mcpm stash delete --name 实验版

# 批量按 UUID 删除并输出 JSON
mcpm stash delete --ids 11111111-1111-4111-8111-111111111111,33333333-3333-4333-8333-333333333333 --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐项输出删除结果与失败诊断，末尾输出汇总行 |
| `json` | `--json` / `--format json` | 输出逐项结果 JSON 数组 |

### 输出格式

#### Console

终端下：

```text
delete: 实验版  deleted
  33333333-3333-4333-8333-333333333333
Summary: total=1 deleted=1 failed=0
```

重定向（非终端）下：

```text
delete: 实验版  deleted
  ID: 33333333-3333-4333-8333-333333333333
  Backup: 44444444-4444-4444-8444-444444444444
Summary: total=1 deleted=1 failed=0
```

#### JSON

结构定义（`ErrorDetail` 见 [`mcpm new`](new.md#json)）：

```ts
type StashDeleteOutput = {
  target: string;
  target_type: "name" | "id";
  status: "deleted" | "failed";
  id: string | null;
  name: string | null;
  created_at: string | null;
  backup_id: string | null;
  error: ErrorDetail | null;
}[];
```

示例：

```json
[
  {
    "target": "实验版",
    "target_type": "name",
    "status": "deleted",
    "id": "33333333-3333-4333-8333-333333333333",
    "name": "实验版",
    "created_at": "2026-12-08T09:30:00Z",
    "backup_id": "44444444-4444-4444-8444-444444444444",
    "error": null
  }
]
```

### 备注

- **HEAD 保护**：删除操作直接执行且无额外确认。若待删列表包含当前 HEAD 或 HEAD 不可读，预检阶段即中止整批删除并返回退出码 `1`。
- **批量部分失败**：其余目标逐个删除，单项失败不影响后续项；存在任意失败项时输出完整报告并以退出码 `1` 退出。

---

## `mcpm stash verify`

完整校验选中快照的备份格式、文件清单、文件大小与 BLAKE3 校验和，同时检查 HEAD 可读性。

```text
mcpm stash verify [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--name`、`--names`、`--id`、`--ids`、`--input` | 指定一个或多个快照，见 [快照选择与命名](#快照选择与命名) |
| `--parallelism <N>` | 单阶段并发处理文件数上限（正整数，默认取主机运行时配置） |

### 示例

```sh
# 校验单个快照
mcpm stash verify --name 稳定版

# 并行校验多个快照
mcpm stash verify --ids 11111111-1111-4111-8111-111111111111,33333333-3333-4333-8333-333333333333 --parallelism 4

# 以 JSON 输出校验结果
mcpm stash verify --name 稳定版 --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐项输出校验结果与失败证据，末尾输出汇总行 |
| `json` | `--json` / `--format json` | 输出逐项校验结果 JSON 数组 |

### 输出格式

#### Console

终端下：

```text
verify: 稳定版  valid
  11111111-1111-4111-8111-111111111111
Summary: total=1 passed=1 failed=0 head=ok
```

重定向（非终端）下（在顶部显式展示 `HEAD:` 状态）：

```text
HEAD: ok
verify: 稳定版  valid
  ID: 11111111-1111-4111-8111-111111111111
  Backup: 22222222-2222-4222-8222-222222222222
Summary: total=1 passed=1 failed=0 head=ok
```

#### JSON

结构定义（`ErrorDetail` 见 [`mcpm new`](new.md#json)；若 HEAD 损坏，首项以 `target: "HEAD"`、`target_type: "head"`、`status: "failed"` 呈现）：

```ts
type StashVerifyOutput = {
  target: string;
  target_type: "name" | "id" | "head";
  status: "valid" | "failed";
  id: string | null;
  name: string | null;
  created_at: string | null;
  backup_id: string | null;
  error: ErrorDetail | null;
}[];
```

示例：

```json
[
  {
    "target": "稳定版",
    "target_type": "name",
    "status": "valid",
    "id": "11111111-1111-4111-8111-111111111111",
    "name": "稳定版",
    "created_at": "2026-12-08T08:00:00Z",
    "backup_id": "22222222-2222-4222-8222-222222222222",
    "error": null
  },
  {
    "target": "损坏版",
    "target_type": "name",
    "status": "failed",
    "id": null,
    "name": null,
    "created_at": null,
    "backup_id": null,
    "error": {
      "remote": false,
      "message": "backup file BLAKE3 verification failed",
      "causes": ["a required backup file is missing"],
      "branches": [],
      "tips": []
    }
  }
]
```

### 备注

- **只读与批量继续**：校验仅检查已保存快照与本地缓存，不与当前 `mods/` 比较，也不修改文件。单项失败或 HEAD 损坏时继续检查后续目标，输出完整报告并以退出码 `1` 退出。
