#!/bin/sh
# Resolve executable data and report discovery before handing stdout to the daemon protocol.
set -eu
explicit_daemon=${1-}
app_name=${2-}
user_agent=${3-}
status=explicit
if [ -n "$explicit_daemon" ]; then
    daemon=$explicit_daemon
else
    record=${HOME:?HOME is unavailable}/.kacco/daemon.path
    invalid_record() {
        printf 'Invalid or unreadable daemon record: %s\n' "$record" >&2
        exit 1
    }
    if [ -e "$record" ] || [ -L "$record" ]; then
        [ -f "$record" ] || invalid_record
        daemon=''
        IFS= read -r daemon < "$record" || [ -n "$daemon" ] || invalid_record
        cr=$(printf '\r')
        daemon=${daemon%"$cr"}
        case "$daemon" in *"$cr"*) invalid_record ;; /*) ;; *) invalid_record ;; esac
        # Reject extra lines and NULs omitted by shell read.
        printf '%s\n' "$daemon" | cmp -s - "$record" ||
            printf '%s' "$daemon" | cmp -s - "$record" ||
            printf '%s\r\n' "$daemon" | cmp -s - "$record" || invalid_record
        status=record
    else
        daemon=kaccod
        status=fallback
        printf 'warning: daemon.path not found: %s; trying kaccod on remote PATH\n' "$record" >&2
    fi
fi
if ! command -v "$daemon" >/dev/null 2>&1; then
    printf 'kacco-bootstrap:%s-missing\n' "$status"
    printf 'Remote kaccod executable was not found: %s\n' "$daemon" >&2
    exit 127
fi
printf 'kacco-bootstrap:%s\n' "$status"
set -- serve
if [ -n "$app_name" ]; then set -- "$@" --app-name "$app_name"; fi
if [ -n "$user_agent" ]; then set -- "$@" --user-agent "$user_agent"; fi
exec "$daemon" "$@"
