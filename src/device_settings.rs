//! Answers the device's Settings page: reads and changes the PC's settings. Settings are never
//! game actions. A device can't pair, forget devices or touch the game link (passphrase, port,
//! link test, setup): the protocol has no such asks, so those stay on the PC (by design).
//! Clearing the session log or changing the log days asks the app that runs DoreenOS (tray or terminal) to restart it,
//! right after the device got its answer.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::checklists::ChecklistStore;
use doreenos_core::protocol::{PcSettings, SettingsAsk, SettingsReply, UpdateCheck};
use doreenos_link::input::SettingsRequest;
use doreenos_link::settings::Settings;
use tokio::sync::{mpsc, watch};
use tracing::warn;

/// What the device's Settings page asks the app that runs DoreenOS to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostRequest {
    /// Stop DoreenOS and start it again, so a cleared session log, new log days or a new
    /// network address take effect.
    Restart,
}

/// Written by "clear session log"; the next start deletes the session file and the logbook, then
/// this marker.
pub const CLEAR_MARKER: &str = "session.clear";

/// How long the device gets to read its answer before a restart drops the link.
const RESTART_DELAY: Duration = Duration::from_millis(600);

/// What the Settings handler needs.
pub(crate) struct Ctx {
    pub(crate) dir: PathBuf,
    /// Where the session and the logbook live: `dir`, or its test folder for a fake game.
    pub(crate) journal_dir: PathBuf,
    pub(crate) host: mpsc::UnboundedSender<HostRequest>,
    /// What the tray app last said about updates.
    pub(crate) update: watch::Receiver<UpdateCheck>,
    /// The player's checklists, for the count of changed ones.
    pub(crate) checklists: ChecklistStore,
}

/// Answers every Settings ask until the link server goes away.
pub(crate) async fn run(mut asks: mpsc::Receiver<SettingsRequest>, ctx: Ctx) {
    while let Some(request) = asks.recv().await {
        let (reply, after) = answer(&ctx, request.ask());
        request.answer(reply);
        if let Some(wanted) = after {
            if wanted == HostRequest::Restart {
                tokio::time::sleep(RESTART_DELAY).await;
            }
            let _ = ctx.host.send(wanted);
        }
    }
}

/// The answer to one ask, and what the host app should do once it's sent.
pub(crate) fn answer(ctx: &Ctx, ask: &SettingsAsk) -> (SettingsReply, Option<HostRequest>) {
    let done = |text: &str| SettingsReply {
        ok: true,
        text: text.into(),
        ..SettingsReply::default()
    };
    let failed = |text: String| SettingsReply {
        ok: false,
        text,
        ..SettingsReply::default()
    };
    let mut settings = Settings::load_or_create(&ctx.dir).unwrap_or_default();
    let (mut reply, after) = match ask {
        SettingsAsk::Read => (done(""), None),
        SettingsAsk::SetLogDays { days } => {
            settings.log_days = *days;
            save(ctx, &settings, "SAVED", true)
        }
        SettingsAsk::SetSafeReturn { percent } if !(10..=90).contains(percent) => {
            (failed("Use 10 to 90 %".into()), None)
        }
        SettingsAsk::SetSafeReturn { percent } => {
            settings.safe_return = *percent;
            doreenos_core::derive::set_safe_return(*percent);
            save(ctx, &settings, "SAVED", false)
        }
        SettingsAsk::ClearLog => match write_marker(&ctx.journal_dir) {
            Ok(()) => (done("CLEARED · RESTARTING"), Some(HostRequest::Restart)),
            Err(error) => (failed(format!("Could not clear the log: {error}")), None),
        },
    };
    reply.state = Some(state(ctx));
    (reply, after)
}

/// Asks the next start to clear the session and the logbook.
fn write_marker(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(CLEAR_MARKER), "")
}

/// Saves the settings file; `restart` when the change needs a new start.
fn save(
    ctx: &Ctx,
    settings: &Settings,
    text: &str,
    restart: bool,
) -> (SettingsReply, Option<HostRequest>) {
    match settings.save(&ctx.dir) {
        Ok(()) => (
            SettingsReply {
                ok: true,
                text: text.into(),
                ..SettingsReply::default()
            },
            restart.then_some(HostRequest::Restart),
        ),
        Err(error) => {
            warn!("could not save the settings: {error:#}");
            (
                SettingsReply {
                    ok: false,
                    text: format!("Could not save: {error}"),
                    ..SettingsReply::default()
                },
                None,
            )
        }
    }
}

/// The settings as the device shows them.
fn state(ctx: &Ctx) -> PcSettings {
    let settings = Settings::load_or_create(&ctx.dir).unwrap_or_default();
    PcSettings {
        log_days: settings.log_days,
        safe_return: settings.safe_return,
        update: ctx.update.borrow().clone(),
        checklists: ctx.checklists.count(),
    }
}

#[cfg(test)]
mod tests;
