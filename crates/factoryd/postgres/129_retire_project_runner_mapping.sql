-- Runner placement belongs to an Intent or a session, never to its project.
-- Clear only the policy restriction inherited from the retired project mapping.
UPDATE scheduler_policies policy SET revision=revision+1
WHERE EXISTS (SELECT 1 FROM projects p JOIN scheduler_policy_runners r ON r.project_id=p.id
    WHERE p.id=policy.project_id AND p.mapping_kind='runner' AND r.runner_id=p.mapping_runner);
DELETE FROM scheduler_policy_runners r USING projects p
WHERE r.project_id=p.id AND p.mapping_kind='runner' AND r.runner_id=p.mapping_runner;

-- Retain the old wire/storage shape for older clients and historical receipts,
-- but never persist a project-wide Runner restriction again.
UPDATE projects SET mapping_kind='automatic',mapping_runner=NULL,revision=revision+1
WHERE mapping_kind IS DISTINCT FROM 'automatic' OR mapping_runner IS NOT NULL;
ALTER TABLE projects ADD CONSTRAINT projects_mapping_retired
    CHECK (mapping_kind IS NOT DISTINCT FROM 'automatic' AND mapping_runner IS NULL);
