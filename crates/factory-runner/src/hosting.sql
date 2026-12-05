CREATE TABLE hosting_publications (
    command_id TEXT PRIMARY KEY NOT NULL REFERENCES commands(id),
    request_id TEXT NOT NULL UNIQUE,
    provider TEXT NOT NULL CHECK(provider IN ('github','forgejo')),
    api_url TEXT NOT NULL,
    remote_repository TEXT NOT NULL,
    git_remote TEXT NOT NULL,
    repository_path TEXT NOT NULL,
    base_branch TEXT NOT NULL,
    commit_oid TEXT NOT NULL,
    head_branch TEXT NOT NULL,
    push_attempted INTEGER NOT NULL CHECK(push_attempted IN (0,1)),
    push_connection_failed INTEGER NOT NULL CHECK(push_connection_failed IN (0,1) AND push_connection_failed<=push_attempted),
    create_attempted INTEGER NOT NULL CHECK(create_attempted IN (0,1)),
    url TEXT
);
CREATE TRIGGER hosting_publication_identity BEFORE UPDATE ON hosting_publications
WHEN NEW.command_id IS NOT OLD.command_id OR NEW.request_id IS NOT OLD.request_id
  OR NEW.provider IS NOT OLD.provider OR NEW.api_url IS NOT OLD.api_url
  OR NEW.remote_repository IS NOT OLD.remote_repository OR NEW.git_remote IS NOT OLD.git_remote
  OR NEW.repository_path IS NOT OLD.repository_path OR NEW.base_branch IS NOT OLD.base_branch
  OR NEW.commit_oid IS NOT OLD.commit_oid OR NEW.head_branch IS NOT OLD.head_branch
  OR NEW.push_attempted<OLD.push_attempted OR NEW.create_attempted<OLD.create_attempted
  OR (OLD.url IS NOT NULL AND NEW.url IS NOT OLD.url)
BEGIN
    SELECT RAISE(ABORT,'Hosting publication identity and confirmed evidence are immutable');
END;
