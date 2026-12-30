use super::*;

// A growing observation normally retains all its completed intervals.
// Positions matter for storage; coverage only depends on multiplicity.
pub(super) fn changes<'a>(old:&'a [Interval],new:&'a [Interval])->Vec<(&'a Interval,i64)> {
    let mut counts=BTreeMap::new();
    for (interval,delta) in old.iter().map(|i|(i,-1i64)).chain(new.iter().map(|i|(i,1))) {
        counts.entry((&interval.kind,interval.start,interval.end)).or_insert((interval,0i64)).1+=delta;
    }
    counts.into_values().filter(|(_,count)|*count!=0).collect()
}

pub(super) fn replace(tx:&Transaction<'_>,scope:&(String,String),source:u64,existing:bool,new:&[Interval])->Result<bool> {
    let old=if existing {tx.prepare("SELECT kind,start_ms,end_ms FROM statistics_intervals WHERE source_id=$1 ORDER BY position")?
        .query_map([source],|r|Ok(Interval {kind:r.get(0)?,start:r.get(1)?,end:r.get(2)?}))?
        .collect::<pg::Result<Vec<_>>>()?} else {Vec::new()};
    if old==new {return Ok(false);}
    let prefix=old.iter().zip(new).take_while(|(a,b)|a==b).count();
    let tail=&new[prefix..];
    for (interval,delta) in changes(&old[prefix..],tail) {
        for _ in 0..delta.unsigned_abs() {adjust(tx,scope,interval,delta.signum())?;}
    }
    if old.len()>new.len() {
        tx.execute("DELETE FROM statistics_intervals WHERE source_id=$1 AND position>=$2",params![source,new.len()])?;
    }
    if !tail.is_empty() {
        let kinds=tail.iter().map(|i|i.kind.clone()).collect::<Vec<_>>();
        let starts=tail.iter().map(|i|i.start.to_string()).collect::<Vec<_>>();
        let ends=tail.iter().map(|i|i.end.to_string()).collect::<Vec<_>>();
        tx.execute("INSERT INTO statistics_intervals AS s(source_id,position,kind,start_ms,end_ms)
            SELECT $1,$2::integer+ord::integer-1,kind,start_ms::bigint,end_ms::bigint
            FROM unnest($3::text[],$4::text[],$5::text[]) WITH ORDINALITY AS u(kind,start_ms,end_ms,ord)
            ON CONFLICT(source_id,position) DO UPDATE SET kind=excluded.kind,start_ms=excluded.start_ms,end_ms=excluded.end_ms
            WHERE (s.kind,s.start_ms,s.end_ms) IS DISTINCT FROM (excluded.kind,excluded.start_ms,excluded.end_ms)",
            params![source,prefix,kinds,starts,ends])?;
    }
    Ok(true)
}

fn adjust(tx:&Transaction<'_>,scope:&(String,String),interval:&Interval,delta:i64)->Result<()> {
    let segments=tx.prepare("SELECT start_ms,end_ms,coverage FROM statistics_time_segments
        WHERE scope_kind=$1 AND scope_id=$2 AND kind=$3
          AND int8range(start_ms,end_ms,'[)') && int8range($4::bigint,$5::bigint,'[)')
        ORDER BY start_ms FOR UPDATE")?
        .query_map(params![scope.0,scope.1,interval.kind,interval.start,interval.end],
            |r|Ok(CoveredInterval {start:r.get(0)?,end:r.get(1)?,count:r.get(2)?}))?
        .collect::<pg::Result<Vec<_>>>()?;
    let (updated,duration_delta)=adjust_coverage(&segments,interval.start,interval.end,delta)
        .map_err(StoreError::Invalid)?;
    tx.execute("DELETE FROM statistics_time_segments WHERE scope_kind=$1 AND scope_id=$2 AND kind=$3
        AND int8range(start_ms,end_ms,'[)') && int8range($4::bigint,$5::bigint,'[)')",
        params![scope.0,scope.1,interval.kind,interval.start,interval.end])?;
    for segment in updated {
        tx.execute("INSERT INTO statistics_time_segments VALUES($1,$2,$3,$4,$5,$6)",
            params![scope.0,scope.1,interval.kind,segment.start,segment.end,segment.count])?;
    }
    tx.execute("INSERT INTO statistics_time_state VALUES($1,$2,$3,0,0) ON CONFLICT DO NOTHING",
        params![scope.0,scope.1,interval.kind])?;
    let (observations,elapsed):(u64,String)=tx.query_row(
        "UPDATE statistics_time_state SET observations=observations+$4,elapsed_ms=elapsed_ms+$5::numeric
         WHERE scope_kind=$1 AND scope_id=$2 AND kind=$3 RETURNING observations,elapsed_ms::text",
        params![scope.0,scope.1,interval.kind,delta,duration_delta.to_string()],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let metric=if matches!(interval.kind.as_str(),"user_wait"|"infrastructure_wait") {format!("{}_ms",interval.kind)}
        else {format!("{}_elapsed_ms",interval.kind)};
    if observations==0 {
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
