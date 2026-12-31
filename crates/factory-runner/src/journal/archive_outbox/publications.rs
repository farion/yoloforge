use super::*;

pub(super) fn outcome_text(outcome: &PublicationOutcome) -> &'static str {
    match outcome {
        PublicationOutcome::Local => "local",
        PublicationOutcome::Managed => "managed",
        PublicationOutcome::Blocked => "blocked",
        PublicationOutcome::NotPublished => "not_published",
    }
}

pub(super) fn publication(command: CommandId, message: &Value) -> Result<PublicationNotice> {
    let object = message
        .as_object()
        .context("publication archive is not an object")?;
    ensure!(
        object.len() == 4
            && ["id", "type", "time", "publication"]
                .iter()
                .all(|key| object.contains_key(*key)),
        "publication archive has unexpected fields"
    );
    ensure!(
        object["type"].as_str() == Some(PUBLICATION_ARCHIVE_TYPE),
        "publication archive type differs"
    );
    ensure!(
        object["id"].as_str() == Some(format!("factory_publication_{command}").as_str()),
        "publication archive ID differs from the command"
    );
    let time = object["time"]
        .as_object()
        .context("publication archive time missing")?;
    ensure!(
        time.len() == 1,
        "publication archive time has unexpected fields"
    );
    let created = time["created"]
        .as_u64()
        .context("publication archive time.created is not an unsigned integer")?;
    let notice = object["publication"]
        .as_object()
        .context("publication notice missing")?;
    ensure!(
        notice.len() == 2 && notice.contains_key("unix_ms") && notice.contains_key("outcome"),
        "publication notice has unexpected fields"
    );
    let unix_ms = notice["unix_ms"]
        .as_u64()
        .context("publication unix_ms is not an unsigned integer")?;
    ensure!(
        unix_ms == created,
        "publication unix_ms differs from its time.created"
    );
    let outcome = match notice["outcome"]
        .as_str()
        .context("publication outcome missing")?
    {
        "local" => PublicationOutcome::Local,
        "managed" => PublicationOutcome::Managed,
        "blocked" => PublicationOutcome::Blocked,
        "not_published" => PublicationOutcome::NotPublished,
        other => bail!("unknown publication outcome {other}"),
    };
    Ok(PublicationNotice { unix_ms, outcome })
}

pub(super) fn save_publication(
    tx: &Transaction<'_>,
    command: CommandId,
    ordinal: usize,
    notice: &PublicationNotice,
) -> Result<()> {
    tx.execute(
        "INSERT INTO archive_native_publication(command_id,message_ordinal,unix_ms,outcome)
         VALUES(?1,?2,?3,?4)",
        params![
            command.to_string(),
            ordinal as i64,
            exact(notice.unix_ms),
            outcome_text(&notice.outcome),
        ],
    )?;
    Ok(())
}

/// One query for every publication receipt of the command.
pub(super) fn load_publications(
    db: &Connection,
    command: CommandId,
) -> Result<BTreeMap<i64, PublicationNotice>> {
    let mut statement = db.prepare(
        "SELECT message_ordinal,unix_ms,outcome FROM archive_native_publication
         WHERE command_id=?1 ORDER BY message_ordinal",
    )?;
    let rows = statement
        .query_map([command.to_string()], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = BTreeMap::new();
    for (ordinal, unix_ms, outcome) in rows {
        let outcome = match outcome.as_str() {
            "local" => PublicationOutcome::Local,
            "managed" => PublicationOutcome::Managed,
            "blocked" => PublicationOutcome::Blocked,
            "not_published" => PublicationOutcome::NotPublished,
            other => bail!("Command {command}: unknown stored publication outcome {other}"),
        };
        ensure!(
            out.insert(
                ordinal,
                PublicationNotice {
                    unix_ms: parse_u64(&unix_ms, "publication time")?,
                    outcome,
                }
            )
            .is_none(),
            "Command {command}: duplicate publication receipt; restore the original journal"
        );
    }
    Ok(out)
}
