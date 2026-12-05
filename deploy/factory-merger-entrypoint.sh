#!/bin/sh
set -eu
# Only this credential directory is shared with the Factory. Its database,
# bootstrap secret and Git storage are deliberately absent from this container.
while [ ! -s /merger-access/worker-id ] || [ ! -s /merger-access/worker-token ] || [ ! -s /merger-access/runtime.json ]; do
    sleep 1
done
export FACTORY_TOKEN_FILE=/merger-access/worker-token
export FACTORY_MERGER_WORKER=1
exec /usr/local/bin/factory-runner \
    --server http://127.0.0.1:7432 \
    --id "$(cat /merger-access/worker-id)" \
    --name "Factory Merger Worker" --location server \
    --managed-opencode /merger-access/runtime.json \
    --journal /data/merger.sqlite3 --workspace-root /data/workspaces
