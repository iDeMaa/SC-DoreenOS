//! The update notice: looks for a newer DoreenOS and remembers what it already told you.
//!
//! The PC asks GitHub for the newest release of the public repository ([`REPOSITORY`]) and
//! compares its version with its own. The request says nothing about this PC, and no installer
//! is downloaded.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use anyhow::Context;
use doreenos_core::protocol::UpdateCheck;
use semver::Version;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tracing::warn;

/// The public repository whose releases count, as `owner/name`. While it
/// doesn't exist or has no release, a check fails quietly.
pub const REPOSITORY: &str = "iDeMaa/SC-DoreenOS";

/// How long after the start the first check runs.
pub const FIRST_CHECK: Duration = Duration::from_secs(60);

/// How long until the next check, also after one that failed.
pub const NEXT_CHECK: Duration = Duration::from_secs(24 * 60 * 60);

/// The file inside the settings folder that holds [`Saved`].
const FILE_NAME: &str = "updates.toml";

/// The newest DoreenOS, as its GitHub release describes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: Version,
    /// When it was published, such as `2027-01-04T18:30:00Z`.
    pub date: String,
    /// "What's new", one line each.
    pub news: Vec<String>,
}

/// The parts of GitHub's answer we use.
#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    published_at: String,
    /// The release notes, in Markdown. `null` when there are none.
    body: Option<String>,
}

/// What stays between runs.
#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Settings › "Check for updates".
    check: bool,
    /// The version the last Windows notification was about.
    notified: Option<Version>,
}

impl Default for Saved {
    fn default() -> Self {
        Saved {
            check: true,
            notified: None,
        }
    }
}

/// How the newest look at GitHub went.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LastCheck {
    pub at: SystemTime,
    /// `false` when GitHub gave no usable answer.
    pub worked: bool,
}

/// The update notice's state, for the whole life of the tray app.
pub struct Updates {
    file: PathBuf,
    saved: Mutex<Saved>,
    /// The newer version, once a check found one.
    found: Mutex<Option<Release>>,
    /// The newest check since the start, if there was one.
    last_check: Mutex<Option<LastCheck>>,
    /// Starts a check now instead of at the next planned time.
    pub check_now: Notify,
}

impl Updates {
    /// Reads `updates.toml` from the settings folder. Missing or unreadable means the defaults.
    pub fn load(dir: &Path) -> Updates {
        let file = dir.join(FILE_NAME);
        let saved = match std::fs::read_to_string(&file) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|error| {
                warn!(%error, "{FILE_NAME} has a mistake, using the defaults");
                Saved::default()
            }),
            Err(_) => Saved::default(),
        };
        Updates {
            file,
            saved: Mutex::new(saved),
            found: Mutex::new(None),
            last_check: Mutex::new(None),
            check_now: Notify::new(),
        }
    }

    /// Whether "Check for updates" is on.
    pub fn enabled(&self) -> bool {
        self.saved.lock().unwrap().check
    }

    /// Turns "Check for updates" on or off. Off also forgets the version found.
    pub fn set_enabled(&self, on: bool) {
        self.change(|saved| saved.check = on);
        if on {
            self.check_now.notify_one();
        } else {
            *self.found.lock().unwrap() = None;
        }
    }

    /// The newer version, if there is one.
    pub fn found(&self) -> Option<Release> {
        self.found.lock().unwrap().clone()
    }

    /// When the newest check since the start ran, and whether it worked.
    pub fn last_check(&self) -> Option<LastCheck> {
        *self.last_check.lock().unwrap()
    }

    /// Remembers that a check just ended.
    pub fn checked(&self, worked: bool) {
        let at = SystemTime::now();
        *self.last_check.lock().unwrap() = Some(LastCheck { at, worked });
    }

    /// What devices get to know.
    pub fn state(&self) -> UpdateCheck {
        match self.found() {
            _ if !self.enabled() => UpdateCheck::Off,
            Some(release) => UpdateCheck::Available {
                version: release.version.to_string(),
            },
            None => UpdateCheck::On,
        }
    }

    /// Takes in the newest release. `true` if Windows should notify: the version is
    /// newer than `installed` and no notification was about it yet.
    pub fn take_in(&self, release: Release, installed: &Version) -> bool {
        let version = release.version.clone();
        let newer = version > *installed;
        *self.found.lock().unwrap() = newer.then_some(release);
        if !newer || self.saved.lock().unwrap().notified.as_ref() == Some(&version) {
            return false;
        }
        self.change(|saved| saved.notified = Some(version));
        true
    }

    /// Changes the saved values and writes them. If writing fails they still count until Quit.
    fn change(&self, change: impl FnOnce(&mut Saved)) {
        let mut saved = self.saved.lock().unwrap();
        change(&mut saved);
        let text = toml::to_string(&*saved).expect("plain values serialize");
        if let Err(error) = std::fs::write(&self.file, text) {
            warn!(%error, "could not save {FILE_NAME}");
        }
    }
}

/// Where GitHub describes the newest release. It skips drafts and pre-releases.
pub fn newest_release_url() -> String {
    format!("https://api.github.com/repos/{REPOSITORY}/releases/latest")
}

/// Where "Get the installer" goes. Built here, so GitHub's answer can't send you elsewhere.
pub fn release_page() -> String {
    format!("https://github.com/{REPOSITORY}/releases/latest")
}

/// The public repository, for the About links.
pub fn repository_page() -> String {
    format!("https://github.com/{REPOSITORY}")
}

/// Asks for the newest release. GitHub wants to know which program asks, so the request says
/// "DoreenOS", but no version, name or id.
pub async fn fetch(url: &str) -> anyhow::Result<Release> {
    let text = reqwest::Client::builder()
        .user_agent("DoreenOS")
        .timeout(Duration::from_secs(20))
        .build()?
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let answer: Answer = serde_json::from_str(&text).context("GitHub's answer has changed")?;
    let version = answer.tag_name.trim_start_matches('v');
    Ok(Release {
        version: Version::parse(version)
            .with_context(|| format!("the release tag `{}` is no version", answer.tag_name))?,
        date: answer.published_at,
        news: news(&answer.body.unwrap_or_default()),
    })
}

/// "What's new" from the release notes: every line that starts with `-` or `*`, without the
/// Markdown marks for bold and code.
fn news(notes: &str) -> Vec<String> {
    notes
        .lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")))
        .map(|line| line.replace("**", "").replace('`', "").trim().to_owned())
        .collect()
}

#[cfg(test)]
mod tests;
