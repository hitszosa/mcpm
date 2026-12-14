# 欢迎与速览（`mcpm debug hello`）

[English](../../docs/debug/hello.md)

## `mcpm debug hello`

显示当前安装的 `mcpm` 版本与构建信息，并列出创建、迁移和启动 Minecraft 服务端的常用命令速览。

```text
mcpm debug hello [OPTIONS]
```

### 选项

本命令无专属选项，仅接受全局输出选项（支持 `console` 与 `json`）及 `--log-level`。全局选项见 [总览](../README.md)。

### 示例

```sh
# 在终端中查看欢迎信息与快速入门指南
mcpm debug hello

# 通过完整工具集入口查看
mcpm-tools debug hello

# 以 JSON 格式获取构建信息与速览内容
mcpm debug hello --json
```

### 输出模式

| 模式 | 选择方式 | 说明 |
| --- | --- | --- |
| `console` | 终端默认、重定向默认、`--console` | 展示版本欢迎语、快速入门章节与入口提示 |
| `json` | `--json` / `--format json` | 输出包含版本、构建元数据、入口名称与速览条目的单个 JSON 对象 |

### 输出格式

#### Console

终端下输出带主题高亮的欢迎语与分组说明：

```text
Welcome to mcpm 0.4.0!

Usage:

Create a new Minecraft server with `mcpm new <PATH>`

- Use `mcpm new <PATH> --version 1.20.1` to create a vanilla 1.20.1 server.
- Use `mcpm new <PATH> --version 1.20.1 --loader neoforge[:<version>]` to create a 1.20.1 NeoForge server.
- Add the `--eula` flag to read and accept the EULA. mcpm cannot accept the EULA on your behalf; you must accept it yourself.
- If `<PATH>` is omitted, it defaults to the current working directory.
- Run `mcpm new --help` to see more options.

Migrate from an existing server with `mcpm init <PATH>`

- This command has many options; run `mcpm init --help` to view them.
- After migrating, edit `conf.toml` to change mutable settings, and edit `launch.toml` to change launch settings.

Launch an mcpm server with `mcpm launch`

- Use `mcpm launch` to start the mcpm server with default arguments.
- Use `mcpm launch -j <PATH> -m 1G:4G -A <WEBSITE>` to specify the Java path, memory allocation, and authlib-injector authentication URL. These arguments override `conf.toml`.
- Run `mcpm launch --help` to see more options.

Use `mcpm-tools` to access the full toolset, and `mcpm` or `mcpm-server` to invoke mcpm's server management tool.
```

重定向（非终端）下以纯文本缩进列表输出：

```text
Welcome to mcpm 0.4.0!

Usage:

Create a new Minecraft server: mcpm new <PATH>
  - Use `mcpm new <PATH> --version 1.20.1` to create a vanilla 1.20.1 server.
  - Use `mcpm new <PATH> --version 1.20.1 --loader neoforge[:<version>]` to create a 1.20.1 NeoForge server.
  - Add the `--eula` flag to read and accept the EULA. mcpm cannot accept the EULA on your behalf; you must accept it yourself.
  - If `<PATH>` is omitted, it defaults to the current working directory.
  - Run `mcpm new --help` to see more options.

Migrate from an existing server: mcpm init <PATH>
  - This command has many options; run `mcpm init --help` to view them.
  - After migrating, edit `conf.toml` to change mutable settings, and edit `launch.toml` to change launch settings.

Launch an mcpm server: mcpm launch
  - Use `mcpm launch` to start the mcpm server with default arguments.
  - Use `mcpm launch -j <PATH> -m 1G:4G -A <WEBSITE>` to specify the Java path, memory allocation, and authlib-injector authentication URL. These arguments override `conf.toml`.
  - Run `mcpm launch --help` to see more options.

Use `mcpm-tools` to access the full toolset, and `mcpm` or `mcpm-server` to invoke mcpm's server management tool.
```

#### JSON

结构定义：

```ts
type HelloOutput = {
  message: string;
  version: string;
  channel: string;
  profile: string;
  commit: string;
  unofficial: boolean;
  executables: {
    server: string;
    tools: string;
    client: string;
  };
  quick_start: {
    title: string;
    command: string;
    notes: string[];
  }[];
};
```

示例：

```json
{
  "message": "Welcome to mcpm 0.4.0!",
  "version": "0.4.0",
  "channel": "release",
  "profile": "release",
  "commit": "a1b2c3d",
  "unofficial": false,
  "executables": {
    "server": "mcpm",
    "tools": "mcpm-tools",
    "client": "mcpm-client"
  },
  "quick_start": [
    {
      "title": "Create a new Minecraft server",
      "command": "mcpm new <PATH>",
      "notes": [
        "Use `mcpm new <PATH> --version 1.20.1` to create a vanilla 1.20.1 server.",
        "Use `mcpm new <PATH> --version 1.20.1 --loader neoforge[:<version>]` to create a 1.20.1 NeoForge server.",
        "Add the `--eula` flag to read and accept the EULA. mcpm cannot accept the EULA on your behalf; you must accept it yourself.",
        "If `<PATH>` is omitted, it defaults to the current working directory.",
        "Run `mcpm new --help` to see more options."
      ]
    },
    {
      "title": "Migrate from an existing server",
      "command": "mcpm init <PATH>",
      "notes": [
        "This command has many options; run `mcpm init --help` to view them.",
        "After migrating, edit `conf.toml` to change mutable settings, and edit `launch.toml` to change launch settings."
      ]
    },
    {
      "title": "Launch an mcpm server",
      "command": "mcpm launch",
      "notes": [
        "Use `mcpm launch` to start the mcpm server with default arguments.",
        "Use `mcpm launch -j <PATH> -m 1G:4G -A <WEBSITE>` to specify the Java path, memory allocation, and authlib-injector authentication URL. These arguments override `conf.toml`.",
        "Run `mcpm launch --help` to see more options."
      ]
    }
  ]
}
```

### 备注

- **构建元数据**：`channel`、`profile`、`commit` 与 `unofficial` 仅出现在 JSON 输出中，用于识别当前二进制的发布通道与构建来源。
- **本机执行**：本命令仅在本机运行，传入 `--ssh` 时以退出码 `1` 返回错误。
