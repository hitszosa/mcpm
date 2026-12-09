# Install a mod loader (`mcpm add-loader`)

[简体中文](../../docs-zh/server/add-loader.md)

## `mcpm add-loader`

Install `forge`, `fabric`, or `neoforge` in place on a registered v5 vanilla server. Use [`mcpm new --loader <core>`](new.md) to create a standalone plugin server core (`paper`, `purpur`, `folia`, `leaves`).

```text
mcpm add-loader <LOADER[:VERSION]> [OPTIONS]
```

### Options

| Option | Description |
| --- | --- |
| `<LOADER[:VERSION]>` | Target mod loader: `forge`, `fabric`, or `neoforge`, with optional `:<version>` (for example, `fabric:0.16.10`) |
| `-s`, `--server <PATH>` | Registered vanilla server directory, Remote workspace, or `@route[/subroute...]` cluster child; defaults to `.` |
| `-L`, `--loader-version <VERSION>` | Exact loader version; mutually exclusive with inline `:<version>`; selects the recommended or latest version when omitted |
| `--mirrors <MIRROR,...>` | Comma-separated mirror order (for example, `bmclapi,mcim,official`) |
| `--mirror-timeout <CONNECT[:READ]>` | Connection and single-response read timeouts in positive integer seconds; defaults to `10:30` |
| `-f`, `--force` | Replace conflicting non-vanilla runtime files (such as existing libraries or legacy Fabric launcher properties) |
| `--full-command` | Display the full startup command after installation |

See [Overview](../README.md) for global options.

### Examples

```sh
# Install the latest Fabric on the vanilla server in the current directory
mcpm add-loader fabric

# Specify the server directory and Forge version
mcpm add-loader forge --server ./server --loader-version 47.3.0

# Install NeoForge with an inline version from the official source
mcpm add-loader neoforge:21.1.72 --server ./server --mirrors official

# Install Fabric on a remote host and output JSON
mcpm --ssh 'ssh user@host' add-loader fabric --server /srv/minecraft --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Displays installation progress, download activity, and the updated summary in a terminal; outputs key-value pairs when redirected |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

In a terminal, displays installation stage progress and recent download activity on `stderr`, and outputs the updated server summary on `stdout`:

```text
server at /srv/mc/server
1.21.4 Fabric 0.16.10
RCON: 25575
RCON password: a****

metadata version 5 · launch.toml configured · conf.toml configured
Start command: java -jar fabric-server-launch.jar nogui

Loader installed successfully.
```

When redirected (non-terminal), outputs key-value format:

```text
Domain: server
Name: server
Path: /srv/mc/server
Minecraft version: 1.21.4
Metadata version: 5
Loader: fabric 0.16.10 (Fabric)
Configuration: launch.toml=configured, conf.toml=configured
RCON: enabled (port=25575, password=a****)
Start command: java -jar fabric-server-launch.jar nogui
Status: loader_installed
```

#### JSON

Schema definition (see [`mcpm info`](basics.md#json) for full definitions of `ServerSnapshot` and `Remote`):

```ts
type AddLoaderOutput = {
  server: ServerSnapshot; // populates server.start by default
  notices: string[];
  remote: Remote | null; // null for local execution
};
```

Example:

```json
{
  "server": {
    "name": "server",
    "path": "/srv/mc/server",
    "minecraft_version": "1.21.4",
    "metadata_version": 5,
    "loader": {
      "state": "known",
      "kind": "fabric",
      "name": "Fabric",
      "version": "0.16.10"
    },
    "configuration": {
      "launch": true,
      "conf": true
    },
    "rcon": {
      "status": "enabled",
      "port": 25575,
      "masked_password": "a****"
    },
    "start": {
      "directory": "/srv/mc/server",
      "executable": "java",
      "arguments": ["-jar", "fabric-server-launch.jar", "nogui"],
      "windows": false
    }
  },
  "notices": [],
  "remote": null
}
```

### Notes

- **Prerequisites**: The target server must satisfy all of the following conditions (if preflight checks fail, the command returns an error without modifying files):
  - Registered as a v5 `Vanilla` server in `.mcpm/server.json` (upgrade legacy v1–v4 registrations first with [`mcpm info --upgrade`](basics.md#mcpm-info---upgrade)).
  - Currently stopped.
  - `launch.toml` matches the current host platform, uses a `-jar` entry, and its vanilla JAR matches the registered Minecraft version.
  - `process.workingDirectory` resides inside the server directory.
- **File changes**:
  - **Updated**: `.mcpm/server.json`, `launch.toml`, loader runtime files (such as `libraries/` and launcher JARs), and `fabric-server-launcher.properties` for Fabric `< 0.12.0` (preserving existing comments and other keys).
  - **Preserved**: `conf.toml`, the vanilla server JAR, existing startup scripts, `eula.txt`, `server.properties`, worlds, and `mods/`. `--force` overwrites conflicting non-vanilla runtime files only.
- **Mirrors and fallback**: Metadata, installer JARs, and installer downloads follow `--mirrors` order with `--mirror-timeout` applied. Connection timeouts or HTTP errors on individual files fall back automatically to the next configured source. If none of the configured sources provides a `.sha1` checksum, a notice is printed to `stderr` and the download proceeds.
- **Interruption handling**: The installer runs in a temporary directory under `.mcpm/loader-install/<id>/` and cleans it up upon completion. Pressing `Ctrl+C` or disconnecting before publication terminates the installer and removes the temporary directory without modifying server files; once publication starts, the command waits for commit completion.
