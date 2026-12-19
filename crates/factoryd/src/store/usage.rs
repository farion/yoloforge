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

/// Continuation archives can contain the entire native conversation. Deduplicate
/// each message across executions and attribute task usage by its native prompt,
/// not by whichever execution last archived the message.
pub(super) fn observed_token_totals(
    tx: &Transaction<'_>,
    commands: &[RunnerCommand],
) -> Result<ObservedTokenTotals> {
    let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Tokens);
    use std::collections::BTreeMap;
    if commands.is_empty() { return Ok(ObservedTokenTotals::default()); }
    let roots = commands.iter().map(|c|c.session_root().to_string())
        .collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>();

    let prompts: BTreeMap<_, _> = commands
        .iter()
        .filter(|c| c.kind == CommandKind::RunAgent)
        .map(|c| (agent_message_id(c.id), (c.session_root(), c.id)))
        .collect();
    let prompt_ids=prompts.keys().cloned().collect::<Vec<_>>();
    let execution_roots=prompts.values().map(|(root,_)|root.to_string()).collect::<Vec<_>>();
    let executions=prompts.values().map(|(_,id)|id.to_string()).collect::<Vec<_>>();
    let mut stmt = tx.prepare(&super::structured_storage::selected_archive_header_query(OBSERVED_TOTALS_SQL))?;
    let mut rows = stmt.query_stream(params![roots,prompt_ids,execution_roots,executions])?;
    let mut totals = ObservedTokenTotals::default();
    while let Some(row) = rows.next()? {
        let Ok(root) = row.get::<_, String>(0)?.parse::<CommandId>() else {
            continue;
        };
        let tokens=row.get::<_,String>(2)?.parse::<u64>().map_err(|_|StoreError::Internal)?;
        let total = totals.by_session.entry(root).or_default();
        *total = total.saturating_add(tokens);
        if let (Some(id),Some(tokens))=(row.get::<_,Option<String>>(1)?,row.get::<_,Option<String>>(3)?) {
            let id=id.parse().map_err(|_|StoreError::Internal)?;
            totals.by_execution.insert(id,tokens.parse().map_err(|_|StoreError::Internal)?);
        }
    }
    Ok(totals)
}

// Preserve native ordering, newest-command deduplication, user-turn attribution
// and saturating totals, but transfer only grouped counters to Rust.
const OBSERVED_TOTALS_SQL: &str = "WITH roots AS (SELECT unnest($1::text[]) AS root),
selected AS (SELECT * FROM unnest($2::text[],$3::text[],$4::text[]) AS s(prompt,root,id)),
command_roots AS MATERIALIZED (
    SELECT c.id,c.rowid,r.root FROM roots r JOIN commands c ON c.id=r.root
        LEFT JOIN command_agents a ON a.command_id=c.id WHERE COALESCE(a.continuation_root,c.id)=r.root
    UNION SELECT c.id,c.rowid,a.continuation_root FROM roots r
        JOIN command_agents a ON a.continuation_root=r.root JOIN commands c ON c.id=a.command_id
), latest AS MATERIALIZED (
    SELECT c.root,c.rowid AS command_order,m.sequence
    FROM command_roots c CROSS JOIN LATERAL (
        SELECT MAX(sequence) AS sequence FROM archive_messages
        WHERE command_id=c.id GROUP BY message_id
    ) m
), samples AS (
    SELECT l.root,m.*,
        ROW_NUMBER() OVER (PARTITION BY l.root,m.message_id ORDER BY l.command_order DESC,m.sequence DESC) AS rank
    FROM latest l CROSS JOIN LATERAL (
        SELECT message_id,sequence,message_type,created_ms,tokens_present,tokens_input,tokens_output
        FROM archive_headers WHERE sequence=l.sequence LIMIT 1
    ) m WHERE m.message_type IN ('user','assistant')
), ordered AS (
    SELECT *,COUNT(*) FILTER(WHERE message_type='user') OVER (
        PARTITION BY root ORDER BY created_ms NULLS FIRST,(message_type!='user'),sequence
        ROWS UNBOUNDED PRECEDING) AS turn
    FROM samples WHERE rank=1
), turns AS (
    SELECT o.root,o.turn,s.id FROM ordered o JOIN selected s ON s.root=o.root AND s.prompt=o.message_id
    WHERE o.message_type='user' AND o.created_ms>=0
)
SELECT o.root,t.id,LEAST(SUM(o.tokens_input+o.tokens_output),18446744073709551615::numeric)::text,
    CASE WHEN COUNT(*) FILTER(WHERE o.created_ms>=0)>0 THEN
        LEAST(SUM(o.tokens_input+o.tokens_output) FILTER(WHERE o.created_ms>=0),
            18446744073709551615::numeric)::text END
FROM ordered o LEFT JOIN turns t USING(root,turn)
WHERE o.message_type='assistant' AND o.tokens_present
    AND o.tokens_input>=0 AND o.tokens_output>=0
    AND o.tokens_input+o.tokens_output<=18446744073709551615::numeric
GROUP BY o.root,t.id";

// Archive lists need only totals for their selected executions, not a transfer
// of every historical message followed by an application-side aggregation.
// The lateral LIMIT 1 is deliberate: sequence is a primary key, and keeping
// the lookup scoped prevents a hash join scanning the whole message archive.
const EXECUTION_TOTALS_SQL: &str = "WITH selected AS MATERIALIZED (
    SELECT c.id,COALESCE(a.continuation_root,c.id) AS root,p.prompt
    FROM unnest($1::text[],$2::text[]) AS p(id,prompt)
    JOIN commands c ON c.id=p.id LEFT JOIN command_agents a ON a.command_id=c.id
    WHERE c.kind='run_agent'
), roots AS (SELECT DISTINCT root FROM selected),
command_roots AS MATERIALIZED (
    SELECT c.id,c.rowid,r.root FROM roots r JOIN commands c ON c.id=r.root
        LEFT JOIN command_agents a ON a.command_id=c.id
        WHERE COALESCE(a.continuation_root,c.id)=r.root
    UNION SELECT c.id,c.rowid,a.continuation_root FROM roots r
        JOIN command_agents a ON a.continuation_root=r.root JOIN commands c ON c.id=a.command_id
), latest AS MATERIALIZED (
    SELECT c.root,c.rowid AS command_order,m.sequence
    FROM command_roots c CROSS JOIN LATERAL (
        SELECT MAX(sequence) AS sequence FROM archive_messages
        WHERE command_id=c.id GROUP BY message_id
    ) m
), samples AS (
    SELECT l.root,m.message_id,m.sequence,m.created_ms,m.message_type,m.tokens_present,
        m.tokens_input,m.tokens_output,
        ROW_NUMBER() OVER (PARTITION BY l.root,m.message_id ORDER BY l.command_order DESC,m.sequence DESC) AS rank
    FROM latest l CROSS JOIN LATERAL (
        SELECT message_id,sequence,created_ms,message_type,tokens_present,tokens_input,tokens_output
        FROM archive_headers WHERE sequence=l.sequence LIMIT 1
    ) m
    WHERE m.message_type IN ('user','assistant')
), ordered AS (
    SELECT root,message_id,sequence,created_ms,message_type,tokens_present,tokens_input,tokens_output,
        COUNT(*) FILTER(WHERE message_type='user') OVER (
        PARTITION BY root ORDER BY created_ms NULLS FIRST,(message_type!='user'),sequence
        ROWS UNBOUNDED PRECEDING) AS turn
    FROM samples WHERE rank=1
), turns AS (
    SELECT o.root,o.turn,s.id FROM ordered o JOIN selected s ON s.root=o.root AND s.prompt=o.message_id
    WHERE o.message_type='user' AND o.created_ms>=0
)
SELECT t.id,SUM(o.tokens_input+o.tokens_output)::text FROM turns t JOIN ordered o USING(root,turn)
WHERE o.message_type='assistant' AND o.created_ms>=0 AND o.tokens_present
    AND o.tokens_input>=0 AND o.tokens_output>=0
    AND o.tokens_input+o.tokens_output<=18446744073709551615::numeric
GROUP BY t.id";

pub(super) fn execution_totals(db: &Connection, ids: &[CommandId]) -> Result<std::collections::BTreeMap<CommandId,u64>> {
    let ids=ids.iter().copied().collect::<std::collections::BTreeSet<_>>();
    if ids.is_empty() {return Ok(Default::default());}
    let commands=ids.iter().map(ToString::to_string).collect::<Vec<_>>();
    let prompts=ids.iter().map(|id|agent_message_id(*id)).collect::<Vec<_>>();
    let mut statement=db.prepare(&super::structured_storage::selected_archive_header_query(EXECUTION_TOTALS_SQL))?;
    Ok(statement.query_map(params![commands,prompts],|row|Ok((
        row.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
        row.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?,
    )))?.collect::<pg::Result<_>>()?)
}

#[cfg(test)]
mod archive_total_tests {
    use super::*;
    #[test]
    fn stateless_token_version_selection_reads_only_selected_command_envelopes() {
        for sql in [OBSERVED_TOTALS_SQL, EXECUTION_TOTALS_SQL] {
            let expanded=super::super::structured_storage::selected_archive_header_query(sql);
            let latest=expanded.split("latest AS MATERIALIZED (").nth(1).unwrap()
                .split("), samples AS (").next().unwrap();
            assert!(latest.contains("FROM command_roots c CROSS JOIN LATERAL"));
            assert!(latest.contains("WHERE command_id=c.id GROUP BY message_id"));
            assert!(!latest.contains("archive_native"));
            assert!(!expanded.contains("archive_headers"));
            assert!(expanded.contains("WHERE sequence=l.sequence LIMIT 1"));
        }
    }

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
    #[test]
    fn lazy_scroll_archive_transfers_only_sql_totals_for_selected_executions() {
        assert!(EXECUTION_TOTALS_SQL.contains("FROM unnest($1::text[],$2::text[])"));
        assert!(EXECUTION_TOTALS_SQL.contains("JOIN command_agents a ON a.continuation_root=r.root"));
        assert!(EXECUTION_TOTALS_SQL.contains("COUNT(*) FILTER(WHERE message_type='user')"));
        assert!(EXECUTION_TOTALS_SQL.contains("SUM(o.tokens_input+o.tokens_output)::text"));
        assert!(EXECUTION_TOTALS_SQL.contains("o.created_ms>=0 AND o.tokens_present"));
        assert!(EXECUTION_TOTALS_SQL.contains("GROUP BY t.id"));
        assert!(EXECUTION_TOTALS_SQL.contains("latest AS MATERIALIZED"));
        assert!(EXECUTION_TOTALS_SQL.contains("WHERE sequence=l.sequence LIMIT 1"));
        assert!(!EXECUTION_TOTALS_SQL.contains("JOIN archive_messages m USING(sequence)"));
        for forbidden in ["event_nodes","archive_message_nodes","json","data","prompt_utf8","SELECT *"] {
            assert!(!EXECUTION_TOTALS_SQL.contains(forbidden));
        }
    }

    #[test]
    fn database_archive_totals_preserve_continuations_manual_turns_and_late_backfill() {
        let mut db=Connection::open_test(":memory:").unwrap();
        db.execute_batch("CREATE TABLE commands(id text PRIMARY KEY,rowid bigint,kind text);
            CREATE TABLE command_agents(command_id text PRIMARY KEY,continuation_root text);
            CREATE TABLE archive_messages(sequence bigserial PRIMARY KEY,command_id text,message_id text,
                fingerprint text,sample_revision bigint,captured_unix_ms bigint,estimated_bytes integer)").unwrap();
        db.execute_batch(include_str!("../../postgres/077_native_archive.sql")).unwrap();
        let root=CommandId::new();
        let tail=CommandId::new();
        db.execute("INSERT INTO commands VALUES($1,1,'run_agent'),($2,2,'run_agent')",
            params![root.to_string(),tail.to_string()]).unwrap();
        db.execute("INSERT INTO command_agents VALUES($1,NULL),($2,$1)",
            params![root.to_string(),tail.to_string()]).unwrap();
        let rows=[
            (1,root,agent_message_id(root),"user",Some(1),None,None),
            (2,root,"answer".into(),"assistant",Some(2),Some(10),Some(20)),
            (3,root,"before".into(),"assistant",Some(0),Some(5),Some(5)),
            (4,root,"manual".into(),"user",Some(3),None,None),
            (5,root,"manual-answer".into(),"assistant",Some(4),Some(30),Some(40)),
            (6,tail,agent_message_id(tail),"user",Some(5),None,None),
            (7,tail,"tail-answer".into(),"assistant",Some(6),Some(100),Some(200)),
            (8,tail,"answer".into(),"assistant",Some(2),Some(11),Some(22)),
            (9,root,"answer".into(),"assistant",Some(2),Some(10000),Some(10000)),
            (10,tail,"untimed".into(),"assistant",None,Some(1),Some(2)),
            (11,tail,"missing-token".into(),"assistant",Some(7),None,Some(2)),
            (12,tail,"overflow".into(),"assistant",Some(8),Some(u64::MAX),Some(1)),
        ];
        for (sequence,command,message,kind,time,input,output) in rows {
            let value=serde_json::json!({"id":message,"type":kind,"time":{"created":time},
                "tokens":{"input":input,"output":output,"reasoning":0,"cache":{"read":0,"write":0}}});
            let tx=db.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
            let inserted=super::super::structured_storage::insert_archive_message(&tx,command,&message,
                "fixture",1,1,&value,serde_json::to_vec(&value).unwrap().len()).unwrap();
            assert_eq!(inserted,sequence as u64);
            tx.commit().unwrap();
        }
        let command=|id,continuation: Option<CommandId>|serde_json::from_value::<RunnerCommand>(serde_json::json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":RunnerId::new(),"ownership_epoch":1,
            "kind":"run_agent","state":"succeeded","created_unix_ms":0,"result":null,"agent_progress":null,
            "agent_spec":{"prompt":"","profile":ExecutionProfile::default(),"read_only":false,
                "continuation":continuation.map(|root: CommandId|SessionContinuation {
                    root_command_id: root, previous_command_id: root
                })}
        })).unwrap();
        let commands=[command(root,None),command(tail,Some(root))];
        let tx=db.read_transaction().unwrap();
        let expected=observed_token_totals(&tx,&commands).unwrap().by_execution;
        let actual=execution_totals(&tx,&[root,tail,root]).unwrap();
        assert_eq!(actual,expected);
        assert_eq!(actual.get(&root),Some(&33));
        assert_eq!(actual.get(&tail),Some(&300));
    }
}
