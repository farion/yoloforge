use serde::{Deserialize, Serialize};

/// Reasoning inherits independently of model identity. ModelDefault deliberately
/// stops inheritance and leaves the native model's default unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reasoning {
    #[default]
    Inherit,
    ModelDefault,
    Variant {
        id: String,
    },
}

impl Reasoning {
    pub fn is_inherited(&self) -> bool {
        matches!(self, Self::Inherit)
    }

    pub fn resolve<'a>(&'a self, parent: &'a Self) -> &'a Self {
        if self.is_inherited() {
            parent
        } else {
            self
        }
    }

    pub fn variant(&self) -> Option<&str> {
        match self {
            Self::Variant { id } => Some(id),
            _ => None,
        }
    }

    /// Relational representation: NULL inherits; empty text selects the model
    /// default; nonempty text is the exact native OpenCode variant ID.
    pub fn stored(&self) -> Option<&str> {
        match self {
            Self::Inherit => None,
            Self::ModelDefault => Some(""),
            Self::Variant { id } => Some(id),
        }
    }

    pub fn from_stored(value: Option<String>) -> Self {
        match value {
            None => Self::Inherit,
            Some(id) if id.is_empty() => Self::ModelDefault,
            Some(id) => Self::Variant { id },
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/reasoning.rs"]
mod tests;
