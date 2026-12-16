# kaccod

kaccod serves remote operations and maintains reusable SSH links.

| Command | Content |
| --- | --- |
| [`kaccod serve`](#kaccod-serve) | Operation registry on stdin/stdout on the remote Host |
| [`kaccod link`](#kaccod-link) | Per-user link that reuses one SSH connection per target |

## `kaccod serve`

```text
kaccod serve [--app-name <NAME>] [--user-agent <UA>]
```

Reads operation requests from stdin and writes protocol frames to stdout. Stdout is reserved for protocol frames; diagnostics use stderr and log streams. `kaccod link` starts this process through SSH; it is not normally invoked directly.

- `--app-name <NAME>`: Application directory namespace (defaults to `kacco`); selects `~/.<NAME>/backend/*.toml` and the `AppLayout` directory/manifest names (`<root>/.<NAME>/`, `<NAME>.json`).
- `--user-agent <UA>`: Caller-supplied fallback HTTP `User-Agent` used when `download.toml` leaves `user_agent` unset.

## `kaccod link`

### Foreground link

```text
kaccod link [--daemon <PATH>] [--app-name <NAME>] [--user-agent <UA>] [--idle-timeout <SECONDS>] SSH
```

| Argument or option | Description |
| --- | --- |
| `SSH` | SSH connection command, in the same form as `--ssh`. |
| `--daemon <PATH>` | Explicit remote kaccod executable; overrides installer discovery. |
| `--app-name <NAME>` | Application directory namespace forwarded to remote `kaccod serve --app-name` and used to locate local `frontend/link.toml`. |
| `--user-agent <UA>` | Fallback HTTP `User-Agent` forwarded to remote `kaccod serve --user-agent`. |
| `--idle-timeout <SECONDS>` | Exit after this many seconds without clients or calls; `0` disables idle exit. Default `600`. |

Existing links keep their startup value; stop them to apply a changed setting.

### Remote executable discovery

- With no explicit path, probe the remote command interpreter. The local OS does not select the remote lookup rules.
- POSIX hosts read `~/.kacco/daemon.path`; Windows hosts read `%LOCALAPPDATA%\kacco\daemon.path`. Windows SSH must use cmd as its default shell and have Windows PowerShell available.
- The record is UTF-8 text containing one absolute executable path, optionally followed by LF or CRLF. Its contents are data, never shell code.
- A missing record emits a warning and tries `kaccod` on the remote PATH. Only a failed fallback makes the missing-record case an error. Warnings are forwarded to the launching mcpm process, independently of `--remote-logs`.
- Unreadable or malformed records, missing registered executables, and daemon startup failures are errors; they do not select a different executable.
- Missing remote executables produce an English Tip in mcpm's diagnostic output, with non-interactive SSH/PATH guidance. Missing kaccod additionally explains the installer record and suggests reinstalling if that record is not taking effect. Ordinary missing data files and authentication failures do not receive this Tip.

### `kaccod link list`

```text
kaccod link list [--raw]
```

| Option | Description |
| --- | --- |
| `--raw` | Force TSV output. |

Unresponsive records are marked stale and removed.

### `kaccod link stop`

```text
kaccod link stop (SSH | --all) [--force] [--daemon <PATH>] [--app-name <NAME>]
```

| Argument or option | Description |
| --- | --- |
| `SSH` | SSH connection command, in the same form as `--ssh`. Omit only with `--all`. |
| `--all` | Stop all links. |
| `--force` | Abort active calls immediately instead of waiting. |
| `--daemon <PATH>` | Remote kaccod path; when omitted, match a registered link by SSH command. |
| `--app-name <NAME>` | Optional application namespace filter; when omitted, match all namespaces for `SSH`. |

Rebuilding does not replace a running link. On an incompatible version, stop the matching link and retry with matching builds.

[mcpm commands](../../../mcpm/docs/README.md) · [Backend modules](../../kacco/docs/README.md) · [简体中文](../docs-zh/README.md)
