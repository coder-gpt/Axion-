//! In-app updates for Android. The release workflow publishes `api/version` and the APK to
//! GitHub Pages; the app compares, downloads, and hands the file to Android's installer.

// Only Android calls most of this; other builds still compile it for the tests.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use serde::Deserialize;

/// Set by the release workflow to the GitHub Pages address.
pub const BASE_URL: Option<&str> = option_env!("BLEND_UPDATE_URL");
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Release {
    pub version: String,
    /// File name next to the site root.
    pub apk: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release),
    Failed(String),
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|part| part.parse().ok()).collect()
}

/// Only a higher version counts: Android refuses downgrades, and a stale cache could offer one.
pub fn is_newer(remote: &str, current: &str) -> bool {
    matches!((numbers(remote), numbers(current)), (Some(r), Some(c)) if r > c)
}

pub fn parse(text: &str) -> Result<Release, String> {
    let release: Release = serde_json::from_str(text).map_err(|e| format!("bad version file: {e}"))?;
    let plain = release.apk.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if plain && release.apk.ends_with(".apk") && numbers(&release.version).is_some() {
        Ok(release)
    } else {
        Err("bad version file".into())
    }
}

#[cfg(target_os = "android")]
pub use android::{check, install};

#[cfg(not(target_os = "android"))]
pub fn check(_: Shared, _: eframe::egui::Context) {}
#[cfg(not(target_os = "android"))]
pub fn install(_: Release, _: Shared, _: eframe::egui::Context) {}

pub type Shared = std::sync::Arc<std::sync::Mutex<Status>>;

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use crate::platform;
    use eframe::egui::Context;

    fn set(shared: &Shared, ctx: &Context, status: Status) {
        if let Ok(mut s) = shared.lock() {
            *s = status;
        }
        ctx.request_repaint();
    }

    fn base() -> Result<String, String> {
        let url = BASE_URL.ok_or("this build has no update address")?;
        Ok(format!("{}/", url.trim_end_matches('/')))
    }

    /// A query that changes every time gets past the Pages cache.
    fn fresh(url: String) -> String {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        format!("{url}?t={}", now.map_or(0, |d| d.as_secs()))
    }

    pub fn check(shared: Shared, ctx: Context) {
        set(&shared, &ctx, Status::Checking);
        std::thread::spawn(move || {
            let status = base()
                .and_then(|base| platform::fetch_text(&fresh(format!("{base}api/version"))))
                .and_then(|text| parse(&text))
                .map(|release| {
                    if is_newer(&release.version, CURRENT) {
                        Status::Available(release)
                    } else {
                        Status::UpToDate
                    }
                })
                .unwrap_or_else(Status::Failed);
            set(&shared, &ctx, status);
        });
    }

    pub fn install(release: Release, shared: Shared, ctx: Context) {
        set(&shared, &ctx, Status::Downloading(release.clone()));
        std::thread::spawn(move || {
            let result = base().and_then(|base| {
                let name = format!("blend-rust-{}.apk", release.version);
                platform::download_and_install(&fresh(format!("{base}{}", release.apk)), &name)
            });
            // Offer it again in case the installer was dismissed.
            let status = match result {
                Ok(()) => Status::Available(release),
                Err(e) => Status::Failed(e),
            };
            set(&shared, &ctx, status);
        });
    }
}
