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

type BoxError = Box<dyn std::error::Error + Send + Sync>;

pub async fn forward(
    req: Request<Incoming>,
    client: Client<HttpConnector, Incoming>,
    dest_url: &Uri,
) -> Result<Response<UnsyncBoxBody<Bytes, BoxError>>, Infallible> {
    let (mut parts, body) = req.into_parts();

    let mut uri_parts = dest_url.clone().into_parts();
    uri_parts.path_and_query = parts.uri.path_and_query().cloned();
    let new_uri: Uri;

    match Uri::from_parts(uri_parts) {
        Ok(uri) => new_uri = uri,
        Err(_) => {
            let body = Full::new(Bytes::from("Internal server error"))
                .map_err(|never| match never {})
                .boxed_unsync();

            let mut response = Response::new(body);
            *response.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;

            return Ok(response);
        }
    }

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
        Err(_) => {
            let body = Full::new(Bytes::from("Bad Gateway"))
                .map_err(|never| match never {})
                .boxed_unsync();

            let mut response = Response::new(body);
            *response.status_mut() = StatusCode::BAD_GATEWAY;

            Ok(response)
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    use http_body_util::{BodyExt, Full};
    use hyper::server::conn::http1;
    use hyper::service::service_fn;
    use hyper::Method;
    use hyper_util::rt::{TokioExecutor, TokioIo};
    use std::convert::Infallible;
    use tokio::net::TcpListener;

    async fn start_mock_backend() -> Uri {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();

            let service = service_fn(|req: Request<Incoming>| async move {
                let body = format!("{} {}", req.method(), req.uri());

                Ok::<_, Infallible>(
                    Response::new(Full::new(Bytes::from(body)))
                )
            });

            http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await
                .unwrap();
        });

        format!("http://{address}").parse().unwrap()
    }

    async fn start_proxy(backend_uri: Uri) -> std::net::SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();

            let backend_client: Client<HttpConnector, Incoming> =
                Client::builder(TokioExecutor::new()).build_http();

            let service = service_fn(move |req| {
                let client = backend_client.clone();
                let uri = backend_uri.clone();

                async move {
                    forward(req, client, &uri).await
                }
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
        let proxy_address = start_proxy(backend_uri).await;

        let request = Request::builder()
            .method(Method::POST)
            .uri(format!(
                "http://{proxy_address}/tasks?completed=false"
            ))
            .body(Full::new(Bytes::from("test payload")))
            .unwrap();

        let response = test_client()
            .request(request)
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        let body = response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes();

        assert_eq!(body, "POST /tasks?completed=false");
    }

    #[tokio::test]
    async fn returns_bad_gateway_when_backend_is_unavailable() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let unavailable_address = listener.local_addr().unwrap();
        drop(listener);

        let backend_uri: Uri = format!("http://{unavailable_address}")
            .parse()
            .unwrap();

        let proxy_address = start_proxy(backend_uri).await;

        let request = Request::builder()
            .uri(format!("http://{proxy_address}/tasks"))
            .body(Full::new(Bytes::new()))
            .unwrap();

        let response = test_client()
            .request(request)
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);

        let body = response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes();

        assert_eq!(body, "Bad Gateway");
    }
}
