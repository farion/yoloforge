#[cfg(test)]
pub(super) fn save_legacy_record(db: &Transaction<'_>, record: &Record) -> Result<()> {
    write_v12_migration_record(db, record, true)
}
