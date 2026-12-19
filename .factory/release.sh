#!/usr/bin/env bash
set -euo pipefail
set +x
# Keep the raw secrets out of child process environments and command arguments.
ssh_key=${FACTORY_INPUT_SSH_RS9TM_KEY:-}
play_json=${FACTORY_INPUT_ANDROID_PLAY_PUBLISHING:-}
android_keystore=${FACTORY_INPUT_ANDROID_KEYSTORE_BASE64:-}
android_password=${FACTORY_INPUT_ANDROID_STORE_PASSWORD:-}
android_alias=${FACTORY_INPUT_ANDROID_KEY_ALIAS:-}
unset FACTORY_INPUT_SSH_RS9TM_KEY FACTORY_INPUT_ANDROID_PLAY_PUBLISHING
unset FACTORY_INPUT_ANDROID_KEYSTORE_BASE64 FACTORY_INPUT_ANDROID_STORE_PASSWORD FACTORY_INPUT_ANDROID_KEY_ALIAS

die() { printf '%s\n' "$*" >&2; exit 1; }

# Factory executes the committed script from a temporary file, with the
# target checkout as its current directory.
missing_identity=()
for identity in FACTORY_RELEASE_ID FACTORY_RELEASE_RUNNER_ID; do
    [[ -n ${!identity:-} ]] || missing_identity+=("$identity")
done
if (( ${#missing_identity[@]} )); then
    printf 'Release-Umgebung unvollständig; fehlt: %s\n' "${missing_identity[*]}" >&2
    die 'Dieses Skript über Factory → Releases → Neues Release starten. Bei einem Factory-Lauf die Umgebungsübergabe des ausführenden Runners an Bash prüfen.'
fi
unset identity missing_identity
[[ $(git symbolic-ref --quiet HEAD) == refs/heads/main ]] || die 'Release benötigt den ausgecheckten Branch main.'
changes=$(git status --porcelain --untracked-files=normal)
if [[ -n $changes ]]; then
    printf '%s\n' "$changes" >&2
    die 'Release benötigt einen sauberen Checkout. Änderungen zuerst separat committen oder sichern.'
fi

deploy=scripts/deploy-local-main.sh
rs9tm=${FACTORY_RELEASE_DEPLOY_RS9TM-false}
local_runner=${FACTORY_RELEASE_DEPLOY_RUNNER_LOCAL-false}
play=${FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL-false}
for choice in "$rs9tm" "$local_runner" "$play"; do
    [[ $choice == true || $choice == false ]] || die 'Release-Ziele müssen true oder false sein.'
done
[[ $rs9tm == true || $local_runner == true || $play == true ]] || die 'Mindestens ein Release-Ziel auswählen.'

tools=(cargo python3)
if [[ $rs9tm == true ]]; then tools+=(docker ssh scp); fi
for tool in "${tools[@]}"; do
    command -v "$tool" >/dev/null || die "Auf diesem Runner fehlt $tool. Installieren oder einen anderen Runner auswählen."
done
umask 077
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
# GitHub cannot return stored secret values. The same existing identity can be
# supplied explicitly via Factory secrets; never fetch or generate another key.
if [[ -n $android_keystore || -n $android_password || -n $android_alias ]]; then
    FACTORY_INPUT_ANDROID_KEYSTORE_BASE64="$android_keystore" \
    FACTORY_INPUT_ANDROID_STORE_PASSWORD="$android_password" \
    FACTORY_INPUT_ANDROID_KEY_ALIAS="$android_alias" \
        python3 scripts/android_signing.py "$scratch/android-signing"
    export YOLOFORGE_ANDROID_SIGNING_DIR="$scratch/android-signing"
fi
unset android_keystore android_password android_alias
# Every target builds signed Android artifacts. Check the existing identity
# before dependency downloads, version commits, release gates or tags.
python3 scripts/android-release.py --check-signing
if [[ $rs9tm == true ]]; then
    [[ -n $ssh_key ]] || die 'Factory-Secret SSH_RS9TM_KEY fehlt.'
    export YOLOFORGE_RELEASE_SSH_KEY_FILE="$scratch/rs9tm.key"
    printf '%s\n' "$ssh_key" > "$YOLOFORGE_RELEASE_SSH_KEY_FILE"
    source scripts/release-rs9tm-ssh.sh
fi
if [[ $play == true ]]; then
    # Runner-local tooling only: no global Ruby/fastlane installation required.
    # Resolve and verify dependencies before preparing/tagging a release.
    python3 -m venv "$scratch/play-tools"
    play_python="$scratch/play-tools/bin/python"
    "$play_python" -m pip install --disable-pip-version-check --no-input \
        --only-binary=:all: google-auth==2.40.3 requests==2.32.5
    "$play_python" -c 'from google.auth.transport.requests import AuthorizedSession; from google.oauth2 import service_account'
    play_key="$scratch/play.json"
    printf '%s\n' "$play_json" > "$play_key"
    python3 - "$play_key" <<'PY'
import json
import sys

try:
    with open(sys.argv[1]) as file:
        key = json.load(file)
    if key["type"] != "service_account" or not all(
        isinstance(key[field], str) and key[field] for field in ("client_email", "private_key")
    ):
        raise ValueError
except (ValueError, KeyError, TypeError):
    sys.exit("Factory-Secret ANDROID_PLAY_PUBLISHING muss eine Google-Service-Account-JSON enthalten.")
PY
fi
unset ssh_key play_json
if [[ $local_runner == true ]]; then
    export YOLOFORGE_RELEASE_RUNNER_PID=$PPID
    bash scripts/release-runner-local.sh --check
fi

tag=${FACTORY_RELEASE_RESUME_TAG:-}
if [[ -n $tag ]]; then
    [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die 'Release-Tag im Format vX.Y.Z angeben.'
else
    bash "$deploy" --prepare
    tag=$(git describe --tags --exact-match --match 'v[0-9]*' HEAD)
fi
commit=$(git rev-parse HEAD)
tag_object=$(git rev-parse --verify "refs/tags/$tag")
[[ $(git rev-parse --verify "$tag_object^{commit}") == "$commit" ]] ||
    die "$tag muss auf HEAD von main zeigen. Den zugehörigen Checkout verwenden."
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
[[ $tag == "v$version" ]] || die "$tag stimmt nicht mit der Workspace-Version $version überein."
python3 scripts/release-check.py --require --commit "refs/tags/$tag"
printf 'Release %s: Bei einem Fehler nach dem Tag dasselbe Release mit RESUME_TAG=%s wiederholen.\n' "$tag" "$tag"

# Build artifacts from the same commit the gate verified, not a mutable checkout.
mkdir "$scratch/source"
git archive "$commit" | tar -x -C "$scratch/source"
if [[ $local_runner == true ]]; then
    runner_target="$scratch/runner-target"
    (cd "$scratch/source"; cargo build --locked --release -p factory-runner --target-dir "$runner_target")
fi
printf 'Lokaler Workspace-Build und signierter Android-Build für %s\n' "$tag"
(cd "$scratch/source"; cargo build --locked --workspace; python3 scripts/android-release.py)

if [[ $play == true ]]; then
    printf 'Signiertes AAB für %s an Google Play Internal Testing übergeben\n' "$tag"
    "$play_python" scripts/publish-play-bundle.py \
        --key "$play_key" --aab "$scratch/source/dist/yoloforge-android-$tag.aab"
    printf 'Google-Play-Upload für Internal Testing abgeschlossen.\n'
fi

if [[ $rs9tm == true ]]; then
    printf 'Rollout von %s auf rs9tm einplanen\n' "$tag"
    bash "$deploy" --queue "$tag"
fi
if [[ $local_runner == true ]]; then
    bash scripts/release-runner-local.sh "$runner_target/release/factory-runner"
fi
