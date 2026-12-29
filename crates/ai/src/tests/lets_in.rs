//! Which mail lets someone in, told from its subject and its text together.
//! Synthetic mail in English and French, the two languages it is told in.

use super::{address, message, thread};
use crate::lets_someone_in;

fn judged(subject: &str, text: &str) -> bool {
    let mut mail = message(1, address("Acme", "no-reply@acme.example"), text);
    mail.subject = subject.into();
    lets_someone_in(&thread(vec![mail]))
}

/// Words about the garden, to make a mail as long as a newsletter.
fn long(text: &str) -> String {
    let filler = "The garden party moved to Sunday afternoon, and Ana brings the lemon cake.\n";
    format!("{}{text}\n{}", filler.repeat(8), filler.repeat(8))
}

#[test]
fn ordinary_sign_in_mail_lets_someone_in() {
    for (subject, text) in [
        ("481516 is your Acme code", ""),
        ("Your passcode", "481516"),
        ("Here's your code", "481 516"),
        ("Verify it's you", "Enter 481516 on the screen to continue."),
        ("Acme", "481516 is your code. Don't share it."),
        ("Acme", "Your verification number is 481516."),
        (
            "Log in to Lantern",
            "Use the button below to log in. It is valid for 15 minutes.\n\nhttps://lantern.example/l/Zx81kqPw0aLm",
        ),
        ("Your link to sign in", "https://acme.example/s/3f9c0a7e"),
        (
            "Finish signing in",
            "Tap to finish signing in: https://acme.example/s/3f9c0a7e",
        ),
        (
            "Your Acme login",
            "Here is your login: https://acme.example/auth/magic/8d1c2e3f4a5b",
        ),
        (
            "Acme",
            "Here is your one time link: https://acme.example/s/3f9c0a7e",
        ),
        (
            "Change your password",
            "Follow this link to choose a new password: https://acme.example/account/recover/3f9c0a7e",
        ),
        (
            "Account recovery",
            "To recover your account, open https://acme.example/recover/3f9c0a7e within one hour.",
        ),
        (
            "Invitation",
            "Accept the invitation and set your password: https://acme.example/invite/3f9c0a7e",
        ),
        (
            "Connexion à Acme",
            "Cliquez ici pour vous connecter : https://acme.example/s/3f9c0a7e",
        ),
        (
            "Your security key",
            "Your recovery key is ABCD-EFGH-IJKL-MNOP",
        ),
        ("Backup codes", "Your backup codes:\n1234 5678\n2345 6789"),
        ("Login details", "Username: ada\nPass: Winter-2026!"),
        ("Wifi", "the pw is tulip-garden-77"),
        (
            "Sign in to Acme",
            "Click here to sign in to Acme: https://acme.example.com/login/callback?token=abc",
        ),
        (
            "Set a new password",
            "Choose a new one here: https://acme.example/pw/new?t=abc",
        ),
        (
            "Confirm your email address",
            "Open this to finish signing in: https://app.example.com/auth/confirm?token=abc",
        ),
        // The same in French.
        ("481516 est votre code Acme", ""),
        ("Voici votre code", "481 516"),
        (
            "Acme",
            "Suivez ce lien pour choisir un nouveau mot de passe : https://acme.example/r/3f9c0a7e",
        ),
        ("Codes de secours", "1234 5678\n2345 6789"),
        (
            "Vérifiez votre identité",
            "Saisissez 481516 à l'écran pour continuer.",
        ),
        // Mail that arrived with formatting only has no address left in its
        // text. The words "link" and "button" stand for it.
        (
            "Sign in to Acme",
            "Click the button below to sign in.\nSign in\nIt works for 10 minutes.",
        ),
        (
            "Acme",
            "Bonjour,\nUtilisez ce lien pour vous connecter.\nIl est valable 10 minutes.",
        ),
        // The text of the mail may be long when its subject is about nothing else.
        ("Change your password", &long("Thank you for using Acme.")),
    ] {
        assert!(judged(subject, text), "{subject} / {text}");
    }
}

#[test]
fn ordinary_mail_with_the_same_words_lets_nobody_in() {
    let welcome = long("Sign in: https://acme.example/login");
    let tips = long("You can change your password in the settings: https://acme.example/settings");
    for (subject, text) in [
        (
            "Your order 4815162 has shipped",
            "Thank you for your order.\nOrder number: 4815162\nLog in to your account to track it: https://shop.example/account/orders/4815162",
        ),
        (
            "The Tide, issue 48",
            "This week: why the tide turns.\nSign in to read more: https://news.example/issue/48?utm_source=mail",
        ),
        (
            "Invitation: Planning sync",
            "You are invited to Planning sync on Monday at 10:00.\nJoin: https://meet.example/j/481516\nMeeting ID: 481 516",
        ),
        (
            "Invoice 2026-118",
            "Invoice 2026-118\nAmount due: 1,250.00 EUR\nPaid so far: 4500\nDue on 2027-01-15",
        ),
        (
            "Numbers for Monday",
            "Can you verify the numbers in https://docs.example/d/1Zx81kqPw0aLm before Monday? I get 48151 for March.",
        ),
        (
            "Your parcel is on its way",
            "Tracking number: 48151623\nFollow it at https://carrier.example/track/48151623",
        ),
        (
            "Staging is down",
            "I can't log in to staging since this morning. Can you look? https://staging.example/status",
        ),
        (
            "New sign-in to your account",
            "We noticed a new sign-in to your Acme account from Chrome on Windows. If this was you, you can ignore this message.",
        ),
        (
            "Review",
            "Can you finish your code review today? https://git.example/acme/app/pull/4815",
        ),
        (
            "New login to Acme",
            "We noticed a new login to your account from Paris.\nSee what happened: https://acme.example/security/activity",
        ),
        (
            "[acme/app] Fix login redirect (#4815)",
            "Merged #4815 into main.\nView it on https://git.example/acme/app/pull/4815",
        ),
        (
            "Login page is broken",
            "The login page shows a blank screen since the deploy, see https://bugs.example/issue/4815",
        ),
        (
            "Release notes",
            "People can log in with a passkey again (#4815).",
        ),
        (
            "Here's your code for 20% off",
            "SAVE20\nShop now: https://shop.example/sale",
        ),
        (
            "Votre commande 4815162",
            "Merci pour votre commande.\nConnectez-vous pour suivre votre colis : https://shop.example/compte/commandes/4815162",
        ),
        ("Welcome to Acme", &welcome),
        ("Five tips for a safer account", &tips),
        ("Lunch", "Use code SAVE20"),
        (
            "Your booking",
            "Your booking is confirmed. Confirmation code: QX7P2M",
        ),
        ("The Tide", "https://news.example/issue?utm=1"),
    ] {
        assert!(!judged(subject, text), "{subject} / {text}");
    }
}

/// Short mail that points to a place to sign in reads like mail that signs
/// someone in. It is kept back: a miss costs more than a mail left unsorted.
#[test]
fn short_mail_that_could_be_either_is_kept_back() {
    for (subject, text) in [
        (
            "The new portal",
            "Log in to the new portal here: https://hr.example/",
        ),
        (
            "Welcome to Acme",
            "Thanks for joining. Log in any time: https://acme.example/login",
        ),
        (
            "Your plan",
            "Your plan renews on 2027-01-15. Log in at https://acme.example/account to manage it.",
        ),
        ("Friday", "Remember to change your password before Friday."),
    ] {
        assert!(judged(subject, text), "{subject} / {text}");
    }
}

#[test]
fn every_message_of_a_conversation_is_judged_with_its_own_subject() {
    let mut first = message(1, address("Ana", "ana@reyes.example"), "481 516");
    first.subject = "Lunch".into();
    let mut second = message(
        2,
        address("Acme", "no-reply@acme.example"),
        "See you there.",
    );
    second.subject = "Here's your code".into();
    assert!(!lets_someone_in(&thread(vec![first.clone(), second])));
    first.subject = "Here's your code".into();
    assert!(lets_someone_in(&thread(vec![first])));
}
