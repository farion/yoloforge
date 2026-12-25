#[cfg(test)]
pub(super) const CONFIRMED_SQL: &str = "EXISTS(SELECT 1 FROM integration_main_deliveries md
    JOIN project_main_targets mt ON mt.project_id=md.project_id AND mt.revision=md.target_revision
        AND mt.runner_id=md.runner_id AND mt.path=md.path AND mt.branch=md.branch
    JOIN projects mp ON mp.id=md.project_id AND mp.base_branch=md.branch
    WHERE md.integration_sequence=i.sequence AND md.project_id=i.project_id
        AND md.state='confirmed' AND md.required_oid=i.result_oid)";
