//! Local sorting: the user's rules and the built-in ones. Everything here is
//! deterministic, uses only what is on this computer, and gives a reason that
//! reads after "In Clients because …".

use crate::model::{Address, Rule, RuleField, RuleOp};
use crate::text::{domain_of, email_key, local_part, truncate_chars};

/// How often the user must have written to someone before that alone says who
/// they are. Once or twice could be a question to a shop.
const KNOWN_AFTER: u32 = 3;

/// What is known about the newest message a thread is sorted by.
#[derive(Debug, Default, Clone)]
pub(crate) struct Signals {
    pub from: Option<Address>,
    pub recipients: Vec<Address>,
    pub subject: String,
    pub text: String,
    pub list_id: Option<String>,
    pub can_unsubscribe: bool,
    pub has_pdf: bool,
    /// Messages the user has sent to this address, from any account.
    pub written_to: u32,
    pub account_email: String,
}

impl Signals {
    fn sender_key(&self) -> String {
        self.from
            .as_ref()
            .map(|from| email_key(&from.email))
            .unwrap_or_default()
    }
}

pub(crate) fn rule_matches(rule: &Rule, signals: &Signals) -> bool {
    let wanted = rule.value.trim().to_lowercase();
    if !rule.enabled || wanted.is_empty() {
        return false;
    }
    let test = |value: &str| {
        let value = value.trim().to_lowercase();
        match rule.op {
            RuleOp::Is => value == wanted,
            RuleOp::Contains => value.contains(&wanted),
            RuleOp::StartsWith => value.starts_with(&wanted),
            RuleOp::EndsWith => value.ends_with(&wanted),
        }
    };
    let person =
        |address: &Address| test(&address.email) || address.name.as_deref().is_some_and(test);
    match rule.field {
        RuleField::Sender => signals.from.as_ref().is_some_and(person),
        RuleField::SenderDomain => {
            let from = signals.sender_key();
            let wanted_domain = wanted.trim_start_matches('@');
            match rule.op {
                RuleOp::Is => domain_of(&from) == wanted_domain,
                _ => !domain_of(&from).is_empty() && test(domain_of(&from)),
            }
        }
        RuleField::Recipient => signals.recipients.iter().any(person),
        RuleField::Subject => test(&signals.subject),
        RuleField::Body => test(&signals.text),
        RuleField::ListId => signals
            .list_id
            .as_deref()
            .is_some_and(|id| test(id) || test(list_name(id))),
    }
}

pub(crate) fn rule_reason(rule: &Rule) -> String {
    let field = match rule.field {
        RuleField::Sender => "sender",
        RuleField::SenderDomain => "sender's domain",
        RuleField::Recipient => "recipient",
        RuleField::Subject => "subject",
        RuleField::Body => "message text",
        RuleField::ListId => "mailing list",
    };
    let op = match rule.op {
        RuleOp::Is => "is",
        RuleOp::Contains => "contains",
        RuleOp::StartsWith => "starts with",
        RuleOp::EndsWith => "ends with",
    };
    format!(
        "your rule says the {field} {op} \u{201c}{}\u{201d}",
        truncate_chars(rule.value.trim(), 80)
    )
}

/// Built-in suggestions, most convincing first. The first one whose category
/// still exists is used; an empty list leaves the thread unsorted.
pub(crate) fn builtin(signals: &Signals) -> Vec<(&'static str, String)> {
    let from = signals.sender_key();
    if from.is_empty() {
        return Vec::new();
    }
    let (is_reply, subject) = plain_subject(&signals.subject);
    let bulk = signals.list_id.is_some() || signals.can_unsubscribe;
    let automated = is_automated(&from);
    let mut out = Vec::new();

    let known = (!automated).then(|| known_person(signals, &from)).flatten();
    if is_reply {
        out.extend(known.clone());
    }

    let has = |phrases: &[&'static str]| {
        phrases
            .iter()
            .copied()
            .find(|phrase| subject.contains(&format!(" {phrase} ")))
    };
    let numbered = |word: &str| {
        subject
            .split_once(&format!(" {word} "))
            .is_some_and(|(_, rest)| rest.starts_with(|c: char| c.is_ascii_digit()))
    };

    if let Some(phrase) = has(&[
        "payment received",
        "payment confirmation",
        "payment failed",
        "payment due",
        "receipt for",
        "receipt from",
        "your receipt",
        "invoice from",
        "your invoice",
        "refund issued",
        "your statement",
        "statement is ready",
        "tax invoice",
        "payslip",
    ]) {
        out.push((
            "money",
            format!("the subject says \u{201c}{phrase}\u{201d}"),
        ));
    } else if numbered("invoice") {
        out.push(("money", "the subject gives an invoice number".to_owned()));
    } else if !bulk {
        // On their own these words also appear in offers and conversations, so
        // they need support from the sender or a document.
        if let Some(word) = has(&["invoice", "receipt", "refund", "statement", "payment"]) {
            let billing = [
                "billing",
                "invoice",
                "invoices",
                "receipts",
                "payments",
                "accounts",
                "accounting",
            ]
            .contains(&local_part(&from));
            if signals.has_pdf {
                out.push((
                    "money",
                    format!("the subject mentions \u{201c}{word}\u{201d} and a PDF is attached"),
                ));
            } else if billing {
                out.push((
                    "money",
                    format!("it comes from a billing address and mentions \u{201c}{word}\u{201d}"),
                ));
            } else if automated {
                out.push((
                    "money",
                    format!("it is an automatic message that mentions \u{201c}{word}\u{201d}"),
                ));
            }
        }
    }

    if let Some(phrase) = has(&[
        "booking confirmation",
        "booking confirmed",
        "booking reference",
        "reservation confirmation",
        "reservation confirmed",
        "reservation is confirmed",
        "booking is confirmed",
        "flight confirmation",
        "itinerary",
        "boarding pass",
        "e ticket",
        "eticket",
        "check in for your flight",
        "hotel confirmation",
    ]) {
        out.push((
            "travel",
            format!("the subject says \u{201c}{phrase}\u{201d}"),
        ));
    } else if !bulk
        && automated
        && let Some(phrase) = has(&[
            "your booking",
            "your reservation",
            "your flight",
            "your trip",
            "your train",
            "check in",
        ])
    {
        out.push((
            "travel",
            format!("it is an automatic message about \u{201c}{phrase}\u{201d}"),
        ));
    }

    if let Some(phrase) = has(&[
        "has shipped",
        "has been shipped",
        "has been dispatched",
        "on its way",
        "out for delivery",
        "has been delivered",
        "was delivered",
        "tracking number",
        "your parcel",
        "your package",
        "your delivery",
        "order confirmation",
        "order confirmed",
    ]) && (automated || bulk || signals.written_to == 0)
    {
        out.push((
            "updates",
            format!("the subject says \u{201c}{phrase}\u{201d}, as delivery notices do"),
        ));
    }
    if (automated || bulk)
        && let Some(phrase) = has(&[
            "security alert",
            "verification code",
            "security code",
            "verify your",
            "password reset",
            "reset your password",
            "new sign in",
            "new login",
            "confirm your email",
        ])
    {
        out.push((
            "updates",
            format!("it is an account notice that says \u{201c}{phrase}\u{201d}"),
        ));
    }

    out.extend(known);

    if bulk {
        let notifier = ["notifications", "notification", "notify", "alerts", "alert"]
            .contains(&local_part(&from));
        out.push(match &signals.list_id {
            _ if notifier => (
                "updates",
                "it comes from an address that only sends notifications".to_owned(),
            ),
            Some(id) if !list_name(id).is_empty() => (
                "newsletters",
                format!(
                    "it was sent to the mailing list \u{201c}{}\u{201d}",
                    truncate_chars(list_name(id), 60)
                ),
            ),
            _ => (
                "newsletters",
                "it has an unsubscribe link, as mail to a list of subscribers does".to_owned(),
            ),
        });
    } else if automated {
        out.push((
            "updates",
            "it comes from an automatic address that does not take replies".to_owned(),
        ));
    }
    out
}

/// Someone the user writes to. A company domain suggests work and a personal
/// mail service suggests a personal contact. Colleagues are left alone.
fn known_person(signals: &Signals, from: &str) -> Option<(&'static str, String)> {
    let times = signals.written_to;
    if times < KNOWN_AFTER {
        return None;
    }
    let account = email_key(&signals.account_email);
    if is_personal_domain(domain_of(from)) {
        return Some((
            "personal",
            format!("you have written to this sender {times} times at a personal address"),
        ));
    }
    if domain_of(from) == domain_of(&account) {
        return None;
    }
    Some((
        "clients",
        format!("you have written to this sender {times} times"),
    ))
}

/// Addresses that machines send from.
pub(crate) fn is_automated(email: &str) -> bool {
    let local: String = local_part(email)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    ["noreply", "donotreply", "dontreply", "nepasrepondre"]
        .iter()
        .any(|word| local.contains(word))
        || [
            "notifications",
            "notification",
            "notify",
            "alerts",
            "alert",
            "mailerdaemon",
            "postmaster",
            "automated",
            "bounce",
            "bounces",
        ]
        .contains(&local.as_str())
}

fn is_personal_domain(domain: &str) -> bool {
    [
        "gmail.com",
        "googlemail.com",
        "outlook.com",
        "hotmail.com",
        "live.com",
        "msn.com",
        "icloud.com",
        "me.com",
        "mac.com",
        "yahoo.com",
        "ymail.com",
        "aol.com",
        "proton.me",
        "protonmail.com",
        "pm.me",
        "gmx.com",
        "gmx.net",
        "gmx.de",
        "web.de",
        "fastmail.com",
        "hey.com",
        "zohomail.com",
        "mail.com",
        "tutanota.com",
        "tuta.com",
    ]
    .contains(&domain)
        || ["yahoo.", "hotmail.", "outlook.", "live."]
            .iter()
            .any(|start| domain.starts_with(start))
}

/// "Weekly news <news.list.example>" names the list twice; the part in
/// brackets is the identifier.
fn list_name(id: &str) -> &str {
    match id.split_once('<') {
        Some((_, rest)) => rest.split('>').next().unwrap_or_default().trim(),
        None => id.trim(),
    }
}

/// The subject as lower-case words with a space at both ends, and whether it
/// started with a reply or forward prefix.
fn plain_subject(subject: &str) -> (bool, String) {
    let mut rest = subject.trim();
    let mut is_reply = false;
    while let Some((prefix, after)) = rest.split_once(':') {
        let prefix = prefix.trim().to_lowercase();
        if !["re", "fw", "fwd", "aw", "wg", "sv", "tr", "rv"].contains(&prefix.as_str()) {
            break;
        }
        is_reply = true;
        rest = after.trim_start();
    }
    let mut words = String::from(" ");
    for word in rest
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        words.push_str(word);
        words.push(' ');
    }
    (is_reply, words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail(from: &str, subject: &str) -> Signals {
        Signals {
            from: Some(Address {
                name: None,
                email: from.into(),
            }),
            subject: subject.into(),
            account_email: "me@studio.example".into(),
            ..Signals::default()
        }
    }

    fn top(signals: &Signals) -> Option<(&'static str, String)> {
        builtin(signals).into_iter().next()
    }

    fn category(signals: &Signals) -> &'static str {
        top(signals).map_or("unsorted", |(category, _)| category)
    }

    #[test]
    fn subjects_decide_money_travel_and_deliveries() {
        for (subject, expected) in [
            ("Invoice #2041", "money"),
            ("Invoice 2041 for March", "money"),
            ("Your receipt from Example Cafe", "money"),
            ("Booking confirmation: Hotel Example", "travel"),
            ("Your boarding pass", "travel"),
            ("Your order has shipped", "updates"),
            ("Re: lunch?", "unsorted"),
            ("Invoicing software compared", "unsorted"),
        ] {
            assert_eq!(
                category(&mail("hello@shop.example", subject)),
                expected,
                "{subject}"
            );
        }
    }

    #[test]
    fn weak_words_need_support() {
        let mut signals = mail("sam@shop.example", "About the payment");
        assert_eq!(category(&signals), "unsorted");
        signals.has_pdf = true;
        assert_eq!(category(&signals), "money");
        assert_eq!(
            category(&mail("billing@shop.example", "About the payment")),
            "money"
        );
        let mut offer = mail("news@shop.example", "Never chase a payment again");
        offer.can_unsubscribe = true;
        assert_eq!(category(&offer), "newsletters");
    }

    #[test]
    fn lists_and_machines_are_told_apart() {
        let mut news = mail("noreply@press.example", "This week in tea");
        news.list_id = Some("Tea weekly <tea.press.example>".into());
        let (category_id, reason) = top(&news).expect("sorts");
        assert_eq!(category_id, "newsletters");
        assert_eq!(
            reason,
            "it was sent to the mailing list “tea.press.example”"
        );

        assert_eq!(category(&mail("no-reply@bank.example", "Hello")), "updates");
        let mut notice = mail("notifications@code.example", "A new comment");
        notice.list_id = Some("<repo.code.example>".into());
        assert_eq!(category(&notice), "updates");
    }

    #[test]
    fn history_tells_clients_from_friends_and_colleagues() {
        let mut client = mail("anna@client.example", "Next steps");
        client.written_to = 14;
        assert_eq!(
            top(&client),
            Some(("clients", "you have written to this sender 14 times".into()))
        );
        let mut friend = mail("kim@gmail.com", "Dinner");
        friend.written_to = 5;
        assert_eq!(category(&friend), "personal");
        let mut colleague = mail("lee@studio.example", "Standup");
        colleague.written_to = 50;
        assert_eq!(category(&colleague), "unsorted");
        client.written_to = 2;
        assert_eq!(category(&client), "unsorted");
    }

    #[test]
    fn a_conversation_about_an_invoice_stays_with_the_client() {
        let mut client = mail("anna@client.example", "Re: Invoice 2041");
        client.written_to = 6;
        assert_eq!(category(&client), "clients");
        client.subject = "Invoice 2041".into();
        assert_eq!(category(&client), "money");
    }

    #[test]
    fn nothing_convincing_means_unsorted() {
        assert!(builtin(&mail("someone@new.example", "Hello")).is_empty());
        assert!(builtin(&Signals::default()).is_empty());
    }

    #[test]
    fn rules_match_every_field() {
        let mut signals = mail("Anna@Client.example", "Project Alder");
        signals.from = Some(Address {
            name: Some("Anna Berg".into()),
            email: "Anna@Client.example".into(),
        });
        signals.recipients = vec![Address {
            name: None,
            email: "team@studio.example".into(),
        }];
        signals.text = "The lease is attached.".into();
        signals.list_id = Some("Alder <alder.client.example>".into());
        let rule = |field, op, value: &str| Rule {
            id: 1,
            field,
            op,
            value: value.into(),
            category_id: "clients".into(),
            enabled: true,
            position: 0,
        };
        for (field, op, value, expected) in [
            (RuleField::Sender, RuleOp::Is, "anna@client.example", true),
            (RuleField::Sender, RuleOp::Contains, "berg", true),
            (RuleField::Sender, RuleOp::Is, "anna", false),
            (RuleField::SenderDomain, RuleOp::Is, "@client.example", true),
            (RuleField::SenderDomain, RuleOp::Is, "example", false),
            (RuleField::SenderDomain, RuleOp::EndsWith, ".example", true),
            (RuleField::Recipient, RuleOp::StartsWith, "team@", true),
            (RuleField::Subject, RuleOp::StartsWith, "project", true),
            (RuleField::Body, RuleOp::Contains, "LEASE", true),
            (RuleField::ListId, RuleOp::Is, "alder.client.example", true),
            (RuleField::Subject, RuleOp::Contains, "  ", false),
        ] {
            assert_eq!(
                rule_matches(&rule(field, op, value), &signals),
                expected,
                "{field:?} {op:?} {value}"
            );
        }
        let mut off = rule(RuleField::Subject, RuleOp::Contains, "alder");
        off.enabled = false;
        assert!(!rule_matches(&off, &signals));
        assert_eq!(
            rule_reason(&rule(RuleField::Sender, RuleOp::Is, "anna@client.example")),
            "your rule says the sender is “anna@client.example”"
        );
    }
}
