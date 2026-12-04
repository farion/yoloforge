-- Replace both immutable primary records in place, retaining rowids and FKs.
ALTER TABLE reviews
    ALTER COLUMN data DROP NOT NULL,
    DROP CONSTRAINT reviews_data_check,
    ADD COLUMN kind text CHECK(kind IN ('review','integrate')),
    ADD COLUMN target_branch text,
    ADD COLUMN target_commit text,
    ADD COLUMN checkpoint_command text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    ADD COLUMN checkpoint_commit text,
    ADD COLUMN checkpoint_sha256 text,
    ADD COLUMN checkpoint_bytes numeric(20,0) CHECK(checkpoint_bytes BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN test_command text,
    ADD COLUMN review_command text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    ADD COLUMN candidate_commit text,
    ADD CONSTRAINT reviews_variant CHECK(kind IS NULL OR
        (kind='review' AND checkpoint_command IS NOT NULL AND checkpoint_commit IS NOT NULL
            AND checkpoint_sha256 IS NOT NULL AND checkpoint_bytes IS NOT NULL AND test_command IS NOT NULL
            AND review_command IS NULL AND candidate_commit IS NULL)
        OR (kind='integrate' AND review_command IS NOT NULL AND candidate_commit IS NOT NULL
            AND checkpoint_command IS NULL AND checkpoint_commit IS NULL AND checkpoint_sha256 IS NULL
            AND checkpoint_bytes IS NULL AND test_command IS NULL));
ALTER TABLE hosted_reviews
    ALTER COLUMN data DROP NOT NULL,
    DROP CONSTRAINT hosted_reviews_data_check,
    ADD COLUMN candidate_commit text,
    ADD COLUMN target_branch text,
    ADD COLUMN publication_branch text,
    ADD COLUMN repository text,
    ADD COLUMN url text;
