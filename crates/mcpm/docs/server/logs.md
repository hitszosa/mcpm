# Server logs

`mcpm logs` inspects or follows managed server output in read-only mode, covering both live runs and retained logs from the most recent exited run.

> **Velocity Node auto-routing**: When `[PATH]` resolves to a Velocity Node workspace on the target Host, `mcpm logs` automatically routes to [Velocity Node logs](../node/operations.md#mcpm-node-logs).

See [README](README.md) for target selection.

## Usage

```text
mcpm logs [OPTIONS] [PATH]
```

## Options

| Option | Description |
| --- | --- |
| `[PATH]` | Registered server directory, Remote workspace, or `@route[/subroute...]` cluster child. Defaults to `.`. |
| `-n`, `--lines <LINES>` | Number of trailing logical lines to print. Defaults to `100` when neither `--all` nor `--since-cursor` is set. |
| `-a`, `--all` | Print all currently retained log output. |
| `-f`, `--follow` | Stream live output until Java exits or Ctrl+C is pressed. Off by default. |
| `--source <SOURCE>` | Filter stream source: `all` (default), `stdout`, or `stderr`. |
| `--since-cursor <SEQ>` | Print only bytes produced at or after monotonic byte cursor `SEQ`. |
| `--print-cursor` | Print the final byte cursor and run ID to stderr after finishing. |

`-n`, `--all`, and `--since-cursor` are mutually exclusive. Common options `--ssh`, `--ssh-daemon`, `--raw`, `--log-level`, and `--remote-logs` are documented in the [README](../README.md).

## Examples

```sh
mcpm logs ./server
mcpm logs ./server -n 50 -f
mcpm logs ./server -a --source stderr
mcpm logs ./server -n 50 --print-cursor
mcpm logs ./server --since-cursor 1048576 --print-cursor
mcpm --ssh 'ssh user@host' logs /srv/minecraft -f
```

## Behavior

- **Read-only**: leaves the server state unchanged. Pressing Ctrl+C while following exits the client with code `130` without affecting the server.
- **Data source**: reads the managed log buffer (up to 1 MiB retained for stdout and 1 MiB for stderr), including retained logs of the last exited run. Passing `-f` on an exited run prints retained logs and exits `0`.
- **Cursor resume and gaps**: passing a `--since-cursor <SEQ>` beyond the current output fails with an error. When retention limits are exceeded, gap notices are written to stderr without polluting stdout.

## Output modes

| Mode | Selection | Behavior |
| --- | --- | --- |
| Console | Default on terminal stdout | Colors recognized Minecraft log headers; prefixes Java stderr lines with `[java stderr] `; writes gaps and cursor info to stderr. |
| Raw | `--raw` or redirected stdout | Writes raw log bytes to stdout without styling or prefixes; writes gaps and `cursor=<SEQ>\trun_id=<ID>` to stderr. |
