//! Observe the existing receive, without a second request or a polling clock.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueObservation {
    /// An authenticated SSE response is open (or a JSON response was decoded).
    Connected,
    /// A complete work payload was decoded; execution may now begin.
    Received,
}

impl FactoryClient {
    pub fn observing_queue(
        &self,
        observer: impl Fn(QueueObservation) + Send + Sync + 'static,
    ) -> Self {
        let mut client = self.clone();
        client.queue_observer = Some(std::sync::Arc::new(observer));
        client
    }

    pub(super) fn observe_queue(&self, event: QueueObservation) {
        if let Some(observer) = &self.queue_observer {
            observer(event);
        }
    }
}
