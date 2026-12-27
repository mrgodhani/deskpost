//! Connections to mail servers. Certificates are always verified, with one
//! exception: a bridge on this computer, which signs its own.

use std::sync::Arc;
use std::time::Duration;

use rustls::ClientConfig;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sortwren_core::model::{AppError, ServerConfig, TlsMode};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::errors;

pub(crate) type MailStream = TlsStream<TcpStream>;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);

/// Certificates to trust besides the system's own. Empty outside tests.
#[derive(Debug, Clone, Default)]
pub(crate) struct Trust {
    pub extra_roots: Vec<CertificateDer<'static>>,
}

pub(crate) fn is_loopback_host(host: &str) -> bool {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    host == "127.0.0.1" || host == "::1" || host.eq_ignore_ascii_case("localhost")
}

/// Refuses settings that could never be connected to safely.
pub(crate) fn check_server(server: &ServerConfig) -> Result<(), AppError> {
    if server.tls == TlsMode::Loopback && !is_loopback_host(&server.host) {
        return Err(AppError::new(
            "loopback_only",
            "The local bridge setting only works for a mail bridge on this computer (127.0.0.1). Choose SSL/TLS or STARTTLS for any other server.",
        ));
    }
    if server.port == 0 || server_name(&server.host).is_none() {
        return Err(AppError::new(
            "bad_server",
            "The server name or port is not valid. Enter a name such as imap.example.com and the port from your provider.",
        ));
    }
    Ok(())
}

pub(crate) fn server_name(host: &str) -> Option<ServerName<'static>> {
    ServerName::try_from(bare_host(host).to_owned()).ok()
}

/// The host without the brackets people put round IPv6 addresses.
fn bare_host(host: &str) -> &str {
    host.trim().trim_start_matches('[').trim_end_matches(']')
}

/// Opens an unencrypted socket. Callers must encrypt it before they send
/// anything but the request to do so.
pub(crate) async fn connect_tcp(server: &ServerConfig) -> Result<TcpStream, AppError> {
    check_server(server)?;
    let host = bare_host(&server.host);
    let addresses = timeout(
        CONNECT_TIMEOUT,
        tokio::net::lookup_host((host, server.port)),
    )
    .await
    .map_err(|_| errors::timed_out(host))?
    .map_err(|_| errors::unknown_host(host))?;

    for address in addresses {
        // The name "localhost" can be pointed elsewhere in a hosts file.
        if server.tls == TlsMode::Loopback && !address.ip().is_loopback() {
            continue;
        }
        if let Ok(Ok(stream)) = timeout(CONNECT_TIMEOUT, TcpStream::connect(address)).await {
            // Small commands should leave at once; failing to set this only
            // costs speed.
            let _ = stream.set_nodelay(true);
            return Ok(stream);
        }
    }
    if server.tls == TlsMode::Loopback {
        return Err(AppError::retryable(
            "bridge_not_running",
            format!(
                "Nothing is answering on port {} of this computer. Start your mail bridge, check the port in its settings, then try again.",
                server.port
            ),
        ));
    }
    Err(errors::cannot_reach(host, server.port))
}

fn client_config(server: &ServerConfig, trust: &Trust) -> Result<ClientConfig, AppError> {
    let unavailable = |_| {
        AppError::new(
            "tls_unavailable",
            "Could not set up a secure connection on this computer. Restart Sortwren and try again.",
        )
    };
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(unavailable)?
        .dangerous();
    let verifier: Arc<dyn ServerCertVerifier> = if server.tls == TlsMode::Loopback {
        Arc::new(LoopbackVerifier(provider))
    } else if trust.extra_roots.is_empty() {
        Arc::new(rustls_platform_verifier::Verifier::new(provider).map_err(unavailable)?)
    } else {
        Arc::new(
            rustls_platform_verifier::Verifier::new_with_extra_roots(
                trust.extra_roots.iter().cloned(),
                provider,
            )
            .map_err(unavailable)?,
        )
    };
    Ok(builder
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth())
}

pub(crate) async fn encrypt(
    stream: TcpStream,
    server: &ServerConfig,
    trust: &Trust,
) -> Result<MailStream, AppError> {
    check_server(server)?;
    let host = bare_host(&server.host);
    let name = server_name(host).ok_or_else(|| errors::unknown_host(host))?;
    let connector = TlsConnector::from(Arc::new(client_config(server, trust)?));
    timeout(HANDSHAKE_TIMEOUT, connector.connect(name, stream))
        .await
        .map_err(|_| errors::timed_out(host))?
        .map_err(|error| handshake_error(server, &error))
}

fn handshake_error(server: &ServerConfig, error: &std::io::Error) -> AppError {
    let host = bare_host(&server.host);
    match error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
    {
        Some(rustls::Error::InvalidCertificate(_)) => certificate_refused(host),
        Some(_) => insecure(host),
        None => errors::connection_lost(host),
    }
}

pub(crate) fn certificate_refused(host: &str) -> AppError {
    let message = if is_loopback_host(host) {
        "The mail bridge on this computer uses its own certificate. Set the connection security to Local bridge and select STARTTLS in the bridge's settings.".to_owned()
    } else {
        format!(
            "The certificate of {host} could not be verified, so nothing was sent. Check the server name with your provider. On a public or work network, something may be intercepting the connection."
        )
    };
    AppError::new("certificate_refused", message)
}

pub(crate) fn insecure(host: &str) -> AppError {
    AppError::new(
        "tls_failed",
        format!(
            "Could not open a secure connection to {host}, so nothing was sent. Check the port and security setting with your provider."
        ),
    )
}

/// Accepts whatever certificate a bridge on this computer presents. Refuses
/// every name but the loopback ones, even if it is ever wired up wrongly.
#[derive(Debug)]
struct LoopbackVerifier(Arc<CryptoProvider>);

impl ServerCertVerifier for LoopbackVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if is_loopback_host(&server_name.to_str()) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::NotValidForName,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// Reads one CRLF line without reading past it, so nothing sent before the
/// TLS handshake can be mistaken for something sent after it.
pub(crate) async fn read_line<S: AsyncRead + Unpin>(
    stream: &mut S,
    host: &str,
) -> Result<String, AppError> {
    const MAX_LINE: usize = 16 * 1024;
    let read = async {
        let mut line = Vec::with_capacity(128);
        while line.last() != Some(&b'\n') {
            if line.len() == MAX_LINE {
                return Err(insecure(host));
            }
            line.push(
                stream
                    .read_u8()
                    .await
                    .map_err(|_| errors::connection_lost(host))?,
            );
        }
        Ok(String::from_utf8_lossy(&line).trim_end().to_owned())
    };
    timeout(HANDSHAKE_TIMEOUT, read)
        .await
        .map_err(|_| errors::timed_out(host))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Consequence;
    use crate::testing::{TestCert, tls_accept};
    use tokio::net::TcpListener;

    fn server(host: &str, port: u16, tls: TlsMode) -> ServerConfig {
        ServerConfig {
            host: host.into(),
            port,
            tls,
        }
    }

    async fn tls_server(cert: &TestCert) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let config = cert.server_config();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let _ = tls_accept(tcp, config.clone()).await;
            }
        });
        port
    }

    async fn connect(server: &ServerConfig, trust: &Trust) -> Result<MailStream, AppError> {
        encrypt(connect_tcp(server).await?, server, trust).await
    }

    #[tokio::test]
    async fn loopback_mode_accepts_a_self_signed_certificate_on_this_computer() {
        let port = tls_server(&TestCert::self_signed("bridge.example")).await;
        for host in ["127.0.0.1", "localhost"] {
            let config = server(host, port, TlsMode::Loopback);
            assert!(connect(&config, &Trust::default()).await.is_ok(), "{host}");
        }
    }

    #[tokio::test]
    async fn loopback_mode_refuses_every_other_host() {
        for host in [
            "imap.example.com",
            "192.168.1.10",
            "127.0.0.1.example.com",
            "localhost.example.com",
            "0.0.0.0",
            "::2",
            "",
        ] {
            let error = connect_tcp(&server(host, 1143, TlsMode::Loopback))
                .await
                .unwrap_err();
            assert_eq!(error.code, "loopback_only", "{host}");
        }
    }

    #[test]
    fn loopback_verifier_refuses_other_names_by_itself() {
        let verifier = LoopbackVerifier(Arc::new(rustls::crypto::aws_lc_rs::default_provider()));
        let cert = TestCert::self_signed("imap.example.com");
        let verify = |name: &str| {
            verifier.verify_server_cert(
                &cert.der(),
                &[],
                &server_name(name).unwrap(),
                &[],
                UnixTime::now(),
            )
        };
        assert!(verify("127.0.0.1").is_ok());
        assert!(verify("::1").is_ok());
        assert!(verify("imap.example.com").is_err());
        assert!(verify("10.0.0.1").is_err());
    }

    #[tokio::test]
    async fn other_modes_refuse_a_self_signed_certificate_even_on_this_computer() {
        let port = tls_server(&TestCert::self_signed("localhost")).await;
        for tls in [TlsMode::Implicit, TlsMode::Starttls] {
            let error = connect(&server("localhost", port, tls), &Trust::default())
                .await
                .unwrap_err();
            assert_eq!(error.code, "certificate_refused");
            assert!(!error.retryable);
        }
    }

    #[tokio::test]
    async fn a_trusted_certificate_must_also_match_the_name() {
        let cert = TestCert::trusted("localhost");
        let port = tls_server(&cert).await;
        let good = connect(&server("localhost", port, TlsMode::Implicit), &cert.trust()).await;
        assert!(good.is_ok(), "{:?}", good.err());
        let error = connect(&server("127.0.0.1", port, TlsMode::Implicit), &cert.trust())
            .await
            .unwrap_err();
        assert_eq!(error.code, "certificate_refused");
    }

    #[tokio::test]
    async fn bad_settings_and_closed_ports_say_what_to_do() {
        for config in [
            server("", 993, TlsMode::Implicit),
            server("bad host", 993, TlsMode::Implicit),
            server("imap.example.com", 0, TlsMode::Implicit),
        ] {
            assert_eq!(connect_tcp(&config).await.unwrap_err().code, "bad_server");
        }
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let closed = connect_tcp(&server("127.0.0.1", port, TlsMode::Implicit)).await;
        let closed = closed.unwrap_err();
        assert_eq!(closed.code, "cannot_connect");
        assert_eq!(Consequence::of(&closed), Consequence::NotReached);
        assert!(closed.retryable);
        let bridge = connect_tcp(&server("127.0.0.1", port, TlsMode::Loopback)).await;
        let bridge = Consequence::of(&bridge.unwrap_err());
        assert_eq!(bridge, Consequence::NoBridge);
        assert!(bridge.never_left());
        assert!(!bridge.is_offline(), "the user has to start it");
    }

    #[tokio::test]
    async fn read_line_stops_at_the_line_end_and_at_the_limit() {
        let mut input: &[u8] = b"* OK ready\r\nleft over";
        assert_eq!(
            read_line(&mut input, "mail.example.com").await.unwrap(),
            "* OK ready"
        );
        assert_eq!(input, b"left over");
        let endless = vec![b'x'; 64 * 1024];
        assert_eq!(
            read_line(&mut endless.as_slice(), "mail.example.com")
                .await
                .unwrap_err()
                .code,
            "tls_failed"
        );
        assert_eq!(
            read_line(&mut &b"cut off"[..], "mail.example.com")
                .await
                .unwrap_err()
                .code,
            "connection_lost"
        );
    }
}
