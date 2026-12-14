# 服务端 Mod 启停与删除（`enable`、`disable`、`remove`）

用于启用、禁用或安全删除已登记服务端 `mods/` 目录中的外层 Mod 归档，自动结合服务端声明的加载器与运行环境组件检查新增依赖影响。独立目录版本参见 [`mcpm-tools mods` 启停与删除](../../mods/lifecycle.md)。

[English](../../../docs/server/mods/lifecycle.md)

---

## `mcpm mods enable`

将服务端 `mods/` 中的 `.jar.disabled` 文件重命名为 `.jar` 使其生效，并在修改前结合服务端运行环境检查是否引入缺失前置、版本不兼容、互斥冲突或重复顶层 Mod ID。

```text
mcpm mods enable [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项 |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | 分别按相对 `mods/` 路径（接受 `mods/` 前缀）、精确 Mod ID 或精确显示名称匹配，可重复指定 |
| `-a`, `--all` | 选中服务端 `mods/` 中的全部 `.jar` 与 `.jar.disabled` 文件，与显式查询互斥 |
| `--input <TYPE>` | 控制 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |
| `-f`, `--force` | 忽略检出的依赖影响继续执行，并允许替换目标路径已存在的同名常规文件 |
| `-n`, `--dry-run` | 预览状态变更与检出的依赖影响，不修改磁盘文件 |
| `-p`, `--parallelism <COUNT>` | 依赖影响分析时的最大并发识别数 |
| `--no-cache` | 跳过只读缓存，直接解析归档 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 启用服务端中的指定 Mod
mcpm mods enable -s ./server sodium

# 试运行预览启用变更与依赖影响
mcpm mods enable -s ./server --file sodium-fabric.jar.disabled -n

# 强制启用全部已禁用 Mod 并输出 JSON
mcpm mods enable -s ./server -a -f --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐文件输出状态行与汇总；检出依赖影响时在交互终端询问确认 |
| `json` | `--json` / `--format json` | 输出单个 `SetEnabledOutput` JSON 对象 |

### 输出格式

#### Console

```text
Enabled sodium-fabric.jar.disabled -> sodium-fabric.jar

Enabled 1 mod(s). (0 already enabled)
```

#### JSON

结构定义（`Problem` 定义见 [`mcpm mods check`](check.md#json)）：

```ts
type ServerSetEnabledOutput = {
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
  "directory": "/srv/server/mods",
  "dry_run": false,
  "blocked": false,
  "items": [
    {
      "source_path": "/srv/server/mods/sodium-fabric.jar.disabled",
      "target_path": "/srv/server/mods/sodium-fabric.jar",
      "source_filename": "sodium-fabric.jar.disabled",
      "target_filename": "sodium-fabric.jar",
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

- **增量依赖检查**：自动注入服务端声明的加载器与运行组件（Minecraft 与 Loader 版本），仅拦截本次操作新引发的问题。
- **幂等与安全边界**：已启用目标记为 `already_enabled`；仅命中嵌套子 Mod 时需改用 `--file <OUTER_JAR>` 显式指定外层归档。`blocked` 与 `nested_only_matches` 以退出码 `1` 退出。

---

## `mcpm mods disable`

将服务端 `mods/` 中的 `.jar` 文件重命名为 `.jar.disabled` 使其停用，并在修改前检查剩余启用态 Mod 是否会因此失去必选前置依赖。

```text
mcpm mods disable [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod，至少提供一项 |
| `-f`, `--force` | 忽略检出的依赖影响继续执行，并允许替换已存在的同名 `.jar.disabled` 常规文件 |
| `-n`, `--dry-run` | 预览状态变更与检出的依赖影响，不修改磁盘文件 |
| `-p`, `--parallelism <COUNT>` | 依赖影响分析时的最大并发识别数 |
| `--no-cache` | 跳过只读缓存，直接解析归档 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 禁用指定 Mod
mcpm mods disable -s ./server sodium

# 试运行预览禁用影响
mcpm mods disable -s ./server --modid iris -n

# 通过 stdin 按 Mod ID 批量强制禁用
printf '%s\n' sodium iris | mcpm mods disable -s ./server --input modid -f
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐文件输出状态行与汇总；检出依赖影响时在交互终端询问确认 |
| `json` | `--json` / `--format json` | 输出单个 `ServerSetEnabledOutput` JSON 对象（`action` 为 `"disable"`） |

### 输出格式

#### Console

```text
Disabled sodium-fabric.jar -> sodium-fabric.jar.disabled

Disabled 1 mod(s). (0 already disabled)
```

#### JSON

与 [`enable`](#json) 使用相同的 `ServerSetEnabledOutput` 结构：

```ts
type ServerDisableOutput = ServerSetEnabledOutput;
```

```json
{
  "action": "disable",
  "outcome": "applied",
  "directory": "/srv/server/mods",
  "dry_run": false,
  "blocked": false,
  "items": [
    {
      "source_path": "/srv/server/mods/sodium-fabric.jar",
      "target_path": "/srv/server/mods/sodium-fabric.jar.disabled",
      "source_filename": "sodium-fabric.jar",
      "target_filename": "sodium-fabric.jar.disabled",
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

- **幂等状态与影响检查**：已禁用目标记为 `already_disabled`；仅拦截剩余启用态 Mod 因本次禁用新失去的必选前置依赖。

---

## `mcpm mods remove`

安全删除服务端 `mods/` 目录直属的外层 Mod 常规文件（含 `.jar` 与 `.jar.disabled`，别名 `rm`），不改动 Mod 缓存条目。

```text
mcpm mods remove [OPTIONS] [INPUT]...
mcpm mods rm [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod，至少提供一项 |
| `-y`, `--yes` | 确认 `-a` / `--all` 清空目录操作（非交互或 JSON 模式下必需） |
| `-f`, `--force` | 忽略检出的依赖影响继续删除，并同时确认 `-a` / `--all` |
| `-n`, `--dry-run` | 预览待删除文件与依赖影响，不删除任何文件 |
| `-p`, `--parallelism <COUNT>` | 依赖影响分析时的最大并发识别数 |
| `--no-cache` | 跳过只读缓存，直接解析归档 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 删除指定 Mod
mcpm mods remove -s ./server sodium

# 试运行预览删除结果并输出 JSON
mcpm mods rm -s ./server --file fabric-api.jar -n --json

# 确认清空服务端 mods/ 目录下全部 Mod
mcpm mods remove -s ./server -a -y
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐文件展示删除状态、大小、启停状态与总大小汇总 |
| `json` | `--json` / `--format json` | 输出单个 `ServerRemoveOutput` JSON 对象 |

### 输出格式

#### Console

```text
Removed sodium.jar (512.00KiB (524288 bytes), enabled)

Removed 1 mod file(s). (512.00KiB (524288 bytes))
```

#### JSON

结构定义（`Problem` 见 [`mcpm mods check`](check.md#json)，`NestedOnlyMatch` 见 [`enable`](#json)）：

```ts
type ServerRemoveOutput = {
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
  "directory": "/srv/server/mods",
  "dry_run": false,
  "blocked": false,
  "requires_confirm_all": false,
  "items": [
    {
      "path": "/srv/server/mods/sodium.jar",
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

- **全目录确认与依赖检查**：删除部分启用态 `.jar` 时自动结合服务端运行环境检查剩余 Mod 的必选依赖；仅删除 `.jar.disabled` 或通过 `-a` 清空目录时不触发依赖拦截。使用 `-a` / `--all` 在非交互或 JSON 模式下需显式传入 `-y` / `--yes`（或 `-f` / `--force`）。
