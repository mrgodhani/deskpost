//! Asks GitHub for the newest version. Not part of the app on Windows, where
//! the store updates it.

use std::collections::HashMap;
use std::error::Error;
use std::time::Duration;

use reqwest::header::ACCEPT;
use reqwest::{Client, ClientBuilder, redirect};
use semver::Version;
use serde::Deserialize;
use serde::de::IgnoredAny;
use sortwren_core::model::{UpdateOffer, UpdatePlace, UpdateStatus};

use crate::state::now;

/// The user only hears that there was no answer. The reason goes to the terminal.
pub(crate) type Answer<T> = Result<T, Box<dyn Error + Send + Sync>>;

const MAX_REDIRECTS: usize = 5;

pub(crate) struct Limits {
    pub connect: Duration,
    pub total: Duration,
    pub bytes: usize,
}

pub(crate) const FEED: Limits = Limits {
    connect: Duration::from_secs(10),
    total: Duration::from_secs(30),
    bytes: 256 * 1024,
};

/// The name is all that it says about itself. `local` is for tests: a server on
/// the same computer has no TLS and is not behind a proxy.
pub(crate) fn client(limits: &Limits, local: bool) -> ClientBuilder {
    let builder = Client::builder()
        .user_agent("Sortwren")
        .referer(false)
        .https_only(!local)
        .redirect(redirect::Policy::limited(MAX_REDIRECTS))
        .connect_timeout(limits.connect)
        .timeout(limits.total);
    if local { builder.no_proxy() } else { builder }
}

pub(crate) async fn fetch(client: &Client, url: &str, limits: &Limits) -> Answer<Vec<u8>> {
    let request = client.get(url).header(ACCEPT, "application/json");
    let mut response = request.send().await?.error_for_status()?;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if data.len() + chunk.len() > limits.bytes {
            return Err("the answer is too large".into());
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

/// Made by `.github/scripts/feed.mjs`. Not signed, so nothing in it is trusted.
#[derive(Deserialize)]
struct Feed {
    version: Version,
    minimum_macos: Option<String>,
    platforms: HashMap<String, IgnoredAny>,
}

/// `system` is the version of macOS. It is compared only on a Mac.
pub(crate) fn read(
    feed: &[u8],
    place: UpdatePlace,
    running: &str,
    system: &[isize],
) -> Answer<UpdateStatus> {
    let feed: Feed = serde_json::from_slice(feed)?;
    let mac = place == UpdatePlace::Mac;
    let name = if mac {
        format!("darwin-{}", std::env::consts::ARCH)
    } else {
        "linux-x86_64-deb".to_owned()
    };
    // Looked at also when nothing is new. Then a mistake in the feed shows
    // before the next version, which could not mend it.
    feed.platforms.get(&name).ok_or("it lacks this system")?;
    let needs = feed.minimum_macos.unwrap_or_default();
    let too_old = mac && system < &*numbers(&needs)?;

    let running = Version::parse(running)?;
    let pre_release = !feed.version.pre.is_empty() && running.pre.is_empty();
    if pre_release || feed.version.cmp_precedence(&running).is_le() {
        return Ok(UpdateStatus::UpToDate { checked_at: now() });
    }
    let version = feed.version.to_string();
    if too_old {
        return Ok(UpdateStatus::MacTooOld { version, needs });
    }
    let offer = if mac {
        // TODO: download it if it has a signature. Until then the user does.
        UpdateOffer::Unsigned
    } else {
        UpdateOffer::Package
    };
    Ok(UpdateStatus::Available { version, offer })
}

fn numbers(version: &str) -> Answer<Vec<isize>> {
    Ok(version
        .split('.')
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
