# 服务端远程 Mod 来源（`mcpm mods source`）

`mcpm mods source` 结合已登记服务端的 Minecraft 版本、加载器与 `mods/` 目录，在 Modrinth、CurseForge 等远程平台搜索兼容项目、浏览发布文件、下载归档以及按内容识别服务端 Mod。若要直接安装到服务端 `mods/` 目录，参见 [`mcpm mods install`](../install.md)；通用 `sources.toml` 配置格式、搜索表达式语法与镜像路由规则见 [独立远程来源总览](../../../mods/source/README.md)。

[English](../../../../docs/server/mods/source/README.md)

## 命令总览

```text
mcpm mods source <COMMAND> [OPTIONS]
```

| 命令 | 用途 | 文档 |
| --- | --- | --- |
| `search` | 以服务端 Minecraft 版本与加载器为默认条件搜索远程项目 | [搜索项目](search.md) |
| `files`（`file`） | 以服务端版本与加载器为默认条件浏览项目发布文件 | [发布文件](files.md) |
| `download` | 以服务端版本与加载器为默认条件下载 Mod 归档到指定目录或文件 | [下载归档](download.md) |
| `identify` | 按文件内容摘要识别服务端 `mods/` 中选中 Mod 的远程项目与文件 | [内容识别](identify.md) |

全部子命令均支持 `-s` / `--server <PATH>` 指定已登记的服务端目录或 Remote 工作区（默认 `.`），且要求目标服务端已声明受支持的 Mod 加载器（`fabric`、`forge`、`neoforge`）。

## 服务端兼容性默认值规则

`search`、`files` 与 `download` 自动读取已登记服务端的 Minecraft 版本与加载器作为默认兼容性筛选条件：

| 场景 | 生效规则 |
| --- | --- |
| 默认调用 | 同时带入服务端的 Minecraft 版本与加载器 |
| 显式传入 `-g` 或 `-l` | 仅覆盖对应的那一项默认值，另一项仍沿用服务端配置 |
| 传入 `--all-versions` | 关闭自动带入的两项服务端默认筛选；显式传入的 `-g`、`-l` 或搜索表达式字段依然生效 |
| 在 `search` 表达式中使用 `@version *` / `@loader *` | 单独清除对应字段的筛选条件（含 CLI 选项与服务端默认值） |

## 常见使用流

```sh
# 按服务端版本与加载器搜索兼容 Mod
mcpm mods source search create -s ./my-server

# 查看指定项目的兼容发布文件
mcpm mods source files sodium -s ./my-server

# 识别服务端 mods/ 目录中所有已安装归档的远程来源
mcpm mods source identify -s ./my-server -a --tsv -H
```

## 远端执行

当目标为已登记的 Remote 工作区或显式传入 `--ssh` 时，服务端元数据读取、Mod 选择、文件读写、缓存查询、远程平台请求与下载校验均在远端主机执行，交互式 TUI 与渲染输出保留在本机。
