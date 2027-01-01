//! What is asked of GitHub, against a server on this computer.

use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use deskpost_core::model::{UpdateOffer, UpdatePlace, UpdateStatus};
use deskpost_mail::testing::{TestCert, tls_accept};
use reqwest::Certificate;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::{Instant, sleep};

use super::app;
#[cfg(target_os = "macos")]
use super::updates_install::StandIn;
use crate::state::{Core, lock, now};
use crate::updates::request::{FEED, Found, Limits, Release, client, fetch, read};
use crate::updates::{Event, Updates};

/// Made and checked by `.github/scripts/feed.mjs`.
pub const RECORDED: &str = include_str!("updates/latest.json");
/// Where the files of the recorded feed are.
pub const RELEASES: &str = "https://github.com/mrgodhani/deskpost/releases";

/// The parts of an answer, each after a pause. The connection is closed after the last.
pub type Reply = Vec<(Duration, Vec<u8>)>;

pub fn page(status: &str, headers: &str, body: &[u8]) -> Reply {
    let length = body.len();
    let head =
        format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {length}\r\n{headers}");
    let mut reply = (head + "\r\n").into_bytes();
    reply.extend_from_slice(body);
    vec![(Duration::ZERO, reply)]
}

pub fn found(body: impl AsRef<[u8]>) -> Reply {
    page("200 OK", "", body.as_ref())
}

pub struct Site {
    /// The address of its releases, as GitHub has one for each repository.
    pub releases: String,
    pub requests: Arc<Mutex<Vec<String>>>,
}

impl Site {
    /// Gives one reply after another.
    pub async fn new(replies: impl FnOnce(&str) -> Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let releases = format!("http://{address}/a/b/releases");
        let replies = replies(&releases);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        tokio::spawn(async move {
            for reply in replies {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    match stream.read_u8().await {
                        Ok(byte) => request.push(byte),
                        Err(_) => break,
                    }
                }
                lock(&seen).push(String::from_utf8(request).unwrap());
                for (pause, part) in reply {
                    tokio::time::sleep(pause).await;
                    // The app hangs up when it has had enough.
                    let _ = stream.write_all(&part).await;
                }
            }
        });
        Self { releases, requests }
    }

    pub fn paths(&self) -> Vec<String> {
        let path = |request: &String| request.split(' ').nth(1).unwrap().to_owned();
        lock(&self.requests).iter().map(path).collect()
    }
}

/// The recorded feed, as if it were for another version.
fn feed(version: &str) -> Value {
    serde_json::from_str(&RECORDED.replace("99.0.0", version)).unwrap()
}

/// Deskpost 1.2.0, installed from the `.deb`.
fn deb(releases: &str) -> (Arc<Updates>, Arc<Mutex<Vec<UpdateStatus>>>) {
    updates(UpdatePlace::Deb, releases)
}

fn updates(place: UpdatePlace, releases: &str) -> (Arc<Updates>, Arc<Mutex<Vec<UpdateStatus>>>) {
    let told = Arc::new(Mutex::new(Vec::new()));
    let seen = told.clone();
    let mut updates = Updates::new(
        place,
        "1.2.0".into(),
        releases.into(),
        #[cfg(target_os = "macos")]
        StandIn::default(),
        move |event| {
            if let Event::State(state) = event {
                lock(&seen).push(state.status);
            }
        },
    );
    updates.local = true;
    (Arc::new(updates), told)
}

fn package(version: &str) -> UpdateStatus {
    UpdateStatus::Available {
        version: version.into(),
        offer: UpdateOffer::Package,
    }
}

// ---------- Automatic checks ----------

const HOUR: i64 = 60 * 60 * 1000;

fn agree(core: &Core, answer: Option<bool>) {
    let mut settings = core.store.settings().unwrap();
    settings.automatic_update_checks = answer;
    core.store.save_settings(&settings).unwrap();
}

#[tokio::test]
async fn nothing_is_asked_before_the_user_agreed() {
    let site = Site::new(|_| vec![found(RECORDED)]).await;
    let (updates, told) = deb(&site.releases);
    let core = app().core;
    assert_eq!(core.store.settings().unwrap().automatic_update_checks, None);
    let times = [0, now(), now() + 7 * HOUR, now() + 10_000 * HOUR];
    for answer in [None, Some(false)] {
        agree(&core, answer);
        for time in times {
            updates.check_if_due(&core, time).await;
        }
    }
    // Nor if the answer cannot be read.
    let closed = app().core;
    agree(&closed, Some(true));
    closed.close().unwrap();
    updates.check_if_due(&closed, now()).await;
    assert!(site.paths().is_empty());
    assert!(lock(&told).is_empty());

    agree(&core, Some(true));
    updates.check_if_due(&core, now()).await;
    assert_eq!(site.paths().len(), 1);
}

#[tokio::test]
async fn the_next_check_comes_six_hours_after_the_last_one() {
    let broken = || page("500 Internal Server Error", "", b"");
    let site = Site::new(|_| vec![broken(), found(RECORDED), broken(), found(RECORDED)]).await;
    let (updates, _) = deb(&site.releases);
    let core = app().core;
    agree(&core, Some(true));
    let asked_at = async |time| {
        updates.check_if_due(&core, time).await;
        site.paths().len()
    };
    // Also after one that failed.
    assert_eq!(asked_at(now()).await, 1);
    assert_eq!(asked_at(now() + 6 * HOUR - 60_000).await, 1);
    // The computer slept for a long time.
    assert_eq!(asked_at(now() + 50 * HOUR).await, 2);
    // One by hand counts too.
    updates.check().await.unwrap();
    assert_eq!(asked_at(now() + 5 * HOUR).await, 3);
    // The clock was set back.
    assert_eq!(asked_at(now() - HOUR).await, 4);
}

#[tokio::test]
async fn no_automatic_check_comes_while_an_update_is_on_its_way() {
    let site = Site::new(|_| vec![found(RECORDED)]).await;
    let (updates, _) = deb(&site.releases);
    let core = app().core;
    agree(&core, Some(true));
    let version = || "99.0.0".to_owned();
    for status in [
        UpdateStatus::Downloading {
            version: version(),
            percent: 1,
        },
        UpdateStatus::Ready {
            version: version(),
            on_quit: true,
        },
        UpdateStatus::Waiting { version: version() },
        UpdateStatus::Installing { version: version() },
    ] {
        updates.set(status.clone());
        updates.check_if_due(&core, now()).await;
        assert_eq!(updates.state().status, status);
    }
    assert!(site.paths().is_empty());
}

/// How often a check began. Nobody answers at that address.
fn begun(told: &Mutex<Vec<UpdateStatus>>) -> usize {
    let begun = |status: &&UpdateStatus| **status == UpdateStatus::Checking;
    lock(told).iter().filter(begun).count()
}

const NOBODY: &str = "http://127.0.0.1:1/a/b/releases";

#[tokio::test(start_paused = true)]
async fn the_first_check_comes_ten_seconds_after_the_mail_opened() {
    let (updates, told) = deb(NOBODY);
    let core = app().core;
    agree(&core, Some(true));
    sleep(Duration::from_secs(600)).await;
    assert_eq!(begun(&told), 0, "the mail is not open");
    updates.mail_opened(&core);
    let timers = Arc::strong_count(&updates);
    sleep(Duration::from_secs(9)).await;
    assert_eq!(begun(&told), 0);
    // The window is loaded again.
    updates.mail_opened(&core);
    assert_eq!(Arc::strong_count(&updates), timers, "a second timer");
    sleep(Duration::from_secs(2)).await;
    assert_eq!(begun(&told), 1);
}

#[tokio::test(start_paused = true)]
async fn a_changed_answer_counts_within_a_minute() {
    let (updates, told) = deb(NOBODY);
    let core = app().core;
    updates.mail_opened(&core);
    sleep(Duration::from_secs(630)).await;
    assert!(lock(&told).is_empty());
    agree(&core, Some(true));
    sleep(Duration::from_secs(61)).await;
    assert_eq!(begun(&told), 1);
}

#[tokio::test(start_paused = true)]
async fn no_timer_runs_where_a_store_or_nobody_updates() {
    for place in [UpdatePlace::SnapStore, UpdatePlace::None] {
        let (updates, told) = updates(place, NOBODY);
        let core = app().core;
        agree(&core, Some(true));
        updates.mail_opened(&core);
        assert_eq!(Arc::strong_count(&updates), 1, "{place:?}");
        sleep(Duration::from_secs(3600)).await;
        assert!(lock(&told).is_empty(), "{place:?}");
    }
}

// ---------- The request ----------

#[tokio::test]
async fn a_check_says_nothing_but_the_name_of_the_app() {
    let site = Site::new(|_| vec![found(RECORDED)]).await;
    let (updates, told) = deb(&site.releases);
    updates.check().await.unwrap();
    assert_eq!(
        *lock(&told),
        [UpdateStatus::Checking, package("99.0.0")],
        "the recorded feed is read"
    );
    let request = lock(&site.requests)[0].clone();
    let mut lines: Vec<_> = request.trim_end().split("\r\n").collect();
    lines[1..].sort_unstable();
    let host = site.releases["http://".len()..].split('/').next().unwrap();
    assert_eq!(
        lines,
        [
            "GET /a/b/releases/latest/download/latest.json HTTP/1.1",
            "accept: application/json",
            &format!("host: {host}"),
            "user-agent: Deskpost",
        ]
    );
}

#[tokio::test]
async fn five_redirects_are_followed_and_no_sixth() {
    for (hops, arrives) in [(5, true), (6, false)] {
        let site = Site::new(|_| {
            let mut replies = vec![page("302 Found", "Location: /next\r\n", b""); hops];
            replies.push(found("here"));
            replies
        })
        .await;
        let client = client(&FEED, true).build().unwrap();
        let answer = fetch(&client, &site.releases, &FEED, |_| ()).await;
        assert_eq!(answer.is_ok(), arrives, "{hops}");
        assert_eq!(site.paths().len(), 6);
        // Where it came from is not said either.
        let requests = lock(&site.requests).concat().to_lowercase();
        assert!(!requests.contains("referer"));
    }
}

#[tokio::test]
async fn nothing_is_asked_without_tls() {
    let site = Site::new(|_| vec![found("here"), found("here")]).await;
    let plain = client(&FEED, false).no_proxy().build().unwrap();
    assert!(fetch(&plain, &site.releases, &FEED, |_| ()).await.is_err());

    // Also not when a safe address leads there.
    let cert = TestCert::self_signed("localhost");
    let config = cert.server_config();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let to_plain = format!("Location: {}\r\n", site.releases);
    let safe = tokio::spawn(async move {
        for reply in [page("302 Found", &to_plain, b""), found("safe")] {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = tls_accept(stream, config.clone()).await.unwrap();
            assert!(stream.read(&mut [0; 4096]).await.unwrap() > 0);
            stream.write_all(&reply[0].1).await.unwrap();
            stream.shutdown().await.unwrap();
        }
    });
    let known = Certificate::from_der(&cert.der()).unwrap();
    let client = client(&FEED, false)
        .no_proxy()
        .http1_only()
        .tls_certs_only([known])
        .build()
        .unwrap();
    let url = format!("https://localhost:{port}/");
    assert!(fetch(&client, &url, &FEED, |_| ()).await.is_err());
    assert_eq!(fetch(&client, &url, &FEED, |_| ()).await.unwrap(), b"safe");
    safe.await.unwrap();
    assert!(lock(&site.requests).is_empty());
}

#[tokio::test]
async fn a_slow_or_endless_answer_is_given_up() {
    assert_eq!(FEED.connect, Duration::from_secs(10));
    assert_eq!(FEED.total, Duration::from_secs(30));
    assert_eq!(FEED.bytes, 256 * 1024);
    let short = Duration::from_millis(200);

    // It accepts the connection, but never answers the greeting of TLS.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("https://{}/", listener.local_addr().unwrap());
    let limits = Limits {
        connect: short,
        ..FEED
    };
    let started = Instant::now();
    let connecting = client(&limits, false).no_proxy().build().unwrap();
    assert!(fetch(&connecting, &url, &limits, |_| ()).await.is_err());
    assert!((short..FEED.connect).contains(&started.elapsed()));

    // Each part comes in time, but not all of them.
    let limits = Limits {
        total: short,
        ..FEED
    };
    let mut slow = page("200 OK", "", &[b'x'; 100]);
    slow[0].1.truncate(100);
    slow.extend(vec![(Duration::from_millis(50), vec![b'x']); 100]);
    let silent = vec![(FEED.total, Vec::new())];
    for reply in [slow, silent] {
        let site = Site::new(|_| vec![reply]).await;
        let started = Instant::now();
        let waiting = client(&limits, true).build().unwrap();
        assert!(
            fetch(&waiting, &site.releases, &limits, |_| ())
                .await
                .is_err()
        );
        assert!((short..FEED.total).contains(&started.elapsed()));
    }
}

#[tokio::test]
async fn at_most_256_kilobytes_are_read() {
    let body = vec![b'x'; 256 * 1024 + 1];
    // Without a length, only counting helps.
    let mut unsaid = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
    unsaid.extend_from_slice(&body);
    let site = Site::new(|_| {
        vec![
            found(&body[1..]),
            found(&body),
            vec![(Duration::ZERO, unsaid)],
        ]
    })
    .await;
    let client = client(&FEED, true).build().unwrap();
    let whole = fetch(&client, &site.releases, &FEED, |_| ()).await.unwrap();
    assert_eq!(whole.len(), 256 * 1024);
    for _ in 0..2 {
        assert!(fetch(&client, &site.releases, &FEED, |_| ()).await.is_err());
    }
}

/// Runs itself once more, because a proxy is a matter of the whole program.
#[tokio::test]
async fn the_proxy_of_the_system_is_used() {
    const BEHIND: &str = "DESKPOST_TEST_BEHIND_A_PROXY";
    if std::env::var_os(BEHIND).is_some() {
        // No such name exists. Without the proxy, this would reach nobody.
        let (updates, _) = deb("https://updates.invalid/a/b/releases");
        let mut updates = Arc::into_inner(updates).unwrap();
        updates.local = false;
        Arc::new(updates).check().await.unwrap();
        return;
    }
    let proxy = Site::new(|_| vec![page("502 Bad Gateway", "", b"")]).await;
    let address = proxy.releases.strip_suffix("/a/b/releases").unwrap();
    let mut again = Command::new(std::env::current_exe().unwrap());
    again
        .args([
            "--exact",
            "tests::updates_request::the_proxy_of_the_system_is_used",
        ])
        .env(BEHIND, "1")
        .env("HTTPS_PROXY", address)
        .env("https_proxy", address)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy");
    let done = tokio::task::spawn_blocking(move || again.output().unwrap());
    assert!(done.await.unwrap().status.success());
    let requests = lock(&proxy.requests).clone();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("CONNECT updates.invalid:443 "));
}

#[test]
fn only_a_higher_version_is_offered_and_no_pre_release() {
    let read = |running: &str, offered: &str| {
        let feed = feed(offered).to_string();
        match read(feed.as_bytes(), RELEASES, UpdatePlace::Deb, running, &[]).unwrap() {
            Found::Status(status) => status,
            other => panic!("{other:?}"),
        }
    };
    for (running, offered) in [
        ("1.2.0", "1.2.1"),
        ("1.2.0", "1.10.0"),
        ("1.2.0", "2.0.0"),
        ("1.3.0-rc.1", "1.3.0-rc.2"),
        ("1.3.0-rc.1", "1.3.0"),
    ] {
        let status = read(running, offered);
        assert_eq!(status, package(offered), "{running} {offered}");
    }
    for (running, offered) in [
        ("1.2.0", "1.2.0"),
        ("1.2.0", "1.1.9"),
        ("1.10.0", "1.9.0"),
        ("1.2.0", "1.3.0-rc.1"),
        ("1.3.0", "1.3.0-rc.1"),
        ("1.3.0-rc.2", "1.3.0-rc.1"),
    ] {
        let status = read(running, offered);
        assert!(
            matches!(status, UpdateStatus::UpToDate { .. }),
            "{running} {offered}: {status:?}"
        );
    }
}

#[test]
fn a_mac_that_is_too_old_is_told_so() {
    let read = |needs: &str, system: &[isize]| {
        let mut feed = feed("2.0.0");
        feed["minimum_macos"] = needs.into();
        let feed = feed.to_string();
        read(feed.as_bytes(), RELEASES, UpdatePlace::Mac, "1.2.0", system)
    };
    for (needs, system) in [
        ("15", [14, 7, 2]),
        ("15.4", [15, 3, 9]),
        ("13.3", [9, 9, 9]),
    ] {
        let too_old = UpdateStatus::MacTooOld {
            version: "2.0.0".into(),
            needs: needs.into(),
        };
        assert_eq!(read(needs, &system).unwrap(), Found::Status(too_old));
    }
    for (needs, system) in [
        ("15", [15, 0, 0]),
        ("13.3", [13, 3, 0]),
        ("9.9", [13, 0, 0]),
    ] {
        let found = read(needs, &system).unwrap();
        assert!(matches!(found, Found::Release(_)), "{needs}: {found:?}");
    }
    let long = "0".repeat(1000) + "15";
    for needs in [
        "", "new", "15.", "15 ", "+15", "-5.+07", "15.0.0.0", "1500", &long,
    ] {
        assert!(read(needs, &[15, 0, 0]).is_err(), "{needs:?}");
    }
}

#[test]
fn a_feed_that_lacks_something_is_no_answer() {
    let whole = feed("2.0.0");
    let without = |path: &str, name: &str| {
        let mut feed = whole.clone();
        let object = feed.pointer_mut(path).unwrap().as_object_mut().unwrap();
        object.remove(name).unwrap();
        feed.to_string()
    };
    let mac = format!("darwin-{}", std::env::consts::ARCH);
    let read = |feed: &str, place| read(feed.as_bytes(), RELEASES, place, "1.2.0", &[15, 0, 0]);
    let whole = whole.to_string();
    for (place, broken) in [
        (UpdatePlace::Mac, without("", "minimum_macos")),
        (UpdatePlace::Mac, without("/platforms", &mac)),
        (UpdatePlace::Deb, without("/platforms", "linux-x86_64-deb")),
        (UpdatePlace::Deb, without("", "platforms")),
        (UpdatePlace::Deb, without("", "version")),
        (UpdatePlace::Deb, whole.replace("2.0.0", "two")),
        // It could have words for the user in it. No release of ours has one.
        (
            UpdatePlace::Deb,
            whole.replace("2.0.0", "2.0.0+get-it-elsewhere"),
        ),
        (UpdatePlace::Mac, whole.replace("2.0.0", "2.0.0+2")),
        (UpdatePlace::Deb, whole[..whole.len() - 1].to_owned()),
        (UpdatePlace::Deb, "<html>".to_owned()),
    ] {
        assert!(read(&whole, place).is_ok());
        assert!(read(&broken, place).is_err(), "{broken}");
    }
    // The oldest macOS does not matter there.
    assert!(read(&without("", "minimum_macos"), UpdatePlace::Deb).is_ok());
}

#[test]
fn a_mac_takes_the_archive_only_from_the_releases_with_the_feed() {
    let read = |feed: &str, releases: &str| {
        let system = [15, 0, 0];
        read(
            feed.as_bytes(),
            releases,
            UpdatePlace::Mac,
            "1.2.0",
            &system,
        )
    };
    let url = format!("{RELEASES}/download/v99.0.0/Deskpost_99.0.0_universal.app.tar.gz");
    let release = Release {
        version: "99.0.0".into(),
        url: url.clone(),
        signature: include_str!("updates/Deskpost_99.0.0_universal.app.tar.gz.sig")
            .trim()
            .into(),
    };
    assert_eq!(read(RECORDED, RELEASES).unwrap(), Found::Release(release));

    // The feed of a rehearsal cannot name Deskpost's own files.
    let rehearsal = "https://github.com/mrgodhani/rehearsal/releases";
    assert!(read(RECORDED, rehearsal).is_err());
    for other in [
        url.replace("https:", "http:"),
        url.replace("github.com", "github.com.else.example"),
        url.replace("github.com", "github.com@else.example"),
        url.replace("mrgodhani", "someone"),
        url.replace("/v99.0.0/", "/v98.0.0/"),
        url.replace("/v99.0.0/", "/v99.0.0/../v98.0.0/"),
        url.replace("/v99.0.0/", "/v99.0.0/%2e%2e/v98.0.0/"),
        url.replace("/v99.0.0/", "/v99.0.0/..\\\\v98.0.0\\\\"),
        format!("{url}?a=b"),
        format!("{RELEASES}/download/v99.0.0/.."),
        format!("{RELEASES}/download/v99.0.0/"),
        String::new(),
    ] {
        assert!(
            read(&RECORDED.replace(&url, &other), RELEASES).is_err(),
            "{other}"
        );
    }
}

#[tokio::test]
async fn a_failed_check_is_a_state_and_the_package_stays_on_offer() {
    let mut cut_off = found(RECORDED);
    cut_off[0].1.truncate(500);
    let site = Site::new(|_| {
        vec![
            page("404 Not Found", "", RECORDED.as_bytes()),
            found("{"),
            cut_off.clone(),
            found(RECORDED),
            cut_off,
            found(feed("99.0.1").to_string()),
            found(feed("1.2.0").to_string()),
        ]
    })
    .await;
    let (updates, told) = deb(&site.releases);
    for _ in 0..3 {
        updates.check().await.unwrap();
        assert_eq!(updates.state().status, UpdateStatus::NoAnswer);
    }
    lock(&told).clear();
    for offered in ["99.0.0", "99.0.0", "99.0.1"] {
        updates.check().await.unwrap();
        assert_eq!(updates.state().status, package(offered));
    }
    // Neither "Checking" nor "No answer" takes its place meanwhile.
    assert_eq!(
        *lock(&told),
        [UpdateStatus::Checking, package("99.0.0"), package("99.0.1")]
    );
    let before = crate::state::now();
    updates.check().await.unwrap();
    let UpdateStatus::UpToDate { checked_at } = updates.state().status else {
        panic!("{:?}", updates.state());
    };
    assert!((before..=crate::state::now()).contains(&checked_at));
}

#[tokio::test]
async fn a_second_check_joins_the_first() {
    let mut slow = found(RECORDED);
    slow[0].0 = Duration::from_millis(200);
    let site = Site::new(|_| vec![slow, found(RECORDED)]).await;
    let (updates, told) = deb(&site.releases);
    let (first, second) = tokio::join!(updates.check(), async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        updates.check().await.unwrap();
        updates.state().status
    });
    first.unwrap();
    assert_eq!(
        second,
        package("99.0.0"),
        "it comes back when that is known"
    );
    assert_eq!(site.paths().len(), 1);
    assert_eq!(lock(&told).len(), 2);
}

#[tokio::test]
async fn nothing_is_asked_once_an_update_is_on_its_way() {
    let site = Site::new(|_| vec![found(RECORDED)]).await;
    let (updates, _) = updates(UpdatePlace::Mac, &site.releases);
    let version = || "1.3.0".to_owned();
    for status in [
        UpdateStatus::Downloading {
            version: version(),
            percent: 1,
        },
        UpdateStatus::Ready {
            version: version(),
            on_quit: false,
        },
        UpdateStatus::Waiting { version: version() },
        UpdateStatus::Installing { version: version() },
        UpdateStatus::NotInstalled {
            version: version(),
            ready: true,
            old_app: None,
        },
        UpdateStatus::NotInstalled {
            version: version(),
            ready: false,
            old_app: Some("/old".into()),
        },
    ] {
        updates.set(status.clone());
        updates.check().await.unwrap();
        assert_eq!(updates.state().status, status);
    }
    assert!(site.paths().is_empty());
}

#[tokio::test]
async fn a_store_or_an_unknown_place_asks_nobody() {
    let site = Site::new(|_| vec![found(RECORDED)]).await;
    for place in [
        UpdatePlace::MicrosoftStore,
        UpdatePlace::SnapStore,
        UpdatePlace::None,
    ] {
        let (updates, told) = updates(place, &site.releases);
        assert!(updates.check().await.is_err());
        assert!(lock(&told).is_empty());
    }
    assert!(site.paths().is_empty());
}

#[tokio::test]
async fn the_page_is_never_an_address_from_the_feed() {
    let feed = feed("1.3.0").to_string();
    let site = Site::new(|_| vec![found(feed.replace(RELEASES, "https://else.example"))]).await;
    let (updates, _) = deb(&site.releases);
    let page = |version| Ok(format!("{}/tag/v{version}", site.releases));
    let opened = || updates.page().map_err(|error| error.code);
    assert_eq!(opened(), page("1.2.0"), "of the running version");
    updates.check().await.unwrap();
    assert_eq!(opened(), page("1.3.0"));
    updates.set(UpdateStatus::NotInstalled {
        version: "2.0.0".into(),
        ready: false,
        old_app: None,
    });
    assert_eq!(opened(), page("2.0.0"));
}
