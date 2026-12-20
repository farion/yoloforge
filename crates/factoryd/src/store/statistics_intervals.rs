use super::*;

pub(super) fn replace(tx:&Transaction<'_>,scope:&(String,String),source:u64,new:&[Interval])->Result<()> {
    let old=tx.prepare("SELECT kind,start_ms,end_ms FROM statistics_intervals WHERE source_id=$1 ORDER BY position")?
        .query_map([source],|r|Ok(Interval {kind:r.get(0)?,start:r.get(1)?,end:r.get(2)?}))?
        .collect::<pg::Result<Vec<_>>>()?;
    if old==new {return Ok(());}
    for (interval,delta) in old.iter().map(|i|(i,-1i64)).chain(new.iter().map(|i|(i,1))) {
        adjust(tx,scope,interval,delta)?;
    }
    Ok(())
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
