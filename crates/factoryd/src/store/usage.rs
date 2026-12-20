use super::*;

fn database_error(error: pg::Error) -> StoreError {
    let detail = match &error {
        pg::Error::Driver(error) => error.as_db_error()
            .map(|error| error.message().to_owned()).unwrap_or_else(|| error.to_string()),
        other => other.to_string(),
    };
    StoreError::UsageEvaluation(format!("Project usage database evaluation failed: {detail}"))
}

fn token_counter(value: Option<String>) -> Result<u64> {
    value.ok_or_else(|| StoreError::UsageEvaluation("Archived token counter is NULL despite tokens_present".into()))?
        .parse().map_err(|error| StoreError::UsageEvaluation(format!("Invalid archived token counter: {error}")))
}

#[derive(Default)]
struct UsageAccumulator {
    groups: std::collections::BTreeMap<(String,Option<String>,Option<String>),UsageGroup>,
    first_observed_unix_ms: Option<u64>,
}

impl UsageAccumulator {
    fn observe(&mut self, key: (String,Option<String>,Option<String>), completed: bool,
        tokens: Option<TokenUsage>, created: Option<i64>, cost: Option<f64>) -> Result<()> {
        let group=self.groups.entry(key.clone()).or_insert_with(||UsageGroup {
            role:key.0,provider_id:key.1,model_id:key.2,..Default::default()
        });
        group.assistant_messages+=1;
        if !completed {group.unfinished_messages+=1;}
        if let Some(tokens)=tokens {
            if let Some(created)=created.and_then(|ms|u64::try_from(ms).ok()) {
                self.first_observed_unix_ms=Some(self.first_observed_unix_ms.map_or(created,|first|first.min(created)));
            }
            for (total,value) in [(&mut group.tokens.input,tokens.input),(&mut group.tokens.output,tokens.output),
                (&mut group.tokens.reasoning,tokens.reasoning),(&mut group.tokens.cache.read,tokens.cache.read),
                (&mut group.tokens.cache.write,tokens.cache.write)] {
                *total=total.checked_add(value).ok_or_else(||
                    StoreError::UsageEvaluation("Usage token total overflow".into()))?;
            }
        } else {group.messages_missing_tokens+=1;}
        if let Some(cost)=cost.filter(|v|v.is_finite()&&*v>=0.0) {
            group.reported_cost_usd+=cost;
            if !group.reported_cost_usd.is_finite() {
                return Err(StoreError::UsageEvaluation("Usage cost total overflow".into()));
            }
        } else {group.messages_missing_cost+=1;}
        Ok(())
    }
}

impl Store {
    /// Count each native session/message once, including across continuations.
    /// Newer command snapshots take precedence over late historical backfill.
    pub fn project_usage(&self, project: ProjectId) -> Result<ProjectUsage> {
        let mut db = self.0.read().map_err(database_error)?;
        let tx = db.read_transaction().map_err(database_error)?;
        usage_in(&tx, project)
    }
}

pub(super) fn usage_in(tx: &Transaction<'_>, project: ProjectId) -> Result<ProjectUsage> {
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
        [project.to_string()],
        |r| r.get(0),
    ).map_err(database_error)?;
    if !exists {
        return Err(StoreError::NotFound);
    }
    let mut stmt = tx.prepare(&super::structured_storage::archive_header_query("WITH command_usage AS MATERIALIZED (
            SELECT c.id,c.rowid,
                COALESCE(NULLIF(a.role,''),'work') AS role,
                COALESCE(a.continuation_root,c.id) AS root
            FROM commands c JOIN streams s ON s.id=c.stream_id
             LEFT JOIN command_agents a ON a.command_id=c.id
            WHERE s.project_id=$1
        ), samples AS (
            SELECT c.role,
                a.provider_id AS provider,
                a.model_id AS model,
                a.tokens_present,
                a.tokens_input::text AS tokens_input,
                a.tokens_output::text AS tokens_output,
                a.tokens_reasoning::text AS tokens_reasoning,
                a.tokens_cache_read::text AS tokens_cache_read,
                a.tokens_cache_write::text AS tokens_cache_write,
                a.cost_usd AS cost,
                a.completed,
                a.created_ms AS created,
                a.message_type,
                ROW_NUMBER() OVER (PARTITION BY c.root,a.message_id ORDER BY c.rowid DESC NULLS LAST,a.sequence DESC NULLS LAST) AS rank
            FROM archive_messages a
            JOIN command_usage c ON c.id=a.command_id)
            SELECT role,provider,model,tokens_present,tokens_input,tokens_output,tokens_reasoning,
                tokens_cache_read,tokens_cache_write,cost,completed,created
            FROM samples WHERE rank=1 AND message_type='assistant'")).map_err(database_error)?;
    let mut rows = stmt.query_stream([project.to_string()]).map_err(database_error)?;
    let mut usage = UsageAccumulator::default();
    while let Some(row) = rows.next().map_err(database_error)? {
        let key = (
            row.get::<_, String>(0).map_err(database_error)?,
            row.get::<_, Option<Vec<u8>>>(1).map_err(database_error)?.map(String::from_utf8).transpose()
                .map_err(|error|StoreError::UsageEvaluation(format!("Invalid archived provider ID: {error}")))?,
            row.get::<_, Option<Vec<u8>>>(2).map_err(database_error)?.map(String::from_utf8).transpose()
                .map_err(|error|StoreError::UsageEvaluation(format!("Invalid archived model ID: {error}")))?,
        );
        let tokens_present = row.get::<_, bool>(3).map_err(database_error)?;
        let parse_tok = |idx: usize| -> Result<u64> {
            token_counter(row.get::<_, Option<String>>(idx).map_err(database_error)?)
        };
        let tokens = if tokens_present {
            Some(TokenUsage {
                input: parse_tok(4)?,
                output: parse_tok(5)?,
                reasoning: parse_tok(6)?,
                cache: CacheUsage {
                    read: parse_tok(7)?,
                    write: parse_tok(8)?,
                },
            })
        } else {
            None
        };
        usage.observe(key,row.get::<_,bool>(10).map_err(database_error)?,tokens,
            row.get::<_,Option<i64>>(11).map_err(database_error)?,
            row.get::<_,Option<f64>>(9).map_err(database_error)?)?;
    }
    Ok(ProjectUsage { token_budget:Some(super::token_budgets::load_with_error(tx,project,database_error)?),project_id:project,
            groups:usage.groups.into_values().collect(), first_observed_unix_ms:usage.first_observed_unix_ms,
            source:"Latest archived native messages; incomplete coverage possible; reported cost is not an invoice; reasoning/cache counters are separate and must not be summed blindly".into() })
}

#[cfg(test)]
mod archive_total_tests {
    use super::*;

    #[test]
    fn stateless_usage_accumulates_archived_values_and_distinguishes_absent_tokens() {
        let mut usage=UsageAccumulator::default();
        assert!(usage.groups.is_empty());
        assert_eq!(usage.first_observed_unix_ms,None);
        let key=("work".into(),Some("provider".into()),Some("model".into()));
        usage.observe(key.clone(),true,Some(TokenUsage {input:2400,output:600,
            reasoning:700,cache:CacheUsage {read:1100,write:500}}),Some(200),Some(0.25)).unwrap();
        usage.observe(key.clone(),false,None,Some(100),None).unwrap();
        usage.observe(key.clone(),true,Some(TokenUsage::default()),Some(300),Some(0.0)).unwrap();
        let group=&usage.groups[&key];
        assert_eq!((group.tokens.input,group.tokens.output),(2400,600));
        assert_eq!((group.tokens.reasoning,group.tokens.cache.read,group.tokens.cache.write),(700,1100,500));
        assert_eq!((group.assistant_messages,group.messages_missing_tokens,group.unfinished_messages),(3,1,1));
        assert_eq!((group.reported_cost_usd,group.messages_missing_cost),(0.25,1));
        assert_eq!(usage.first_observed_unix_ms,Some(200));
        let other=("work".into(),None,None);
        usage.observe(other.clone(),true,Some(TokenUsage {input:u64::MAX,..Default::default()}),None,None).unwrap();
        assert!(matches!(usage.observe(other,true,Some(TokenUsage {input:1,..Default::default()}),None,None),
            Err(StoreError::UsageEvaluation(message)) if message.contains("overflow")));
    }
    #[test]
    fn stateless_usage_token_decoding_never_turns_evaluation_errors_into_zero() {
        assert_eq!(token_counter(Some(u64::MAX.to_string())).unwrap(),u64::MAX);
        assert_eq!(token_counter(Some("0".into())).unwrap(),0);
        for value in [None,Some("-1".into()),Some("1.5".into()),Some("18446744073709551616".into())] {
            assert!(matches!(token_counter(value),Err(StoreError::UsageEvaluation(_))));
        }
        let error=database_error(pg::Error::Conversion);
        assert!(matches!(error,StoreError::UsageEvaluation(message) if message.contains("Conversion")));
    }
}
