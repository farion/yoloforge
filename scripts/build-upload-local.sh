#!/usr/bin/env bash
# Build the current checkout or fetch a published release, then upload packages.
# Does not run Ansible or restart services.
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
source "$root/scripts/release-rs9tm-ssh.sh"
gate=(--scope source --scope native)
if [[ ${YOLOFORGE_RELEASE_ANDROID:-true} == true ]]; then gate+=(--scope android); fi
gate+=(--product server)
if [[ ${YOLOFORGE_RELEASE_LOCAL_RUNNER:-false} == true ]]; then gate+=(--product local-runner); fi
destination=/opt/localbox/yoloforgeincoming
published=
local_tag=
if [[ $# -ne 0 ]]; then
    if [[ $# -ne 2 || ( $1 != --release && $1 != --local-tag ) || ! $2 =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[a-zA-Z0-9.-]+)?$ ]]; then
        printf 'Usage: %s [--release vX.Y.Z | --local-tag vX.Y.Z]\n' "$0" >&2
        exit 2
    fi
    if [[ $1 == --release ]]; then published=$2; else local_tag=$2; fi
fi
scratch=${TMPDIR:-/tmp}
if [[ -d /tmp/opencode && -z ${TMPDIR:-} ]]; then
    scratch=/tmp/opencode
fi
build=$(mktemp -d "$scratch/yoloforge-build.XXXXXXXX")
trap 'rm -rf -- "$build"' EXIT
mkdir -p "$build"/{source,packages}

if [[ -n $published ]]; then
    version=$published
    base="https://github.com/farion/yoloforge/releases/download/$version"
    for kind in server runner; do
        name="yoloforge-$kind-$version-linux-x86_64.tar.gz"
        curl -fsSL --retry 2 "$base/$name" -o "$build/packages/$name"
        curl -fsSL --retry 2 "$base/$name.sha256" -o "$build/packages/$name.sha256"
    done
    (cd -- "$build/packages" && sha256sum --check -- *.sha256)
    prefix=release
else
    source_ref=${local_tag:+refs/tags/$local_tag}
    source_ref=${source_ref:-HEAD}
    if [[ -n $local_tag ]]; then
        # A release is an immutable, fully verified snapshot. Factory may
        # integrate newer work into main while the release gate/build runs.
            python3 "$root/scripts/release-check.py" "${gate[@]}" --require --commit "$source_ref"
        git -C "$root" merge-base --is-ancestor "$source_ref" refs/heads/main || {
            printf 'Verified release %s is no longer reachable from main.\n' "$source_ref" >&2
            exit 1
        }
    elif git -C "$root" show-ref --verify --quiet refs/heads/main &&
        ! git -C "$root" merge-base --is-ancestor refs/heads/main "$source_ref"; then
        printf 'Release source %s omits commits already integrated in local main. Rebase the release branch onto main before building; do not deploy an older integration base.\n' "$source_ref" >&2
        exit 1
    fi
    common=$(git -C "$root" rev-parse --path-format=absolute --git-common-dir)
    for marker in "$common/yoloforge-deployed-source" "$common/yoloforge-queued-source"; do
        [[ -f $marker ]] || continue
        previous=$(cat -- "$marker")
        if [[ ! $previous =~ ^[0-9a-f]{40}$ ]] ||
            ! git -C "$root" merge-base --is-ancestor "$previous" "$source_ref"; then
            printf 'Release source %s does not include a previously deployed or scheduled release (%s). Integrate that release into the target branch before building. No packages uploaded.\n' "$source_ref" "$previous" >&2
            exit 1
        fi
    done
    if [[ -n $local_tag ]]; then
        git -C "$root" archive "refs/tags/$local_tag" | tar -x -C "$build/source"
    else
        # Include local changes, but not .git, ignored local state, or generated output.
        git -C "$root" ls-files -z --cached --others --exclude-standard |
            rsync -a --ignore-missing-args --from0 --files-from=- "$root/" "$build/source/"
    fi
    version=$(python3 -c 'import sys, tomllib; print("v" + tomllib.load(open(sys.argv[1], "rb"))["workspace"]["package"]["version"])' \
        "$build/source/Cargo.toml")
    if [[ -n $local_tag && $version != "$local_tag" ]]; then
        printf 'Tag %s does not match Cargo version %s\n' "$local_tag" "$version" >&2
        exit 1
    fi

    if [[ -n $local_tag ]]; then
        binaries=$(python3 "$root/scripts/release-check.py" "${gate[@]}" --require \
            --commit "$source_ref" --binaries server)
    else
        # Developer packaging also uses the persistent builder, but must not
        # reuse immutable artifacts under HEAD when local source differs.
        binaries=$(python3 - "$root/scripts" "$build/source" "$common" <<'PY'
import hashlib
import os
from pathlib import Path
import sys
sys.path.insert(0, sys.argv[1])
import release_native
source = Path(sys.argv[2])
tree = hashlib.sha256()
for path in sorted(source.rglob("*")):
    if path.is_file():
        tree.update(str(path.relative_to(source)).encode() + b"\0")
        tree.update(bytes.fromhex(release_native.digest(path)))
# Build output goes to stderr; command substitution returns only the path.
with os.fdopen(os.dup(1), "w") as output:
    os.dup2(2, 1)
    receipt = release_native.build(source, sys.argv[3], tree.hexdigest(), "server", dict(os.environ))
    print(release_native.verify(receipt, tree.hexdigest(), "server"), file=output)
PY
)
    fi

for kind in server runner; do
    python3 "$build/source/scripts/package-release.py" --kind "$kind" --os linux \
        --arch x86_64 --version "$version" --binaries "$binaries" \
        --output "$build/packages"
done
    prefix=local-build
fi

stage=$("${ssh[@]}" bash -s -- "$destination" <<'REMOTE'
set -euo pipefail
stage=$(sudo -n mktemp -d "$1/.incoming.XXXXXXXX")
sudo -n chown "$(id -u):$(id -g)" "$stage"
printf '%s\n' "$stage"
REMOTE
)
if [[ ! $stage =~ ^${destination}/\.incoming\.[a-zA-Z0-9]{8}$ ]]; then
    printf 'Unexpected staging directory: %s\n' "$stage" >&2
    exit 1
fi

"${scp[@]}" "$build/packages/"*.tar.gz "$build/packages/"*.tar.gz.sha256 "$host:$stage/"
"${ssh[@]}" bash -s -- "$stage" "$version" "$prefix" <<'REMOTE'
set -euo pipefail
stage=$1
version=$2
cd -- "$stage"
sha256sum --check -- *-linux-x86_64.tar.gz.sha256
cd -- ..
release="$3-$version-${stage##*.}"
chmod 0755 -- "$stage"
sudo -n mv -T -- "$stage" "$release"
printf 'Packages: %s/%s\n' "$PWD" "$release"
REMOTE
