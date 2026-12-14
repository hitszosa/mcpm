# Mod 详情（`mcpm-tools mods info`）

用于查看一个或多个 Mod 文件的元数据、启用状态、嵌套归档声明与依赖列表。若要针对已登记服务端查询，参见 [`mcpm mods info`](../server/mods/info.md)。

[English](../../docs/mods/info.md)

---

## `mcpm-tools mods info`

按路径、Mod ID、显示名称或 `-a` / `--all` 选中 Mod 文件，输出完整的加载器声明、嵌套归档条目与依赖约束。

```text
mcpm-tools mods info [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项 |
| `--file <FILE>` | 仅按文件路径匹配，可重复指定 |
| `--modid <MODID>` | 仅按精确 Mod ID 匹配，可重复指定 |
| `--name <NAME>` | 仅按精确显示名称匹配，可重复指定 |
| `-a`, `--all` | 检查目标目录中的全部 `.jar` 与 `.jar.disabled` 文件，与显式查询互斥 |
| `--input <TYPE>` | 控制 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |
| `-d`, `--directory <PATH>` | 相对文件名、`modid` / `name` 查找及 `-a` 的目标目录，默认 `.` |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制参与识别的加载器（`forge`、`neoforge`、`fabric`） |
| `-p`, `--parallelism <COUNT>` | `-a` 与按 Mod ID / 名称建立索引时的并发读取数，默认 `10` |
| `--no-cache` | 跳过只读缓存，直接解析归档 |
| `--cache-dir <PATH>` | 使用指定的已初始化缓存目录，与 `--no-cache` 互斥 |

全局选项见 [总览](../README.md)。

### 示例

```sh
# 查看单个 Mod 文件的完整元数据
mcpm-tools mods info ./mods/sodium.jar

# 在指定目录按 Mod ID 查询
mcpm-tools mods info -d ./mods --modid fabric-api -l fabric

# 输出目录下全部 Mod 的 JSON 数组并提取 ID 与版本
mcpm-tools mods info -d ./mods -a --json | jq -r '.[].metadata[].records[].info | "\(.modid)\t\(.version)"'

# 通过 SSH 在远端主机查询
mcpm-tools --ssh 'ssh user@host' mods info -d /srv/mods --modid create
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐文件按加载器与嵌套声明缩进展示元数据与依赖列表 |
| `json` | `--json` / `--format json` | 输出逐文件完整元数据 JSON 数组 |

### 输出格式

#### Console

逐文件展示路径、启用状态、可选识别失败提示、加载器声明及依赖条目；多个文件以空行分隔，末尾附带过滤计数与缓存命中摘要：

```text
File: mods/sodium.jar
Status: enabled

Loader: Fabric
  Name: Sodium
  ID: sodium
  Version: 0.6.0
  Source: mods/sodium.jar
  Dependencies:
    required: minecraft: >=1.21.1
    required: fabric-api: >=0.100.0 [side=client]
```

若部分加载器识别失败，文件头部附带 `Identification: incomplete (failed loaders: ...)` 提示；即使 `metadata` 为空，只要存在 `failed_loaders` 仍会输出该文件块。

#### JSON

结构定义：

```ts
type InfoOutput = InfoFile[];

type InfoFile = {
  path: string;
  filename: string;
  enabled: boolean;
  metadata: {
    loader: string;
    loader_name: string;
    records: {
      info: {
        name: string;
        modid: string;
        version: string;
        dependencies: Dependency[];
      };
      source: string[];
    }[];
  }[];
  failed_loaders: string[];
};

type Dependency = {
  kind: "required" | "optional" | "recommended" | "suggested" | "breaks" | "conflicts";
  id: string;
  version_requirement: VersionConstraint;
  side: "client" | "server" | "both" | null;
  ordering: "none" | "before_target" | "after_target" | null;
  reason: string | null;
};

type VersionConstraint =
  | { type: "any" }
  | {
      type: "compare";
      value: {
        operator:
          | "equal"
          | "not_equal"
          | "greater"
          | "greater_or_equal"
          | "less"
          | "less_or_equal";
        version: string;
      };
    }
  | { type: "wildcard"; value: string }
  | { type: "caret"; value: string }
  | { type: "tilde"; value: string }
  | { type: "recommended"; value: string }
  | { type: "all"; value: VersionConstraint[] }
  | { type: "any_of"; value: VersionConstraint[] };
```

示例：

```json
[
  {
    "path": "mods/sodium.jar",
    "filename": "sodium.jar",
    "enabled": true,
    "metadata": [
      {
        "loader": "fabric",
        "loader_name": "Fabric",
        "records": [
          {
            "info": {
              "name": "Sodium",
              "modid": "sodium",
              "version": "0.6.0",
              "dependencies": [
                {
                  "kind": "required",
                  "id": "minecraft",
                  "version_requirement": {
                    "type": "compare",
                    "value": {
                      "operator": "greater_or_equal",
                      "version": "1.21.1"
                    }
                  },
                  "side": null,
                  "ordering": null,
                  "reason": null
                }
              ]
            },
            "source": []
          }
        ]
      }
    ],
    "failed_loaders": []
  }
]
```

### 备注

- **空输入处理**：至少需通过参数、显式选项、非空 stdin 或 `-a` / `--all` 指定一项目标，缺少目标时输出用法提示并以退出码 `1` 退出。
- **未识别文件规则**：未限定加载器时，全部加载器均无法识别的文件视为失败；限定 `-l` / `-L` 时，未被所选加载器识别且无解析错误的文件计为过滤忽略。
- **部分失败处理**：单个文件或加载器失败时继续处理其余目标并输出可用结果，最终以退出码 `1` 退出；需要表格视图时请使用 [`mods list --tsv`](list.md) 或 [`mods deps --tsv`](deps.md)。
