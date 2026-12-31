use super::*;
use factory_core::conversation_order::position;

pub(super) fn root(tx: &Transaction<'_>, id: CommandId) -> Result<(String, u64)> {
    Ok(tx.query_row("SELECT root.id,root.rowid FROM command_agents ca
        JOIN commands root ON root.id=COALESCE(ca.continuation_root,ca.command_id) WHERE ca.command_id=$1",
        [id.to_string()],|r|Ok((r.get(0)?,r.get(1)?)))?)
}

pub(super) fn track(
    tx: &Transaction<'_>,
    id: CommandId,
    child: &str,
    mid: &str,
    sequence: u64,
) -> Result<()> {
    tx.execute("INSERT INTO archive_conversation_messages(command_id,child_id,message_id,identity_sequence,content_sequence)
        VALUES($1,$2,$3,$4,$4) ON CONFLICT(command_id,child_id,message_id) DO UPDATE
        SET content_sequence=excluded.content_sequence",params![id.to_string(),child,mid,sequence])?;
    Ok(())
}

pub(super) fn save(
    tx: &Transaction<'_>,
    id: CommandId,
    child: &str,
    mid: &str,
    native: u64,
    after: bool,
    captured: bool,
) -> Result<bool> {
    let (root, ordinal) = root(tx, id)?;
    let previous: Option<(u64, bool, bool)> = tx
        .query_row(
            "SELECT native_position,after_native,captured_order
        FROM archive_conversation_order WHERE root_id=$1 AND child_id=$2 AND message_id=$3",
            params![root, child, mid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    save_position(
        tx, &root, ordinal, child, mid, native, after, captured, previous,
    )
}

fn save_position(
    tx: &Transaction<'_>,
    root: &str,
    ordinal: u64,
    child: &str,
    mid: &str,
    native: u64,
    after: bool,
    captured: bool,
    previous: Option<(u64, bool, bool)>,
) -> Result<bool> {
    if position(ordinal, native, after).is_none() {
        return Err(StoreError::Invalid(
            "Native conversation position exceeds range",
        ));
    }
    if let Some(previous) = previous {
        if previous == (native, after, captured) || !previous.2 && captured {
            return Ok(false);
        }
        if !previous.2 && !captured && !previous.1 {
            return Err(StoreError::Invalid(
                "Native conversation sequence changed for an existing message",
            ));
        }
    }
    // A native key supersedes an old complete local capture, never vice versa.
    // Unchanged observations allocate no revision/cursor and no duplicate data.
    let written=tx.execute("INSERT INTO archive_conversation_order(root_id,child_id,message_id,native_position,after_native,captured_order,changed_sequence)
        VALUES($1,$2,$3,$4,$5,$6,nextval(pg_get_serial_sequence('archive_messages','sequence')))
        ON CONFLICT(root_id,child_id,message_id) DO UPDATE SET native_position=excluded.native_position,
            after_native=excluded.after_native,captured_order=excluded.captured_order,changed_sequence=excluded.changed_sequence
        WHERE (archive_conversation_order.captured_order OR NOT excluded.captured_order)
          AND (archive_conversation_order.native_position,archive_conversation_order.after_native,archive_conversation_order.captured_order)
              IS DISTINCT FROM (excluded.native_position,excluded.after_native,excluded.captured_order)",
        params![root,child,mid,native,after,captured])?;
    Ok(written > 0)
}

/// The caller holds the stream lock and has validated unique message IDs.
/// Read order and current content once for the whole native batch.
pub(super) fn capture_batch(
    tx: &Transaction<'_>,
    id: CommandId,
    messages: &mut [serde_json::Value],
) -> Result<(bool, std::collections::BTreeMap<String, String>)> {
    let mut fingerprints = std::collections::BTreeMap::new();
    if messages.is_empty() {
        return Ok((false, fingerprints));
    }
    let (root, ordinal) = root(tx, id)?;
    let ids = messages
        .iter()
        .map(|m| {
            m["id"]
                .as_str()
                .ok_or(StoreError::Invalid("Missing native identity"))
                .map(str::to_owned)
        })
        .collect::<Result<Vec<_>>>()?;
    let mut positions = std::collections::BTreeMap::new();
    for row in tx.prepare("SELECT x.mid,o.native_position,o.after_native,o.captured_order,m.fingerprint
        FROM unnest($1::text[]) x(mid)
        LEFT JOIN archive_conversation_order o ON o.root_id=$2 AND o.child_id='' AND o.message_id=x.mid
        LEFT JOIN LATERAL (SELECT fingerprint FROM archive_messages
            WHERE command_id=$3 AND message_id=x.mid AND child_session_id IS NULL
            ORDER BY sequence DESC NULLS LAST LIMIT 1) m ON true")?
        .query_map(params![ids,root,id.to_string()],|r|Ok((r.get::<_,String>(0)?,
            r.get::<_,Option<u64>>(1)?,r.get::<_,Option<bool>>(2)?,r.get::<_,Option<bool>>(3)?,
            r.get::<_,Option<String>>(4)?)))? {
        let (mid,native,after,captured,hash)=row?;
        if let (Some(n),Some(a),Some(c))=(native,after,captured) {positions.insert(mid.clone(),(n,a,c));}
        if let Some(hash)=hash {fingerprints.insert(mid,hash);}
    }
    let mut changed = false;
    for (mid, message) in ids.iter().zip(messages) {
        if let Some(native) =
            factory_core::conversation_order::unwrap(message).map_err(StoreError::Invalid)?
        {
            changed |= save_position(
                tx,
                &root,
                ordinal,
                "",
                mid,
                native,
                false,
                false,
                positions.remove(mid),
            )?;
        }
    }
    Ok((changed, fingerprints))
}

/// Factory notices belong after their own native turn, not after whichever
/// later turn happened to be present when the final scan was transferred.
pub(super) fn publications(tx: &Transaction<'_>, root_id: &str) -> Result<()> {
    // Publication identities are deterministic. Probe each command's primary
    // key instead of opening every native message on every streaming revision.
    let notices = tx
        .prepare(
            "SELECT h.command_id,h.message_id FROM command_agents ca
        JOIN archive_conversation_messages h ON h.command_id=ca.command_id
            AND h.child_id='' AND h.message_id='factory_publication_'||ca.command_id
        JOIN archive_messages m ON m.sequence=h.content_sequence
        JOIN archive_native n ON n.sequence=COALESCE(m.body_sequence,m.sequence)
        WHERE (ca.continuation_root=$1 OR ca.command_id=$1)
            AND n.type_utf8=convert_to($2,'UTF8')",
        )?
        .query_map(params![root_id, PUBLICATION_ARCHIVE_TYPE], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    for (command, mid) in notices {
        let id: CommandId = command.parse().map_err(|_| StoreError::Internal)?;
        let start: Option<u64> = tx
            .query_row(
                "SELECT native_position FROM archive_conversation_order
            WHERE root_id=$1 AND child_id='' AND message_id=$2",
                params![root_id, agent_message_id(id)],
                |r| r.get(0),
            )
            .optional()?;
        let Some(start) = start else {
            continue;
        };
        let boundaries=tx.prepare("SELECT o.native_position FROM archive_conversation_order o
            WHERE o.root_id=$1 AND o.child_id='' AND o.native_position>$2 AND NOT o.after_native
                AND EXISTS(SELECT 1 FROM archive_conversation_messages h JOIN archive_messages m ON m.sequence=h.content_sequence
                    JOIN archive_native n ON n.sequence=COALESCE(m.body_sequence,m.sequence)
                    WHERE h.message_id=o.message_id AND n.type_utf8=convert_to('idle','UTF8'))
            ORDER BY o.native_position LIMIT 1")?.query_map(params![root_id,start],|r|r.get::<_,u64>(0))?
            .collect::<pg::Result<Vec<_>>>()?;
        if let Some(end) = factory_core::conversation_order::publication_boundary(start, boundaries)
        {
            save(tx, id, "", &mid, end, true, false)?;
        }
    }
    Ok(())
}
/// Remove the private transport envelope before native-content fingerprinting.
pub(super) fn capture(
    tx: &Transaction<'_>,
    id: CommandId,
    child: &str,
    message: &mut serde_json::Value,
) -> Result<bool> {
    let mid = message["id"]
        .as_str()
        .ok_or(StoreError::Invalid("Missing native identity"))?
        .to_owned();
    if let Some(native) =
        factory_core::conversation_order::unwrap(message).map_err(StoreError::Invalid)?
    {
        return save(tx, id, child, &mid, native, false, false);
    }
    // Legacy outboxes may lack a source key. Keep their stable archive identity;
    // never schedule reconstruction of a source that may no longer exist.
    Ok(false)
}

/// Header-only native order. No bodies, clocks, network I/O or live projection.
/// `anchor` identifies a message independently of content revisions.
pub(super) struct Headers {
    pub rows: Vec<(u64, u64, u64, usize, u64, u64)>,
    pub latest: u64,
    pub physical: std::collections::BTreeMap<u64, (String, String, String)>,
}

pub(super) fn headers(
    tx: &Transaction<'_>,
    sources: &[String],
    child: Option<&str>,
    after: Option<u64>,
    before: Option<u64>,
    latest_content: u64,
    complete: bool,
) -> Result<Headers> {
    let latest_order:u64=tx.query_row("SELECT COALESCE(MAX(latest.changed_sequence),0)
        FROM unnest($1::text[]) source(command_id)
        JOIN command_agents ca ON ca.command_id=source.command_id
        CROSS JOIN LATERAL (SELECT changed_sequence FROM archive_conversation_order o
            WHERE o.root_id=COALESCE(ca.continuation_root,ca.command_id) AND o.child_id=$2
                AND EXISTS(SELECT 1 FROM archive_conversation_messages h
                    WHERE h.command_id=source.command_id AND h.child_id=$2 AND h.message_id=o.message_id)
            ORDER BY changed_sequence DESC LIMIT 1) latest",
        params![sources.to_vec(),child.unwrap_or("")],|r|r.get(0))?;
    let latest = latest_content.max(latest_order);
    let (sql, cursor) = header_query(after, before, complete);
    let mut physical = std::collections::BTreeMap::new();
    let rows = tx
        .prepare(&sql)?
        .query_map(
            params![sources.to_vec(), child.unwrap_or(""), cursor],
            |r| {
                let sequence = r.get(0)?;
                if complete {
                    physical.insert(sequence, (r.get(6)?, r.get(7)?, r.get(8)?));
                }
                Ok((
                    sequence,
                    r.get(1)?,
                    r.get(2)?,
                    r.get::<_, i32>(3)?.max(0) as usize,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )?
        .collect::<pg::Result<Vec<_>>>()?;
    Ok(Headers {
        rows,
        latest,
        physical,
    })
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/conversation_order/support/stateless_order_query_separates_identity_update_cursor_and_native_position.rs"));

fn header_query(after: Option<u64>, before: Option<u64>, complete: bool) -> (String, u64) {
    let base="WITH versions AS (
        SELECT h.content_sequence sequence,h.message_id,
            COALESCE(ca.continuation_root,ca.command_id) root_id,
            MIN(h.identity_sequence) OVER(PARTITION BY h.message_id) identity,
            ROW_NUMBER() OVER(PARTITION BY h.message_id ORDER BY h.content_sequence DESC) version
        FROM archive_conversation_messages h
        JOIN command_agents ca ON ca.command_id=h.command_id
        WHERE h.command_id=ANY($1::text[]) AND h.child_id=$2
    ), current AS (
        SELECT v.*,COALESCE(root.rowid*4294967296+(o.native_position+1)*2+o.after_native::int,v.identity) position,
            COALESCE(o.changed_sequence,0) changed_sequence
        FROM versions v JOIN commands root ON root.id=v.root_id
        LEFT JOIN archive_conversation_order o ON o.root_id=v.root_id AND o.child_id=$2 AND o.message_id=v.message_id
        WHERE v.version=1
    )";
    let limit = if complete { "" } else { "LIMIT 33" };
    // Complete documents need ownership and attribution for every selected
    // message. Read them at the existing join, before loading any bodies.
    let metadata = if complete {
        ",a.command_id,a.fingerprint,a.message_id"
    } else {
        ""
    };
    if let Some(after) = after {
        (format!("{base}, changes AS (
            SELECT a.sequence event_sequence,a.message_id FROM archive_messages a
                WHERE a.command_id=ANY($1::text[]) AND COALESCE(a.child_session_id,'')=$2 AND a.sequence>$3
            UNION ALL SELECT changed_sequence,message_id FROM current WHERE changed_sequence>$3
        ), latest_changes AS (
            SELECT message_id,MAX(event_sequence) event_sequence FROM changes GROUP BY message_id
        ) SELECT a.sequence,a.sample_revision,a.captured_unix_ms,a.estimated_bytes,page.position,page.event_sequence{metadata}
            FROM (SELECT c.sequence,c.position,e.event_sequence
                FROM latest_changes e JOIN current c ON c.message_id=e.message_id
                ORDER BY e.event_sequence {limit}) page
            JOIN archive_messages a ON a.sequence=page.sequence
            ORDER BY page.event_sequence"),after)
    } else {
        (format!("{base} SELECT a.sequence,a.sample_revision,a.captured_unix_ms,a.estimated_bytes,page.position,page.identity{metadata}
            FROM (SELECT sequence,position,identity,message_id
                FROM current WHERE $3=9223372036854775807 OR (position,message_id)<
                    (SELECT c.position,c.message_id FROM current c JOIN archive_messages anchor ON anchor.message_id=c.message_id
                        WHERE anchor.sequence=$3 AND anchor.command_id=ANY($1::text[]) LIMIT 1)
                ORDER BY position DESC,message_id DESC {limit}) page
            JOIN archive_messages a ON a.sequence=page.sequence
            ORDER BY page.position DESC,page.message_id DESC"),before.unwrap_or(i64::MAX as u64))
    }
}
