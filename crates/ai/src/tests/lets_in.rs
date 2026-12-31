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

/// Mail that only points to a place to sign in lets nobody in: its link
/// carries no token, and it neither runs out nor says it was asked for.
#[test]
fn a_pointer_to_the_place_to_sign_in_lets_nobody_in() {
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
        (
            "Acme",
            "Your code is ready for review. Sign in: https://git.example/acme/app/pull/4815",
        ),
        ("Acme", "Sign in and enter 481516."),
        (
            "Security",
            "Please change your password soon. The link is on the intranet, under Tools, as it was last year.",
        ),
    ] {
        assert!(!judged(subject, text), "{subject} / {text}");
    }
}

/// The same words let someone in when the link carries a token, or when the
/// mail runs out or says it was asked for.
#[test]
fn what_is_beside_the_words_decides() {
    for (subject, text) in [
        ("Acme", "Log in here: https://acme.example/login?token=abc"),
        ("Acme", "Log in here: https://acme.example/l/Zx81kqPw0aLm"),
        (
            "Acme",
            "Log in here: https://acme.example/login\nIf you didn't request this, ignore it.",
        ),
        (
            "Acme",
            "Sign in and enter 481516. It expires in 10 minutes.",
        ),
        (
            "Confirm your account",
            "Welcome! https://acme.example/confirm/3f9c0a7e8d1c",
        ),
        (
            "Acme",
            "Ana invited you to join Acme: https://acme.example/invite/3f9c0a7e8d1c",
        ),
        (
            "Acme",
            "Pour activer votre compte : https://acme.example/activer/3f9c0a7e8d1c",
        ),
    ] {
        assert!(judged(subject, text), "{subject} / {text}");
    }
    for (subject, text) in [
        (
            "Confirm your account",
            "Welcome! https://acme.example/help/getting-started",
        ),
        (
            "Acme",
            "Ana invited you to join the party: https://party.example/sunday",
        ),
    ] {
        assert!(!judged(subject, text), "{subject} / {text}");
    }
}

/// A single line about a new password is kept back, though a colleague may
/// have written it: a miss costs more than a mail left unsorted.
#[test]
fn one_line_about_a_new_password_is_kept_back() {
    assert!(judged(
        "Friday",
        "Remember to change your password before Friday."
    ));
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

/// What a mail of the trial below is, and how it is judged today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trial {
    /// Lets someone in, and is told to.
    LetsIn,
    /// Lets someone in, but is not told to: a known miss.
    Missed,
    /// Ordinary mail, and is told to be.
    Harmless,
    /// Ordinary mail that is kept back all the same: known too.
    Withheld,
}
use Trial::{Harmless, LetsIn, Missed, Withheld};

/// Mail as services and people send it, 50 that let someone in and 62 that do
/// not, in English and French. Each stands with how it is judged today, right
/// or wrong, so that a change to the rules shows which mail it moved.
#[rustfmt::skip]
const TRIAL: [(Trial, &str, &str); 112] = [
    (LetsIn, "[GitHub] Please verify your device", "Hey octocat!\n\nA sign in attempt requires further verification because we did not recognize your device. To complete the sign in, enter the verification code on the unrecognized device.\n\nDevice: Chrome on macOS\nVerification code: 481516\n\nIf you did not attempt to sign in to your account, your password may be compromised."),
    (Missed, "Slack confirmation code: XJ4-K9P", "Confirm your email address\n\nYour confirmation code is below — enter it in your open browser window and we'll help you get signed in.\n\nXJ4-K9P\n\nIf you didn't request this email, there's nothing to worry about — you can safely ignore it."),
    (LetsIn, "Your temporary Notion login code", "Login\n\nClick here to log in with this magic link\n\nOr, copy and paste this temporary login code:\n\nmomar-kiwab-tupox"),
    (LetsIn, "Sign in to Medium", "Click the link below to sign in to your Medium account.\n\nThis link will expire in 2 hours and can only be used once.\n\nSign in to Medium\n\nIf the button above doesn't work, paste this link into your web browser:\n\nhttps://medium.example/m/callback/email?token=3f9c0a7e8d1c&operation=login"),
    (LetsIn, "Google Verification Code", "Google Verification Code\n\nDear Google User,\n\nWe received a request to access your Google Account ada@lovelace.example through your email address. Your Google verification code is:\n\n481516\n\nIf you did not request this code, it is possible that someone else is trying to access the Google Account."),
    (LetsIn, "Microsoft account security code", "Microsoft account\n\nSecurity code\n\nPlease use the following security code for the Microsoft account ad**a@lovelace.example.\n\nSecurity code: 4815162\n\nIf you don't recognize the Microsoft account, you can click here to remove your email address from that account.\n\nThanks,\nThe Microsoft account team"),
    (LetsIn, "amazon.com: Sign-in attempt", "Someone who knows your password is attempting to sign in to your account.\n\nWhen: Dec 29, 2026 10:14 AM\nDevice: Firefox, Windows\nNear: Montreal, Canada\n\nIf this was you, your verification code is:\n\n481516\n\nDon't share it with others."),
    (LetsIn, "Your Steam account: Access from new computer", "Dear ada,\n\nHere is the Steam Guard code you need to login to account ada:\n\nR7KQ2\n\nThis email was generated because of a login attempt from a computer located at 203.0.113.9 (CA)."),
    (Missed, "Verify Email Address for Discord", "Hey ada,\n\nThanks for registering for an account on Discord! Before we get started, we just need to confirm that this is you. Click below to verify your email address:\n\nVerify Email"),
    (LetsIn, "Ada, here's your PIN", "Hi Ada,\n\nPlease use this verification code to complete your sign in.\n\n481516\n\nThis code will expire in 15 minutes."),
    (LetsIn, "Votre code de sécurité", "Bonjour,\n\nPour valider votre connexion, saisissez le code suivant : 481516\n\nCe code est valable 10 minutes. Ne le communiquez à personne."),
    (LetsIn, "Mot de passe oublié", "Bonjour Ada,\n\nCliquez sur le bouton ci-dessous pour créer un nouveau mot de passe. Ce lien expire dans 24 heures.\n\nCréer mon mot de passe"),
    (Missed, "Accédez à votre compte Doctolib", "Bonjour,\n\nCliquez sur le lien ci-dessous pour accéder à votre compte :\n\nhttps://acme.example/auth/v/3f9c0a7e8d1c2e3f4a5b\n\nCe lien est valable 15 minutes."),
    (LetsIn, "Ada Lovelace has invited you to join Acme", "Ada Lovelace (ada@acme.example) has invited you to join the Acme workspace on Slack.\n\nJoin now: https://join.acme.example/t/acme/invite/zt-3f9c0a7e8d1c2e3f"),
    (LetsIn, "You've been invited to the Acme team on Figma", "Ana Silva invited you to the team Acme.\n\nAccept invitation\n\nhttps://figma.example/team_invite/redeem/3f9c0a7e8d1c2e3f4a5b"),
    (LetsIn, "Your two-factor recovery codes", "Keep these somewhere safe. Each can be used once if you lose your phone.\n\n1a2b-3c4d\n5e6f-7a8b\n9c0d-1e2f\n3a4b-5c6d"),
    (LetsIn, "Confirm your email address", "Please confirm your email address by clicking the link below.\n\nhttps://acme.example/confirm/3f9c0a7e8d1c2e3f"),
    (LetsIn, "Activate your account", "Welcome to Acme! Click the link to activate your account:\n\nhttps://acme.example/activate?token=3f9c0a7e8d1c2e3f"),
    (LetsIn, "Your OTP for Acme Bank", "Your OTP is 481516. It is valid for 5 minutes. Do not share it with anyone, including bank staff."),
    (LetsIn, "Approve your sign-in request", "We noticed a request to sign in to Acme from a new browser. If this was you, approve it here:\n\nhttps://acme.example/approve/3f9c0a7e8d1c2e3f"),
    (LetsIn, "Your Stripe verification code", "Your Stripe verification code is: 481-516. Don't share this code with anyone; our employees will never ask for the code."),
    (LetsIn, "Login to Acme", "Click the button to continue. It expires in 15 minutes and can only be used once.\n\nContinue to Acme"),
    (Missed, "staging creds", "hey, here you go\n\nadmin / Hunter2!x9\n\ndon't forward this"),
    (LetsIn, "Your PIN", "Your PIN is 4815. Enter it on the terminal to continue."),
    (LetsIn, "Unlock your account", "Your account was locked after too many attempts. Click here to unlock your account:\n\nhttps://acme.example/unlock/3f9c0a7e8d1c2e3f"),
    (LetsIn, "Code de vérification", "Votre code de vérification : 481516"),
    (LetsIn, "Welcome to Acme", "Welcome to Acme! Your verification code is: 481516"),
    (LetsIn, "Sign in to project-4815", "Hello,\n\nWe received a request to sign in to project-4815 using this email address. If you want to sign in with your ada@lovelace.example account, click this link:\n\nSign in to project-4815\n\nIf you did not request this link, you can safely ignore this email.\n\nThanks,\n\nYour project-4815 team"),
    (LetsIn, "Your Magic Link", "Magic Link\n\nFollow this link to login:\n\nLog In"),
    (Missed, "Confirm Your Signup", "Confirm your signup\n\nFollow this link to confirm your user:\n\nConfirm your mail"),
    (Missed, "Confirmation instructions", "Welcome ada@lovelace.example!\n\nYou can confirm your account email through the link below:\n\nConfirm my account"),
    (LetsIn, "Reset password instructions", "Hello ada@lovelace.example!\n\nSomeone has requested a link to change your password. You can do this through the link below.\n\nChange my password\n\nIf you didn't request this, please ignore this email."),
    (LetsIn, "[Acme Blog] Login Details", "Username: ada\n\nTo set your password, visit the following address:\n\nhttps://blog.acme.example/wp-login.php?action=rp&key=3f9c0a7e8d1c2e3f&login=ada"),
    (LetsIn, "Activez votre compte", "Bonjour Ada,\n\nMerci pour votre inscription. Pour activer votre compte, cliquez ici :\n\nhttps://acme.example/activer/3f9c0a7e8d1c2e3f"),
    (LetsIn, "Confirmez votre adresse e-mail", "Bonjour,\n\nCliquez sur ce lien pour confirmer votre adresse e-mail :\n\nhttps://acme.example/confirmer/3f9c0a7e8d1c2e3f"),
    (LetsIn, "Ana vous invite à rejoindre l'espace Acme", "Ana Silva vous invite à collaborer sur Acme.\n\nAccepter l'invitation : https://acme.example/invitation/3f9c0a7e8d1c2e3f"),
    (Missed, "Votre code de validation", "Votre code de validation est 481516. Il expire dans 10 minutes."),
    (LetsIn, "Vos identifiants", "Bonjour,\n\nVoici vos identifiants :\nIdentifiant : ada\nMdp : Hiver-2026!\n\nCordialement"),
    (Missed, "Sign in to Acme", "Hi Ada,\n\nClick here to sign in: https://acme.example/auth/v/3f9c0a7e8d1c2e3f4a5b\n\nAcme Inc. is a company registered in Delaware. This message was sent to you because someone asked to sign in with this address. You can read our terms of service and our privacy policy on our website. Acme Inc. is a company registered in Delaware. This message was sent to you because someone asked to sign in with this address. You can read our terms of service and our privacy policy on our website. Acme Inc. is a company registered in Delaware. This message was sent to you because someone asked to sign in with this address. You can read our terms of service and our privacy policy on our website. Acme Inc. is a company registered in Delaware. This message was sent to you because someone asked to sign in with this address. You can read our terms of service and our privacy policy on our website. Acme Inc. is a company registered in Delaware. This message was sent to you because someone asked to sign in with this address. You can read our terms of service and our privacy policy on our website. Acme Inc. is a company registered in Delaware. This message was sent to you because someone asked to sign in with this address. You can read our terms of service and our privacy policy on our website. "),
    (Missed, "Your secure link", "Here's your secure link to access your account. It expires in 10 minutes.\n\nhttps://acme.example/auth/v/3f9c0a7e8d1c2e3f4a5b"),
    (LetsIn, "Your authentication code", "Use 481516 to authenticate. This code expires in 10 minutes."),
    (LetsIn, "481516", "is your Acme code"),
    (LetsIn, "Your login code for Acme", "Enter this code to continue:\n\n481516"),
    (Missed, "Complete your sign-up", "You're almost there! Use the button below to finish creating your account and choose a password.\n\nFinish sign-up"),
    (Missed, "Confirm it's you", "We need to confirm it's you before you continue. Enter this on the sign-in screen:\n\n481 516"),
    (LetsIn, "Connexion à votre espace client", "Bonjour,\n\nVoici votre code à usage unique : 481516\n\nIl est valable 5 minutes."),
    (Missed, "Finalisez votre inscription", "Bonjour Ada,\n\nPour finaliser votre inscription et définir votre mot de passe, cliquez sur le bouton ci-dessous.\n\nDéfinir mon mot de passe"),
    (Missed, "Device login request", "A device is requesting access to your account. Enter the following on the device:\n\nWDJB-MJHT"),
    (Missed, "Email sign-in", "Tap the button below on your phone to sign in. No password needed.\n\nSign in"),
    (LetsIn, "Welcome! Set up your account", "Ana added you to Acme. Get started by setting up your account:\n\nhttps://acme.example/setup/3f9c0a7e8d1c2e3f"),
    (Harmless, "Your Amazon.com order #112-4815162-3421234", "Hello Ada,\n\nThank you for shopping with us. We'll send a confirmation when your item ships.\n\nArriving: Thursday, January 7\nOrder Total: $48.15\n\nView or manage your order: https://shop.example/orders/112-4815162-3421234"),
    (Harmless, "Your receipt from Apple", "Receipt\n\nOrder ID: MK4815162Z\nDocument No.: 248151623421\n\niCloud+ with 200 GB\nMonthly, renews Jan 29, 2027\n$3.99\n\nSign in to your account to view your purchase history: https://reportaproblem.example/"),
    (Harmless, "Receipt from Acme Inc. #2481-5162", "Amount paid $48.00\nDate paid Dec 29, 2026\nPayment method Visa - 4242\n\nIf you have any questions, contact us at billing@acme.example."),
    (Harmless, "The Weekly Brief: 5 things to read", "This week: how cities are rethinking parking, and a recipe for lemon cake.\n\nRead online: https://news.example/issue/481\n\nLog in | Unsubscribe | Manage preferences"),
    (Harmless, "Ana Silva is inviting you to a scheduled Zoom meeting", "Topic: Sprint planning\nTime: Jan 5, 2027 10:00 AM Eastern Time\n\nJoin Zoom Meeting\nhttps://zoom.example/j/48151623421\n\nMeeting ID: 481 5162 3421"),
    (Withheld, "Ana Silva is inviting you to a scheduled Zoom meeting", "Topic: Sprint planning\nTime: Jan 5, 2027 10:00 AM Eastern Time\n\nJoin Zoom Meeting\nhttps://zoom.example/j/48151623421?pwd=bXlTZWNyZXQ\n\nMeeting ID: 481 5162 3421\nPasscode: 993311"),
    (Harmless, "Invitation: Design review @ Tue Jan 5, 2027 2pm - 3pm (EST)", "Join with Google Meet\nhttps://meet.example/abc-defg-hij\n\nJoin by phone\n(CA) +1 555-010-0199 PIN: 481 516 234#"),
    (Harmless, "Budget sync", "Microsoft Teams meeting\n\nJoin on your computer or mobile app\nClick here to join the meeting\n\nMeeting ID: 248 151 623 42\n\nOr call in (audio only)\n+1 555-010-0142,,481516234# Canada, Montreal\nPhone Conference ID: 481 516 234#"),
    (Harmless, "Invitation: Sprint planning @ Tue 5 Jan 2027 10am", "You have been invited to the following event.\n\nSprint planning\nWhen: Tue 5 Jan 2027 10am - 11am\nWhere: Room 4815\nWho: ana@acme.example, sam@okafor.example\n\nReply for sam@okafor.example: Yes - Maybe - No"),
    (Harmless, "dashboard", "Could you sign in to Jira and close ticket 48151? https://jira.acme.example/browse/APP-48151"),
    (Harmless, "report", "Once you log in you'll see the report on the first page: https://bi.acme.example/reports/q4"),
    (Harmless, "this morning", "I logged in this morning and saw 4815 errors in the queue. Did the deploy go out?"),
    (Harmless, "Your trip confirmation - YUL to CDG", "Booking reference: K7QX2P\n\nFlight AC 870, Jan 12, 2027, 19:35 Montreal - 08:10 Paris\nPassenger: Ada Lovelace\n\nCheck in online from 24 hours before departure: https://air.example/checkin\n\nSign in to manage your booking."),
    (Withheld, "Booking confirmation 4815.162.342", "Thanks, Ada! Your booking in Lyon is confirmed.\n\nConfirmation number: 4815.162.342\nPIN code: 4815\n\nCheck-in: Tuesday, January 12, 2027 from 15:00\nYou can cancel for free until January 10."),
    (Harmless, "Votre e-billet Paris - Lyon", "Bonjour,\n\nRéférence dossier : QXK7P2\nTrain 6607, le 12 janvier 2027, départ 08h04\n\nConnectez-vous à votre compte pour retrouver vos billets : https://train.example/compte"),
    (Harmless, "Your statement is ready", "Your December statement for the account ending in 4815 is now available.\n\nLog in to online banking to view it: https://bank.example/"),
    (Harmless, "Votre relevé de compte est disponible", "Bonjour,\n\nVotre relevé de compte du mois de décembre est disponible.\n\nConnectez-vous à votre espace client pour le consulter.\n\nhttps://banque.example/"),
    (Harmless, "Your parcel is on its way", "Good news! Your parcel is on its way.\n\nTracking number: 1Z999AA10123456784\nEstimated delivery: Wednesday, January 6\n\nTrack your parcel: https://ship.example/track/1Z999AA10123456784"),
    (Harmless, "Votre colis 6A12345678901 est en cours de livraison", "Bonjour,\n\nVotre colis sera livré demain entre 9h et 13h.\n\nSuivre mon colis : https://colis.example/suivi/6A12345678901"),
    (Harmless, "[Ticket #48151] Re: Can't export to CSV", "Hi Ada,\n\nThanks for reaching out. I've passed this to our engineers and will update you soon.\n\nYou can view the ticket by signing in at https://support.acme.example/tickets/48151\n\nBest,\nSam"),
    (Harmless, "Your request (481516) has been received", "Your request (481516) has been received and is being reviewed by our support staff.\n\nTo add additional comments, reply to this email."),
    (Harmless, "Invoice INV-2026-4815 from Acme", "Hi Ada,\n\nHere's invoice INV-2026-4815 for $1,481.00, due January 15, 2027.\n\nView and pay online: https://pay.acme.example/i/4815162"),
    (Harmless, "Your bill is ready", "Your Hydro bill of $148.15 is due on January 15.\n\nLog in to My Account to view your bill: https://hydro.example/account"),
    (Harmless, "[acme/app] Fix sign in button on mobile (#4815)", "@ana approved this pull request.\n\nLooks good, the sign in button no longer overlaps the footer.\n\nView it on GitHub: https://github.example/acme/app/pull/4815"),
    (Harmless, "[JIRA] (APP-4815) Users cannot log in with SSO", "Ana Silva commented:\n\nI can reproduce. Log in with a Google account and you get a 500. Logs: https://logs.acme.example/q/4815162"),
    (Harmless, "New: sign in with passkeys", "We've added passkeys. Now you can sign in with your fingerprint or face, on any device.\n\nRead more: https://blog.acme.example/passkeys"),
    (Harmless, "Your password was changed", "Hi Ada,\n\nThe password for your Acme account was changed on Dec 29, 2026 at 10:14.\n\nIf you made this change, you don't need to do anything."),
    (Harmless, "Reservation confirmed at Chez Ana", "Party of 4 on Tuesday, January 5, 2027 at 19:30.\n\nConfirmation #48151\n\nManage your reservation: https://table.example/r/48151"),
    (Harmless, "Rappel de rendez-vous", "Bonjour,\n\nVotre rendez-vous avec Dr Martin est prévu le 5 janvier 2027 à 14h30.\n\nConnectez-vous pour modifier ou annuler votre rendez-vous : https://sante.example/rdv"),
    (Harmless, "Report cards are available", "Dear parents,\n\nTerm 1 report cards are now available. Please log in to the parent portal: https://school.example/portal"),
    (Harmless, "Your payslip is available", "Your payslip for December 2026 is available.\n\nSign in to Workday to view it: https://hr.acme.example/"),
    (Withheld, "doc", "Here's the link to the doc, you'll need to sign in with your work account: https://docs.acme.example/d/1Zx81kqPw0aLm"),
    (Harmless, "Q4 numbers", "Q4 came in at 48151 units, revenue 2,481,516. Deck is here: https://slides.acme.example/d/q4-review"),
    (Withheld, "Your exclusive code", "Here's your code:\nSAVE2026\n\nUse it at checkout for 15% off everything until Sunday."),
    (Harmless, "A gift for you", "Use your code WELCOME10 at checkout. Shop now: https://shop.example/"),
    (Harmless, "Your parcel is ready for pickup", "Your parcel is waiting at locker 48, 12 Rue des Lilas.\n\nShow the QR code attached at the locker. It will be kept until January 8."),
    (Harmless, "Your tickets for Les Misérables", "Order 48151623\n\n2 tickets, Saturday January 9, 2027, 20:00\n\nSign in to your account to download your tickets: https://tickets.example/account"),
    (Harmless, "Your Tuesday evening trip", "Total CA$24.81\n\nTrip fare 21.40\nBooking fee 3.41\n\nYou rode with Sam. 6.2 km, 14 min.\n\nVisa 4815"),
    (Harmless, "You have 4815 points", "Your points balance: 4815\n\nLog in to redeem: https://rewards.example/"),
    (Harmless, "How did we do?", "Thanks for visiting us. Take our 2-minute survey: https://survey.example/s/481516"),
    (Harmless, "Your notice of assessment is available", "You have new mail in My Account.\n\nSign in to My Account to view it. We do not include links in our emails."),
    (Harmless, "Please verify your address", "We couldn't deliver order 4815162. Please verify your address so we can try again: https://ship.example/address/4815162"),
    (Harmless, "Release notes 4.8", "Login page redesigned. You can now sign in with SSO. Dark mode fixes. Details: https://acme.example/changelog/4-8"),
    (Harmless, "What's new in December", "You can now change your password from the mobile app, and export to CSV is twice as fast. https://acme.example/blog/december"),
    (Harmless, "Reminder: password policy", "Starting January 5, everyone must change their password every 90 days. Questions to it@acme.example."),
    (Harmless, "Bulletins disponibles", "Bonjour,\n\nLes bulletins du premier trimestre sont disponibles. Connexion à l'ENT : https://ent.example/"),
    (Harmless, "VPN", "Reminder, the VPN requires you to log in every 8 hours now. Docs: https://wiki.acme.example/vpn"),
    (Harmless, "Your registration #48151 is confirmed", "See you in Lisbon!\n\nLog in to the attendee hub to build your schedule: https://conf.example/hub"),
    (Harmless, "Confirmation de commande n° 4815162", "Bonjour Ada,\n\nMerci pour votre commande. Elle sera expédiée sous 48 heures.\n\nTotal : 48,15 €\n\nConnectez-vous à votre espace client pour télécharger votre facture : https://boutique.example/compte"),
    (Harmless, "Re: lunch?", "Sure, 12:30 works. Menu: https://bistro.example/menu - my number is 555-010-0199 if you get lost."),
    (Harmless, "Welcome to Acme!", "Thanks for signing up, Ada. Here are three things to try first: import your contacts, invite your team, and pick a theme.\n\nLog in to get started: https://app.acme.example"),
    (Harmless, "Your subscription will renew soon", "Your Acme Pro plan renews on January 15, 2027 for $48.00.\n\nTo make changes, sign in at https://acme.example/billing"),
    (Harmless, "Your library books are due", "2 items are due on January 5, 2027.\n\nRenew online: sign in with your card number at https://library.example/"),
    (Harmless, "Scheduled maintenance", "Online banking will be unavailable on January 3 from 01:00 to 05:00. You will not be able to sign in during this time. Status: https://status.bank.example/"),
    (Harmless, "Re: access to the shared drive", "I've added you. You should see the folder after you sign in again. Link: https://drive.acme.example/f/4815162"),
    (Withheld, "Your code review", "Thanks for your code.\n4815\nlines is a lot though, can we split it?"),
    (Harmless, "Nouveau message de votre conseiller", "Bonjour,\n\nVous avez reçu un nouveau message. Pour le lire, connectez-vous à votre messagerie sécurisée : https://banque.example/messagerie"),
    (Harmless, "Your password expires in 5 days", "Your network password expires on January 3. Press Ctrl+Alt+Del and choose Change a password while connected to the VPN."),
    (Harmless, "Standup notes", "- Ana: login to staging fixed, see https://ci.acme.example/b/48151\n- Sam: invoices export\n- Blockers: none"),
    (Harmless, "Your appointment on January 5", "You're booked with Dr. Martin at 2:30 PM.\n\nPlease complete the intake form before your visit: https://clinic.example/forms/48151"),
    (Harmless, "Lab results available", "New results are available in your patient portal. For your privacy we don't include them here. Log in to MyChart: https://chart.example/"),
    (Harmless, "Thanks for your order", "Order number: 481516\n\n1 x Lemon cake - $24.00\n\nPickup: today at 5:30 PM. Give your order number at the counter."),
];

/// The rules are a trade: each mail kept back wrongly is one left unsorted,
/// and each one missed reaches an agent. When a change moves a mail, change
/// its line above and these two counts with it.
#[test]
fn the_trial_is_judged_as_written_down() {
    let mut moved = Vec::new();
    for (number, (trial, subject, text)) in TRIAL.iter().enumerate() {
        let kept_back = matches!(trial, LetsIn | Withheld);
        if judged(subject, text) != kept_back {
            moved.push(format!("{number} {trial:?}: {subject}"));
        }
    }
    assert!(
        moved.is_empty(),
        "judged the other way:\n{}",
        moved.join("\n")
    );
    let count = |wanted: Trial| TRIAL.iter().filter(|(trial, ..)| *trial == wanted).count();
    assert_eq!(count(LetsIn) + count(Missed), 50);
    assert_eq!(count(Harmless) + count(Withheld), 62);
    assert_eq!((count(Missed), count(Withheld)), (14, 5));
}

/// An agent's words find mail whose only replaced detail is the tail of a
/// link, so a sign-in code that stands in a link is safe only where the
/// whole mail is kept back. It is where the mail says what the link is for.
#[test]
fn a_sign_in_code_in_a_link_is_kept_back_where_the_mail_says_what_it_is() {
    let mails = [
        (
            "Sign in to Acme",
            "Click to sign in: https://acme.example/login?code=481516",
        ),
        (
            "Acme",
            "Log in here: https://acme.example/login?code=481516",
        ),
        ("Acme", "Log in here: https://acme.example/login?otp=481516"),
        (
            "Acme",
            "Confirm your email: https://acme.example/c?code=481516",
        ),
        (
            "Acme",
            "Enter 481516, or open https://acme.example/v?otp=481516",
        ),
        (
            "Acme",
            "Reset your password: https://shop.example/reset?code=4815",
        ),
        ("Your sign-in link", "https://acme.example/a?code=481516"),
        (
            "Acme",
            "Your one-time link: https://acme.example/a?c=481516",
        ),
    ];
    for (subject, text) in mails {
        assert!(judged(subject, text), "{subject}: {text}");
    }
}

/// The limit of that: a link with a short code and no word that tells what
/// it is for reads like the link to a parcel, and is not kept back. An agent
/// gets it without the tail, and its words find the mail. The tail is in the
/// index as whole words, and an agent's words are matched whole, so a search
/// confirms a code only when all of it is guessed, at 60 searches in any 10
/// minutes. When one of these moves, move its line to the test above.
#[test]
fn a_code_in_a_link_that_no_word_explains_is_not_kept_back() {
    let mails = [
        ("Acme", "https://acme.example/verify?code=481516"),
        (
            "Acme",
            "Open this to continue: https://acme.example/auth?code=481516",
        ),
        (
            "Order",
            "Use it at checkout: https://shop.example/cart?code=481516",
        ),
        (
            "Track your parcel",
            "Track your parcel: https://shop.example/track?id=1",
        ),
    ];
    for (subject, text) in mails {
        assert!(!judged(subject, text), "{subject}: {text}");
        assert!(!crate::verdict::hides_more_than_a_link(text), "{text}");
        let given = crate::for_agent(text).text;
        assert!(given.ends_with("[link details hidden]"), "{given}");
    }
}
