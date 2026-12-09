# 调色板预览（`mcpm debug palette`）

[English](../../docs/debug/palette.md)

## `mcpm debug palette`

预览终端的 8 种普通色、8 种亮色与默认前景色（共 17 项）在 Normal、Bold、Dim 三种样式下的显示效果，并报告当前激活的 Console 与 TUI 主题语义角色映射，便于比较深色与浅色终端配色表现。

```text
mcpm debug palette [OPTIONS]
```

### 选项

本命令无专属选项，仅接受全局输出选项（支持 `tui`、`console` 与 `json`）及 `--log-level`。全局选项见 [总览](../README.md)。

### 示例

```sh
# 在交互终端中打开可滚动调色板预览
mcpm debug palette

# 在终端中以 Console 样式打印颜色样例与激活主题角色
mcpm debug palette --console

# 导出纯文本色彩与主题诊断清单
mcpm debug palette --console > palette.txt

# 输出结构化色彩能力与主题映射 JSON
mcpm debug palette --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `tui` | 交互终端默认、`--tui` | 交互式可滚动调色板预览（`stderr` 非终端或 `TERM=dumb` 时自动降级为 `console`） |
| `console` | 重定向默认、`--console` | 终端下打印带样式的色彩样例与主题角色；重定向下输出色彩状态、17 色映射表与主题清单 |
| `json` | `--json` / `--format json` | 输出包含色彩能力、17 色表与激活主题映射的单个 JSON 对象 |

### 输出格式

#### TUI

顶部显示标题与样式列头，主体按 ANSI 索引 `0..=16` 展示 17 种颜色对应的 `crossterm` 名称（如 `Color::DarkGreen`、`Color::Green`、`Color::Reset`）及其 `Normal`、`Bold (Attribute::Bold)`、`Dim (Attribute::Dim)` 样式，底部显示当前可见行范围与按键提示。

- 终端宽度达到 66 列及以上时采用三列并排布局。
- 终端宽度小于 66 列时改为逐行堆叠显示，标注 `Color::<Name>`、`Color::<Name> + Attribute::Bold` 与 `Color::<Name> + Attribute::Dim`。
- 终端高度小于 5 行时提示调整窗口大小（`Enlarge terminal; q/Esc: quit`）。

```text
mcpm palette · crossterm · 16 colors + default foreground
Normal                 Bold (Attribute::Bold)  Dim (Attribute::Dim)
Color::Black           Color::Black            Color::Black
Color::DarkRed         Color::DarkRed          Color::DarkRed
Color::DarkGreen       Color::DarkGreen        Color::DarkGreen
...
Color::Reset           Color::Reset            Color::Reset
Rows 1-17 / 17 · colors follow terminal theme; NO_COLOR respected
q/Esc: quit · Up/Down: scroll · PgUp/PgDn · Home/End
```

| 按键 | 行为 |
| --- | --- |
| `↑` / `k` | 向上滚动一行 |
| `↓` / `j` | 向下滚动一行 |
| `PgUp` / `PgDn` | 向上 / 向下翻页 |
| `Home` / `End` | 跳至顶部 / 底部 |
| `q` / `Esc` / `Ctrl+C` | 退出预览 |

#### Console

终端下（传入 `--console`）输出 17 项 `owo-colors` 方法名及对应样式样例，末尾列出当前激活的 Console 与 TUI 主题角色色值：

```text
mcpm palette · owo-colors · Normal / Bold / Dim
8 ordinary colors + 8 bright colors + default foreground

  .black()
  .black().bold()
  .black().dimmed()

  .red()
  .red().bold()
  .red().dimmed()
...
  .default_color()
  .default_color().bold()
  .default_color().dimmed()

Active Theme Roles
  Console (default_dark): primary=Cyan secondary=Blue important=Grey normal=Grey muted=Grey warning=Yellow success=Green danger=Red
  TUI (default_dark): primary=Cyan secondary=Blue important=Grey normal=Grey muted=Grey warning=Yellow success=Green danger=Red selection_bg=#303030
```

重定向（非终端）下输出色彩状态、样式列表、17 色索引映射与激活主题详情：

```text
mcpm palette (plain)
color_status: no_color=false stdout_color=false stderr_color=false light_background=unknown
styles: normal, bold, dim

colors:
  [00] console=black          owo=.black()          tui=Black       progress=black
  [01] console=red            owo=.red()            tui=DarkRed     progress=red
  [02] console=green          owo=.green()          tui=DarkGreen   progress=green
...
  [16] console=default_color  owo=.default_color()  tui=Reset       progress=-

active_theme:
  console_scheme: default_dark (primary=Cyan, secondary=Blue, important=Grey, normal=Grey, muted=Grey, warning=Yellow, success=Green, danger=Red)
  tui_scheme: default_dark (primary=Cyan, secondary=Blue, important=Grey, normal=Grey, muted=Grey, warning=Yellow, success=Green, danger=Red, selection_bg=#303030)
```

#### JSON

结构定义：

```ts
type PaletteOutput = {
  no_color: boolean;
  stdout_color_enabled: boolean;
  stderr_color_enabled: boolean;
  terminal_light_background: boolean | null; // JSON 模式下为 null
  styles: ("normal" | "bold" | "dim")[];
  colors: {
    index: number; // 0..=16
    console_name: string;
    owo_method: string;
    tui_name: string;
    progress_name: string | null; // 索引 16（默认前景色）为 null
    bright: boolean; // 索引 8..=15 为 true
    is_default: boolean; // 索引 16 为 true
  }[];
  active_theme: {
    console_scheme: string;
    tui_scheme: string;
    console_roles: {
      primary: string;
      secondary: string;
      important: string;
      normal: string;
      muted: string;
      warning: string;
      success: string;
      danger: string;
    };
    tui_roles: {
      primary: string;
      secondary: string;
      important: string;
      normal: string;
      muted: string;
      warning: string;
      success: string;
      danger: string;
      selection_bg: string | null; // #RRGGBB 或 null
    };
  };
};
```

示例（`colors` 完整包含索引 `0..=16` 共 17 项，以下展示首尾条目）：

```json
{
  "no_color": false,
  "stdout_color_enabled": false,
  "stderr_color_enabled": false,
  "terminal_light_background": null,
  "styles": [
    "normal",
    "bold",
    "dim"
  ],
  "colors": [
    {
      "index": 0,
      "console_name": "black",
      "owo_method": ".black()",
      "tui_name": "Black",
      "progress_name": "black",
      "bright": false,
      "is_default": false
    },
    {
      "index": 16,
      "console_name": "default_color",
      "owo_method": ".default_color()",
      "tui_name": "Reset",
      "progress_name": null,
      "bright": false,
      "is_default": true
    }
  ],
  "active_theme": {
    "console_scheme": "default_dark",
    "tui_scheme": "default_dark",
    "console_roles": {
      "primary": "Cyan",
      "secondary": "Blue",
      "important": "Grey",
      "normal": "Grey",
      "muted": "Grey",
      "warning": "Yellow",
      "success": "Green",
      "danger": "Red"
    },
    "tui_roles": {
      "primary": "Cyan",
      "secondary": "Blue",
      "important": "Grey",
      "normal": "Grey",
      "muted": "Grey",
      "warning": "Yellow",
      "success": "Green",
      "danger": "Red",
      "selection_bg": "#303030"
    }
  }
}
```

### 备注

- **默认前景色**：索引 `16` 表示终端默认前景色（TUI 中为 `Color::Reset`，Console 中为 `.default_color()`），随终端自身背景主题变化。
- **遵循 `NO_COLOR`**：设置环境变量 `NO_COLOR` 后，TUI 与 Console 均关闭色彩渲染，同时 `no_color` 字段报告为 `true`。
- **终端背景检测**：`terminal_light_background` 在 Console 模式下报告检测到的终端明暗背景（`true` 为浅色，`false` 为深色，`null` 为未知）；在 JSON 模式下跳过终端背景查询，值为 `null`。
- **本机执行**：本命令仅在本机运行，传入 `--ssh` 时以退出码 `1` 返回错误。
