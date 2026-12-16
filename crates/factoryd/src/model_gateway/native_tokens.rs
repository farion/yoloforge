//! Native credential resolution for legacy relay compatibility, never OAuth refresh.
use super::*;

pub(super) async fn resolve(gateway: &Gateway, store: Store, alias: &str, _: &str) -> Option<OAuthAccess> {
    let id = gateway.binding(store,alias.to_owned()).await?;
    let snapshot = gateway.native_snapshot(&id).await.ok()?;
    Some(OAuthAccess {
        access: snapshot["credential"]["access"].as_str()?.to_owned(),
        metadata: Account {account_id:snapshot["credential"]["accountID"].as_str()?.to_owned()},
    })
}
