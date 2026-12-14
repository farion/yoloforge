#!/usr/bin/env bash
set -euo pipefail

# Fast verification of the pinned integration candidate. The full preflight
# runs separately in scripts/release-check.py before creating a release tag.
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
# Leave margin for Bash startup and reporting the result.
export PYTHONDONTWRITEBYTECODE=1
status=0
"$watchdog" --signal=KILL 9.5s python3 scripts/preflight.py --integration || status=$?
case "$status" in
    124|137) printf '%s\n' 'INTEGRATION VERIFY FAILED: total time budget exceeded.' >&2; exit 124 ;;
    125|126|127) printf '%s\n' 'INTEGRATION VERIFY ERROR: could not start the watchdog or Python.' >&2; exit 2 ;;
    *) exit "$status" ;;
esac
