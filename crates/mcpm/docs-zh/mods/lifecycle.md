# Mod 启停与删除（`enable`、`disable`、`remove`）

启用、禁用或安全删除目录中的外层 Mod 归档，并在修改磁盘前检查本次变更引发的新增依赖破坏与冲突。若要结合已登记服务端的 Loader 与运行环境执行同类操作，请参见[服务端 Mod 管理](../server/mods.md#mcpm-mods-enable)。

[English](../../docs/mods/lifecycle.md)

## `mcpm-tools mods enable`

将已禁用的 `.jar.disabled` 文件重命名为 `.jar` 使其生效，并在重命名前检查是否引入缺失前置、版本不兼容、互斥冲突或重复顶层 Mod ID。

```text
mcpm-tools mods enable [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod；未提供任何目标时以非零状态退出。详见[选择目标与空输入约定](README.md#选择目标与空输入约定)。 |
| `-d`, `--directory <PATH>` | 目标 Mod 目录，默认 `.`。 |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别与依赖检查的加载器；详见[Loader 选择](README.md#loader-选择)。 |
| `-f`, `--force` | 忽略检出的依赖影响继续执行，并在目标路径已有常规文件时允许覆盖。 |
| `-n`, `--dry-run` | 预览状态变更与检出的依赖影响，不修改磁盘文件。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出表头；Console 模式下忽略。 |
| `-p`, `--parallelism <COUNT>` | 依赖影响分析时的最大并发识别数。 |
| `--no-cache` / `--cache-dir <PATH>` | 控制只读元数据缓存行为；详见[只读元数据缓存](README.md#只读元数据缓存)。 |

### 示例

```sh
mcpm-tools mods enable sodium -d ./mods
mcpm-tools mods enable --file sodium-fabric.jar.disabled -d ./mods -n
mcpm-tools mods enable -a -d ./mods -f
mcpm-tools --raw mods enable sodium -d ./mods -H
```

### 行为说明

- 已处于 `.jar` 状态的目标幂等成功，状态记为 `already_enabled`。
- 启用前仅检查本次操作新引发的问题（包括自身缺失或版本不兼容的必选依赖、`breaks`/`conflicts` 互斥冲突以及同 `loader:modid` 重复顶层声明）。目录中原本已存在的无关坏包不会阻拦当前操作。
- 若目标 `.jar` 路径已存在常规文件，默认报错拒绝；仅显式传入 `-f` / `--force` 时才允许替换。在交互确认依赖影响时输入 `y` 仅放行依赖警告，不会启用文件覆盖。
- Raw 模式输出 4 列 TSV：`source_path`、`target_path`、`status`、`dry_run`，其中 `status` 为 `enabled` 或 `already_enabled`。

---

## `mcpm-tools mods disable`

将启用中的 `.jar` 文件重命名为 `.jar.disabled` 使其停用，并在重命名前检查剩余启用态 Mod 是否会因此失去必选前置依赖。

```text
mcpm-tools mods disable [OPTIONS] [INPUT]...
```

### 选项

选项与 `mcpm-tools mods enable` 完全一致。

### 示例

```sh
mcpm-tools mods disable sodium -d ./mods
mcpm-tools mods disable --modid iris -d ./mods -n
printf '%s\n' sodium iris | mcpm-tools mods disable -d ./mods --input modid -f
```

### 行为说明

- 已处于 `.jar.disabled` 状态的目标幂等成功，状态记为 `already_disabled`。
- 禁用前仅检查剩余仍处于启用态的 Mod 是否因本次操作失去必选前置依赖；目录中原本已存在的无关依赖问题不会阻拦当前操作。
- 若目标 `.jar.disabled` 路径已存在常规文件，默认报错拒绝，仅在显式传入 `-f` / `--force` 时替换。
- Raw 模式输出 4 列 TSV：`source_path`、`target_path`、`status`、`dry_run`，其中 `status` 为 `disabled` 或 `already_disabled`。

---

## `mcpm-tools mods remove`

安全删除目标目录中的外层 Mod 常规文件（含 `.jar` 与 `.jar.disabled`），别名 `rm`。删除过程不会改动任何 Mod 缓存条目。

```text
mcpm-tools mods remove [OPTIONS] [INPUT]...
mcpm-tools mods rm [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` / `--file` / `--modid` / `--name` / `-a`, `--all` / `--input <TYPE>` | 选择目标 Mod；未提供任何目标时以非零状态退出。 |
| `-d`, `--directory <PATH>` | 目标 Mod 目录，默认 `.`。 |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别与依赖检查的加载器。 |
| `-y`, `--yes` | 确认 `-a` / `--all` 清空全目录操作（Raw 或非交互模式下必需）。 |
| `-f`, `--force` | 忽略检出的依赖影响继续删除，并同时满足 `-a` / `--all` 确认。 |
| `-n`, `--dry-run` | 预览待删除文件与依赖影响，不删除任何文件。 |
| `-H`, `--headers` | 在 Raw TSV 模式下输出表头；Console 模式下忽略。 |
| `-p`, `--parallelism <COUNT>` | 依赖影响分析时的最大并发识别数。 |
| `--no-cache` / `--cache-dir <PATH>` | 控制只读元数据缓存行为。 |

### 示例

```sh
mcpm-tools mods remove sodium -d ./mods
mcpm-tools mods rm --file fabric-api.jar -d ./mods -n
mcpm-tools mods remove -a -d ./mods -y
mcpm-tools --raw mods rm sodium -d ./mods -H
```

### 行为说明

- 仅删除目标目录直属的常规 `.jar` 与 `.jar.disabled` 文件，绝不删除缓存目录中的任何对象。
- 仅删除 `.jar.disabled` 文件或通过 `-a` / `--all` 清空整个目录时，不触发依赖破坏拦截；删除部分启用态 `.jar` 时，检查剩余启用态 Mod 是否失去必选前置依赖。
- 使用 `-a` / `--all` 时，Console 模式会展示待删除文件数与总大小并询问确认；Raw 或非交互模式要求显式传入 `-y` / `--yes`（或 `-f` / `--force`）。
- Raw 模式输出 4 列 TSV：`path`、`filename`、`size`、`status`，其中 `status` 为 `removed` 或 `would_remove`。

---

## 共用安全边界与交互行为

### 依赖影响拦截与确认

- **Console 模式（交互终端）**：检出新增依赖影响或执行 `remove -a` 时，向 stderr 列出受影响项并在控制终端询问 `[y/N]`。确认后仅针对本次冻结的文件清单执行，防止确认期间新增的文件被误改或误删；取消时零修改并以非零状态退出。即使通过重定向 stdin 传入查询目标，交互确认也直接读写控制终端，互不干扰。
- **Raw 或非交互模式**：检出新增依赖影响时直接报错退出（非零状态码）并列出受影响依赖项；需显式传入 `-f` / `--force` 放行。
- **强制执行（`-f` / `--force`）**：跳过确认直接执行，并将被忽略的依赖影响以警告形式输出到 stderr，不污染 stdout。

### 外层归档保护与路径校验

- **拒绝隐式操作嵌套子 Mod**：按 `--modid`、`--name` 或位置参数匹配时，若仅命中外层 JAR 内部的嵌套子 Mod（外层顶层声明未命中），命令会拒绝隐式修改宿主归档，并在 stderr 列出所属外层文件名与提示显式使用 `--file <OUTER_JAR>`。
- **严格文件边界**：拒绝符号链接（含覆盖目标为符号链接的情况）、目录、特殊文件与目录外路径穿越，即使传入 `-f` / `--force` 也不会放行。
- **远程执行**：配合 `--ssh` 时，所有目标解析、依赖影响分析与文件操作均在远端主机执行，确认交互与结果渲染留在本机。
