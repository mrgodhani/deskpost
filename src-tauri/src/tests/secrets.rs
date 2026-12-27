use std::sync::atomic::Ordering;

use sortwren_core::model::*;

use super::{Memory, app};
use crate::state::lock;
use crate::vault::{Vault, ai_key, mail_key};

#[tokio::test]
async fn long_secrets_are_split_for_windows_and_come_back_whole() {
    let memory = Memory::default();
    let vault = Vault::new(memory.clone());
    // 2,400 bytes is exactly one full piece.
    for length in [1, 2_399, 2_400, 2_401, 9_000] {
        let secret = "é".repeat(length / 2) + &"x".repeat(length % 2);
        vault.set("k".into(), Secret(secret.clone())).await.unwrap();
        assert!(
            lock(&memory.items)
                .values()
                .all(|piece| piece.len() <= 2_560)
        );
        assert_eq!(vault.get("k".into()).await.unwrap().unwrap().0, secret);
    }
    vault.set("k".into(), Secret("short".into())).await.unwrap();
    assert_eq!(memory.names(), ["k"], "old pieces are gone");
    vault.delete("k".into()).await.unwrap();
    assert!(memory.names().is_empty());
    assert!(vault.get("k".into()).await.unwrap().is_none());
}

#[tokio::test]
async fn refuses_an_empty_or_endless_secret() {
    let vault = Vault::new(Memory::default());
    for secret in [String::new(), "x".repeat(50_000)] {
        let error = vault.set("k".into(), Secret(secret)).await.unwrap_err();
        assert_eq!(error.code, "credential_size");
    }
}

#[tokio::test]
async fn removing_an_account_removes_its_password_first() {
    let app = app();
    let password = Secret("p".into());
    app.core.vault.set(mail_key("a"), password).await.unwrap();
    app.secrets.locked.store(true, Ordering::SeqCst);
    assert!(app.core.remove_account("a").await.is_err());
    assert_eq!(app.core.store.accounts().unwrap().len(), 1, "still listed");
    assert!(
        lock(&app.core.workers).contains_key("a"),
        "and it goes on syncing"
    );
    app.secrets.locked.store(false, Ordering::SeqCst);
    app.core.remove_account("a").await.unwrap();
    assert!(lock(&app.core.workers).is_empty());
    assert!(app.secrets.names().is_empty());
    assert!(app.core.store.accounts().unwrap().is_empty());
}

#[tokio::test]
async fn erasing_removes_mail_and_every_secret() {
    let app = app();
    for name in [
        mail_key("a"),
        ai_key(AiProvider::Openai),
        "oauth:google".to_owned(),
    ] {
        app.core.vault.set(name, Secret("s".into())).await.unwrap();
    }
    super::receive(&app.core, 1, "Hello", None);
    app.core.erase_all().await.unwrap();
    assert!(app.secrets.names().is_empty());
    assert!(app.core.store.accounts().unwrap().is_empty());
}

#[tokio::test]
async fn erasing_says_when_a_secret_could_not_be_removed() {
    let app = app();
    app.secrets.locked.store(true, Ordering::SeqCst);
    assert!(app.core.erase_all().await.is_err());
    assert!(
        app.core.store.accounts().unwrap().is_empty(),
        "mail is gone"
    );
}

#[tokio::test]
async fn a_registration_replaces_the_built_in_one_and_can_be_cleared() {
    let app = app();
    let status = app
        .core
        .set_oauth_client(
            OauthProvider::Google,
            Some(" id ".into()),
            Some(Secret("secret".into())),
        )
        .await
        .unwrap();
    assert!(status.google);
    let client = app
        .core
        .oauth_client(OauthProvider::Google)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(client.client_id, "id");
    assert_eq!(client.client_secret.unwrap().0, "secret");
    let error = app
        .core
        .set_oauth_client(OauthProvider::Google, Some("two words".into()), None)
        .await
        .unwrap_err();
    assert_eq!(error.code, "invalid_client_id");
    app.core
        .set_oauth_client(OauthProvider::Google, None, None)
        .await
        .unwrap();
    assert!(app.secrets.names().is_empty());
}
