use std::sync::atomic::{AtomicBool, Ordering};

use hyper::Uri;

#[derive(Debug)]
pub struct Node {
    uri: Uri,
    is_healthy: AtomicBool,
}

impl Node {
    pub fn from_str(uri: &str) -> Result<Self, hyper::http::uri::InvalidUri> {
        let uri = uri.parse::<Uri>()?;
        Ok(Self {
            uri,
            is_healthy: AtomicBool::new(true),
        })
    }

    pub fn uri(&self) -> &Uri {
        &self.uri
    }

    pub fn is_healthy(&self) -> bool {
        self.is_healthy.load(Ordering::Relaxed)
    }

    pub fn set_healthy(&self, health: bool) {
        self.is_healthy.store(health, Ordering::Relaxed)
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
}
