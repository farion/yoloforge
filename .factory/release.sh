#!/usr/bin/env bash
set -euo pipefail

die() { printf '%s\n' "$*" >&2; exit 1; }

# Factory executes the committed script from a temporary file, with the
# target checkout as its current directory.
[[ -n ${FACTORY_RELEASE_ID:-} && -n ${FACTORY_RELEASE_RUNNER_ID:-} ]] ||
    die 'Dieses Skript über Factory → Releases → Neues Release starten.'
[[ $(git symbolic-ref --quiet HEAD) == refs/heads/main ]] || die 'Release benötigt den ausgecheckten Branch main.'
changes=$(git status --porcelain --untracked-files=normal)
if [[ -n $changes ]]; then
    printf '%s\n' "$changes" >&2
    die 'Release benötigt einen sauberen Checkout. Änderungen zuerst separat committen oder sichern.'
fi

deploy=scripts/deploy-local-main.sh
restart=.factory/restart-release-runner.py
for tool in cargo python3 docker ssh scp; do
    command -v "$tool" >/dev/null || die "Auf diesem Runner fehlt $tool. Installieren oder einen anderen Runner auswählen."
done
python3 "$restart" --check "$PPID"

tag=${FACTORY_RELEASE_RESUME_TAG:-}
if [[ -n $tag ]]; then
    [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die 'Release-Tag im Format vX.Y.Z angeben.'
else
    bash "$deploy" --prepare
    tag=$(git describe --tags --exact-match --match 'v[0-9]*' HEAD)
fi
[[ $(git rev-parse --verify "refs/tags/$tag^{commit}") == "$(git rev-parse HEAD)" ]] ||
    die "$tag muss auf HEAD von main zeigen. Den zugehörigen Checkout verwenden."
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
[[ $tag == "v$version" ]] || die "$tag stimmt nicht mit der Workspace-Version $version überein."
printf 'Release %s: Bei einem Fehler nach dem Tag dasselbe Release mit RESUME_TAG=%s wiederholen.\n' "$tag" "$tag"

printf 'Lokaler Cargo-Build für %s\n' "$tag"
cargo build --locked --workspace
printf 'Signierter Android-Build für %s\n' "$tag"
python3 scripts/android-release.py
printf 'Rollout von %s auf rs9tm\n' "$tag"
bash "$deploy" --resume "$tag"

# Keep the release process PID so the restart helper can wait for its exit.
exec python3 "$restart" --schedule "$PPID"
