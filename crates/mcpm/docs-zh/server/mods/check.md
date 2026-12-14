# 服务端依赖检查（`mcpm mods check`）

用于静态检查已登记服务端 `mods/` 目录中的 Mod 依赖健康状态，自动使用服务端声明的加载器与运行环境组件，检出缺失依赖、版本不兼容、冲突声明、重复顶层 Mod 与无法识别的归档。独立目录版本参见 [`mcpm-tools mods check`](../../mods/check.md)。

[English](../../../docs/server/mods/check.md)

---

## `mcpm mods check`

对已登记服务端执行静态依赖健康检查并通过退出码反馈结果。

```text
mcpm mods check [OPTIONS]
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `--external <LOADER:MODID[:VERSION]>` | 追加额外的外部运行组件，可重复指定；与服务端自动注入的运行组件合并 |
| `--include-disabled` | 将 `.jar.disabled` 文件一并纳入检查；默认仅检查启用的 `.jar` 文件 |
| `--allow-incomplete` | 将无法识别的归档视为警告，不因此返回非零退出码 |
| `-p`, `--parallelism <COUNT>` | 并发识别 Mod 文件的最大数量（正整数） |
| `--no-cache` | 跳过只读缓存，直接解析文件 |
| `-H`, `--headers` | 在 **TSV** 模式首行输出列名表头 |
| `--columns <COLUMNS>` / `--column <COLUMN>` | 选择 **TSV** 输出列（逗号分隔或重复指定） |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 检查当前或指定服务端的 Mod 依赖健康状态
mcpm mods check -s ./server

# 包含已禁用归档并跳过缓存
mcpm mods check -s ./server --include-disabled --no-cache -p 4

# 以带表头的 TSV 输出问题列表
mcpm mods check -s ./server --tsv -H

# 输出结构化 JSON 报告
mcpm mods check -s ./server --json

# 通过 SSH 检查远端服务端
mcpm --ssh 'ssh user@host' mods check -s /srv/minecraft
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、`--console` | 存在问题时输出问题树，无问题时输出状态行 |
| `tsv` | 重定向默认（受 `non_tty_format` 配置影响）、`--tsv` | 每条问题一行 7 列 TSV，无问题时不输出数据行 |
| `json` | `--json` / `--format json` | 输出单个 JSON 报告对象 |

### 输出格式

#### Console

```text
Check passed. No problems found.
```

检出问题时以缩进树展示问题项，并在 `stderr` 附带一行失败摘要。

#### TSV

共 7 列，默认全部输出：

```text
issue_kind	loader	modid	declared_by	relation_kind	version_req	candidate_state
missing_dependency	fabric	fabric-api	sodium	required	>=0.100.0	missing
```

| 列名 | 说明 |
| --- | --- |
| `issue_kind` | `duplicate_primary` / `missing_dependency` / `incompatible_version` / `unverified_dependency` / `conflict_detected` / `unverified_conflict` |
| `loader` | 所属加载器 ID |
| `modid` | 目标 Mod ID |
| `declared_by` | 声明来源 Mod ID；重复顶层 Mod 为空串 |
| `relation_kind` | `required` / `breaks` / `conflicts`；重复顶层 Mod 为空串 |
| `version_req` | 格式化后的版本约束；重复顶层 Mod 为空串 |
| `candidate_state` | `missing`、`duplicate_primary:<数量>`、`unmatched:<数量>`、`matched:<数量>` 或 `unknown:<数量>` |

#### JSON

结构定义（`VersionConstraint` 定义见 [`mcpm-tools mods info`](../../mods/info.md#json)）：

```ts
type ServerModsCheckOutput = {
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

- **自动环境注入**：自动根据服务端登记信息选择加载器，并注入服务端对应的 Minecraft 与 Loader 运行组件，无需手动重复声明 `--external`。
- **退出码**：无问题且全部扫描文件识别成功（或传入 `--allow-incomplete`）返回 `0`；检出问题或未允许的识别失败时输出完整报告并以退出码 `1` 退出。
