# Execute server commands

`mcpm exec` sends Minecraft server commands to a running managed server without entering the interactive `attach` interface.

> **Velocity Node auto-routing**: When `-s`/`--server` resolves to a Velocity Node workspace on the target Host, `mcpm exec` automatically routes to [Velocity Node exec](../node/operations.md#mcpm-node-exec) over Java `stdin` (passing `-r`/`--require-rcon` returns an error).

See [README](README.md) for target selection.

## Usage

```text
mcpm exec [OPTIONS] [--] <COMMAND...>
mcpm exec [OPTIONS] -i
```

## Options

| Option | Description |
| --- | --- |
| `-s`, `--server <PATH>` | Registered server directory or Remote workspace. Defaults to `.`. |
| `-r`, `--require-rcon` | Require RCON execution and fail instead of falling back to Java stdin. |
| `-i`, `--stdin` | Read one command per non-blank line from stdin and execute serially. Conflicts with positional command and `--command-id`. |
| `-f`, `--force` | Send even when the server has not reached `Done`. |
| `--command-id <ID>` | Explicit idempotency key for single-command execution (1–128 bytes). Defaults to a fresh UUID. |

Common options `--ssh`, `--ssh-daemon`, `--raw`, `--log-level`, and `--remote-logs` are documented in the [README](../README.md).

## Examples

```sh
mcpm exec -s ./server "list"
mcpm exec -s ./server -r "gamerule keepInventory true"
mcpm exec -s ./server -- tp Steve -10 64 -20
printf 'say Maintenance soon\nsave-all\n' | mcpm exec -s ./server -r -i
mcpm --ssh 'ssh user@host' exec -s /srv/minecraft -r "list"
```

## Behavior

- **Readiness guard**: requires `Running · Done` by default and fails with the current status otherwise. Pass `-f` to override; exited servers are always rejected.
- **Literal Minecraft commands**: does not interpret `attach` built-ins such as `@stop`, `@kill`, or `@detach`. Use [`mcpm stop` / `mcpm kill`](control.md) for lifecycle control.
- **Argument handling**: a single positional argument is sent verbatim; multiple words are joined with a single space. Use `--` before negative coordinates or hyphenated arguments. Commands must be a single line of at most 16 KiB without newlines or NUL bytes.
- **Batch execution**: with `-i`, non-blank lines are executed serially and execution stops on the first failure.
- **Cross-process idempotency**: with an explicit `--command-id <ID>`, retrying the same ID and command text within the same run returns the recorded outcome without re-executing; reusing the same ID with different command text fails.
- **Multi-listener visibility**: commands run with user visibility, so attached clients see standard cross-listener result notices.

## Output modes and exit codes

| Channel and outcome | Console | Raw (`--raw` or redirected stdout) | Exit code |
| --- | --- | --- | --- |
| RCON completed | Writes cleaned output to stdout; writes a muted notice to stderr when output is empty | Writes raw RCON response text to stdout; nothing on empty output | `0` |
| Stdin sent | Empty stdout; notice on stderr | Empty stdout; notice on stderr | `0` |
| Not ready / RCON unavailable (`-r`) / exited / unknown | Error chain on stderr | Error chain on stderr | Non-zero |
