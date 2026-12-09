# 服务端 Mod 详情（`mcpm mods info`）

用于查看已登记服务端 `mods/` 目录中选中 Mod 文件的详细元数据、启用状态、嵌套声明与依赖列表。独立目录版本参见 [`mcpm-tools mods info`](../../mods/info.md)。

[English](../../../docs/server/mods/info.md)

---

## `mcpm mods info`

按服务端声明的加载器解析选中 Mod 文件，输出完整的元数据、嵌套归档条目与依赖约束。

```text
mcpm mods info [OPTIONS] [INPUT]...
```

### 选项

| 选项 | 说明 |
| --- | --- |
| `-s`, `--server <PATH>` | 已登记的服务端目录或 Remote 工作区，默认 `.` |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项 |
| `--file <FILE>` / `--modid <MODID>` / `--name <NAME>` | 分别按相对 `mods/` 路径（接受 `mods/` 前缀）、精确 Mod ID 或精确显示名称匹配，可重复指定 |
| `-a`, `--all` | 检查服务端 `mods/` 中的全部 `.jar` 与 `.jar.disabled` 文件，与显式查询互斥 |
| `--input <TYPE>` | 控制 stdin 每行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name` |
| `-p`, `--parallelism <COUNT>` | `-a` 与按 Mod ID / 名称建立索引时的并发读取数，默认 `10` |
| `--no-cache` | 跳过只读缓存，直接解析归档 |

全局选项见 [总览](../../README.md)。

### 示例

```sh
# 按 Mod ID 查看服务端中指定 Mod 的元数据
mcpm mods info -s ./server --modid create

# 查看服务端全部 Mod 的结构化大纲
mcpm mods info -s ./server -a

# 输出 JSON 数组并提取所有文件路径
mcpm mods info -s ./server -a --json | jq -r '.[].path'

# 通过 SSH 在远端服务端查询
mcpm --ssh 'ssh user@host' mods info -s /srv/minecraft --modid sodium
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 逐文件按加载器与嵌套声明缩进展示元数据与依赖列表 |
| `json` | `--json` / `--format json` | 输出逐文件完整元数据 JSON 数组 |

### 输出格式

#### Console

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

#### JSON

结构定义（`VersionConstraint` 完整递归定义见 [`mcpm-tools mods info`](../../mods/info.md#json)）：

```ts
type ServerModsInfoOutput = InfoFile[];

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
        dependencies: {
          kind: "required" | "optional" | "recommended" | "suggested" | "breaks" | "conflicts";
          id: string;
          version_requirement: VersionConstraint;
          side: "client" | "server" | "both" | null;
          ordering: "none" | "before_target" | "after_target" | null;
          reason: string | null;
        }[];
      };
      source: string[];
    }[];
  }[];
  failed_loaders: string[];
};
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

- **空输入与失败处理**：至少需提供一项目标或传入 `-a` / `--all`；单个文件解析失败时继续输出其余文件的可用结果，最终以退出码 `1` 退出。
- **表格查询替代**：如需扁平表格输出，请使用 [`mcpm mods list --tsv`](list.md) 或 [`mcpm mods deps --tsv`](deps.md)。
