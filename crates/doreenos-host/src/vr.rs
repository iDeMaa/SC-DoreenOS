//! The VR switch. While it's on, DoreenOS keeps the VR panel's program running
//! (`src/bin/doreenos-vr.rs`), which waits for SteamVR by itself. While it's off, nothing of it
//! runs.
//!
//! The panel is a device without a pairing code: each start gets a new token, handed over on its
//! standard input and never saved. That input also ends the program: it closes when the switch
//! goes off, and Windows closes it when DoreenOS ends in any way.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Context;
use doreenos_link::pairing::DeviceToken;
use doreenos_link::server::LinkState;
use doreenos_vr::{HIDDEN, NO_HANDS, SHOWN, WAITING};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{Notify, watch};
use tracing::{info, warn};

/// The file inside the settings folder that holds [`Saved`].
const FILE_NAME: &str = "vr.toml";
/// The panel's program, next to this one.
const PROGRAM: &str = "doreenos-vr";
/// After this many crashes in a row DoreenOS gives up.
pub const TRIES: u32 = 3;

/// The waits, shorter in tests.
#[derive(Clone, Copy)]
struct Pace {
    /// Before the next start. SteamVR needs a moment to close; asking too early starts it again.
    rest: Duration,
    /// A panel that lasted this long worked: an older crash no longer counts.
    good: Duration,
    /// How long the program may take to end by itself.
    end: Duration,
}

const PACE: Pace = Pace {
    rest: Duration::from_secs(10),
    good: Duration::from_secs(300),
    end: Duration::from_secs(4),
};

/// What stays between runs.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    on: bool,
}

/// How the panel is doing, for Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "name", content = "start")]
pub enum State {
    Off,
    /// It waits for SteamVR.
    Waiting,
    /// It is there in SteamVR.
    Shown,
    /// The player hid it.
    Hidden,
    /// It is shown, but SteamVR sees no hand.
    NoHands,
    /// It crashed and starts again: the how-manieth start this is, of [`TRIES`].
    Again(u32),
    /// It crashed too often.
    Stopped,
}

/// The switch and the panel behind it, for the whole life of the tray app.
pub struct Vr {
    file: PathBuf,
    on: watch::Sender<bool>,
    /// "Try again" after it stopped.
    again: Notify,
    state: Mutex<State>,
    /// The token of the panel that runs now.
    token: Mutex<Option<DeviceToken>>,
}

/// How one run of the program ended.
#[derive(Debug, PartialEq)]
enum End {
    /// The switch went off.
    Off,
    /// By itself: SteamVR closed.
    Closed,
    Crashed(String),
}

impl Vr {
    /// Reads `vr.toml` from the settings folder. Missing or unreadable means off.
    pub fn load(dir: &Path) -> Vr {
        let file = dir.join(FILE_NAME);
        let saved = match std::fs::read_to_string(&file) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|error| {
                warn!(%error, "{FILE_NAME} has a mistake, so VR is off");
                Saved::default()
            }),
            Err(_) => Saved::default(),
        };
        Vr {
            file,
            on: watch::Sender::new(saved.on),
            again: Notify::new(),
            state: Mutex::new(State::Off),
            token: Mutex::new(None),
        }
    }

    pub fn is_on(&self) -> bool {
        *self.on.borrow()
    }

    pub fn state(&self) -> State {
        *self.state.lock().unwrap()
    }

    /// Turns the panel on or off and remembers it. The error text is for people.
    pub fn turn(&self, on: bool) -> Result<(), String> {
        let text = toml::to_string(&Saved { on }).expect("plain values serialize");
        std::fs::write(&self.file, text)
            .map_err(|error| format!("Could not save that: {error}"))?;
        self.on.send_replace(on);
        Ok(())
    }

    /// Starts the panel again after it crashed too often.
    pub fn try_again(&self) {
        self.again.notify_waiters();
    }

    /// Lets the panel that runs now into this DoreenOS, and no other.
    pub fn let_in(&self, doreenos: &LinkState) {
        doreenos.let_panel_in(self.token.lock().unwrap().as_ref());
    }

    fn set(&self, state: State) {
        let before = std::mem::replace(&mut *self.state.lock().unwrap(), state);
        if before != state {
            info!(?state, "VR panel");
        }
    }

    /// Keeps the panel running while the switch is on, for as long as the app lives. `let_in`
    /// tells DoreenOS that the token changed.
    pub async fn watch_over(&self, let_in: impl Fn()) {
        match program() {
            Ok(path) => self.keep(PACE, || command(&path), let_in).await,
            Err(error) => warn!("no VR panel: {error:#}"),
        }
    }

    async fn keep(&self, pace: Pace, program: impl Fn() -> Command, let_in: impl Fn()) {
        let mut on = self.on.subscribe();
        loop {
            self.set(State::Off);
            // Neither wait fails: `self` keeps the other end.
            let _ = on.wait_for(|on| *on).await;
            let mut crashes = 0;
            while *on.borrow() {
                self.set(match crashes {
                    0 => State::Waiting,
                    _ => State::Again(crashes + 1),
                });
                let started = Instant::now();
                let token = DeviceToken::random();
                let first_line = format!("{}\n", token.as_str());
                *self.token.lock().unwrap() = Some(token);
                let_in();
                let end = self.run(pace, program(), first_line, on.clone()).await;
                *self.token.lock().unwrap() = None;
                let_in();
                if started.elapsed() > pace.good {
                    crashes = 0;
                }
                match end {
                    End::Off => break,
                    End::Closed => {}
                    End::Crashed(why) => {
                        warn!(crashes, "the VR panel failed: {why}");
                        crashes += 1;
                    }
                }
                let rest = async {
                    if crashes >= TRIES {
                        self.set(State::Stopped);
                        self.again.notified().await;
                        crashes = 0;
                        return;
                    }
                    self.set(match crashes {
                        0 => State::Waiting,
                        _ => State::Again(crashes + 1),
                    });
                    tokio::time::sleep(pace.rest).await;
                };
                tokio::select! {
                    () = rest => {}
                    () = async { drop(on.wait_for(|on| !*on).await) } => {}
                }
            }
        }
    }

    /// Runs the program once, until it ends or the switch goes off.
    /// `first_line` is its token.
    async fn run(
        &self,
        pace: Pace,
        mut program: Command,
        first_line: String,
        mut on: watch::Receiver<bool>,
    ) -> End {
        let mut child = match program.spawn() {
            Ok(child) => child,
            Err(error) => return End::Crashed(format!("it doesn't start: {error}")),
        };
        let mut input = child.stdin.take().expect("the input is ours");
        // Fails when the program ended already, which shows below.
        let _ = input.write_all(first_line.as_bytes()).await;

        let output = child.stdout.take().expect("the output is ours");
        let mut words = BufReader::new(output).lines();
        let mut talks = true;
        loop {
            tokio::select! {
                ended = child.wait() => return match ended {
                    Ok(status) if status.success() => End::Closed,
                    Ok(status) => End::Crashed(status.to_string()),
                    Err(error) => End::Crashed(error.to_string()),
                },
                word = words.next_line(), if talks => match word {
                    Ok(Some(word)) => match word.as_str() {
                        WAITING => self.set(State::Waiting),
                        SHOWN => self.set(State::Shown),
                        HIDDEN => self.set(State::Hidden),
                        NO_HANDS => self.set(State::NoHands),
                        _ => {}
                    },
                    Ok(None) | Err(_) => talks = false,
                },
                () = async { drop(on.wait_for(|on| !*on).await) } => {
                    drop(input); // asks it to end
                    if tokio::time::timeout(pace.end, child.wait()).await.is_err() {
                        warn!("the VR panel didn't end by itself");
                        let _ = child.kill().await;
                    }
                    return End::Off;
                }
            }
        }
    }
}

/// Where the panel's program is.
fn program() -> anyhow::Result<PathBuf> {
    let ours = std::env::current_exe()?;
    let name = format!("{PROGRAM}{}", std::env::consts::EXE_SUFFIX);
    Ok(ours.parent().context("no folder")?.join(name))
}

/// Starts the program without a window, so it can't take the focus from the game.
fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    command
}

#[cfg(test)]
mod tests;
