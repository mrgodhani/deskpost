//! The two web requests a message can lead to: one-click unsubscribe and
//! remote images. The addresses come from strangers, so neither request may
//! reach this computer or the local network, and neither says who is asking.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{ACCEPT, CONTENT_LENGTH, CONTENT_TYPE, LOCATION};
use reqwest::{Client, ClientBuilder, Response, StatusCode, redirect};
use sortwren_core::model::AppError;
use tokio::time::timeout;
use url::{Host, Url};

const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const IMAGE_TIMEOUT: Duration = Duration::from_secs(10);
const UNSUBSCRIBE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: usize = 5;
/// Some servers refuse requests without a user agent. This one says nothing
/// about the app or the computer.
const USER_AGENT: &str = "Mozilla/5.0";

/// Decides which addresses may be contacted. Tests also allow loopback.
type AddressRule = fn(IpAddr) -> bool;

/// Every address a request was asked for, as it was given. Kept for tests
/// only, and noted before the rule for addresses, which refuses most of what
/// a test can name without a connection that a server could hear.
#[cfg(any(test, feature = "testing"))]
static ASKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

#[cfg(any(test, feature = "testing"))]
fn note(url: &str) {
    let mut asked = ASKED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    asked.push(url.to_owned());
}

/// How often an unsubscribe or a picture was asked for at an address that
/// holds this text, since the program started, whether or not anything was
/// then contacted. For tests that show that some code asks for none.
#[cfg(any(test, feature = "testing"))]
pub fn asked_for(part: &str) -> usize {
    let asked = ASKED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    asked.iter().filter(|url| url.contains(part)).count()
}

/// Unsubscribes with the one-click request of RFC 8058. Call it only when the
/// user asked and `list_unsubscribe_post` is set. Any redirect is a failure.
pub async fn unsubscribe_one_click(url: &str) -> Result<(), AppError> {
    unsubscribe_with(url, is_public, Client::builder()).await
}

async fn unsubscribe_with(
    url: &str,
    rule: AddressRule,
    builder: ClientBuilder,
) -> Result<(), AppError> {
    #[cfg(any(test, feature = "testing"))]
    note(url);
    let failed = |advice: &str, retryable| AppError {
        code: "unsubscribe_failed".into(),
        message: format!(
            "The sender's server did not confirm that you were unsubscribed. {advice}"
        ),
        retryable,
    };
    let target = Url::parse(url.trim())
        .ok()
        .filter(|url| url.scheme() == "https" && may_contact(url, rule))
        .ok_or_else(|| {
            AppError::new(
                "unsubscribe_unsafe",
                "The unsubscribe address in this message is not safe to contact, so nothing was sent. Mark the message as junk instead.",
            )
        })?;
    let client = anonymous(builder, rule)?;
    let request = client
        .post(target)
        .form(&[("List-Unsubscribe", "One-Click")])
        .send();
    let response = timeout(UNSUBSCRIBE_TIMEOUT, request)
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or_else(|| failed("Check your internet connection and try again.", true))?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(failed(
            "Use the unsubscribe link in the message, or mark the message as junk.",
            false,
        ))
    }
}

/// Downloads one remote image and returns its type and contents. The type is
/// worked out from the contents, not from what the server claims.
pub async fn fetch_remote_image(url: &str) -> Result<(String, Vec<u8>), AppError> {
    fetch_image_with(url, is_public).await
}

async fn fetch_image_with(url: &str, rule: AddressRule) -> Result<(String, Vec<u8>), AppError> {
    timeout(IMAGE_TIMEOUT, follow_to_image(url, rule))
        .await
        .map_err(|_| {
            AppError::retryable(
                "image_timeout",
                "The image took too long to load. Try again in a moment.",
            )
        })?
}

async fn follow_to_image(url: &str, rule: AddressRule) -> Result<(String, Vec<u8>), AppError> {
    #[cfg(any(test, feature = "testing"))]
    note(url);
    let unsafe_address = || {
        AppError::new(
            "image_blocked",
            "The image was not loaded because its address is not safe to contact.",
        )
    };
    let client = anonymous(Client::builder(), rule)?;
    let mut target = Url::parse(url.trim()).map_err(|_| unsafe_address())?;
    for _ in 0..=MAX_REDIRECTS {
        if !matches!(target.scheme(), "http" | "https") || !may_contact(&target, rule) {
            return Err(unsafe_address());
        }
        let response = client
            .get(target.clone())
            .header(
                ACCEPT,
                "image/png,image/jpeg,image/gif,image/webp,image/*;q=0.8",
            )
            .send()
            .await
            .map_err(|_| image_failed())?;
        if is_redirect(response.status()) {
            target = response
                .headers()
                .get(LOCATION)
                .and_then(|location| location.to_str().ok())
                .and_then(|location| target.join(location).ok())
                .ok_or_else(unsafe_address)?;
            continue;
        }
        return read_image(response).await;
    }
    Err(AppError::new(
        "image_failed",
        "The image could not be loaded because its server keeps redirecting.",
    ))
}

fn image_failed() -> AppError {
    AppError::retryable(
        "image_failed",
        "The image could not be loaded. Check your internet connection and try again.",
    )
}

fn is_redirect(status: StatusCode) -> bool {
    matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308)
}

async fn read_image(mut response: Response) -> Result<(String, Vec<u8>), AppError> {
    let not_an_image = || {
        AppError::new(
            "not_an_image",
            "The address did not lead to a picture that is safe to show, so it was not loaded.",
        )
    };
    let too_large = || {
        AppError::new(
            "image_too_large",
            "The image is larger than 10 MB, so it was not loaded.",
        )
    };
    if !response.status().is_success() {
        return Err(AppError::new(
            "image_failed",
            "The sender's server no longer has this image.",
        ));
    }
    let header = |name| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.trim().to_ascii_lowercase())
    };
    let claimed = header(CONTENT_TYPE).unwrap_or_default();
    let vague = claimed.is_empty() || claimed.starts_with("application/octet-stream");
    if claimed.starts_with("image/svg") || !(vague || claimed.starts_with("image/")) {
        return Err(not_an_image());
    }
    if header(CONTENT_LENGTH)
        .and_then(|length| length.parse::<u64>().ok())
        .is_some_and(|length| length > MAX_IMAGE_BYTES as u64)
    {
        return Err(too_large());
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| image_failed())? {
        if data.len() + chunk.len() > MAX_IMAGE_BYTES {
            return Err(too_large());
        }
        data.extend_from_slice(&chunk);
    }
    let kind = image_type(&data).ok_or_else(not_an_image)?;
    Ok((kind.to_owned(), data))
}

/// Recognises the picture formats web views show. SVG is not one of them: it
/// can hold scripts and links.
fn image_type(data: &[u8]) -> Option<&'static str> {
    let at = |offset: usize, bytes: &[u8]| {
        data.get(offset..offset + bytes.len())
            .is_some_and(|found| found == bytes)
    };
    if at(0, b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if at(0, b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if at(0, b"GIF87a") || at(0, b"GIF89a") {
        Some("image/gif")
    } else if at(0, b"RIFF") && at(8, b"WEBP") {
        Some("image/webp")
    } else if at(4, b"ftypavif") || at(4, b"ftypavis") {
        Some("image/avif")
    } else if at(0, b"BM") {
        Some("image/bmp")
    } else if at(0, b"\0\0\x01\0") {
        Some("image/x-icon")
    } else {
        None
    }
}

/// A client that sends no cookies or referrer and follows no redirects. It
/// ignores the system proxy: behind one, the proxy would look up the name and
/// the address could not be checked.
fn anonymous(builder: ClientBuilder, rule: AddressRule) -> Result<Client, AppError> {
    builder
        .redirect(redirect::Policy::none())
        .referer(false)
        .no_proxy()
        .user_agent(USER_AGENT)
        .dns_resolver(Arc::new(CheckedResolver(rule)))
        .build()
        .map_err(|_| {
            AppError::new(
                "tls_unavailable",
                "Could not set up a secure connection on this computer. Restart Sortwren and try again.",
            )
        })
}

/// Checks what can be told from the URL alone. Names are checked again when
/// they are looked up, but literal addresses never reach the resolver.
fn may_contact(url: &Url, rule: AddressRule) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.host() {
        Some(Host::Domain(name)) => !name.is_empty(),
        Some(Host::Ipv4(address)) => rule(address.into()),
        Some(Host::Ipv6(address)) => rule(address.into()),
        None => false,
    }
}

/// Looks names up and hands over only permitted addresses. The connection is
/// made to those same addresses, so a second lookup cannot swap them.
struct CheckedResolver(AddressRule);

impl Resolve for CheckedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let rule = self.0;
        Box::pin(async move {
            let allowed: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| rule(address.ip()))
                .collect();
            if allowed.is_empty() {
                return Err("no permitted address".into());
            }
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

/// True for addresses on the open internet.
fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    let shared = a == 100 && (64..128).contains(&b);
    let protocol_use = a == 192 && b == 0 && c == 0;
    let benchmarking = a == 198 && (b == 18 || b == 19);
    !(a == 0
        || a >= 224
        || shared
        || protocol_use
        || benchmarking
        || address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_documentation())
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    let s = address.segments();
    let embedded = |high: u16, low: u16| {
        let [a, b] = high.to_be_bytes();
        let [c, d] = low.to_be_bytes();
        is_public_v4(Ipv4Addr::new(a, b, c, d))
    };
    if let Some(mapped) = address.to_ipv4_mapped() {
        return is_public_v4(mapped);
    }
    // NAT64 and 6to4 lead to the IPv4 address they contain.
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return embedded(s[6], s[7]);
    }
    if s[0] == 0x2002 {
        return embedded(s[1], s[2]);
    }
    // Everything routed on the internet lies in 2000::/3. That leaves out
    // loopback, link-local, unique local and multicast addresses.
    let global = s[0] & 0xe000 == 0x2000;
    let teredo = s[0] == 0x2001 && s[1] == 0;
    let documentation = (s[0] == 0x2001 && s[1] == 0xdb8) || (s[0] == 0x3fff && s[1] < 0x1000);
    global && !teredo && !documentation
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TestCert, tls_accept};
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nsynthetic";

    fn public_or_loopback(address: IpAddr) -> bool {
        address.is_loopback() || is_public(address)
    }

    /// What the app's tests count: a request that the rule for addresses
    /// refuses, before any connection, was still asked for.
    #[tokio::test]
    async fn a_request_that_is_refused_before_any_connection_is_still_counted() {
        let picture = "http://127.0.0.1:9/counted-picture.gif";
        let leave = "http://127.0.0.1:9/counted-unsubscribe";
        assert_eq!(asked_for("/counted-"), 0);
        let refused = fetch_remote_image(picture).await.unwrap_err();
        assert_eq!(refused.code, "image_blocked");
        assert_eq!(asked_for("/counted-"), 1);
        let refused = unsubscribe_one_click(leave).await.unwrap_err();
        assert_eq!(refused.code, "unsubscribe_unsafe");
        assert_eq!(asked_for("/counted-"), 2);
        assert_eq!(asked_for(leave), 1);
    }

    async fn answer<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S, reply: &[u8]) -> String {
        let mut request = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let read = stream.read(&mut buffer).await.unwrap_or(0);
            request.extend_from_slice(&buffer[..read]);
            let text = String::from_utf8_lossy(&request).into_owned();
            let complete = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                !head.starts_with("POST") || body.contains("One-Click")
            });
            if read == 0 || complete {
                let _ = stream.write_all(reply).await;
                let _ = stream.shutdown().await;
                return text;
            }
        }
    }

    /// Answers one request per reply and returns the requests.
    async fn web_server(replies: Vec<Vec<u8>>) -> (u16, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = tokio::spawn(async move {
            let mut requests = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().await.unwrap();
                requests.push(answer(&mut stream, &reply).await);
            }
            requests
        });
        (port, requests)
    }

    fn page(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
        let mut reply = format!(
            "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n",
            body.len()
        )
        .into_bytes();
        reply.extend_from_slice(body);
        reply
    }

    async fn fetch_reply(reply: Vec<u8>) -> Result<(String, Vec<u8>), AppError> {
        let (port, _requests) = web_server(vec![reply]).await;
        fetch_image_with(
            &format!("http://127.0.0.1:{port}/a.png"),
            public_or_loopback,
        )
        .await
    }

    #[test]
    fn only_internet_addresses_are_public() {
        for address in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "192.0.0.1",
            "198.18.0.1",
            "192.0.2.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.0.1",
            "::127.0.0.1",
            "64:ff9b::a00:1",
            "2002:c0a8:101::1",
            "2001::1",
            "fec0::1",
        ] {
            assert!(!is_public(address.parse().unwrap()), "{address}");
        }
        for address in [
            "1.1.1.1",
            "93.184.216.34",
            "2606:4700::1111",
            "64:ff9b::101:101",
            "::ffff:1.1.1.1",
        ] {
            assert!(is_public(address.parse().unwrap()), "{address}");
        }
    }

    #[tokio::test]
    async fn images_load_without_saying_who_asks() {
        let (port, requests) = web_server(vec![
            page("302 Found", "Set-Cookie: id=1\r\nLocation: /b.png\r\n", b""),
            page("200 OK", "Content-Type: image/jpeg\r\n", PNG),
        ])
        .await;
        let url = format!("http://127.0.0.1:{port}/a.png");
        let (kind, data) = fetch_image_with(&url, public_or_loopback).await.unwrap();
        // The contents decide the type, not the server's label.
        assert_eq!((kind.as_str(), data.as_slice()), ("image/png", PNG));
        let requests = requests.await.unwrap();
        assert!(requests[1].starts_with("GET /b.png"));
        for request in requests {
            let request = request.to_lowercase();
            assert!(!request.contains("cookie") && !request.contains("referer"));
            assert!(!request.contains("sortwren"));
        }
    }

    #[tokio::test]
    async fn private_addresses_are_refused_at_every_step() {
        for url in [
            "http://127.0.0.1/a.png",
            "http://[::1]/a.png",
            "http://2130706433/a.png",
            "http://192.168.1.1/a.png",
            "file:///etc/hosts",
            "ftp://example.com/a.png",
            "http://user:pass@example.com/a.png",
            "not a url",
        ] {
            let error = fetch_remote_image(url).await.unwrap_err();
            assert_eq!(error.code, "image_blocked", "{url}");
        }
        // A name that resolves to this computer passes the first check and is
        // stopped by the resolver, before any connection.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let by_name = fetch_remote_image(&format!("http://localhost:{port}/a.png")).await;
        assert_eq!(by_name.unwrap_err().code, "image_failed");
        let knocked = timeout(Duration::from_millis(200), listener.accept()).await;
        assert!(knocked.is_err(), "the resolver let a loopback name through");

        for location in ["http://10.0.0.1/a.png", "file:///etc/hosts"] {
            let redirect = page("302 Found", &format!("Location: {location}\r\n"), b"");
            assert_eq!(
                fetch_reply(redirect).await.unwrap_err().code,
                "image_blocked"
            );
        }
    }

    #[tokio::test]
    async fn anything_but_a_picture_is_refused() {
        for (headers, body) in [
            ("Content-Type: image/svg+xml\r\n", &b"<svg/>"[..]),
            ("Content-Type: text/html\r\n", PNG),
            ("Content-Type: image/png\r\n", b"<svg onload=x>"),
            ("", b"<html>"),
        ] {
            let error = fetch_reply(page("200 OK", headers, body))
                .await
                .unwrap_err();
            assert_eq!(error.code, "not_an_image", "{headers}");
        }
        let gone = fetch_reply(page("404 Not Found", "Content-Type: image/png\r\n", PNG)).await;
        assert_eq!(gone.unwrap_err().code, "image_failed");
    }

    #[tokio::test]
    async fn large_images_and_endless_redirects_are_stopped() {
        let announced =
            b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 99999999\r\n\r\n";
        assert_eq!(
            fetch_reply(announced.to_vec()).await.unwrap_err().code,
            "image_too_large"
        );
        // No length given, so only counting can catch it.
        let mut silent =
            b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nConnection: close\r\n\r\n".to_vec();
        silent.extend_from_slice(PNG);
        silent.resize(silent.len() + MAX_IMAGE_BYTES, 0);
        assert_eq!(
            fetch_reply(silent).await.unwrap_err().code,
            "image_too_large"
        );

        let hop = page("302 Found", "Location: /again\r\n", b"");
        let (port, _requests) = web_server(vec![hop; MAX_REDIRECTS + 1]).await;
        let url = format!("http://127.0.0.1:{port}/");
        let error = fetch_image_with(&url, public_or_loopback)
            .await
            .unwrap_err();
        assert!(error.message.contains("redirecting"), "{}", error.message);
    }

    async fn unsubscribe_from(reply: Vec<u8>) -> (Result<(), AppError>, String) {
        let cert = TestCert::trusted("localhost");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let config = cert.server_config();
        let request = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut stream = tls_accept(tcp, config).await.unwrap();
            answer(&mut stream, &reply).await
        });
        let root = reqwest::Certificate::from_der(&cert.trust().extra_roots[0]).unwrap();
        let result = unsubscribe_with(
            &format!("https://localhost:{port}/u?id=1"),
            public_or_loopback,
            Client::builder().tls_certs_merge([root]),
        )
        .await;
        (result, request.await.unwrap())
    }

    #[tokio::test]
    async fn one_click_posts_the_agreed_body() {
        let (result, request) = unsubscribe_from(page("202 Accepted", "", b"")).await;
        assert!(result.is_ok(), "{result:?}");
        assert!(request.starts_with("POST /u?id=1 "), "{request}");
        assert!(request.ends_with("\r\n\r\nList-Unsubscribe=One-Click"));
        let request = request.to_lowercase();
        assert!(request.contains("content-type: application/x-www-form-urlencoded"));
        assert!(!request.contains("cookie") && !request.contains("authorization"));
    }

    #[tokio::test]
    async fn one_click_treats_redirects_and_errors_as_failure() {
        for status in ["302 Found", "307 Temporary Redirect", "500 Oops", "404 No"] {
            let reply = page(status, "Location: /thanks\r\n", b"");
            let (result, _) = unsubscribe_from(reply).await;
            assert_eq!(result.unwrap_err().code, "unsubscribe_failed", "{status}");
        }
    }

    #[tokio::test]
    async fn one_click_refuses_unsafe_addresses() {
        for url in [
            "http://news.example/u",
            "https://127.0.0.1/u",
            "https://192.168.0.1/u",
            "https://me:pw@news.example/u",
            "mailto:u@news.example",
            "",
        ] {
            let error = unsubscribe_one_click(url).await.unwrap_err();
            assert_eq!(error.code, "unsubscribe_unsafe", "{url}");
        }
    }
}
