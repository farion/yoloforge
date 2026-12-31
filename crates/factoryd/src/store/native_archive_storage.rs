//! Fixed relational native message storage, shared layout with the runner.
use super::*;
use factory_core::native_archive::{
    ArchiveColumn, ArchiveKind as K, ArchiveTable, NativeArchiveMessage, TABLES,
};

#[cfg(test)]
#[path = "../../tests/unit/store/native_archive_tests.rs"]
mod tests;

fn invalid(message: impl std::fmt::Display) -> StoreError {
    eprintln!("Native archive adapter: {message}");
    StoreError::Invalid(
        "Unsupported native archive adapter; diagnostic names command/message and missing adapter",
    )
}
fn at<'a>(mut value: &'a serde_json::Value, path: &[&str]) -> Option<&'a serde_json::Value> {
    for key in path {
        value = value.get(*key)?;
    }
    Some(value)
}
fn at_mut<'a>(
    mut value: &'a mut serde_json::Value,
    path: &[&str],
) -> Option<&'a mut serde_json::Value> {
    for key in path {
        value = value.get_mut(*key)?;
    }
    Some(value)
}
fn put(value: &mut serde_json::Value, path: &[&str], item: serde_json::Value) {
    if path.is_empty() {
        *value = item;
        return;
    }
    if !value.is_object() {
        *value = serde_json::json!({});
    }
    put(
        value
            .as_object_mut()
            .unwrap()
            .entry(path[0])
            .or_insert(serde_json::Value::Null),
        &path[1..],
        item,
    );
}
fn cells(column: &ArchiveColumn) -> Vec<(String, &'static str)> {
    let n = column.name;
    let mut out = vec![(format!("{n}_state"), "smallint")];
    if matches!(column.kind, K::Text | K::ObjectText | K::NumberText) {
        out.push((format!("{n}_utf8"), "bytea"));
    }
    if matches!(column.kind, K::Bool) {
        out.push((format!("{n}_value"), "boolean"));
    }
    if matches!(column.kind, K::Number | K::NumberText | K::ObjectNumber) {
        out.extend([
            (format!("{n}_signed"), "bigint"),
            (format!("{n}_unsigned"), "numeric"),
            (format!("{n}_real"), "double precision"),
            (format!("{n}_negative_zero"), "boolean"),
        ]);
    }
    out
}
fn encode(column: &ArchiveColumn, value: Option<&serde_json::Value>) -> Vec<Option<String>> {
    let mut out = vec![None; cells(column).len()];
    let Some(value) = value else {
        out[0] = Some("0".into());
        return out;
    };
    if value.is_null() {
        out[0] = Some("1".into());
        return out;
    }
    out[0] = Some("2".into());
    match column.kind {
        K::Text => out[1] = Some(value.as_str().unwrap().to_owned()),
        K::ObjectText if value.is_string() => {
            out[0] = Some("3".into());
            out[1] = Some(value.as_str().unwrap().to_owned());
        }
        K::Bool => out[1] = Some(value.as_bool().unwrap().to_string()),
        K::ObjectNumber if value.is_object() => {}
        K::Number | K::NumberText | K::ObjectNumber => {
            if matches!(column.kind, K::ObjectNumber) {
                out[0] = Some("3".into());
            }
            let base = if matches!(column.kind, K::NumberText) {
                2
            } else {
                1
            };
            if let Some(text) = value.as_str() {
                out[1] = Some(text.to_owned());
            } else if let Some(n) = value.as_i64() {
                out[base] = Some(n.to_string());
            } else if let Some(n) = value.as_u64() {
                out[base + 1] = Some(n.to_string());
            } else {
                let real = value.as_f64().unwrap();
                out[base + 2] = Some(real.to_string());
                if real == 0.0 && real.is_sign_negative() {
                    out[base + 3] = Some("true".into());
                }
            }
        }
        _ => {}
    }
    out
}
#[derive(Clone)]
struct Record {
    sequence: u64,
    positions: Vec<i64>,
    value: serde_json::Value,
}

pub(super) fn save(tx: &Transaction<'_>, sequence: u64, value: &serde_json::Value) -> Result<()> {
    tx.execute("DELETE FROM archive_native WHERE sequence=$1", [sequence])?;
    insert_batch(tx, &[(sequence, value)])
}

// New archive sequences have no prior rows. Write each native relation once
// for the entire bounded report, including nested tool payloads.
pub(super) fn insert_batch(
    tx: &Transaction<'_>,
    messages: &[(u64, &serde_json::Value)],
) -> Result<()> {
    if messages.len() > 16 {
        return Err(StoreError::Invalid(
            "Native archive batch exceeds 16 messages",
        ));
    }
    if messages.is_empty() {
        return Ok(());
    }
    let messages = messages
        .iter()
        .map(|(sequence, value)| {
            NativeArchiveMessage::storage_from_wire(value)
                .map(|stored| (*sequence, stored))
                .map_err(invalid)
        })
        .collect::<Result<Vec<_>>>()?;
    // Keep one owned storage tree. Child rows borrow their subtree instead of
    // cloning every nested tool payload once for each ancestor relation.
    struct WriteRecord<'a> {
        sequence: u64,
        positions: Vec<i64>,
        value: &'a serde_json::Value,
    }
    let mut groups = Vec::<Vec<WriteRecord<'_>>>::new();
    for table in TABLES {
        let rows = if let Some(parent) = table.parent {
            let mut rows = vec![];
            for record in &groups[parent] {
                if let Some(items) =
                    at(&record.value, table.path).and_then(serde_json::Value::as_array)
                {
                    for (pos, value) in items.iter().enumerate() {
                        let mut positions = record.positions.clone();
                        positions.push(i64::try_from(pos).map_err(invalid)?);
                        rows.push(WriteRecord {
                            sequence: record.sequence,
                            positions,
                            value,
                        });
                    }
                }
            }
            rows
        } else {
            messages
                .iter()
                .map(|(sequence, value)| WriteRecord {
                    sequence: *sequence,
                    positions: vec![],
                    value,
                })
                .collect()
        };
        groups.push(rows);
    }
    for (table, rows) in TABLES.iter().zip(groups) {
        if rows.is_empty() {
            continue;
        }
        let mut names = vec!["sequence".to_owned()];
        let mut types = vec!["bigint"];
        if table.parent.is_none() {
            names.push("native_id_present".into());
            types.push("boolean");
        }
        for position in table.positions {
            names.push((*position).into());
            types.push("bigint");
        }
        for column in table.columns {
            for (name, ty) in cells(column) {
                names.push(name);
                types.push(ty);
            }
        }
        let mut arrays = vec![Vec::<Option<String>>::new(); names.len()];
        for row in rows {
            let mut values = vec![Some(row.sequence.to_string())];
            if table.parent.is_none() {
                values.push(Some(row.value.get("id").is_some().to_string()));
            }
            values.extend(row.positions.into_iter().map(|p| Some(p.to_string())));
            for column in table.columns {
                values.extend(encode(column, at(row.value, column.path)));
            }
            for (array, value) in arrays.iter_mut().zip(values) {
                array.push(value);
            }
        }
        let selects = types
            .iter()
            .enumerate()
            .map(|(i, ty)| format!("c{i}::{ty}"))
            .collect::<Vec<_>>()
            .join(",");
        let args = types
            .iter()
            .enumerate()
            .map(|(i, ty)| {
                format!(
                    "${}::{}[]",
                    i + 1,
                    if *ty == "bytea" { "bytea" } else { "text" }
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let aliases = (0..names.len())
            .map(|i| format!("c{i}"))
            .collect::<Vec<_>>()
            .join(",");
        tx.execute(
            &format!(
                "INSERT INTO {}({}) SELECT {selects} FROM unnest({args}) AS a({aliases})",
                table.name,
                names.join(",")
            ),
            arrays
                .iter()
                .zip(&types)
                .map(|(array, ty)| {
                    if *ty == "bytea" {
                        pg::bytea_array(array.iter().map(|v| v.as_deref().map(str::as_bytes)))
                    } else {
                        pg::ToValue::to_value(array)
                    }
                })
                .collect::<Vec<_>>(),
        )?;
    }
    Ok(())
}
fn string(row: &pg::Row, name: &str) -> pg::Result<Option<String>> {
    row.get::<_, Option<Vec<u8>>>(name)?
        .map(|b| String::from_utf8(b).map_err(|_| pg::Error::Conversion))
        .transpose()
}
fn decode(row: &pg::Row, column: &ArchiveColumn) -> pg::Result<Option<serde_json::Value>> {
    use serde_json::Value as V;
    let n = column.name;
    let state: i64 = row.get(format!("{n}_state").as_str())?;
    if state == 0 {
        return Ok(None);
    }
    if state == 1 {
        return Ok(Some(V::Null));
    }
    let value = match column.kind {
        K::Text => V::String(string(row, &format!("{n}_utf8"))?.ok_or(pg::Error::Conversion)?),
        K::ObjectText if state == 3 => {
            V::String(string(row, &format!("{n}_utf8"))?.ok_or(pg::Error::Conversion)?)
        }
        K::Bool => V::Bool(row.get(format!("{n}_value").as_str())?),
        K::ObjectNumber if state == 2 => serde_json::json!({}),
        K::Object | K::ObjectText => serde_json::json!({}),
        K::Array => serde_json::json!([]),
        K::Number | K::NumberText | K::ObjectNumber => {
            let text = if matches!(column.kind, K::NumberText) {
                string(row, &format!("{n}_utf8"))?
            } else {
                None
            };
            if let Some(s) = text {
                V::String(s)
            } else if let Some(v) = row.get::<_, Option<i64>>(format!("{n}_signed").as_str())? {
                V::Number(v.into())
            } else if let Some(v) =
                row.get::<_, Option<String>>(format!("{n}_unsigned").as_str())?
            {
                V::Number(v.parse::<u64>().map_err(|_| pg::Error::Conversion)?.into())
            } else {
                let real = if row.get::<_, Option<bool>>(format!("{n}_negative_zero").as_str())?
                    == Some(true)
                {
                    -0.0
                } else {
                    row.get(format!("{n}_real").as_str())?
                };
                V::Number(serde_json::Number::from_f64(real).ok_or(pg::Error::Conversion)?)
            }
        }
    };
    Ok(Some(value))
}
pub(super) fn load(db: &Connection, sequences: &[u64]) -> Result<BTreeMap<u64, serde_json::Value>> {
    if sequences.is_empty() {
        return Ok(BTreeMap::new());
    }
    let links = db
        .prepare(
            "SELECT sequence,body_sequence FROM archive_messages
        WHERE body_sequence IS NOT NULL AND sequence=ANY($1::text[]::bigint[])",
        )?
        .query_map(
            [sequences
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()],
            |r| Ok((r.get::<_, u64>(0)?, r.get::<_, u64>(1)?)),
        )?
        .collect::<pg::Result<BTreeMap<_, _>>>()?;
    if links.is_empty() {
        return load_layout(db, sequences, TABLES);
    }
    let mut ids = sequences
        .iter()
        .map(|s| *links.get(s).unwrap_or(s))
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    let mut bodies = load_layout(db, &ids, TABLES)?;
    for (sequence, source) in links {
        let body = bodies.get(&source).ok_or(StoreError::Internal)?.clone();
        bodies.insert(sequence, body);
    }
    let requested = sequences
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    bodies.retain(|seq, _| requested.contains(seq));
    Ok(bodies)
}
fn load_layout(
    db: &Connection,
    sequences: &[u64],
    tables: &[ArchiveTable],
) -> Result<BTreeMap<u64, serde_json::Value>> {
    if sequences.is_empty() {
        return Ok(BTreeMap::new());
    }
    let ids = sequences
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let mut groups = Vec::<Vec<Record>>::new();
    for table in tables {
        if table.parent.is_some_and(|parent| {
            !groups[parent]
                .iter()
                .any(|r| at(&r.value, table.path).is_some_and(serde_json::Value::is_array))
        }) {
            groups.push(vec![]);
            continue;
        }
        let mut names = vec!["sequence".to_owned()];
        names.extend(table.positions.iter().map(|p| (*p).into()));
        let order = names.join(",");
        for column in table.columns {
            names.extend(cells(column).into_iter().map(|(n, ty)| {
                if ty == "numeric" {
                    format!("{n}::text AS {n}")
                } else if ty == "smallint" {
                    format!("{n}::bigint AS {n}")
                } else {
                    n
                }
            }));
        }
        if table.parent.is_none() {
            names.push("native_id_present".into());
            names.push("h.message_id AS native_message_id".into());
        }
        let source = if table.parent.is_none() {
            "archive_native JOIN archive_messages h USING(sequence)"
        } else {
            table.name
        };
        let mut statement = db.prepare(&format!(
            "SELECT {} FROM {} WHERE sequence=ANY($1::bigint[]) ORDER BY {order}",
            names.join(","),
            source
        ))?;
        groups.push(
            statement
                .query_map([ids.clone()], |row| {
                    let mut value = serde_json::json!({});
                    for column in table.columns {
                        if let Some(item) = decode(row, column)? {
                            put(&mut value, column.path, item);
                        }
                    }
                    if table.parent.is_none() && row.get::<_, bool>("native_id_present")? {
                        value["id"] = serde_json::Value::String(row.get("native_message_id")?);
                    }
                    Ok(Record {
                        sequence: row.get("sequence")?,
                        positions: table
                            .positions
                            .iter()
                            .map(|p| row.get(*p))
                            .collect::<pg::Result<_>>()?,
                        value,
                    })
                })?
                .collect::<pg::Result<_>>()?,
        );
    }
    for index in (1..tables.len()).rev() {
        let table = &tables[index];
        let parent = table.parent.ok_or(StoreError::Internal)?;
        let children = std::mem::take(&mut groups[index]);
        let parents = groups[parent]
            .iter()
            .enumerate()
            .map(|(i, r)| ((r.sequence, r.positions.clone()), i))
            .collect::<BTreeMap<_, _>>();
        for row in children {
            let mut positions = row.positions.clone();
            let position = positions.pop().ok_or(StoreError::Internal)?;
            let i = *parents
                .get(&(row.sequence, positions))
                .ok_or(StoreError::Internal)?;
            let target = &mut groups[parent][i].value;
            let items_vec = at_mut(target, table.path)
                .and_then(serde_json::Value::as_array_mut)
                .ok_or(StoreError::Internal)?;
            if position != items_vec.len() as i64 {
                return Err(StoreError::Internal);
            }
            items_vec.push(row.value);
        }
    }
    let mut result = BTreeMap::new();
    for row in std::mem::take(&mut groups[0]) {
        result.insert(
            row.sequence,
            NativeArchiveMessage::from_storage(&row.value)
                .map_err(invalid)?
                .into_wire(),
        );
    }
    if result.len() != sequences.len() {
        return Err(StoreError::Internal);
    }
    Ok(result)
}

pub(super) fn validate_identity(
    command: &str,
    message_id: &str,
    value: &serde_json::Value,
) -> anyhow::Result<()> {
    NativeArchiveMessage::from_wire(value).map_err(|e| {
        anyhow::anyhow!(
            "Command {command}, message {message_id}: {e}; original retained by rollback"
        )
    })?;
    anyhow::ensure!(value.get("id").is_none() || value.get("id").and_then(serde_json::Value::as_str)==Some(message_id),
        "Command {command}, message {message_id}: native ID mismatch; original retained by rollback");
    Ok(())
}
