use super::*;

pub(super) fn slots(kind: K) -> Vec<(&'static str, Slot)> {
    let mut out = vec![("state", Slot::State)];
    if matches!(kind, K::Text | K::ObjectText | K::NumberText) {
        out.push(("utf8", Slot::Utf8));
    }
    if matches!(kind, K::Bool) {
        out.push(("value", Slot::Value));
    }
    if matches!(kind, K::Number | K::NumberText | K::ObjectNumber) {
        out.push(("signed", Slot::Signed));
        out.push(("unsigned", Slot::Unsigned));
        out.push(("real", Slot::Real));
        out.push(("negative_zero", Slot::NegativeZero));
    }
    out
}

pub(super) fn utf8_bytes(value: &Value) -> Result<Vec<u8>> {
    value
        .as_str()
        .map(|text| text.as_bytes().to_vec())
        .context("native archive text is not a string")
}

pub(super) fn encode(column: &ArchiveColumn, value: Option<&Value>) -> Result<Vec<SqlValue>> {
    let mut out = vec![SqlValue::Null; slots(column.kind).len()];
    let Some(value) = value else {
        out[0] = SqlValue::Integer(0);
        return Ok(out);
    };
    if value.is_null() {
        out[0] = SqlValue::Integer(1);
        return Ok(out);
    }
    out[0] = SqlValue::Integer(2);
    match column.kind {
        K::Text => out[1] = SqlValue::Blob(utf8_bytes(value)?),
        K::ObjectText if value.is_string() => {
            out[0] = SqlValue::Integer(3);
            out[1] = SqlValue::Blob(utf8_bytes(value)?);
        }
        K::Bool => {
            out[1] = SqlValue::Integer(i64::from(
                value
                    .as_bool()
                    .context("native archive boolean is not a bool")?,
            ))
        }
        K::ObjectNumber if value.is_number() => {
            out[0] = SqlValue::Integer(3);
            encode_number(&mut out[1..], value)?;
        }
        K::Number => {
            encode_number(&mut out[1..], value)?;
        }
        K::NumberText => {
            if let Some(text) = value.as_str() {
                out[1] = SqlValue::Blob(text.as_bytes().to_vec());
            } else {
                encode_number(&mut out[2..], value)?;
            }
        }
        _ => {}
    }
    Ok(out)
}

/// The sparse negative-zero marker survives SQLite normalizing -0.0 to +0.0.
pub(super) fn encode_number(slots: &mut [SqlValue], value: &Value) -> Result<()> {
    if let Some(number) = value.as_i64() {
        slots[0] = SqlValue::Integer(number);
    } else if let Some(number) = value.as_u64() {
        slots[1] = SqlValue::Text(number.to_string());
    } else if let Some(number) = value.as_f64() {
        slots[2] = SqlValue::Real(number);
        if number == 0.0 && number.is_sign_negative() {
            slots[3] = SqlValue::Integer(1);
        }
    } else {
        bail!("native archive number has no exact scalar representation");
    }
    Ok(())
}

pub(super) fn cell_text(row: &Row<'_>, name: &str) -> rusqlite::Result<String> {
    let bytes: Vec<u8> = row.get(format!("{name}_utf8").as_str())?;
    String::from_utf8(bytes).map_err(|_| rusqlite::Error::InvalidQuery)
}

pub(super) fn cell_opt_text(row: &Row<'_>, name: &str) -> rusqlite::Result<Option<String>> {
    let bytes: Option<Vec<u8>> = row.get(format!("{name}_utf8").as_str())?;
    bytes
        .map(|bytes| String::from_utf8(bytes).map_err(|_| rusqlite::Error::InvalidQuery))
        .transpose()
}

pub(super) fn cell_number(row: &Row<'_>, name: &str) -> rusqlite::Result<Value> {
    if let Some(value) = row.get::<_, Option<i64>>(format!("{name}_signed").as_str())? {
        return Ok(Value::from(value));
    }
    if let Some(value) = row.get::<_, Option<String>>(format!("{name}_unsigned").as_str())? {
        return Ok(Value::from(
            value
                .parse::<u64>()
                .map_err(|_| rusqlite::Error::InvalidQuery)?,
        ));
    }
    let mut real: f64 = row.get(format!("{name}_real").as_str())?;
    match row.get::<_, Option<i64>>(format!("{name}_negative_zero").as_str())? {
        None => {}
        Some(1) if real == 0.0 => real = -0.0,
        Some(_) => return Err(rusqlite::Error::InvalidQuery),
    }
    serde_json::Number::from_f64(real)
        .map(Value::Number)
        .ok_or(rusqlite::Error::InvalidQuery)
}

pub(super) fn decode(row: &Row<'_>, column: &ArchiveColumn) -> rusqlite::Result<Option<Value>> {
    let name = column.name;
    let state: i64 = row.get(format!("{name}_state").as_str())?;
    if state == 0 {
        return Ok(None);
    }
    if state == 1 {
        return Ok(Some(Value::Null));
    }
    let decoded = match column.kind {
        K::Text => Value::String(cell_text(row, name)?),
        K::ObjectText if state == 3 => Value::String(cell_text(row, name)?),
        K::ObjectNumber if state == 3 => cell_number(row, name)?,
        K::Object | K::ObjectText | K::ObjectNumber => Value::Object(Map::new()),
        K::Array => Value::Array(Vec::new()),
        K::Bool => Value::Bool(row.get::<_, i64>(format!("{name}_value").as_str())? != 0),
        // Only NumberText owns a string slot. Probing utf8 for a plain
        // Number would read a column that does not exist.
        K::Number => cell_number(row, name)?,
        K::NumberText => match cell_opt_text(row, name)? {
            Some(text) => Value::String(text),
            None => cell_number(row, name)?,
        },
    };
    Ok(Some(decoded))
}
