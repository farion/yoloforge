#!/usr/bin/env bash
set -euo pipefail
set +x
# Keep the raw secrets out of child process environments and command arguments.
ssh_key=${FACTORY_INPUT_SSH_RS9TM_KEY:-}
play_json=${FACTORY_INPUT_ANDROID_PLAY_PUBLISHING:-}
android_keystore=${FACTORY_INPUT_ANDROID_KEYSTORE_BASE64:-}
android_password=${FACTORY_INPUT_ANDROID_STORE_PASSWORD:-}
android_alias=${FACTORY_INPUT_ANDROID_KEY_ALIAS:-}
github_username=${FACTORY_INPUT_GITHUB_USERNAME:-}
github_token=${FACTORY_INPUT_GITHUB_TOKEN:-}
unset FACTORY_INPUT_GITHUB_USERNAME FACTORY_INPUT_GITHUB_TOKEN
unset FACTORY_INPUT_SSH_RS9TM_KEY FACTORY_INPUT_ANDROID_PLAY_PUBLISHING
unset FACTORY_INPUT_ANDROID_KEYSTORE_BASE64 FACTORY_INPUT_ANDROID_STORE_PASSWORD FACTORY_INPUT_ANDROID_KEY_ALIAS

die() { printf '%s\n' "$*" >&2; exit 1; }
[[ $(uname -s) == Linux ]] ||
    die 'YoloForge-Releases auf Laptop/Linux starten; Windows ist ein Deployment-Ziel über ssh win.'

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
windows=${FACTORY_RELEASE_DEPLOY_WINDOWS-false}
play=${FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL-false}
push_github=${FACTORY_RELEASE_PUSH_GITHUB-false}
skip_tests=${FACTORY_RELEASE_SKIP_TESTS-false}
[[ $skip_tests == true || $skip_tests == false ]] || die 'skipTests muss true oder false sein.'
export YOLOFORGE_RELEASE_SKIP_TESTS=$skip_tests
for choice in "$rs9tm" "$local_runner" "$windows" "$play" "$push_github"; do
    [[ $choice == true || $choice == false ]] || die 'Release-Ziele müssen true oder false sein.'
done
[[ $rs9tm == true || $local_runner == true || $windows == true || $play == true || $push_github == true ]] || die 'Mindestens ein Release-Ziel auswählen.'
if [[ $push_github == true ]]; then
    [[ -n $github_username ]] || die 'Factory-Wert GITHUB_USERNAME fehlt.'
    [[ -n $github_token ]] || die 'Factory-Secret GITHUB_TOKEN fehlt.'
fi
export YOLOFORGE_RELEASE_ANDROID=$play
export YOLOFORGE_RELEASE_SERVER=$rs9tm
export YOLOFORGE_RELEASE_LOCAL_RUNNER=$local_runner
export YOLOFORGE_RELEASE_WINDOWS=$windows
gate=(--scope source)
if [[ $rs9tm == true || $local_runner == true || $windows == true ]]; then gate+=(--scope native); fi
if [[ $play == true ]]; then gate+=(--scope android); fi
if [[ $rs9tm == true ]]; then gate+=(--product server); fi
if [[ $local_runner == true ]]; then gate+=(--product local-runner); fi
if [[ $windows == true ]]; then gate+=(--product windows-desktop); fi
if [[ $skip_tests == true ]]; then gate+=(--skip-tests); fi
tag=${FACTORY_RELEASE_RESUME_TAG:-}
if [[ -n $tag ]]; then
    [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die 'Release-Tag im Format vX.Y.Z angeben.'
    git show-ref --verify --quiet "refs/tags/$tag" ||
        die "Tag $tag fehlt im Factory-Release-Checkout. Der Factory-Tag-Abgleich muss den Tag vor dem Fortsetzen übertragen."
fi

tools=(python3)
if [[ $rs9tm == true || $local_runner == true || $windows == true ]]; then tools+=(cargo); fi
if [[ $rs9tm == true ]]; then tools+=(docker ssh scp); fi
if [[ $windows == true ]]; then tools+=(ssh scp); fi
for tool in "${tools[@]}"; do
    command -v "$tool" >/dev/null || die "Auf diesem Runner fehlt $tool. Installieren oder einen anderen Runner auswählen."
done
umask 077
[[ -n ${FACTORY_PROJECT_CACHE:-} ]] || die 'Runner-Projektcache für temporäre Release-Dateien fehlt.'
scratch=$(mktemp -d -- "$FACTORY_PROJECT_CACHE/release-tmp.XXXXXXXX") ||
    die 'Temporäres Release-Verzeichnis im Runner-Projektcache konnte nicht angelegt werden.'
trap 'rm -rf -- "$scratch"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
# Keep the release and its child tools off the shared, quota-limited system temp.
export TMPDIR="$scratch" TMP="$scratch" TEMP="$scratch"
# Android signing is a dependency of the selected Android target only.
if [[ $play == true && ( -n $android_keystore || -n $android_password || -n $android_alias ) ]]; then
    FACTORY_INPUT_ANDROID_KEYSTORE_BASE64="$android_keystore" \
    FACTORY_INPUT_ANDROID_STORE_PASSWORD="$android_password" \
    FACTORY_INPUT_ANDROID_KEY_ALIAS="$android_alias" \
        python3 scripts/android_signing.py "$scratch/android-signing"
    export YOLOFORGE_ANDROID_SIGNING_DIR="$scratch/android-signing"
fi
unset android_keystore android_password android_alias
if [[ $play == true ]]; then
    python3 scripts/android-release.py --check-signing
fi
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
    python3 scripts/release_gui_local.py --check
fi
if [[ $windows == true ]]; then
    python3 scripts/release_windows.py --check
fi

if [[ -z $tag ]]; then
    if [[ $push_github == true ]]; then
        FACTORY_INPUT_GITHUB_USERNAME="$github_username" FACTORY_INPUT_GITHUB_TOKEN="$github_token" \
            python3 scripts/push-github-release.py --prepare
    fi
    bash "$deploy" --prepare
    tag=$(git describe --tags --exact-match --match 'v[0-9]*' HEAD)
fi
tag_object=$(git rev-parse --verify "refs/tags/$tag")
commit=$(git rev-parse --verify "$tag_object^{commit}")
git merge-base --is-ancestor "$commit" HEAD ||
    die "$tag ist noch nicht in Factory main enthalten. Die Release-Rückführung integriert den Versionscommit automatisch."
version=$(git show "$commit:Cargo.toml" | python3 -c 'import sys,tomllib; print(tomllib.loads(sys.stdin.read())["workspace"]["package"]["version"])')
[[ $tag == "v$version" ]] || die "$tag stimmt nicht mit der Workspace-Version $version überein."
# Verification receipts are local to the Runner, unlike the synchronized Git
# tag. A resumed release on another Runner verifies the same immutable commit.
if [[ -n ${FACTORY_RELEASE_RESUME_TAG:-} ]]; then
    python3 scripts/release-check.py "${gate[@]}" --commit "$commit"
fi
python3 scripts/release-check.py "${gate[@]}" --require --commit "$commit"
printf 'Release %s: Bei einem Fehler nach dem Tag dasselbe Release mit RESUME_TAG=%s wiederholen.\n' "$tag" "$tag"

if [[ $push_github == true ]]; then
    FACTORY_INPUT_GITHUB_USERNAME="$github_username" FACTORY_INPUT_GITHUB_TOKEN="$github_token" \
        python3 scripts/push-github-release.py --commit "$commit" --tag "$tag" --tag-object "$tag_object"
fi
unset github_username github_token

# Native artifacts already belong to the exact commit verified by the gate.
if [[ $local_runner == true ]]; then
    runner_binaries=$(python3 scripts/release-check.py "${gate[@]}" --require \
        --commit "$commit" --binaries local-runner)
fi
if [[ $windows == true ]]; then
    windows_binaries=$(python3 scripts/release-check.py "${gate[@]}" --require \
        --commit "$commit" --binaries windows-desktop)
fi
if [[ $play == true ]]; then
    mkdir "$scratch/source"
    git archive "$commit" | tar -x -C "$scratch/source"
    printf 'Signierter Android-Build für %s\n' "$tag"
    android_args=(--artifact aab)
    if [[ $skip_tests == true ]]; then android_args+=(--skip-tests); fi
    (cd "$scratch/source"; python3 scripts/android-release.py "${android_args[@]}")
    printf 'Signiertes AAB für %s an Google Play Internal Testing übergeben\n' "$tag"
    "$play_python" scripts/publish-play-bundle.py \
        --key "$play_key" --aab "$scratch/source/dist/yoloforge-android-$tag.aab"
    printf 'Google-Play-Upload für Internal Testing abgeschlossen.\n'
fi

if [[ $rs9tm == true ]]; then
    printf 'Rollout von %s auf rs9tm einplanen\n' "$tag"
    bash "$deploy" --queue "$tag"
fi
if [[ $windows == true ]]; then
    python3 scripts/release_windows.py --binaries "$windows_binaries" --commit "$commit"
fi
# The executing runner must stay alive until all remote deployments have ended.
if [[ $local_runner == true ]]; then
    python3 scripts/release_gui_local.py --binaries "$runner_binaries"
    bash scripts/release-runner-local.sh "$runner_binaries/factory-runner"
fi
