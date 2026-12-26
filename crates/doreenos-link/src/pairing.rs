use crate::store::{SecretStore, StoreError};
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use rand::random_range;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant, SystemTime};
use subtle::ConstantTimeEq;

/// A 6-digit pairing code, shown on the PC and typed on the device. Valid for 5 minutes, once.
#[derive(Debug, Clone, PartialEq)]
pub struct PairingCode(String);

/// The secret a paired device keeps in its cookie: 32 random bytes as base64url text.
/// Its `Debug` output hides the value, so it never ends up in a log.
pub struct DeviceToken(String);

/// The SHA-256 fingerprint of a [`DeviceToken`]. The PC stores only this, never the token itself.
///
/// Saved as base64url text (43 characters) rather than 32 numbers, to keep the saved list small.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct TokenHash([u8; 32]);

impl std::fmt::Debug for DeviceToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DeviceToken(***)")
    }
}

impl PairingCode {
    /// Makes a new random code, zero-padded to 6 digits.
    fn random() -> Self {
        let code: u32 = random_range(0..1_000_000);
        PairingCode(format!("{code:06}"))
    }

    /// The text, for showing on the PC screen.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl DeviceToken {
    /// Makes a new token from 32 bytes of secure randomness.
    pub fn random() -> Self {
        let mut bytes = [0u8; 32];
        rand::fill(&mut bytes);
        DeviceToken(BASE64_URL_SAFE_NO_PAD.encode(bytes))
    }

    /// The text, for putting in the device's cookie. Never show or log it.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Wraps a token the device sent back in its cookie, so the registry can look it up.
    pub(crate) fn presented(text: &str) -> Self {
        DeviceToken(text.to_owned())
    }
}

impl TokenHash {
    /// Hashes a token, for storing and for looking it up later.
    pub(crate) fn of(token: &DeviceToken) -> Self {
        TokenHash(Sha256::digest(token.0.as_bytes()).into())
    }

    /// Compares in constant time, so how long it takes doesn't hint at how close a guess was.
    pub(crate) fn is(&self, other: &TokenHash) -> bool {
        self.0.ct_eq(&other.0).into()
    }
}

impl From<TokenHash> for String {
    fn from(hash: TokenHash) -> String {
        BASE64_URL_SAFE_NO_PAD.encode(hash.0)
    }
}

impl TryFrom<String> for TokenHash {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let bytes = BASE64_URL_SAFE_NO_PAD
            .decode(text)
            .map_err(|_| "token hash is not base64url")?;
        let bytes: [u8; 32] = bytes.try_into().map_err(|_| "token hash is not 32 bytes")?;
        Ok(TokenHash(bytes))
    }
}

/// How long a pairing code stays valid.
const CODE_LIFETIME: Duration = Duration::from_secs(5 * 60);
/// Wrong codes allowed before pairing locks.
const MAX_WRONG: u32 = 5;
/// How long pairing stays locked after too many wrong codes.
const LOCKOUT: Duration = Duration::from_secs(60);

/// Device names longer than this are cut, so a bad client can't fill the store.
const MAX_NAME_CHARS: usize = 32;
/// The most devices that can be paired at once.
///
/// The list is saved as one Windows Credential Manager entry, which holds at most 2,560 bytes.
/// One device takes up to about 170 bytes, so 10 leaves a safe margin.
pub const MAX_DEVICES: usize = 10;
/// The name a device gets when the one it sent is empty once cleaned.
const FALLBACK_NAME: &str = "Device";
/// The secret store entry that holds the paired-device list.
const DEVICES_KEY: &str = "devices";

/// Why a typed pairing code was not accepted. The device shows these to the user.
#[derive(Debug, PartialEq, thiserror::Error, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum PairError {
    /// Too many wrong codes: pairing is closed for a moment.
    #[error("pairing is locked, try again in {for_secs} s")]
    Locked {
        /// Seconds until pairing opens again.
        for_secs: u64,
    },
    /// No code is active: start pairing on the PC first.
    #[error("no pairing code is active")]
    NoCode,
    /// The code is older than 5 minutes.
    #[error("the pairing code expired")]
    Expired,
    /// The code did not match.
    #[error("wrong code, {left} tries left")]
    Wrong {
        /// Wrong tries left before pairing locks.
        left: u32,
    },
    /// [`MAX_DEVICES`] devices are already paired: forget one on the PC first.
    #[error("too many devices are paired")]
    Full,
}

/// Why a device could not be renamed.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum RenameError {
    /// No paired device has that id, for example because it was just forgotten.
    #[error("that device is no longer paired")]
    UnknownDevice,
    /// The new name has no visible characters.
    #[error("the name can't be empty")]
    EmptyName,
}

/// What the device's pairing screen needs to know before the user types a code
#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PairingStatus {
    /// A code is active and still valid
    Open {
        /// Seconds until the code stops working
        expires_in_secs: u64,
    },
    /// Too many wrong codes: pairing is closed for a moment
    Locked {
        /// Seconds until pairing opens again
        for_secs: u64,
    },
    /// No code is active, or it expired: start pairing on the PC
    Closed,
}

/// A device name as it is shown and saved: control characters dropped, spaces trimmed at
/// both ends, and cut to 32 characters. Can be empty; the caller decides what that means.
fn clean_name(name: &str) -> String {
    let visible: String = name.chars().filter(|c| !c.is_control()).collect();
    visible.trim().chars().take(MAX_NAME_CHARS).collect()
}

/// Whole seconds left, rounded up and at least 1, so a countdown never shows 0 while
/// something is still valid.
fn secs_left(left: Duration) -> u64 {
    let rounded_up = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    rounded_up.max(1)
}

/// The pairing state on the PC: the active code, wrong tries, and the lockout.
///
/// Time is passed in as `now`, like the resolver, so tests can jump ahead without waiting.
#[derive(Default)]
pub struct Pairing {
    /// The current pairing code, if any, and when it was created.
    code: Option<(PairingCode, Instant)>,
    /// Wrong codes since the last new code or lockout.
    wrong: u32,
    /// While set and in the future, every attempt is refused.
    locked_until: Option<Instant>,
}

impl Pairing {
    /// Makes a new code and replaces any old one. Wrong tries and the lockout start over.
    pub fn start(&mut self, now: Instant) -> PairingCode {
        let code = PairingCode::random();
        self.code = Some((code.clone(), now));
        self.wrong = 0;
        self.locked_until = None;
        code
    }

    /// Checks a code typed on the device. The right code gives a new device token
    /// and is used up; anything else says why it failed.
    pub fn try_code(&mut self, typed: &str, now: Instant) -> Result<DeviceToken, PairError> {
        if let Some(until) = self.locked_until {
            if now < until {
                return Err(PairError::Locked {
                    for_secs: secs_left(until - now),
                });
            }
            self.locked_until = None;
        }

        let Some((code, created)) = &self.code else {
            return Err(PairError::NoCode);
        };

        if now.duration_since(*created) > CODE_LIFETIME {
            self.code = None;
            return Err(PairError::Expired);
        }

        if typed != code.as_str() {
            self.wrong += 1;
            if self.wrong >= MAX_WRONG {
                self.wrong = 0;
                self.locked_until = Some(now + LOCKOUT);
                return Err(PairError::Locked {
                    for_secs: LOCKOUT.as_secs(),
                });
            }
            return Err(PairError::Wrong {
                left: MAX_WRONG - self.wrong,
            });
        }

        self.code = None; // single use
        Ok(DeviceToken::random())
    }

    /// Says whether a code can be typed right now, without changing anything.
    pub fn status(&self, now: Instant) -> PairingStatus {
        if let Some(until) = self.locked_until
            && now < until
        {
            return PairingStatus::Locked {
                for_secs: secs_left(until - now),
            };
        }

        match &self.code {
            Some((_, created)) if now.duration_since(*created) <= CODE_LIFETIME => {
                let left = CODE_LIFETIME - now.duration_since(*created);
                PairingStatus::Open {
                    expires_in_secs: secs_left(left),
                }
            }
            _ => PairingStatus::Closed,
        }
    }
}

/// One paired device
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    /// A number that stays the same for this device, used to forget it.
    pub id: u32,
    /// The name the device gave when it paired, such as "device".
    pub name: String,
    /// The fingerprint of its token. The token itself is never stored.
    pub token_hash: TokenHash,
    /// When it paired. `SystemTime`, not `Instant`, because this gets saved to disk.
    pub paired_at: SystemTime,
}

/// The VR panel's id. It isn't in the list below: DoreenOS starts the panel itself and lets it in
/// with a new token each time (see [`LinkState::let_panel_in`](crate::server::LinkState::let_panel_in)).
/// Paired devices count from 1.
pub const PANEL: u32 = 0;

/// Every paired device. Only token hashes are kept, so a copy of this list can't be used to connect.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct DeviceRegistry {
    devices: Vec<Device>,
    next_id: u32,
}

impl DeviceRegistry {
    /// Remembers a newly paired device and returns its id.
    ///
    /// The name is cleaned like a rename (see [`DeviceRegistry::rename`]); a name that ends up
    /// empty becomes "Device". Check [`DeviceRegistry::is_full`] first: `add` itself doesn't.
    pub fn add(&mut self, name: &str, token: &DeviceToken, at: SystemTime) -> u32 {
        let mut name = clean_name(name);
        if name.is_empty() {
            name = FALLBACK_NAME.to_owned();
        }
        self.next_id += 1;
        let id = self.next_id;
        self.devices.push(Device {
            id,
            name,
            token_hash: TokenHash::of(token),
            paired_at: at,
        });
        id
    }

    /// Finds the device that owns `token`, if any.
    pub fn find(&self, token: &DeviceToken) -> Option<&Device> {
        let wanted = TokenHash::of(token);
        self.devices
            .iter()
            .find(|device| device.token_hash.is(&wanted))
    }

    /// Gives a device a new name, chosen on the PC. Spaces at either end and control
    /// characters are dropped, and the name is cut to 32 characters, like at pairing.
    pub fn rename(&mut self, id: u32, name: &str) -> Result<(), RenameError> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err(RenameError::EmptyName);
        }
        let device = self
            .devices
            .iter_mut()
            .find(|device| device.id == id)
            .ok_or(RenameError::UnknownDevice)?;
        device.name = name;
        Ok(())
    }

    /// Forgets a device. Returns `false` if no device had that id.
    pub fn forget(&mut self, id: u32) -> bool {
        let before = self.devices.len();
        self.devices.retain(|device| device.id != id);
        self.devices.len() != before
    }

    /// True when [`MAX_DEVICES`] devices are paired and no more can be added.
    pub fn is_full(&self) -> bool {
        self.devices.len() >= MAX_DEVICES
    }

    /// All paired devices, oldest first.
    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    /// Reads the saved list from `store`. Nothing saved yet means an empty list.
    ///
    /// A saved list that can't be read (damaged, or from an incompatible version) is
    /// dropped with a warning: devices then simply pair again.
    pub fn load(store: &dyn SecretStore) -> Result<Self, StoreError> {
        let Some(json) = store.get(DEVICES_KEY)? else {
            return Ok(DeviceRegistry::default());
        };
        match serde_json::from_str(&json) {
            Ok(registry) => Ok(registry),
            Err(error) => {
                tracing::warn!(%error, "saved device list is unreadable, starting with none");
                Ok(DeviceRegistry::default())
            }
        }
    }

    /// Saves the whole list to `store`, replacing the old copy.
    pub fn save(&self, store: &dyn SecretStore) -> Result<(), StoreError> {
        // Serializing plain structs and strings can't fail, so expect is safe here.
        let json = serde_json::to_string(self).expect("device list serializes");
        store.set(DEVICES_KEY, &json)
    }
}

#[cfg(test)]
mod tests;
