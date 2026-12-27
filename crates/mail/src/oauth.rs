//! Sign-in with Google and Microsoft in the system browser, using the
//! authorisation code flow with PKCE and a listener on this computer.

use std::net::Ipv6Addr;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sortwren_core::model::{AppError, Millis, OauthProvider, Secret};
use subtle::ConstantTimeEq;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep_until, timeout};
use url::Url;

use crate::parse::now_ms;

const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const PAGE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REQUEST_BYTES: usize = 16 * 1024;
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

/// The app's registration with a provider. A desktop app cannot keep a secret,
/// so Google's "client secret" is optional and Microsoft's must not be sent.
#[derive(Debug, Clone)]
pub struct OauthClient {
    pub client_id: String,
    /// Used for Google only.
    pub client_secret: Option<Secret>,
}

#[derive(Debug, Clone)]
pub struct OauthTokens {
    pub access: Secret,
    /// Always store this one: Microsoft replaces it on every refresh. When a
    /// provider sends none, this is the token that was passed in.
    pub refresh: Secret,
    pub expires_at: Millis,
    /// The address that signed in, as a suggestion to show the user. `None`
    /// means it could not be determined, and the user must type it: always
    /// after a refresh, for personal Microsoft accounts, and for Google when
    /// the Gmail API is not enabled in the client's Cloud project.
    pub email: Option<String>,
}

/// A sign-in that is waiting for the browser. Dropping it, or the future from
/// `finish`, cancels it and closes the port.
pub struct OauthFlow {
    /// Open this in the system browser.
    pub authorize_url: String,
    service: Service,
    client: OauthClient,
    listener: TcpListener,
    listener_v6: Option<TcpListener>,
    redirect_uri: String,
    state: String,
    verifier: Secret,
    deadline: Instant,
    cancel: Arc<Notify>,
}

/// Cancels a sign-in from elsewhere, for example from a Cancel button.
#[derive(Clone)]
pub struct OauthCancel(Arc<Notify>);

impl OauthCancel {
    /// `finish` then fails with the code `sign_in_cancelled`, even if it has
    /// not been called yet.
    pub fn cancel(&self) {
        self.0.notify_one();
    }
}

#[derive(Clone)]
struct Service {
    provider: OauthProvider,
    authorize: String,
    token: String,
    profile: Option<String>,
}

impl Service {
    fn of(provider: OauthProvider) -> Self {
        match provider {
            OauthProvider::Google => Self {
                provider,
                authorize: "https://accounts.google.com/o/oauth2/v2/auth".into(),
                token: "https://oauth2.googleapis.com/token".into(),
                // Covered by the mail scope, so no further scope is needed.
                profile: Some("https://gmail.googleapis.com/gmail/v1/users/me/profile".into()),
            },
            OauthProvider::Microsoft => Self {
                provider,
                authorize: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize".into(),
                token: "https://login.microsoftonline.com/common/oauth2/v2.0/token".into(),
                profile: None,
            },
        }
    }

    fn name(&self) -> &'static str {
        match self.provider {
            OauthProvider::Google => "Google",
            OauthProvider::Microsoft => "Microsoft",
        }
    }

    fn scopes(&self) -> &'static [&'static str] {
        match self.provider {
            OauthProvider::Google => &["https://mail.google.com/"],
            OauthProvider::Microsoft => &[
                "https://outlook.office.com/IMAP.AccessAsUser.All",
                "https://outlook.office.com/SMTP.Send",
                "offline_access",
            ],
        }
    }

    /// Microsoft ignores the port only for `localhost`; Google wants the
    /// address itself.
    fn redirect_host(&self) -> &'static str {
        match self.provider {
            OauthProvider::Google => "127.0.0.1",
            OauthProvider::Microsoft => "localhost",
        }
    }
}

/// Starts listening on this computer and builds the address to open.
pub async fn begin(provider: OauthProvider, client: &OauthClient) -> Result<OauthFlow, AppError> {
    begin_with(Service::of(provider), client, SIGN_IN_TIMEOUT).await
}

async fn begin_with(
    service: Service,
    client: &OauthClient,
    wait: Duration,
) -> Result<OauthFlow, AppError> {
    if client.client_id.trim().is_empty() {
        return Err(client_problem(&service));
    }
    let no_port = |_| {
        AppError::retryable(
            "sign_in_port",
            "Could not open a port on this computer for the sign-in. Check that security software is not blocking Sortwren, then try again.",
        )
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(no_port)?;
    let port = listener.local_addr().map_err(no_port)?.port();
    // Browsers may try ::1 first for "localhost". Without IPv6 they fall back.
    let listener_v6 = if service.redirect_host() == "localhost" {
        TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await.ok()
    } else {
        None
    };
    let redirect_uri = format!("http://{}:{port}", service.redirect_host());
    let state = random_text()?;
    let verifier = random_text()?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = Url::parse(&service.authorize).map_err(|_| client_problem(&service))?;
    url.query_pairs_mut()
        .append_pair("client_id", client.client_id.trim())
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", &service.scopes().join(" "))
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("prompt", "select_account");
    Ok(OauthFlow {
        authorize_url: url.into(),
        service,
        client: client.clone(),
        listener,
        listener_v6,
        redirect_uri,
        state,
        verifier: Secret(verifier),
        deadline: Instant::now() + wait,
        cancel: Arc::new(Notify::new()),
    })
}

fn random_text() -> Result<String, AppError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| crate::compose::no_randomness())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl OauthFlow {
    pub fn cancel_handle(&self) -> OauthCancel {
        OauthCancel(self.cancel.clone())
    }

    /// Waits for the user to finish in the browser, then trades the result
    /// for tokens. Gives up five minutes after `begin`.
    pub async fn finish(self) -> Result<OauthTokens, AppError> {
        let cancel = self.cancel.clone();
        tokio::select! {
            biased;
            () = cancel.notified() => Err(AppError::new(
                "sign_in_cancelled",
                "Sign-in was cancelled. Nothing was changed.",
            )),
            result = self.complete() => result,
        }
    }

    async fn complete(self) -> Result<OauthTokens, AppError> {
        let code = self.wait_for_code().await?;
        // Close the port before talking to the provider.
        let Self {
            service,
            client,
            redirect_uri,
            verifier,
            ..
        } = self;
        let http = http_client()?;
        let answer = request_token(
            &http,
            &service,
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code.0),
                ("redirect_uri", &redirect_uri),
                ("code_verifier", &verifier.0),
            ],
        )
        .await?;
        check_scopes(&service, answer.scope.as_deref())?;
        let refresh = answer.refresh_token.clone().ok_or_else(|| {
            AppError::new(
                "sign_in_incomplete",
                format!("{} did not allow Sortwren to stay signed in. Sign in again and accept every permission it asks for.", service.name()),
            )
        })?;
        let email = find_email(&http, &service, &answer).await;
        Ok(OauthTokens {
            expires_at: expiry(now_ms(), answer.expires_in),
            access: answer.access_token,
            refresh,
            email,
        })
    }

    async fn wait_for_code(&self) -> Result<Secret, AppError> {
        // Browsers open spare connections that stay silent, so each one is
        // served on its own.
        let mut visits = JoinSet::new();
        loop {
            tokio::select! {
                () = sleep_until(self.deadline) => {
                    return Err(AppError::retryable(
                        "sign_in_timeout",
                        "Sign-in was not finished within five minutes, so it was stopped. Start it again when you are ready.",
                    ));
                }
                Ok((stream, _)) = self.listener.accept() => {
                    visits.spawn(read_visit(stream));
                }
                Ok((stream, _)) = accept(self.listener_v6.as_ref()) => {
                    visits.spawn(read_visit(stream));
                }
                Some(Ok(Some((stream, target)))) = visits.join_next() => {
                    if let Some(result) = self.answer_visit(stream, &target).await {
                        return result;
                    }
                }
            }
        }
    }

    /// Returns nothing if the visit was not the end of this sign-in, so other
    /// pages cannot stop it by calling the port.
    async fn answer_visit(
        &self,
        stream: TcpStream,
        target: &str,
    ) -> Option<Result<Secret, AppError>> {
        let query: Vec<(String, String)> = Url::parse("http://localhost")
            .and_then(|base| base.join(target))
            .map(|url| url.query_pairs().into_owned().collect())
            .unwrap_or_default();
        let value = |name: &str| {
            query
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        let genuine = value("state")
            .is_some_and(|state| bool::from(state.as_bytes().ct_eq(self.state.as_bytes())));
        let outcome = if !genuine {
            None
        } else if let Some(error) = value("error") {
            let detail = value("error_description").unwrap_or_default();
            Some(Err(sign_in_error(&self.service, error, detail)))
        } else {
            value("code")
                .filter(|code| !code.is_empty())
                .map(|code| Ok(Secret(code.to_owned())))
        };
        let (status, text) = match &outcome {
            Some(Ok(_)) => (
                "200 OK",
                "Sign-in received. You can close this window and go back to Sortwren.",
            ),
            Some(Err(_)) => (
                "200 OK",
                "Sign-in was not completed. You can close this window. Sortwren explains what to do next.",
            ),
            None => (
                "404 Not Found",
                "There is nothing here. You can close this window.",
            ),
        };
        write_page(stream, status, text).await;
        outcome
    }
}

async fn accept(
    listener: Option<&TcpListener>,
) -> std::io::Result<(TcpStream, std::net::SocketAddr)> {
    match listener {
        Some(listener) => listener.accept().await,
        None => std::future::pending().await,
    }
}

/// Reads a request and returns its target, or nothing if it is not a GET.
async fn read_visit(mut stream: TcpStream) -> Option<(TcpStream, String)> {
    let mut request = Vec::new();
    let read = async {
        let mut buffer = [0; 2048];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            let count = stream.read(&mut buffer).await.ok()?;
            if count == 0 || request.len() + count > MAX_REQUEST_BYTES {
                return None;
            }
            request.extend_from_slice(&buffer[..count]);
        }
        Some(())
    };
    timeout(PAGE_TIMEOUT, read).await.ok()??;
    let line = request.split(|byte| *byte == b'\r').next()?;
    let mut words = std::str::from_utf8(line).ok()?.split(' ');
    match (words.next(), words.next()) {
        (Some("GET"), Some(target)) if target.starts_with('/') => {
            let target = target.to_owned();
            Some((stream, target))
        }
        _ => None,
    }
}

/// Failing to show the page changes nothing about the sign-in, so errors here
/// are dropped.
async fn write_page(mut stream: TcpStream, status: &str, text: &str) {
    let body = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Sortwren</title><body style=\"font:16px system-ui;margin:4rem auto;max-width:32rem;padding:0 1rem\"><p>{text}</p></body></html>"
    );
    let page = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let write = async {
        stream.write_all(page.as_bytes()).await?;
        stream.shutdown().await
    };
    let _ = timeout(PAGE_TIMEOUT, write).await;
}

/// Gets a new access token. The code `sign_in_expired` means the user must
/// sign in again; retryable errors leave the old tokens usable.
pub async fn refresh(
    provider: OauthProvider,
    client: &OauthClient,
    refresh_token: &Secret,
    now: Millis,
) -> Result<OauthTokens, AppError> {
    refresh_with(&Service::of(provider), client, refresh_token, now).await
}

async fn refresh_with(
    service: &Service,
    client: &OauthClient,
    refresh_token: &Secret,
    now: Millis,
) -> Result<OauthTokens, AppError> {
    let scope = service.scopes().join(" ");
    let mut fields = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token.0.as_str()),
    ];
    if service.provider == OauthProvider::Microsoft {
        fields.push(("scope", &scope));
    }
    let answer = request_token(&http_client()?, service, client, &fields).await?;
    Ok(OauthTokens {
        expires_at: expiry(now, answer.expires_in),
        access: answer.access_token,
        refresh: answer
            .refresh_token
            .unwrap_or_else(|| refresh_token.clone()),
        email: None,
    })
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: Secret,
    refresh_token: Option<Secret>,
    expires_in: Option<i64>,
    scope: Option<String>,
    id_token: Option<Secret>,
}

#[derive(Deserialize)]
struct TokenRefusal {
    error: String,
    #[serde(default)]
    error_description: String,
}

fn http_client() -> Result<reqwest::Client, AppError> {
    reqwest::Client::builder()
        // A redirect could carry the code or token to another server.
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|_| {
            AppError::new(
                "tls_unavailable",
                "Could not set up a secure connection on this computer. Restart Sortwren and try again.",
            )
        })
}

async fn request_token(
    http: &reqwest::Client,
    service: &Service,
    client: &OauthClient,
    fields: &[(&str, &str)],
) -> Result<TokenAnswer, AppError> {
    let mut fields = fields.to_vec();
    fields.push(("client_id", client.client_id.trim()));
    if let (OauthProvider::Google, Some(secret)) = (service.provider, &client.client_secret)
        && !secret.0.trim().is_empty()
    {
        fields.push(("client_secret", secret.0.trim()));
    }
    let unreachable = || {
        AppError::retryable(
            "sign_in_unreachable",
            format!(
                "Could not reach {} to sign in. Check your internet connection and try again.",
                service.name()
            ),
        )
    };
    let response = http
        .post(&service.token)
        .form(&fields)
        .send()
        .await
        .map_err(|_| unreachable())?;
    let status = response.status();
    let body = read_limited(response).await.ok_or_else(unreachable)?;
    if status.is_success() {
        return serde_json::from_slice(&body).map_err(|_| unexpected(service));
    }
    match serde_json::from_slice::<TokenRefusal>(&body) {
        Ok(refusal) if !status.is_server_error() => Err(sign_in_error(
            service,
            &refusal.error,
            &refusal.error_description,
        )),
        _ if status.is_server_error() || status.as_u16() == 429 => Err(unreachable()),
        _ => Err(unexpected(service)),
    }
}

fn unexpected(service: &Service) -> AppError {
    AppError::retryable(
        "sign_in_failed",
        format!(
            "{} gave an answer Sortwren could not read. Try signing in again in a few minutes.",
            service.name()
        ),
    )
}

async fn read_limited(mut response: reqwest::Response) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

/// Tokens usually last an hour. An absent or absurd lifetime is replaced, so
/// that a token is never kept for good.
fn expiry(now: Millis, seconds: Option<i64>) -> Millis {
    now + seconds.unwrap_or(3600).clamp(0, 86_400) * 1000
}

/// Google lets people untick permissions, which would only show up later as
/// failing sync.
fn check_scopes(service: &Service, granted: Option<&str>) -> Result<(), AppError> {
    let Some(granted) = granted.map(str::to_ascii_lowercase) else {
        return Ok(());
    };
    let missing = service
        .scopes()
        .iter()
        .filter(|scope| **scope != "offline_access")
        .any(|scope| {
            let scope = scope.to_ascii_lowercase();
            !granted.split_whitespace().any(|granted| granted == scope)
        });
    if missing {
        return Err(AppError::new(
            "permission_missing",
            format!(
                "{} signed you in but did not give Sortwren permission to read and send mail. Sign in again and accept every permission it asks for.",
                service.name()
            ),
        ));
    }
    Ok(())
}

fn client_problem(service: &Service) -> AppError {
    AppError::new(
        "oauth_client",
        format!(
            "{} does not recognise the app registration Sortwren is using. Check the client ID in the account settings.",
            service.name()
        ),
    )
}

/// Turns a provider's error code into advice. The description is searched for
/// Microsoft's error numbers and never shown.
fn sign_in_error(service: &Service, error: &str, description: &str) -> AppError {
    let name = service.name();
    let says = |codes: &[&str]| codes.iter().any(|code| description.contains(code));
    // 65001: no consent yet. 90094 and 90095: an administrator must consent.
    if says(&["AADSTS65001", "AADSTS90094", "AADSTS90095"])
        || matches!(error, "consent_required" | "admin_policy_enforced")
    {
        return AppError::new(
            "admin_approval_needed",
            format!(
                "Your organisation requires an administrator to approve Sortwren first. Ask your {name} administrator to allow the app, then sign in again."
            ),
        );
    }
    match error {
        "access_denied" => AppError::new(
            "sign_in_declined",
            format!(
                "{name} reported that access was declined. To connect this account, sign in again and accept the permissions."
            ),
        ),
        "invalid_grant" | "interaction_required" | "login_required" => AppError::new(
            "sign_in_expired",
            format!(
                "Your {name} sign-in is no longer valid, for example because the password changed. Sign in again to keep syncing."
            ),
        ),
        "invalid_client" | "unauthorized_client" | "redirect_uri_mismatch" | "invalid_request" => {
            client_problem(service)
        }
        "temporarily_unavailable" | "server_error" => AppError::retryable(
            "sign_in_unreachable",
            format!("{name} cannot handle sign-ins at the moment. Try again in a few minutes."),
        ),
        _ => AppError::new(
            "sign_in_failed",
            format!(
                "{name} could not complete the sign-in. Try again, and check that you can sign in on its website."
            ),
        ),
    }
}

async fn find_email(
    http: &reqwest::Client,
    service: &Service,
    answer: &TokenAnswer,
) -> Option<String> {
    if let Some(email) = answer.id_token.as_ref().and_then(email_in_token) {
        return Some(email);
    }
    let Some(profile) = &service.profile else {
        // Work accounts get a readable access token that names the user.
        // Personal accounts get an opaque one.
        return email_in_token(&answer.access_token);
    };
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Profile {
        email_address: String,
    }
    let response = http
        .get(profile)
        .bearer_auth(&answer.access_token.0)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = read_limited(response).await?;
    let profile: Profile = serde_json::from_slice(&body).ok()?;
    plausible_email(&profile.email_address)
}

/// Reads the address out of a token without checking its signature. It came
/// straight from the provider over TLS and is only a suggestion.
fn email_in_token(token: &Secret) -> Option<String> {
    #[derive(Deserialize)]
    struct Claims {
        email: Option<String>,
        preferred_username: Option<String>,
        upn: Option<String>,
        unique_name: Option<String>,
    }
    let payload = token.0.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let claims: Claims = serde_json::from_slice(&bytes).ok()?;
    [
        claims.email,
        claims.preferred_username,
        claims.upn,
        claims.unique_name,
    ]
    .into_iter()
    .flatten()
    .find_map(|email| plausible_email(&email))
}

fn plausible_email(email: &str) -> Option<String> {
    crate::compose::clean_address(&sortwren_core::model::Address {
        name: None,
        email: email.to_owned(),
    })
    .ok()
    .map(|address| address.email)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Consequence;
    use std::collections::HashMap;
    use tokio::task::JoinHandle;

    /// Plays the provider: answers each request and records what was sent.
    async fn provider(
        kind: OauthProvider,
        replies: Vec<(&'static str, String)>,
    ) -> (Service, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let requests = tokio::spawn(async move {
            let mut requests = Vec::new();
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = String::new();
                let mut buffer = [0; 4096];
                loop {
                    let count = stream.read(&mut buffer).await.unwrap();
                    request.push_str(&String::from_utf8_lossy(&buffer[..count]));
                    let Some((head, sent)) = request.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length = head
                        .lines()
                        .filter_map(|line| line.split_once(": "))
                        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                        .map_or(0, |(_, length)| length.parse::<usize>().unwrap());
                    if sent.len() >= length {
                        break;
                    }
                }
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(reply.as_bytes()).await.unwrap();
                requests.push(request);
            }
            requests
        });
        let service = Service {
            token: format!("{base}/token"),
            profile: (kind == OauthProvider::Google).then(|| format!("{base}/profile")),
            ..Service::of(kind)
        };
        (service, requests)
    }

    fn client() -> OauthClient {
        OauthClient {
            client_id: "synthetic-client".into(),
            client_secret: Some(Secret("not-so-secret".into())),
        }
    }

    fn parameters(url: &str) -> HashMap<String, String> {
        Url::parse(url)
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect()
    }

    fn form(request: &str) -> HashMap<String, String> {
        let body = request.split_once("\r\n\r\n").unwrap().1;
        url::form_urlencoded::parse(body.as_bytes())
            .into_owned()
            .collect()
    }

    /// Does what the browser does after sign-in, and returns the page.
    async fn visit(redirect_uri: &str, query: &str) -> String {
        let address = redirect_uri
            .trim_start_matches("http://")
            .replace("localhost", "127.0.0.1");
        let mut stream = TcpStream::connect(address).await.unwrap();
        let request = format!("GET /?{query} HTTP/1.1\r\nHost: x\r\n\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut page = String::new();
        stream.read_to_string(&mut page).await.unwrap();
        page
    }

    fn jwt(claims: &str) -> String {
        format!("e30.{}.sig", URL_SAFE_NO_PAD.encode(claims))
    }

    #[tokio::test]
    async fn authorize_urls_follow_each_providers_rules() {
        let google = begin(OauthProvider::Google, &client()).await.unwrap();
        assert!(
            google
                .authorize_url
                .starts_with("https://accounts.google.com/o/oauth2/v2/auth?")
        );
        let query = parameters(&google.authorize_url);
        assert_eq!(query["scope"], "https://mail.google.com/");
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(
            query["code_challenge"],
            URL_SAFE_NO_PAD.encode(Sha256::digest(google.verifier.0.as_bytes()))
        );
        let port = google.listener.local_addr().unwrap().port();
        assert_eq!(query["redirect_uri"], format!("http://127.0.0.1:{port}"));
        assert!(!google.authorize_url.contains("not-so-secret"));
        assert!(!google.authorize_url.contains(&google.verifier.0));

        let microsoft = begin(OauthProvider::Microsoft, &client()).await.unwrap();
        assert!(
            microsoft
                .authorize_url
                .starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?")
        );
        let query = parameters(&microsoft.authorize_url);
        assert_eq!(
            query["scope"],
            "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access"
        );
        assert!(query["redirect_uri"].starts_with("http://localhost:"));
        assert!(query["state"].len() >= 43);
        assert_ne!(query["state"], google.state);
    }

    #[tokio::test]
    async fn google_sign_in_from_browser_to_tokens() {
        let (service, requests) = provider(
            OauthProvider::Google,
            vec![
                (
                    "200 OK",
                    r#"{"access_token":"at","refresh_token":"rt","expires_in":3599,"scope":"https://mail.google.com/"}"#.into(),
                ),
                ("200 OK", r#"{"emailAddress":"ada@example.com"}"#.into()),
            ],
        )
        .await;
        let flow = begin_with(service, &client(), SIGN_IN_TIMEOUT)
            .await
            .unwrap();
        let query = parameters(&flow.authorize_url);
        let verifier = flow.verifier.0.clone();
        let before = now_ms();
        let finish = tokio::spawn(flow.finish());

        // A silent spare connection and a wrong state must not disturb it.
        let redirect = query["redirect_uri"].clone();
        let _spare = TcpStream::connect(redirect.trim_start_matches("http://"))
            .await
            .unwrap();
        let wrong = visit(&redirect, "state=guess&code=evil").await;
        assert!(wrong.starts_with("HTTP/1.1 404"));
        let page = visit(&redirect, &format!("state={}&code=c%2F1", query["state"])).await;
        assert!(page.contains("You can close this window"));
        assert!(!page.contains("c/1"));

        let tokens = finish.await.unwrap().unwrap();
        assert_eq!(tokens.access.0, "at");
        assert_eq!(tokens.refresh.0, "rt");
        assert_eq!(tokens.email.as_deref(), Some("ada@example.com"));
        assert!((before + 3_599_000..before + 3_650_000).contains(&tokens.expires_at));

        let requests = requests.await.unwrap();
        let sent = form(&requests[0]);
        assert_eq!(sent["grant_type"], "authorization_code");
        assert_eq!(sent["code"], "c/1");
        assert_eq!(sent["code_verifier"], verifier);
        assert_eq!(sent["redirect_uri"], redirect);
        assert_eq!(sent["client_secret"], "not-so-secret");
        assert!(
            requests[1]
                .to_lowercase()
                .contains("authorization: bearer at")
        );
    }

    #[tokio::test]
    async fn microsoft_sends_no_secret_and_may_not_know_the_address() {
        let scope =
            "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send";
        let work = jwt(r#"{"upn":"sam@studio.example"}"#);
        for (access, expected) in [
            ("opaque-token", None),
            (work.as_str(), Some("sam@studio.example")),
        ] {
            let answer = format!(
                r#"{{"access_token":"{access}","refresh_token":"rt","expires_in":3600,"scope":"{scope}"}}"#
            );
            let (service, requests) =
                provider(OauthProvider::Microsoft, vec![("200 OK", answer)]).await;
            let flow = begin_with(service, &client(), SIGN_IN_TIMEOUT)
                .await
                .unwrap();
            let query = parameters(&flow.authorize_url);
            let finish = tokio::spawn(flow.finish());
            visit(
                &query["redirect_uri"],
                &format!("code=x&state={}", query["state"]),
            )
            .await;
            let tokens = finish.await.unwrap().unwrap();
            assert_eq!(tokens.email.as_deref(), expected);
            assert!(!form(&requests.await.unwrap()[0]).contains_key("client_secret"));
        }
    }

    async fn end_with(query: &str) -> AppError {
        let flow = begin(OauthProvider::Microsoft, &client()).await.unwrap();
        let sent = parameters(&flow.authorize_url);
        let finish = tokio::spawn(flow.finish());
        let query = format!("state={}&{query}", sent["state"]);
        visit(&sent["redirect_uri"], &query).await;
        finish.await.unwrap().unwrap_err()
    }

    #[tokio::test]
    async fn refusals_in_the_browser_are_explained() {
        let declined = end_with("error=access_denied").await;
        assert_eq!(declined.code, "sign_in_declined");
        let blocked =
            end_with("error=access_denied&error_description=AADSTS90094%3A+private+detail").await;
        assert_eq!(blocked.code, "admin_approval_needed");
        assert!(blocked.message.contains("administrator"));
        assert!(!blocked.message.contains("private detail"));
    }

    #[tokio::test]
    async fn an_unticked_permission_is_noticed() {
        let (service, _requests) = provider(
            OauthProvider::Google,
            vec![(
                "200 OK",
                r#"{"access_token":"at","refresh_token":"rt","scope":"openid"}"#.into(),
            )],
        )
        .await;
        let flow = begin_with(service, &client(), SIGN_IN_TIMEOUT)
            .await
            .unwrap();
        let query = parameters(&flow.authorize_url);
        let finish = tokio::spawn(flow.finish());
        visit(
            &query["redirect_uri"],
            &format!("code=x&state={}", query["state"]),
        )
        .await;
        assert_eq!(
            finish.await.unwrap().unwrap_err().code,
            "permission_missing"
        );
    }

    #[tokio::test]
    async fn sign_in_can_be_cancelled_and_times_out() {
        let flow = begin(OauthProvider::Google, &client()).await.unwrap();
        let address = flow.listener.local_addr().unwrap();
        flow.cancel_handle().cancel();
        let cancelled = flow.finish().await.unwrap_err();
        assert_eq!(cancelled.code, "sign_in_cancelled");
        assert!(TcpStream::connect(address).await.is_err());

        let short = Duration::from_millis(50);
        let flow = begin_with(Service::of(OauthProvider::Google), &client(), short).await;
        let late = flow.unwrap().finish().await.unwrap_err();
        assert_eq!(late.code, "sign_in_timeout");
        assert_eq!(SIGN_IN_TIMEOUT, Duration::from_secs(300));
    }

    #[tokio::test]
    async fn a_missing_client_id_is_refused_before_anything_opens() {
        let mut client = client();
        client.client_id = "  ".into();
        let error = begin(OauthProvider::Google, &client).await.err().unwrap();
        assert_eq!(error.code, "oauth_client");
    }

    #[tokio::test]
    async fn refresh_keeps_or_replaces_the_refresh_token() {
        let (google, _requests) = provider(
            OauthProvider::Google,
            vec![(
                "200 OK",
                r#"{"access_token":"new","expires_in":3600}"#.into(),
            )],
        )
        .await;
        let old = Secret("old".into());
        let tokens = refresh_with(&google, &client(), &old, 1_000).await.unwrap();
        assert_eq!(tokens.access.0, "new");
        assert_eq!(tokens.refresh.0, "old");
        assert_eq!(tokens.expires_at, 3_601_000);

        let (microsoft, requests) = provider(
            OauthProvider::Microsoft,
            vec![(
                "200 OK",
                r#"{"access_token":"new","refresh_token":"rotated","expires_in":3600}"#.into(),
            )],
        )
        .await;
        let tokens = refresh_with(&microsoft, &client(), &old, 0).await.unwrap();
        assert_eq!(tokens.refresh.0, "rotated");
        let sent = form(&requests.await.unwrap()[0]);
        assert_eq!(sent["refresh_token"], "old");
        assert!(!sent.contains_key("client_secret"));
    }

    #[tokio::test]
    async fn refresh_failures_say_whether_to_sign_in_again() {
        for (status, body, code, retryable) in [
            (
                "400 Bad Request",
                r#"{"error":"invalid_grant","error_description":"secret detail"}"#,
                "sign_in_expired",
                false,
            ),
            (
                "401 Unauthorized",
                r#"{"error":"invalid_client"}"#,
                "oauth_client",
                false,
            ),
            ("503 Busy", "<html>", "sign_in_unreachable", true),
            ("200 OK", "not json", "sign_in_failed", true),
            ("302 Found", "", "sign_in_failed", true),
        ] {
            let (service, _requests) =
                provider(OauthProvider::Google, vec![(status, body.into())]).await;
            let error = refresh_with(&service, &client(), &Secret("old".into()), 0)
                .await
                .unwrap_err();
            assert_eq!(error.code, code, "{status}");
            assert_eq!(error.retryable, retryable, "{status}");
            assert!(!error.message.contains("secret detail"));
        }
        // Nobody is listening.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let service = Service {
            token: format!("http://{address}/token"),
            ..Service::of(OauthProvider::Google)
        };
        let error = refresh_with(&service, &client(), &Secret("old".into()), 0).await;
        let consequence = Consequence::of(&error.unwrap_err());
        assert!(consequence.is_offline() && consequence.never_left());
    }

    #[test]
    fn secrets_stay_out_of_debug_output() {
        let tokens = OauthTokens {
            access: Secret("at-value".into()),
            refresh: Secret("rt-value".into()),
            expires_at: 0,
            email: None,
        };
        let shown = format!("{tokens:?} {:?}", client());
        for secret in ["at-value", "rt-value", "not-so-secret"] {
            assert!(!shown.contains(secret));
        }
    }

    #[test]
    fn odd_lifetimes_are_bounded() {
        assert_eq!(expiry(0, None), 3_600_000);
        assert_eq!(expiry(0, Some(i64::MAX)), 86_400_000);
        assert_eq!(expiry(5, Some(-10)), 5);
    }
}
