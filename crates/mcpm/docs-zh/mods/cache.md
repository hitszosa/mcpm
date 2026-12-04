# `mcpm-tools mods cache`

显式导入选中的 Mod 归档到内容缓存，并按需计算与保存加载器元数据（`meta`）及远程来源匹配摘要（`ident`）。

[English](../../docs/mods/cache.md)

## 命令形式

```text
mcpm-tools mods cache [OPTIONS] [INPUT]...
```

## 参数与选项

| 选项 | 说明 |
| --- | --- |
| `[INPUT]...` | 目标 Mod 查询，依次按文件名、精确 Mod ID、精确显示名称匹配；重定向 stdin 每行追加一项。 |
| `--file <FILE>` | 仅按文件路径选择；可重复指定。 |
| `--modid <MODID>` | 仅按精确 Mod ID 选择；可重复指定。 |
| `--name <NAME>` | 仅按精确显示名称选择；可重复指定。 |
| `-a`, `--all` | 选中目标目录中的全部 `.jar` 与 `.jar.disabled` 文件；与查询参数互斥。 |
| `--input <TYPE>` | 控制 stdin 行的解释方式：`unspecified`（默认）、`file`、`modid` 或 `name`。 |
| `-d`, `--directory <PATH>` | 相对文件名、`modid` / `name` 查找及 `--all` 的源目录，默认 `.`。 |
| `--cache-dir <PATH>` | 指定已初始化的目标缓存目录；省略时使用 `~/.mcpm/cache/mods`（不存在或为空时自动初始化）。 |
| `--mode <MODE>` | 新增对象的导入方式：`copy`（默认，复制）、`hard-link`（要求硬链接）、`prefer-hard-link`（优先硬链接，不支持时回退复制）。 |
| `--metas <METAS>` / `--meta <META>` | 选择要生成的元数据类别：`meta`（加载器元数据）、`ident`（远程来源匹配）；默认两类全选，显式指定覆盖默认值。 |
| `--no-metas` | 仅导入归档内容，不计算任何元数据；与 `--metas`、`--meta` 互斥。 |
| `--sources <SOURCES>` / `--source <SOURCE>` | 选择 `ident` 阶段查询的远程来源（默认 `modrinth,curseforge`；支持 `curseforge@KEY`）。 |
| `-l`, `--loader <LOADER>` / `-L`, `--loaders <LOADERS>` | 限制 `meta` 阶段识别的加载器（`forge`、`neoforge`、`fabric`）。 |
| `-f`, `--force` | 强制重新识别所选类别，即使已有有效缓存结果。 |
| `-p`, `--parallelism <COUNT>` | 并发扫描、导入与识别的最大文件数，默认 `10`。 |
| `--details` | 在 Console 模式下输出逐文件详情；Raw 模式始终输出逐文件 JSON。 |

## 示例

```sh
# 缓存整个目录的 Mod 内容、加载器元数据与来源识别结果
mcpm-tools mods cache -d ./mods -a -p 4

# 仅缓存加载器元数据，不访问远程来源
mcpm-tools mods cache -d ./mods -a --metas meta

# 强制刷新指定 Mod 的 Modrinth 来源识别
mcpm-tools mods cache ./mods/sodium.jar --meta ident --source modrinth -f

# 通过 SSH 在远端主机上缓存 Mod
mcpm-tools --ssh 'ssh user@host' mods cache -d /srv/mods -a --details
```

## 缓存与去重行为

- **整包存储与去重**：即使按嵌套 Mod 的 ID 或名称命中，也会导入完整的外层 JAR。缓存对象按文件内容 BLAKE3 哈希去重；已有对象直接复用，不替换原有文件或改变其链接关系。
- **硬链接保护**：使用 `hard-link` 或 `prefer-hard-link` 导入新对象时，缓存会为对象启用写保护，源文件与之共享写保护；需要修改源文件时应替换文件名而非原地覆盖。
- **独立刷新与复用**：`meta` 与 `ident` 分别独立存储与复用。若所有请求结果均已命中缓存且未传 `-f` / `--force`，命令无需发起网络请求。远程来源仅持久化验证通过的匹配，未匹配属于正常完成且不写入缓存；加载器成功解析但未识别的结果会写入缓存以加速后续查询。
- **远程执行**：配合 `--ssh` 时，文件路径解析、缓存读写、远程来源请求与 API Key 均在目标主机上执行。

## 输出模式与错误处理

- **Console 模式（终端默认）**：按导入、加载器元数据、来源识别三个阶段分别展示进度条与完成提示，末尾打印文件数、新增/复用对象数及失败统计。传入 `--details` 追加逐文件记录。
- **Raw 模式（`--raw` 或 stdout 重定向）**：按选择顺序每选中文件输出一行 JSON（包含路径、缓存 ID、状态与各来源识别结果），不输出汇总行。
- **空输入与失败策略**：未提供任何选择目标且未传 `-a` / `--all` 时，向 stderr 提示用法并以非零状态退出。单文件失败后继续处理其余文件，已完成的写入与有效匹配予以保留，命令最终以非零状态退出。

## 共用行为

目标选择、Loader 选择与 SSH 执行规则见 [Mod 命令族概览](README.md#共用行为)。
