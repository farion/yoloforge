#!/usr/bin/env bash
# Shared local and CI entry point. The quick preflight stays offline and JVM-free.
set -euo pipefail
cd "$(dirname "$0")/.."

case "${1:---check}" in
    --check) check=(--check); kotlin=(--dry-run --set-exit-if-changed) ;;
    --write) check=(); kotlin=() ;;
    *) echo "Usage: bash scripts/format.sh [--check|--write]" >&2; exit 2 ;;
esac

jar="${XDG_CACHE_HOME:-$HOME/.cache}/yoloforge/tools/ktfmt-0.58-with-dependencies.jar"
if [[ ! -f "$jar" ]]; then
    mkdir -p "$(dirname "$jar")"
    curl --fail --location --remove-on-error --output "$jar" \
        "https://repo.maven.apache.org/maven2/com/facebook/ktfmt/0.58/${jar##*/}"
fi
echo "0369a4351367b0de2374b0f1c3962ef7d5d222a4bc58d7197d06948d46e4bea5  $jar" | sha256sum --check

# Explicit inputs include external test modules, even when included through include!.
find crates spikes -name '*.rs' -type f -print0 |
    xargs -0 rustfmt --edition 2021 --config skip_children=true "${check[@]}"
ruff=(ruff)
if ! command -v ruff >/dev/null; then
    ruff=(uvx ruff@0.14.10)
fi
"${ruff[@]}" format --no-cache "${check[@]}" scripts docs android/tools spikes
# The generated IntentState.kt is checked byte-for-byte by generate-intent-states.py.
find android/app/src android/shared/src -name '*.kt' -type f \
    ! -path 'android/shared/src/commonMain/kotlin/dev/yoloforge/mobile/IntentState.kt' -print0 |
    xargs -0 java -jar "$jar" --kotlinlang-style "${kotlin[@]}"
