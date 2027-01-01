//! Serves email content to its sandboxed frame, and decides what happens when
//! a link in an email is clicked.

use std::sync::Arc;

use deskpost_core::MAIL_CSP;
use deskpost_core::model::{AppError, MessageFrame, MessageId};
use tauri::Url;
use tauri::http::{Request, Response, StatusCode, header};

use crate::state::{Core, lock};

pub const SCHEME: &str = "mailview";

/// Where the frame's content comes from. Windows has no custom schemes, so
/// Tauri maps this one to a host name.
pub const BASE: &str = if cfg!(windows) {
    "http://mailview.localhost"
} else {
    "mailview://localhost"
};

impl Core {
    /// `allow_remote` is the user's choice for this message, or their setting.
    pub fn message_frame(
        &self,
        id: MessageId,
        allow_remote: bool,
    ) -> Result<MessageFrame, AppError> {
        let page = self.store.message_html(id, allow_remote, BASE)?;
        let mut allowed = lock(&self.remote_allowed);
        if allow_remote {
            allowed.insert(id, page.remote);
        } else {
            allowed.remove(&id);
        }
        // The last part makes the frame reload when the choice changes.
        let choice = if allow_remote { "all" } else { "local" };
        Ok(MessageFrame {
            url: Some(format!("{BASE}/message/{id}/{choice}")),
            html: None,
            blocked_remote: page.blocked_remote,
        })
    }

    fn remote_allowed(&self, id: MessageId) -> bool {
        lock(&self.remote_allowed).contains_key(&id)
    }
}

pub async fn serve(core: Arc<Core>, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let path = request.uri().path().trim_start_matches('/').to_owned();
    let parts: Vec<&str> = path.splitn(3, '/').collect();
    let answer = match parts[..] {
        ["message", id, _] => page(&core, id),
        ["cid", id, name] => inline_image(&core, id, name),
        ["remote", id, index] => remote_image(&core, id, index).await,
        _ => Ok(None),
    };
    match answer {
        Ok(Some((mime_type, body))) => respond(StatusCode::OK, &mime_type, body),
        Ok(None) => nothing(),
        Err(error) => respond(
            StatusCode::BAD_GATEWAY,
            "text/plain; charset=utf-8",
            error.message.into_bytes(),
        ),
    }
}

/// The answer to a request for something that is not there.
pub fn nothing() -> Response<Vec<u8>> {
    respond(StatusCode::NOT_FOUND, "text/plain", Vec::new())
}

type Found = Result<Option<(String, Vec<u8>)>, AppError>;

fn page(core: &Core, id: &str) -> Found {
    let Ok(id) = id.parse() else { return Ok(None) };
    let page = core.store.message_html(id, core.remote_allowed(id), BASE)?;
    Ok(Some((
        "text/html; charset=utf-8".to_owned(),
        page.html.into_bytes(),
    )))
}

fn inline_image(core: &Core, id: &str, name: &str) -> Found {
    let (Ok(id), Some(name)) = (id.parse(), percent_decode(name)) else {
        return Ok(None);
    };
    core.store.inline_image(id, &name)
}

/// Fetched here so the sender sees no cookies, no referrer and no browser.
async fn remote_image(core: &Core, id: &str, index: &str) -> Found {
    let (Ok(id), Ok(index)) = (id.parse(), index.parse()) else {
        return Ok(None);
    };
    // Listed when the message was shown, as finding them takes a whole pass over it.
    let url = lock(&core.remote_allowed)
        .get(&id)
        .and_then(|images| images.get::<usize>(index).cloned());
    match url {
        Some(url) => deskpost_mail::fetch_remote_image(&url).await.map(Some),
        None => Ok(None),
    }
}

fn respond(status: StatusCode, mime_type: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime_type)
        .header(header::CONTENT_SECURITY_POLICY, MAIL_CSP)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header(header::CACHE_CONTROL, "no-store")
        .body(body)
        // Only a malformed image type can get here.
        .unwrap_or_else(|_| {
            let mut empty = Response::new(Vec::new());
            *empty.status_mut() = StatusCode::NOT_FOUND;
            empty
        })
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let digits = text.get(at + 1..at + 3)?;
            out.push(u8::from_str_radix(digits, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// What to do with an address the web view wants to go to.
#[derive(Debug, PartialEq, Eq)]
pub enum Destination {
    /// The app itself, or an email shown in its frame.
    Inside,
    /// Ask the user, then open it outside.
    Outside,
    Refuse,
}

pub fn destination(url: &Url) -> Destination {
    match (url.scheme(), url.host_str()) {
        ("tauri", _) | (SCHEME, _) => Destination::Inside,
        ("about", _) if matches!(url.path(), "blank" | "srcdoc") => Destination::Inside,
        ("http" | "https", Some("tauri.localhost" | "mailview.localhost")) => Destination::Inside,
        ("http", Some("localhost")) if cfg!(debug_assertions) && url.port() == Some(1420) => {
            Destination::Inside
        }
        ("http" | "https" | "mailto", _) => Destination::Outside,
        _ => Destination::Refuse,
    }
}

/// Only web pages and email addresses are ever handed to the system.
pub fn check_external(url: &str) -> Result<Url, AppError> {
    Url::parse(url)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https" | "mailto"))
        .ok_or_else(|| {
            AppError::new(
                "link_refused",
                "Deskpost only opens web pages and email addresses, so this link was not opened.",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goes(url: &str) -> Destination {
        destination(&Url::parse(url).unwrap())
    }

    #[test]
    fn keeps_the_app_inside_and_sends_links_out() {
        for url in [
            "tauri://localhost/",
            "mailview://localhost/message/1/local",
            "about:blank",
        ] {
            assert_eq!(goes(url), Destination::Inside, "{url}");
        }
        for url in [
            "https://a.example/x",
            "mailto:a@b.example",
            "http://localhost:8080/",
        ] {
            assert_eq!(goes(url), Destination::Outside, "{url}");
        }
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
            "about:config",
        ] {
            assert_eq!(goes(url), Destination::Refuse, "{url}");
        }
    }

    #[test]
    fn a_look_alike_host_is_not_the_app() {
        assert_eq!(
            goes("https://tauri.localhost.evil.example/"),
            Destination::Outside
        );
    }

    #[test]
    fn opens_only_web_and_mail_addresses() {
        assert!(check_external("https://a.example").is_ok());
        for url in ["file:///etc/passwd", "smb://host/share", "not a link", ""] {
            assert_eq!(
                check_external(url).unwrap_err().code,
                "link_refused",
                "{url}"
            );
        }
    }

    #[test]
    fn decodes_content_ids_and_refuses_broken_ones() {
        assert_eq!(percent_decode("a%40b.c").as_deref(), Some("a@b.c"));
        for text in ["%4", "%zz", "%ff", "%é"] {
            assert_eq!(percent_decode(text), None, "{text}");
        }
    }
}
