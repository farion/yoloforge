//! Native credential resolution for legacy relay compatibility, never OAuth refresh.
use super::*;

pub(super) async fn resolve(
    gateway: &Gateway,
    _store: Store,
    _alias: &str,
    id: &str,
) -> Option<OAuthAccess> {
    let snapshot = gateway.native_snapshot(id).await.ok()?;
    Some(OAuthAccess {
        access: snapshot["credential"]["access"].as_str()?.to_owned(),
        metadata: Account {
            account_id: snapshot["credential"]["accountID"].as_str()?.to_owned(),
        },
    })
}
