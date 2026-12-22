//! Event bus. In-process for dev and single node; the NATS JetStream adapter implements the same trait.

use std::sync::atomic::{AtomicU64, Ordering};

use async_trait::async_trait;
use tokio::sync::broadcast;

use crate::types::Event;

#[derive(Debug)]
pub struct Subscription {
    rx: broadcast::Receiver<Event>,
    lagged: u64,
}

impl Subscription {
    /// Next event, or `None` once the bus is dropped. Lagged events are counted, not returned.
    pub async fn next(&mut self) -> Option<Event> {
        loop {
            match self.rx.recv().await {
                Ok(ev) => return Some(ev),
                Err(broadcast::error::RecvError::Lagged(n)) => self.lagged += n,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }

    /// Events dropped because this subscriber fell behind.
    #[must_use]
    pub fn lagged(&self) -> u64 {
        self.lagged
    }
}

#[async_trait]
pub trait EventBus: Send + Sync {
    async fn publish(&self, event: Event);
    fn subscribe(&self) -> Subscription;
}

#[derive(Debug)]
pub struct InProcBus {
    tx: broadcast::Sender<Event>,
    published: AtomicU64,
}

impl InProcBus {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(1));
        Self { tx, published: AtomicU64::new(0) }
    }

    #[must_use]
    pub fn published(&self) -> u64 {
        self.published.load(Ordering::Relaxed)
    }
}

impl Default for InProcBus {
    fn default() -> Self {
        Self::new(1024)
    }
}

#[async_trait]
impl EventBus for InProcBus {
    async fn publish(&self, event: Event) {
        self.published.fetch_add(1, Ordering::Relaxed);
        // No subscribers is fine; the audit log is the record of truth, not the bus.
        let _ = self.tx.send(event);
    }

    fn subscribe(&self) -> Subscription {
        Subscription { rx: self.tx.subscribe(), lagged: 0 }
    }
}

/// Stamps events for one run with a monotonic sequence number and publishes them.
pub struct RunEmitter {
    run_id: String,
    seq: AtomicU64,
    bus: std::sync::Arc<dyn EventBus>,
}

impl std::fmt::Debug for RunEmitter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunEmitter").field("run_id", &self.run_id).finish_non_exhaustive()
    }
}

impl RunEmitter {
    #[must_use]
    pub fn new(run_id: &str, bus: std::sync::Arc<dyn EventBus>) -> Self {
        Self { run_id: run_id.to_owned(), seq: AtomicU64::new(0), bus }
    }

    pub async fn emit(&self, kind: crate::types::EventKind) {
        let seq = self.seq.fetch_add(1, Ordering::SeqCst);
        self.bus
            .publish(Event { run_id: self.run_id.clone(), seq, ts_unix_ms: crate::types::now_unix_ms(), kind })
            .await;
    }
}

/// Discards everything. Mock for tests that don't care about events.
#[derive(Debug, Default)]
pub struct NullBus;

#[async_trait]
impl EventBus for NullBus {
    async fn publish(&self, _event: Event) {}

    fn subscribe(&self) -> Subscription {
        let (tx, rx) = broadcast::channel(1);
        drop(tx);
        Subscription { rx, lagged: 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::EventKind;

    fn ev(seq: u64) -> Event {
        Event { run_id: "r".into(), seq, ts_unix_ms: 0, kind: EventKind::RunStarted { goal: "g".into() } }
    }

    #[tokio::test]
    async fn subscribers_see_events_in_order() {
        let bus = InProcBus::new(16);
        let mut sub = bus.subscribe();
        for i in 0..3 {
            bus.publish(ev(i)).await;
        }
        for i in 0..3 {
            assert_eq!(sub.next().await.unwrap().seq, i);
        }
    }

    #[tokio::test]
    async fn slow_subscriber_counts_lag_instead_of_blocking() {
        let bus = InProcBus::new(2);
        let mut sub = bus.subscribe();
        for i in 0..10 {
            bus.publish(ev(i)).await;
        }
        let first = sub.next().await.unwrap();
        assert!(first.seq >= 8);
        assert!(sub.lagged() >= 8);
    }
}
