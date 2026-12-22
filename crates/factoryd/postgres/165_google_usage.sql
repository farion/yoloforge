-- Optional, read-only Google Cloud quota access. Never sent to model runners.
CREATE TABLE google_usage_settings (
    access_id TEXT COLLATE "C" PRIMARY KEY REFERENCES model_access_bindings(access_id) ON DELETE CASCADE,
    project_id TEXT COLLATE "C" NOT NULL,
    client_email TEXT COLLATE "C" NOT NULL,
    private_key_id TEXT COLLATE "C" NOT NULL,
    ciphertext BYTEA NOT NULL,
    generation TEXT COLLATE "C" NOT NULL
);
