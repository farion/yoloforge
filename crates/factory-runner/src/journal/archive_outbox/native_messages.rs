use super::*;

pub(super) fn at<'a>(mut value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    for key in path {
        value = value.get(*key)?;
    }
    Some(value)
}

pub(super) fn at_mut<'a>(mut value: &'a mut Value, path: &[&str]) -> Option<&'a mut Value> {
    for key in path {
        value = value.as_object_mut()?.get_mut(*key)?;
    }
    Some(value)
}

pub(super) fn put(value: &mut Value, path: &[&str], item: Value) -> Result<()> {
    if path.is_empty() {
        ensure!(value.is_null(), "native archive scalar was already present");
        *value = item;
        return Ok(());
    }
    if value.is_null() {
        *value = Value::Object(Map::new());
    }
    let object = value
        .as_object_mut()
        .context("native archive column conflicts with a scalar parent")?;
    put(
        object.entry(path[0].to_owned()).or_insert(Value::Null),
        &path[1..],
        item,
    )
}

pub(super) fn save_native(
    tx: &Transaction<'_>,
    command: CommandId,
    messages: &[Value],
) -> Result<()> {
    let messages = messages
        .iter()
        .map(|message| NativeArchiveMessage::from_wire(message).map(|message| message.to_storage()))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    save_native_storage(tx, command, &messages)
}

pub(super) fn save_native_storage(
    tx: &Transaction<'_>,
    command: CommandId,
    messages: &[Value],
) -> Result<()> {
    let mut groups: Vec<Vec<StoredRow>> = Vec::with_capacity(TABLES.len());
    for table in TABLES {
        let rows = match table.parent {
            Some(parent) => {
                let mut rows = Vec::new();
                for record in &groups[parent] {
                    if let Some(items) = at(&record.value, table.path).and_then(Value::as_array) {
                        for (position, value) in items.iter().enumerate() {
                            let mut positions = record.positions.clone();
                            positions.push(
                                i64::try_from(position)
                                    .context("Native archive collection position exceeds i64")?,
                            );
                            rows.push(StoredRow {
                                ordinal: record.ordinal,
                                positions,
                                value: value.clone(),
                            });
                        }
                    }
                }
                rows
            }
            None => messages
                .iter()
                .enumerate()
                .map(|(ordinal, value)| {
                    Ok(StoredRow {
                        ordinal: i64::try_from(ordinal)
                            .context("Native archive message ordinal exceeds i64")?,
                        positions: Vec::new(),
                        value: value.clone(),
                    })
                })
                .collect::<Result<Vec<_>>>()?,
        };
        groups.push(rows);
    }
    for (table, rows) in TABLES.iter().zip(groups) {
        if rows.is_empty() {
            continue;
        }
        let mut names = vec!["command_id".to_owned(), "message_ordinal".to_owned()];
        if table.parent.is_none() {
            names.push("native_id_present".to_owned());
            names.push("message_id".to_owned());
        }
        names.extend(
            table
                .positions
                .iter()
                .map(|position| (*position).to_owned()),
        );
        for column in table.columns {
            for (suffix, _) in slots(column.kind) {
                names.push(format!("{}_{}", column.name, suffix));
            }
        }
        let placeholders = (1..=names.len())
            .map(|index| format!("?{index}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({placeholders})",
            table.name,
            names
                .iter()
                .map(|name| format!("\"{name}\""))
                .collect::<Vec<_>>()
                .join(",")
        );
        let mut statement = tx.prepare_cached(&sql)?;
        for row in rows {
            let mut values = vec![
                SqlValue::Text(command.to_string()),
                SqlValue::Integer(row.ordinal),
            ];
            if table.parent.is_none() {
                let message_id = row.value.get("id").and_then(Value::as_str);
                values.push(SqlValue::Integer(i64::from(message_id.is_some())));
                values.push(
                    message_id.map_or(SqlValue::Null, |value| SqlValue::Text(value.to_owned())),
                );
            }
            values.extend(row.positions.into_iter().map(SqlValue::Integer));
            for column in table.columns {
                values.extend(encode(column, at(&row.value, column.path))?);
            }
            statement.execute(rusqlite::params_from_iter(values))?;
        }
    }
    Ok(())
}

pub(super) fn load_native(db: &Connection, command: CommandId) -> Result<Vec<StoredRow>> {
    let command_text = command.to_string();
    let mut groups: Vec<Vec<StoredRow>> = Vec::with_capacity(TABLES.len());
    for table in TABLES {
        let mut names = vec!["message_ordinal".to_owned()];
        if table.parent.is_none() {
            names.push("message_id".to_owned());
        }
        names.extend(
            table
                .positions
                .iter()
                .map(|position| (*position).to_owned()),
        );
        for column in table.columns {
            for (suffix, _) in slots(column.kind) {
                names.push(format!("{}_{}", column.name, suffix));
            }
        }
        let order = std::iter::once("message_ordinal")
            .chain(table.positions.iter().copied())
            .collect::<Vec<_>>()
            .join(",");
        let selected = names
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(",");
        let mut statement = db.prepare(&format!(
            "SELECT {selected} FROM {} WHERE command_id=?1 ORDER BY {order}",
            table.name
        ))?;
        let raw = statement
            .query_map([&command_text], |row| {
                let ordinal: i64 = row.get("message_ordinal")?;
                let message_id = if table.parent.is_none() {
                    Some(row.get::<_, String>("message_id")?)
                } else {
                    None
                };
                let mut positions = Vec::with_capacity(table.positions.len());
                for position in table.positions {
                    positions.push(row.get::<_, i64>(*position)?);
                }
                let mut cells = Vec::with_capacity(table.columns.len());
                for column in table.columns {
                    cells.push(decode(row, column)?);
                }
                Ok((ordinal, message_id, positions, cells))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut rows = Vec::with_capacity(raw.len());
        for (ordinal, message_id, positions, cells) in raw {
            // A message is always an object; collection elements may be any
            // scalar and start unset until their single column is decoded.
            let mut value = if table.parent.is_none() {
                Value::Object(Map::new())
            } else {
                Value::Null
            };
            let mut decoded: Vec<(&'static [&'static str], bool)> = Vec::new();
            for (column, item) in table.columns.iter().zip(cells) {
                let parent_present = decoded
                    .iter()
                    .filter(|(path, _)| {
                        path.len() < column.path.len() && column.path.starts_with(path)
                    })
                    .max_by_key(|(path, _)| path.len())
                    .map(|(_, present)| *present);
                match item {
                    Some(item) => {
                        ensure!(
                            parent_present != Some(false),
                            "Command {command}, message {}, native archive column {} has an absent parent; restore the original journal",
                            message_id.as_deref().unwrap_or("<missing id>"),
                            column.path.join(".")
                        );
                        put(&mut value, column.path, item).with_context(|| {
                            format!(
                                "Command {command}, message {}, native archive column {}",
                                message_id.as_deref().unwrap_or("<missing id>"),
                                column.path.join(".")
                            )
                        })?;
                        decoded.push((column.path, true));
                    }
                    None => decoded.push((column.path, false)),
                }
            }
            if let Some(message_id) = message_id {
                bind_message_identity(&mut value, &message_id)
                    .with_context(|| format!("Command {command}"))?;
            }
            rows.push(StoredRow {
                ordinal,
                positions,
                value,
            });
        }
        groups.push(rows);
    }
    for index in (1..TABLES.len()).rev() {
        let table = &TABLES[index];
        let parent_index = table
            .parent
            .context("Native archive child table without parent")?;
        let children = std::mem::take(&mut groups[index]);
        let parents = groups[parent_index]
            .iter()
            .enumerate()
            .map(|(index, row)| ((row.ordinal, row.positions.clone()), index))
            .collect::<BTreeMap<_, _>>();
        for child in children {
            let mut positions = child.positions.clone();
            let position = positions
                .pop()
                .context("Native archive child row without position")?;
            let parent = *parents
                .get(&(child.ordinal, positions))
                .with_context(|| {
                    format!(
                        "Command {command}: native archive relation {} row has no parent; restore the original journal",
                        table.name
                    )
                })?;
            let items = at_mut(&mut groups[parent_index][parent].value, table.path)
                .with_context(|| {
                    format!(
                        "Command {command}: native archive relation {} row has no array parent; restore the original journal",
                        table.name
                    )
                })?
                .as_array_mut()
                .context("Native archive relation parent is not an array")?;
            ensure!(
                position == items.len() as i64,
                "Command {command}: native archive relation {} is out of order; restore the original journal",
                table.name
            );
            items.push(child.value);
        }
    }
    let mut messages = std::mem::take(&mut groups[0]);
    for row in &mut messages {
        row.value = NativeArchiveMessage::from_storage(&row.value)?.into_wire();
    }
    Ok(messages)
}
