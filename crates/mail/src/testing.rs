//! Scripted mail servers and throwaway certificates for tests. Built only for
//! them, through the `testing` feature.

use std::sync::Arc;

use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use rustls::ServerConfig as TlsServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sortwren_core::model::{Secret, ServerConfig, TlsMode};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

#[cfg(test)]
use crate::tls::Trust;
use crate::{Credential, Endpoint};

pub struct TestCert {
    chain: Vec<CertificateDer<'static>>,
    key: Vec<u8>,
    #[cfg(test)]
    root: CertificateDer<'static>,
}

impl TestCert {
    fn params(name: &str) -> CertificateParams {
        let mut params = CertificateParams::new(vec![name.to_owned()]).unwrap();
        // rcgen gives every certificate the same name. Windows then takes one
        // signed by `trusted`'s authority for a self-signed one and refuses it.
        params.distinguished_name.push(DnType::CommonName, name);
        // Apple's verifier refuses certificates valid for more than 825 days.
        let year = mail_parser::DateTime::from_timestamp(crate::parse::now_ms() / 1000).year;
        params.not_before = rcgen::date_time_ymd(i32::from(year) - 1, 7, 1);
        params.not_after = rcgen::date_time_ymd(i32::from(year) + 1, 7, 1);
        params
    }

    pub fn self_signed(name: &str) -> Self {
        let key = KeyPair::generate().unwrap();
        let cert = Self::params(name).self_signed(&key).unwrap();
        let der = cert.der().clone();
        Self {
            chain: vec![der.clone()],
            key: key.serialize_der(),
            #[cfg(test)]
            root: der,
        }
    }

    /// A certificate for `name` signed by a private authority that only
    /// `trust()` knows about.
    pub fn trusted(name: &str) -> Self {
        let ca_key = KeyPair::generate().unwrap();
        let mut ca = Self::params("Test authority");
        ca.subject_alt_names.clear();
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let root = ca.self_signed(&ca_key).unwrap().der().clone();
        let issuer = Issuer::new(ca, ca_key);

        let key = KeyPair::generate().unwrap();
        let mut leaf = Self::params(name);
        leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let cert = leaf.signed_by(&key, &issuer).unwrap();
        Self {
            chain: vec![cert.der().clone(), root.clone()],
            key: key.serialize_der(),
            #[cfg(test)]
            root,
        }
    }

    pub fn der(&self) -> CertificateDer<'static> {
        self.chain[0].clone()
    }

    #[cfg(test)]
    pub(crate) fn trust(&self) -> Trust {
        Trust {
            extra_roots: vec![self.root.clone()],
        }
    }

    pub fn server_config(&self) -> Arc<TlsServerConfig> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key.clone()));
        Arc::new(
            TlsServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(self.chain.clone(), key)
                .unwrap(),
        )
    }
}

pub async fn tls_accept(
    stream: TcpStream,
    config: Arc<TlsServerConfig>,
) -> std::io::Result<TlsStream<TcpStream>> {
    TlsAcceptor::from(config).accept(stream).await
}

#[derive(Clone, Copy, PartialEq)]
enum Then {
    Continue,
    Tls,
    Close,
}

/// One exchange: the line the client must send next, and the answer. `expect`
/// is compared with the start of the line, after its IMAP tag. A leading `~`
/// means the line has no tag. `{tag}` in the reply becomes the current tag.
#[derive(Clone)]
pub struct Step {
    expect: String,
    reply: Vec<u8>,
    then: Then,
}

pub fn step(expect: &str, reply: impl AsRef<[u8]>) -> Step {
    Step {
        expect: expect.into(),
        reply: reply.as_ref().to_vec(),
        then: Then::Continue,
    }
}

impl Step {
    pub fn then_close(mut self) -> Self {
        self.then = Then::Close;
        self
    }

    pub fn then_tls(mut self) -> Self {
        self.then = Then::Tls;
        self
    }
}

/// The steps of a normal password sign-in over IMAP, then `steps`.
pub fn signed_in(features: &str, steps: Vec<Step>) -> Vec<Step> {
    let mut all = vec![
        step(
            "CAPABILITY",
            "* CAPABILITY IMAP4rev1 AUTH=PLAIN\r\n{tag} OK done\r\n",
        ),
        step("AUTHENTICATE PLAIN", "+ \r\n"),
        step("~", "{tag} OK done\r\n"),
        step(
            "CAPABILITY",
            format!("* CAPABILITY IMAP4rev1 {features}\r\n{{tag}} OK done\r\n"),
        ),
    ];
    all.extend(steps);
    all
}

pub struct Script {
    pub port: u16,
    transcript: JoinHandle<Vec<String>>,
}

impl Script {
    /// Everything the client said. Panics if it strayed from the script.
    pub async fn finish(self) -> Vec<String> {
        tokio::time::timeout(std::time::Duration::from_secs(10), self.transcript)
            .await
            .expect("the client never finished the script")
            .expect("the client strayed from the script")
    }
}

/// Plays `steps` to the first client that connects.
pub async fn serve(cert: &TestCert, tls: TlsMode, greeting: &str, steps: Vec<Step>) -> Script {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = cert.server_config();
    let greeting = greeting.to_owned();
    let transcript = tokio::spawn(async move {
        let (mut tcp, _) = listener.accept().await.unwrap();
        let mut steps = steps.into_iter();
        let mut said = Vec::new();
        if tls != TlsMode::Implicit {
            tcp.write_all(greeting.as_bytes()).await.unwrap();
            if play(&mut tcp, &mut steps, &mut said).await != Then::Tls {
                return said;
            }
        }
        let Ok(mut stream) = tls_accept(tcp, config).await else {
            said.push("<handshake failed>".into());
            return said;
        };
        if tls == TlsMode::Implicit {
            stream.write_all(greeting.as_bytes()).await.unwrap();
        }
        play(&mut stream, &mut steps, &mut said).await;
        let _ = stream.shutdown().await;
        assert!(steps.next().is_none(), "steps left over after {said:?}");
        said
    });
    Script { port, transcript }
}

async fn play<S>(
    stream: &mut S,
    steps: &mut std::vec::IntoIter<Step>,
    said: &mut Vec<String>,
) -> Then
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    // The client waits for each reply, so the buffer is empty at a TLS upgrade.
    let mut stream = BufReader::new(stream);
    let mut tag = String::new();
    while let Some(step) = steps.as_slice().first().cloned() {
        let mut line = Vec::new();
        if stream.read_until(b'\n', &mut line).await.unwrap_or(0) == 0 {
            said.push("<gone>".into());
            assert_eq!(step.expect, "<gone>", "after {said:?}");
            steps.next();
            return Then::Close;
        }
        steps.next();
        let line = String::from_utf8_lossy(&line).trim_end().to_owned();
        let command = if let Some(expected) = step.expect.strip_prefix('~') {
            assert!(line.starts_with(expected), "wanted {expected}, got {line}");
            line
        } else if step.expect == "<data>" {
            let mut body = format!("{line}\r\n");
            while !body.ends_with("\r\n.\r\n") {
                let mut next = Vec::new();
                assert!(stream.read_until(b'\n', &mut next).await.unwrap() > 0);
                body.push_str(&String::from_utf8_lossy(&next));
            }
            body
        } else {
            let (new_tag, command) = line.split_once(' ').unwrap_or(("", &line));
            tag = new_tag.to_owned();
            assert!(
                command.starts_with(&step.expect),
                "wanted {}, got {command}",
                step.expect
            );
            command.to_owned()
        };
        let literal = command
            .strip_suffix('}')
            .and_then(|rest| rest.rsplit_once('{'))
            .and_then(|(_, length)| length.parse::<usize>().ok());
        said.push(command);
        if let Some(length) = literal {
            stream.write_all(b"+ go ahead\r\n").await.unwrap();
            stream.flush().await.unwrap();
            let mut data = vec![0; length + 2];
            stream.read_exact(&mut data).await.unwrap();
            said.push(String::from_utf8_lossy(&data[..length]).into_owned());
        }
        stream
            .write_all(&replace_tag(&step.reply, &tag))
            .await
            .unwrap();
        stream.flush().await.unwrap();
        if step.then != Then::Continue {
            return step.then;
        }
    }
    // Wait for the client to hang up, so its last read is not cut short.
    let mut rest = Vec::new();
    let _ = stream.read_to_end(&mut rest).await;
    Then::Close
}

fn replace_tag(reply: &[u8], tag: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(reply.len());
    let mut rest = reply;
    while let Some(at) = rest.windows(5).position(|window| window == b"{tag}") {
        out.extend_from_slice(&rest[..at]);
        out.extend_from_slice(tag.as_bytes());
        rest = &rest[at + 5..];
    }
    out.extend_from_slice(rest);
    out
}

pub fn endpoint(port: u16, tls: TlsMode) -> Endpoint {
    let server = ServerConfig {
        host: "localhost".into(),
        port,
        tls,
    };
    Endpoint {
        username: "ada@example.com".into(),
        imap: server.clone(),
        smtp: server,
    }
}

pub fn password() -> Credential {
    Credential::Password(Secret("correct horse".into()))
}

pub fn bearer() -> Credential {
    Credential::Bearer(Secret("synthetic-token".into()))
}
