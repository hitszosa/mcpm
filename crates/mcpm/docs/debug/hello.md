# Welcome and quick start (`mcpm debug hello`)

[简体中文](../../docs-zh/debug/hello.md)

## `mcpm debug hello`

Display the installed `mcpm` version and build information along with a quick-start summary of common commands for creating, migrating, and launching Minecraft servers.

```text
mcpm debug hello [OPTIONS]
```

### Options

This command has no command-specific options. It accepts global output options (`console` and `json`) and `--log-level`. See [Overview](../README.md) for global options.

### Examples

```sh
# View the welcome message and quick-start guide in a terminal
mcpm debug hello

# Invoke through the full toolset entry point
mcpm-tools debug hello

# Output build metadata and quick-start entries as JSON
mcpm debug hello --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Displays the version greeting, quick-start sections, and entry-point note |
| `json` | `--json` / `--format json` | Outputs a single JSON object containing version, build metadata, executable names, and quick-start entries |

### Output format

#### Console

In a terminal, prints a theme-highlighted greeting and grouped usage notes:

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

When redirected (non-terminal), prints a plain-text indented list:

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

Schema:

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

Example:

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

### Notes

- **Build metadata**: `channel`, `profile`, `commit`, and `unofficial` appear only in JSON output to identify the release channel and build origin of the binary.
- **Local execution**: this command runs locally only; passing `--ssh` returns an error with exit code `1`.
