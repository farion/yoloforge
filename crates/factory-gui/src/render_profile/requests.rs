//! Reuse the project's native watcher. No diagnostic-file polling in the
//! render loop and no content, credentials or application state in requests.
use super::Profiler;
use std::{path::PathBuf, sync::mpsc};

enum Request {
    Changed,
    Stop,
}

pub(crate) struct Requests {
    stop: mpsc::Sender<Request>,
    pub ready: mpsc::Receiver<Profiler>,
}

impl Drop for Requests {
    fn drop(&mut self) {
        let _ = self.stop.send(Request::Stop);
    }
}

impl Requests {
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        Self::spawn(
            || crate::persistence::data_dir().map_err(std::io::Error::other),
            wake,
        )
    }

    fn spawn(
        directory: impl FnOnce() -> std::io::Result<PathBuf> + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (stop, changes) = mpsc::channel();
        let (completed, ready) = mpsc::channel();
        let changed = stop.clone();
        let start = std::thread::Builder::new()
            .name("render-profile-requests".into())
            .spawn(move || {
                let run = || -> anyhow::Result<()> {
                    let directory = directory()?;
                    let mut watcher =
                        factory_platform::file_changes::FileChanges::new(move || {
                            let _ = changed.send(Request::Changed);
                        })?;
                    // A missing file watches only its parent, not the Runner tree.
                    // Consume existing startup requests after subscribing as well.
                    watcher.update(vec![directory.join("render-profile.request")])?;
                    loop {
                        watcher.check()?;
                        if let Some(profile) = Profiler::open_request(&directory)? {
                            if completed.send(profile).is_err() {
                                return Ok(());
                            }
                            wake();
                        }
                        match changes.recv() {
                            Ok(Request::Changed) => {}
                            Ok(Request::Stop) | Err(_) => return Ok(()),
                        }
                    }
                };
                if let Err(error) = run() {
                    eprintln!("YoloForge render profile request monitor: {error:#}");
                }
            });
        if let Err(error) = start {
            eprintln!("YoloForge render profile request thread: {error}");
        }
        Self { stop, ready }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render_profile/request_tests.rs"]
mod tests;
