//! Independent read-model refresh, not a side effect of presence/view requests.
use super::*;
use std::time::Duration;

pub(super) fn start(app: App) {
    tokio::spawn(async move {
        let mut tick=tokio::time::interval(Duration::from_secs(2));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            if app.stopping.load(std::sync::atomic::Ordering::Relaxed) { break; }
            let (runners,online)={
                let registry=app.registry.read().await;
                (registry.entries.keys().map(ToString::to_string).collect(),
                 registry.entries.iter().filter(|(_,entry)|entry.connection()==ConnectionState::Online)
                    .map(|(id,_)|id.to_string()).collect())
            };
            let store=app.store.clone();
            match tokio::task::spawn_blocking(move ||store.refresh_desktop_observations(runners,online)).await {
                Ok(Ok(())) => {},
                result => eprintln!("Desktop aggregate refresh failed: {result:?}; background retry follows"),
            }
        }
    });
}
