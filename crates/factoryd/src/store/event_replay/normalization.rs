use super::*;

// Three closed historical serializers, not stored JSON or a generic lexical
// tree. 0=current sorted compact; 1=legacy form-first compact; 2=legacy
// native-form field order with comma/colon spaces. Validate byte-for-byte before
// accepting a profile; unmodeled escapes, orders and whitespace still block.
pub(super) fn discussion_transport(value: &V, format: u64) -> Result<String> {
    if format == 0 {
        return Ok(serde_json::to_string(value)?);
    }
    if format > 2 {
        return Err(StoreError::Internal);
    }
    fn write(value: &V, path: &str, format: u64, out: &mut String) -> Result<()> {
        let separator = if format == 2 { ", " } else { "," };
        match value {
            V::Object(fields) => {
                let order: &[&str] = match (format, path) {
                    (_, "") => &["form", "answer"],
                    (2, "/form") => &["id", "title", "fields", "metadata", "sessionID"],
                    (2, "/form/fields/*") => {
                        &["key", "type", "title", "custom", "options", "description"]
                    }
                    (2, "/form/fields/*/options/*") => &["label", "value", "description"],
                    _ => &[],
                };
                let mut keys = order
                    .iter()
                    .copied()
                    .filter(|key| fields.contains_key(*key))
                    .collect::<Vec<_>>();
                let mut rest = fields
                    .keys()
                    .map(String::as_str)
                    .filter(|key| !order.contains(key))
                    .collect::<Vec<_>>();
                rest.sort_unstable();
                keys.extend(rest);
                out.push('{');
                for (index, key) in keys.into_iter().enumerate() {
                    if index > 0 {
                        out.push_str(separator);
                    }
                    out.push_str(&serde_json::to_string(key)?);
                    out.push_str(if format == 2 { ": " } else { ":" });
                    write(&fields[key], &format!("{path}/{key}"), format, out)?;
                }
                out.push('}');
            }
            V::Array(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push_str(separator);
                    }
                    write(item, &format!("{path}/*"), format, out)?;
                }
                out.push(']');
            }
            _ => out.push_str(&serde_json::to_string(value)?),
        }
        Ok(())
    }
    let mut out = String::new();
    write(value, "", format, &mut out)?;
    Ok(out)
}

pub(super) fn normalize(schema: &Schema, value: &V) -> Result<V> {
    let mut value = value.clone();
    if schema.name == "CheckpointSpec" {
        let context = value
            .get_mut("context")
            .ok_or_else(|| invalid(schema.name, "missing pinned checkpoint context"))?;
        let original = context
            .as_str()
            .ok_or_else(|| invalid(schema.name, "expected checkpoint context transport string"))?;
        let parsed: V = serde_json::from_str(original)
            .map_err(|_| invalid(schema.name, "invalid pinned checkpoint context"))?;
        if serde_json::to_string(&parsed)? != original {
            return Err(invalid(
                schema.name,
                "noncanonical pinned checkpoint context needs a lexical adapter",
            ));
        }
        *context = parsed;
    }
    if schema.name == "Question" {
        let external = value
            .pointer("/external/external_id")
            .cloned()
            .ok_or(StoreError::Internal)?;
        let session = value
            .get("session_id")
            .cloned()
            .ok_or(StoreError::Internal)?;
        if let Some(payload) = value
            .pointer_mut("/external/payload")
            .and_then(V::as_object_mut)
        {
            for (key, expected) in [("id", external), ("sessionID", session)] {
                if let Some(actual) = payload.get_mut(key) {
                    if *actual != expected {
                        return Err(invalid(
                            schema.name,
                            format_args!("native {key} conflicts with its historical identity"),
                        ));
                    }
                    *actual = V::Bool(true);
                }
            }
        }
    }
    if schema.name == "DiscussionEvidence" {
        if let Some(turns) = value.get_mut("turns").and_then(V::as_array_mut) {
            for turn in turns {
                if let Some(answers) = turn.get_mut("answers").and_then(V::as_array_mut) {
                    for answer in answers {
                        let original = answer.as_str().ok_or_else(|| {
                            invalid(
                                schema.name,
                                "discussion answer must be canonical transport text",
                            )
                        })?;
                        let mut parsed: V = serde_json::from_str(original).map_err(|_| {
                            invalid(schema.name, "invalid historical discussion answer")
                        })?;
                        if !parsed.is_object() || parsed.get("transport_format").is_some() {
                            return Err(invalid(
                                schema.name,
                                "unexpected discussion transport shape or reserved format field",
                            ));
                        }
                        let format = (0..=2)
                            .find(|format| {
                                discussion_transport(&parsed, *format).ok().as_deref()
                                    == Some(original)
                            })
                            .ok_or_else(|| {
                                invalid(
                                    schema.name,
                                    "unmodeled historical discussion transport format",
                                )
                            })?;
                        parsed["transport_format"] = V::from(format);
                        *answer = parsed;
                    }
                }
            }
        }
    }
    Ok(value)
}

pub(super) fn denormalize(schema: &Schema, value: &mut V) -> Result<()> {
    if schema.name == "CheckpointSpec" {
        let context = value.get_mut("context").ok_or(StoreError::Internal)?;
        *context = V::String(serde_json::to_string(context)?);
    }
    if schema.name == "Question" {
        let external = value
            .pointer("/external/external_id")
            .cloned()
            .ok_or(StoreError::Internal)?;
        let session = value
            .get("session_id")
            .cloned()
            .ok_or(StoreError::Internal)?;
        if let Some(payload) = value
            .pointer_mut("/external/payload")
            .and_then(V::as_object_mut)
        {
            for (key, expected) in [("id", external), ("sessionID", session)] {
                if let Some(marker) = payload.get_mut(key) {
                    if *marker != V::Bool(true) {
                        return Err(StoreError::Internal);
                    }
                    *marker = expected;
                }
            }
        }
    }
    if schema.name == "DiscussionEvidence" {
        if let Some(turns) = value.get_mut("turns").and_then(V::as_array_mut) {
            for turn in turns {
                if let Some(answers) = turn.get_mut("answers").and_then(V::as_array_mut) {
                    for answer in answers {
                        let format = answer
                            .as_object_mut()
                            .and_then(|object| object.remove("transport_format"))
                            .and_then(|format| format.as_u64())
                            .ok_or(StoreError::Internal)?;
                        *answer = V::String(discussion_transport(answer, format)?);
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn prepare(schema: &Schema, value: &V) -> Result<Vec<Vec<Record>>> {
    if value.is_null() != (schema.name == "Unit") {
        return Err(StoreError::Invalid(
            "Historical response has an incompatible root kind",
        ));
    }
    let value = normalize(schema, value)?;
    let groups = records(schema, &value)?;
    let mut projected = groups.clone();
    for (offset, rows) in projected.iter_mut().enumerate() {
        for row in rows {
            let original = std::mem::replace(&mut row.value, V::Null);
            for col in TABLES[schema.start + offset].columns {
                if let Some(v) = decode(col, &encode(col, at(&original, col.path))?)? {
                    put(&mut row.value, col.path, v);
                }
            }
        }
    }
    let projected = reassemble(schema, projected)?
        .remove(&0)
        .ok_or(StoreError::Internal)?;
    if !native_value_exact_eq(&projected, &value) {
        return Err(invalid(
            schema.name,
            format_args!(
                "unmodeled original field {}",
                difference(&value, &projected, String::new())
            ),
        ));
    }
    Ok(groups)
}

pub(super) fn difference(original: &V, decoded: &V, path: String) -> String {
    match (original, decoded) {
        (V::Object(left), V::Object(right)) => {
            for key in left.keys().chain(right.keys()) {
                if !matches!((left.get(key),right.get(key)),(Some(a),Some(b)) if native_value_exact_eq(a,b))
                {
                    let path = format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"));
                    return match (left.get(key), right.get(key)) {
                        (Some(a), Some(b)) => difference(a, b, path),
                        _ => path,
                    };
                }
            }
        }
        (V::Array(left), V::Array(right)) => {
            for index in 0..left.len().max(right.len()) {
                if !matches!((left.get(index),right.get(index)),(Some(a),Some(b)) if native_value_exact_eq(a,b))
                {
                    let path = format!("{path}/{index}");
                    return match (left.get(index), right.get(index)) {
                        (Some(a), Some(b)) => difference(a, b, path),
                        _ => path,
                    };
                }
            }
        }
        _ => {}
    }
    if path.is_empty() {
        "/".into()
    } else {
        path
    }
}
