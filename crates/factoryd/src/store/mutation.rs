//! Database-independent ordering for authorized, replayable mutations.
use super::*;

pub(super) fn fingerprint(operation: &str, body: &impl Serialize) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(operation.as_bytes());
    hash.update([0]);
    hash.update(serde_json::to_vec(body)?);
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) fn apply<T: Serialize + DeserializeOwned>(
    authorize: impl FnOnce() -> Result<()>,
    replay: impl FnOnce() -> Result<Option<serde_json::Value>>,
    change: impl FnOnce() -> Result<T>,
    remember: impl FnOnce(&T) -> Result<()>,
) -> Result<T> {
    authorize()?;
    if let Some(response) = replay()? {
        return Ok(serde_json::from_value(response)?);
    }
    let response = change()?;
    remember(&response)?;
    Ok(response)
}

pub(super) fn receipt_matches(
    stored: &str,
    expected: &str,
    legacy: Option<&str>,
    legacy_wire: bool,
) -> Result<()> {
    if stored != expected && !(legacy_wire && legacy == Some(stored)) {
        return Err(StoreError::RequestConflict);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/mutation/tests.rs"]
mod tests;
