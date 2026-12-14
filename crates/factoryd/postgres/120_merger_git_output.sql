-- A missing row means this invocation predates output capture, not that Git was silent.
CREATE TABLE project_merger_git_output (
    operation_sequence bigint PRIMARY KEY REFERENCES project_merger_git_operations(sequence) ON DELETE CASCADE,
    stdout bytea NOT NULL CHECK(octet_length(stdout)<=65536),
    stderr bytea NOT NULL CHECK(octet_length(stderr)<=65536),
    truncated boolean NOT NULL
);
