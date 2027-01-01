use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::middleware;
use finance_query::Providers;
use finance_query_server::{
    AppState, FeedHub, StreamHub,
    cache::Cache,
    graphql,
    limits::{MAX_SOCKETS_PER_CLIENT, MAX_WS_MESSAGE},
    metrics::WEBSOCKET_CONNECTIONS,
    rate_limit::{RateLimitConfig, RateLimiterState, rate_limit_middleware},
};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn serve(requests_per_minute: u32) -> SocketAddr {
    let state = AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(Providers::builder().providers([]).build().await.unwrap()),
    };
    let schema = graphql::build_schema(state);
    let limiter = RateLimiterState::new(RateLimitConfig {
        requests_per_minute,
        trust_forwarded_for: false,
    });
    let app = graphql::graphql_routes(schema.clone())
        .layer(axum::Extension(schema))
        .layer(middleware::from_fn_with_state(
            limiter,
            rate_limit_middleware,
        ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    addr
}

async fn connect(addr: SocketAddr) -> Socket {
    let mut request = format!("ws://{addr}/graphql/ws")
        .into_client_request()
        .unwrap();
    request.headers_mut().insert(
        "sec-websocket-protocol",
        "graphql-transport-ws".parse().unwrap(),
    );
    let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    socket
        .send(Message::text(r#"{"type":"connection_init"}"#))
        .await
        .unwrap();
    let ack = next_text(&mut socket).await.unwrap();
    assert!(ack.contains("connection_ack"), "{ack}");
    socket
}

async fn next_text(socket: &mut Socket) -> Option<String> {
    let message = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("server answers")?;
    match message {
        Ok(Message::Text(text)) => Some(text.to_string()),
        _ => None,
    }
}

fn subscribe(id: &str) -> Message {
    Message::text(format!(
        r#"{{"type":"subscribe","id":"{id}","payload":{{"query":"{{ __typename }}"}}}}"#
    ))
}

#[tokio::test]
async fn an_open_socket_counts_as_a_websocket_connection() {
    let _socket = connect(serve(60).await).await;
    assert!(WEBSOCKET_CONNECTIONS.get() >= 1.0);
}

#[tokio::test]
async fn a_message_over_the_size_limit_ends_the_connection() {
    let mut socket = connect(serve(60).await).await;
    let pad = "x".repeat(MAX_WS_MESSAGE);
    socket
        .send(Message::text(format!(
            r#"{{"type":"ping","payload":{{"pad":"{pad}"}}}}"#
        )))
        .await
        .unwrap();
    assert_eq!(next_text(&mut socket).await, None);
}

#[tokio::test]
async fn an_operation_over_the_rate_limit_gets_an_error_and_the_socket_stays_open() {
    let mut socket = connect(serve(2).await).await;
    socket.send(subscribe("1")).await.unwrap();
    let first = next_text(&mut socket).await.unwrap();
    assert!(first.contains("__typename"), "{first}");

    socket.send(subscribe("2")).await.unwrap();
    let refused = loop {
        let text = next_text(&mut socket).await.expect("the socket stays open");
        if text.contains(r#""id":"2""#) {
            break text;
        }
    };
    assert!(refused.contains(r#""type":"error""#), "{refused}");
    assert!(refused.contains("Rate limit exceeded"), "{refused}");

    socket
        .send(Message::text(r#"{"type":"ping"}"#))
        .await
        .unwrap();
    let pong = next_text(&mut socket).await.unwrap();
    assert!(pong.contains("pong"), "{pong}");
}

#[tokio::test]
async fn a_client_holds_at_most_the_socket_cap() {
    let addr = serve(1000).await;
    let mut open = Vec::new();
    for _ in 0..MAX_SOCKETS_PER_CLIENT {
        open.push(connect(addr).await);
    }
    let mut request = format!("ws://{addr}/graphql/ws")
        .into_client_request()
        .unwrap();
    request.headers_mut().insert(
        "sec-websocket-protocol",
        "graphql-transport-ws".parse().unwrap(),
    );
    match tokio_tungstenite::connect_async(request).await {
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
            assert_eq!(response.status(), 429);
        }
        other => panic!("expected a 429, got {other:?}"),
    }

    open.pop().unwrap().close(None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    connect(addr).await;
}
