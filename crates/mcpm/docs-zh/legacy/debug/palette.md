> 尚未迁移到新文档体系。此处保留旧文档；已迁移命令以文档根目录中的新版本为准。

# 调试调色板

显示标准 ANSI 的 8 种普通色、8 种亮色和默认前景色（共 17 色），每种颜色展示 Normal、Bold、Dim 三种样式，并报告当前激活的 Console 与 TUI 主题语义角色映射。使用终端自己的调色板和默认背景，可用于比较浅色、深色终端主题的效果。仅在本机运行（传入 `--ssh` 以退出码 `1` 报错）。

```sh
mcpm-tools debug palette
mcpm-tools debug palette --console
mcpm-tools debug palette --console > palette.txt
mcpm-tools debug palette --json
```

## 输出模式

- **支持模式**：`tui`、`console`、`json`（**不支持 `tsv`**）。
- **默认模式**：终端（TTY）默认为 `tui`（当 `stderr` 非终端或 `TERM=dumb` 时自动退化为 `console`）；重定向（非 TTY）默认为 `console`（不受 `cli.toml` `[output] non_tty_format` 覆盖）。
- **模式门禁**：显式请求 `--tsv`（或通过 `--format` / `MCPM_FORMAT` 指定）时立即报错并以退出码 `2` 退出；在非终端或 `TERM=dumb` 环境下显式传入 `--tui` 同样以退出码 `2` 报错。
- **TUI**：交互式可滚动调色板预览。示例文字为对应的 `crossterm` 名称（例如 `Color::DarkGreen`、`Color::Green`、`Color::Reset`），列标题标明 `Attribute::Bold` 和 `Attribute::Dim`。窄终端改为逐行显示。使用方向键、`j`/`k`、`PageUp`/`PageDown`、`Home`/`End` 滚动，`q`、`Esc` 或 `Ctrl+C` 退出。
- **Console**：
  - **`Interactive`（TTY）**：打印对应的 `owo-colors` 表达式与样例（例如 `.green()`、`.green().bold()`、`.green().dimmed()`、`.default_color()`）以及当前激活 Console 与 TUI 方案的 `Active Theme Roles`（`NO_COLOR` 禁用 ANSI 着色）。
  - **`Plain`（非 TTY）**：输出无 ANSI 的诊断清单，包含 `color_status`、`styles`、全部 17 项 `colors` 映射（`console`、`owo`、`tui`、`progress`）及 `active_theme`（`console_scheme` 与 `tui_scheme` 角色色值）。
- **JSON**（`--json`）：顶层为 JSON **Object**：
  - `no_color`（`boolean`）、`stdout_color_enabled`（`boolean`）、`stderr_color_enabled`（`boolean`）、`terminal_light_background`（`boolean | null`，`--json` 下禁止 OSC 背景探测，恒为 `null`）
  - `styles`（`string[]`）：`["normal", "bold", "dim"]`
  - `colors`（共 17 项，按 ANSI 索引 `0..=16` 排列）：`index`、`console_name`、`owo_method`、`tui_name`、`progress_name`（`string | null`，索引 16 默认前景色为 `null`）、`bright`（`boolean`）、`is_default`（`boolean`）
  - `active_theme`（`object`）：`console_scheme`、`tui_scheme`、`console_roles`（`primary`、`secondary`、`important`、`normal`、`muted`、`warning`、`success`、`danger`）与 `tui_roles`（同 8 个角色外加 `selection_bg: string | null`）。

```json
{"no_color":false,"stdout_color_enabled":false,"stderr_color_enabled":false,"terminal_light_background":null,"styles":["normal","bold","dim"],"colors":[{"index":0,"console_name":"black","owo_method":".black()","tui_name":"Black","progress_name":"black","bright":false,"is_default":false}],"active_theme":{"console_scheme":"default_dark","tui_scheme":"default_dark","console_roles":{"primary":"Cyan","secondary":"Blue","important":"Grey","normal":"Grey","muted":"Grey","warning":"Yellow","success":"Green","danger":"Red"},"tui_roles":{"primary":"Cyan","secondary":"Blue","important":"Grey","normal":"Grey","muted":"Grey","warning":"Yellow","success":"Green","danger":"Red","selection_bg":"#303030"}}}
```

`NO_COLOR` 禁用颜色。默认前景色在 TUI 中为 `Color::Reset`，在 Console 中为 `.default_color()`，不固定为白色。全局输出选项与退出码见 [README](../../README.md)。
