-- Original file bytes only. No serialized business entities are stored here.
CREATE TABLE input_blobs (
    digest text COLLATE "C" PRIMARY KEY CHECK(length(digest)=64),
    content bytea NOT NULL
);
