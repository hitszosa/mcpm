# Registration and inspection (`init`, `info`)

Register an existing Velocity directory manually, create a Remote workspace pointing to a remote node, and inspect node identity and configuration summaries.

[简体中文](../../docs-zh/node/basics.md)

---

## `mcpm node init`

Register an existing local Velocity proxy directory as an mcpm node workspace (writing `.mcpm/node.json` and `.mcpm/mcpm.json`), optionally generating an initial [`node.toml`](config.md) from CLI arguments.

```text
mcpm node init [OPTIONS] [PATH]
```

### Options

#### Identity and overwrite

| Option | Description |
| --- | --- |
| `[PATH]` | Existing Velocity directory or Remote workspace; defaults to `.` |
| `-v`, `--velocity-version <VERSION>` | Velocity version string (alias `--version`); mutually exclusive with `--unrecognized` |
| `-b`, `--build <BUILD>` | Optional Velocity build number; requires `--velocity-version` |
| `--unrecognized` | Register as an unrecognized node; mutually exclusive with `--velocity-version` |
| `-f`, `--force` | Replace existing `.mcpm/node.json` registration; preserves existing `node.toml` by default |
| `-F` | Shorthand for `--force --foverride-node`; requires `--entry` |
| `--foverride-node` | Overwrite an existing `node.toml` when `--entry` is provided; mutually exclusive with `--preserve-node` |
| `--preserve-node` | Preserve an existing `node.toml` when `--entry` is provided; mutually exclusive with `--foverride-node` |
| `-g`, `--git` | Ensure the node directory itself contains a Git repository; mutually exclusive with `--no-git` |
| `-G`, `--no-git` | Skip Git checks and repository creation; mutually exclusive with `--git` |
| `--full-command` | Print the full launch command when `node.toml` exists |

#### Optional `node.toml` generation

Omitting `-e`/`--entry` registers metadata only. Passing `-e`/`--entry` generates [`node.toml`](config.md) from the default template:

| Option | Description |
| --- | --- |
| `-e`, `--entry <ENTRY>` | Launch entry: `jar@<path>`, `class@<mainClass>`, or `module@<module>[:<mainClass>]` |
| `--launch-cwd <PATH>` | Java working directory relative to the node root; requires `--entry` |
| `--launch-env <NAME=VALUE>` | Set a process environment variable (repeatable, unique names); requires `--entry` |
| `--java-args <ARGS>` / `--java-arg <ARG>` | JVM argument group or single verbatim argument (repeatable); requires `--entry` |
| `--app-args <ARGS>` / `--app-arg <ARG>` | Velocity argument group or single verbatim argument (repeatable); requires `--entry` |
| `-c`, `--conf <KEY=VALUE>` | Write a `node.toml` field (supports `=`, `+=`, `:=`, and shortcuts); requires `--entry` |

See the [overview](../README.md) for global options.

### Examples

```sh
# Register version and build only (without generating node.toml)
mcpm node init ./proxy -v 4.3.1 -b 45

# Register and generate node.toml with heap size and port override
mcpm node init ./proxy -v 4.3.1 -e jar@velocity.jar -c jvm.maximumHeap=1G -c p=25577

# Register an unrecognized node with custom environment variables and JVM arguments
mcpm node init ./proxy --unrecognized -e jar@proxy.jar --launch-env TZ=UTC --java-args '-XX:+UseG1GC'

# Overwrite existing registration and regenerate node.toml
mcpm node init ./proxy -v 4.3.1 -e jar@velocity.jar -F

# Register a node on a remote host
mcpm --ssh 'ssh user@host' node init /srv/velocity -v 4.3.1 -e jar@velocity.jar --no-git
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints node summary and status to `stdout`, file change log to `stderr` |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

On a terminal, lists created/updated files on `stderr` and prints the node summary on `stdout`:

```text
Created .mcpm/node.json
Created node.toml
Created .mcpm/mcpm.json
```

```text
Using existing git repository at /srv/proxy
proxy at /srv/proxy
Velocity 4.3.1 (build 45)
velocity.toml: not generated yet (created on first boot)

metadata version 1 · node.toml configured

Initialized successfully.
```

When redirected (non-terminal), outputs key-value lines (appends `Node config: missing` when `node.toml` is absent):

```text
Git: existing /srv/proxy
Domain: node
Name: proxy
Path: /srv/proxy
Metadata version: 1
Identity: velocity 4.3.1 (build 45)
Configuration: node.toml=configured
Velocity TOML: missing
Status: initialized
```

#### JSON

Schema (see [`mcpm node info`](#json-2) for the complete `NodeSnapshot` definition):

```ts
type InitOutput = {
  node: NodeSnapshot; // Populates node.start when --full-command is passed
  git: {
    status: "created" | "existing";
    path: string;
  } | null;
  publication: {
    created: string[];
    replaced: string[];
    preserved: string[];
    removed: string[];
    entry_configured: boolean;
  } | null;
  remote: {
    path: string;
    ssh: string;
    destination: string | null;
    executable: string;
  } | null;
};
```

Example:

```json
{
  "node": {
    "name": "proxy",
    "path": "/srv/proxy",
    "metadata_version": 1,
    "identity": {
      "type": "velocity",
      "version": "4.3.1",
      "build": "45"
    },
    "configuration": {
      "node_toml": true
    },
    "velocity_toml": {
      "status": "missing",
      "reason": null,
      "summary": null
    },
    "cluster": null,
    "start": null
  },
  "git": {
    "status": "existing",
    "path": "/srv/proxy"
  },
  "publication": {
    "created": [".mcpm/node.json", "node.toml", ".mcpm/mcpm.json"],
    "replaced": [],
    "preserved": [],
    "removed": [],
    "entry_configured": true
  },
  "remote": null
}
```

### Notes

- **Single arguments starting with `-`**: Pass with `=` form, such as `--java-arg=-Dkey=value`.
- **Scalar field uniqueness**: Specify each scalar field once per `-c`/`--conf` invocation.
- **Existing `node.toml` handling**: When `node.toml` already exists and `--entry` is provided, pass `--foverride-node` (or `-F`) to replace it, or `--preserve-node` to keep the existing file.
- **Default Git behavior**: Reuses an existing repository in the node directory, a parent directory, or a worktree; initializes a new repository in the node directory if none is found, leaving files unstaged.

---

## `mcpm node init --remote`

Create a local Remote workspace pointing to an existing Velocity node on an SSH host (writing `.mcpm/remote.json` and `.mcpm/mcpm.json`).

```text
mcpm --ssh <SSH_CMD> node init --remote <REMOTE_PATH> [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Existing local workspace directory; defaults to `.` |
| `-r`, `--remote <REMOTE_PATH>` | Required; registered local Velocity node directory on the remote host |
| `--ssh <COMMAND>` | Required; SSH command to connect to the remote host |
| `--ssh-daemon <PATH>` | Optional; path to the remote `kaccod` executable |
| `-f`, `--force` | Update the SSH connection and remote path of an existing Remote workspace |
| `-g`, `--git` | Ensure the remote node directory itself contains a Git repository; mutually exclusive with `--no-git` |
| `-G`, `--no-git` | Skip remote Git checks and repository creation; mutually exclusive with `--git` |
| `--full-command` | Print the remote node's full launch command when `node.toml` exists |

### Examples

```sh
# Create a Remote workspace pointing to a remote Velocity node
mcpm --ssh 'ssh user@host' node init ./proxy-stub --remote /srv/velocity

# Update an existing Remote workspace connection and skip remote Git setup
mcpm --ssh 'ssh user@new-host' node init ./proxy-stub --remote /srv/velocity-new --force --no-git
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Displays remote connection info and node summary |
| `json` | `--json` / `--format json` | Outputs a single JSON object (`publication` is `null`) |

### Output format

#### Console

On a terminal, displays a remote connection header followed by the node summary:

```text
Remote: user@host:/srv/velocity
Using existing git repository at /srv/velocity
velocity at /srv/velocity
Velocity 4.3.1 (build 45)
Bind:       0.0.0.0:25577
Forwarding: modern · secret (forwarding.secret): present

metadata version 1 · node.toml configured

Initialized successfully.
```

When redirected (non-terminal), outputs key-value lines with remote connection fields appended:

```text
Git: existing /srv/velocity
Domain: node
Name: velocity
Path: /srv/velocity
Metadata version: 1
Identity: velocity 4.3.1 (build 45)
Configuration: node.toml=configured
Velocity TOML: loaded
  Bind: 0.0.0.0:25577
  Forwarding mode: modern
  Forwarding secret: forwarding.secret (present)
Status: initialized
Remote path: /srv/velocity
Remote SSH: ssh user@host
Remote destination: user@host
Remote executable: kaccod
```

#### JSON

Uses the same `InitOutput` schema as [`mcpm node init`](#json), with `publication` set to `null` and `remote` populated:

```json
{
  "node": {
    "name": "velocity",
    "path": "/srv/velocity",
    "metadata_version": 1,
    "identity": {
      "type": "velocity",
      "version": "4.3.1",
      "build": "45"
    },
    "configuration": {
      "node_toml": true
    },
    "velocity_toml": {
      "status": "loaded",
      "reason": null,
      "summary": {
        "bind": "0.0.0.0:25577",
        "bind_port": 25577,
        "forwarding_mode": "modern",
        "forwarding_secret_file": "forwarding.secret",
        "secret_status": "present",
        "servers": ["lobby"],
        "server_addresses": {
          "lobby": "127.0.0.1:25565"
        },
        "try_order": ["lobby"]
      }
    },
    "cluster": null,
    "start": null
  },
  "git": {
    "status": "existing",
    "path": "/srv/velocity"
  },
  "publication": null,
  "remote": {
    "path": "/srv/velocity",
    "ssh": "ssh user@host",
    "destination": "user@host",
    "executable": "kaccod"
  }
}
```

### Notes

- **Registration order**: Verifies that `<REMOTE_PATH>` is a registered local node on the remote host and completes Git preparation before writing `.mcpm/remote.json` and `.mcpm/mcpm.json` (`"type": "remote"`) locally.
- **Subsequent commands**: Once created, running `mcpm node info`, `launch`, `status`, and other commands against this directory automatically reuses the saved SSH connection and remote path.

---

## `mcpm node info`

Inspect Velocity node identity, `node.toml` configuration state, read-only `velocity.toml` summary, static `[cluster]` summary, and optional full launch command. Top-level `mcpm info` automatically routes here for Velocity node directories.

```text
mcpm node info [OPTIONS] [PATH]
```

### Options

| Option | Description |
| --- | --- |
| `[PATH]` | Velocity node directory or Remote workspace; defaults to `.` |
| `--full-command` | Generate the full launch command from `node.toml` |

See the [overview](../README.md) for global options.

### Examples

```sh
# Inspect node information
mcpm node info ./proxy

# Inspect via top-level command and print the full launch command
mcpm info ./proxy --full-command

# Inspect a remote node via a Remote workspace
mcpm node info ./proxy-stub

# Inspect a remote node via SSH and output JSON
mcpm --ssh 'ssh user@host' node info /srv/velocity --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Colored summary on a terminal; key-value tree when redirected |
| `json` | `--json` / `--format json` | Outputs a single JSON object |

### Output format

#### Console

On a terminal, prints node identity, `velocity.toml` summary, optional `[cluster]` summary, and metadata status:

```text
proxy at /srv/proxy
Velocity 4.3.1 (build 45)
Bind:       0.0.0.0:25577
Forwarding: modern · secret (forwarding.secret): present
Servers:    lobby, game
Try order:  lobby → game

Cluster:    2 servers · autoStart=true · overrideAuth=false · onStop=owned · host=127.0.0.1
Port range: 30000-31000
Try:        lobby → game
  lobby  ../lobby (port=inherit, onStop=owned)
  game   ../game (port=auto, onStop=owned)

metadata version 1 · node.toml configured
Start command: java -Xmx1G -jar velocity.jar
```

When redirected (non-terminal), outputs key-value lines:

```text
Domain: node
Name: proxy
Path: /srv/proxy
Metadata version: 1
Identity: velocity 4.3.1 (build 45)
Configuration: node.toml=configured
Velocity TOML: loaded
  Bind: 0.0.0.0:25577
  Forwarding mode: modern
  Forwarding secret: forwarding.secret (present)
  Servers: lobby=127.0.0.1:25565, game=127.0.0.1:30000
  Try order: lobby, game
Cluster:
  Defaults: auto_start=true, override_auth=false, on_stop=owned, host=127.0.0.1, port_range=30000-31000
  Try order: lobby, game
  Servers:
    lobby: managed path=../lobby port=inherit auto_start=true override_auth=false on_stop=owned host=127.0.0.1
    game: managed path=../game port=auto auto_start=true override_auth=false on_stop=owned host=127.0.0.1
Start command: java -Xmx1G -jar velocity.jar
```

#### JSON

Schema:

```ts
type NodeInfoOutput = {
  domain: "node";
} & NodeSnapshot & {
  remote: Remote | null;
};

type NodeSnapshot = {
  name: string;
  path: string;
  metadata_version: number;
  identity: {
    type: "velocity" | "unrecognized";
    version: string | null;
    build: string | null;
  };
  configuration: {
    node_toml: boolean;
  };
  velocity_toml: {
    status: "missing" | "invalid" | "loaded";
    reason: string | null;
    summary: {
      bind: string | null;
      bind_port: number | null;
      forwarding_mode: string | null;
      forwarding_secret_file: string;
      secret_status: "present" | "missing" | "outside_workspace";
      servers: string[];
      server_addresses: Record<string, string>;
      try_order: string[];
    } | null;
  };
  cluster: {
    port_range: string | null;
    auto_start: boolean;
    override_auth: boolean;
    on_stop: "keep" | "owned" | "always";
    host: string;
    try_order: string[] | null;
    servers: ClusterServerEntry[];
  } | null;
  start: StartCommand | null; // Populated when --full-command is passed
};

type ClusterServerEntry = {
  route: string;
  target:
    | {
        kind: "managed";
        path: string;
        port: "inherit" | "auto" | number;
        auto_start: boolean;
        override_auth: boolean;
        on_stop: "keep" | "owned" | "always";
        host: string;
        port_range: string | null;
      }
    | {
        kind: "external";
        address: string;
      };
};

type StartCommand = {
  directory: string;
  executable: string;
  arguments: string[];
  windows: boolean;
};

type Remote = {
  path: string;
  ssh: string;
  destination: string | null;
  executable: string;
};
```

Example:

```json
{
  "domain": "node",
  "name": "proxy",
  "path": "/srv/proxy",
  "metadata_version": 1,
  "identity": {
    "type": "velocity",
    "version": "4.3.1",
    "build": "45"
  },
  "configuration": {
    "node_toml": true
  },
  "velocity_toml": {
    "status": "loaded",
    "reason": null,
    "summary": {
      "bind": "0.0.0.0:25577",
      "bind_port": 25577,
      "forwarding_mode": "modern",
      "forwarding_secret_file": "forwarding.secret",
      "secret_status": "present",
      "servers": ["lobby"],
      "server_addresses": {
        "lobby": "127.0.0.1:25565"
      },
      "try_order": ["lobby"]
    }
  },
  "cluster": null,
  "start": null,
  "remote": null
}
```

### Notes

- **Secret file handling**: Checks whether `forwarding-secret-file` exists inside the workspace without reading its contents.
- **Tolerant parsing**: When `velocity.toml` is missing or malformed, `node info` still returns node metadata and reports `missing` or `invalid` in `velocity_toml.status`.
- **Launch command preview**: `--full-command` assembles the command from `node.toml` without verifying that Java or the JAR file exists on disk.
