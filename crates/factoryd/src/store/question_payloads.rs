//! Closed native question storage. Each attribute has a fixed, typed column;
//! each ordered domain collection has its own relation. JSON exists only at
//! the transport boundary and during the one-time legacy migration.
use super::*;
use std::collections::BTreeMap;

mod schema;
use schema::TABLES;

#[derive(Clone, Copy)]
enum Kind {
    Text,
    Bool,
    Unsigned,
    Number,
    Value,
    Marker,
    ExternalId,
    SessionId,
}
struct Column {
    path: &'static [&'static str],
    name: &'static str,
    kind: Kind,
}
struct Table {
    name: &'static str,
    parent: Option<usize>,
    path: &'static [&'static str],
    positions: &'static [&'static str],
    columns: &'static [Column],
    // Field-answer maps have named keys; all other collections are ordered.
    named: bool,
}

fn invalid(message: impl std::fmt::Display) -> StoreError {
    eprintln!("Native question relational adapter: {message}");
    StoreError::Invalid("Unsupported native question; add the named typed adapter before retrying")
}

fn at<'a>(value: &'a serde_json::Value, path: &[&str]) -> Option<&'a serde_json::Value> {
    let mut value = value;
    for key in path {
        value = value.get(*key)?;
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
    let child = value
        .as_object_mut()
        .unwrap()
        .entry(path[0])
        .or_insert(serde_json::Value::Null);
    put(child, &path[1..], item);
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(result, "{b:02x}").expect("String write");
    }
    result
}

fn scalar(value: &serde_json::Value, kind: Kind) -> Result<Vec<Option<String>>> {
    use serde_json::Value as V;
    Ok(match kind {
        Kind::Text => vec![Some(hex(value
            .as_str()
            .ok_or_else(|| invalid("text"))?
            .as_bytes()))],
        Kind::Bool => vec![Some(
            value
                .as_bool()
                .ok_or_else(|| invalid("boolean"))?
                .to_string(),
        )],
        Kind::Unsigned => vec![Some(
            value
                .as_u64()
                .ok_or_else(|| invalid("unsigned integer"))?
                .to_string(),
        )],
        Kind::Marker | Kind::ExternalId | Kind::SessionId => vec![Some("true".into())],
        Kind::Number | Kind::Value => {
            let mut cells = vec![None; 6];
            match value {
                V::String(v) => {
                    cells[0] = Some("text".into());
                    cells[1] = Some(hex(v.as_bytes()));
                }
                V::Bool(v) if matches!(kind, Kind::Value) => {
                    cells[0] = Some("boolean".into());
                    cells[2] = Some(v.to_string());
                }
                V::Number(v) => {
                    if let Some(n) = v.as_i64() {
                        cells[0] = Some("signed".into());
                        cells[3] = Some(n.to_string());
                    } else if let Some(n) = v.as_u64() {
                        cells[0] = Some("unsigned".into());
                        cells[4] = Some(n.to_string());
                    } else {
                        cells[0] = Some("real".into());
                        cells[5] = Some(v.to_string());
                    }
                }
                V::Array(v) if matches!(kind, Kind::Value) && v.iter().all(V::is_string) => {
                    cells[0] = Some("selections".into())
                }
                _ => return Err(invalid("scalar value")),
            }
            cells
        }
    })
}

fn cells(column: &Column) -> Vec<(String, &'static str)> {
    match column.kind {
        Kind::Text => vec![(column.name.into(), "bytea")],
        Kind::Bool | Kind::Marker | Kind::ExternalId | Kind::SessionId => {
            vec![(column.name.into(), "boolean")]
        }
        Kind::Unsigned => vec![(column.name.into(), "numeric")],
        Kind::Number | Kind::Value => [
            ("kind", "text"),
            ("text_utf8", "bytea"),
            ("boolean", "boolean"),
            ("signed", "bigint"),
            ("unsigned", "numeric"),
            ("real", "double precision"),
        ]
        .into_iter()
        .map(|(suffix, ty)| (format!("{}_{suffix}", column.name), ty))
        .collect(),
    }
}

#[derive(Clone)]
struct Record {
    owner: String,
    positions: Vec<i64>,
    key: Option<String>,
    value: serde_json::Value,
}

fn records(owner: &str, value: &serde_json::Value) -> Result<Vec<Vec<Record>>> {
    let mut result: Vec<Vec<Record>> = Vec::new();
    for table in TABLES {
        let mut rows = Vec::new();
        if let Some(parent) = table.parent {
            for record in &result[parent] {
                let Some(items) = at(&record.value, table.path) else {
                    continue;
                };
                if table.named {
                    for (key, value) in items.as_object().ok_or_else(|| invalid(table.name))? {
                        rows.push(Record {
                            owner: owner.into(),
                            positions: record.positions.clone(),
                            key: Some(key.clone()),
                            value: value.clone(),
                        });
                    }
                } else {
                    // Scalar values may share a path with their selection relation.
                    if !items.is_array() && table.path.last() == Some(&"default") {
                        continue;
                    }
                    if !items.is_array() && table.path.is_empty() {
                        continue;
                    }
                    for (position, value) in items
                        .as_array()
                        .ok_or_else(|| invalid(table.name))?
                        .iter()
                        .enumerate()
                    {
                        let mut positions = record.positions.clone();
                        positions.push(
                            i64::try_from(position).map_err(|_| invalid("collection too large"))?,
                        );
                        rows.push(Record {
                            owner: owner.into(),
                            positions,
                            key: record.key.clone(),
                            value: value.clone(),
                        });
                    }
                }
            }
        } else {
            rows.push(Record {
                owner: owner.into(),
                positions: vec![],
                key: None,
                value: value.clone(),
            });
        }
        result.push(rows);
    }
    Ok(result)
}

pub(super) fn save(
    tx: &Transaction<'_>,
    id: QuestionId,
    value: &serde_json::Value,
    external_id: &str,
    session_id: &str,
) -> Result<()> {
    NativeQuestionPayload::from_wire(value).map_err(invalid)?;
    validate_identity(value, external_id, session_id).map_err(invalid)?;
    let id = id.to_string();
    let groups = records(&id, value)?;
    for (table, rows) in TABLES.iter().zip(groups) {
        if rows.is_empty() {
            continue;
        }
        let mut names = vec!["question_id".to_owned()];
        let mut types = vec!["text"];
        for position in table.positions {
            names.push((*position).into());
            types.push("bigint");
        }
        let keyed = table.named || rows[0].key.is_some();
        if keyed {
            names.push("field_key_utf8".into());
            types.push("bytea");
        }
        for column in table.columns {
            for (name, ty) in cells(column) {
                names.push(name);
                types.push(ty);
            }
        }
        let mut arrays = vec![Vec::<Option<String>>::new(); names.len()];
        for row in rows {
            let mut values = vec![Some(row.owner)];
            values.extend(row.positions.into_iter().map(|p| Some(p.to_string())));
            if keyed {
                values.push(row.key.map(|s| hex(s.as_bytes())));
            }
            for column in table.columns {
                values.extend(match at(&row.value, column.path) {
                    Some(value) => scalar(value, column.kind)?,
                    None => vec![None; cells(column).len()],
                });
            }
            for (array, value) in arrays.iter_mut().zip(values) {
                array.push(value);
            }
        }
        let selects = types
            .iter()
            .enumerate()
            .map(|(i, ty)| {
                if *ty == "bytea" {
                    format!("decode(c{i},'hex')")
                } else {
                    format!("c{i}::{ty}")
                }
            })
            .collect::<Vec<_>>()
            .join(",");
        let args = (1..=names.len())
            .map(|i| format!("${i}::text[]"))
            .collect::<Vec<_>>()
            .join(",");
        let aliases = (0..names.len())
            .map(|i| format!("c{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let values = arrays.iter().map(pg::ToValue::to_value).collect::<Vec<_>>();
        tx.execute(
            &format!(
                "INSERT INTO {}({}) SELECT {selects} FROM unnest({args}) AS a({aliases})",
                table.name,
                names.join(",")
            ),
            values,
        )?;
    }
    Ok(())
}

fn string(row: &pg::Row, name: &str) -> pg::Result<Option<String>> {
    row.get::<_, Option<Vec<u8>>>(name)?
        .map(|b| String::from_utf8(b).map_err(|_| pg::Error::Conversion))
        .transpose()
}

fn decode(row: &pg::Row, column: &Column) -> pg::Result<Option<serde_json::Value>> {
    use serde_json::Value as V;
    Ok(match column.kind {
        Kind::Text | Kind::ExternalId | Kind::SessionId => string(row, column.name)?.map(V::String),
        Kind::Bool => row.get::<_, Option<bool>>(column.name)?.map(V::Bool),
        Kind::Marker => row
            .get::<_, Option<bool>>(column.name)?
            .filter(|v| *v)
            .map(|_| {
                // Collection markers are assigned their exact empty shape below.
                serde_json::json!({})
            }),
        Kind::Unsigned => row
            .get::<_, Option<String>>(column.name)?
            .map(|s| {
                s.parse::<u64>()
                    .map(|n| V::Number(n.into()))
                    .map_err(|_| pg::Error::Conversion)
            })
            .transpose()?,
        Kind::Number | Kind::Value => {
            match row
                .get::<_, Option<String>>(format!("{}_kind", column.name).as_str())?
                .as_deref()
            {
                None => None,
                Some("text") => string(row, &format!("{}_text_utf8", column.name))?.map(V::String),
                Some("boolean") => Some(V::Bool(
                    row.get(format!("{}_boolean", column.name).as_str())?,
                )),
                Some("signed") => Some(V::Number(
                    row.get::<_, i64>(format!("{}_signed", column.name).as_str())?
                        .into(),
                )),
                Some("unsigned") => {
                    let text: String = row.get(format!("{}_unsigned", column.name).as_str())?;
                    Some(V::Number(
                        text.parse::<u64>()
                            .map_err(|_| pg::Error::Conversion)?
                            .into(),
                    ))
                }
                Some("real") => Some(V::Number(
                    serde_json::Number::from_f64(
                        row.get(format!("{}_real", column.name).as_str())?,
                    )
                    .ok_or(pg::Error::Conversion)?,
                )),
                Some("selections") => Some(V::Array(vec![])),
                _ => return Err(pg::Error::Conversion),
            }
        }
    })
}

pub(super) fn load(
    db: &Connection,
    ids: Vec<String>,
) -> Result<BTreeMap<String, serde_json::Value>> {
    load_with_diagnostics(db, ids, true)
}

fn load_with_diagnostics(
    db: &Connection,
    ids: Vec<String>,
    diagnostics: bool,
) -> Result<BTreeMap<String, serde_json::Value>> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut groups = Vec::<Vec<Record>>::new();
    for table in TABLES {
        let mut names = vec!["question_id".to_owned()];
        names.extend(table.positions.iter().map(|s| (*s).into()));
        // Only native state answers and their selections use named keys.
        let keyed = table.named || table.parent.is_some_and(|p| TABLES[p].named);
        if keyed {
            names.push("field_key_utf8".into());
        }
        let order = names.join(",");
        for column in table.columns {
            if matches!(column.kind, Kind::ExternalId | Kind::SessionId) {
                let source = if matches!(column.kind, Kind::ExternalId) {
                    "external_id"
                } else {
                    "session_id"
                };
                names.push(format!(
                    "CASE WHEN {} THEN convert_to(q.{source},'UTF8')
                    ELSE NULL END AS {}",
                    column.name, column.name
                ));
                continue;
            }
            names.extend(cells(column).into_iter().map(|(name, ty)| {
                if ty == "numeric" {
                    format!("{}.{name}::text AS {name}", table.name)
                } else {
                    format!("{}.{name} AS {name}", table.name)
                }
            }));
        }
        let join = if table.parent.is_none() {
            " JOIN questions q ON q.id=question_id"
        } else {
            ""
        };
        let owner_filter = if table.parent.is_none() {
            " AND q.id=ANY($1::text[])"
        } else {
            ""
        };
        let mut statement=db.prepare(&format!("SELECT {} FROM {}{join} WHERE question_id=ANY($1::text[]){owner_filter} ORDER BY {order}",
            names.join(","),table.name))?;
        let rows = statement
            .query_map(params![ids.clone()], |r| {
                let mut value = serde_json::json!({});
                for column in table.columns {
                    if let Some(mut item) = decode(r, column)? {
                        if matches!(column.kind, Kind::Marker) {
                            if let Some(child) = TABLES.iter().find(|t| {
                                t.parent.is_some_and(|p| TABLES[p].name == table.name)
                                    && t.path == column.path
                            }) {
                                if !child.named {
                                    item = serde_json::json!([]);
                                }
                            }
                        }
                        put(&mut value, column.path, item);
                    }
                }
                Ok(Record {
                    owner: r.get("question_id")?,
                    positions: table
                        .positions
                        .iter()
                        .map(|p| r.get(*p))
                        .collect::<pg::Result<Vec<i64>>>()?,
                    key: if keyed {
                        string(r, "field_key_utf8")?
                    } else {
                        None
                    },
                    value,
                })
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        groups.push(rows);
    }
    for index in (1..TABLES.len()).rev() {
        let table = &TABLES[index];
        let parent = table.parent.ok_or(StoreError::Internal)?;
        let children = std::mem::take(&mut groups[index]);
        let parents = groups[parent]
            .iter()
            .enumerate()
            .map(|(i, r)| ((r.owner.clone(), r.positions.clone(), r.key.clone()), i))
            .collect::<BTreeMap<_, _>>();
        for row in children {
            let mut positions = row.positions.clone();
            let position = if table.named {
                None
            } else {
                Some(positions.pop().ok_or(StoreError::Internal)?)
            };
            let parent_key = if TABLES[parent].named {
                row.key.clone()
            } else {
                None
            };
            let i = *parents
                .get(&(row.owner, positions, parent_key))
                .ok_or(StoreError::Internal)?;
            let target = &mut groups[parent][i].value;
            let mut collection = at(target, table.path)
                .cloned()
                .ok_or(StoreError::Internal)?;
            if table.named {
                collection
                    .as_object_mut()
                    .ok_or(StoreError::Internal)?
                    .insert(row.key.ok_or(StoreError::Internal)?, row.value);
            } else {
                let array = collection.as_array_mut().ok_or(StoreError::Internal)?;
                if position != Some(array.len() as i64) {
                    return Err(StoreError::Internal);
                }
                array.push(row.value);
            }
            put(target, table.path, collection);
        }
    }
    let mut result = BTreeMap::new();
    for row in std::mem::take(&mut groups[0]) {
        NativeQuestionPayload::from_wire(&row.value).map_err(|error| {
            if diagnostics {
                invalid(error)
            } else {
                StoreError::Invalid("Native question adapter validation failed")
            }
        })?;
        result.insert(row.owner, row.value);
    }
    if result.len() != ids.len() {
        return Err(StoreError::Internal);
    }
    Ok(result)
}

pub(super) fn validate_identity(
    value: &serde_json::Value,
    external_id: &str,
    session_id: &str,
) -> std::result::Result<(), String> {
    for (field, expected) in [("id", external_id), ("sessionID", session_id)] {
        if let Some(actual) = value.get(field) {
            if actual.as_str() != Some(expected) {
                return Err(format!("Native question {field} conflicts with its recorded identity; reconcile the original identities before retrying"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/question_payloads/tests.rs"]
mod tests;
