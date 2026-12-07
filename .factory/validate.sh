#!/usr/bin/env bash
set -euo pipefail

# YoloForge's project-specific entry point. Other projects get their own
# commands from the Project Engineer; the Factory never assumes a toolchain.
command -v python3 >/dev/null || {
    printf '%s\n' 'python3 is required for the project preflight.' >&2
    exit 2
}
exec python3 scripts/preflight.py
