//! Closed native harness contract shared by Factory and Runner storage.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeHarness {
    pub instructions: Option<Vec<String>>,
    pub mcp: bool,
    pub servers: bool,
}

impl NativeHarness {
    pub fn parse(value: Option<&serde_json::Value>) -> Result<Option<Self>, &'static str> {
        const INVALID:&str="Unsupported harness field or MCP server; add a typed harness adapter before saving or migrating";
        let Some(value) = value else { return Ok(None) };
        let fields = value.as_object().ok_or(INVALID)?;
        if fields
            .keys()
            .any(|key| !matches!(key.as_str(), "instructions" | "mcp"))
        {
            return Err(INVALID);
        }
        let instructions = fields
            .get("instructions")
            .map(|v| {
                v.as_array()
                    .ok_or(INVALID)?
                    .iter()
                    .map(|v| v.as_str().map(str::to_owned).ok_or(INVALID))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?;
        let mut result = Self {
            instructions,
            ..Default::default()
        };
        if let Some(mcp) = fields.get("mcp") {
            let fields = mcp.as_object().ok_or(INVALID)?;
            if fields.keys().any(|key| key != "servers") {
                return Err(INVALID);
            }
            result.mcp = true;
            if let Some(servers) = fields.get("servers") {
                if !servers.as_object().is_some_and(|s| s.is_empty()) {
                    return Err(INVALID);
                }
                result.servers = true;
            }
        }
        Ok(Some(result))
    }

    pub fn to_wire(&self) -> serde_json::Value {
        let mut value = serde_json::json!({});
        if let Some(paths) = &self.instructions {
            value["instructions"] = serde_json::json!(paths);
        }
        if self.mcp {
            value["mcp"] = serde_json::json!({});
        }
        if self.servers {
            value["mcp"]["servers"] = serde_json::json!({});
        }
        value
    }
}
