#!/usr/bin/env bash
# Create a local release from main and hand the verified packages to Ansible.
set -euo pipefail

usage() {
    printf 'Usage: %s [--dry-run | --prepare | --resume vX.Y.Z | --queue vX.Y.Z]\n' "$0"
}
die() { printf '%s\n' "$*" >&2; exit 1; }
require_clean_release_source() {
    local changes
    # The deployment tooling runs from the checkout but is not part of the build.
    changes=$(git status --porcelain --untracked-files=normal -- . \
        ':(exclude,top)docs/deployment.md' \
        ':(exclude,top)scripts/build-upload-local.sh' \
        ':(exclude,top)scripts/deploy-local-main.sh')
    if [[ -n $changes ]]; then
        printf '%s\n' "$changes" >&2
        die "Release source has local changes. Commit the listed files to main before deploying them."
    fi
}

mode=release
tag=
case ${1:-} in
    -h|--help) usage; exit 0 ;;
    --dry-run) mode=preview; shift ;;
    --prepare) mode=prepare; shift ;;
    --resume) mode=resume; tag=${2:-}; [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "Invalid release tag"; shift 2 ;;
    --queue) mode=queue; tag=${2:-}; [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "Invalid release tag"; shift 2 ;;
esac
[[ $# == 0 ]] || { usage >&2; exit 2; }

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd -- "$root"
gate=(--scope source)
if [[ ${YOLOFORGE_RELEASE_SERVER:-true} == true || ${YOLOFORGE_RELEASE_LOCAL_RUNNER:-false} == true || ${YOLOFORGE_RELEASE_WINDOWS:-false} == true ]]; then
    gate+=(--scope native)
fi
if [[ ${YOLOFORGE_RELEASE_ANDROID:-true} == true ]]; then gate+=(--scope android); fi
if [[ ${YOLOFORGE_RELEASE_SERVER:-true} == true ]]; then gate+=(--product server); fi
if [[ ${YOLOFORGE_RELEASE_LOCAL_RUNNER:-false} == true ]]; then gate+=(--product local-runner); fi
if [[ ${YOLOFORGE_RELEASE_WINDOWS:-false} == true ]]; then gate+=(--product windows-desktop); fi
if [[ ${YOLOFORGE_RELEASE_SKIP_TESTS:-false} == true ]]; then gate+=(--skip-tests); fi

if [[ $mode == resume || $mode == queue ]]; then
    git merge-base --is-ancestor "refs/tags/$tag" refs/heads/main ||
        die "$tag must exist locally and be reachable from main"
else
    [[ $(git symbolic-ref -q HEAD) == refs/heads/main ]] || die "Check out local main first"
    require_clean_release_source
    head=$(git rev-parse HEAD)
    tag=$(python3 - <<'PY'
import re
import subprocess
import tomllib
from pathlib import Path

version = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
stable = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)(?:-[\w.-]+)?", version)
if not stable:
    raise SystemExit(f"Cannot bump workspace version: {version}")
versions = [tuple(map(int, stable.groups()))]
prefixes = ("refs/tags/", "refs/remotes/github-release/tags/")
references = subprocess.check_output(
    ["git", "for-each-ref", "--format=%(refname)", *prefixes], text=True)
for reference in references.splitlines():
    tag = next((reference[len(prefix):] for prefix in prefixes
                if reference.startswith(prefix)), "")
    match = re.fullmatch(r"v(\d+)\.(\d+)\.(\d+)", tag)
    if match:
        versions.append(tuple(map(int, match.groups())))
major, minor, patch = max(versions)
print(f"v{major}.{minor}.{patch + 1}")
PY
    )
    printf 'Local main %s → %s → rs9tm → Ansible (tag: yoloforge)\n' "$head" "$tag"
    [[ $mode != preview ]] || exit 0
fi

if [[ $mode != prepare ]]; then
    source "$root/scripts/release-rs9tm-ssh.sh"
    "${ssh[@]}" 'cd /opt/install/ansible && test -r inventory.ini && test -r playbook.yml && command -v ansible-playbook >/dev/null' ||
        die "Ansible preflight failed on rs9tm"
fi
if [[ $mode != resume && $mode != queue ]]; then
    [[ $(git symbolic-ref -q HEAD) == refs/heads/main && $(git rev-parse HEAD) == "$head" ]] ||
        die "Checkout changed during preflight"
    require_clean_release_source
    if git show-ref --verify --quiet "refs/tags/$tag"; then die "Tag already exists: $tag"; fi
    python3 - "${tag#v}" <<'PY'
import re
import sys
import tomllib
from pathlib import Path

new = sys.argv[1]
manifest = Path("Cargo.toml")
lock = Path("Cargo.lock")
manifest_text = manifest.read_text()
old = tomllib.loads(manifest_text)["workspace"]["package"]["version"]
local_members = set()
for path in [*Path("crates").glob("*/Cargo.toml"), Path("spikes/opencode/Cargo.toml")]:
    package = tomllib.loads(path.read_text())["package"]
    if package.get("version") == {"workspace": True}:
        local_members.add(package["name"])

chunks = re.split(r"(?=^\[\[package\]\]$)", lock.read_text(), flags=re.M)
updated = set()
for index, chunk in enumerate(chunks[1:], 1):
    package, = tomllib.loads(chunk)["package"]
    if "source" not in package and package["name"] in local_members and package["version"] == old:
        chunks[index] = chunk.replace(f'version = "{old}"\n', f'version = "{new}"\n', 1)
        updated.add(package["name"])
if not updated or updated != local_members:
    raise SystemExit(f"Workspace lock entries could not be updated: {local_members - updated}")

manifest_text, count = re.subn(
    r'(?m)(^\[workspace\.package\]\nversion = ")[^"]+(")$',
    lambda match: match[1] + new + match[2], manifest_text,
)
if count != 1:
    raise SystemExit("Could not update workspace version")
manifest.write_text(manifest_text)
lock.write_text("".join(chunks))
PY
    python3 "$root/docs/api/generate.py"
    git commit --only -m "Release $tag" -- Cargo.toml Cargo.lock \
        docs/api/factoryd.openapi.json docs/api/model-gateway.openapi.json docs/api/factory-gui.openapi.json
    release_commit=$(git rev-parse HEAD)
    python3 "$root/scripts/release-check.py" "${gate[@]}" --commit "$release_commit"
    [[ $(git symbolic-ref -q HEAD) == refs/heads/main ]] || die "Release checkout changed during verification"
    python3 "$root/scripts/release-check.py" "${gate[@]}" --require --commit "$release_commit"
    git merge-base --is-ancestor "$release_commit" refs/heads/main ||
        die "Verified release commit is no longer reachable from main"
    git tag -a "$tag" "$release_commit" -m "Release $tag"
fi
[[ $mode != prepare ]] || exit 0
python3 "$root/scripts/release-check.py" "${gate[@]}" --require --commit "refs/tags/$tag"

printf 'If deployment fails after tagging, retry with --resume %s.\n' "$tag"
log=$(mktemp)
queued_marker=
trap 'rm -f -- "$log"; if [[ -n $queued_marker ]]; then rm -f -- "$queued_marker"; fi' EXIT
bash "$root/scripts/build-upload-local.sh" --local-tag "$tag" | tee "$log"
package_dir=$(sed -n 's/^Packages: //p' "$log" | tail -n 1)
prefix="/opt/localbox/yoloforgeincoming/local-build-$tag-"
[[ $package_dir == "$prefix"* && ${package_dir#"$prefix"} =~ ^[a-zA-Z0-9]{8}$ ]] ||
    die "Unexpected verified package directory: $package_dir"
common=$(git rev-parse --path-format=absolute --git-common-dir)
if [[ $mode == queue ]]; then
    queued_marker=$(mktemp "$common/yoloforge-queued-source.XXXXXXXX")
    git rev-parse "refs/tags/$tag^{commit}" > "$queued_marker"
    # The independent timer lets Factory record the release result before
    # Ansible can restart it. SSH returns the scheduler's status, not Ansible's.
    "${ssh[@]}" bash -s -- "$tag" <<'REMOTE'
set -euo pipefail
cd /opt/install/ansible
ansible=$(command -v ansible-playbook)
unit="yoloforge-release-$1"
sudo -n systemd-run --quiet --collect --unit="$unit" \
    --on-active=30s --timer-property=AccuracySec=1s \
    --uid="$(id -u)" --gid="$(id -g)" --working-directory="$PWD" \
    --setenv=ANSIBLE_GATHER_SUBSET='!all,min' \
    "$ansible" -i inventory.ini playbook.yml -t yoloforge
printf 'Ansible auf rs9tm eingeplant. Rollout-Log: journalctl -u %s.service\n' "$unit"
REMOTE
    mv -f -- "$queued_marker" "$common/yoloforge-queued-source"
else
    # This application rollout needs platform/user facts, not host-wide LVM and
    # mount discovery, which may block on unrelated remote storage.
    "${ssh[@]}" 'cd /opt/install/ansible && ANSIBLE_GATHER_SUBSET="!all,min" ansible-playbook -i inventory.ini playbook.yml -t yoloforge'
    git rev-parse "refs/tags/$tag^{commit}" > "$common/yoloforge-deployed-source"
fi
