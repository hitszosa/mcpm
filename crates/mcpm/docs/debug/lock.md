# Concurrent lock debugging (`mcpm debug lock`)

[简体中文](../../docs-zh/debug/lock.md)

Manually acquire and hold mcpm's OS file locks to reproduce or verify concurrent reads and writes, runtime mutual exclusion, and remote lock contention.

## `mcpm debug lock server`

Acquire and hold an OS file lock for a target server workspace on the target host (local or remote via `--ssh`) until `Ctrl+C` is received, then release the lock and exit.

```text
mcpm debug lock server [OPTIONS] <SERVER> --name <NAME> --type <TYPE>
```

### Options

| Option | Description |
| --- | --- |
| `<SERVER>` | Required; path to the server workspace directory on the target host |
| `--name <NAME>` | Required; lock kind: `server` (workspace coordination lock `.mcpm/server.lock`) or `running` (runtime active lock `.mcpm/run/running.lock`) |
| `--type <TYPE>` | Required; lock mode: `shared` (shared read lock; requires the lock file to exist) or `exclusive` (exclusive write lock; creates the lock file if absent) |

See [Overview](../README.md) for global options (including `--ssh`, `--ssh-daemon`, and `--remote-logs`).

### Examples

```sh
# Acquire and hold an exclusive workspace coordination lock locally
mcpm debug lock server ./my-server --name server --type exclusive

# Acquire and hold a shared runtime lock
mcpm debug lock server ./my-server --name running --type shared

# Acquire an exclusive server lock on a remote host
mcpm --ssh 'ssh user@host' debug lock server /srv/my-server --name server --type exclusive

# Emit lock acquisition and release events as NDJSON
mcpm debug lock server ./my-server --name server --type exclusive --json
```

### Output modes

| Mode | Selection | Description |
| --- | --- | --- |
| `console` | Terminal default, redirect default, `--console` | Prints status immediately upon acquiring and releasing the lock |
| `json` | `--json` / `--format json` | Emits a two-stage NDJSON event stream (`acquired` first, then `released` after `Ctrl+C`) |

### Output format

#### Console

In a terminal, prints highlighted acquisition and release notices:

```text
Acquired exclusive server lock: `/srv/my-server/.mcpm/server.lock`
Press Ctrl+C to release
Released lock: `/srv/my-server/.mcpm/server.lock`
```

When redirected (non-terminal), prints one status line per event:

```text
acquired exclusive server lock: /srv/my-server/.mcpm/server.lock
released exclusive server lock: /srv/my-server/.mcpm/server.lock
```

#### JSON

Schema (emits one compact NDJSON object per stage, flushed immediately):

```ts
type ServerLockEvent = {
  event: "acquired" | "released";
  name: "server" | "running";
  mode: "shared" | "exclusive";
  path: string;
};
```

Example (when acquired):

```json
{"event":"acquired","name":"server","mode":"exclusive","path":"/srv/my-server/.mcpm/server.lock"}
```

Example (after releasing with `Ctrl+C`):

```json
{"event":"released","name":"server","mode":"exclusive","path":"/srv/my-server/.mcpm/server.lock"}
```

### Notes

- **Immediate failure**: if the target lock is held in a conflicting mode, or if `--type shared` is used when the lock file does not yet exist, the command fails immediately with exit code `1`. In `shared` mode, a failed attempt leaves the target directory unchanged without creating new files.
- **Release exit codes**: after `Ctrl+C` releases the lock and prints the release event, the command exits with code `0`. If the remote connection or lock stream disconnects unexpectedly while holding the lock, it exits with code `1`.
- **Remote support**: this is the only subcommand in the `debug` family that supports `--ssh`. With `--ssh`, the remote `kaccod` holds the lock on the remote host until interrupted locally with `Ctrl+C`.
