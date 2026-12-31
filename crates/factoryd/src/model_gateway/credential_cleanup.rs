use super::*;

pub(super) async fn clean_credential(gateway: &Gateway, id: &str) -> bool {
    let mut url = Url::parse(&gateway.0.central.url).expect("validated central URL");
    url.path_segments_mut()
        .expect("validated central URL")
        .pop_if_empty()
        .extend(["api", "credential", id]);
    gateway
        .0
        .client
        .delete(url)
        .basic_auth("opencode", Some(&gateway.0.central.password))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success() || r.status() == StatusCode::NOT_FOUND)
}

pub(crate) fn start_credential_cleanup(
    gateway: Gateway,
    store: Store,
    stopping: Arc<std::sync::atomic::AtomicBool>,
) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    runtime.spawn(async move {
        let channel = store.0.work_wakeups.background("model-credential-cleanup");
        loop {
            if stopping.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let changed = channel.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let db = store.clone();
            let page = tokio::task::spawn_blocking(move || db.model_credentials_to_clean())
                .await
                .ok()
                .and_then(Result::ok);
            let action = clean_page(page, |id| async {
                if !clean_credential(&gateway, &id).await {
                    return false;
                }
                let db = store.clone();
                matches!(
                    tokio::task::spawn_blocking(move || db.finish_model_credential_cleanup(&id))
                        .await,
                    Ok(Ok(()))
                )
            })
            .await;
            match action {
                Next::Drain => continue,
                Next::Retry => {
                    let _ = tokio::time::timeout(Duration::from_secs(60), changed).await;
                }
                Next::Park => changed.await,
            }
        }
    });
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Drain,
    Retry,
    Park,
}

async fn clean_page<F: std::future::Future<Output = bool>>(
    ids: Option<Vec<String>>,
    mut remove: impl FnMut(String) -> F,
) -> Next {
    let Some(ids) = ids else { return Next::Retry };
    let full = ids.len() == 16;
    let mut failed = false;
    for id in ids {
        failed |= !remove(id).await;
    }
    if failed {
        Next::Retry
    } else if full {
        Next::Drain
    } else {
        Next::Park
    }
}

#[cfg(test)]
#[path = "../../tests/unit/model_gateway/credential_cleanup_tests.rs"]
mod tests;
