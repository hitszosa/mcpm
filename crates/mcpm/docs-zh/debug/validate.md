# 安装校验（`mcpm debug validate`）

[English](../../docs/debug/validate.md)

## `mcpm debug validate`

根据当前发行安装目录中的 `manifest.json`，校验正在运行的可执行文件是否在清单内，并逐一验证清单所列全部文件的类型与 SHA-256 摘要。

```text
mcpm debug validate [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `--exact` | 额外检查 `<installation>/bin/` 下是否存在未列入 `manifest.json` 的多余条目 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLS>` | 选择 **TSV** 输出列（逗号分隔），可与 `--column` 叠加 |
| `--column <COL>` | 选择单个 **TSV** 输出列，可重复传入 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 校验当前安装目录中 manifest.json 列出的全部文件
mcpm debug validate

# 严格校验，同时检查 bin/ 下是否存在清单外的多余文件
mcpm debug validate --exact

# 以 TSV 格式输出并附带表头
mcpm debug validate --tsv --headers

# 仅输出文件名与校验状态列
mcpm debug validate --tsv -H --columns file,status

# 以 JSON 格式输出完整校验报告
mcpm debug validate --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 逐文件展示校验状态，并在末尾输出汇总结果 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 输出制表符分隔的文件校验表，支持 `-H` 与 `--columns` |
| `json` | `--json` / `--format json` | 输出包含安装根目录、统计计数、多余条目与逐文件结果的单个 JSON 对象 |

### 输出格式

#### Console

终端下校验通过时：

```text
ok bin/mcpm
ok bin/mcpm-tools
ok bin/kaccod
Validated 3 files in /opt/mcpm.
```

终端下校验存在失败项或 `--exact` 发现多余条目时：

```text
ok bin/mcpm
failed bin/mcpm-tools: could not validate /opt/mcpm/bin/mcpm-tools: sha256 mismatch
extra bin/stray: bin entry is not listed in manifest.json: bin/stray
Validation failed: 1 failed, 1 extra in /opt/mcpm.
```

重定向（非终端）下显式传入 `--console`：

```text
ok bin/mcpm
ok bin/mcpm-tools
ok bin/kaccod
summary: valid=true root=/opt/mcpm exact=false checked=3 failed=0 extra=0
```

#### TSV

全部 4 个可选列（默认全部输出）：

```text
file	status	sha256	error
bin/mcpm	ok	e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855	
bin/mcpm-tools	failed	8f434346648f6b96df89dda901c5176b10a6d83961dd3c1ac88b59b2dc327aa4	could not validate /opt/mcpm/bin/mcpm-tools: sha256 mismatch
bin/stray	extra		bin entry is not listed in manifest.json: bin/stray
```

| 列名 | 说明 |
| --- | --- |
| `file` | 相对于安装根目录的路径（如 `bin/mcpm`） |
| `status` | 校验状态：`ok`、`failed` 或 `extra`（仅 `--exact` 检测到清单外条目时出现） |
| `sha256` | 清单中记录的期望 SHA-256 摘要（`extra` 行为空） |
| `error` | 失败或多余条目的错误说明（通过时为空） |

#### JSON

结构定义：

```ts
type ValidateOutput = {
  valid: boolean;
  root: string;
  exact: boolean;
  checked: number;
  failed: number;
  extra: string[];
  files: {
    path: string;
    sha256: string;
    status: "ok" | "failed";
    error: string | null;
  }[];
};
```

示例：

```json
{
  "valid": true,
  "root": "/opt/mcpm",
  "exact": false,
  "checked": 3,
  "failed": 0,
  "extra": [],
  "files": [
    {
      "path": "bin/mcpm",
      "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
      "status": "ok",
      "error": null
    },
    {
      "path": "bin/mcpm-tools",
      "sha256": "8f434346648f6b96df89dda901c5176b10a6d83961dd3c1ac88b59b2dc327aa4",
      "status": "ok",
      "error": null
    },
    {
      "path": "bin/kaccod",
      "sha256": "2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae",
      "status": "ok",
      "error": null
    }
  ]
}
```

### 备注

- **标准发行目录布局**：命令要求当前可执行文件位于 `<installation>/bin/<executable>` 且 `<installation>/manifest.json` 为普通文件（格式版本 `format = 1`）。在源码构建目录或非标准布局下运行时，直接输出错误并以退出码 `1` 退出。
- **文件类型校验**：清单中列出的每个路径须为普通文件（符号链接或目录均视为校验失败）。
- **校验失败退出码**：若清单解析正常但存在校验失败项或 `--exact` 发现清单外条目，命令仍将完整校验报告写入 `stdout`（`stderr` 为空），并以退出码 `1` 退出；全部通过时以退出码 `0` 退出。
- **本机执行**：本命令仅在本机运行，传入 `--ssh` 时以退出码 `1` 返回错误。
