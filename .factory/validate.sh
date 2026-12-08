#!/usr/bin/env bash
set -euo pipefail

# Fast verification of the pinned integration candidate. The full preflight
# runs separately in scripts/release-check.py before creating a release tag.
command -v python3 >/dev/null || {
    printf '%s\n' 'python3 is required for integration verification.' >&2
    exit 2
}
exec python3 scripts/preflight.py --integration
