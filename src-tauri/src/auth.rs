//! Accounts and how they sign in.

use std::sync::Arc;

use sortwren_core::model::{
    Account, AccountInput, AiProvider, AppError, ConnectionReport, Draft, MailProvider,
    ProviderPreset, Secret,
};
use sortwren_mail::{
    Endpoint, ImapSession, preset_for, provider_for_email, refuse_microsoft_address,
    refuse_microsoft_server, send, test_connection,
};

use crate::state::{Core, lock, now, random_id};
use crate::sync;
use crate::vault::mail_key;

pub const AI_PROVIDERS: [AiProvider; 4] = [
    AiProvider::Openai,
    AiProvider::Anthropic,
    AiProvider::Gemini,
    AiProvider::Openrouter,
];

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
    refuse_microsoft_address(email)?;
    let provider = provider.unwrap_or_else(|| provider_for_email(email));
    Ok(preset_for(provider, email))
}

fn check_input(input: &AccountInput) -> Result<(), AppError> {
    let whole = |text: &str| !text.trim().is_empty() && !text.chars().any(char::is_control);
    refuse_microsoft_address(check_address(&input.email)?)?;
    if !whole(&input.imap.host)
        || !whole(&input.smtp.host)
        || input.imap.port == 0
        || input.smtp.port == 0
    {
        return Err(invalid(
            "Enter the incoming and outgoing server names and ports.",
        ));
    }
    refuse_microsoft_server(&input.imap.host)?;
    refuse_microsoft_server(&input.smtp.host)?;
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
    async fn password(&self, account: &Account) -> Result<Secret, AppError> {
        self.vault.get(mail_key(&account.id)).await?.ok_or_else(|| {
            AppError::new(
                "sign_in_missing",
                "The saved sign-in for this account is gone from your credential store. Remove the account and add it again.",
            )
        })
    }

    /// Signs in to read mail.
    pub(crate) async fn open_mailbox(&self, account: &Account) -> Result<ImapSession, AppError> {
        let password = self.password(account).await?;
        ImapSession::connect(&Endpoint::from(account), &password).await
    }

    /// Signs in and sends a composed message.
    pub(crate) async fn send_message(
        &self,
        account: &Account,
        draft: &Draft,
        message: &[u8],
    ) -> Result<(), AppError> {
        let password = self.password(account).await?;
        send(&Endpoint::from(account), &password, draft, message).await
    }

    pub async fn test_account(&self, input: &AccountInput) -> Result<ConnectionReport, AppError> {
        check_input(input)?;
        let account = new_account(input, String::new());
        Ok(test_connection(&Endpoint::from(&account), &input.password).await)
    }

    pub async fn add_account(self: &Arc<Self>, input: AccountInput) -> Result<Account, AppError> {
        check_input(&input)?;
        let account = new_account(&input, random_id()?);
        // The password goes first: an account without one could never connect.
        self.vault
            .set(mail_key(&account.id), input.password)
            .await?;
        if let Err(error) = self.store.insert_account(&account) {
            self.vault.delete(mail_key(&account.id)).await?;
            return Err(error);
        }
        sync::start(self, &account.id);
        Ok(account)
    }

    pub async fn remove_account(self: &Arc<Self>, id: &str) -> Result<(), AppError> {
        sync::stop(self, id);
        // The secret goes first. If that fails the account is still listed, so
        // the user can try again and no secret is left behind unseen.
        let removed = match self.vault.delete(mail_key(id)).await {
            Ok(()) => {
                // A large mailbox takes seconds, which must not hold up other work.
                let (store, id) = (self.store.clone(), id.to_owned());
                tauri::async_runtime::spawn_blocking(move || store.remove_account(&id))
                    .await
                    .unwrap_or_else(|_| {
                        Err(AppError::retryable(
                            "interrupted",
                            "Removing the account was interrupted. Try again.",
                        ))
                    })
            }
            Err(error) => Err(error),
        };
        if let Err(error) = removed {
            // An account that is still listed has to go on working.
            if self.store.account(id).is_ok() {
                sync::start(self, id);
            }
            return Err(error);
        }
        lock(&self.states).remove(id);
        lock(&self.previews).retain(|_, request| request.account_id != id);
        Ok(())
    }
}

fn new_account(input: &AccountInput, id: String) -> Account {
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
        imap: input.imap.clone(),
        smtp: input.smtp.clone(),
        signature: String::new(),
        ai_auto_sort: false,
        ai_auto_sort_provider: None,
        created_at: now(),
    }
}
