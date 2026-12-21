-- Durable invalidation, not a second copy of token measurements. Each process
-- rebuilds its in-memory cache once, then reloads only changed commands.
CREATE TABLE token_projection_work (
    command_id text PRIMARY KEY,
    revision bigserial NOT NULL
);
CREATE FUNCTION factory_token_projection_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' THEN
        INSERT INTO token_projection_work(command_id) VALUES(OLD.command_id)
            ON CONFLICT(command_id) DO UPDATE SET revision=excluded.revision;
        RETURN OLD;
    END IF;
    INSERT INTO token_projection_work(command_id) VALUES(NEW.command_id)
        ON CONFLICT(command_id) DO UPDATE SET revision=excluded.revision;
    IF TG_OP='UPDATE' AND OLD.command_id IS DISTINCT FROM NEW.command_id THEN
        INSERT INTO token_projection_work(command_id) VALUES(OLD.command_id)
            ON CONFLICT(command_id) DO UPDATE SET revision=excluded.revision;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER token_projection_dirty AFTER INSERT OR UPDATE OR DELETE ON archive_messages
    FOR EACH ROW EXECUTE FUNCTION factory_token_projection_dirty();
