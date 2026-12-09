> 尚未迁移到新文档体系。此处保留旧文档；已迁移命令以文档根目录中的新版本为准。

# `mcpmc list`

列出本地 Minecraft 客户端版本和声明的 ModLoader 版本。

```sh
mcpmc list [PATH]
mcpmc list "$HOME/Downloads/.minecraft"
mcpmc list -C NSL
mcpmc list --tsv -H --columns name,loaders .minecraft > clients.tsv
mcpmc list --json .minecraft
```

## 行为说明

`PATH` 是包含 `versions/` 的 Minecraft 根目录。未传参数时，选取当前路径中最后一个目录名恰好为 `.minecraft` 的祖先目录；不存在时使用当前目录。自动选择根目录时，在 `Console` 模式下会在标准错误输出提示所选路径，并提醒使用 `mcpmc list .` 强制列出当前目录；显式传入路径或在 `TSV` / `JSON` 模式下隐藏该提示。

按目录名排序加载每个版本子目录。缺少版本 JSON、JSON 损坏、继承父版本缺失或继承循环均显示为 `broken`，并保留完整错误原因，不影响其他版本列出。命令不修改文件。

`normal` 表示版本元数据成功加载。支持按 HMCL 的库、启动参数和 patches 规则识别 Fabric、Forge、NeoForge。未识别到支持的 Loader 时，根据 `mainClass` 判断显示 `vanilla` 或 `unrecognized`；这些标签不代表已验证版本能够启动或依赖库已下载。

空结果以及包含 `broken` 版本的列表返回退出码 `0`；根目录、扫描、输出或 Loader 探测失败返回退出码 `1`。Loader 探测失败的条目标记为 `failed`，其他条目仍会输出。

## 输出模式

全局 `Output options`、优先级链与错误格式见 [README](../../README.md)。

- **支持模式**：`console`、`tsv`、`json`
- **默认模式**：终端（TTY）默认为 `console`；重定向（非 TTY）默认为 `tsv`（受 `cli.toml` `[output] non_tty_format` 影响）。显式请求 `--tui` 立即报错并以退出码 `2` 退出。
- **Console**：
  - **`Interactive`（TTY）**：带缩进的彩色卡片，包含弱化序号、主色版本名、状态徽标（`[normal]` 绿、`[broken]` 红、`[failed]` 黄）以及配置中的 Loader 颜色（`Loader:` / `Reason:` / `Error:`，按终端宽度折行）。传入 `-C`、`--columns` 或 `--column` 时输出彩色紧凑行。`NO_COLOR` 禁用颜色。
  - **`Plain`（非 TTY，显式 `--console`）**：无色纯文本，零 ANSI 转义且不按终端宽度折行（`loader:` / `reason:` / `error:`）；显式选列时每条输出双空格分隔的单行。
  - 空目录在 `Interactive` 与 `Plain` `Console` 下均输出 0 字节。
- **TSV**：在 `Output options` 下支持 `-H`/`--headers`、`-C <INSLD>`、`--columns` 与 `--column`。默认按顺序输出全部 5 列（0 条数据时 `-H` 仍输出表头行）；空值输出为空字符串，字段内的 `\`、`\t`、`\n`、`\r` 统一反斜杠转义：

| 顺序 | 表头列名 | `-C` | 含义 |
| --- | --- | --- | --- |
| 1 | `index` | `I` | 从 1 开始的序号 |
| 2 | `name` | `N` | 版本目录名 |
| 3 | `state` | `S` | `normal`、`broken` 或 `failed` |
| 4 | `loaders` | `L` | 逗号加空格分隔的 `<Loader 显示名> <版本>`；无 Loader 时为空 |
| 5 | `detail` | `D` | `vanilla`、`unrecognized`、错误摘要或空字符串 |

- **JSON**：顶层为 JSON **Array**（空列表输出 `[]`）。在 `json` 模式下，逐条检查失败的详情嵌入对应元素的 `error` 字段且 `stderr` 保持 0 字节；若存在 Loader 探测失败（`failed`），输出完整数组后仍以退出码 `1` 退出。每个对象包含以下固定字段（缺失为 `null`）：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `index` | `number` | 从 1 开始的序号。 |
| `name` | `string` | 版本目录名。 |
| `path` | `string` | 版本目录完整路径。 |
| `state` | `string` | `"normal"`、`"broken"` 或 `"failed"`。 |
| `modded` | `boolean \| null` | `normal` 版本是否为模组端；`broken` / `failed` 时为 `null`。 |
| `loaders` | `array` | Loader 数组，每项含 `loader`（`string`，小写 Loader ID，如 `"fabric"`）与 `version`（`string`）。 |
| `detail` | `string \| null` | 无已识别 Loader 的正常版本为 `"vanilla"` / `"unrecognized"`，已识别 Loader 时为 `null`，`broken` / `failed` 时为错误摘要。 |
| `error` | `object \| null` | `broken` / `failed` 时的完整结构化 `ErrorJson` 对象（含 `remote`、`message`、`causes`、`branches`、`tips`）；`normal` 时为 `null`。 |

```json
[{"index":1,"name":"1.21.1-fabric","path":"/Users/player/.minecraft/versions/1.21.1-fabric","state":"normal","modded":true,"loaders":[{"loader":"fabric","version":"0.16.9"}],"detail":null,"error":null}]
```

### 退出码

- `0`：全部版本为 `normal` 或包含 `broken`（含空目录）。
- `1`：存在 `failed` 条目（完整列表仍输出至 `stdout`，`JSON` 模式下 `stderr` 为 0 字节），或根目录/扫描/输出错误（`stdout` 为 0 字节）。
- `2`：CLI 参数错误、`--tui`、或非法 `-C` / `--columns` / `MCPM_FORMAT`。
