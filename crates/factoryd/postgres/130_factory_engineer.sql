-- Relocation preserves the previous execution, native identity and files.
CREATE TABLE factory_engineer_origins (
    previous_command_id text COLLATE "C" PRIMARY KEY REFERENCES commands(id),
    direct_id text COLLATE "C" NOT NULL REFERENCES directs(id)
);
CREATE INDEX factory_engineer_origins_direct ON factory_engineer_origins(direct_id);
