> 尚未迁移到新文档体系。此处保留旧文档；已迁移命令以文档根目录中的新版本为准。

# `mcpmc check`

检查版本声明的游戏 JAR、库、natives、资源和日志配置文件完整性，不修改文件。

```sh
mcpmc check [VERSION ...] [--directory PATH] [--all]
mcpmc check 1.18.1 "My Modpack" --directory "$HOME/Downloads/.minecraft"
mcpmc check --directory "$HOME/Downloads/.minecraft"
mcpmc check --all --directory "$HOME/Downloads/.minecraft"
mcpmc check --all --libraries hash --assets skip --asset-index skip --version-jar skip --logging skip --json
mcpmc check 1.21.1 --json
```

## 选择与校验范围

版本 ID 是 `mcpmc list` 中显示的版本目录名。支持多个 ID，按传入顺序检查并去重。`--all` 检查全部版本，包括损坏版本，不能与显式 ID 同时使用。

不传 ID 和 `--all` 时，在交互式 `Console` 模式下（`stdin`/`stdout`/`stderr` 为终端且非 `TERM=dumb`）于标准错误终端打开选择界面：上下键选择一个版本，`Enter` 确认，`Esc` 或 `Ctrl-C` 取消（取消返回 `0` 且 `stdout` 为 0 字节）。在非交互环境、`TERM=dumb` 或 `--json` 模式下禁用交互选择器，必须显式指定 `VERSION` 或 `--all`（否则报错并返回 `1`）。

`--directory`（`-d`）指定 Minecraft 根目录。未传时选取当前路径中最后一个目录名恰好为 `.minecraft` 的目录；不存在则使用当前目录。在 `Console` 模式下自动识别根目录时在 `stderr` 提示可用 `--directory .` 强制使用当前目录；`JSON` 模式隐藏该提示。

五个选项均接受 `size`、`hash` 或 `skip`：`--libraries` 默认 `hash`，`--assets` 默认 `size`，`--asset-index` 默认 `hash`，`--version-jar` 和 `--logging` 默认 `hash`。`size` 只读取文件元数据检查大小；`hash` 先检查声明的大小，再检查 SHA-1，大小不符时不计算哈希；`skip` 跳过该项。缺少对应大小或哈希元数据时标记为未验证。跳过索引检查但启用资源对象检查时，仍读取并解析索引。游戏 JAR 支持继承版本和显式 `jar` 别名。日志配置从启动时使用的有效 manifest 读取，支持继承和 HMCL 补丁，检查 `assets/log_configs/` 下声明的 `logging.client` 文件；未声明时跳过，不验证 XML 内容。

校验规则根据当前系统、架构和系统版本确定，仅检查适用的库和 natives，可选启动 features 不启用。检查结果不代表 Mod、Java 完整或游戏能够启动。

使用 `--strict` 将全部五类检查设为 `hash`，使用 `--shallow` 将全部设为 `size`。两者互斥，并且均不能与 `--libraries`、`--assets`、`--asset-index`、`--version-jar`、`--logging` 混用，无论参数顺序如何。

## 进度显示

在 `Console` 模式且 `stderr` 为非 `dumb` 终端时，`stderr` 显示四行进度界面并在结束时清屏：

```text
Step 3/6 Checking libraries (version)
[Main Progress Bar]
23/5000 [libraries/example.jar]
[Step Progress Bar]
```

检查多个版本时，最上方额外显示一条总进度，包含已完成版本数、总版本数和当前版本名；报告打印在进度区上方。默认共有六步：准备、游戏 JAR、库、日志配置、资源索引、资源对象，跳过的类别不计入步骤总数。`JSON` 模式、重定向 `stderr` 或 `TERM=dumb` 时禁用进度条。

## 输出模式

全局 `Output options`、优先级链与错误格式见 [README](../../README.md)。

- **支持模式**：仅 `console`、`json`（**不支持 `tsv`**，亦不支持 `tui`）。
- **默认模式**：终端（TTY）与重定向（非 TTY）均默认为 `console`（不受 `cli.toml` `[output] non_tty_format` 覆盖）。
- 显式请求 `--tsv` 或 `--tui`（或通过 `MCPM_FORMAT` 指定）会立即报错并以退出码 `2` 退出。
- **Console**：
  - **`Interactive`（TTY）**：彩色分层报告（`<version> [intact|unverified|failed]`、`options:`、`summary:` 以及含完整路径和 `caused by:` 链的 `[failed]` / `[unverified]` 明细），版本间以空行分隔。`NO_COLOR` 禁用颜色。
  - **`Plain`（非 TTY 默认）**：无 ANSI、不折行的键值块（`version:`、`state:`、`options:`、`summary:` 及非空时的 `issues:` / `unverified:` 列表，完整包含问题类型、路径、消息和 `caused by:` 链），管道与 Agent 仅捕获 `stdout` 即可拿到全部诊断。
- **JSON**（`--json`）：顶层为 JSON **Array**（空 `--all` 输出 `[]`），保持参数去重顺序或 `--all` 目录顺序。加载失败的显式版本同样作为 `state: "failed"` 元素包含在数组中。每项包含以下固定字段：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `version` | `string` | 版本目录名。 |
| `state` | `string` | `"intact"`、`"unverified"` 或 `"failed"`。 |
| `intact` | `boolean` | 该版本是否零问题且零未验证文件。 |
| `options` | `object` | 全部 5 项校验策略：`libraries`、`assets`、`asset_index`、`version_jar`、`logging`（均为 `"size" \| "hash" \| "skip"`）。 |
| `summary` | `object` | 计数汇总：`files`、`verified`、`unverified`、`failed`、`issues`（均为 `number`）。 |
| `issues` | `array` | 结构化失败明细：`target`（`{kind, name, classifier}`）、`path`（`string \| null`）、`kind`（12 项稳定枚举：`path`、`version`、`root_mismatch`、`io`、`missing_file`、`not_a_file`、`size_mismatch`、`hash_mismatch`、`invalid_checksum`、`library`、`assets`、`missing_metadata`）、`message`（`string`）、`causes`（`string[]`）。 |
| `unverified` | `array` | 未验证文件列表：`target`（`{kind, name, classifier}`）、`path`（`string`）、`mode`（`"size" \| "hash" \| "skip"`）、`reason`（`"no size metadata" \| "no SHA-1 metadata" \| "skipped"`）。 |

其中 `target.kind` 取值为 `"version"`、`"version_jar"`、`"logging"`、`"library"`、`"asset_index"` 或 `"asset_object"`。

```json
[{"version":"1.21.1","state":"intact","intact":true,"options":{"libraries":"hash","assets":"size","asset_index":"hash","version_jar":"hash","logging":"hash"},"summary":{"files":120,"verified":120,"unverified":0,"failed":0,"issues":0},"issues":[],"unverified":[]}]
```

### 退出码与 `stderr`

- `0`：全部选中版本 `intact`、空 `--all`（JSON 输出 `[]`）或取消交互选择（`stdout` 为 0 字节）。`JSON` 模式下 `stderr` 为 0 字节。
- `1`（校验发现异常）：任一版本为 `failed` 或 `unverified`（含显式版本加载失败）。完整报告输出到 `stdout`，且 `Console` 与 `JSON` 模式下 **`stderr` 均保持 0 字节**业务错误输出。
- `1`（前置/致命错误）：根目录非法、目录扫描失败或非交互环境缺版本参数（`stdout` 0 字节；`stderr` 输出 `error:` 树或在 `--json` 下输出单行 `{"error": ...}`）。
- `2`：参数语法错误、互斥冲突（如 `--strict` 与单项策略混用）、`--tsv` 或 `--tui`。
