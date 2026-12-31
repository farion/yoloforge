use super::*;

impl Store {
    /// Read only the prepared projection, including during initial backfill.
    pub fn statistics(&self, kind: &str, id: &str) -> Result<Statistics> {
        if !matches!(kind, "intent" | "chat") {
            return Err(StoreError::Invalid("Invalid statistics scope"));
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let updated = db
            .query_row(
                "SELECT updated_ms FROM statistics_scopes WHERE kind=$1 AND id=$2",
                params![kind, id],
                |r| r.get(0),
            )
            .optional()?;
        let rows = db
            .prepare(
                "SELECT section,metric,dimension,amount::text FROM statistics_totals
            WHERE scope_kind=$1 AND scope_id=$2 ORDER BY section,metric,dimension",
            )?
            .query_map(params![kind, id], |r| {
                Ok(StatisticRow {
                    section: r.get(0)?,
                    metric: r.get(1)?,
                    dimension: r.get(2)?,
                    value: Some(r.get(3)?),
                })
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        Ok(Statistics {
            version: STATISTICS_VERSION,
            file_types_version: FILE_TYPES_VERSION,
            updated_unix_ms: updated,
            rows,
        })
    }
}
