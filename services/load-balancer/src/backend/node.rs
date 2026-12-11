use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use hyper::Uri;

#[derive(Debug)]
pub struct Node {
    uri: Uri,
    is_healthy: AtomicBool,
    // Connection failures in a row on real requests. Shared by every request
    // thread, so unlike the health checker's streaks it has to be atomic.
    consecutive_failures: AtomicU32,
}

impl Node {
    pub fn from_str(uri: &str) -> Result<Self, hyper::http::uri::InvalidUri> {
        let uri = uri.parse::<Uri>()?;
        Ok(Self {
            uri,
            is_healthy: AtomicBool::new(true),
            consecutive_failures: AtomicU32::new(0),
        })
    }

    pub fn uri(&self) -> &Uri {
        &self.uri
    }

    pub fn is_healthy(&self) -> bool {
        self.is_healthy.load(Ordering::Relaxed)
    }

    pub fn set_healthy(&self, health: bool) {
        if health {
            self.consecutive_failures.store(0, Ordering::Relaxed);
        }
        self.is_healthy.store(health, Ordering::Relaxed)
    }

    pub fn record_success(&self) {
        // Every successful request lands here, so skip the write when there
        // is nothing to reset: a load leaves the cache line shared between
        // cores, a store would make them pass it back and forth.
        if self.consecutive_failures.load(Ordering::Relaxed) != 0 {
            self.consecutive_failures.store(0, Ordering::Relaxed);
        }
    }

    /// Returns true if this failure is the one that marked the node unhealthy.
    pub fn record_failure(&self, threshold: u32) -> bool {
        // fetch_add returns the old value, so exactly one thread sees the
        // count reach the threshold, however many fail at the same time.
        let failures = self.consecutive_failures.fetch_add(1, Ordering::Relaxed) + 1;
        if failures == threshold {
            self.is_healthy.store(false, Ordering::Relaxed);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    fn node() -> Node {
        Node::from_str("http://test.com").unwrap()
    }

    #[test]
    fn new_node_starts_healthy() {
        assert!(node().is_healthy());
    }

    #[test]
    fn can_be_marked_unhealthy() {
        let node = node();

        node.set_healthy(false);

        assert!(!node.is_healthy());
    }

    #[test]
    fn recovers_after_being_marked_healthy_again() {
        let node = node();

        node.set_healthy(false);
        node.set_healthy(true);

        assert!(node.is_healthy());
    }

    #[test]
    fn health_change_on_another_thread_is_visible_through_shared_reference() {
        let node = node();

        // Scoped threads may borrow `node` without an Arc, because the scope
        // joins them before it returns. Both threads only get `&Node`.
        thread::scope(|s| {
            s.spawn(|| node.set_healthy(false));
        });

        assert!(!node.is_healthy());
    }

    #[test]
    fn becomes_unhealthy_after_threshold_consecutive_failures() {
        let node = node();

        assert!(!node.record_failure(3));
        assert!(!node.record_failure(3));
        assert!(node.is_healthy());

        assert!(node.record_failure(3), "the third failure ejects the node");
        assert!(!node.is_healthy());
    }

    #[test]
    fn a_success_resets_the_failure_count() {
        let node = node();

        node.record_failure(3);
        node.record_failure(3);
        node.record_success();
        node.record_failure(3);
        node.record_failure(3);

        assert!(node.is_healthy());
    }

    #[test]
    fn being_marked_healthy_again_resets_the_failure_count() {
        let node = node();
        for _ in 0..3 {
            node.record_failure(3);
        }

        node.set_healthy(true);
        node.record_failure(3);

        assert!(
            node.is_healthy(),
            "one failure after recovery must not eject the node again"
        );
    }

    #[test]
    fn concurrent_failures_eject_the_node_exactly_once() {
        let node = node();
        let ejections = std::sync::atomic::AtomicU32::new(0);

        thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..100 {
                        if node.record_failure(3) {
                            ejections.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                });
            }
        });

        assert!(!node.is_healthy());
        assert_eq!(ejections.load(Ordering::Relaxed), 1);
    }
}
