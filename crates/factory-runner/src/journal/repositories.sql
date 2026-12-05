CREATE TABLE repositories (
    path TEXT PRIMARY KEY NOT NULL,
    binding_directory TEXT NOT NULL,
    source TEXT NOT NULL,
    branch TEXT NOT NULL,
    create_local INTEGER NOT NULL CHECK(create_local IN (0,1)),
    attempted INTEGER NOT NULL CHECK(attempted IN (0,1)),
    ready INTEGER NOT NULL CHECK(ready IN (0,1) AND ready<=attempted),
    bound INTEGER NOT NULL CHECK(bound IN (0,1) AND bound<=ready)
);
-- Failed attempts remain independently addressable. Only a confirmed selection
-- owns the directory; a second successful attempt must not replace it.
CREATE UNIQUE INDEX repository_bound_directory ON repositories(binding_directory) WHERE bound=1;
ALTER TABLE commands ADD COLUMN repository_path TEXT REFERENCES repositories(path);

-- Integrity guards only: no synchronization, projections or duplicate data.
CREATE TRIGGER repository_identity_guard BEFORE UPDATE ON repositories
WHEN NEW.path IS NOT OLD.path OR NEW.binding_directory IS NOT OLD.binding_directory
  OR NEW.source IS NOT OLD.source OR NEW.branch IS NOT OLD.branch
  OR NEW.create_local IS NOT OLD.create_local
  OR NEW.attempted<OLD.attempted OR NEW.ready<OLD.ready OR NEW.bound<OLD.bound
BEGIN
    SELECT RAISE(ABORT,'Repository identity is immutable and progress cannot be rewound');
END;
CREATE TRIGGER command_repository_guard BEFORE UPDATE OF repository_path ON commands
WHEN OLD.repository_path IS NOT NULL AND NEW.repository_path IS NOT OLD.repository_path
BEGIN
    SELECT RAISE(ABORT,'Command repository reference is immutable');
END;
