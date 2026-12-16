#!/usr/bin/env bash
# Upgrade the runner handling this release, never another installed instance.
set -euo pipefail

unit=
while IFS=/ read -ra cgroup; do
    for component in "${cgroup[@]}"; do
        if [[ $component =~ ^factory-runner@[a-zA-Z0-9_.-]+\.service$ ]]; then
            unit=$component
        fi
    done
done < /proc/self/cgroup

if [[ -z $unit ]]; then
    exec python3 scripts/release-runner-local.py "$@"
fi

binary=$HOME/.local/bin/factory-runner
if [[ ! -f $binary || -L $binary || ! -w ${binary%/*} ]] ||
   ! systemctl --user is-active --quiet "$unit" ||
   [[ $(systemctl --user show --property=ExecStart --value "$unit") != *"{ path=$binary ;"* ]]; then
    printf '%s\n' 'Lokales Deployment benötigt den ausführenden Linux-Runner aus deploy/factory-runner@.service (~/.local/bin/factory-runner).' >&2
    exit 1
fi
command -v systemd-run >/dev/null && command -v install >/dev/null || {
    printf '%s\n' 'Lokales Runner-Deployment benötigt systemd-run und install.' >&2
    exit 1
}
[[ ${1:-} != --check ]] || exit 0
[[ $# == 1 && -x $1 && ${FACTORY_RELEASE_ID:-} =~ ^[a-zA-Z0-9-]+$ ]] || exit 2

staged=$(mktemp "${binary}.release.XXXXXXXX")
trap 'rm -f -- "$staged"' EXIT
install -m 0755 -- "$1" "$staged"
# The timer survives the runner; install atomically on the same filesystem.
systemd-run --user --quiet --collect --unit="yoloforge-local-${FACTORY_RELEASE_ID}" \
    --on-active=30s --timer-property=AccuracySec=1s \
    /bin/bash -ec 'mv -fT -- "$1" "$2"; exec systemctl --user restart "$3"' _ "$staged" "$binary" "$unit"
trap - EXIT
printf 'Lokales Runner-Update eingeplant: %s (in 30 Sekunden).\n' "$unit"
