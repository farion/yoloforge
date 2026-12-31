use super::*;

// A growing observation normally retains all its completed intervals.
// Positions matter for storage; coverage only depends on multiplicity.
pub(super) fn changes<'a>(old: &'a [Interval], new: &'a [Interval]) -> Vec<(&'a Interval, i64)> {
    let mut counts = BTreeMap::new();
    for (interval, delta) in old
        .iter()
        .map(|i| (i, -1i64))
        .chain(new.iter().map(|i| (i, 1)))
    {
        counts
            .entry((&interval.kind, interval.start, interval.end))
            .or_insert((interval, 0i64))
            .1 += delta;
    }
    counts
        .into_values()
        .filter(|(_, count)| *count != 0)
        .collect()
}

pub(super) fn replace(
    tx: &Transaction<'_>,
    scope: &(String, String),
    source: u64,
    existing: bool,
    new: &[Interval],
) -> Result<bool> {
    let old = if existing {
        tx.prepare("SELECT kind,start_ms,end_ms FROM statistics_intervals WHERE source_id=$1 ORDER BY position")?
        .query_map([source],|r|Ok(Interval {kind:r.get(0)?,start:r.get(1)?,end:r.get(2)?}))?
        .collect::<pg::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };
    if old == new {
        return Ok(false);
    }
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = &new[prefix..];
    let changes = changes(&old[prefix..], tail);
    for group in changes.chunk_by(|a, b| a.0.kind == b.0.kind) {
        let kind = &group[0].0.kind;
        let delta = group.iter().map(|(_, n)| *n).sum::<i64>();
        let mut duration_delta = 0;
        let mut remaining = group;
        while !remaining.is_empty() {
            let (n, end) = overlap(remaining);
            duration_delta += adjust(tx, scope, &remaining[..n], end)?;
            remaining = &remaining[n..];
        }
        if delta != 0 || duration_delta != 0 {
            update_totals(tx, scope, kind, delta, duration_delta)?;
        }
    }
    if old.len() > new.len() {
        tx.execute(
            "DELETE FROM statistics_intervals WHERE source_id=$1 AND position>=$2",
            params![source, new.len()],
        )?;
    }
    if !tail.is_empty() {
        let kinds = tail.iter().map(|i| i.kind.clone()).collect::<Vec<_>>();
        let starts = tail.iter().map(|i| i.start.to_string()).collect::<Vec<_>>();
        let ends = tail.iter().map(|i| i.end.to_string()).collect::<Vec<_>>();
        tx.execute("INSERT INTO statistics_intervals AS s(source_id,position,kind,start_ms,end_ms)
            SELECT $1,$2::integer+ord::integer-1,kind,start_ms::bigint,end_ms::bigint
            FROM unnest($3::text[],$4::text[],$5::text[]) WITH ORDINALITY AS u(kind,start_ms,end_ms,ord)
            ON CONFLICT(source_id,position) DO UPDATE SET kind=excluded.kind,start_ms=excluded.start_ms,end_ms=excluded.end_ms
            WHERE (s.kind,s.start_ms,s.end_ms) IS DISTINCT FROM (excluded.kind,excluded.start_ms,excluded.end_ms)",
            params![source,prefix,kinds,starts,ends])?;
    }
    Ok(true)
}

// changes() orders by kind, start and end. Load only connected ranges;
// extending a running interval then replaces its coverage in one pass.
pub(super) fn overlap(group: &[(&Interval, i64)]) -> (usize, u64) {
    let mut end = group[0].0.end;
    for (index, (interval, _)) in group.iter().enumerate().skip(1) {
        if interval.start >= end || index == 32 {
            return (index, end);
        }
        end = end.max(interval.end);
    }
    (group.len(), end)
}

pub(super) fn apply_changes(
    mut segments: Vec<CoveredInterval>,
    group: &[(&Interval, i64)],
) -> Result<(Vec<CoveredInterval>, i128)> {
    let mut elapsed = 0;
    for &(interval, delta) in group {
        for _ in 0..delta.unsigned_abs() {
            let (next, duration) =
                adjust_coverage(&segments, interval.start, interval.end, delta.signum())
                    .map_err(StoreError::Invalid)?;
            elapsed += duration;
            segments = next;
        }
    }
    Ok((segments, elapsed))
}

fn adjust(
    tx: &Transaction<'_>,
    scope: &(String, String),
    group: &[(&Interval, i64)],
    end: u64,
) -> Result<i128> {
    let interval = group[0].0;
    if interval.start == end {
        return Ok(0);
    }
    let segments = tx
        .prepare(
            "SELECT start_ms,end_ms,coverage FROM statistics_time_segments
        WHERE scope_kind=$1 AND scope_id=$2 AND kind=$3
          AND int8range(start_ms,end_ms,'[)') && int8range($4::bigint,$5::bigint,'[)')
        ORDER BY start_ms FOR UPDATE",
        )?
        .query_map(
            params![scope.0, scope.1, interval.kind, interval.start, end],
            |r| {
                Ok(CoveredInterval {
                    start: r.get(0)?,
                    end: r.get(1)?,
                    count: r.get(2)?,
                })
            },
        )?
        .collect::<pg::Result<Vec<_>>>()?;
    let replace = !segments.is_empty();
    let (updated, duration_delta) = apply_changes(segments, group)?;
    if replace {
        tx.execute(
            "DELETE FROM statistics_time_segments WHERE scope_kind=$1 AND scope_id=$2 AND kind=$3
            AND int8range(start_ms,end_ms,'[)') && int8range($4::bigint,$5::bigint,'[)')",
            params![scope.0, scope.1, interval.kind, interval.start, end],
        )?;
    }
    if !updated.is_empty() {
        let starts = updated
            .iter()
            .map(|s| s.start.to_string())
            .collect::<Vec<_>>();
        let ends = updated
            .iter()
            .map(|s| s.end.to_string())
            .collect::<Vec<_>>();
        let counts = updated
            .iter()
            .map(|s| s.count.to_string())
            .collect::<Vec<_>>();
        tx.execute("INSERT INTO statistics_time_segments(scope_kind,scope_id,kind,start_ms,end_ms,coverage)
            SELECT $1,$2,$3,a::bigint,b::bigint,n::bigint FROM unnest($4::text[],$5::text[],$6::text[]) u(a,b,n)",
            params![scope.0,scope.1,interval.kind,starts,ends,counts])?;
    }
    Ok(duration_delta)
}

fn update_totals(
    tx: &Transaction<'_>,
    scope: &(String, String),
    kind: &str,
    delta: i64,
    duration_delta: i128,
) -> Result<()> {
    if delta > 0 {
        tx.execute(
            "INSERT INTO statistics_time_state VALUES($1,$2,$3,0,0) ON CONFLICT DO NOTHING",
            params![scope.0, scope.1, kind],
        )?;
    }
    let (observations,elapsed):(u64,String)=tx.query_row(
        "UPDATE statistics_time_state SET observations=observations+$4,elapsed_ms=elapsed_ms+$5::numeric
         WHERE scope_kind=$1 AND scope_id=$2 AND kind=$3 RETURNING observations,elapsed_ms::text",
        params![scope.0,scope.1,kind,delta,duration_delta.to_string()],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let metric = if matches!(kind, "user_wait" | "infrastructure_wait") {
        format!("{kind}_ms")
    } else {
        format!("{kind}_elapsed_ms")
    };
    if observations == 0 {
        tx.execute("DELETE FROM statistics_totals WHERE scope_kind=$1 AND scope_id=$2 AND section='time' AND metric=$3 AND dimension=''",
            params![scope.0,scope.1,metric])?;
    } else {
        tx.execute("INSERT INTO statistics_totals(scope_kind,scope_id,section,metric,dimension,amount)
            VALUES($1,$2,'time',$3,'',$4::numeric)
            ON CONFLICT(scope_kind,scope_id,section,metric,dimension) DO UPDATE SET amount=excluded.amount",
            params![scope.0,scope.1,metric,elapsed])?;
    }
    Ok(())
}
