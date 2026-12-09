# 服务端文件摘要（`mcpm mods digest`）

用于计算已登记服务端 `mods/` 目录中选定外层 Mod 归档的文件大小、SHA-1 以及可选的 CurseForge 兼容 Murmur2 指纹。直接对任意字面路径计算摘要时，参见 [`mcpm-tools mods digest`](../../mods/digest.md)。

[English](../../../docs/server/mods/digest.md)

---

## `mcpm mods digest`

按文件名、Mod ID、显示名称或 `-a` / `--all` 选中服务端 `mods/` 中的外层归档，并输出大小与内容摘要。

```text
mcpm mods digest [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项 |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | 分别按相对 `mods/` 路径（接受 `mods/` 前缀）、精确 Mod ID 或精确显示名称匹配，可重复指定 |
| `-a`, `--all` | 选中服务端 `mods/` 中的全部 `.jar` 与 `.jar.disabled` 文件，与显式查询互斥 |
| `--input <TYPE>` | 控制 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |
| `--murmur2` | 额外计算 CurseForge 兼容 Murmur2 指纹 |
| `-p`, `--parallelism <COUNT>` | 并发索引与计算摘要的最大文件数，默认 `10` |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLUMNS>` / `--column <COLUMN>` | 选择 **TSV** 输出列（逗号分隔或重复指定） |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 按 Mod 查询计算大小、SHA-1 与 Murmur2 指纹
mcpm mods digest -s ./server create --murmur2

# 计算服务端全部 Mod 的摘要并输出带表头 TSV
mcpm mods digest -s ./server -a --tsv -H -p 4

# 计算全部 Mod 摘要并输出 JSON
mcpm mods digest -s ./server -a --murmur2 --json

# 通过 stdin 按 Mod ID 批量计算摘要
printf '%s\n' create jei | mcpm mods digest -s ./server --input modid
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 逐文件展示路径、大小、SHA-1 与可选 Murmur2 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 固定 4 列制表符分隔行，支持 `-H` 与选列 |
| `json` | `--json` / `--format json` | 按选中顺序输出 JSON 数组 |

### 输出格式

#### Console

```text
File: mods/sodium.jar
  Size: 512.00KiB (524288 bytes)
  SHA-1: 0123456789abcdef0123456789abcdef01234567
  Murmur2: 1234567890
```

#### TSV

默认输出全部 4 列（`file`、`size`、`sha1`、`murmur2`），未请求 `--murmur2` 或失败字段输出空串：

```text
file	size	sha1	murmur2
mods/sodium.jar	524288	0123456789abcdef0123456789abcdef01234567	1234567890
```

| 列名 | 默认包含 | 说明 |
| --- | --- | --- |
| `file` | 是 | 文件路径 |
| `size` | 是 | 文件字节大小（整数）；失败为空串 |
| `sha1` | 是 | 小写 40 位十六进制 SHA-1；失败为空串 |
| `murmur2` | 是 | CurseForge 兼容 Murmur2 指纹；未传 `--murmur2` 或失败为空串 |

#### JSON

结构定义：

```ts
type ServerModsDigestOutput = DigestItem[];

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
    "file": "mods/sodium.jar",
    "size": 524288,
    "sha1": "0123456789abcdef0123456789abcdef01234567",
    "murmur2": 1234567890,
    "error": null
  }
]
```

### 备注

- **元数据跳过与去重**：按 `--file` 或 `-a` / `--all` 选择时不解析 Mod 元数据，损坏或无法识别的归档也可计算摘要；按 `--modid` / `--name` 选择时按服务端加载器建立索引。重复命中的同一外层物理文件仅输出一次并保留首次选中顺序。
- **部分失败处理**：单文件读取失败时继续计算其余文件并以退出码 `1` 退出；JSON 模式下单文件错误写入对应数组元素的 `error` 字段，服务端选择阶段失败（如 `--modid` 未命中）则将选择错误输出至 `stderr` JSON 诊断对象。
