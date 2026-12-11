use crate::{backend::node::Node, strategies::selection_strategy::BackendSelectionStrategy};

pub struct Pool {
    nodes: Vec<Node>,
    strategy: Box<dyn BackendSelectionStrategy>,
    failure_threshold: u32,
}

impl Pool {
    pub fn new<T>(nodes: Vec<Node>, strategy: T) -> Result<Self, &'static str>
    where
        T: BackendSelectionStrategy + 'static,
    {
        if nodes.is_empty() {
            return Err("Nodes can't be empty");
        }

        Ok(Self {
            nodes,
            strategy: Box::new(strategy),
            failure_threshold: 3,
        })
    }

    /// Connection failures in a row on real requests that mark a node
    /// unhealthy. Defaults to 3.
    pub fn with_failure_threshold(mut self, failure_threshold: u32) -> Self {
        self.failure_threshold = failure_threshold;
        self
    }

    pub fn failure_threshold(&self) -> u32 {
        self.failure_threshold
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn select_backend(&self) -> Option<&Node> {
        self.strategy.select_backend(&self.nodes)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        backend::{node::Node, pool::Pool},
        strategies::round_robin::RoundRobin,
    };

    #[test]
    fn selects_backends_using_the_provided_strategy() {
        let expected_first_uri = "http://test.com";
        let expected_second_uri = "http://test1.com";
        let node = Node::from_str(expected_first_uri).unwrap();
        let node1 = Node::from_str(expected_second_uri).unwrap();
        let nodes = vec![node, node1];

        let round_robin = RoundRobin::new();

        let pool = Pool::new(nodes, round_robin).unwrap();

        assert_eq!(expected_first_uri, pool.select_backend().unwrap().uri());
        assert_eq!(expected_second_uri, pool.select_backend().unwrap().uri());
        assert_eq!(expected_first_uri, pool.select_backend().unwrap().uri());
    }

    #[test]
    fn returns_none_when_every_node_is_unhealthy() {
        let nodes = vec![
            Node::from_str("http://test.com").unwrap(),
            Node::from_str("http://test1.com").unwrap(),
        ];
        for node in &nodes {
            node.set_healthy(false);
        }

        let pool = Pool::new(nodes, RoundRobin::new()).unwrap();

        assert!(pool.select_backend().is_none());
    }

    #[test]
    fn fails_with_empty_nodes() {
        let nodes = Vec::<Node>::new();

        let round_robin = RoundRobin::new();

        let pool = Pool::new(nodes, round_robin);

        assert!(pool.is_err());
    }
}
