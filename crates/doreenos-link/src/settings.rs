use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};

/// The game's telemetry port unless the player changed it in the game.
pub const GAME_PORT: u16 = 2942;

/// The file name inside the settings folder.
const FILE_NAME: &str = "settings.toml";

/// The settings file's version. Version 1 came with the logbook (v0.3).
const VERSION: u32 = 1;

/// Written above the values, so someone opening the file knows what it is.
const HEADER: &str = "# DoreenOS settings. Edit while DoreenOS is closed.\n\
                      # link_ip: the network address the device connects to.\n\
                      # version: leave this one alone.\n\
                      # log_days: days of log entries to keep (0 keeps everything).\n\
                      # game_port: the game's telemetry port (always on 127.0.0.1).\n\
                      # safe_return: the EVA safe-return point, in % of suit oxygen.\n\n";

/// What DoreenOS remembers between runs, kept in `%APPDATA%\DoreenOS\settings.toml`.
///
/// `#[serde(default)]` means any value missing from the file takes its value from
/// [`Settings::default`], so an older or hand-trimmed file still loads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Which DoreenOS wrote the file, see [`Settings::load_or_create`]. Files from before the
    /// logbook have none and read as 0.
    #[serde(default)]
    pub version: u32,
    /// The address to listen on. `None` until one is picked; see [`Settings::load_or_create`].
    pub link_ip: Option<IpAddr>,
    /// The port for the device app (HTTPS).
    pub https_port: u16,
    /// The helper port that serves the CA certificate and the install guide.
    pub http_port: u16,
    /// How many days of log entries the PC keeps, in the logbook too. 0 keeps everything.
    pub log_days: u32,
    /// The game's telemetry port. The game listens on 127.0.0.1 only.
    pub game_port: u16,
    /// The EVA safe-return point, in % of suit oxygen.
    pub safe_return: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: VERSION,
            link_ip: None,
            https_port: crate::server::LINK_PORT,
            http_port: 7321,
            log_days: 0,
            game_port: GAME_PORT,
            safe_return: 40,
        }
    }
}

/// Why the settings file could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// Reading, writing or creating the folder failed.
    #[error("could not use {path}")]
    Io {
        /// The file or folder involved.
        path: PathBuf,
        /// What the operating system said.
        source: std::io::Error,
    },
    /// The file exists but isn't valid TOML, or a value has the wrong type.
    #[error("{path} has a mistake")]
    Parse {
        /// The settings file.
        path: PathBuf,
        /// What's wrong, with line and column.
        source: toml::de::Error,
    },
}

impl Settings {
    /// Reads `settings.toml` from `dir`. A missing file or a missing `link_ip` is filled in:
    /// the best private network address is picked and the file is saved, so you can see and
    /// change the choice.
    ///
    /// A file from before the logbook gets `log_days = 0` once: its 7 was only the default then,
    /// and the logbook is meant to keep everything unless the player picks a shorter time.
    pub fn load_or_create(dir: &Path) -> Result<Settings, SettingsError> {
        let path = dir.join(FILE_NAME);
        let mut settings = match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|source| SettingsError::Parse {
                path: path.clone(),
                source,
            })?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(source) => return Err(SettingsError::Io { path, source }),
        };

        let old = settings.version < VERSION;
        if old {
            settings.version = VERSION;
            settings.log_days = 0;
        }
        let mut found_ip = false;
        if settings.link_ip.is_none() {
            let found = if_addrs::get_if_addrs()
                .map(|interfaces| pick_lan_ip(interfaces.iter().map(|i| i.ip())))
                .unwrap_or(None);
            match found {
                Some(ip) => {
                    settings.link_ip = Some(IpAddr::V4(ip));
                    found_ip = true;
                }
                // Not saved, so the next start looks again (the Wi-Fi may be up by then).
                None => tracing::warn!("no private network address found, using this PC only"),
            }
        }
        if old || found_ip {
            settings.save(dir)?;
        }
        Ok(settings)
    }

    /// Writes the settings to `dir/settings.toml`, creating the folder if needed.
    pub fn save(&self, dir: &Path) -> Result<(), SettingsError> {
        std::fs::create_dir_all(dir).map_err(|source| SettingsError::Io {
            path: dir.to_owned(),
            source,
        })?;
        // A struct of plain values always turns into TOML, so expect is safe here.
        let text = format!(
            "{HEADER}{}",
            toml::to_string(self).expect("settings serialize")
        );
        let path = dir.join(FILE_NAME);
        std::fs::write(&path, text).map_err(|source| SettingsError::Io { path, source })
    }

    /// The game's telemetry address: always this PC, on `game_port`.
    pub fn game_addr(&self) -> String {
        format!("127.0.0.1:{}", self.game_port)
    }

    /// Where the plain-HTTP helper listens: `link_ip` and `http_port`.
    pub fn helper_addr(&self) -> SocketAddr {
        SocketAddr::new(self.link_addr().ip(), self.http_port)
    }

    /// Where the device app listens: `link_ip` and `https_port`, or this PC only if no
    /// address is set.
    pub fn link_addr(&self) -> SocketAddr {
        let ip = self.link_ip.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
        SocketAddr::new(ip, self.https_port)
    }
}

/// The settings folder: `%APPDATA%\DoreenOS` on Windows. `None` if `APPDATA` isn't set.
pub fn default_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join("DoreenOS"))
}

/// Picks the address a device on your home Wi-Fi is most likely to reach.
///
/// Only private IPv4 addresses count. Home routers almost always use `192.168.x.x`, so those
/// win, then `10.x.x.x`, then `172.16-31.x.x`, which is also what WSL and Hyper-V adapters
/// use. Within a group, the first one listed wins.
pub fn pick_lan_ip(addresses: impl Iterator<Item = IpAddr>) -> Option<Ipv4Addr> {
    addresses
        .filter_map(|ip| match ip {
            IpAddr::V4(v4) if v4.is_private() => Some(v4),
            _ => None,
        })
        // min_by_key keeps the first of equal keys, so the OS order breaks ties.
        .min_by_key(|ip| match ip.octets() {
            [192, 168, ..] => 0,
            [10, ..] => 1,
            _ => 2,
        })
}

#[cfg(test)]
mod tests;
