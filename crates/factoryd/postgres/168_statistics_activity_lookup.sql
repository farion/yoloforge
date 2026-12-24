-- Open-activity maintenance searches by source across all scopes. The scope
-- uniqueness index cannot serve this lookup: its leading columns differ.
CREATE INDEX IF NOT EXISTS statistics_sources_source ON statistics_sources(source);
