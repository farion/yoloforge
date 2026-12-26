-- Current answer attachments.
CREATE TABLE question_answer_images (
    question_id text COLLATE "C" NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    position integer NOT NULL CHECK (position >= 0 AND position < 4),
    name text NOT NULL,
    mime text NOT NULL,
    blob_digest text COLLATE "C" NOT NULL REFERENCES input_blobs(digest),
    PRIMARY KEY (question_id, position)
);
CREATE INDEX question_answer_images_blob_idx ON question_answer_images(blob_digest);
