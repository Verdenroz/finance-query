use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls::crypto::aws_lc_rs;
use rustls::{ClientConfig, RootCertStore};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{self, handshake::client::Response};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Client config pinned to the aws-lc-rs provider, so connecting never
/// depends on a process-default provider the application may not have set.
pub(crate) fn client_config() -> Result<Arc<ClientConfig>, tungstenite::Error> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = RootCertStore::empty();
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
                .with_safe_default_protocol_versions()
                .map(|builder| {
                    Arc::new(builder.with_root_certificates(roots).with_no_client_auth())
                })
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(|e| tungstenite::Error::Io(std::io::Error::other(e)))
}

/// `true` when retrying the same connect cannot succeed: a bad URL, a TLS
/// setup or certificate failure, or a client-error HTTP upgrade response.
pub fn is_permanent(error: &tungstenite::Error) -> bool {
    match error {
        tungstenite::Error::Url(_) | tungstenite::Error::Tls(_) => true,
        tungstenite::Error::Http(response) => {
            response.status().is_client_error() && response.status() != 429
        }
        tungstenite::Error::Io(io) => io
            .get_ref()
            .is_some_and(|source| source.is::<rustls::Error>()),
        _ => false,
    }
}

/// Longest wait for the TCP, TLS and WebSocket handshakes together.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Open a WebSocket to `url` over TLS using [`client_config`], failing with a
/// [`std::io::ErrorKind::TimedOut`] I/O error when the handshakes take longer than 10 seconds.
pub async fn connect(url: &str) -> Result<(WsStream, Response), tungstenite::Error> {
    connect_within(url, CONNECT_TIMEOUT).await
}

async fn connect_within(
    url: &str,
    limit: Duration,
) -> Result<(WsStream, Response), tungstenite::Error> {
    let connector = Connector::Rustls(client_config()?);
    let handshake =
        tokio_tungstenite::connect_async_tls_with_config(url, None, false, Some(connector));
    tokio::time::timeout(limit, handshake).await.map_err(|_| {
        tungstenite::Error::Io(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("WebSocket handshake took longer than {limit:?}"),
        ))
    })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_config_builds_without_a_process_default_provider() {
        assert!(rustls::crypto::CryptoProvider::get_default().is_none());
        assert!(client_config().is_ok());
    }

    #[test]
    fn url_and_certificate_errors_are_permanent() {
        let url = tungstenite::Error::Url(tungstenite::error::UrlError::NoHostName);
        let cert = tungstenite::Error::Io(std::io::Error::other(
            rustls::Error::InvalidCertificate(rustls::CertificateError::Expired),
        ));
        assert!(is_permanent(&url));
        assert!(is_permanent(&cert));
        assert!(!is_permanent(&tungstenite::Error::ConnectionClosed));
    }

    #[tokio::test]
    async fn a_host_that_never_upgrades_times_out() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (_socket, _) = listener.accept().await.unwrap();
            std::future::pending::<()>().await;
        });

        let result = tokio::time::timeout(
            Duration::from_secs(5),
            connect_within(&format!("ws://{addr}"), Duration::from_millis(200)),
        )
        .await
        .expect("connect gives up within its limit");

        let error = result.unwrap_err();
        assert!(
            matches!(&error, tungstenite::Error::Io(io) if io.kind() == std::io::ErrorKind::TimedOut),
            "{error}"
        );
        assert!(!is_permanent(&error));
    }

    #[tokio::test]
    async fn refused_tls_connection_is_an_error() {
        assert!(connect("wss://127.0.0.1:1").await.is_err());
    }
}
