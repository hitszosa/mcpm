# 文件摘要（`mcpm-tools mods digest`）

用于在本机或 `--ssh` 远端主机上直接计算一个或多个字面文件的文件大小、SHA-1 以及可选的 CurseForge 兼容 Murmur2 指纹。若要按已登记服务端的 Mod ID 或名称选择文件计算摘要，参见 [`mcpm mods digest`](../server/mods/digest.md)。

[English](../../docs/mods/digest.md)

---

## `mcpm-tools mods digest`

直接按字面路径读取文件并计算字节大小与内容摘要（离线本地计算）。

```text
mcpm-tools mods digest [OPTIONS] [FILE]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[FILE]...` | 字面文件路径；重定向 stdin 每非空行追加一个路径，至少提供一个文件 |
| `--murmur2` | 额外计算 CurseForge 兼容 Murmur2 指纹 |
| `-p`, `--parallelism <COUNT>` | 并发计算摘要的最大唯一文件数，默认 `10`；设为 `1` 时顺序处理 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLUMNS>` | 选择 **TSV** 输出列（逗号分隔），可与 `--column` 叠加 |
| `--column <COLUMN>` | 选择单个 **TSV** 输出列，可重复指定 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 计算单个 Mod 文件的大小与 SHA-1
mcpm-tools mods digest ./mods/sodium.jar

# 同时计算 CurseForge Murmur2 指纹并输出带表头 TSV
mcpm-tools mods digest ./mods/*.jar --murmur2 --tsv -H

# 通过 stdin 批量传入路径并以 JSON 输出
printf '%s\n' ./mods/sodium.jar ./mods/lithium.jar | mcpm-tools mods digest --murmur2 --json

# 在远端主机上直接计算文件摘要
mcpm-tools --ssh 'ssh user@host' mods digest /srv/mods/create.jar --murmur2
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 逐文件展示路径、大小、SHA-1 及可选 Murmur2 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 固定 4 列制表符分隔行，支持 `-H` 与 `--columns` / `--column` |
| `json` | `--json` / `--format json` | 按输入顺序输出 JSON 数组 |

### 输出格式

#### Console

按输入顺序逐文件输出字段块，文件之间以空行分隔；读取失败的文件输出 `Error:` 行：

```text
File: ./mods/sodium.jar
  Size: 1.00MiB (1048576 bytes)
  SHA-1: a9993e364706816aba3e25717850c26c9cd0d89d
  Murmur2: 2587093961

File: ./mods/missing.jar
  Error: failed to open local file "missing.jar"
```

#### TSV

默认输出全部 4 列，未请求 `--murmur2` 或读取失败的列输出空串：

```text
file	size	sha1	murmur2
./mods/sodium.jar	1048576	a9993e364706816aba3e25717850c26c9cd0d89d	2587093961
./mods/missing.jar			
```

| 列名 | 默认包含 | 说明 |
| --- | --- | --- |
| `file` | 是 | 输入文件路径 |
| `size` | 是 | 文件字节大小（整数）；失败为空串 |
| `sha1` | 是 | 小写 40 位十六进制 SHA-1；失败为空串 |
| `murmur2` | 是 | CurseForge 兼容无符号 32 位 Murmur2 指纹；未传 `--murmur2` 或失败为空串 |

#### JSON

结构定义：

```ts
type DigestOutput = DigestItem[];

type DigestItem = {
  file: string;
  size: number | null;
  sha1: string | null;
  murmur2: number | null;
  error: string | null;
};
```

示例：

```json
[
  {
    "file": "./mods/sodium.jar",
    "size": 1048576,
    "sha1": "a9993e364706816aba3e25717850c26c9cd0d89d",
    "murmur2": 2587093961,
    "error": null
  },
  {
    "file": "./mods/missing.jar",
    "size": null,
    "sha1": null,
    "murmur2": null,
    "error": "failed to open local file \"missing.jar\""
  }
]
```

### 备注

- **字面路径与重复输入**：路径按字面解释，保留空格且不解析引号；重复传入同一路径会复用计算结果，同时保留各自的原始输出位置。
- **单文件失败处理**：单个文件不可读时继续计算其余文件并输出完整结果，最终以退出码 `1` 退出；JSON 模式下单文件错误记录在对应元素的 `error` 字段中。
