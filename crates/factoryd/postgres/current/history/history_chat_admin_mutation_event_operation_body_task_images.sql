CREATE TABLE history_chat_admin_mutation_event_operation_body_task_images (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_chat_admin_mutation_event(version_id) ON DELETE CASCADE,
    record_root_present boolean,
    name_present boolean,
    name_value bytea,
    CHECK(name_present IS TRUE OR name_value IS NULL),
    CHECK(name_present IS NOT TRUE OR name_value IS NOT NULL),
    mime_present boolean,
    mime_value bytea,
    CHECK(mime_present IS TRUE OR mime_value IS NULL),
    CHECK(mime_present IS NOT TRUE OR mime_value IS NOT NULL),
    data_present boolean,
    data_value bytea,
    data_digest bytea REFERENCES history_attachment_blobs(digest),
    CONSTRAINT history_attachment_single_copy CHECK ((data_value IS NULL OR data_digest IS NULL) AND (data_value IS NOT NULL OR data_digest IS NOT NULL)=COALESCE(data_present,false))
);
CREATE INDEX history_attachment_282b658a0d18d166b0a214da975d57b0 ON history_chat_admin_mutation_event_operation_body_task_images(data_digest);
CREATE INDEX history_attachment_pending_282b658a0d18d166b0a214da975d57b0 ON history_chat_admin_mutation_event_operation_body_task_images(version_id) WHERE data_value IS NOT NULL;
CREATE TRIGGER history_attachment_intern BEFORE INSERT OR UPDATE OF data_value,data_digest ON history_chat_admin_mutation_event_operation_body_task_images FOR EACH ROW EXECUTE FUNCTION factory_history_attachment_intern();
CREATE TRIGGER history_attachment_collect AFTER DELETE OR UPDATE ON history_chat_admin_mutation_event_operation_body_task_images FOR EACH ROW EXECUTE FUNCTION factory_history_attachment_collect();

