//! Message content: sanitised HTML, attachments and unsubscribe targets.

use rusqlite::{Connection, params};

use super::{Store, collect, first};
use crate::error::{Result, not_found};
use crate::model::{Attachment, MessageId, SafeHtml};
use crate::sanitize;
use crate::text::normalise_id;

/// Where an unsubscribe request goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsubscribeTarget {
    /// An `https:` or `http:` address.
    pub url: Option<String>,
    /// A complete `mailto:` address.
    pub mailto: Option<String>,
    /// The sender supports RFC 8058, so `url` accepts a direct request.
    pub one_click: bool,
}

const ATTACHMENT: &str = "id, filename, mime_type, size, inline";

fn read_attachment(row: &rusqlite::Row<'_>) -> Result<Attachment> {
    Ok(Attachment {
        id: row.get(0)?,
        filename: row.get(1)?,
        mime_type: row.get(2)?,
        size: row.get(3)?,
        inline: row.get(4)?,
    })
}

pub(super) fn attachments_of(
    connection: &Connection,
    message: MessageId,
) -> Result<Vec<Attachment>> {
    collect(
        connection,
        &format!("SELECT {ATTACHMENT} FROM attachments WHERE message_id = ?1 ORDER BY id"),
        [message],
        read_attachment,
    )
}

pub(super) fn attachments_with_data(
    connection: &Connection,
    message: MessageId,
) -> Result<Vec<(Attachment, Vec<u8>)>> {
    collect(
        connection,
        &format!("SELECT {ATTACHMENT}, data FROM attachments WHERE message_id = ?1 ORDER BY id"),
        [message],
        |row| Ok((read_attachment(row)?, row.get(5)?)),
    )
}

/// Reads a List-Unsubscribe header: addresses in angle brackets, separated by
/// commas. Anything that is not a web or mail address is ignored.
pub(super) fn unsubscribe_of(header: Option<&str>, post: bool) -> Option<UnsubscribeTarget> {
    let header = header?;
    let targets: Vec<&str> = header
        .split('<')
        .skip(1)
        .filter_map(|part| part.split_once('>').map(|(target, _)| target.trim()))
        .filter(|target| !target.contains(char::is_control) && !target.contains(' '))
        .collect();
    let find = |scheme: &str| {
        targets
            .iter()
            .find(|target| {
                target.len() > scheme.len()
                    && target
                        .get(..scheme.len())
                        .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
            })
            .map(|target| (*target).to_owned())
    };
    let secure = find("https://");
    let one_click = post && secure.is_some();
    let url = secure.or_else(|| find("http://"));
    let mailto = find("mailto:");
    (url.is_some() || mailto.is_some()).then_some(UnsubscribeTarget {
        url,
        mailto,
        one_click,
    })
}

fn plain(text: &str) -> SafeHtml {
    SafeHtml {
        html: sanitize::render_plain(text),
        blocked_remote: 0,
    }
}

impl Store {
    /// The message as a complete, sanitised document for a sandboxed frame. A
    /// message without HTML, or with HTML that cannot be read, shows its text.
    pub fn message_html(
        &self,
        id: MessageId,
        allow_remote: bool,
        asset_base: &str,
    ) -> Result<SafeHtml> {
        // Cleaning runs outside the lock, so a slow message holds up no one.
        let (html, text) = self.read(|c| {
            first(
                c,
                "SELECT html, text FROM bodies WHERE message_id = ?1",
                [id],
                |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, String>(1)?)),
            )?
            .ok_or_else(|| not_found("message"))
        })?;
        match html {
            Some(html) => match sanitize::render(&html, id, allow_remote, asset_base) {
                Err(_) if !text.trim().is_empty() => Ok(plain(&text)),
                shown => shown,
            },
            None => Ok(plain(&text)),
        }
    }

    /// The type and bytes of an embedded image. SVG is refused.
    pub fn inline_image(&self, id: MessageId, cid: &str) -> Result<Option<(String, Vec<u8>)>> {
        let Some(cid) = normalise_id(cid) else {
            return Ok(None);
        };
        self.read(|c| {
            first(
                c,
                "SELECT lower(mime_type), data FROM attachments
                 WHERE message_id = ?1 AND content_id = ?2
                   AND mime_type LIKE 'image/%' AND mime_type NOT LIKE 'image/svg%'
                 ORDER BY id LIMIT 1",
                params![id, cid],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
    }

    pub fn remote_image_url(&self, id: MessageId, index: usize) -> Result<Option<String>> {
        let html = self.read(|c| {
            first(
                c,
                "SELECT html FROM bodies WHERE message_id = ?1",
                [id],
                |row| Ok(row.get::<_, Option<String>>(0)?),
            )
        })?;
        match html.flatten() {
            Some(html) => Ok(sanitize::remote_images(&html)?.into_iter().nth(index)),
            None => Ok(None),
        }
    }

    pub fn attachment(&self, id: i64) -> Result<(Attachment, Vec<u8>)> {
        self.read(|c| {
            first(
                c,
                &format!("SELECT {ATTACHMENT}, data FROM attachments WHERE id = ?1"),
                [id],
                |row| Ok((read_attachment(row)?, row.get(5)?)),
            )?
            .ok_or_else(|| not_found("attachment"))
        })
    }

    pub fn unsubscribe_target(&self, id: MessageId) -> Result<Option<UnsubscribeTarget>> {
        self.read(|c| {
            first(
                c,
                "SELECT list_unsubscribe, list_unsubscribe_post FROM messages WHERE id = ?1",
                [id],
                |row| {
                    let header: Option<String> = row.get(0)?;
                    Ok(unsubscribe_of(header.as_deref(), row.get(1)?))
                },
            )?
            .ok_or_else(|| not_found("message"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsubscribe_headers_are_read_strictly() {
        let both = unsubscribe_of(
            Some("<mailto:leave@list.example?subject=stop>, <https://list.example/u/1>"),
            true,
        )
        .expect("has targets");
        assert_eq!(both.url.as_deref(), Some("https://list.example/u/1"));
        assert_eq!(
            both.mailto.as_deref(),
            Some("mailto:leave@list.example?subject=stop")
        );
        assert!(both.one_click);

        let plain = unsubscribe_of(Some("<http://list.example/u>"), true).expect("has a target");
        assert!(!plain.one_click, "one-click needs https");
        assert!(
            !unsubscribe_of(Some("<https://list.example/u>"), false)
                .expect("target")
                .one_click
        );

        for bad in [
            "",
            "https://list.example/u",
            "<javascript:alert(1)>",
            "<file:///x>",
            "<>",
            "<https://a b>",
            "<https://",
        ] {
            assert_eq!(unsubscribe_of(Some(bad), true), None, "{bad}");
        }
        assert_eq!(unsubscribe_of(None, true), None);
    }
}
