//! Tool-specific data is an open contract, not a catalog of tool adapters.
//! Each value has one typed relational row; the original payload is not copied.
use super::AdapterError;
use serde_json::{Map, Value};

pub(super) const FIELD: &str = "tool_payload";
pub(super) const NATIVE_FIELD: &str = "native_payload";
pub(super) const METADATA_FIELD: &str = "metadata_payload";
use super::schema::TOOL_HEADER_FIELDS as HEADER;

fn invalid(message: &str) -> AdapterError {
    AdapterError(format!("Invalid relational tool payload: {message}"))
}

fn append(nodes: &mut Vec<Value>, value: Value, parent: Option<usize>, key: Option<String>) {
    let position = nodes.len();
    let mut node = Map::new();
    if let Some(parent) = parent {
        node.insert("parent".into(), Value::from(parent));
    }
    if let Some(key) = key {
        node.insert("key".into(), Value::String(key));
    }
    let kind = match &value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    node.insert("kind".into(), Value::String(kind.into()));
    match &value {
        Value::Bool(_) => {
            node.insert("boolean".into(), value.clone());
        }
        Value::Number(_) => {
            node.insert("number".into(), value.clone());
        }
        Value::String(_) => {
            node.insert("text".into(), value.clone());
        }
        _ => {}
    }
    nodes.push(Value::Object(node));
    match value {
        Value::Array(items) => {
            for item in items {
                append(nodes, item, Some(position), None);
            }
        }
        Value::Object(items) => {
            for (key, item) in items {
                append(nodes, item, Some(position), Some(key));
            }
        }
        _ => {}
    }
}

/// Only the census-backed native text attributes have fixed columns.
fn closed_native(native: &Value) -> bool {
    native.as_object().is_some_and(|map| {
        map.iter().all(|(key, value)| {
            (value.is_string() || value.is_null())
                && super::TABLES[0]
                    .columns
                    .iter()
                    .any(|column| column.path == ["native", key.as_str()])
        })
    })
}

fn move_open_native(object: &mut Map<String, Value>, nodes: &mut Vec<Value>) {
    if object
        .get("native")
        .is_some_and(|native| !closed_native(native))
    {
        let native = object.remove("native").expect("native checked above");
        append(nodes, native, None, Some("native".into()));
    }
}

pub(super) fn encode(value: &Value) -> Value {
    let mut stored = value.clone();
    if let Some(object) = stored.as_object_mut() {
        let mut nodes = vec![];
        move_open_native(object, &mut nodes);
        if !nodes.is_empty() {
            object.insert(NATIVE_FIELD.into(), Value::Array(nodes));
        }
        // Message metadata is an open object in the native API, just like tool
        // metadata. Store it once as typed rows, never a per-plugin field catalog.
        if object.get("metadata").is_some_and(Value::is_object) {
            let metadata = object.remove("metadata").expect("metadata checked above");
            let mut nodes = vec![];
            append(&mut nodes, metadata, None, Some("metadata".into()));
            object.insert(METADATA_FIELD.into(), Value::Array(nodes));
        }
    }
    for collection in ["content", "parts"] {
        for part in stored
            .get_mut(collection)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let tool = part.get("type").and_then(Value::as_str) == Some("tool");
            if !part.is_object() {
                continue;
            }
            let object = part.as_object_mut().expect("tool part is an object");
            let keys = object
                .keys()
                .filter(|key| {
                    !HEADER.contains(&key.as_str())
                        && (tool
                            || !["text", "uri", "mime", "data", "status", "sha256", "output"]
                                .contains(&key.as_str()))
                })
                .cloned()
                .collect::<Vec<_>>();
            let mut nodes = vec![];
            for key in keys {
                let value = object.remove(&key).expect("key collected above");
                append(&mut nodes, value, None, Some(key));
            }
            move_open_native(object, &mut nodes);
            if !nodes.is_empty() {
                object.insert(FIELD.into(), Value::Array(nodes));
            }
        }
    }
    stored
}

fn restore(
    object: &mut Map<String, Value>,
    payload: Value,
    allowed: fn(&str) -> bool,
) -> Result<(), AdapterError> {
    let nodes = payload
        .as_array()
        .ok_or_else(|| invalid("values are not an array"))?;
    if nodes.is_empty() {
        return Err(invalid("empty value collection"));
    }
    let mut children = vec![vec![]; nodes.len()];
    let mut roots = vec![];
    for (index, node) in nodes.iter().enumerate() {
        if !node.as_object().is_some_and(|object| {
            object.keys().all(|key| {
                ["parent", "key", "kind", "text", "number", "boolean"].contains(&key.as_str())
            })
        }) {
            return Err(invalid("invalid stored value record"));
        }
        match node.get("parent") {
            None => roots.push(index),
            Some(parent) => {
                let parent = parent
                    .as_u64()
                    .and_then(|v| usize::try_from(v).ok())
                    .filter(|parent| *parent < index)
                    .ok_or_else(|| invalid("parent does not precede child"))?;
                children[parent].push(index);
            }
        }
    }
    let mut values = vec![None; nodes.len()];
    for index in (0..nodes.len()).rev() {
        let node = &nodes[index];
        let kind = node
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("missing value kind"))?;
        let scalar = match kind {
            "string" => Some(("text", Value::is_string as fn(&Value) -> bool)),
            "number" => Some(("number", Value::is_number as fn(&Value) -> bool)),
            "boolean" => Some(("boolean", Value::is_boolean as fn(&Value) -> bool)),
            "null" | "array" | "object" => None,
            _ => return Err(invalid("unknown value kind")),
        };
        for field in ["text", "number", "boolean"] {
            if node.get(field).is_some() && scalar.is_none_or(|(expected, _)| expected != field) {
                return Err(invalid("multiple scalar representations"));
            }
        }
        let value = if let Some((field, valid)) = scalar {
            if !children[index].is_empty() {
                return Err(invalid("scalar has children"));
            }
            node.get(field)
                .filter(|v| valid(v))
                .cloned()
                .ok_or_else(|| invalid("missing typed scalar"))?
        } else if kind == "null" {
            if !children[index].is_empty() {
                return Err(invalid("null has children"));
            }
            Value::Null
        } else {
            let mut array = vec![];
            let mut map = Map::new();
            for child in &children[index] {
                let value = values[*child]
                    .take()
                    .ok_or_else(|| invalid("child missing"))?;
                if kind == "array" {
                    if nodes[*child].get("key").is_some() {
                        return Err(invalid("array child has an object key"));
                    }
                    array.push(value);
                } else {
                    let key = nodes[*child]
                        .get("key")
                        .and_then(Value::as_str)
                        .ok_or_else(|| invalid("object child has no key"))?;
                    if map.insert(key.into(), value).is_some() {
                        return Err(invalid("duplicate object key"));
                    }
                }
            }
            if kind == "array" {
                Value::Array(array)
            } else {
                Value::Object(map)
            }
        };
        values[index] = Some(value);
    }
    for index in roots {
        let key = nodes[index]
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("root has no key"))?;
        if !allowed(key) {
            return Err(invalid("payload conflicts with a fixed field"));
        }
        let value = values[index]
            .take()
            .ok_or_else(|| invalid("root missing"))?;
        if object.insert(key.into(), value).is_some() {
            return Err(invalid("duplicate legacy/payload field"));
        }
    }
    Ok(())
}

pub(super) fn decode(value: &Value) -> Result<Value, AdapterError> {
    let mut wire = value.clone();
    if let Some(object) = wire.as_object_mut() {
        if let Some(payload) = object.remove(NATIVE_FIELD) {
            restore(object, payload, |key| key == "native")?;
        }
        if let Some(payload) = object.remove(METADATA_FIELD) {
            restore(object, payload, |key| key == "metadata")?;
        }
    }
    for collection in ["content", "parts"] {
        for part in wire
            .get_mut(collection)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if !part.is_object() {
                continue;
            }
            let object = part
                .as_object_mut()
                .ok_or_else(|| invalid("part is not an object"))?;
            let Some(payload) = object.remove(FIELD) else {
                continue;
            }; // Historical typed rows.
            restore(object, payload, |key| {
                key == "native" || !HEADER.contains(&key)
            })?;
        }
    }
    Ok(wire)
}

#[cfg(test)]
#[path = "../../tests/unit/native_archive/tool_payload/tests.rs"]
mod tests;
