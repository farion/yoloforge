CREATE TABLE checkpoint_operations (
    command_id TEXT PRIMARY KEY NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    committed_only INTEGER NOT NULL CHECK(committed_only IN (0,1)),
    origin_runner TEXT,
    origin_repository TEXT,
    origin_path TEXT,
    origin_base_branch TEXT,
    project_id TEXT NOT NULL,
    goal TEXT NOT NULL,
    branch TEXT NOT NULL,
    predecessor_command TEXT,
    predecessor_commit TEXT,
    predecessor_sha256 TEXT,
    predecessor_bytes TEXT,
    toolchain TEXT NOT NULL,
    start_command TEXT NOT NULL,
    test_command TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    tokenizer TEXT CHECK(tokenizer IN ('cl100k_base','o200k_base','p50k_base')),
    knowledge_tokens TEXT,
    knowledge TEXT NOT NULL,
    archives_may_be_incomplete INTEGER NOT NULL CHECK(archives_may_be_incomplete IN (0,1)),
    workspace_path TEXT NOT NULL,
    workspace_branch TEXT NOT NULL,
    workspace_base_commit TEXT NOT NULL,
    directory TEXT NOT NULL,
    parent TEXT NOT NULL,
    tree TEXT NOT NULL,
    commit_oid TEXT NOT NULL,
    bundle_path TEXT,
    bundle_sha256 TEXT,
    bundle_bytes TEXT,
    manifest_path TEXT,
    CHECK((origin_runner IS NULL AND origin_repository IS NULL AND origin_path IS NULL AND origin_base_branch IS NULL)
       OR (origin_runner IS NOT NULL AND origin_repository IS NOT NULL AND origin_path IS NOT NULL AND origin_base_branch IS NOT NULL)),
    CHECK((predecessor_command IS NULL AND predecessor_commit IS NULL AND predecessor_sha256 IS NULL AND predecessor_bytes IS NULL)
       OR (predecessor_command IS NOT NULL AND predecessor_commit IS NOT NULL AND predecessor_sha256 IS NOT NULL AND predecessor_bytes IS NOT NULL)),
    CHECK((tokenizer IS NULL) = (knowledge_tokens IS NULL)),
    CHECK((bundle_path IS NULL AND bundle_sha256 IS NULL AND bundle_bytes IS NULL AND manifest_path IS NULL)
       OR (bundle_path IS NOT NULL AND bundle_sha256 IS NOT NULL AND bundle_bytes IS NOT NULL AND manifest_path IS NOT NULL)),
    CHECK(predecessor_bytes IS NULL OR (predecessor_bytes NOT GLOB '*[^0-9]*' AND length(predecessor_bytes) BETWEEN 1 AND 20
       AND (predecessor_bytes='0' OR substr(predecessor_bytes,1,1)<>'0')
       AND (length(predecessor_bytes)<20 OR predecessor_bytes<='18446744073709551615'))),
    CHECK(knowledge_tokens IS NULL OR (knowledge_tokens NOT GLOB '*[^0-9]*' AND length(knowledge_tokens) BETWEEN 1 AND 20
       AND (knowledge_tokens='0' OR substr(knowledge_tokens,1,1)<>'0')
       AND (length(knowledge_tokens)<20 OR knowledge_tokens<='18446744073709551615'))),
    CHECK(bundle_bytes IS NULL OR (bundle_bytes NOT GLOB '*[^0-9]*' AND length(bundle_bytes) BETWEEN 1 AND 20
       AND (bundle_bytes='0' OR substr(bundle_bytes,1,1)<>'0')
       AND (length(bundle_bytes)<20 OR bundle_bytes<='18446744073709551615')))
);
CREATE TABLE checkpoint_sources (
    command_id TEXT NOT NULL REFERENCES checkpoint_operations(command_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    source_id TEXT NOT NULL,
    PRIMARY KEY(command_id,position)
);
CREATE TABLE checkpoint_tickets (
    command_id TEXT NOT NULL REFERENCES checkpoint_operations(command_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    ticket_id TEXT NOT NULL,
    PRIMARY KEY(command_id,position)
);
CREATE TABLE checkpoint_proofs (
    command_id TEXT NOT NULL REFERENCES checkpoint_operations(command_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    container_id TEXT NOT NULL,
    started_at TEXT NOT NULL,
    daemon_id TEXT NOT NULL,
    observed_ms TEXT NOT NULL CHECK(observed_ms NOT GLOB '*[^0-9]*' AND length(observed_ms) BETWEEN 1 AND 20
       AND (observed_ms='0' OR substr(observed_ms,1,1)<>'0')
       AND (length(observed_ms)<20 OR observed_ms<='18446744073709551615')),
    PRIMARY KEY(command_id,position)
);
