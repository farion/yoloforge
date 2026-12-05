CREATE TABLE session_observations (
    command_id TEXT PRIMARY KEY NOT NULL REFERENCES commands(id),
    session_id TEXT NOT NULL,
    session_title TEXT,
    activity TEXT,
    revision TEXT NOT NULL CHECK(
        length(revision) BETWEEN 1 AND 20 AND revision NOT GLOB '*[^0-9]*'
        AND (revision='0' OR substr(revision,1,1)<>'0')
        AND (length(revision)<20 OR revision<='18446744073709551615')),
    captured_ms TEXT NOT NULL CHECK(
        length(captured_ms) BETWEEN 1 AND 20 AND captured_ms NOT GLOB '*[^0-9]*'
        AND (captured_ms='0' OR substr(captured_ms,1,1)<>'0')
        AND (length(captured_ms)<20 OR captured_ms<='18446744073709551615')),
    older_omitted INTEGER NOT NULL CHECK(older_omitted IN (0,1))
);
CREATE TABLE session_observation_messages (
    command_id TEXT NOT NULL REFERENCES session_observations(command_id),
    position INTEGER NOT NULL CHECK(position>=0),
    message_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    text TEXT NOT NULL,
    truncated INTEGER NOT NULL CHECK(truncated IN (0,1)),
    PRIMARY KEY(command_id,position)
);
CREATE TRIGGER session_observation_identity BEFORE UPDATE ON session_observations
WHEN NEW.command_id IS NOT OLD.command_id OR NEW.session_id IS NOT OLD.session_id
    OR length(NEW.revision)<length(OLD.revision)
    OR (length(NEW.revision)=length(OLD.revision) AND NEW.revision<OLD.revision)
    OR (NEW.revision=OLD.revision AND (
        NEW.session_title IS NOT OLD.session_title OR NEW.activity IS NOT OLD.activity
        OR NEW.captured_ms IS NOT OLD.captured_ms OR NEW.older_omitted IS NOT OLD.older_omitted))
BEGIN
    SELECT RAISE(ABORT,'Session identity and committed observation revisions cannot be changed');
END;
