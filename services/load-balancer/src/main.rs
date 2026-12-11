mod backend;
mod config;
mod handlers;
mod health;
mod strategies;

use std::sync::Arc;

use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioIo};

use crate::backend::node::Node;
use crate::backend::pool::Pool;
use crate::config::Config;
use crate::handlers::handler::forward;
use crate::health::checker::HealthChecker;
use crate::strategies::round_robin::RoundRobin;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    dotenvy::dotenv().ok();

    let config = Config::from_env();

    let backend_nodes = config
        .backends
        .iter()
        .map(|backend| {
            Node::from_str(backend).map_err(|e| format!("invalid backend {backend:?}: {e}"))
        })
        .collect::<Result<Vec<Node>, _>>()?;

    let backend_pool = Arc::new(
        Pool::new(backend_nodes, RoundRobin::new())
            .map_err(std::io::Error::other)?
            .with_failure_threshold(config.passive_failure_threshold),
    );

    let health_checker = HealthChecker::new(Arc::clone(&backend_pool), config.health_check);
    tokio::spawn(health_checker.run());

    let listener = tokio::net::TcpListener::bind(&config.listen_addr).await?;

    let client: Client<HttpConnector, Incoming> =
        Client::builder(TokioExecutor::new()).build_http();

    loop {
        let (stream, _) = listener.accept().await?;

        let io = TokioIo::new(stream);

        let client = client.clone();
        let pool = Arc::clone(&backend_pool);

        tokio::task::spawn(async move {
            if let Err(err) = http1::Builder::new()
                .serve_connection(io, service_fn(|req| forward(req, client.clone(), &pool)))
                .await
            {
                eprintln!("Error serving connection: {:?}", err);
            }
        });
    }
}
