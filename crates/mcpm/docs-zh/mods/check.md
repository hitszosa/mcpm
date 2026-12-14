# 依赖检查（`mcpm-tools mods check`）

用于静态检查目录中 Mod 的依赖关系，检出缺失依赖、版本不兼容、冲突声明、重复顶层 Mod 以及无法识别的归档，并通过退出码反馈健康状态。需要自动继承已登记服务端的加载器与运行环境时，参见 [`mcpm mods check`](../server/mods/check.md)。

[English](../../docs/mods/check.md)

---

## `mcpm-tools mods check`

扫描指定目录中的 Mod 文件并执行静态依赖健康检查，适合在启动前排查问题或集成至自动化校验流程。

```text
mcpm-tools mods check [OPTIONS] [DIR]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[DIR]` | 包含 Mod 文件的目录，默认 `.`；仅扫描该目录顶层 |
| `-l`, `--loader <LOADER>` | 限制参与识别的加载器（`forge`、`neoforge`、`fabric`），可逗号分隔或重复指定 |
| `-L`, `--loaders <LOADERS>` | 逗号分隔的加载器列表，与 `--loader` 取并集 |
| `--external <LOADER:MODID[:VERSION]>` | 声明外部运行组件（如 `fabric:minecraft:1.21.1`），可重复指定；省略版本时按标识直接匹配 |
| `--include-disabled` | 将 `.jar.disabled` 文件一并纳入检查；默认仅检查启用的 `.jar` 文件 |
| `--allow-incomplete` | 将无法识别的归档视为警告，不因此返回非零退出码 |
| `-p`, `--parallelism <COUNT>` | 并发识别 Mod 文件的最大数量（正整数） |
| `--no-cache` | 跳过只读缓存，直接解析文件；与 `--cache-dir` 互斥 |
| `--cache-dir <PATH>` | 使用指定的已初始化缓存目录替代 `~/.mcpm/cache/mods` |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLUMNS>` | 选择 **TSV** 输出列（逗号分隔），可与 `--column` 叠加 |
| `--column <COLUMN>` | 选择单个 **TSV** 输出列，可重复指定 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 检查 Fabric Mod 目录并声明 Minecraft 运行版本
mcpm-tools mods check ./mods --loader fabric --external fabric:minecraft:1.21.1

# 同时包含已禁用的归档并限制并发数
mcpm-tools mods check ./mods -l neoforge --include-disabled -p 4

# 允许存在未识别归档时仍返回 0
mcpm-tools mods check ./mods --allow-incomplete

# 以带表头的 TSV 输出检出的问题
mcpm-tools mods check ./mods -l fabric --tsv -H

# 输出结构化 JSON 报告
mcpm-tools mods check ./mods -l fabric --json

# 通过 SSH 在远端主机执行检查
mcpm-tools --ssh 'ssh user@host' mods check /srv/pack/mods -l fabric
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 存在问题时输出问题树，无问题时输出状态行 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 每条问题输出一行 7 列 TSV，无问题时不输出数据行 |
| `json` | `--json` / `--format json` | 输出单个 JSON 报告对象 |

### 输出格式

#### Console

检查通过时输出状态行：

```text
Check passed. No problems found.
```

检出问题时以树形结构列出问题项，并在 `stderr` 附带一行失败摘要；重定向下带匹配判定的候选附带 `[matched]`、`[unmatched]` 或 `[unknown]` 标记：

```text
[fabric:iris]@1.8.0
└─── (required)[sodium] [no candidate] >=0.6.0
```

#### TSV

共 7 列，默认全部输出，可通过 `--columns` / `--column` 筛选：

```text
issue_kind	loader	modid	declared_by	relation_kind	version_req	candidate_state
missing_dependency	fabric	sodium	iris	required	>=0.6.0	missing
duplicate_primary	fabric	isolated				duplicate_primary:2
```

| 列名 | 说明 |
| --- | --- |
| `issue_kind` | 问题类型：`duplicate_primary` / `missing_dependency` / `incompatible_version` / `unverified_dependency` / `conflict_detected` / `unverified_conflict` |
| `loader` | 所属加载器 ID |
| `modid` | 目标 Mod ID（重复顶层 Mod 时为重复的 Mod ID） |
| `declared_by` | 声明该依赖或冲突的来源 Mod ID；重复顶层 Mod 为空串 |
| `relation_kind` | 声明类别（`required` / `breaks` / `conflicts`）；重复顶层 Mod 为空串 |
| `version_req` | 格式化后的版本约束；重复顶层 Mod 为空串 |
| `candidate_state` | 候选状态：`missing`、`duplicate_primary:<数量>`、`unmatched:<数量>`、`matched:<数量>` 或 `unknown:<数量>` |

#### JSON

结构定义（`VersionConstraint` 定义见 [`mods info`](info.md#json)）：

```ts
type CheckOutput = {
  passed: boolean;
  allow_incomplete: boolean;
  identification_failures: number;
  issues: Problem[];
};

type Problem = {
  kind:
    | "duplicate_primary"
    | "missing_dependency"
    | "incompatible_version"
    | "unverified_dependency"
    | "conflict_detected"
    | "unverified_conflict";
  loader: string;
  modid: string;
  declared_by: string | null;
  relation_kind:
    | "required"
    | "optional"
    | "recommended"
    | "suggested"
    | "breaks"
    | "conflicts"
    | null;
  version_requirement: VersionConstraint | null;
  candidate_state:
    | { kind: "missing" }
    | { kind: "primary_duplicates"; count: number }
    | { kind: "unmatched"; candidates: number }
    | { kind: "matched"; candidates: number }
    | { kind: "unknown"; candidates: number };
};
```

示例：

```json
{
  "passed": false,
  "allow_incomplete": false,
  "identification_failures": 0,
  "issues": [
    {
      "kind": "missing_dependency",
      "loader": "fabric",
      "modid": "fabric-api",
      "declared_by": "sodium",
      "relation_kind": "required",
      "version_requirement": {
        "type": "compare",
        "value": {
          "operator": "greater_or_equal",
          "version": "0.100.0"
        }
      },
      "candidate_state": {
        "kind": "missing"
      }
    }
  ]
}
```

### 备注

- **检查范围**：检出 `required` 缺失/不兼容/无法验证、`breaks` 与 `conflicts` 命中/无法验证，以及同一 `(loader, modid)` 出现多个顶层声明的 `duplicate_primary`（内嵌 Mod 与 `--external` 不计入重复顶层 Mod）。`optional`、`recommended` 与 `suggested` 不作为失败项；同一依赖目标只要存在任一满足约束的候选即视为满足。
- **退出码**：无问题且全部扫描文件识别成功（或传入 `--allow-incomplete`）返回 `0`；存在问题或未允许的识别失败时在 `stdout` 输出完整报告并以退出码 `1` 退出；参数非法或模式不匹配返回 `2`。
