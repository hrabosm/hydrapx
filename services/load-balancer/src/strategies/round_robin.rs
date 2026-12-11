use std::sync::atomic::{AtomicUsize, Ordering};

use crate::{backend::node::Node, strategies::selection_strategy::BackendSelectionStrategy};

#[derive(Debug)]
pub struct RoundRobin {
    current_index: AtomicUsize,
}

impl RoundRobin {
    pub fn new() -> Self {
        RoundRobin {
            current_index: AtomicUsize::new(0),
        }
    }
}

impl BackendSelectionStrategy for RoundRobin {
    fn select_backend<'a>(
        &self,
        nodes: &'a [Node],
    ) -> Option<&'a Node> {
        if nodes.is_empty() {
            return None;
        }

        for _ in 0..nodes.len() {
            let index = self.current_index.fetch_add(1, Ordering::Relaxed);
            let result: &Node = &nodes[index % nodes.len()];
            if result.is_healthy() {
                return Some(result);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, thread};

    use crate::backend::node::Node;

    use super::*;

    #[test]
    fn fails_with_empty_nodes() {
        let nodes = Vec::<Node>::new();
        let round_robin = RoundRobin::new();

        assert!(round_robin.select_backend(&nodes).is_none());
    }

    #[test]
    fn always_selects_first_node_with_only_one_node() {
        let node = Node::from_str("http://test.com").unwrap();
        let nodes = vec![node];
        let round_robin = RoundRobin::new();

        assert_eq!(
            round_robin.select_backend(&nodes).unwrap().uri(),
            nodes[0].uri()
        );
        assert_eq!(
            round_robin.select_backend(&nodes).unwrap().uri(),
            nodes[0].uri()
        );
        assert_eq!(
            round_robin.select_backend(&nodes).unwrap().uri(),
            nodes[0].uri()
        );
    }

    #[test]
    fn cycles_through_backends_in_order() {
        let node = Node::from_str("http://test.com").unwrap();
        let node1 = Node::from_str("http://test1.com").unwrap();
        let node2 = Node::from_str("http://test2.com").unwrap();
        let node3 = Node::from_str("http://test3.com").unwrap();
        let node4 = Node::from_str("http://test4.com").unwrap();
        let nodes = vec![node, node1, node2, node3, node4];
        let round_robin = RoundRobin::new();

        for i in 0..15 {
            assert_eq!(
                round_robin.select_backend(&nodes).unwrap().uri(),
                nodes[i % nodes.len()].uri()
            );
        }
    }

    fn three_nodes() -> Vec<Node> {
        vec![
            Node::from_str("http://a.com").unwrap(),
            Node::from_str("http://b.com").unwrap(),
            Node::from_str("http://c.com").unwrap(),
        ]
    }

    #[test]
    fn never_selects_an_unhealthy_node() {
        let nodes = three_nodes();
        nodes[1].set_healthy(false);
        let round_robin = RoundRobin::new();

        for _ in 0..30 {
            let selected = round_robin.select_backend(&nodes).unwrap();
            assert_ne!(selected.uri(), nodes[1].uri());
        }
    }

    #[test]
    fn spreads_load_evenly_across_remaining_healthy_nodes() {
        let nodes = three_nodes();
        nodes[1].set_healthy(false);
        let round_robin = RoundRobin::new();

        let mut picks_of_a = 0;
        let mut picks_of_c = 0;
        for _ in 0..100 {
            let selected = round_robin.select_backend(&nodes).unwrap();
            if selected.uri() == nodes[0].uri() {
                picks_of_a += 1;
            } else if selected.uri() == nodes[2].uri() {
                picks_of_c += 1;
            }
        }

        assert_eq!(picks_of_a, 50);
        assert_eq!(picks_of_c, 50);
    }

    #[test]
    fn returns_none_when_all_nodes_are_unhealthy() {
        let nodes = three_nodes();
        for node in &nodes {
            node.set_healthy(false);
        }
        let round_robin = RoundRobin::new();

        assert!(round_robin.select_backend(&nodes).is_none());
    }

    #[test]
    fn selects_a_node_again_after_it_recovers() {
        let nodes = three_nodes();
        nodes[1].set_healthy(false);
        let round_robin = RoundRobin::new();
        round_robin.select_backend(&nodes);

        nodes[1].set_healthy(true);

        let picked_recovered_node = (0..nodes.len())
            .any(|_| round_robin.select_backend(&nodes).unwrap().uri() == nodes[1].uri());
        assert!(picked_recovered_node);
    }

    #[test]
    fn handles_multithreading_correctly() {
        let nodes = Arc::new(vec![
            Node::from_str("http://test.com").unwrap(),
            Node::from_str("http://test1.com").unwrap(),
            Node::from_str("http://test2.com").unwrap(),
            Node::from_str("http://test3.com").unwrap(),
            Node::from_str("http://test4.com").unwrap(),
        ]);

        let round_robin = Arc::new(RoundRobin::new());

        // One atomic counter per backend.
        let counters: Arc<Vec<AtomicUsize>> =
            Arc::new((0..nodes.len()).map(|_| AtomicUsize::new(0)).collect());

        let mut handles = Vec::new();

        for _ in 0..10 {
            let nodes = Arc::clone(&nodes);
            let round_robin = Arc::clone(&round_robin);
            let counters = Arc::clone(&counters);

            let handle = thread::spawn(move || {
                for _ in 0..100 {
                    let selected = round_robin.select_backend(&nodes).unwrap();

                    let index = nodes
                        .iter()
                        .position(|node| node.uri() == selected.uri())
                        .unwrap();

                    counters[index].fetch_add(1, Ordering::Relaxed);
                }
            });

            handles.push(handle);
        }

        for handle in handles {
            handle.join().unwrap();
        }

        for counter in counters.iter() {
            assert_eq!(counter.load(Ordering::Relaxed), 200);
        }
    }
}
