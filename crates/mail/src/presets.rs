//! Server settings and sign-in rules for each provider.

use sortwren_core::model::{
    AuthKind, MailProvider, PasswordPage, ProviderPreset, ServerConfig, SignInMethod, TlsMode,
};

fn server(host: &str, port: u16, tls: TlsMode) -> ServerConfig {
    ServerConfig {
        host: host.into(),
        port,
        tls,
    }
}

/// Every provider the setup screen offers, in the order to show them.
pub fn presets() -> Vec<ProviderPreset> {
    use TlsMode::{Implicit, Loopback, Starttls};

    let preset = |provider,
                  name: &str,
                  imap: ServerConfig,
                  smtp: ServerConfig,
                  sign_in: Vec<SignInMethod>| ProviderPreset {
        provider,
        name: name.into(),
        imap: Some(imap),
        smtp: Some(smtp),
        sign_in,
    };

    vec![
        preset(
            MailProvider::Gmail,
            "Gmail or Google Workspace",
            server("imap.gmail.com", 993, Implicit),
            server("smtp.gmail.com", 465, Implicit),
            vec![
                browser(
                    "Sign in with Google in your browser, and allow Sortwren to use your mail.",
                    None,
                ),
                password(
                    "Create an app password in your Google Account. 2-Step Verification must be on. Google may not offer one if your account belongs to an organisation, uses only security keys, or has Advanced Protection.",
                    Some((
                        "Google Account",
                        "https://myaccount.google.com/apppasswords",
                    )),
                    Some("https://support.google.com/accounts/answer/185833"),
                ),
            ],
        ),
        preset(
            MailProvider::Outlook,
            "Outlook or Microsoft 365",
            server("outlook.office365.com", 993, Implicit),
            server("smtp-mail.outlook.com", 587, Starttls),
            vec![browser(
                "On Outlook.com, turn on IMAP in Settings, Mail, Forwarding and IMAP. A work or school account may need your administrator to approve the app.",
                Some(
                    "https://support.microsoft.com/en-us/outlook/pop-imap-and-smtp-settings-for-outlook-com",
                ),
            )],
        ),
        preset(
            MailProvider::Icloud,
            "iCloud Mail",
            server("imap.mail.me.com", 993, Implicit),
            server("smtp.mail.me.com", 587, Starttls),
            vec![password(
                "In your Apple Account, under Sign-In and Security, choose App-Specific Passwords and create one. Two-factor authentication must be on.",
                Some(("Apple Account", "https://account.apple.com")),
                Some("https://support.apple.com/en-us/102654"),
            )],
        ),
        preset(
            MailProvider::Yahoo,
            "Yahoo Mail",
            server("imap.mail.yahoo.com", 993, Implicit),
            server("smtp.mail.yahoo.com", 465, Implicit),
            vec![password(
                "On Yahoo's Account Security page, under External connections, create an app password. Your normal password will not work. If Yahoo does not show the option, it is not available for your account.",
                Some((
                    "Yahoo Account Security",
                    "https://login.yahoo.com/account/security",
                )),
                Some("https://help.yahoo.com/kb/SLN15241.html"),
            )],
        ),
        preset(
            MailProvider::Aol,
            "AOL Mail",
            server("imap.aol.com", 993, Implicit),
            server("smtp.aol.com", 465, Implicit),
            vec![password(
                "On AOL's Account Security page, choose Generate app password. Your normal password will not work.",
                Some((
                    "AOL Account Security",
                    "https://login.aol.com/myaccount/security",
                )),
                Some("https://help.aol.com/articles/create-and-manage-app-password"),
            )],
        ),
        preset(
            MailProvider::Fastmail,
            "Fastmail",
            server("imap.fastmail.com", 993, Implicit),
            server("smtp.fastmail.com", 465, Implicit),
            vec![password(
                "In Fastmail's settings, under Privacy & Security, choose Manage app passwords and access, and create an app password. Basic plans do not include IMAP, so they cannot connect.",
                Some((
                    "Fastmail settings",
                    "https://app.fastmail.com/settings/security",
                )),
                Some("https://www.fastmail.com/help/articles/360058752854/"),
            )],
        ),
        preset(
            MailProvider::Proton,
            "Proton Mail",
            server("127.0.0.1", 1143, Loopback),
            server("127.0.0.1", 1025, Loopback),
            vec![password(
                "Install Proton Mail Bridge (needs a paid Proton plan), keep it running with STARTTLS selected, and copy the username, password and ports from its mailbox details. Your Proton password will not work here.",
                None,
                Some("https://proton.me/support/imap-smtp-and-pop3-setup"),
            )],
        ),
        preset(
            MailProvider::Zoho,
            "Zoho Mail",
            server("imap.zoho.com", 993, Implicit),
            server("smtp.zoho.com", 465, Implicit),
            vec![password(
                "Turn on IMAP Access in Zoho Mail's settings, under Mail Accounts. New accounts on the free plan do not have it. If you use two-factor authentication, also create an app password in Zoho Accounts. Paid organisations use imappro.zoho.com and smtppro.zoho.com.",
                Some((
                    "Zoho Accounts",
                    "https://accounts.zoho.com/home#security/app_password",
                )),
                Some("https://www.zoho.com/mail/help/imap-access.html"),
            )],
        ),
        preset(
            MailProvider::Gmx,
            "GMX",
            server("imap.gmx.com", 993, Implicit),
            server("mail.gmx.com", 465, Implicit),
            vec![password(
                "In GMX's email settings, open POP3 & IMAP and allow access to your account. If you use two-factor authentication, also create an app-specific password.",
                None,
                Some("https://support.gmx.com/pop-imap/toggle.html"),
            )],
        ),
        custom_preset(),
    ]
}

fn browser(instructions: &str, help_url: Option<&str>) -> SignInMethod {
    SignInMethod {
        auth: AuthKind::Oauth,
        instructions: instructions.into(),
        password_page: None,
        help_url: help_url.map(Into::into),
    }
}

/// `page` is the name and address of the page where the password is made.
fn password(
    instructions: &str,
    page: Option<(&str, &str)>,
    help_url: Option<&str>,
) -> SignInMethod {
    SignInMethod {
        auth: AuthKind::Password,
        instructions: instructions.into(),
        password_page: page.map(|(name, url)| PasswordPage {
            name: name.into(),
            url: url.into(),
        }),
        help_url: help_url.map(Into::into),
    }
}

fn custom_preset() -> ProviderPreset {
    ProviderPreset {
        provider: MailProvider::Custom,
        name: "Other (IMAP and SMTP)".into(),
        imap: None,
        smtp: None,
        sign_in: vec![password(
            "Enter the IMAP and SMTP server names and ports from your mail provider. Many providers list them under a heading such as mail app or email client setup.",
            None,
            None,
        )],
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
    use crate::errors::{Service, SignIn, sign_in_refused};

    fn preset(provider: MailProvider) -> ProviderPreset {
        presets()
            .into_iter()
            .find(|preset| preset.provider == provider)
            .expect("preset")
    }

    fn methods(provider: MailProvider) -> Vec<AuthKind> {
        let methods = preset(provider).sign_in;
        methods.into_iter().map(|method| method.auth).collect()
    }

    fn sign_in(provider: MailProvider, auth: AuthKind) -> SignInMethod {
        preset(provider)
            .sign_in
            .into_iter()
            .find(|method| method.auth == auth)
            .expect("sign-in method")
    }

    #[test]
    fn sign_in_methods_follow_provider_rules() {
        assert_eq!(
            methods(MailProvider::Gmail),
            [AuthKind::Oauth, AuthKind::Password]
        );
        assert_eq!(methods(MailProvider::Outlook), [AuthKind::Oauth]);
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
            assert_eq!(methods(provider), [AuthKind::Password], "{provider:?}");
        }
    }

    #[test]
    fn work_accounts_find_themselves_in_the_list() {
        assert_eq!(
            preset(MailProvider::Gmail).name,
            "Gmail or Google Workspace"
        );
        assert_eq!(
            preset(MailProvider::Outlook).name,
            "Outlook or Microsoft 365"
        );
    }

    #[test]
    fn each_way_to_sign_in_explains_only_itself() {
        let browser = sign_in(MailProvider::Gmail, AuthKind::Oauth);
        assert!(browser.instructions.contains("in your browser"));
        assert!(!browser.instructions.contains("password"));
        assert_eq!(browser.password_page, None);

        let password = sign_in(MailProvider::Gmail, AuthKind::Password);
        assert!(password.instructions.contains("2-Step Verification"));
        assert!(!password.instructions.contains("browser"));
    }

    #[test]
    fn the_page_where_a_password_is_made_is_one_step_away() {
        let page = |provider| {
            let method = sign_in(provider, AuthKind::Password);
            method.password_page.map(|page| page.url)
        };
        for (provider, url) in [
            (
                MailProvider::Gmail,
                "https://myaccount.google.com/apppasswords",
            ),
            (MailProvider::Icloud, "https://account.apple.com"),
            (
                MailProvider::Yahoo,
                "https://login.yahoo.com/account/security",
            ),
            (
                MailProvider::Aol,
                "https://login.aol.com/myaccount/security",
            ),
            (
                MailProvider::Fastmail,
                "https://app.fastmail.com/settings/security",
            ),
            (
                MailProvider::Zoho,
                "https://accounts.zoho.com/home#security/app_password",
            ),
        ] {
            assert_eq!(page(provider).as_deref(), Some(url), "{provider:?}");
        }
        // Bridge makes its own password, GMX has no address for the page, and
        // nobody knows it for another provider.
        for provider in [
            MailProvider::Proton,
            MailProvider::Gmx,
            MailProvider::Custom,
        ] {
            assert_eq!(page(provider), None, "{provider:?}");
        }
    }

    /// The sample mailbox shows this list, so that tests and videos cannot show
    /// text the app does not. Set SORTWREN_WRITE_SNAPSHOTS=1 to record it
    /// again, then read the diff.
    #[test]
    fn the_sample_mailbox_has_the_same_list() {
        assert_recorded("presets.json", &presets());
    }

    #[test]
    fn the_sample_mailbox_finds_the_same_servers() {
        let mut found = serde_json::Map::new();
        for domain in [
            "gmail.com",
            "outlook.com",
            "icloud.com",
            "yahoo.com",
            "aol.com",
            "fastmail.com",
            "proton.me",
            "zoho.com",
            "gmx.com",
            "gmx.de",
        ] {
            let email = format!("a@{domain}");
            let preset = preset_for(provider_for_email(&email), &email);
            assert_ne!(preset.provider, MailProvider::Custom, "{domain}");
            let servers = serde_json::json!({
                "provider": preset.provider,
                "imap": preset.imap,
                "smtp": preset.smtp,
            });
            found.insert(domain.into(), servers);
        }
        assert_recorded("addresses.json", &found);
    }

    /// What each server's refusal of a password is explained with. `{host}` stands
    /// for a server that nobody knows.
    #[test]
    fn the_sample_mailbox_explains_refusals_the_same() {
        let elsewhere = preset_for(MailProvider::Gmx, "a@gmx.de");
        let mut told = serde_json::Map::new();
        let mut record = |host: &str, service| {
            let error = sign_in_refused(host, service, SignIn::Password, "");
            assert_eq!(error.code, "sign_in_failed", "{host}");
            told.insert(host.into(), error.message.into());
        };
        for preset in presets().into_iter().chain([elsewhere]) {
            for (server, service) in [(preset.imap, Service::Imap), (preset.smtp, Service::Smtp)] {
                if let Some(server) = server {
                    record(&server.host, service);
                }
            }
        }
        record("{host}", Service::Imap);
        assert_recorded("refusals.json", &told);
    }

    fn assert_recorded(file: &str, value: &impl serde::Serialize) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../src/lib/sample")
            .join(file);
        if std::env::var_os("SORTWREN_WRITE_SNAPSHOTS").is_some() {
            let text = serde_json::to_string_pretty(value).unwrap() + "\n";
            std::fs::write(&path, text).unwrap();
        }
        let recorded = std::fs::read(&path).unwrap();
        let recorded: serde_json::Value = serde_json::from_slice(&recorded).unwrap();
        let current = serde_json::to_value(value).unwrap();
        assert_eq!(current, recorded, "{}", path.display());
    }

    #[test]
    fn every_provider_is_complete_and_only_proton_relaxes_tls() {
        let all = presets();
        assert_eq!(all.len(), 10);
        for preset in all {
            assert!(!preset.sign_in.is_empty());
            for method in &preset.sign_in {
                assert!(!method.instructions.is_empty());
                let page = method.password_page.as_ref().map(|page| &page.url);
                for url in page.into_iter().chain(&method.help_url) {
                    assert!(url.starts_with("https://"), "{url}");
                }
            }
            if preset.provider == MailProvider::Custom {
                assert!(preset.imap.is_none() && preset.smtp.is_none());
                continue;
            }
            assert!(
                preset
                    .sign_in
                    .iter()
                    .any(|method| method.help_url.is_some())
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
