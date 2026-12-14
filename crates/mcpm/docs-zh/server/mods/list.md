# 服务端 Mod 列表（`mcpm mods list`）

用于交互式浏览或列出已登记服务端 `mods/` 目录中的 Mod 声明、版本号、启用状态与加载器信息。独立目录版本参见 [`mcpm-tools mods list`](../../mods/list.md)。

[English](../../../docs/server/mods/list.md)

---

## `mcpm mods list`

使用服务端声明的加载器扫描 `mods/` 目录并展示 Mod 列表，支持按文件、Mod ID 或名称预选，也支持表达式筛选与 TUI 后台远程来源识别。

```text
mcpm mods list [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `[INPUT]...` | 可选目标查询（依次按文件名、精确 Mod ID、精确显示名称匹配）；重定向 stdin 每行追加一项；省略时列出全部 Mod |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | 分别按相对 `mods/` 的文件路径（接受 `mods/` 前缀）、精确 Mod ID 或精确显示名称预选，可重复指定 |
| `-a`, `--all` | 显式选中全部 Mod 文件，与显式查询互斥 |
| `-F`, `--filter <FILTER>` | 按表达式筛选显示行，详见 [Filter 语法](../../mods/filter.md) |
| `-E`, `--expanded` | TUI 默认展开全部分支；Console、TSV 与 JSON 列出全部声明与嵌套 Mod |
| `--index-type <TYPE>` | 控制 Console 与 TUI 编号排版：`flat`（默认）或 `tree` |
| `--path-style <STYLE>` | 控制嵌套归档路径展示格式：`full`（默认）、`inner` 或 `outer` |
| `--width <WIDTH>` | 指定 Console 排版宽度（`1`–`65535`） |
| `-p`, `--parallelism <COUNT>` | 并发读取外层归档的最大数量，默认 `10` |
| `-P`, `--identify-parallelism <COUNT>` | 仅 TUI 生效：并发向远程来源识别外层归档的最大请求数，默认 `10` |
| `--source <SOURCE>` / `--sources <SOURCES>` | 仅 TUI 生效：选择用于后台识别的远程来源（如 `modrinth`、`curseforge`） |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 仅 TUI 生效：覆盖执行主机的镜像路由顺序与超时 |
| `--no-cache` | 跳过只读缓存，直接解析文件 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `-C <INMVFSL>` | 按单字母选列：`I`=index、`N`=name、`M`=modid、`V`=version、`F`=filename、`S`=status、`L`=loaders |
| `--columns <COLUMNS>` / `--column <COLUMN>` | 选择输出列，与 `-C` 取并集 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 在交互式 TUI 中浏览服务端 Mod
mcpm mods list -s ./server

# 以 Console 模式查看所有已禁用的 Mod（含 status 列）
mcpm mods list -s ./server --console -C INMVFSL -F "@status =disabled"

# 展开全部声明并输出带表头的 TSV
mcpm mods list -s ./server --tsv -H -E

# 输出 JSON 数组并提取所有 Mod ID
mcpm mods list -s ./server --json | jq '.[].modid'

# 通过 SSH 在远端服务端列出 Mod
mcpm --ssh 'ssh user@host' mods list -s /srv/minecraft --console -p 4
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `tui` | 交互终端默认、`--tui` | 可滚动 Mod 树与 Details 卡片，支持实时筛选与后台远程来源识别 |
| `console` | `--console`（或非交互终端降级） | 终端下按宽度自适应排版；重定向下输出缩进键值块 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 默认 6 列（可选入 `status` 共 7 列），支持 `-H` 与选列 |
| `json` | `--json` / `--format json` | 输出包含完整 12 字段的 JSON 数组 |

### 输出格式

#### TUI

展示 Mod 树、Details 卡片与可选 Filter 卡片，完整按键说明见 [`mcpm-tools mods list`](../../mods/list.md#tui)。

#### Console

```text
[1-fabric]  Sodium        sodium      0.6.0    mods/sodium.jar          [Fabric]
[2-fabric]  Fabric API    fabric-api  0.105.0  mods/fabric-api.jar      [Fabric] (+42 mods)
[3-fabric]  Iris Shaders  iris        1.8.0    mods/iris.jar.disabled   [Fabric]
```

重定向下显式传入 `--console` 且未传 `--width` 时以缩进键值块输出。

#### TSV

默认输出 6 列（`index`、`name`、`modid`、`version`、`filename`、`loaders`），可通过 `-C` / `--columns` / `--column` 选入 `status`（共 7 列）：

```text
index	name	modid	version	filename	status	loaders
1-fabric	Sodium	sodium	0.6.0	mods/sodium.jar	enabled	fabric
```

| 字母 | 列名 | 默认包含 | 说明 |
| --- | --- | --- | --- |
| `I` | `index` | 是 | 规范序号 |
| `N` | `name` | 是 | Mod 显示名称或回退文件名 |
| `M` | `modid` | 是 | Mod ID；未识别或失败为空串 |
| `V` | `version` | 是 | Mod 版本号；未识别或失败为空串 |
| `F` | `filename` | 是 | 按 `--path-style` 格式化的归档路径 |
| `S` | `status` | 否 | `enabled`（`.jar`）或 `disabled`（`.jar.disabled`） |
| `L` | `loaders` | 是 | 识别成功的加载器 ID（逗号分隔） |

#### JSON

结构定义：

```ts
type ServerModsListOutput = ListItem[];

type ListItem = {
  index: string;
  name: string;
  modid: string | null;
  version: string | null;
  path: string;
  filename: string;
  source: string[];
  status: "enabled" | "disabled";
  loaders: string[];
  failed_loaders: string[];
  extra_declarations: number;
  error: string | null;
};
```

示例：

```json
[
  {
    "index": "1-fabric",
    "name": "Sodium",
    "modid": "sodium",
    "version": "0.6.0",
    "path": "mods/sodium.jar",
    "filename": "sodium.jar",
    "source": [],
    "status": "enabled",
    "loaders": ["fabric"],
    "failed_loaders": [],
    "extra_declarations": 0,
    "error": null
  }
]
```

### 备注

- **服务端加载器限定**：仅使用已登记服务端声明的加载器识别 Mod，不提供 `--loader` / `--loaders` 覆盖选项；未被该加载器识别且无解析错误的文件计为过滤忽略。
- **选择与筛选顺序**：输入选择（`[INPUT]...`、`--file`、`--modid`、`--name`）先确定参与列表的文件，`-F` / `--filter` 再对选定文件内的声明进行筛选。
