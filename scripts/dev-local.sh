#!/usr/bin/env bash
# Isolated local UI/runner playground; credentials and SQLite survive restarts.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
mode="${1:-help}"
case "$mode" in
  server|gui|runner|claude-runner|snapshot) shift ;;
  *) echo "Usage: bash scripts/dev-local.sh {server|gui|runner|claude-runner|snapshot} [extra arguments]"
     echo "Start server in terminal 1, gui in terminal 2, optionally runner or claude-runner in terminal 3."
     exit 0 ;;
esac
data="$PWD/.factory-data/local-test"
mkdir -p "$data"
chmod 700 "$data"
python3 - "$data" <<'PY'
import os, secrets, sys, tempfile, uuid
directory = sys.argv[1]
for name, value in [('access.token', secrets.token_hex(32)), ('runner-id', str(uuid.uuid4())), ('claude-runner-id', str(uuid.uuid4()))]:
    fd, temporary = tempfile.mkstemp(dir=directory)
    try:
        with os.fdopen(fd, 'w') as f:
            f.write(value + '\n')
            f.flush()
            os.fsync(f.fileno())
        try:
            os.link(temporary, os.path.join(directory, name))
        except FileExistsError:
            pass
    finally:
        os.unlink(temporary)
PY
unset FACTORY_TOKEN
export FACTORY_TOKEN_FILE="$data/access.token"
url="http://127.0.0.1:17432"
# Database, journals and worktrees; move them when a parent directory has a .opencode folder,
# which factoryd and OpenCode refuse (e.g. FACTORY_LOCAL_STATE=/Users/Shared/yoloforge-local).
state="${FACTORY_LOCAL_STATE:-$data}"
mkdir -p "$state"
database="$state/factory.sqlite3"
case "$mode" in
  server) exec cargo run --locked --bin factoryd -- --listen 127.0.0.1:17432 --database "$database" "$@" ;;
  gui) exec cargo run --locked -p factory-gui --bin yoloforge-gui -- --server "$url" "$@" ;;
  snapshot) exec cargo run --locked --bin factory -- --server "$url" --snapshot "$@" ;;
  runner)
    key="$database.opencode/model.key"
    if [[ ! -f "$key" ]]; then
      echo "Erst den lokalen Factory-Server starten." >&2
      exit 1
    fi
    python3 - "$state/runner-opencode.json" "$key" <<'PY'
import json, os, pathlib, sys, tempfile
settings, key = sys.argv[1:]
with tempfile.NamedTemporaryFile(mode="w", dir=pathlib.Path(settings).parent, delete=False) as f:
    json.dump({"port": 17434, "model_key_file": key}, f)
os.replace(f.name, settings)
PY
    exec cargo run --locked --bin factory-runner -- --server "$url" \
      --id "$(cat "$data/runner-id")" --name Local-Test --location local \
      --journal "$state/runner.sqlite3" --workspace-root "$state/worktrees" \
      --managed-opencode "$state/runner-opencode.json" "$@" ;;
  claude-runner)
    # Installed Claude Code with its own login (docs/agent-backends.md §9.6).
    [[ -d backends/claude-code/node_modules ]] || (cd backends/claude-code && npm ci)
    [[ -z "${ANTHROPIC_API_KEY:-}" ]] || echo "Hinweis: ANTHROPIC_API_KEY ist gesetzt und hat Vorrang vor dem Claude-Abo." >&2
    exec cargo run --locked --bin factory-runner -- --server "$url" \
      --id "$(cat "$data/claude-runner-id")" --name Claude-Test --location local \
      --journal "$state/claude-runner.sqlite3" --workspace-root "$state/claude-worktrees" \
      --agent-backend claude-code --claude-sidecar backends/claude-code "$@" ;;
esac
