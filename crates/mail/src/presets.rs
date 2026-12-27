//! Server settings and sign-in rules for each provider.

use sortwren_core::model::{AuthKind, MailProvider, ProviderPreset, ServerConfig, TlsMode};

fn server(host: &str, port: u16, tls: TlsMode) -> ServerConfig {
    ServerConfig {
        host: host.into(),
        port,
        tls,
    }
}

/// Every provider the setup screen offers, in the order to show them.
pub fn presets() -> Vec<ProviderPreset> {
    use AuthKind::{Oauth, Password};
    use TlsMode::{Implicit, Loopback, Starttls};

    let preset = |provider,
                  name: &str,
                  imap: ServerConfig,
                  smtp: ServerConfig,
                  auth: &[AuthKind],
                  instructions: &str,
                  help_url: &str| ProviderPreset {
        provider,
        name: name.into(),
        imap: Some(imap),
        smtp: Some(smtp),
        auth: auth.to_vec(),
        instructions: instructions.into(),
        help_url: Some(help_url.into()),
    };

    vec![
        preset(
            MailProvider::Gmail,
            "Gmail",
            server("imap.gmail.com", 993, Implicit),
            server("smtp.gmail.com", 465, Implicit),
            &[Oauth, Password],
            "Sign in with Google in your browser. To use an app password instead, turn on 2-Step Verification, create an app password in your Google Account, and paste it here.",
            "https://support.google.com/accounts/answer/185833",
        ),
        preset(
            MailProvider::Outlook,
            "Outlook",
            server("outlook.office365.com", 993, Implicit),
            server("smtp-mail.outlook.com", 587, Starttls),
            &[Oauth],
            "On Outlook.com, first turn on IMAP in Settings, Mail, Forwarding and IMAP, then sign in with Microsoft in your browser. A work or school account may need your administrator to approve the app.",
            "https://support.microsoft.com/en-us/office/pop-imap-and-smtp-settings-for-outlook-com-d088b986-291d-42b8-9564-9c414e2aa040",
        ),
        preset(
            MailProvider::Icloud,
            "iCloud Mail",
            server("imap.mail.me.com", 993, Implicit),
            server("smtp.mail.me.com", 587, Starttls),
            &[Password],
            "Create an app-specific password in your Apple Account and paste it here. Two-factor authentication must be on.",
            "https://support.apple.com/en-us/102654",
        ),
        preset(
            MailProvider::Yahoo,
            "Yahoo Mail",
            server("imap.mail.yahoo.com", 993, Implicit),
            server("smtp.mail.yahoo.com", 465, Implicit),
            &[Password],
            "Create an app password in your Yahoo account security settings and paste it here. Your normal password will not work.",
            "https://help.yahoo.com/kb/SLN4075.html",
        ),
        preset(
            MailProvider::Aol,
            "AOL Mail",
            server("imap.aol.com", 993, Implicit),
            server("smtp.aol.com", 465, Implicit),
            &[Password],
            "Create an app password in your AOL account security settings and paste it here. Your normal password will not work.",
            "https://help.aol.com/articles/create-and-manage-app-password",
        ),
        preset(
            MailProvider::Fastmail,
            "Fastmail",
            server("imap.fastmail.com", 993, Implicit),
            server("smtp.fastmail.com", 465, Implicit),
            &[Password],
            "Create an app password in Fastmail's settings and paste it here. Basic plans do not include IMAP, so they cannot connect.",
            "https://www.fastmail.com/help/articles/1500000278342",
        ),
        preset(
            MailProvider::Proton,
            "Proton Mail",
            server("127.0.0.1", 1143, Loopback),
            server("127.0.0.1", 1025, Loopback),
            &[Password],
            "Install Proton Mail Bridge (needs a paid Proton plan), keep it running with STARTTLS selected, and copy the username, password and ports from its mailbox details. Your Proton password will not work here.",
            "https://proton.me/support/imap-smtp-and-pop3-setup",
        ),
        preset(
            MailProvider::Zoho,
            "Zoho Mail",
            server("imap.zoho.com", 993, Implicit),
            server("smtp.zoho.com", 465, Implicit),
            &[Password],
            "Turn on IMAP access in Zoho Mail settings, then enter your password, or an application-specific password if you use two-factor authentication. Paid organisations use imappro.zoho.com and smtppro.zoho.com.",
            "https://www.zoho.com/mail/help/imap-access.html",
        ),
        preset(
            MailProvider::Gmx,
            "GMX",
            server("imap.gmx.com", 993, Implicit),
            server("mail.gmx.com", 465, Implicit),
            &[Password],
            "In GMX, open Settings, POP3 & IMAP, and tick the box that allows access by external programs. Then enter your password, or an app-specific password if you use two-factor authentication.",
            "https://support.gmx.com/pop-imap/toggle.html",
        ),
        custom_preset(),
    ]
}

fn custom_preset() -> ProviderPreset {
    ProviderPreset {
        provider: MailProvider::Custom,
        name: "Other (IMAP and SMTP)".into(),
        imap: None,
        smtp: None,
        auth: vec![AuthKind::Password],
        instructions: "Enter the IMAP and SMTP server names, ports and password from your mail provider. Many providers list them under a heading such as mail app or email client setup.".into(),
        help_url: None,
    }
}

/// The preset for one address, with servers adjusted where a provider runs
/// several: work accounts at Microsoft, and GMX addresses outside gmx.com.
pub fn preset_for(provider: MailProvider, email: &str) -> ProviderPreset {
    let mut preset = presets()
        .into_iter()
        .find(|preset| preset.provider == provider)
        .unwrap_or_else(custom_preset);
    match provider {
        MailProvider::Gmx if !matches!(domain_of(email).as_str(), "" | "gmx.com" | "gmx.us") => {
            preset.imap = Some(server("imap.gmx.net", 993, TlsMode::Implicit));
            preset.smtp = Some(server("mail.gmx.net", 465, TlsMode::Implicit));
        }
        MailProvider::Outlook
            if email.contains('@') && provider_for_email(email) != MailProvider::Outlook =>
        {
            preset.smtp = Some(server("smtp.office365.com", 587, TlsMode::Starttls));
        }
        _ => {}
    }
    preset
}

/// Guesses the provider from the address. A company domain hosted by Google
/// or Microsoft cannot be told from the address, so it comes back as `Custom`.
pub fn provider_for_email(email: &str) -> MailProvider {
    let domain = domain_of(email);
    let brand = domain.split('.').next().unwrap_or_default();
    match domain.as_str() {
        "gmail.com" | "googlemail.com" => MailProvider::Gmail,
        "msn.com" | "passport.com" => MailProvider::Outlook,
        "icloud.com" | "me.com" | "mac.com" => MailProvider::Icloud,
        // A separate company with its own servers.
        "yahoo.co.jp" | "ymail.ne.jp" => MailProvider::Custom,
        "ymail.com" | "rocketmail.com" => MailProvider::Yahoo,
        "aim.com" => MailProvider::Aol,
        "fastmail.com"
        | "fastmail.fm"
        | "fastmail.net"
        | "fastmail.org"
        | "messagingengine.com"
        | "sent.com" => MailProvider::Fastmail,
        "proton.me" | "protonmail.com" | "protonmail.ch" | "pm.me" => MailProvider::Proton,
        "zohomail.com" | "zohomail.eu" | "zohomail.in" => MailProvider::Zoho,
        _ if !is_brand_domain(&domain, brand) => MailProvider::Custom,
        _ => match brand {
            "outlook" | "hotmail" | "live" => MailProvider::Outlook,
            "yahoo" => MailProvider::Yahoo,
            "aol" => MailProvider::Aol,
            "zoho" => MailProvider::Zoho,
            "gmx" => MailProvider::Gmx,
            _ => MailProvider::Custom,
        },
    }
}

/// True for `brand.com`, `brand.de` and `brand.co.uk`, but not for a longer
/// domain that merely starts with the brand, such as `live.example.com`.
fn is_brand_domain(domain: &str, brand: &str) -> bool {
    let rest: Vec<&str> = domain
        .strip_prefix(brand)
        .unwrap_or_default()
        .trim_start_matches('.')
        .split('.')
        .collect();
    match rest.as_slice() {
        [tld] => !tld.is_empty(),
        [second, tld] => matches!(*second, "co" | "com") && tld.len() == 2,
        _ => false,
    }
}

fn domain_of(email: &str) -> String {
    email
        .trim()
        .rsplit_once('@')
        .map(|(_, domain)| domain.trim_end_matches(['>', '.']).to_ascii_lowercase())
        .unwrap_or_default()
}

/// The provider behind a server name, for choosing advice and quirks.
pub(crate) fn provider_for_host(host: &str) -> Option<MailProvider> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let within = |domain: &str| {
        host == domain
            || host
                .strip_suffix(domain)
                .is_some_and(|rest| rest.ends_with('.'))
    };
    if within("gmail.com") || within("googlemail.com") {
        Some(MailProvider::Gmail)
    } else if within("office365.com") || within("outlook.com") {
        Some(MailProvider::Outlook)
    } else if within("mail.me.com") || within("icloud.com") {
        Some(MailProvider::Icloud)
    } else if within("yahoo.com") {
        Some(MailProvider::Yahoo)
    } else if within("aol.com") {
        Some(MailProvider::Aol)
    } else if within("fastmail.com") || within("messagingengine.com") {
        Some(MailProvider::Fastmail)
    } else if crate::tls::is_loopback_host(&host) {
        Some(MailProvider::Proton)
    } else if ["zoho.com", "zoho.eu", "zoho.in", "zoho.com.au", "zoho.jp"]
        .iter()
        .any(|domain| within(domain))
    {
        Some(MailProvider::Zoho)
    } else if within("gmx.com") || within("gmx.net") {
        Some(MailProvider::Gmx)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(provider: MailProvider) -> ProviderPreset {
        presets()
            .into_iter()
            .find(|preset| preset.provider == provider)
            .expect("preset")
    }

    #[test]
    fn sign_in_methods_follow_provider_rules() {
        assert_eq!(
            preset(MailProvider::Gmail).auth,
            [AuthKind::Oauth, AuthKind::Password]
        );
        assert_eq!(preset(MailProvider::Outlook).auth, [AuthKind::Oauth]);
        for provider in [
            MailProvider::Icloud,
            MailProvider::Yahoo,
            MailProvider::Aol,
            MailProvider::Fastmail,
            MailProvider::Proton,
            MailProvider::Zoho,
            MailProvider::Gmx,
            MailProvider::Custom,
        ] {
            assert_eq!(preset(provider).auth, [AuthKind::Password], "{provider:?}");
        }
    }

    #[test]
    fn every_provider_is_complete_and_only_proton_relaxes_tls() {
        let all = presets();
        assert_eq!(all.len(), 10);
        for preset in all {
            assert!(!preset.instructions.is_empty());
            if preset.provider == MailProvider::Custom {
                assert!(preset.imap.is_none() && preset.smtp.is_none());
                continue;
            }
            assert!(
                preset
                    .help_url
                    .is_some_and(|url| url.starts_with("https://"))
            );
            for server in [preset.imap, preset.smtp].into_iter().flatten() {
                assert_eq!(
                    server.tls == TlsMode::Loopback,
                    preset.provider == MailProvider::Proton
                );
            }
        }
    }

    #[test]
    fn recognises_addresses() {
        for (email, provider) in [
            ("ada@gmail.com", MailProvider::Gmail),
            (" Ada@GoogleMail.com ", MailProvider::Gmail),
            ("a@hotmail.co.uk", MailProvider::Outlook),
            ("a@live.com.au", MailProvider::Outlook),
            ("a@me.com", MailProvider::Icloud),
            ("a@yahoo.fr", MailProvider::Yahoo),
            ("a@yahoo.co.jp", MailProvider::Custom),
            ("a@aol.com", MailProvider::Aol),
            ("a@fastmail.fm", MailProvider::Fastmail),
            ("a@pm.me", MailProvider::Proton),
            ("a@zoho.eu", MailProvider::Zoho),
            ("a@gmx.de", MailProvider::Gmx),
            ("a@live.studio.example", MailProvider::Custom),
            ("a@notgmail.com", MailProvider::Custom),
            ("not an address", MailProvider::Custom),
            ("", MailProvider::Custom),
            ("a@", MailProvider::Custom),
        ] {
            assert_eq!(provider_for_email(email), provider, "{email}");
        }
    }

    #[test]
    fn servers_follow_the_address_where_a_provider_runs_several() {
        let imap = |provider, email| preset_for(provider, email).imap.map(|s| s.host);
        let smtp = |provider, email| preset_for(provider, email).smtp.map(|s| s.host);
        let gmx = MailProvider::Gmx;
        assert_eq!(imap(gmx, "a@gmx.com").as_deref(), Some("imap.gmx.com"));
        assert_eq!(imap(gmx, "a@gmx.de").as_deref(), Some("imap.gmx.net"));
        let outlook = MailProvider::Outlook;
        assert_eq!(
            smtp(outlook, "a@hotmail.com").as_deref(),
            Some("smtp-mail.outlook.com")
        );
        assert_eq!(
            smtp(outlook, "a@studio.example").as_deref(),
            Some("smtp.office365.com")
        );
        assert_eq!(imap(MailProvider::Custom, "a@studio.example"), None);
    }

    #[test]
    fn hosts_map_to_providers_without_matching_lookalikes() {
        assert_eq!(
            provider_for_host("IMAP.gmail.com"),
            Some(MailProvider::Gmail)
        );
        assert_eq!(
            provider_for_host("smtp-mail.outlook.com"),
            Some(MailProvider::Outlook)
        );
        assert_eq!(provider_for_host("localhost"), Some(MailProvider::Proton));
        assert_eq!(provider_for_host("evilgmail.com"), None);
        assert_eq!(provider_for_host("gmail.com.example"), None);
    }
}
