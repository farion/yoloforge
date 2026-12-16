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
rs9tm=${FACTORY_RELEASE_DEPLOY_RS9TM-false}
github=${FACTORY_RELEASE_PUSH_GITHUB-false}
play=${FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL-false}
for choice in "$rs9tm" "$github" "$play"; do
    [[ $choice == true || $choice == false ]] || die 'Release-Ziele müssen true oder false sein.'
done
[[ $rs9tm == true || $github == true || $play == true ]] || die 'Mindestens ein Release-Ziel auswählen.'

tools=(cargo python3)
if [[ $rs9tm == true ]]; then tools+=(docker ssh scp); fi
if [[ $play == true ]]; then tools+=(fastlane); fi
for tool in "${tools[@]}"; do
    command -v "$tool" >/dev/null || die "Auf diesem Runner fehlt $tool. Installieren oder einen anderen Runner auswählen."
done
if [[ $github == true ]]; then
    remote=$(git remote get-url --push --all origin) || die 'GitHub-Remote origin fehlt.'
    case "$remote" in
        https://github.com/farion/yoloforge.git|git@github.com:farion/yoloforge.git|ssh://git@github.com/farion/yoloforge.git) ;;
        *) die 'Die Push-URL von origin muss auf github.com/farion/yoloforge zeigen.' ;;
    esac
fi
if [[ $play == true ]]; then
    play_key=${YOLOFORGE_PLAY_SERVICE_ACCOUNT_JSON:-${XDG_DATA_HOME:-$HOME/.local/share}/yoloforge/signing/android/play-service-account.json}
    [[ -f $play_key && -r $play_key ]] || die 'Google Play benötigt eine lesbare Service-Account-JSON auf dem Runner (YOLOFORGE_PLAY_SERVICE_ACCOUNT_JSON).'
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

printf 'Lokaler Cargo-Build für %s\n' "$tag"
cargo build --locked --workspace
printf 'Signierter Android-Build für %s\n' "$tag"
python3 scripts/android-release.py

if [[ $github == true ]]; then
    printf 'main und %s an GitHub übergeben\n' "$tag"
    GIT_TERMINAL_PROMPT=0 git push --atomic --no-follow-tags origin \
        "$commit:refs/heads/main" "$tag_object:refs/tags/$tag"
    printf 'GitHub-Push abgeschlossen.\n'
fi

if [[ $play == true ]]; then
    printf 'Signiertes AAB für %s an Google Play Internal Testing übergeben\n' "$tag"
    CI=1 FASTLANE_SKIP_UPDATE_CHECK=1 FASTLANE_OPT_OUT_USAGE=1 fastlane supply \
        --json_key "$play_key" --package_name com.trigonmedia.yoloforge \
        --aab "dist/yoloforge-android-$tag.aab" --track internal --release_status completed \
        --skip_upload_apk true --skip_upload_metadata true --skip_upload_changelogs true \
        --metadata_path android/fastlane/metadata/android \
        --skip_upload_images false --skip_upload_screenshots true
    printf 'Google-Play-Upload für Internal Testing abgeschlossen.\n'
fi

if [[ $rs9tm == true ]]; then
    printf 'Rollout von %s auf rs9tm einplanen\n' "$tag"
    exec bash "$deploy" --queue "$tag"
fi
