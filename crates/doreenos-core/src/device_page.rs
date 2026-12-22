//! Which page one device shows: the automatic pick, or the page the player pinned on it.

use crate::context::Context;

/// One device's page choice. Starts on auto.
///
/// A pin holds in the seat, on foot and in EVA, until the player picks another page or auto.
/// Urgent pages (Offline, Not in game, Downed) cover it only for as long as they last.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DevicePage {
    pin: Option<Context>,
}

impl DevicePage {
    /// The player's choice on the device: `Some` pins that page, `None` follows auto.
    pub fn choose(&mut self, page: Option<Context>) {
        self.pin = page;
    }

    /// The pinned page, also while an urgent page covers it.
    pub fn pin(&self) -> Option<Context> {
        self.pin
    }

    /// Whether the pinned page is the one on screen.
    pub fn is_pinned(&self, auto: Context) -> bool {
        self.pin.is_some() && !auto.is_urgent()
    }

    /// The page to draw while `auto` is the automatic pick.
    pub fn shown(&self, auto: Context) -> Context {
        self.pin.filter(|_| self.is_pinned(auto)).unwrap_or(auto)
    }
}

#[cfg(test)]
mod tests;
