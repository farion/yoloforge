#!/usr/bin/env bash
set -euo pipefail

# Fast verification of the pinned integration candidate. The full preflight
# runs separately in scripts/release-check.py before creating a release tag.
# No cold compilation here: it can exhaust job storage before the deadline.
command -v python3 >/dev/null || {
    printf '%s\n' 'python3 is required for integration verification.' >&2
    exit 2
}
if command -v gtimeout >/dev/null; then
    watchdog=gtimeout
elif command -v timeout >/dev/null; then
    watchdog=timeout
else
    printf '%s\n' 'GNU timeout is required for integration verification.' >&2
    exit 2
fi

# Bound the whole worker tree, including tool startup and cold compilation.
# Leave two seconds in the 30-second budget for startup and reporting.
export PYTHONDONTWRITEBYTECODE=1
# Give the watchdog its own process group so Bash can clean up descendants
# even when the installed timeout implementation only kills the direct child.
set -m
"$watchdog" --signal=KILL 28s python3 scripts/preflight.py --integration &
watchdog_pid=$!
status=0
wait "$watchdog_pid" || status=$?
kill -KILL -- "-$watchdog_pid" 2>/dev/null || true
case "$status" in
    124|137) printf '%s\n' 'INTEGRATION VERIFY FAILED: total time budget exceeded.' >&2; exit 124 ;;
    125|126|127) printf '%s\n' 'INTEGRATION VERIFY ERROR: could not start the watchdog or Python.' >&2; exit 2 ;;
    *) exit "$status" ;;
esac
