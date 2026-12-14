# Mod 启停与删除（`enable`、`disable`、`remove`）

用于启用、禁用或安全删除目录中的外层 Mod 归档，并在修改磁盘前检查本次变更引发的新增依赖破坏与冲突。若要结合已登记服务端的加载器与运行环境执行同类操作，参见 [`mcpm mods` 启停与删除](../server/mods/lifecycle.md)。

[English](../../docs/mods/lifecycle.md)

---

## `mcpm-tools mods enable`

将已禁用的 `.jar.disabled` 文件重命名为 `.jar` 使其生效，并在修改前检查是否引入缺失前置、版本不兼容、互斥冲突或重复顶层 Mod ID。

```text
mcpm-tools mods enable [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项 |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | 分别按文件路径、精确 Mod ID 或精确显示名称匹配，可重复指定 |
| `-a`, `--all` | 选中目标目录中的全部 `.jar` 与 `.jar.disabled` 文件，与显式查询互斥 |
| `--input <TYPE>` | 控制 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |
| `-d`, `--directory <PATH>` | 目标 Mod 目录，默认 `.` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别与依赖检查的加载器（`forge`、`neoforge`、`fabric`） |
| `-f`, `--force` | 忽略检出的依赖影响继续执行，并在目标路径已有常规文件时允许替换 |
| `-n`, `--dry-run` | 预览状态变更与检出的依赖影响，不修改磁盘文件 |
| `-p`, `--parallelism <COUNT>` | 依赖影响分析时的最大并发识别数 |
| `--no-cache` / `--cache-dir <PATH>` | 控制只读元数据缓存行为，两者互斥 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 启用指定 Mod
mcpm-tools mods enable sodium -d ./mods

# 试运行预览启用结果与依赖影响
mcpm-tools mods enable --file sodium-fabric.jar.disabled -d ./mods -n

# 强制启用目录下全部已禁用 Mod
mcpm-tools mods enable -a -d ./mods -f

# 输出 JSON 报告
mcpm-tools mods enable sodium -d ./mods -n --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐文件输出状态行与汇总；检出依赖影响时在交互终端询问确认 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象（含正常应用、试运行与拦截明细） |

### 输出格式

#### Console

```text
Enabled sodium.jar.disabled -> sodium.jar
Already enabled fabric-api.jar

Enabled 1 mod(s). (1 already enabled)
```

传入 `-n` / `--dry-run` 时动作显示为 `Would enable` 与 `Dry run: would enable ...`。检出新增依赖影响时，交互终端向 `stderr` 列出受影响项并提示确认；非交互环境下输出明细与 `-f` 引导至 `stderr` 并以退出码 `1` 退出。

#### JSON

结构定义（`Problem` 定义见 [`mods check`](check.md#json)）：

```ts
type SetEnabledOutput = {
  action: "enable" | "disable";
  outcome: "applied" | "dry_run" | "blocked" | "nested_only_matches";
  directory: string | null;
  dry_run: boolean;
  blocked: boolean;
  items: {
    source_path: string;
    target_path: string;
    source_filename: string;
    target_filename: string;
    status: "enabled" | "disabled" | "already_enabled" | "already_disabled";
    overwrote_existing: boolean;
  }[];
  impacts: Problem[];
  ignored_impacts: Problem[];
  nested_only_matches: NestedOnlyMatch[];
};

type NestedOnlyMatch = {
  query: string;
  matches: {
    outer_filename: string;
    nested_source: string[];
  }[];
};
```

示例：

```json
{
  "action": "enable",
  "outcome": "applied",
  "directory": "/srv/mc/mods",
  "dry_run": false,
  "blocked": false,
  "items": [
    {
      "source_path": "/srv/mc/mods/sodium.jar.disabled",
      "target_path": "/srv/mc/mods/sodium.jar",
      "source_filename": "sodium.jar.disabled",
      "target_filename": "sodium.jar",
      "status": "enabled",
      "overwrote_existing": false
    }
  ],
  "impacts": [],
  "ignored_impacts": [],
  "nested_only_matches": []
}
```

### 备注

- **幂等状态**：已处于 `.jar` 状态的目标返回成功，状态记为 `already_enabled`。
- **增量依赖检查**：仅检查本次启用新引入的依赖缺失、版本不兼容、互斥冲突与重复顶层声明，目录中原有问题不影响当前操作。
- **目标文件替换与嵌套保护**：目标 `.jar` 已存在时需显式传 `-f` / `--force` 替换（交互确认依赖警告不启用文件替换）。若查询仅命中外层 JAR 内的嵌套子 Mod，需改用 `--file <OUTER_JAR>` 显式指定宿主归档；符号链接、目录与目录外路径穿越均无法作为操作目标。
- **退出码**：`applied` 与 `dry_run` 返回 `0`；`blocked` 与 `nested_only_matches` 输出完整结果并以退出码 `1` 退出。

---

## `mcpm-tools mods disable`

将启用中的 `.jar` 文件重命名为 `.jar.disabled` 使其停用，并在修改前检查剩余启用态 Mod 是否会因此失去必选前置依赖。

```text
mcpm-tools mods disable [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod，至少提供一项 |
| `-d`, `--directory <PATH>` | 目标 Mod 目录，默认 `.` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别与依赖检查的加载器 |
| `-f`, `--force` | 忽略检出的依赖影响继续执行，并允许替换已存在的同名 `.jar.disabled` 常规文件 |
| `-n`, `--dry-run` | 预览状态变更与检出的依赖影响，不修改磁盘文件 |
| `-p`, `--parallelism <COUNT>` | 依赖影响分析时的最大并发识别数 |
| `--no-cache` / `--cache-dir <PATH>` | 控制只读元数据缓存行为，两者互斥 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 禁用指定 Mod
mcpm-tools mods disable sodium -d ./mods

# 试运行预览禁用影响
mcpm-tools mods disable --modid iris -d ./mods -n

# 通过 stdin 批量按 Mod ID 强制禁用
printf '%s\n' sodium iris | mcpm-tools mods disable -d ./mods --input modid -f

# 输出 JSON 报告
mcpm-tools mods disable sodium -d ./mods --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐文件输出状态行与汇总；检出依赖影响时在交互终端询问确认 |
| `json` | `--json` / `--format json` | 输出单个 `SetEnabledOutput` JSON 对象 |

### 输出格式

#### Console

```text
Disabled sodium.jar -> sodium.jar.disabled

Disabled 1 mod(s). (0 already disabled)
```

#### JSON

与 [`enable`](#json) 使用相同的 `SetEnabledOutput` 结构（`action` 为 `"disable"`）：

```ts
type DisableOutput = SetEnabledOutput;
```

```json
{
  "action": "disable",
  "outcome": "applied",
  "directory": "/srv/mc/mods",
  "dry_run": false,
  "blocked": false,
  "items": [
    {
      "source_path": "/srv/mc/mods/sodium.jar",
      "target_path": "/srv/mc/mods/sodium.jar.disabled",
      "source_filename": "sodium.jar",
      "target_filename": "sodium.jar.disabled",
      "status": "disabled",
      "overwrote_existing": false
    }
  ],
  "impacts": [],
  "ignored_impacts": [],
  "nested_only_matches": []
}
```

### 备注

- **幂等状态**：已处于 `.jar.disabled` 状态的目标返回成功，状态记为 `already_disabled`。
- **增量依赖检查**：仅检查剩余启用态 Mod 是否因本次禁用失去必选前置依赖。其余文件边界与嵌套保护规则与 [`enable`](#mcpm-tools-mods-enable) 一致。

---

## `mcpm-tools mods remove`

安全删除目标目录直属的外层 Mod 常规文件（含 `.jar` 与 `.jar.disabled`，别名 `rm`），不改动任何 Mod 缓存条目。

```text
mcpm-tools mods remove [OPTIONS] [INPUT]...
mcpm-tools mods rm [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod，至少提供一项 |
| `-d`, `--directory <PATH>` | 目标 Mod 目录，默认 `.` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别与依赖检查的加载器 |
| `-y`, `--yes` | 确认 `-a` / `--all` 清空目录操作（非交互或 JSON 模式下必需） |
| `-f`, `--force` | 忽略检出的依赖影响继续删除，并同时确认 `-a` / `--all` |
| `-n`, `--dry-run` | 预览待删除文件与依赖影响，不删除任何文件 |
| `-p`, `--parallelism <COUNT>` | 依赖影响分析时的最大并发识别数 |
| `--no-cache` / `--cache-dir <PATH>` | 控制只读元数据缓存行为，两者互斥 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 安全删除指定 Mod
mcpm-tools mods remove sodium -d ./mods

# 试运行预览待删除文件与依赖影响
mcpm-tools mods rm --file fabric-api.jar -d ./mods -n

# 确认清空目录下全部 Mod 文件
mcpm-tools mods remove -a -d ./mods -y

# 以 JSON 预览删除结果
mcpm-tools mods rm sodium -d ./mods -n --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐文件展示删除状态、大小、启停状态与总大小汇总 |
| `json` | `--json` / `--format json` | 输出单个 JSON 对象（含 `requires_confirm_all` 与影响明细） |

### 输出格式

#### Console

```text
Removed sodium.jar (512.00KiB (524288 bytes), enabled)

Removed 1 mod file(s). (512.00KiB (524288 bytes))
```

传入 `-n` / `--dry-run` 时动作显示为 `Would remove` 与 `Dry run: would remove ...`。

#### JSON

结构定义（`Problem` 定义见 [`mods check`](check.md#json)，`NestedOnlyMatch` 定义见 [`enable`](#json)）：

```ts
type RemoveOutput = {
  action: "remove";
  outcome: "applied" | "dry_run" | "blocked" | "nested_only_matches";
  directory: string | null;
  dry_run: boolean;
  blocked: boolean;
  requires_confirm_all: boolean;
  items: {
    path: string;
    filename: string;
    size: number;
    enabled: boolean;
    status: "removed" | "would_remove";
  }[];
  impacts: Problem[];
  ignored_impacts: Problem[];
  nested_only_matches: NestedOnlyMatch[];
};
```

示例：

```json
{
  "action": "remove",
  "outcome": "applied",
  "directory": "/srv/mc/mods",
  "dry_run": false,
  "blocked": false,
  "requires_confirm_all": false,
  "items": [
    {
      "path": "/srv/mc/mods/sodium.jar",
      "filename": "sodium.jar",
      "size": 524288,
      "enabled": true,
      "status": "removed"
    }
  ],
  "impacts": [],
  "ignored_impacts": [],
  "nested_only_matches": []
}
```

### 备注

- **全目录删除确认**：使用 `-a` / `--all` 时，交互终端会显示待删除文件数与总大小并询问确认；非交互环境或 JSON 模式需要显式传入 `-y` / `--yes`（或 `-f` / `--force`）。
- **依赖检查触发范围**：删除部分启用态 `.jar` 时检查剩余启用态 Mod 是否失去必选前置依赖；仅删除 `.jar.disabled` 或通过 `-a` 清空整个目录时不触发依赖拦截。
- **缓存隔离与文件边界**：仅删除目标目录直属的常规 `.jar` 与 `.jar.disabled` 文件，缓存目录内容保持不变。
