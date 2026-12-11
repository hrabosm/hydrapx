use std::sync::Arc;
use std::time::Duration;

use http_body_util::Empty;
use hyper::Uri;
use hyper::body::Bytes;
use hyper_util::client::legacy::{Client, connect::HttpConnector};
use hyper_util::rt::TokioExecutor;
use tokio::time::{MissedTickBehavior, interval};

use crate::backend::{node::Node, pool::Pool};

pub struct HealthCheckConfig {
    pub path: String,
    pub interval: Duration,
    pub timeout: Duration,
    pub unhealthy_threshold: u32,
    pub healthy_threshold: u32,
}

pub struct HealthChecker {
    pool: Arc<Pool>,
    config: HealthCheckConfig,
    client: Client<HttpConnector, Empty<Bytes>>,
    streaks: Vec<ProbeStreak>,
}

#[derive(Clone, Copy, Default)]
struct ProbeStreak {
    failures: u32,
    successes: u32,
}

impl HealthChecker {
    pub fn new(pool: Arc<Pool>, config: HealthCheckConfig) -> Self {
        let streaks = vec![ProbeStreak::default(); pool.nodes().len()];
        Self {
            pool,
            config,
            client: Client::builder(TokioExecutor::new()).build_http(),
            streaks,
        }
    }

    pub async fn check_all(&mut self) {
        for index in 0..self.pool.nodes().len() {
            let passed = self.probe(&self.pool.nodes()[index]).await;
            self.record(index, passed);
        }
    }

    pub async fn run(mut self) {
        let mut ticker = interval(self.config.interval);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            ticker.tick().await;
            self.check_all().await;
        }
    }

    fn record(&mut self, index: usize, passed: bool) {
        let node = &self.pool.nodes()[index];
        let streak = &mut self.streaks[index];

        if passed {
            streak.successes = streak.successes.saturating_add(1);
            streak.failures = 0;
        } else {
            streak.failures = streak.failures.saturating_add(1);
            streak.successes = 0;
        }

        let healthy = node.is_healthy();
        if healthy && streak.failures >= self.config.unhealthy_threshold {
            node.set_healthy(false);
            eprintln!("Health check marked backend {} unhealthy", node.uri());
        } else if !healthy && streak.successes >= self.config.healthy_threshold {
            node.set_healthy(true);
            eprintln!("Health check marked backend {} healthy", node.uri());
        }
    }

    async fn probe(&self, node: &Node) -> bool {
        let mut parts = node.uri().clone().into_parts();
        parts.path_and_query = match self.config.path.parse() {
            Ok(path) => Some(path),
            Err(_) => return false,
        };
        let Ok(uri) = Uri::from_parts(parts) else {
            return false;
        };

        let result = tokio::time::timeout(self.config.timeout, self.client.get(uri)).await;

        match result {
            Ok(Ok(response)) => response.status().is_success(),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU16, Ordering};
    use std::time::{Duration, Instant};

    use http_body_util::Empty;
    use hyper::body::{Bytes, Incoming};
    use hyper::server::conn::http1;
    use hyper::service::service_fn;
    use hyper::{Request, Response, StatusCode, Uri};
    use hyper_util::rt::TokioIo;
    use tokio::net::TcpListener;

    use super::*;
    use crate::backend::{node::Node, pool::Pool};
    use crate::strategies::round_robin::RoundRobin;

    const HEALTH_PATH: &str = "/health";

    fn test_config() -> HealthCheckConfig {
        HealthCheckConfig {
            path: HEALTH_PATH.to_string(),
            interval: Duration::from_secs(5),
            // Generous, so a slow machine can't make a healthy backend fail a
            // probe. Only the test for a hanging backend shortens it.
            timeout: Duration::from_secs(5),
            unhealthy_threshold: 3,
            healthy_threshold: 2,
        }
    }

    /// A backend that answers `HEALTH_PATH` with whatever status `status`
    /// currently holds, and every other path with 404. The test can change
    /// `status` between probes to simulate a backend going down and back up.
    async fn start_backend(status: Arc<AtomicU16>) -> Uri {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let status = Arc::clone(&status);

                tokio::spawn(async move {
                    let service = service_fn(move |req: Request<Incoming>| {
                        let code = if req.uri().path() == HEALTH_PATH {
                            status.load(Ordering::Relaxed)
                        } else {
                            404
                        };
                        let mut response = Response::new(Empty::<Bytes>::new());
                        *response.status_mut() = StatusCode::from_u16(code).unwrap();
                        async move { Ok::<_, Infallible>(response) }
                    });

                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });

        format!("http://{address}").parse().unwrap()
    }

    /// A backend that accepts connections but never answers.
    async fn start_hanging_backend() -> Uri {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let mut open_connections = Vec::new();
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                open_connections.push(stream);
            }
        });

        format!("http://{address}").parse().unwrap()
    }

    /// An address where nothing is listening, so connecting fails.
    async fn unreachable_backend() -> Uri {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);

        format!("http://{address}").parse().unwrap()
    }

    fn pool_of(uris: &[Uri]) -> Arc<Pool> {
        let nodes = uris
            .iter()
            .map(|uri| Node::from_str(&uri.to_string()).unwrap())
            .collect();
        Arc::new(Pool::new(nodes, RoundRobin::new()).unwrap())
    }

    async fn check_times(checker: &mut HealthChecker, times: usize) {
        for _ in 0..times {
            checker.check_all().await;
        }
    }

    #[tokio::test]
    async fn healthy_backend_stays_healthy() {
        let uri = start_backend(Arc::new(AtomicU16::new(200))).await;
        let pool = pool_of(&[uri]);
        let mut checker = HealthChecker::new(Arc::clone(&pool), test_config());

        check_times(&mut checker, 5).await;

        assert!(pool.nodes()[0].is_healthy());
    }

    #[tokio::test]
    async fn any_2xx_status_counts_as_healthy() {
        let uri = start_backend(Arc::new(AtomicU16::new(204))).await;
        let pool = pool_of(&[uri]);
        let mut checker = HealthChecker::new(Arc::clone(&pool), test_config());

        check_times(&mut checker, 5).await;

        assert!(pool.nodes()[0].is_healthy());
    }

    #[tokio::test]
    async fn probes_the_configured_path() {
        // The backend answers 200 only on HEALTH_PATH, so probing any other
        // path gets 404s and would mark the node unhealthy.
        let uri = start_backend(Arc::new(AtomicU16::new(200))).await;
        let pool = pool_of(&[uri]);
        let config = HealthCheckConfig {
            unhealthy_threshold: 1,
            ..test_config()
        };
        let mut checker = HealthChecker::new(Arc::clone(&pool), config);

        checker.check_all().await;

        assert!(pool.nodes()[0].is_healthy());
    }

    #[tokio::test]
    async fn becomes_unhealthy_only_after_threshold_consecutive_failures() {
        let uri = start_backend(Arc::new(AtomicU16::new(500))).await;
        let pool = pool_of(&[uri]);
        let mut checker = HealthChecker::new(Arc::clone(&pool), test_config());

        check_times(&mut checker, 2).await;
        assert!(
            pool.nodes()[0].is_healthy(),
            "2 failures is below the threshold of 3"
        );

        checker.check_all().await;
        assert!(!pool.nodes()[0].is_healthy());
    }

    #[tokio::test]
    async fn a_success_resets_the_failure_count() {
        let status = Arc::new(AtomicU16::new(500));
        let uri = start_backend(Arc::clone(&status)).await;
        let pool = pool_of(&[uri]);
        let mut checker = HealthChecker::new(Arc::clone(&pool), test_config());

        check_times(&mut checker, 2).await;
        status.store(200, Ordering::Relaxed);
        checker.check_all().await;
        status.store(500, Ordering::Relaxed);
        check_times(&mut checker, 2).await;

        // 4 failures in total, but never 3 in a row.
        assert!(pool.nodes()[0].is_healthy());
    }

    #[tokio::test]
    async fn recovers_only_after_threshold_consecutive_successes() {
        let status = Arc::new(AtomicU16::new(500));
        let uri = start_backend(Arc::clone(&status)).await;
        let pool = pool_of(&[uri]);
        let mut checker = HealthChecker::new(Arc::clone(&pool), test_config());
        check_times(&mut checker, 3).await;
        assert!(!pool.nodes()[0].is_healthy());

        status.store(200, Ordering::Relaxed);

        checker.check_all().await;
        assert!(
            !pool.nodes()[0].is_healthy(),
            "1 success is below the threshold of 2"
        );

        checker.check_all().await;
        assert!(pool.nodes()[0].is_healthy());
    }

    #[tokio::test]
    async fn a_failure_resets_the_success_count_while_recovering() {
        let status = Arc::new(AtomicU16::new(500));
        let uri = start_backend(Arc::clone(&status)).await;
        let pool = pool_of(&[uri]);
        let mut checker = HealthChecker::new(Arc::clone(&pool), test_config());
        check_times(&mut checker, 3).await;

        status.store(200, Ordering::Relaxed);
        checker.check_all().await;
        status.store(500, Ordering::Relaxed);
        checker.check_all().await;
        status.store(200, Ordering::Relaxed);
        checker.check_all().await;

        // 2 successes in total, but never 2 in a row.
        assert!(!pool.nodes()[0].is_healthy());
    }

    #[tokio::test]
    async fn unreachable_backend_counts_as_a_failure() {
        let uri = unreachable_backend().await;
        let pool = pool_of(&[uri]);
        let mut checker = HealthChecker::new(Arc::clone(&pool), test_config());

        check_times(&mut checker, 3).await;

        assert!(!pool.nodes()[0].is_healthy());
    }

    #[tokio::test]
    async fn backend_that_never_answers_counts_as_a_failure_after_the_timeout() {
        let uri = start_hanging_backend().await;
        let pool = pool_of(&[uri]);
        let config = HealthCheckConfig {
            timeout: Duration::from_millis(200),
            ..test_config()
        };
        let timeout = config.timeout;
        let mut checker = HealthChecker::new(Arc::clone(&pool), config);

        let started = Instant::now();
        check_times(&mut checker, 3).await;

        assert!(!pool.nodes()[0].is_healthy());
        // Generous upper bound: without a timeout this would hang forever,
        // so the point is only that each probe gives up.
        assert!(started.elapsed() < timeout * 3 + Duration::from_secs(2));
    }

    #[tokio::test]
    async fn tracks_each_node_independently() {
        let good = start_backend(Arc::new(AtomicU16::new(200))).await;
        let bad = start_backend(Arc::new(AtomicU16::new(503))).await;
        let pool = pool_of(&[good, bad]);
        let mut checker = HealthChecker::new(Arc::clone(&pool), test_config());

        check_times(&mut checker, 3).await;

        assert!(pool.nodes()[0].is_healthy());
        assert!(!pool.nodes()[1].is_healthy());
    }

    #[tokio::test]
    async fn a_streak_does_not_survive_a_health_change_made_elsewhere() {
        let status = Arc::new(AtomicU16::new(500));
        let uri = start_backend(Arc::clone(&status)).await;
        let pool = pool_of(&[uri]);
        let mut checker = HealthChecker::new(Arc::clone(&pool), test_config());

        // One failed probe: a failure streak of 1 while the node is healthy.
        checker.check_all().await;
        // Passive checks eject the node behind the checker's back.
        pool.nodes()[0].set_healthy(false);

        status.store(200, Ordering::Relaxed);
        checker.check_all().await;

        assert!(
            !pool.nodes()[0].is_healthy(),
            "the old failure must not count as a success towards recovery"
        );
    }
}
