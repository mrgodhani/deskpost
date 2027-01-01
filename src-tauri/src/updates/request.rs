//! Asks GitHub for the newest version and for its files. Not part of the app on
//! Windows, where the store updates it.

use std::collections::HashMap;
use std::error::Error;
use std::time::Duration;

use deskpost_core::model::{UpdateOffer, UpdatePlace, UpdateStatus};
use reqwest::header::ACCEPT;
use reqwest::{Client, ClientBuilder, redirect};
use semver::Version;
use serde::Deserialize;

use crate::state::now;

/// The user only hears that there was no answer. The reason goes to the terminal.
pub(crate) type Answer<T> = Result<T, Box<dyn Error + Send + Sync>>;

const MAX_REDIRECTS: usize = 5;

/// A kind of request, and when it is given up.
pub(crate) struct Limits {
    pub accept: &'static str,
    pub connect: Duration,
    /// Without any data.
    pub silence: Duration,
    pub total: Duration,
    pub bytes: usize,
}

pub(crate) const FEED: Limits = Limits {
    accept: "application/json",
    connect: Duration::from_secs(10),
    silence: Duration::from_secs(30),
    total: Duration::from_secs(30),
    bytes: 256 * 1024,
};

/// The name is all that it says about itself. `local` is for tests: a server on
/// the same computer has no TLS and is not behind a proxy.
pub(crate) fn client(limits: &Limits, local: bool) -> ClientBuilder {
    let builder = Client::builder()
        .user_agent("Deskpost")
        .referer(false)
        .https_only(!local)
        .redirect(redirect::Policy::limited(MAX_REDIRECTS))
        .connect_timeout(limits.connect)
        .read_timeout(limits.silence)
        .timeout(limits.total);
    if local { builder.no_proxy() } else { builder }
}

/// `progress` hears each new percentage, if the server says how much there is.
pub(crate) async fn fetch(
    client: &Client,
    url: &str,
    limits: &Limits,
    progress: impl Fn(u8),
) -> Answer<Vec<u8>> {
    let request = client.get(url).header(ACCEPT, limits.accept);
    let mut response = request.send().await?.error_for_status()?;
    let length = response.content_length().unwrap_or(0);
    let mut data = Vec::new();
    let mut told = 0;
    while let Some(chunk) = response.chunk().await? {
        if data.len() + chunk.len() > limits.bytes {
            return Err("the answer is too large".into());
        }
        data.extend_from_slice(&chunk);
        let percent = (data.len() as u64 * 100).checked_div(length).unwrap_or(0);
        let percent = u8::try_from(percent).unwrap_or(100);
        if percent > told {
            told = percent;
            progress(percent);
        }
    }
    Ok(data)
}

/// Made by `.github/scripts/feed.mjs`. Not signed, so nothing in it is trusted.
#[derive(Deserialize)]
struct Feed {
    version: Version,
    minimum_macos: Option<String>,
    platforms: HashMap<String, File>,
}

#[derive(Deserialize)]
struct File {
    url: String,
    signature: String,
}

/// What a check found.
#[derive(Debug, PartialEq)]
pub(crate) enum Found {
    Status(UpdateStatus),
    /// A newer version that a Mac can download.
    Release(Release),
}

#[derive(Debug, PartialEq)]
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "only a Mac downloads it")
)]
pub(crate) struct Release {
    pub version: String,
    pub url: String,
    pub signature: String,
}

/// `system` is the version of macOS. It is compared only on a Mac.
pub(crate) fn read(
    feed: &[u8],
    releases: &str,
    place: UpdatePlace,
    running: &str,
    system: &[isize],
) -> Answer<Found> {
    let mut feed: Feed = serde_json::from_slice(feed)?;
    // No release has one, and the user would read whatever it says.
    if !feed.version.build.is_empty() {
        return Err("its version has a build part".into());
    }
    let mac = place == UpdatePlace::Mac;
    let name = if mac {
        format!("darwin-{}", std::env::consts::ARCH)
    } else {
        "linux-x86_64-deb".to_owned()
    };
    // Looked at also when nothing is new. Then a mistake in the feed shows
    // before the next version, which could not mend it.
    let file = feed.platforms.remove(&name);
    let File { url, signature } = file.ok_or("it lacks this system")?;
    let needs = feed.minimum_macos.unwrap_or_default();
    let too_old = mac && system < &*numbers(&needs)?;

    let running = Version::parse(running)?;
    let pre_release = !feed.version.pre.is_empty() && running.pre.is_empty();
    if pre_release || feed.version.cmp_precedence(&running).is_le() {
        let checked_at = now();
        return Ok(Found::Status(UpdateStatus::UpToDate { checked_at }));
    }
    let version = feed.version.to_string();
    if too_old {
        return Ok(Found::Status(UpdateStatus::MacTooOld { version, needs }));
    }
    if mac && !signature.is_empty() {
        if !is_file_of(releases, &version, &url) {
            return Err("its archive is somewhere else".into());
        }
        return Ok(Found::Release(Release {
            version,
            url,
            signature,
        }));
    }
    let offer = if mac {
        UpdateOffer::Unsigned
    } else {
        UpdateOffer::Package
    };
    Ok(Found::Status(UpdateStatus::Available { version, offer }))
}

/// True for a plain name in the folder of that version.
fn is_file_of(releases: &str, version: &str, url: &str) -> bool {
    url.strip_prefix(&format!("{releases}/download/v{version}/"))
        .is_some_and(|name| {
            name.starts_with(|first: char| first.is_ascii_alphanumeric())
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c))
        })
}

/// Such as "15" or "15.4.1", and nothing else.
fn numbers(version: &str) -> Answer<Vec<isize>> {
    let parts: Vec<_> = version.split('.').collect();
    let plain = |part: &&str| part.len() <= 3 && part.bytes().all(|byte| byte.is_ascii_digit());
    if parts.len() > 3 || !parts.iter().all(plain) {
        return Err("the macOS it needs is not a version".into());
    }
    Ok(parts
        .into_iter()
        .map(str::parse)
        .collect::<Result<_, _>>()?)
}

#[cfg(target_os = "macos")]
pub(crate) fn system() -> Vec<isize> {
    let version = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    vec![
        version.majorVersion,
        version.minorVersion,
        version.patchVersion,
    ]
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn system() -> Vec<isize> {
    Vec::new()
}
