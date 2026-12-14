# Mod 列表（`mcpm-tools mods list`）

用于交互式浏览或列出指定文件与目录中的 Minecraft Mod 声明、版本号、启用状态与加载器信息。若要按已登记服务端的加载器浏览 `mods/` 目录，参见 [`mcpm mods list`](../server/mods/list.md)。

[English](../../docs/mods/list.md)

---

## `mcpm-tools mods list`

扫描指定路径中的 `.jar` 与 `.jar.disabled` 文件并展示 Mod 列表，支持交互式 TUI 浏览、后台远程来源识别与表达式筛选。

```text
mcpm-tools mods list [OPTIONS] [PATH]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[PATH]...` | Mod 文件（`.jar` / `.jar.disabled`）或目录，可混合传入；重定向 stdin 每行追加一个路径，省略时默认 `.` |
| `-F`, `--filter <FILTER>` | 按表达式筛选显示行，并作为 TUI Filter 卡片初始条件，详见 [Filter 语法](filter.md) |
| `-l`, `--loader <LOADER>` | 限制参与识别的加载器（`forge`、`neoforge`、`fabric`），可逗号分隔或重复指定 |
| `-L`, `--loaders <LOADERS>` | 逗号分隔的多个加载器，与 `--loader` 取并集 |
| `-E`, `--expanded` | TUI 默认展开全部分支；Console、TSV 与 JSON 列出全部声明与嵌套 Mod |
| `--index-type <TYPE>` | 控制 Console 与 TUI 编号排版：`flat`（默认，完整编号）或 `tree`（对齐首项并缩进嵌套层级） |
| `--path-style <STYLE>` | 控制嵌套归档路径展示格式：`full`（默认）、`inner` 或 `outer` |
| `--width <WIDTH>` | 指定 Console 排版宽度（`1`–`65535`） |
| `-p`, `--parallelism <COUNT>` | 并发读取与识别外层归档的最大数量，默认 `10` |
| `-P`, `--identify-parallelism <COUNT>` | 仅 TUI 生效：并发向远程来源识别外层归档的最大请求数，默认 `10` |
| `--source <SOURCE>` / `--sources <SOURCES>` | 仅 TUI 生效：选择用于后台识别的远程来源（如 `modrinth`、`curseforge`） |
| `--mirrors <MIRRORS>` / `--mirror-timeout <CONNECT[:READ]>` | 仅 TUI 生效：覆盖执行主机的镜像路由顺序与超时 |
| `--no-cache` | 跳过只读缓存查询，直接解析文件 |
| `--cache-dir <PATH>` | 使用指定的已初始化缓存目录，与 `--no-cache` 互斥 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `-C <INMVFSL>` | 按单字母选列：`I`=index、`N`=name、`M`=modid、`V`=version、`F`=filename、`S`=status、`L`=loaders |
| `--columns <COLUMNS>` | 逗号分隔的列名列表，与 `-C`、`--column` 取并集 |
| `--column <COLUMN>` | 选择单个列，可重复指定 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 在当前目录打开交互式 TUI
mcpm-tools mods list

# 以 Console 列表查看指定目录并包含启用/禁用状态列
mcpm-tools mods list ./mods --console -C INMVFSL

# 展开全部声明并筛选已禁用的 Fabric Mod，输出带表头的 TSV
mcpm-tools mods list ./mods --tsv -H -E -F "@status =disabled & @loaders =fabric"

# 输出 JSON 数组并用 jq 提取启用中的 Mod ID 与版本
mcpm-tools mods list ./mods --json | jq '.[] | select(.status == "enabled") | {modid, version}'

# 通过 SSH 在远端主机列出 Mod
mcpm-tools --ssh 'ssh user@host' mods list /srv/minecraft/mods --console -p 4
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `tui` | 交互终端默认、`--tui` | 可滚动 Mod 树与 Details 卡片，支持实时筛选与后台远程来源识别 |
| `console` | `--console`（或 `stderr` 非终端 / `TERM=dumb` 时自动降级） | 终端下按宽度自适应排版；重定向下输出缩进键值块 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 制表符分隔表格，支持 `-H` 与 `-C` / `--columns` / `--column` |
| `json` | `--json` / `--format json` | 输出包含完整 12 字段的 JSON 数组 |

### 输出格式

#### TUI

界面上方为可滚动的 Mod 树，下方为 Details 卡片（包含后台远程来源识别结果），开启筛选时显示 Filter 卡片。

| 按键 | 行为 |
| --- | --- |
| `↑` / `↓` / `j` / `k` / `PgUp` / `PgDn` / `Home` / `End` | 移动选中项或滚动详情 |
| `←` / `→` / `Space` | 展开或折叠当前层级 |
| `e` | 展开全部层级 |
| `f` / `F` | 打开或聚焦 Filter 卡片（`Esc` / `Q` 关闭并保留条件） |
| `r` | 重置当前筛选条件 |
| `Tab` / `Shift+Tab` | 在卡片间切换焦点 |
| `c` | 复制 Details 中当前选中字段的值 |
| `Enter` | 在匹配来源字段上打开对应项目发布文件列表，或在其余字段上切换全屏详情 |
| `i` | 查看被加载器筛选忽略的文件列表 |
| `q` / `Esc` | 退出 TUI |

#### Console

终端下默认每个文件展示首个识别声明及剩余声明数，末尾附带加载器过滤计数与缓存命中摘要：

```text
[1-fabric]  Sodium        sodium      0.6.0    mods/sodium.jar          [Fabric]
[2-fabric]  Fabric API    fabric-api  0.105.0  mods/fabric-api.jar      [Fabric] (+42 mods)
[3-fabric]  Iris Shaders  iris        1.8.0    mods/iris.jar.disabled   [Fabric]
```

重定向下显式传入 `--console` 且未传 `--width` 时，按单列缩进键值块输出：

```text
[1-fabric]
  name: Sodium
  modid: sodium
  version: 0.6.0
  filename: mods/sodium.jar
  loaders: [Fabric]
```

传入 `--width <WIDTH>` 时按指定宽度以表格排版输出。

#### TSV

默认输出 6 列（`index`、`name`、`modid`、`version`、`filename`、`loaders`），可通过 `-C` / `--columns` / `--column` 选入 `status`（共 7 列）或任意子集；输出顺序固定为 `index`、`name`、`modid`、`version`、`filename`、`status`、`loaders`：

```text
index	name	modid	version	filename	status	loaders
1-fabric	Sodium	sodium	0.6.0	mods/sodium.jar	enabled	fabric
2-fabric	Fabric API	fabric-api	0.105.0	mods/fabric-api.jar	enabled	fabric
3-fabric	Iris Shaders	iris	1.8.0	mods/iris.jar.disabled	disabled	fabric
```

| 字母 | 列名 | 默认包含 | 说明 |
| --- | --- | --- | --- |
| `I` | `index` | 是 | 规范序号（如 `1-fabric`、`1-fabric+1`） |
| `N` | `name` | 是 | Mod 显示名称；未识别文件回退为去除后缀的文件名 |
| `M` | `modid` | 是 | Mod ID；未识别或失败行为空串 |
| `V` | `version` | 是 | Mod 版本号；未识别或失败行为空串 |
| `F` | `filename` | 是 | 外层文件路径或按 `--path-style` 格式化的嵌套归档链 |
| `S` | `status` | 否 | 启用状态：`enabled`（`.jar`）或 `disabled`（`.jar.disabled`） |
| `L` | `loaders` | 是 | 识别成功的小写加载器 ID（逗号分隔）；未识别或失败行为空串 |

#### JSON

结构定义：

```ts
type ListOutput = ListItem[];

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

- **目录扫描范围**：目录仅非递归枚举直属的 `.jar` 与 `.jar.disabled` 文件并按路径排序，支持跟随指向普通文件与目录的符号链接。
- **JSON 与选项关系**：JSON 遵循 `-E` / `--expanded` 与 `-F` / `--filter`，始终输出全部 12 个字段，不受列选择、`-H`、`--index-type`、`--path-style`、`--width` 及 TUI 远程识别选项影响。
- **部分失败处理**：单个路径无效或解析失败时继续处理其余输入并输出可用结果，最终以退出码 `1` 退出；Console 与 TSV 模式逐条写入 `stderr`，JSON 模式将诊断折叠为 `stderr` 上的单行 JSON 错误对象。
