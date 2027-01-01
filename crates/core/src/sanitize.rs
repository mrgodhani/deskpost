//! Turns hostile email HTML into a document that is safe to show in a
//! sandboxed, script-free frame. This is one of three layers: the frame's
//! sandbox and the Content-Security-Policy must hold without it.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};

use ammonia::{Builder, UrlRelative};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

use crate::error::Result;
use crate::model::{AppError, MessageId, SafeHtml};
use crate::text::escape_html;

/// The policy for every message document. The shell sends it as a header and
/// each document repeats it in a `<meta>` tag.
pub const MAIL_CSP: &str = "default-src 'none'; img-src mailview: http://mailview.localhost data:; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'";

const TAGS: &[&str] = &[
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "b",
    "bdi",
    "bdo",
    "big",
    "blockquote",
    "br",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "details",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "font",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "main",
    "mark",
    "nav",
    "ol",
    "p",
    "pre",
    "q",
    "s",
    "samp",
    "section",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
    "wbr",
];

/// Removed together with everything inside them.
const DROPPED_WITH_CONTENT: &[&str] = &[
    "applet", "audio", "canvas", "embed", "frame", "frameset", "iframe", "math", "noembed",
    "noframes", "noscript", "object", "portal", "script", "style", "svg", "template", "title",
    "video", "xmp",
];

const GENERIC_ATTRIBUTES: &[&str] = &[
    "align", "bgcolor", "dir", "height", "lang", "style", "title", "valign", "width",
];

const STYLE_PROPERTIES: &[&str] = &[
    "background-color",
    "border",
    "border-bottom",
    "border-bottom-color",
    "border-bottom-left-radius",
    "border-bottom-right-radius",
    "border-bottom-style",
    "border-bottom-width",
    "border-collapse",
    "border-color",
    "border-left",
    "border-left-color",
    "border-left-style",
    "border-left-width",
    "border-radius",
    "border-right",
    "border-right-color",
    "border-right-style",
    "border-right-width",
    "border-spacing",
    "border-style",
    "border-top",
    "border-top-color",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-top-style",
    "border-top-width",
    "border-width",
    "box-sizing",
    "clear",
    "color",
    "direction",
    "display",
    "float",
    "font",
    "font-family",
    "font-size",
    "font-style",
    "font-variant",
    "font-weight",
    "height",
    "letter-spacing",
    "line-height",
    "list-style-type",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "max-height",
    "max-width",
    "min-height",
    "min-width",
    "opacity",
    "overflow",
    "overflow-wrap",
    "padding",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "table-layout",
    "text-align",
    "text-decoration",
    "text-decoration-color",
    "text-decoration-line",
    "text-decoration-style",
    "text-indent",
    "text-transform",
    "vertical-align",
    "visibility",
    "white-space",
    "width",
    "word-break",
    "word-wrap",
];

/// Every CSS function outside this list is refused, which covers `url()`,
/// `image-set()`, `expression()`, `attr()` and whatever is added next.
const CSS_FUNCTIONS: &[&str] = &["calc", "clamp", "hsl", "hsla", "max", "min", "rgb", "rgba"];

/// White and dark text whatever the app theme: sender HTML assumes it.
const STYLESHEET: &str = "\
:root{color-scheme:light}\
html{background:#fff}\
body{margin:0;padding:16px 12px;background:#fff;color:#1f2328;\
font:15px/1.55 system-ui,-apple-system,'Segoe UI',Roboto,'Noto Sans',sans-serif;\
overflow-wrap:break-word}\
a{color:#5b3fd1}\
a:focus-visible{outline:2px solid #5b3fd1;outline-offset:2px}\
img{max-width:100%;height:auto}\
table{max-width:100%}\
pre{white-space:pre-wrap}\
blockquote{margin:12px 0;padding-left:12px;border-left:3px solid #d0d7de;color:#57606a}\
.plain{white-space:pre-wrap}";

/// Real mail, even with a hundred quoted replies, stays far below this.
const MAX_DEPTH: usize = 2_000;

const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// Renders stored HTML as a complete document.
pub(crate) fn render(
    html: &str,
    message: MessageId,
    allow_remote: bool,
    asset_base: &str,
) -> Result<SafeHtml> {
    let assets = Assets {
        base: format!("{}/", asset_base.trim_end_matches('/')),
        message,
        allow_remote,
    };
    let (body, remote) = clean(html, assets)?;
    let blocked = if allow_remote { 0 } else { remote.len() };
    Ok(SafeHtml {
        html: document(&body),
        blocked_remote: u32::try_from(blocked).unwrap_or(u32::MAX),
        remote,
    })
}

pub(crate) fn render_plain(text: &str) -> String {
    document(&format!("<div class=\"plain\">{}</div>", escape_html(text)))
}

/// Readable text for a message that arrived with HTML only.
pub(crate) fn html_to_text(html: &str) -> Result<String> {
    // Without a break, "<p>One</p><p>Two</p>" would become "OneTwo".
    let spaced = html.replace('<', "\n<");
    let text = guarded(&spaced, || {
        Builder::empty()
            .clean_content_tags(DROPPED_WITH_CONTENT.iter().copied().collect())
            .clean(&spaced)
            .to_string()
    })?;
    let text = text
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&");
    Ok(text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
}

fn document(body: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
<meta http-equiv=\"Content-Security-Policy\" content=\"{MAIL_CSP}\">\
<meta name=\"referrer\" content=\"no-referrer\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<style>{STYLESHEET}</style></head><body>{body}</body></html>"
    )
}

struct Assets {
    base: String,
    message: MessageId,
    allow_remote: bool,
}

fn clean(html: &str, assets: Assets) -> Result<(String, Vec<String>)> {
    let remote = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&remote);
    let mut builder = Builder::empty();
    builder
        .tags(TAGS.iter().copied().collect())
        .clean_content_tags(DROPPED_WITH_CONTENT.iter().copied().collect())
        .generic_attributes(GENERIC_ATTRIBUTES.iter().copied().collect())
        .tag_attributes(tag_attributes())
        .url_schemes(HashSet::from(["http", "https", "mailto", "cid", "data"]))
        // Relative links reach the filter, which completes "//host/…" and
        // refuses the rest. Anything still relative after it is removed.
        .url_relative(UrlRelative::Custom(Box::new(refuse)))
        .link_rel(Some("noopener noreferrer"))
        .set_tag_attribute_value("a", "target", "_blank")
        .filter_style_properties(STYLE_PROPERTIES.iter().copied().collect())
        .attribute_filter(
            move |element, attribute, value| match (element, attribute) {
                ("a", "href") => link(value),
                ("img", "src") => image(value, &assets, &seen),
                (_, "style") => {
                    let style = safe_style(value);
                    (!style.is_empty()).then_some(Cow::Owned(style))
                }
                _ => Some(Cow::Borrowed(value)),
            },
        );
    let body = guarded(html, || builder.clean(html).to_string())?;
    drop(builder);
    let remote = std::mem::take(&mut *remote.lock().unwrap_or_else(PoisonError::into_inner));
    Ok((body, remote))
}

fn refuse(_: &str) -> Option<Cow<'_, str>> {
    None
}

/// The parser is third-party code fed hostile input. If it ever panics, one
/// message fails to display instead of the app going down.
fn guarded<T>(html: &str, work: impl FnOnce() -> T) -> Result<T> {
    if too_deep(html) {
        return Err(unreadable());
    }
    catch_unwind(AssertUnwindSafe(work)).map_err(|_| unreadable())
}

fn unreadable() -> AppError {
    AppError::new(
        "html_unreadable",
        "The formatting of this message is broken or unsafe, so it cannot be shown. The message itself is still stored.",
    )
}

/// Parsing time grows with the square of the nesting depth, so a small hostile
/// message could keep a processor busy for minutes. This estimate reads the
/// markup once. When in doubt it counts an opening tag and ignores a closing
/// one, so it can be too strict but not too lax.
fn too_deep(html: &str) -> bool {
    const SELF_CLOSING: &[&str] = &[
        "area", "base", "br", "col", "dd", "dt", "hr", "img", "input", "li", "link", "meta",
        "option", "p", "param", "source", "tbody", "td", "tfoot", "th", "thead", "tr", "track",
        "wbr",
    ];
    // A closing tag cannot reach an element outside these.
    const WALLS: &[&str] = &[
        "applet", "marquee", "math", "object", "svg", "table", "template",
    ];
    const RAW: &[&str] = &[
        "iframe", "noembed", "noframes", "script", "style", "textarea", "title", "xmp",
    ];

    let mut open: Vec<String> = Vec::new();
    // Inside a comment, a quoted attribute or raw text, until this appears.
    let mut hidden_until: Option<String> = None;
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        if let Some(end) = &hidden_until
            && let Some(found) = find_ignoring_case(&rest[..at], end)
        {
            rest = &rest[found + end.len()..];
            hidden_until = None;
            continue;
        }
        let tag = &rest[at + 1..];
        let closing = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .take(20)
            .collect::<String>()
            .to_ascii_lowercase();
        rest = tag;
        if closing {
            if hidden_until.as_deref() == Some(format!("</{name}").as_str()) {
                hidden_until = None;
            } else if hidden_until.is_some() {
                continue;
            }
            for index in (0..open.len()).rev() {
                if open[index] == name {
                    open.truncate(index);
                    break;
                }
                if WALLS.contains(&open[index].as_str()) {
                    break;
                }
            }
        } else if tag.starts_with("!--") {
            if hidden_until.is_none() && !tag.starts_with("!-->") && !tag.starts_with("!--->") {
                hidden_until = Some("-->".to_owned());
            }
        } else if !name.is_empty() {
            if !SELF_CLOSING.contains(&name.as_str()) {
                open.push(name.clone());
                if open.len() > MAX_DEPTH {
                    return true;
                }
            }
            if hidden_until.is_none() {
                if RAW.contains(&name.as_str()) {
                    hidden_until = Some(format!("</{name}"));
                } else if let Some((quote, inside)) = open_quote(tag) {
                    hidden_until = Some(quote);
                    rest = &tag[inside..];
                }
            }
        }
    }
    false
}

/// The quote that is still open where the next `<` appears inside a tag, and
/// where its content starts.
fn open_quote(tag: &str) -> Option<(String, usize)> {
    let mut quote = None;
    for (at, c) in tag.char_indices() {
        match (quote, c) {
            (None, '>') => return None,
            (None, '"' | '\'') => quote = Some((c, at + 1)),
            (Some((open, _)), c) if c == open => quote = None,
            (_, '<') => return quote.map(|(open, at)| (open.to_string(), at)),
            _ => {}
        }
    }
    None
}

fn find_ignoring_case(text: &str, wanted: &str) -> Option<usize> {
    text.as_bytes()
        .windows(wanted.len())
        .position(|window| window.eq_ignore_ascii_case(wanted.as_bytes()))
}

fn tag_attributes() -> HashMap<&'static str, HashSet<&'static str>> {
    let cell = ["abbr", "colspan", "headers", "nowrap", "rowspan", "scope"];
    HashMap::from([
        ("a", HashSet::from(["href"])),
        (
            "img",
            HashSet::from(["alt", "border", "hspace", "src", "vspace"]),
        ),
        (
            "table",
            HashSet::from(["border", "cellpadding", "cellspacing", "summary"]),
        ),
        ("td", HashSet::from(cell)),
        ("th", HashSet::from(cell)),
        ("col", HashSet::from(["span"])),
        ("colgroup", HashSet::from(["span"])),
        ("font", HashSet::from(["color", "face", "size"])),
        ("ol", HashSet::from(["start", "type"])),
        ("ul", HashSet::from(["type"])),
        ("li", HashSet::from(["value"])),
        ("time", HashSet::from(["datetime"])),
        ("details", HashSet::from(["open"])),
    ])
}

fn has_scheme(url: &str, scheme: &str) -> bool {
    url.get(..scheme.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
}

/// Browsers ignore tabs and line breaks in URLs, so they are removed before
/// the scheme is judged.
fn tidy_url(url: &str) -> String {
    let url: String = url.chars().filter(|c| !c.is_control()).collect();
    let url = url.trim();
    if url.starts_with("//") {
        format!("https:{url}")
    } else {
        url.to_owned()
    }
}

fn link(value: &str) -> Option<Cow<'_, str>> {
    let url = tidy_url(value);
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| has_scheme(&url, scheme))
        .then_some(Cow::Owned(url))
}

fn image<'u>(value: &'u str, assets: &Assets, remote: &Mutex<Vec<String>>) -> Option<Cow<'u, str>> {
    let url = tidy_url(value);
    if has_scheme(&url, "cid:") {
        let id = percent_decode_str(&url[4..]).decode_utf8_lossy();
        let id = utf8_percent_encode(&id, COMPONENT);
        return Some(Cow::Owned(format!(
            "{}cid/{}/{id}",
            assets.base, assets.message
        )));
    }
    if has_scheme(&url, "data:") {
        let safe = ["png", "jpeg", "jpg", "gif", "webp"]
            .iter()
            .any(|kind| has_scheme(&url, &format!("data:image/{kind};base64,")));
        return safe.then_some(Cow::Owned(url));
    }
    if !has_scheme(&url, "http://") && !has_scheme(&url, "https://") {
        return None;
    }
    let mut remote = remote.lock().unwrap_or_else(PoisonError::into_inner);
    let index = remote.len();
    remote.push(url);
    assets
        .allow_remote
        .then(|| Cow::Owned(format!("{}remote/{}/{index}", assets.base, assets.message)))
}

fn safe_style(style: &str) -> String {
    let mut out = String::with_capacity(style.len());
    for declaration in style.split(';') {
        let Some((name, value)) = declaration.split_once(':') else {
            continue;
        };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        // Senders often set a plain colour with the shorthand. Dropping it
        // would leave white text on a white page.
        let name = match name.as_str() {
            "background" if is_plain_colour(value) => "background-color",
            name if STYLE_PROPERTIES.contains(&name) => name,
            _ => continue,
        };
        if !is_safe_value(value) {
            continue;
        }
        if !out.is_empty() {
            out.push(';');
        }
        out.push_str(name);
        out.push(':');
        out.push_str(value);
    }
    out
}

fn is_plain_colour(value: &str) -> bool {
    let value = value.trim_end_matches("!important").trim();
    let lower = value.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    let function = ["rgb(", "rgba(", "hsl(", "hsla("]
        .iter()
        .any(|f| lower.starts_with(f) && lower.find(')') == Some(lower.len() - 1));
    function
        || (!lower.is_empty() && lower.chars().all(|c| c.is_ascii_alphabetic()) && lower != "none")
}

fn is_safe_value(value: &str) -> bool {
    if value.is_empty()
        || value.contains(['\\', '@', '<', '>', '{', '}'])
        || value.contains("/*")
        || value.chars().any(char::is_control)
        || !value.matches('"').count().is_multiple_of(2)
        || !value.matches('\'').count().is_multiple_of(2)
    {
        return false;
    }
    value.match_indices('(').all(|(at, _)| {
        // A space before the bracket must not hide the function's name.
        let name = value[..at]
            .trim_end()
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        // A bare bracket, or one after a minus sign, is grouping inside calc().
        matches!(name.as_str(), "" | "-") || CSS_FUNCTIONS.contains(&name.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "mailview://localhost";

    fn show(html: &str) -> SafeHtml {
        render(html, 7, false, BASE).expect("renders")
    }

    fn body(html: &str) -> String {
        let page = show(html).html;
        let start = page.find("<body>").expect("has a body") + 6;
        page[start..page.len() - "</body></html>".len()].to_owned()
    }

    #[test]
    fn hostile_corpus_leaves_nothing_active() {
        let corpus = [
            "<script>alert(1)</script>",
            "<scr<script>ipt>alert(1)</scr</script>ipt>",
            "<img src=x onerror=alert(1)>",
            "<img src='https://t.example/a.png' onerror='alert(1)' srcset='https://t.example/b.png 2x'>",
            "<svg onload=alert(1)><a xlink:href='javascript:alert(1)'><text>x</text></a></svg>",
            "<svg><style><img src=x onerror=alert(1)></style></svg>",
            "<math><mtext><table><mglyph><style><!--</style><img title='--&gt;&lt;img src=1 onerror=alert(1)&gt;'>",
            "<math href='javascript:alert(1)'>x</math>",
            "<a href='javascript:alert(1)'>x</a>",
            "<a href='java\tscript:alert(1)'>x</a>",
            "<a href='&#106;avascript:alert(1)'>x</a>",
            "<a href='data:text/html,<script>alert(1)</script>'>x</a>",
            "<a href='vbscript:x'>x</a><a href='file:///etc/passwd'>y</a>",
            "<a href='/relative'>x</a><a href='#top'>y</a>",
            "<iframe src='https://evil.example'></iframe><iframe srcdoc='<script>1</script>'></iframe>",
            "<object data='https://evil.example/x.swf'></object><embed src='https://evil.example/x'>",
            "<form action='https://evil.example/steal'><input name=password><button>Go</button></form>",
            "<base href='https://evil.example/'><meta http-equiv=refresh content='0;url=https://evil.example'>",
            "<link rel=stylesheet href='https://evil.example/x.css'><style>@import 'https://evil.example'</style>",
            "<div style='background:url(https://t.example/p.gif)'>x</div>",
            "<div style='background-image:url(https://t.example/p.gif);position:fixed;top:0'>x</div>",
            "<div style='list-style-type:URL(https://t.example/p)'>x</div>",
            r"<div style='color:\75rl(https://t.example/p)'>x</div>",
            "<div style='width:expression(alert(1))'>x</div>",
            "<div style='color:red;/**/background:url(//t.example/x)'>x</div>",
            "<div style=\"font-family:'a;background:url(//t.example/x)'\">x</div>",
            "<div style='border-image:image-set(\"https://t.example/x\" 1x)'>x</div>",
            "<table background='https://t.example/p.gif'><tr><td background='//t.example/q.gif'>x</td></tr></table>",
            "<video poster='https://t.example/p.gif' src='https://t.example/v'></video><audio src='https://t.example/a'></audio>",
            "<img src='data:image/svg+xml;base64,PHN2Zz4='><img src='data:text/html;base64,PHN2Zz4='>",
            "<img src='file:///etc/passwd'><img src='mailview://localhost/remote/1/0'><img src='relative.png'>",
            "<noscript><p title='</noscript><img src=x onerror=alert(1)>'></noscript>",
            "<template><script>alert(1)</script></template><title><script>alert(1)</script></title>",
            "<div id=location name=cookie class='app' onclick=alert(1) contenteditable>x</div>",
            "</body></html><script>alert(1)</script>",
            "<!--><script>alert(1)</script>--><!--[if mso]><script>alert(1)</script><![endif]-->",
            "<a href='https://ok.example' target=_top rel=opener ping='https://t.example'>x</a>",
        ];
        for hostile in corpus {
            let out = body(hostile).to_lowercase();
            for banned in [
                "<script",
                "<svg",
                "<math",
                "<style",
                "<iframe",
                "<object",
                "<embed",
                "<form",
                "<input",
                "<button",
                "<base",
                "<meta",
                "<link",
                "<video",
                "<audio",
                "<template",
                "<noscript",
                " onerror",
                " onload",
                " onclick",
                "javascript:",
                "vbscript:",
                "file:",
                "data:",
                "url(",
                "expression(",
                "image-set",
                "position:",
                "srcset",
                " id=",
                " class=",
                " name=",
                " background=",
                "ping=",
                "opener\"",
                "_top",
                "t.example",
                "evil.example",
                "src=",
            ] {
                assert!(
                    !out.contains(banned) || (banned == "opener\"" && out.contains("noopener")),
                    "{banned} survived in {out} from {hostile}"
                );
            }
        }
    }

    #[test]
    fn links_open_outside_and_send_no_referrer() {
        let out =
            body("<a href='https://ok.example/?a=1&b=2'>x</a><a href='//cdn.example/y'>y</a>");
        assert_eq!(out.matches(r#"target="_blank""#).count(), 2);
        assert_eq!(out.matches(r#"rel="noopener noreferrer""#).count(), 2);
        assert!(out.contains("https://ok.example/?a=1&amp;b=2"));
        assert!(out.contains("https://cdn.example/y"));
        assert!(body("<a href='mailto:a@x.example'>x</a>").contains("mailto:a@x.example"));
    }

    #[test]
    fn remote_images_are_blocked_counted_and_indexed_the_same_way() {
        let html = "<img src='https://a.example/1.png' alt='One'><p><img src='cid:logo@x'></p>\
                    <div><img src='//b.example/2.png'></div><img src='HTTP://c.example/3.png'>";
        let blocked = show(html);
        assert_eq!(blocked.blocked_remote, 3);
        assert!(!blocked.html.contains("a.example"));
        assert!(blocked.html.contains("alt=\"One\""));

        let shown = render(html, 7, true, "mailview://localhost/").expect("renders");
        assert_eq!(blocked.remote, shown.remote);
        assert_eq!(shown.blocked_remote, 0);
        assert!(
            !shown.html.contains("a.example"),
            "the page never names the sender's server"
        );
        assert_eq!(
            shown.remote,
            [
                "https://a.example/1.png",
                "https://b.example/2.png",
                "HTTP://c.example/3.png"
            ]
        );
        for index in 0..3 {
            assert!(
                shown
                    .html
                    .contains(&format!("mailview://localhost/remote/7/{index}\""))
            );
        }
    }

    #[test]
    fn inline_images_use_the_asset_base_and_encode_the_id() {
        let out = body("<img src='cid:a/b%40x.example?\"'>");
        assert!(
            out.contains("mailview://localhost/cid/7/a%2Fb%40x.example%3F"),
            "{out}"
        );
        let out = body("<img src='data:image/png;base64,iVBORw0KGgo='>");
        assert!(out.contains("data:image/png;base64,iVBORw0KGgo="));
    }

    #[test]
    fn harmless_styles_survive() {
        let out = body(
            "<p style='COLOR: #fff; background: #333; padding:4px 8px; width:calc(100% - (2px + 1px))'>x</p>",
        );
        assert!(
            out.contains("color:#fff") && out.contains("background-color:#333"),
            "{out}"
        );
        assert!(
            out.contains("padding:4px 8px") && out.contains("calc("),
            "{out}"
        );
        assert!(!body("<p style='background: none'>x</p>").contains("background"));
        assert!(!body("<p style='background: red url(x)'>x</p>").contains("background"));
    }

    #[test]
    fn unsafe_style_values_are_refused_before_the_second_filter() {
        for value in [
            r"\75rl(x)",
            "url(x)",
            "URL (x)",
            "a} b{",
            "red/**/",
            "attr(x)",
            "var(--x)",
            "'open",
            "\"open",
            "",
        ] {
            assert_eq!(safe_style(&format!("color:{value}")), "", "{value}");
        }
        assert_eq!(safe_style("position:fixed;color:red;top:0"), "color:red");
    }

    /// The CSS parser gives up at 75 open brackets, and ammonia 4.2.0 to 4.2.8
    /// panicked there (RUSTSEC-2026-0756). That cost the message its formatting.
    #[test]
    fn a_style_nested_too_deeply_costs_only_itself() {
        for (open, close) in [("(", ")"), ("calc(", ")"), ("rgb(", ")"), ("[", "]")] {
            for depth in [74, 75, 76, 500, 20_000] {
                let value = format!("{}1px{}", open.repeat(depth), close.repeat(depth));
                for value in [&value, &open.repeat(depth)] {
                    let out = body(&format!(
                        "<p style='width:{value}'>Deep</p><p style='color:red'>After</p>"
                    ));
                    assert!(out.contains(">Deep</p>"), "{open} {depth}");
                    assert!(
                        out.contains(r#"<p style="color:red">After</p>"#),
                        "{open} {depth}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_document_is_complete_and_carries_the_policy() {
        let page = show("<p>Hello</p>").html;
        assert!(page.starts_with("<!DOCTYPE html>"));
        assert!(page.contains(&format!("content=\"{MAIL_CSP}\"")));
        assert!(page.contains("color-scheme:light") && page.contains("background:#fff"));
        assert!(page.contains("<body><p>Hello</p></body>"));
        assert!(!MAIL_CSP.contains("https:"));
    }

    #[test]
    fn plain_text_is_escaped() {
        let page = render_plain("<script>alert('x')</script> & more");
        assert!(page.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt; &amp; more"));
    }

    #[test]
    fn html_becomes_readable_text() {
        let text = html_to_text(
            "<title>T</title><style>p{}</style><p>One &amp; two</p><p>Three&nbsp;four</p>",
        );
        assert_eq!(text.expect("reads"), "One & two\nThree four");
    }

    #[test]
    fn broken_markup_still_renders() {
        assert!(show(&("<div>".repeat(1_500) + "end")).html.contains("end"));
        assert!(show(&"<table><tr><b>".repeat(500)).html.len() > 100);
        assert_eq!(body(""), "");
        assert!(body("\0<p>é</p").contains('é'));
        assert!(!too_deep(
            &"<div><p>one<li>two<br><b>x</b></div><!-- </div> --><a title='a<b'>y</a>"
                .repeat(20_000)
        ));
    }

    #[test]
    fn hostile_nesting_is_refused_quickly() {
        let started = std::time::Instant::now();
        for unit in [
            "<div>",
            "<ul><li>",
            "<div></x>",
            "<div><!--</div>-->",
            "<div title='</div>'>",
            "<div title=\"></div>\">",
            "<div><title></div></title>",
            "<div><table><tr><td></div></table>",
            "<DIV></DIVX>",
        ] {
            let error = render(&unit.repeat(100_000), 1, false, BASE).expect_err(unit);
            assert_eq!(error.code, "html_unreadable");
        }
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    }
}
