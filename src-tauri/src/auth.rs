//! Accounts and how they sign in.

use std::sync::Arc;

use sortwren_core::model::{
    Account, AccountInput, AiProvider, AppError, AuthKind, ConnectionReport, Draft, MailProvider,
    OauthProvider, OauthStatus, ProviderPreset, Secret,
};
use sortwren_mail::oauth::{self, OauthClient, OauthTokens};
use sortwren_mail::{
    Consequence, Credential, Endpoint, ImapSession, preset_for, provider_for_email, send,
    test_connection,
};

use crate::state::{Core, lock, now, random_id};
use crate::sync;
use crate::vault::{ai_key, mail_key, oauth_key};

pub const AI_PROVIDERS: [AiProvider; 4] = [
    AiProvider::Openai,
    AiProvider::Anthropic,
    AiProvider::Gemini,
    AiProvider::Openrouter,
];
/// A token this close to its end is replaced first.
const TOKEN_MARGIN_MS: i64 = 2 * 60 * 1000;

fn client_setting(provider: OauthProvider) -> &'static str {
    match provider {
        OauthProvider::Google => "oauth_client:google",
        OauthProvider::Microsoft => "oauth_client:microsoft",
    }
}

/// The registration a release was built with. These identify the app to Google
/// and Microsoft; they give no access to anyone's mail.
fn built_in_client(provider: OauthProvider) -> Option<OauthClient> {
    let (id, secret) = match provider {
        OauthProvider::Google => (
            option_env!("SORTWREN_GOOGLE_CLIENT_ID"),
            option_env!("SORTWREN_GOOGLE_CLIENT_SECRET"),
        ),
        OauthProvider::Microsoft => (option_env!("SORTWREN_MICROSOFT_CLIENT_ID"), None),
    };
    let filled = |value: Option<&'static str>| value.filter(|text| !text.trim().is_empty());
    filled(id).map(|id| OauthClient {
        client_id: id.to_owned(),
        client_secret: filled(secret).map(|text| Secret(text.to_owned())),
    })
}

fn oauth_provider(provider: MailProvider) -> Option<OauthProvider> {
    match provider {
        MailProvider::Gmail => Some(OauthProvider::Google),
        MailProvider::Outlook => Some(OauthProvider::Microsoft),
        _ => None,
    }
}

fn invalid(message: &str) -> AppError {
    AppError::new("invalid_account", message)
}

/// The address without the space around it, if it is one.
fn check_address(email: &str) -> Result<&str, AppError> {
    let email = email.trim();
    match email.rsplit_once('@') {
        Some((name, domain))
            if !name.is_empty() && !domain.is_empty() && !email.chars().any(char::is_control) =>
        {
            Ok(email)
        }
        _ => Err(invalid(
            "That email address is not complete. Check it and try again.",
        )),
    }
}

/// The provider and servers for an address, worked out here without asking
/// anyone. `provider` is what the person chose, as the address may not tell.
pub fn preset_for_address(
    email: &str,
    provider: Option<MailProvider>,
) -> Result<ProviderPreset, AppError> {
    let email = check_address(email)?;
    let provider = provider.unwrap_or_else(|| provider_for_email(email));
    Ok(preset_for(provider, email))
}

fn check_input(input: &AccountInput) -> Result<(), AppError> {
    let whole = |text: &str| !text.trim().is_empty() && !text.chars().any(char::is_control);
    check_address(&input.email)?;
    if !whole(&input.imap.host)
        || !whole(&input.smtp.host)
        || input.imap.port == 0
        || input.smtp.port == 0
    {
        return Err(invalid(
            "Enter the incoming and outgoing server names and ports.",
        ));
    }
    if input.password.0.is_empty() {
        return Err(invalid("Enter the password."));
    }
    if input.username.chars().any(char::is_control)
        || input.display_name.chars().any(char::is_control)
    {
        return Err(invalid(
            "The name and username can only contain visible characters.",
        ));
    }
    Ok(())
}

impl Core {
    pub async fn oauth_client(
        &self,
        provider: OauthProvider,
    ) -> Result<Option<OauthClient>, AppError> {
        match self
            .store
            .kv_get(client_setting(provider))?
            .filter(|id| !id.is_empty())
        {
            Some(client_id) => Ok(Some(OauthClient {
                client_id,
                client_secret: self.vault.get(oauth_key(provider)).await?,
            })),
            None => Ok(built_in_client(provider)),
        }
    }

    pub async fn oauth_status(&self) -> Result<OauthStatus, AppError> {
        Ok(OauthStatus {
            google: self.oauth_client(OauthProvider::Google).await?.is_some(),
            microsoft: self.oauth_client(OauthProvider::Microsoft).await?.is_some(),
        })
    }

    pub async fn set_oauth_client(
        &self,
        provider: OauthProvider,
        client_id: Option<String>,
        client_secret: Option<Secret>,
    ) -> Result<OauthStatus, AppError> {
        let id = client_id.unwrap_or_default().trim().to_owned();
        if id.chars().any(|c| !c.is_ascii_graphic()) {
            return Err(AppError::new(
                "invalid_client_id",
                "That is not a client ID. Copy it again from the provider's page.",
            ));
        }
        match client_secret.filter(|secret| !id.is_empty() && !secret.0.trim().is_empty()) {
            Some(secret) => {
                let secret = Secret(secret.0.trim().to_owned());
                self.vault.set(oauth_key(provider), secret).await?;
            }
            None => self.vault.delete(oauth_key(provider)).await?,
        }
        self.store.kv_set(client_setting(provider), &id)?;
        self.oauth_status().await
    }

    /// What to sign in with, refreshed when needed.
    async fn credential(&self, account: &Account) -> Result<Credential, AppError> {
        let saved = || async {
            self.vault
                .get(mail_key(&account.id))
                .await?
                .ok_or_else(|| {
                    AppError::new(
                        "sign_in_missing",
                        "The saved sign-in for this account is gone from your credential store. Remove the account and add it again.",
                    )
                })
        };
        if account.auth == AuthKind::Password {
            return Ok(Credential::Password(saved().await?));
        }
        let mut tokens = self.tokens.lock().await;
        if let Some((access, expires_at)) = tokens.get(&account.id)
            && *expires_at > now() + TOKEN_MARGIN_MS
        {
            return Ok(Credential::Bearer(access.clone()));
        }
        let provider = oauth_provider(account.provider).ok_or_else(no_client)?;
        let client = self.oauth_client(provider).await?.ok_or_else(no_client)?;
        let old = saved().await?;
        let fresh = oauth::refresh(provider, &client, &old, now()).await?;
        if fresh.refresh.0 != old.0 {
            self.vault.set(mail_key(&account.id), fresh.refresh).await?;
        }
        tokens.insert(account.id.clone(), (fresh.access.clone(), fresh.expires_at));
        Ok(Credential::Bearer(fresh.access))
    }

    /// Signs in to read mail.
    pub(crate) async fn open_mailbox(&self, account: &Account) -> Result<ImapSession, AppError> {
        let credential = self.credential(account).await?;
        let opened = ImapSession::connect(&Endpoint::from(account), &credential).await;
        self.heed(account, opened).await
    }

    /// Signs in and sends a composed message.
    pub(crate) async fn send_message(
        &self,
        account: &Account,
        draft: &Draft,
        message: &[u8],
    ) -> Result<(), AppError> {
        let credential = self.credential(account).await?;
        let sent = send(&Endpoint::from(account), &credential, draft, message).await;
        self.heed(account, sent).await
    }

    /// After a refused sign-in, the next connection gets a new token.
    async fn heed<T>(&self, account: &Account, answer: Result<T, AppError>) -> Result<T, AppError> {
        if let Err(error) = &answer
            && Consequence::of(error) == Consequence::SignInRefused
        {
            self.forget_token(&account.id).await;
        }
        answer
    }

    async fn forget_token(&self, account_id: &str) {
        self.tokens.lock().await.remove(account_id);
    }

    pub async fn test_account(&self, input: &AccountInput) -> Result<ConnectionReport, AppError> {
        check_input(input)?;
        let account = password_account(input, String::new());
        let credential = Credential::Password(input.password.clone());
        Ok(test_connection(&Endpoint::from(&account), &credential).await)
    }

    pub async fn add_account(self: &Arc<Self>, input: AccountInput) -> Result<Account, AppError> {
        check_input(&input)?;
        let account = password_account(&input, random_id()?);
        self.save_account(account, input.password).await
    }

    /// Signs in through the system browser. `open` shows the page.
    pub async fn add_oauth_account(
        self: &Arc<Self>,
        provider: OauthProvider,
        email: &str,
        display_name: &str,
        open: impl FnOnce(&str) -> Result<(), AppError>,
    ) -> Result<Account, AppError> {
        let client = self.oauth_client(provider).await?.ok_or_else(no_client)?;
        let flow = oauth::begin(provider, &client).await?;
        // A second attempt replaces a first one left open in the browser.
        if let Some(earlier) = lock(&self.sign_in).replace(flow.cancel_handle()) {
            earlier.cancel();
        }
        open(&flow.authorize_url)?;
        let tokens = flow.finish().await.map_err(|error| {
            // The interface stays quiet about what the user did on purpose.
            if error.code == "sign_in_cancelled" {
                AppError::new("oauth_cancelled", error.message)
            } else {
                error
            }
        })?;
        self.finish_oauth(provider, email, display_name, tokens)
            .await
    }

    pub(crate) async fn finish_oauth(
        self: &Arc<Self>,
        provider: OauthProvider,
        typed: &str,
        display_name: &str,
        tokens: OauthTokens,
    ) -> Result<Account, AppError> {
        // The provider knows best which address signed in. It does not always say.
        let email = tokens
            .email
            .clone()
            .unwrap_or_else(|| typed.trim().to_owned());
        if !email.contains('@') {
            return Err(invalid(
                "Enter the email address you signed in with, then sign in again.",
            ));
        }
        let mail_provider = match provider {
            OauthProvider::Google => MailProvider::Gmail,
            OauthProvider::Microsoft => MailProvider::Outlook,
        };
        let preset = preset_for(mail_provider, &email);
        let (Some(imap), Some(smtp)) = (preset.imap, preset.smtp) else {
            return Err(invalid(
                "The server settings for this provider are missing.",
            ));
        };
        let account = Account {
            id: random_id()?,
            provider: mail_provider,
            username: email.clone(),
            email,
            display_name: display_name.trim().to_owned(),
            auth: AuthKind::Oauth,
            imap,
            smtp,
            signature: String::new(),
            ai_auto_sort: false,
            ai_auto_sort_provider: None,
            created_at: now(),
        };
        let bearer = Credential::Bearer(tokens.access.clone());
        let report = test_connection(&Endpoint::from(&account), &bearer).await;
        if let Some(failed) = [report.imap, report.smtp]
            .into_iter()
            .find(|check| !check.ok)
        {
            return Err(AppError::new("sign_in_unusable", failed.message));
        }
        self.tokens
            .lock()
            .await
            .insert(account.id.clone(), (tokens.access, tokens.expires_at));
        self.save_account(account, tokens.refresh).await
    }

    /// The secret goes first: an account without one could never connect.
    async fn save_account(
        self: &Arc<Self>,
        account: Account,
        secret: Secret,
    ) -> Result<Account, AppError> {
        self.vault.set(mail_key(&account.id), secret).await?;
        if let Err(error) = self.store.insert_account(&account) {
            self.vault.delete(mail_key(&account.id)).await?;
            return Err(error);
        }
        sync::start(self, &account.id);
        Ok(account)
    }

    pub fn cancel_sign_in(&self) {
        if let Some(waiting) = lock(&self.sign_in).take() {
            waiting.cancel();
        }
    }

    pub async fn remove_account(self: &Arc<Self>, id: &str) -> Result<(), AppError> {
        sync::stop(self, id);
        // The secret goes first. If that fails the account is still listed, so
        // the user can try again and no secret is left behind unseen.
        let removed = match self.vault.delete(mail_key(id)).await {
            Ok(()) => self.store.remove_account(id),
            Err(error) => Err(error),
        };
        if let Err(error) = removed {
            // An account that is still listed has to go on working.
            if self.store.account(id).is_ok() {
                sync::start(self, id);
            }
            return Err(error);
        }
        self.forget_token(id).await;
        lock(&self.states).remove(id);
        lock(&self.previews).retain(|_, request| request.account_id != id);
        Ok(())
    }

    /// Everything Sortwren keeps on this computer, secrets included. The mail
    /// goes even if a secret cannot be deleted, and that is then reported.
    pub async fn erase_all(&self) -> Result<(), AppError> {
        let accounts = self.store.accounts()?;
        let mut names: Vec<String> = accounts
            .iter()
            .map(|account| mail_key(&account.id))
            .collect();
        names.extend(AI_PROVIDERS.map(ai_key));
        names.extend([OauthProvider::Google, OauthProvider::Microsoft].map(oauth_key));
        for account in &accounts {
            sync::stop(self, &account.id);
        }
        let mut failed = None;
        for name in names {
            if let Err(error) = self.vault.delete(name).await {
                failed = Some(error);
            }
        }
        self.store.erase_all()?;
        self.tokens.lock().await.clear();
        lock(&self.states).clear();
        lock(&self.previews).clear();
        lock(&self.remote_allowed).clear();
        match failed {
            None => Ok(()),
            Some(_) => Err(AppError::new(
                "erase_incomplete",
                "Your mail and settings were erased, but a saved password or key could not be removed. Delete the entries named app.sortwren.desktop in your system's credential store.",
            )),
        }
    }
}

fn no_client() -> AppError {
    AppError::new(
        "oauth_not_set_up",
        "This copy of Sortwren is not registered with that provider yet. Add a client ID, or use an app password.",
    )
}

fn password_account(input: &AccountInput, id: String) -> Account {
    let email = input.email.trim().to_owned();
    Account {
        id,
        provider: input.provider,
        username: match input.username.trim() {
            "" => email.clone(),
            name => name.to_owned(),
        },
        email,
        display_name: input.display_name.trim().to_owned(),
        auth: AuthKind::Password,
        imap: input.imap.clone(),
        smtp: input.smtp.clone(),
        signature: String::new(),
        ai_auto_sort: false,
        ai_auto_sort_provider: None,
        created_at: now(),
    }
}
