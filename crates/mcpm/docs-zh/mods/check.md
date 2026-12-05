# Mod 依赖检查

静态检查指定目录中的 Mod 依赖关系，检出缺失依赖、版本不兼容、冲突宣言、重复顶层 Mod 以及无法识别的归档，并通过退出码反馈健康状态。需要自动继承已登记服务端的 Loader 与运行环境时，参见[服务端 Mod 管理](../server/mods.md#mcpm-mods-check)。

[English](../../docs/mods/check.md)

## `mcpm-tools mods check`

对普通 Mod 目录或整合包目录执行静态依赖健康检查，适合在启动前排查问题或接入自动化脚本。

```text
mcpm-tools mods check [OPTIONS] [DIR]
```

### 参数

| 参数 | 说明 |
| --- | --- |
| `[DIR]` | 包含 Mod 文件的目录，默认 `.`。仅扫描该目录顶层，不递归进入子目录。 |

### 选项

| 选项 | 说明 |
| --- | --- |
| `-l`, `--loader <LOADER>` | 指定要识别的 Loader（`forge`、`neoforge`、`fabric`），可重复或用逗号分隔；省略时尝试全部受支持的 Loader。 |
| `-L`, `--loaders <LOADERS>` | 以逗号分隔的 Loader 列表，与 `--loader` 合并生效。 |
| `--no-cache` | 禁用默认的只读 Mod 缓存，直接解析文件。与 `--cache-dir` 互斥。 |
| `--cache-dir <PATH>` | 使用指定的已初始化缓存目录替代目标主机上的 `~/.mcpm/cache/mods`。 |
| `-p`, `--parallelism <COUNT>` | 并发识别 Mod 文件的最大数量，须为正整数；省略时使用运行配置中的默认值。 |
| `--external <LOADER:MODID[:VERSION]>` | 声明外部运行组件（例如 `fabric:minecraft:1.21.1`），可重复指定；省略版本时按标识直接匹配。 |
| `--include-disabled` | 将 `.jar.disabled` 文件一并纳入扫描与检查；默认仅扫描启用的 `.jar` 文件。 |
| `--allow-incomplete` | 存在无法识别的 Mod 文件时将其视为警告，不因此返回非零退出码。 |
| `-H`, `--headers` | 在 Raw 模式下输出 TSV 列名表头；Console 模式下忽略。 |
| `--ssh <COMMAND>` / `--ssh-daemon <PATH>` | 在远端主机上扫描目录并完成依赖分析，检查结果在本机展示。 |

### 示例

```sh
mcpm-tools mods check ./mods --loader fabric --external fabric:minecraft:1.21.1
mcpm-tools mods check ./mods -l neoforge --include-disabled -p 4
mcpm-tools mods check ./mods --allow-incomplete
mcpm-tools --raw mods check ./mods -l fabric -H
mcpm-tools --ssh 'ssh user@host' mods check /srv/pack/mods -l fabric
```

### 检查范围与问题类型

命令会收集以下问题：

- **缺失必需依赖（`missing_dependency`）**：某 Mod 声明了 `required` 依赖，但目录与 `--external` 中均无对应候选。
- **版本不兼容（`incompatible_version`）**：存在目标 Mod 候选，但没有候选满足声明的版本约束。
- **无法验证的必需依赖（`unverified_dependency`）**：版本或约束信息不足以完成判定。
- **冲突命中（`conflict_detected`）**：某 Mod 声明了 `breaks` 或 `conflicts`，且存在落入不兼容范围的候选。
- **无法验证的冲突（`unverified_conflict`）**：冲突声明存在目标候选，但无法确定是否落入不兼容范围。
- **重复顶层 Mod（`duplicate_primary`）**：同一 `(loader, modid)` 下出现多于一个顶层 Mod 声明。版本号相同也计为重复；内嵌 Mod 与 `--external` 外部组件不计入重复顶层 Mod。

`optional`、`recommended` 与 `suggested` 声明不作为检查失败项。对于每个依赖关系，只要同一目标下存在任一满足约束的候选，该依赖即视为满足。

### 退出码

| 状态 | 退出码 | 说明 |
| --- | --- | --- |
| 通过 | `0` | 未发现任何问题，且所有扫描文件均识别成功（或已传入 `--allow-incomplete`）。 |
| 未通过 | `1` | 发现至少一个依赖/冲突/重复问题，或存在识别失败且未传入 `--allow-incomplete`。同时向 stderr 输出问题数与识别失败数摘要。 |

扫描目录失败、参数无效或远端连接异常等执行错误同样以非零状态退出，并在 stderr 输出错误原因链。

## 共享行为

### 输出模式

- **Console（stdout 为终端）**：存在问题时输出彩色问题树；无问题时按识别完整性输出通过或警告状态行。存在失败项时，stderr 追加一行摘要。
- **Raw（`--raw` 或重定向 stdout）**：每条问题输出一行 7 列 TSV，顺序为：

```text
issue_kind	loader	modid	declared_by	relation_kind	version_req	candidate_state
```

各列含义如下：

| 列名 | 说明 |
| --- | --- |
| `issue_kind` | 问题类型：`duplicate_primary`、`missing_dependency`、`incompatible_version`、`unverified_dependency`、`conflict_detected`、`unverified_conflict`。 |
| `loader` | 所属 Loader 标识。 |
| `modid` | 目标 Mod ID（重复顶层 Mod 时为重复的 Mod ID）。 |
| `declared_by` | 声明该依赖或冲突的来源 Mod ID；重复顶层 Mod 时为空。 |
| `relation_kind` | 声明类别（`required`、`breaks`、`conflicts`）；重复顶层 Mod 时为空。 |
| `version_req` | 声明的版本约束；重复顶层 Mod 时为空。 |
| `candidate_state` | 目标候选状态：`missing`、`duplicate_primary:<数量>`、`unmatched:<数量>`、`matched:<数量>` 或 `unknown:<数量>`。 |

Raw 模式下无问题时不向 stdout 输出任何提示文字；若传入 `-H` / `--headers`，则仅输出表头行。

全局输出、颜色与日志开关见[通用选项](../README.md#通用选项)。
