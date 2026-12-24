//! Independent read-model refresh, not a side effect of presence/view requests.
use super::*;

pub(super) fn start(app: App) {
    tokio::spawn(async move {
        while let Some(work)=app.store.next_background("desktop",&app.stopping).await {
            let (runners,online)={
                let registry=app.registry.read().await;
                (registry.entries.keys().map(ToString::to_string).collect(),
                 registry.entries.iter().filter(|(_,entry)|entry.connection()==ConnectionState::Online)
                    .map(|(id,_)|id.to_string()).collect())
            };
            let store=app.store.clone();
            match tokio::task::spawn_blocking(move || {
                let changed=work.iter().map(|item|item.project).collect();
                let result=store.refresh_desktop_observations(runners,online,&changed);
                store.finish_background("desktop",&work,result.is_err())?;
                result
            }).await {
                Ok(Ok(())) => {},
                result => eprintln!("Desktop aggregate refresh failed: {result:?}; background retry follows"),
            }
        }
    });
}
