-- Exact endpoint summaries are looked up by file, independently of runner.
CREATE INDEX IF NOT EXISTS statistics_local_file_endpoints ON statistics_local_file_summaries
    (scope_kind,scope_id,path,before_hash,after_hash,revision DESC,runner_id);

-- Revisit only files whose stored endpoint measurement was suppressed by
-- intermediate capture gaps. The existing background worker drains 16 at a time.
INSERT INTO statistics_file_work(scope_kind,scope_id,path)
SELECT DISTINCT m.scope_kind,m.scope_id,m.path
FROM statistics_local_file_summaries m
JOIN statistics_sources s ON s.scope_kind=m.scope_kind AND s.scope_id=m.scope_id
    AND s.source='file/'||m.path
JOIN statistics_values v ON v.source_id=s.id AND v.section='coverage'
    AND v.metric='files_without_contiguous_baseline' AND v.dimension='' AND v.amount>0
ON CONFLICT DO NOTHING;
