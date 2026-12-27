//! Sending. lettre speaks SMTP; this module decides how to connect and sign
//! in, and explains failures.

use std::collections::HashSet;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use lettre::address::Address as Mailbox;
use lettre::transport::smtp::Error as SmtpError;
use lettre::transport::smtp::authentication::{Credentials, DEFAULT_MECHANISMS, Mechanism};
use lettre::transport::smtp::client::{
    AsyncSmtpConnection, AsyncTokioStream, Certificate, TlsParameters,
};
use lettre::transport::smtp::commands::{Auth, Data, Mail, Rcpt};
use lettre::transport::smtp::extension::{ClientId, Extension, MailBodyParameter, MailParameter};
use sortwren_core::model::{Address, AppError, Draft, ServerConfig, TlsMode};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::timeout;

use crate::compose::clean_address;
use crate::errors::{self, Service, SignIn};
use crate::tls::{self, MailStream, Trust};
use crate::{Credential, Endpoint};

const REPLY_TIMEOUT: Duration = Duration::from_secs(60);
/// RFC 5321 allows servers ten minutes to accept a message.
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(600);

/// Sends a composed message to everyone in the draft's To, Cc and Bcc. The
/// sender is taken from the message's From header.
///
/// The code `delivery_uncertain` means the message may have gone out. Never
/// retry it without asking the user.
pub async fn send(
    endpoint: &Endpoint,
    credential: &Credential,
    draft: &Draft,
    message: &[u8],
) -> Result<(), AppError> {
    send_with(endpoint, credential, draft, message, &Trust::default()).await
}

pub(crate) async fn send_with(
    endpoint: &Endpoint,
    credential: &Credential,
    draft: &Draft,
    message: &[u8],
    trust: &Trust,
) -> Result<(), AppError> {
    let sender = mailbox(&crate::parse_message(message).from)?;
    let recipients = recipients(draft)?;
    let host = endpoint.smtp.host.trim();
    let mut connection = connect(endpoint, credential, trust).await?;

    let international = std::iter::once(&sender)
        .chain(&recipients)
        .any(|address| !AsRef::<str>::as_ref(address).is_ascii());
    let mut parameters = Vec::new();
    if international {
        if !connection
            .server_info()
            .supports_feature(Extension::SmtpUtfEight)
        {
            return Err(AppError::new(
                "address_unsupported",
                format!(
                    "{host} cannot send to addresses with accented or non-Latin letters before the @. Use another address for that person."
                ),
            ));
        }
        parameters.push(MailParameter::SmtpUtfEight);
    }
    if !message.is_ascii() {
        parameters.push(MailParameter::Body(MailBodyParameter::EightBitMime));
    }

    let mail = Mail::new(Some(sender), parameters);
    reply(host, connection.command(mail))
        .await?
        .map_err(|error| refused(host, &error, Stage::Sender))?;
    for recipient in recipients {
        let rcpt = Rcpt::new(recipient.clone(), Vec::new());
        if let Err(error) = reply(host, connection.command(rcpt)).await? {
            let _ = timeout(Duration::from_secs(5), connection.abort()).await;
            return Err(refused(host, &error, Stage::Recipient(recipient.as_ref())));
        }
    }
    let ready = reply(host, connection.command(Data))
        .await?
        .map_err(|error| refused(host, &error, Stage::Message))?;
    if !ready.has_code(354) {
        return Err(AppError::retryable(
            "server_rejected",
            format!(
                "{host} gave an unexpected answer, so the message was not sent. Try again in a moment."
            ),
        ));
    }

    // From here on a lost connection leaves it open whether it was sent.
    match timeout(DELIVERY_TIMEOUT, connection.message(message)).await {
        Ok(Ok(_)) => {}
        Ok(Err(error)) if error.status().is_some() => {
            return Err(refused(host, &error, Stage::Message));
        }
        Ok(Err(_)) | Err(_) => {
            return Err(AppError::new(
                "delivery_uncertain",
                format!(
                    "The connection to {host} was lost while the message was being sent, so it may or may not have gone out. Check your Sent folder or ask the recipient before you send it again."
                ),
            ));
        }
    }
    let _ = timeout(Duration::from_secs(5), connection.quit()).await;
    Ok(())
}

/// Signs in and leaves again.
pub(crate) async fn check(
    endpoint: &Endpoint,
    credential: &Credential,
    trust: &Trust,
) -> Result<(), AppError> {
    let mut connection = connect(endpoint, credential, trust).await?;
    let _ = timeout(Duration::from_secs(5), connection.quit()).await;
    Ok(())
}

fn mailbox(address: &Address) -> Result<Mailbox, AppError> {
    let address = clean_address(address)?;
    address.email.parse().map_err(|_| {
        AppError::new(
            "bad_address",
            "One of the addresses is not valid. Correct it, then try again.",
        )
    })
}

fn recipients(draft: &Draft) -> Result<Vec<Mailbox>, AppError> {
    let mut seen = HashSet::new();
    let mut recipients = Vec::new();
    for address in draft.to.iter().chain(&draft.cc).chain(&draft.bcc) {
        let mailbox = mailbox(address)?;
        if seen.insert(AsRef::<str>::as_ref(&mailbox).to_lowercase()) {
            recipients.push(mailbox);
        }
    }
    if recipients.is_empty() {
        return Err(AppError::new(
            "no_recipients",
            "This message has no recipients. Add at least one address, then send.",
        ));
    }
    Ok(recipients)
}

/// Waits for a reply. The outer error is a lost connection or a timeout, the
/// inner one a refusal by the server.
async fn reply<T>(
    host: &str,
    exchange: impl Future<Output = Result<T, SmtpError>>,
) -> Result<Result<T, SmtpError>, AppError> {
    match timeout(REPLY_TIMEOUT, exchange).await {
        Err(_) => Err(errors::timed_out(host)),
        Ok(Err(error)) if error.status().is_none() && !error.is_client() => {
            Err(errors::connection_lost(host))
        }
        Ok(result) => Ok(result),
    }
}

async fn connect(
    endpoint: &Endpoint,
    credential: &Credential,
    trust: &Trust,
) -> Result<AsyncSmtpConnection, AppError> {
    let server = &endpoint.smtp;
    let host = server.host.trim();
    // An address literal instead of the computer's name, which would be
    // recorded in the message's Received header for every recipient to see.
    let hello = ClientId::Ipv4(Ipv4Addr::LOCALHOST);
    let tcp = tls::connect_tcp(server).await?;

    let mut connection = if server.tls == TlsMode::Implicit {
        let stream = Box::new(Encrypted(tls::encrypt(tcp, server, trust).await?));
        greet(host, stream, &hello).await?
    } else {
        let mut connection = greet(host, Box::new(tcp), &hello).await?;
        if !connection.can_starttls() {
            return Err(errors::no_encryption(host));
        }
        let parameters = tls_parameters(server, trust)?;
        timeout(REPLY_TIMEOUT, connection.starttls(parameters, &hello))
            .await
            .map_err(|_| errors::timed_out(host))?
            .map_err(|error| starttls_error(host, &error))?;
        connection
    };
    sign_in(&mut connection, host, endpoint, credential).await?;
    Ok(connection)
}

async fn greet(
    host: &str,
    stream: Box<dyn AsyncTokioStream>,
    hello: &ClientId,
) -> Result<AsyncSmtpConnection, AppError> {
    timeout(
        REPLY_TIMEOUT,
        AsyncSmtpConnection::connect_with_transport(stream, hello),
    )
    .await
    .map_err(|_| errors::timed_out(host))?
    .map_err(|error| {
        if error.is_transient() || error.is_permanent() {
            AppError::retryable(
                "server_busy",
                format!("{host} is not accepting connections at the moment. Wait a few minutes, then try again."),
            )
        } else if error.is_response() {
            AppError::new(
                "not_a_mail_server",
                format!("{host} did not answer like an SMTP server. Check the server name, port and security setting with your provider."),
            )
        } else {
            errors::connection_lost(host)
        }
    })
}

/// lettre handles the upgrade itself, so its settings must match `tls.rs`:
/// verified everywhere, except on a bridge that `connect_tcp` has already
/// confirmed to be on this computer.
fn tls_parameters(server: &ServerConfig, trust: &Trust) -> Result<TlsParameters, AppError> {
    tls::check_server(server)?;
    let host = server.host.trim();
    let name = host.trim_start_matches('[').trim_end_matches(']');
    let mut builder = TlsParameters::builder(name.to_owned());
    for root in &trust.extra_roots {
        let root = Certificate::from_der(root.to_vec()).map_err(|_| tls::insecure(host))?;
        builder = builder.add_root_certificate(root);
    }
    if server.tls == TlsMode::Loopback {
        builder = builder
            .dangerous_accept_invalid_certs(true)
            .dangerous_accept_invalid_hostnames(true);
    }
    builder.build_rustls().map_err(|_| tls::insecure(host))
}

fn starttls_error(host: &str, error: &SmtpError) -> AppError {
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        let inner = cause
            .downcast_ref::<io::Error>()
            .and_then(io::Error::get_ref)
            .and_then(|inner| inner.downcast_ref::<rustls::Error>())
            .or_else(|| cause.downcast_ref::<rustls::Error>());
        match inner {
            Some(rustls::Error::InvalidCertificate(_)) => return tls::certificate_refused(host),
            Some(_) => return tls::insecure(host),
            None => source = cause.source(),
        }
    }
    if error.status().is_some() || error.is_response() || error.is_client() {
        errors::no_encryption(host)
    } else {
        errors::connection_lost(host)
    }
}

async fn sign_in(
    connection: &mut AsyncSmtpConnection,
    host: &str,
    endpoint: &Endpoint,
    credential: &Credential,
) -> Result<(), AppError> {
    let (secret, kind, mechanisms) = match credential {
        Credential::Password(secret) => (secret, SignIn::Password, DEFAULT_MECHANISMS),
        Credential::Bearer(secret) => (secret, SignIn::Oauth, &[Mechanism::Xoauth2][..]),
    };
    if connection
        .server_info()
        .get_auth_mechanism(mechanisms)
        .is_none()
    {
        return Err(errors::unsupported_sign_in(host));
    }
    let credentials = Credentials::new(endpoint.username.clone(), secret.0.clone());
    let result = if kind == SignIn::Oauth {
        let exchange = async {
            let auth = Auth::new(Mechanism::Xoauth2, credentials, None)?;
            let answer = connection.command(auth).await?;
            // A challenge here carries the reason for a refusal. The server
            // waits for an empty line before it says no.
            if answer.has_code(334) {
                connection.command("\r\n").await
            } else {
                Ok(answer)
            }
        };
        reply(host, exchange).await?
    } else {
        reply(host, connection.auth(mechanisms, &credentials)).await?
    };
    match result {
        Ok(answer) if answer.has_code(235) => Ok(()),
        Ok(_) => Err(errors::sign_in_refused(host, Service::Smtp, kind, "")),
        Err(error) if error.is_transient() => Err(AppError::retryable(
            "server_busy",
            format!(
                "{host} is not accepting sign-ins at the moment. Wait a few minutes, then try again."
            ),
        )),
        Err(error) => Err(errors::sign_in_refused(
            host,
            Service::Smtp,
            kind,
            &error.to_string(),
        )),
    }
}

enum Stage<'a> {
    Sender,
    Recipient(&'a str),
    Message,
}

fn refused(host: &str, error: &SmtpError, stage: Stage<'_>) -> AppError {
    let code = error
        .status()
        .map(|code| format!(" (code {code})"))
        .unwrap_or_default();
    if error.is_transient() {
        return AppError::retryable(
            "server_busy",
            format!(
                "{host} asked to try again later{code}, so the message was not sent. Wait a few minutes, then send it again."
            ),
        );
    }
    let too_large = error
        .status()
        .is_some_and(|status| status.to_string() == "552")
        || error.to_string().contains("5.3.4");
    match stage {
        _ if too_large => AppError::new(
            "message_too_large",
            format!(
                "{host} refused the message because it is too large or your mailbox is full{code}. Remove some attachments, or share them with a link instead."
            ),
        ),
        Stage::Sender => AppError::new(
            "sender_refused",
            format!(
                "{host} does not let this account send from this address{code}. Check the address in the account's settings."
            ),
        ),
        Stage::Recipient(address) => AppError::new(
            "recipient_refused",
            format!(
                "{host} refused the address {address}{code}, so the message was not sent to anyone. Correct or remove it, then send again."
            ),
        ),
        Stage::Message => AppError::new(
            "message_refused",
            format!(
                "{host} refused the message{code}, so it was not sent. It may have been taken for spam, or you may have reached a sending limit. Check your provider's website for a notice."
            ),
        ),
    }
}

/// Lets lettre use a stream that is already encrypted.
#[derive(Debug)]
struct Encrypted(MailStream);

impl AsyncRead for Encrypted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buffer)
    }
}

impl AsyncWrite for Encrypted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

impl AsyncTokioStream for Encrypted {
    fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.0.get_ref().0.peer_addr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Consequence;
    use crate::compose::tests::{address, draft, input};
    use crate::testing::{Script, Step, TestCert, bearer, endpoint, password, serve, step};
    use crate::{compose, test_connection_with};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use sortwren_core::model::DraftKind;

    const GREETING: &str = "220 mail.example.com ESMTP\r\n";
    const HELLO: &str = "250-mail.example.com\r\n250-8BITMIME\r\n250 AUTH PLAIN LOGIN XOAUTH2\r\n";
    const OK: &str = "250 2.0.0 OK\r\n";

    /// SMTP has no tags, so every step matches the whole line.
    fn say(expect: &str, reply: &str) -> Step {
        step(&format!("~{expect}"), reply)
    }

    fn sign_in_steps() -> Vec<Step> {
        vec![
            say("EHLO [127.0.0.1]", HELLO),
            say("AUTH PLAIN ", "235 2.7.0 Accepted\r\n"),
        ]
    }

    async fn deliver(
        tls: TlsMode,
        credential: Credential,
        steps: Vec<Step>,
        draft: &Draft,
    ) -> (Result<(), AppError>, Vec<String>) {
        let cert = TestCert::trusted("localhost");
        let script: Script = serve(&cert, tls, GREETING, steps).await;
        let message = compose(&input(DraftKind::New)).unwrap();
        let result = send_with(
            &endpoint(script.port, tls),
            &credential,
            draft,
            &message,
            &cert.trust(),
        )
        .await;
        (result, script.finish().await)
    }

    #[tokio::test]
    async fn sends_to_everyone_once_and_keeps_bcc_out_of_the_message() {
        let mut draft = draft(DraftKind::New);
        draft.cc = vec![address("", "ZOE@studio.example")];
        draft.bcc = vec![address("", "hidden@example.com")];
        let mut steps = sign_in_steps();
        steps.extend([
            say("MAIL FROM:<ada@example.com>", OK),
            say("RCPT TO:<zoe@studio.example>", OK),
            say("RCPT TO:<hidden@example.com>", OK),
            say("DATA", "354 Go ahead\r\n"),
            step("<data>", OK),
            say("QUIT", "221 Bye\r\n"),
        ]);
        let (result, said) = deliver(TlsMode::Implicit, password(), steps, &draft).await;
        result.unwrap();
        let data = said.iter().find(|line| line.contains("Subject:")).unwrap();
        assert!(!data.contains("hidden"));
        let sign_in = said[1].trim_start_matches("AUTH PLAIN ");
        assert_eq!(
            STANDARD.decode(sign_in).unwrap(),
            b"\0ada@example.com\0correct horse"
        );
    }

    #[tokio::test]
    async fn starttls_and_xoauth2_work_together() {
        let steps = vec![
            say("EHLO", "250-mail.example.com\r\n250 STARTTLS\r\n"),
            say("STARTTLS", "220 Go\r\n").then_tls(),
            say("EHLO", HELLO),
            say("AUTH XOAUTH2 ", "235 OK\r\n"),
            say("MAIL", OK),
            say("RCPT", OK),
            say("DATA", "354 Go\r\n"),
            step("<data>", OK),
            say("QUIT", "221 Bye\r\n"),
        ];
        let (result, said) =
            deliver(TlsMode::Starttls, bearer(), steps, &draft(DraftKind::New)).await;
        result.unwrap();
        assert_eq!(
            STANDARD
                .decode(said[3].trim_start_matches("AUTH XOAUTH2 "))
                .unwrap(),
            b"user=ada@example.com\x01auth=Bearer synthetic-token\x01\x01"
        );
    }

    #[tokio::test]
    async fn no_encryption_means_no_password() {
        for steps in [
            vec![say("EHLO", HELLO)],
            vec![
                say("EHLO", "250-mail.example.com\r\n250 STARTTLS\r\n"),
                say("STARTTLS", "454 Not now\r\n"),
                say("QUIT", "221 Bye\r\n"),
            ],
        ] {
            let mut steps = steps;
            let last = steps.pop().unwrap().then_close();
            steps.push(last);
            let (result, said) =
                deliver(TlsMode::Starttls, password(), steps, &draft(DraftKind::New)).await;
            assert_eq!(result.unwrap_err().code, "encryption_unavailable");
            assert!(said.iter().all(|line| !line.starts_with("AUTH")));
        }
    }

    #[tokio::test]
    async fn starttls_refuses_a_certificate_nobody_vouches_for() {
        let cert = TestCert::self_signed("localhost");
        for (tls, accepted) in [(TlsMode::Starttls, false), (TlsMode::Loopback, true)] {
            let mut steps = vec![
                say("EHLO", "250-mail.example.com\r\n250 STARTTLS\r\n"),
                say("STARTTLS", "220 Go\r\n").then_tls(),
            ];
            if accepted {
                steps.extend(sign_in_steps());
                steps.push(say("QUIT", "221 Bye\r\n"));
            }
            let script = serve(&cert, tls, GREETING, steps).await;
            let result = check(&endpoint(script.port, tls), &password(), &Trust::default()).await;
            if accepted {
                result.unwrap();
            } else {
                assert_eq!(result.unwrap_err().code, "certificate_refused");
            }
            script.finish().await;
        }
        let mut remote = endpoint(1025, TlsMode::Loopback);
        remote.smtp.host = "mail.example.com".into();
        let refused = check(&remote, &password(), &Trust::default()).await;
        assert_eq!(refused.unwrap_err().code, "loopback_only");
    }

    #[tokio::test]
    async fn xoauth2_answers_the_failure_challenge_with_an_empty_line() {
        let challenge = STANDARD.encode(r#"{"status":"401"}"#);
        let steps = vec![
            say("EHLO", HELLO),
            say("AUTH XOAUTH2 ", &format!("334 {challenge}\r\n")),
            say(
                "",
                "535 5.7.139 Authentication unsuccessful, SmtpClientAuthentication is disabled for the Mailbox. synthetic-token\r\n",
            ),
        ];
        let (result, said) =
            deliver(TlsMode::Implicit, bearer(), steps, &draft(DraftKind::New)).await;
        let error = result.unwrap_err();
        assert_eq!(error.code, "smtp_disabled");
        assert!(!error.message.contains("synthetic-token"));
        assert_eq!(said[2], "");
    }

    #[tokio::test]
    async fn sign_in_problems_are_told_apart() {
        for (reply, code, retryable) in [
            ("535 5.7.8 Bad credentials\r\n", "sign_in_failed", false),
            ("454 4.7.0 Too many tries\r\n", "server_busy", true),
        ] {
            let steps = vec![say("EHLO", HELLO), say("AUTH", reply)];
            let (result, _) =
                deliver(TlsMode::Implicit, password(), steps, &draft(DraftKind::New)).await;
            let error = result.unwrap_err();
            assert_eq!((error.code.as_str(), error.retryable), (code, retryable));
        }
        let steps = vec![say("EHLO", "250-mail.example.com\r\n250 AUTH XOAUTH2\r\n")];
        let (result, said) =
            deliver(TlsMode::Implicit, password(), steps, &draft(DraftKind::New)).await;
        assert_eq!(result.unwrap_err().code, "sign_in_unsupported");
        assert_eq!(said.len(), 1);
    }

    #[tokio::test]
    async fn refusals_name_what_was_refused() {
        let refusal = |stage: usize, reply: &str| {
            let mut steps = sign_in_steps();
            let expected = ["MAIL", "RCPT", "DATA", "<data>"];
            for (index, expect) in expected.iter().enumerate().take(stage + 1) {
                let reply = match index {
                    _ if index == stage => reply,
                    2 => "354 Go\r\n",
                    _ => OK,
                };
                steps.push(if *expect == "<data>" {
                    step(expect, reply)
                } else {
                    say(expect, reply)
                });
            }
            if stage == 1 {
                steps.push(say("QUIT", "221 Bye\r\n"));
            }
            steps
        };
        for (stage, reply, code, retryable) in [
            (0, "553 Not yours\r\n", "sender_refused", false),
            (1, "550 5.1.1 private text\r\n", "recipient_refused", false),
            (1, "450 Later\r\n", "server_busy", true),
            (2, "554 No\r\n", "message_refused", false),
            (3, "552 5.3.4 Too big\r\n", "message_too_large", false),
            (3, "554 Spam\r\n", "message_refused", false),
        ] {
            let (result, _) = deliver(
                TlsMode::Implicit,
                password(),
                refusal(stage, reply),
                &draft(DraftKind::New),
            )
            .await;
            let error = result.unwrap_err();
            assert_eq!(
                (error.code.as_str(), error.retryable),
                (code, retryable),
                "{reply}"
            );
            assert!(!error.message.contains("private text"));
            if code == "recipient_refused" {
                assert!(error.message.contains("zoe@studio.example"));
            }
        }
    }

    #[tokio::test]
    async fn a_connection_lost_before_or_after_the_message_is_not_the_same() {
        let mut before = sign_in_steps();
        before.push(say("MAIL", "").then_close());
        let (result, _) = deliver(
            TlsMode::Implicit,
            password(),
            before,
            &draft(DraftKind::New),
        )
        .await;
        let error = result.unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.retryable),
            ("connection_lost", true)
        );
        // On the safe side: the user decides whether it is sent again.
        assert!(!Consequence::of(&error).never_left());

        let mut after = sign_in_steps();
        after.extend([
            say("MAIL", OK),
            say("RCPT", OK),
            say("DATA", "354 Go\r\n"),
            step("<data>", "").then_close(),
        ]);
        let (result, _) =
            deliver(TlsMode::Implicit, password(), after, &draft(DraftKind::New)).await;
        let error = result.unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.retryable),
            ("delivery_uncertain", false)
        );
        assert_eq!(Consequence::of(&error), Consequence::NoAnswer);
    }

    #[tokio::test]
    async fn drafts_without_valid_recipients_never_connect() {
        // Port 1 would fail with another code if a connection were tried.
        let endpoint = endpoint(1, TlsMode::Implicit);
        let message = compose(&input(DraftKind::New)).unwrap();
        let mut draft = draft(DraftKind::New);
        draft.to.clear();
        let none = send(&endpoint, &password(), &draft, &message).await;
        assert_eq!(none.unwrap_err().code, "no_recipients");
        draft.bcc = vec![address("", "x@example.com>\r\nDATA")];
        let bad = send(&endpoint, &password(), &draft, &message).await;
        assert_eq!(bad.unwrap_err().code, "bad_address");
    }

    #[tokio::test]
    async fn accented_addresses_need_a_server_that_allows_them() {
        let mut draft = draft(DraftKind::New);
        draft.to = vec![address("", "zoë@studio.example")];
        let (result, _) = deliver(TlsMode::Implicit, password(), sign_in_steps(), &draft).await;
        assert_eq!(result.unwrap_err().code, "address_unsupported");
    }

    #[tokio::test]
    async fn the_connection_test_reports_each_side_on_its_own() {
        let cert = TestCert::trusted("localhost");
        let mut steps = sign_in_steps();
        steps.push(say("QUIT", "221 Bye\r\n"));
        let smtp = serve(&cert, TlsMode::Implicit, GREETING, steps).await;
        let imap = serve(&cert, TlsMode::Implicit, "* BYE full\r\n", vec![]).await;
        let mut endpoint = endpoint(smtp.port, TlsMode::Implicit);
        endpoint.imap.port = imap.port;
        let report = test_connection_with(&endpoint, &password(), &cert.trust()).await;
        assert!(report.smtp.ok, "{}", report.smtp.message);
        assert!(!report.imap.ok);
        assert!(report.imap.message.contains("try again"));
    }
}
