//! Decides whether one-click unsubscribe headers can be trusted.
//!
//! RFC 8058 wants both headers covered by a valid DKIM signature. Checking the
//! signature takes DNS, so the result comes from the Authentication-Results
//! header that the user's own provider adds on delivery. Anyone can write such
//! a header into a message, so it counts only when it names the provider the
//! message was fetched from. RFC 8601, section 5, has providers remove copies
//! that arrive bearing their own name. Unknown servers are never believed.

use mail_parser::Headers;
use sortwren_core::model::{MailProvider, ServerConfig, TlsMode};

use crate::presets::provider_for_host;

/// The provider whose verdicts count for the current connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Verifier(MailProvider);

impl Verifier {
    pub fn for_server(server: &ServerConfig) -> Option<Self> {
        let provider = provider_for_host(&server.host)?;
        // Only a bridge set up as such, not any server on this computer.
        if provider == MailProvider::Proton && server.tls != TlsMode::Loopback {
            return None;
        }
        Some(Self(provider))
    }

    fn wrote(self, authserv_id: Option<&str>) -> bool {
        let domains: &[&str] = match self.0 {
            MailProvider::Gmail => &["google.com"],
            // Microsoft leaves the name out, and renames headers that arrive
            // with the message to Authentication-Results-Original.
            MailProvider::Outlook => {
                return match authserv_id {
                    None => true,
                    Some(id) => within(id, "outlook.com") || within(id, "microsoft.com"),
                };
            }
            MailProvider::Icloud => &["icloud.com"],
            MailProvider::Yahoo | MailProvider::Aol => &["yahoo.com", "aol.com"],
            MailProvider::Fastmail => &["messagingengine.com", "fastmail.com"],
            MailProvider::Proton => &["protonmail.ch", "proton.me", "protonmail.com"],
            MailProvider::Zoho => &["zohomail.com", "zoho.com", "zohomail.eu", "zohomail.in"],
            MailProvider::Gmx => &["gmx.net", "gmx.com"],
            MailProvider::Custom => &[],
        };
        authserv_id.is_some_and(|id| domains.iter().any(|domain| within(id, domain)))
    }
}

fn within(name: &str, domain: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    name == domain
        || name
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

/// True when the message carries exactly one of each header, asks for
/// one-click, offers an HTTPS address, and a passing signature covers both.
pub(crate) fn one_click_is_authentic(headers: &Headers<'_>, verifier: Option<Verifier>) -> bool {
    let Some(verifier) = verifier else {
        return false;
    };
    let raw = |name: &'static str| {
        headers
            .all(name)
            .map(|header| unfold(header.raw_value()))
            .collect::<Vec<_>>()
    };
    // A signature covers the last copy of a header, so a second one added in
    // front could be shown instead of the signed one.
    let (targets, posts) = (raw("List-Unsubscribe"), raw("List-Unsubscribe-Post"));
    let ([target], [post]) = (targets.as_slice(), posts.as_slice()) else {
        return false;
    };
    if !post
        .trim()
        .eq_ignore_ascii_case("List-Unsubscribe=One-Click")
        || !target.to_ascii_lowercase().contains("<https://")
    {
        return false;
    }

    // Only the first unbroken run was added at delivery.
    let results: Vec<String> = headers
        .iter()
        .skip_while(|header| !is_results(header.raw_name()))
        .take_while(|header| is_results(header.raw_name()))
        .map(|header| unfold(header.raw_value()))
        .collect();
    let passes: Vec<Pass> = results
        .iter()
        .filter_map(|value| parse_results(value))
        .filter(|results| verifier.wrote(results.authserv_id.as_deref()))
        .flat_map(|results| results.passes)
        .collect();
    let signatures: Vec<Signature> = raw("DKIM-Signature")
        .iter()
        .filter_map(|value| Signature::parse(value))
        .collect();

    passes.iter().any(|pass| {
        let mut candidates = signatures
            .iter()
            .filter(|signature| pass.is_about(signature))
            .peekable();
        // The verdict may fit several signatures; then all must qualify.
        candidates.peek().is_some() && candidates.all(|signature| signature.covers_unsubscribe)
    })
}

fn is_results(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case("Authentication-Results")
}

fn unfold(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw)
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n'))
        .collect::<String>()
        .trim()
        .to_owned()
}

struct Signature {
    domain: String,
    value: String,
    covers_unsubscribe: bool,
}

impl Signature {
    fn parse(header: &str) -> Option<Self> {
        let mut domain = None;
        let mut value = None;
        let mut signed = Vec::new();
        for tag in header.split(';') {
            let Some((name, content)) = tag.split_once('=') else {
                continue;
            };
            let content: String = content.chars().filter(|c| !c.is_whitespace()).collect();
            match name.trim() {
                "d" => domain = Some(content.to_ascii_lowercase()),
                "b" => value = Some(content),
                "h" => {
                    signed = content
                        .split(':')
                        .map(str::to_ascii_lowercase)
                        .collect::<Vec<_>>();
                }
                _ => {}
            }
        }
        let signs = |name: &str| signed.iter().any(|header| header == name);
        Some(Self {
            domain: domain.filter(|domain| !domain.is_empty())?,
            value: value?,
            covers_unsubscribe: signs("list-unsubscribe") && signs("list-unsubscribe-post"),
        })
    }
}

/// One `dkim=pass` verdict.
struct Pass {
    domain: String,
    value_prefix: Option<String>,
}

impl Pass {
    fn is_about(&self, signature: &Signature) -> bool {
        within(&self.domain, &signature.domain)
            && self
                .value_prefix
                .as_ref()
                .is_none_or(|prefix| signature.value.starts_with(prefix.as_str()))
    }
}

struct Results {
    authserv_id: Option<String>,
    passes: Vec<Pass>,
}

fn parse_results(value: &str) -> Option<Results> {
    let clauses = clauses(value)?;
    let mut clauses = clauses.iter();
    let mut first = Some(clauses.next()?);
    // "mx.example.com 1" is a name and a version. A first clause that is
    // already a verdict means the name was left out.
    let authserv_id = match first {
        Some(words) if words.first().is_some_and(|word| !word.contains('=')) => {
            first = None;
            words.first().cloned()
        }
        _ => None,
    };
    let mut passes = Vec::new();
    for words in first.into_iter().chain(clauses) {
        let Some((method, result)) = words.first().and_then(|word| word.split_once('=')) else {
            continue;
        };
        let method = method.split('/').next().unwrap_or_default();
        if !method.eq_ignore_ascii_case("dkim") || !result.eq_ignore_ascii_case("pass") {
            continue;
        }
        let property = |name: &str| {
            words.iter().find_map(|word| {
                let (key, value) = word.split_once('=')?;
                key.eq_ignore_ascii_case(name).then(|| value.to_owned())
            })
        };
        let domain = property("header.d").or_else(|| {
            property("header.i").and_then(|id| id.rsplit_once('@').map(|(_, d)| d.to_owned()))
        });
        if let Some(domain) = domain.filter(|domain| !domain.is_empty()) {
            passes.push(Pass {
                domain: domain.to_ascii_lowercase(),
                value_prefix: property("header.b").filter(|prefix| !prefix.is_empty()),
            });
        }
    }
    Some(Results {
        authserv_id,
        passes,
    })
}

/// Splits a header into clauses of words. Senders control some of the text in
/// comments and quoted strings, so neither may end a clause or start one.
/// Returns nothing if either is left open.
fn clauses(value: &str) -> Option<Vec<Vec<String>>> {
    let mut clauses = vec![Vec::new()];
    let mut word = String::new();
    let mut depth = 0u32;
    let mut quoted = false;
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' && (quoted || depth > 0) {
            let escaped = chars.next()?;
            if quoted {
                word.push(escaped);
            }
            continue;
        }
        if quoted {
            if c == '"' {
                quoted = false;
            } else {
                word.push(c);
            }
            continue;
        }
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            ')' => return None,
            _ if depth > 0 => {}
            '"' => quoted = true,
            ';' => {
                let clause = clauses.last_mut()?;
                if !word.is_empty() {
                    clause.push(std::mem::take(&mut word));
                }
                clauses.push(Vec::new());
            }
            c if c.is_whitespace() => {
                if !word.is_empty() {
                    clauses.last_mut()?.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if quoted || depth > 0 {
        return None;
    }
    if !word.is_empty() {
        clauses.last_mut()?.push(word);
    }
    Some(clauses)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GMAIL: Option<Verifier> = Some(Verifier(MailProvider::Gmail));
    const RESULTS: &str = "Authentication-Results: mx.google.com;\r\n dkim=pass header.i=@news.example header.s=s1 header.b=AbCd12;\r\n spf=pass (google.com: domain of a@news.example designates 192.0.2.1) smtp.mailfrom=a@news.example\r\n";
    const SIGNATURE: &str = "DKIM-Signature: v=1; a=rsa-sha256; d=news.example; s=s1;\r\n h=From:Subject:List-Unsubscribe:\r\n List-Unsubscribe-Post; bh=xyz=; b=AbCd12\r\n 34567=\r\n";
    const LIST: &str = "List-Unsubscribe: <mailto:u@news.example>, <https://news.example/u/1>\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n";

    fn check(parts: &[&str], verifier: Option<Verifier>) -> bool {
        let raw = format!("{}From: a@news.example\r\n\r\nHello\r\n", parts.concat());
        let message = mail_parser::MessageParser::new().parse(&raw).unwrap();
        one_click_is_authentic(&message.headers(), verifier)
    }

    #[test]
    fn a_covering_signature_that_passed_is_accepted() {
        assert!(check(&[RESULTS, SIGNATURE, LIST], GMAIL));
    }

    #[test]
    fn microsoft_results_have_no_name() {
        let results = "Authentication-Results: spf=pass (sender IP is 192.0.2.1)\r\n smtp.mailfrom=news.example; dkim=pass (signature was verified)\r\n header.d=news.example;dmarc=pass action=none\r\n";
        let outlook = Some(Verifier(MailProvider::Outlook));
        assert!(check(&[results, SIGNATURE, LIST], outlook));
        assert!(!check(&[results, SIGNATURE, LIST], GMAIL));
    }

    #[test]
    fn verdicts_from_anyone_else_are_ignored() {
        assert!(!check(&[RESULTS, SIGNATURE, LIST], None));
        let fastmail = Some(Verifier(MailProvider::Fastmail));
        assert!(!check(&[RESULTS, SIGNATURE, LIST], fastmail));
        for name in ["mx.google.com.evil.example", "evilgoogle.com"] {
            let forged = RESULTS.replace("mx.google.com", name);
            assert!(!check(&[&forged, SIGNATURE, LIST], GMAIL), "{name}");
        }
    }

    #[test]
    fn a_copy_further_down_does_not_count() {
        let real = "Authentication-Results: mx.google.com; dkim=fail header.i=@news.example\r\nReceived: by mx.google.com; Mon, 1 Jan 2024 00:00:00 +0000\r\n";
        assert!(!check(&[real, RESULTS, SIGNATURE, LIST], GMAIL));
    }

    #[test]
    fn failed_or_missing_signatures_are_refused() {
        let failed = RESULTS.replace("dkim=pass", "dkim=fail");
        assert!(!check(&[&failed, SIGNATURE, LIST], GMAIL));
        assert!(!check(&[SIGNATURE, LIST], GMAIL));
        assert!(!check(&[RESULTS, LIST], GMAIL));
        let other = RESULTS.replace("@news.example header.s", "@other.example header.s");
        assert!(!check(&[&other, SIGNATURE, LIST], GMAIL));
    }

    #[test]
    fn both_headers_must_be_signed() {
        let partial = SIGNATURE.replace("List-Unsubscribe-Post", "Date");
        assert!(!check(&[RESULTS, &partial, LIST], GMAIL));
        // A second signature covers them, but the verdict was about the first.
        let covering = SIGNATURE.replace("AbCd12", "Zz9988");
        assert!(!check(&[RESULTS, &partial, &covering, LIST], GMAIL));
        assert!(check(&[RESULTS, SIGNATURE, &covering, LIST], GMAIL));
    }

    #[test]
    fn doubled_or_incomplete_headers_are_refused() {
        let extra = "List-Unsubscribe: <https://evil.example/>\r\n";
        assert!(!check(&[RESULTS, SIGNATURE, extra, LIST], GMAIL));
        let mail_only = LIST.replace("<https://news.example/u/1>", "<http://news.example/u/1>");
        assert!(!check(&[RESULTS, SIGNATURE, &mail_only], GMAIL));
        let no_post = "List-Unsubscribe: <https://news.example/u/1>\r\n";
        assert!(!check(&[RESULTS, SIGNATURE, no_post], GMAIL));
    }

    #[test]
    fn text_a_sender_controls_cannot_pose_as_a_verdict() {
        for injected in [
            "spf=pass (domain of x; dkim=pass header.d=news.example) smtp.mailfrom=x",
            "spf=pass smtp.mailfrom=\"x; dkim=pass header.d=news.example\"@evil.example",
            "spf=pass (open \\) ; dkim=pass header.d=news.example",
            "spf=pass smtp.mailfrom=\"open; dkim=pass header.d=news.example",
        ] {
            let results = format!("Authentication-Results: mx.google.com; {injected}\r\n");
            assert!(!check(&[&results, SIGNATURE, LIST], GMAIL), "{injected}");
        }
    }

    #[test]
    fn only_known_providers_get_a_verifier() {
        let server = |host: &str, tls| ServerConfig {
            host: host.into(),
            port: 993,
            tls,
        };
        assert!(Verifier::for_server(&server("imap.gmail.com", TlsMode::Implicit)).is_some());
        assert!(Verifier::for_server(&server("mail.example.com", TlsMode::Implicit)).is_none());
        assert!(Verifier::for_server(&server("localhost", TlsMode::Implicit)).is_none());
        assert!(Verifier::for_server(&server("localhost", TlsMode::Loopback)).is_some());
    }
}
