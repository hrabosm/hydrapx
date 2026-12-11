use std::convert::Infallible;

use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full};
use hyper::header::HeaderValue;
use hyper::{
    Request, Response, StatusCode, Uri,
    body::{Bytes, Incoming},
    header,
};
use hyper_util::client::legacy::{Client, connect::HttpConnector};

use crate::backend::pool::Pool;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

pub async fn forward(
    req: Request<Incoming>,
    client: Client<HttpConnector, Incoming>,
    pool: &Pool,
) -> Result<Response<UnsyncBoxBody<Bytes, BoxError>>, Infallible> {
    let (mut parts, body) = req.into_parts();

    let Some(node) = pool.select_backend() else {
        return Ok(error_response(StatusCode::SERVICE_UNAVAILABLE));
    };

    let mut uri_parts = node.uri().clone().into_parts();
    uri_parts.path_and_query = parts.uri.path_and_query().cloned();

    let new_uri = match Uri::from_parts(uri_parts) {
        Ok(uri) => uri,
        Err(_) => return Ok(error_response(StatusCode::INTERNAL_SERVER_ERROR)),
    };

    parts.uri = new_uri;

    let host = parts
        .uri
        .authority()
        .map(|authority| authority.as_str())
        .and_then(|authority| HeaderValue::from_str(authority).ok());

    if let Some(host) = host {
        parts.headers.insert(header::HOST, host);
    }

    let req = Request::from_parts(parts, body);
    match client.request(req).await {
        Ok(response) => {
            let (parts, body) = response.into_parts();
            let boxed_body = body
                .map_err(|err| -> BoxError { Box::new(err) })
                .boxed_unsync();
            Ok(Response::from_parts(parts, boxed_body))
        }
        Err(_) => Ok(error_response(StatusCode::BAD_GATEWAY)),
    }
}

fn error_response(status: StatusCode) -> Response<UnsyncBoxBody<Bytes, BoxError>> {
    let body = Full::new(Bytes::from(status.canonical_reason().unwrap_or("")))
        .map_err(|never| match never {})
        .boxed_unsync();

    let mut response = Response::new(body);
    *response.status_mut() = status;
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    use http_body_util::{BodyExt, Full};
    use hyper::Method;
    use hyper::server::conn::http1;
    use hyper::service::service_fn;
    use hyper_util::rt::{TokioExecutor, TokioIo};
    use std::convert::Infallible;
    use std::sync::Arc;
    use tokio::net::TcpListener;

    use crate::backend::{node::Node, pool::Pool};
    use crate::strategies::round_robin::RoundRobin;

    async fn start_mock_backend() -> Uri {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();

            let service = service_fn(|req: Request<Incoming>| async move {
                let body = format!("{} {}", req.method(), req.uri());

                Ok::<_, Infallible>(Response::new(Full::new(Bytes::from(body))))
            });

            http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await
                .unwrap();
        });

        format!("http://{address}").parse().unwrap()
    }

    fn pool_with_one_node(uri: &Uri) -> Pool {
        let node = Node::from_str(&uri.to_string()).unwrap();
        Pool::new(vec![node], RoundRobin::new()).unwrap()
    }

    async fn start_proxy(pool: Pool) -> std::net::SocketAddr {
        let pool = Arc::new(pool);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();

            let backend_client: Client<HttpConnector, Incoming> =
                Client::builder(TokioExecutor::new()).build_http();

            let service = service_fn(move |req| {
                let client = backend_client.clone();
                let pool = Arc::clone(&pool);

                async move { forward(req, client, &pool).await }
            });

            http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await
                .unwrap();
        });

        address
    }

    fn test_client() -> Client<HttpConnector, Full<Bytes>> {
        Client::builder(TokioExecutor::new()).build_http()
    }

    #[tokio::test]
    async fn forwards_request_and_returns_backend_response() {
        let backend_uri = start_mock_backend().await;
        let proxy_address = start_proxy(pool_with_one_node(&backend_uri)).await;

        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("http://{proxy_address}/tasks?completed=false"))
            .body(Full::new(Bytes::from("test payload")))
            .unwrap();

        let response = test_client().request(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        let body = response.into_body().collect().await.unwrap().to_bytes();

        assert_eq!(body, "POST /tasks?completed=false");
    }

    #[tokio::test]
    async fn returns_bad_gateway_when_backend_is_unavailable() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let unavailable_address = listener.local_addr().unwrap();
        drop(listener);

        let backend_uri: Uri = format!("http://{unavailable_address}").parse().unwrap();

        let proxy_address = start_proxy(pool_with_one_node(&backend_uri)).await;

        let request = Request::builder()
            .uri(format!("http://{proxy_address}/tasks"))
            .body(Full::new(Bytes::new()))
            .unwrap();

        let response = test_client().request(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);

        let body = response.into_body().collect().await.unwrap().to_bytes();

        assert_eq!(body, "Bad Gateway");
    }

    #[tokio::test]
    async fn returns_service_unavailable_when_no_backend_is_healthy() {
        let backend_uri = start_mock_backend().await;
        let pool = pool_with_one_node(&backend_uri);
        pool.select_backend().unwrap().set_healthy(false);

        let proxy_address = start_proxy(pool).await;

        let request = Request::builder()
            .uri(format!("http://{proxy_address}/tasks"))
            .body(Full::new(Bytes::new()))
            .unwrap();

        let response = test_client().request(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
