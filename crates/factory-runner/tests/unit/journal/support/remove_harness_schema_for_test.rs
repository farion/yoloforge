#[cfg(test)]
pub(crate) fn remove_harness_schema_for_test(db:&Connection) {
    db.execute_batch("DROP TABLE workspace_harness_instructions; DROP TABLE git_harness_instructions;").unwrap();
    for table in ["workspaces","target_git_executions"] {
        for column in ["harness_instructions_present","harness_mcp_present","harness_servers_present"] {
            db.execute_batch(&format!("ALTER TABLE {table} DROP COLUMN {column}")).unwrap();
        }
    }
}
