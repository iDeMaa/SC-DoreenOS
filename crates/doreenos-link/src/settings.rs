use crate::network::{self, Address, Pick};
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
                      # link_ip: the network address the device connects to. DoreenOS changes it when this PC\n\
                      # no longer has it.\n\
                      # old_link_ip: the address before that, until you close the notice about it.\n\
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
    /// The address to listen on. `None` until one is picked; see
    /// [`Settings::use_current_address`].
    pub link_ip: Option<IpAddr>,
    /// The address devices were paired on, while the window says that it changed.
    pub old_link_ip: Option<IpAddr>,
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
            old_link_ip: None,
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
    /// Reads `settings.toml` from `dir`. A missing file gives the defaults.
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
        if old {
            settings.save(dir)?;
        }
        Ok(settings)
    }

    /// Makes sure `link_ip` is an address this PC has (`found`, see [`network::pick`]), and
    /// returns the one to listen on. An address that isn't sure is not kept, so the next look
    /// picks again. Saves nothing: compare `link_ip` to see whether it changed.
    pub fn use_current_address(&mut self, found: &[Address]) -> Pick {
        let pick = network::pick(self.link_ip, found);
        if pick.sure && self.link_ip != Some(pick.ip) {
            // After two changes in a row, devices still know the first address.
            self.old_link_ip = self.old_link_ip.or(self.link_ip);
            if self.old_link_ip == Some(pick.ip) {
                self.old_link_ip = None;
            }
            self.link_ip = Some(pick.ip);
        }
        pick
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

#[cfg(test)]
mod tests;
