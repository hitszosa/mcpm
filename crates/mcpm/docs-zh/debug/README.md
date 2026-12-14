# Debug 命令族

`debug` 命令族提供诊断、帮助导出、终端调色板预览、并发锁调试与安装完整性校验工具。通用术语、全局选项与输出模式说明见 [总览](../README.md)。

[English](../../docs/debug/README.md)

## 命令入口

以下三种入口提供相同的 `debug` 子命令，本目录文档以 `mcpm debug` 为例：

| 入口 | 形式 |
| --- | --- |
| `mcpm` | `mcpm debug <命令>` |
| `mcpm-server` | `mcpm-server debug <命令>` |
| `mcpm-tools` | `mcpm-tools debug <命令>` |

全局输出选项（`--format` / `--tui` / `--console` / `--tsv` / `--json`）与 `--log-level` 适用于全部 `debug` 命令，各命令开放的输出模式见对应文档。

## 命令总览

| 命令 | 用途 | 远端 `--ssh` | 文档 |
| --- | --- | --- | --- |
| `debug hello` | 输出当前版本信息与常用服务端操作速览 | 仅本机 | [欢迎与速览](hello.md) |
| `debug palette` | 预览终端 16 色、默认前景色及当前激活的主题语义角色映射 | 仅本机 | [调色板预览](palette.md) |
| `debug all-help` | 递归导出当前可执行文件的完整命令树帮助 | 仅本机 | [递归命令帮助](all-help.md) |
| `debug lock server` | 获取并持有服务端文件锁用于并发调试，按 `Ctrl+C` 释放 | 支持 | [并发锁调试](lock.md) |
| `debug validate` | 按发行清单校验当前安装目录及全部文件的 SHA-256 摘要 | 仅本机 | [安装校验](validate.md) |

## 远端 `--ssh` 支持

- **`debug lock server`**：支持 `--ssh`、`--ssh-daemon` 与 `--remote-logs`，可在远端主机上获取并持有对应的服务端文件锁。
- **其余子命令（`hello`、`palette`、`all-help`、`validate`）**：仅在本机运行；传入 `--ssh` 时以退出码 `1` 返回错误。

## 常见用法

```sh
# 查看版本与快速入门指南
mcpm debug hello

# 在终端中预览当前配色方案与主题语义角色
mcpm debug palette

# 导出完整命令树帮助为纯文本或 JSON
mcpm-tools debug all-help > all-help.txt
mcpm-tools debug all-help --json > all-help.json

# 获取并持有远端服务端的独占锁用于并发测试
mcpm --ssh 'ssh user@host' debug lock server /srv/mc --name server --type exclusive

# 校验当前发行安装目录中所有文件的 SHA-256
mcpm debug validate --exact
```
