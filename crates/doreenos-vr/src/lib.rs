//! DoreenOS in VR: a DoreenOS page on a panel in the cockpit, that you touch with your fingers.
//!
//! DoreenOS starts this program while its VR switch is on (`vr.rs` in `doreenos-host`) and gives it
//! a token on its standard input. It waits until SteamVR runs, shows the panel, and ends with
//! SteamVR or with DoreenOS. It sends the game nothing itself: the page asks DoreenOS, as on any
//! device, and only when you touch a button. It never takes the focus from the game.
//!
//! A tap counts when you pull the finger back. Keep it in to hold, move it along to scroll or swipe.
//! Ctrl+Alt+F10 hides or shows the panel. Ctrl+Alt+F11 brings it back to its place; again, in
//! front of you. Pinch its edge with one hand to move it, with both to resize it; it stays there
//! after a restart. Above the page: FINGERTIPS (or Ctrl+Alt+F7) to move the dots onto your real
//! fingertips, HIDE, and START CHECK for the comparison with and without the panel (3 minutes,
//! parked).
//!
//! What happened, and how it ran, goes into `log.txt` in `%APPDATA%\DoreenOS\vr`.

mod align;
#[allow(
    clippy::all,
    dead_code,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    unsafe_op_in_unsafe_fn
)]
mod bindings;
mod desktop;
mod frames;
mod grab;
mod ink;
mod measure;
mod openvr;
#[cfg_attr(not(windows), allow(dead_code))]
mod page;
mod panel;
mod picture;
mod server;
mod space;
mod store;
mod touch;

use align::Offsets;
use anyhow::Context;
use desktop::{Key, Keys};
use doreenos_link::settings;
use frames::Frames;
use grab::{Board, Grab, Pinch};
use measure::{Check, Step, Used};
use openvr::{OpenVr, Overlay, Pointer, Side};
use page::{Ask, News, Page, PageTouch, Way};
use panel::{Adjust, Border, Button, Dot, Look, Note, Place, Readout};
use picture::{Capture, Card, Pictures};
use server::Found;
use space::{Pose, Vec3};
use std::ffi::c_void;
use std::fs::File;
use std::io::{BufRead, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use touch::{Finger, Touch};

/// What this program tells DoreenOS on its standard output, one word a line: it looks for SteamVR,
/// or the panel is there: shown, hidden by the player, or shown while no hand is seen.
pub const WAITING: &str = "waiting";
pub const SHOWN: &str = "shown";
pub const HIDDEN: &str = "hidden";
pub const NO_HANDS: &str = "no hands";
/// Its folder inside DoreenOS's settings folder, and what is in it.
const FOLDER: &str = "vr";
const LOG: &str = "log.txt";
const PLACE: &str = "place.txt";
const FINGERTIPS: &str = "fingertips.txt";
const BROWSER: &str = "browser";
/// A log longer than this starts over, in bytes.
const LONG: u64 = 1_000_000;
/// How often to look for SteamVR.
const LOOK: Duration = Duration::from_secs(2);
/// How long this program may take to end after DoreenOS did.
const END: Duration = Duration::from_secs(3);
/// How often the hands are read.
const STEP: Duration = Duration::from_millis(11);
/// Where the panel first appears: this far ahead of the head, and this far under it, in metres.
const AHEAD: f32 = 0.48;
const DOWN: f32 = 0.30;
/// A saved place further from the head than this is out of reach, in metres.
const REACH: f32 = 1.0;
/// How long a button beside the page stays lit after a press.
const LIT: Duration = Duration::from_millis(400);
/// How long a note stays, such as PLACE SAVED, and how long RESET waits for its second tap.
const NOTE: Duration = Duration::from_secs(2);
const SURE: Duration = Duration::from_secs(3);
/// A hand counts as seen this long after the last look at it: tracking has short gaps.
const GAP: Duration = Duration::from_millis(500);
/// No hand at all for this long is worth telling.
const NO_HAND: Duration = Duration::from_secs(10);
/// How wide a fingertip dot is in the room.
const DOT_METRES: f32 = 0.012;
/// A window that becomes active this soon after a touch is suspicious.
const SUSPICIOUS: Duration = Duration::from_secs(1);
/// The page says that it noticed a touch well within this time.
const NOTICED: Duration = Duration::from_millis(500);
/// How long to wait before opening a page that failed again, and before saying that no picture
/// of it came.
const AGAIN: Duration = Duration::from_secs(5);
/// After SteamVR refused something: how long to wait, and how often to try before giving up.
const REST: Duration = Duration::from_millis(500);
const TRIES: u32 = 60;

/// Runs until SteamVR closes or DoreenOS ends it. An error is a crash: DoreenOS starts it again.
pub fn run() -> anyhow::Result<()> {
    let settings = settings::default_dir().context("APPDATA is not set")?;
    let folder = settings.join(FOLDER);
    std::fs::create_dir_all(&folder)
        .with_context(|| format!("could not make {}", folder.display()))?;
    let path = folder.join(LOG);
    if std::fs::metadata(&path).is_ok_and(|file| file.len() > LONG) {
        std::fs::remove_file(&path)?;
    }
    let mut log = Log::open(&path)?;
    log.say("---- started");
    let last_words = path.clone();
    std::panic::set_hook(Box::new(move |panic| {
        if let Ok(mut log) = Log::open(&last_words) {
            log.say(&format!("{panic}"));
        }
    }));
    let result = stay(&folder, log);
    let mut log = Log::open(&path)?;
    match &result {
        Ok(()) => log.say("---- ended"),
        Err(error) => log.say(&format!("---- failed: {error:#}")),
    }
    result
}

fn stay(folder: &Path, mut log: Log) -> anyhow::Result<()> {
    let host = Host::meet()?;
    tell(WAITING);
    let Some(steam) = wait_for_steam(&host, &mut log)? else {
        return Ok(());
    };
    run_panel(Panel::new(steam, folder, host.token.clone(), log)?, &host)
}

/// Tells DoreenOS one word.
fn tell(word: &str) {
    // Fails only when DoreenOS is gone, which ends this program anyway.
    let _ = writeln!(std::io::stdout(), "{word}");
}

/// DoreenOS, which started this program.
struct Host {
    /// Lets the page in.
    token: String,
    /// DoreenOS ended, or wants the panel to end.
    gone: Arc<AtomicBool>,
}

impl Host {
    /// Takes the token from the first line of the standard input. DoreenOS keeps the input open for
    /// as long as the panel may stay, and Windows closes it if DoreenOS crashes.
    fn meet() -> anyhow::Result<Host> {
        let mut input = std::io::stdin();
        anyhow::ensure!(
            !input.is_terminal(),
            "DoreenOS starts this program: turn on the VR panel in its settings"
        );
        let mut token = String::new();
        input.lock().read_line(&mut token)?;
        let token = token.trim().to_owned();
        anyhow::ensure!(!token.is_empty(), "DoreenOS gave no token");
        let gone = Arc::new(AtomicBool::new(false));
        let tell = gone.clone();
        std::thread::spawn(move || {
            let _ = input.read_to_end(&mut Vec::new());
            tell.store(true, Ordering::Relaxed);
            // Should something hang: never stay behind alone.
            std::thread::sleep(END);
            std::process::exit(0);
        });
        Ok(Host { token, gone })
    }

    fn is_gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }
}

/// Waits until SteamVR runs and lets us in. `None` if DoreenOS ended first.
fn wait_for_steam(host: &Host, log: &mut Log) -> anyhow::Result<Option<OpenVr>> {
    let (mut seen, mut told) = (false, String::new());
    while !host.is_gone() {
        let why = match openvr::is_running()? {
            // Seen twice in a row: joining a SteamVR that is just closing would start it again.
            Ok(()) if seen => match OpenVr::join() {
                Ok(steam) => return Ok(Some(steam)),
                Err(error) => format!("{error:#}"),
            },
            Ok(()) => {
                seen = true;
                String::new()
            }
            Err(why) => {
                seen = false;
                why
            }
        };
        if !why.is_empty() && why != told {
            log.say(&format!("waiting for SteamVR: {why}"));
            told = why;
        }
        std::thread::sleep(LOOK);
    }
    Ok(None)
}

/// The log: what happened and when.
struct Log {
    file: File,
    start: Instant,
}

impl Log {
    /// Adds to the end, so a restart keeps the earlier runs.
    fn open(path: &Path) -> anyhow::Result<Log> {
        let file = File::options()
            .create(true)
            .append(true)
            .open(path)
            .with_context(|| format!("could not write {}", path.display()))?;
        Ok(Log {
            file,
            start: Instant::now(),
        })
    }

    fn say(&mut self, what: &str) {
        let line = format!("{:>8.2}s  {what}", self.start.elapsed().as_secs_f32());
        // A full disk must not stop the panel.
        let _ = writeln!(self.file, "{line}");
    }
}

/// Where the player put the panel.
#[derive(Debug, Clone, Copy)]
struct Saved {
    board: Board,
    /// The panel as seen from the head, held level: where a second press of the bring-back key puts it.
    from_head: Pose,
}

impl Saved {
    fn to_numbers(self) -> [f32; 25] {
        let mut numbers = [self.board.width; 25];
        let rows = [self.board.pose.to_rows(), self.from_head.to_rows()];
        for (to, from) in numbers.iter_mut().zip(rows.as_flattened().as_flattened()) {
            *to = *from;
        }
        numbers
    }

    fn from_numbers(n: [f32; 25]) -> Saved {
        let pose = |start: usize| {
            let row = |r: usize| std::array::from_fn(|c| n[start + r * 4 + c]);
            Pose::from_rows([row(0), row(1), row(2)])
        };
        Saved {
            board: Board {
                pose: pose(0),
                width: n[24],
                tall: panel::TALL,
            },
            from_head: pose(12),
        }
    }
}

/// Where the panel goes: where it was left in the cockpit (`in_room`), or where it was as seen from
/// the head. In front of the head if that is out of reach or nothing was saved. `None` while the
/// head is lost.
fn placed(saved: Option<Saved>, head: Pose, in_room: bool) -> Option<Board> {
    let front = Board {
        pose: Pose::in_front_of(head, AHEAD, DOWN)?,
        width: saved.map_or(panel::METRES, |saved| saved.board.width),
        tall: panel::TALL,
    };
    let pose = match saved {
        Some(saved) if in_room => saved.board.pose,
        Some(saved) => head.level()?.pose_to_room(saved.from_head),
        None => front.pose,
    };
    if (pose.at - head.at).length() > REACH {
        return Some(front);
    }
    Some(Board { pose, ..front })
}

fn run_panel(mut panel: Panel, host: &Host) -> anyhow::Result<()> {
    let (mut failed, mut told) = (0, String::new());
    while !host.is_gone() && !panel.steam.is_closing() {
        let start = Instant::now();
        // SteamVR sometimes refuses something once: that must not end the panel.
        match panel.step() {
            Ok(()) => failed = 0,
            Err(error) if failed < TRIES => {
                failed += 1;
                let why = format!("trouble: {error:#}");
                if why != told {
                    panel.log.say(&why);
                    told = why;
                }
                panel.drawn = None; // all of it again
                std::thread::sleep(REST);
            }
            Err(error) => return Err(error),
        }
        if let Some(line) = panel.frames.step(start.elapsed(), &panel.steam) {
            panel.log.say(&line);
        }
        std::thread::sleep(STEP);
    }
    Ok(())
}

/// The player is moving the dots onto their fingertips.
struct Adjusting {
    /// The hand whose dot moves.
    hand: usize,
    note: Option<(Instant, Note)>,
    /// Since when RESET waits for its second tap.
    sure: Option<Instant>,
}

/// Everything on show in the cockpit, and what it needs.
struct Panel {
    log: Log,
    /// Where the player's place and fingertips are kept.
    folder: PathBuf,
    keys: Keys,
    frames: Frames,
    /// Our frame with its buttons, the page in it, and the dots on the fingertips.
    frame: Overlay,
    paper: Overlay,
    dots: [Overlay; 2],
    dots_shown: [Option<Dot>; 2],
    /// What SteamVR shows on them. These live as long as it does.
    pictures: Pictures,
    dot_pictures: Vec<(Dot, Pictures, *mut c_void)>,
    capture: Option<Capture>,
    look: Look,
    drawn: Option<Look>,

    page: Page,
    token: String,
    watch: Receiver<Result<Found, String>>,
    /// The DoreenOS to open, and when to open it.
    found: Option<Found>,
    open_at: Option<Instant>,
    /// The page is open; it failed; the browser itself failed; there is a picture of the page; it
    /// is on show.
    open: bool,
    failed: bool,
    broken: bool,
    painted: bool,
    paper_shown: bool,
    /// Since when a picture is missing.
    blank: Option<Instant>,

    board: Option<Board>,
    saved: Option<Saved>,
    grab: Grab,
    /// When the place was saved.
    kept: Option<Instant>,
    offsets: Offsets,
    adjusting: Option<Adjusting>,
    /// When each hand was last seen, and since when the panel is shown.
    seen: [Option<Instant>; 2],
    shown_since: Instant,
    /// The last word told to DoreenOS.
    told: &'static str,
    fingers: [Finger; 2],
    /// The hand whose finger is on the page. The page gets one finger at a time.
    on_page: Option<usize>,
    way: Way,
    touches: u32,
    /// The page has not said yet that it noticed the last touch, and how often it never did.
    unnoticed: Option<Instant>,
    missed: u32,
    last_touch: Option<Instant>,
    lit: Option<(Instant, Button)>,

    /// What the player wants, and what is so.
    visible: bool,
    shown: bool,
    window: String,
    check: Option<Check>,
    /// The panel's own processes: this program and its browser.
    processes: Vec<u32>,

    card: Card,
    /// Last, so everything else is gone before we leave SteamVR.
    steam: OpenVr,
}

impl Panel {
    fn new(steam: OpenVr, folder: &Path, token: String, mut log: Log) -> anyhow::Result<Panel> {
        let card = Card::new(steam.graphics_card()).context("could not use the graphics card")?;

        let mut dot_pictures = Vec::new();
        for dot in Dot::ALL {
            let mut pictures = card.pictures(panel::DOT_PIXELS)?;
            let picture = pictures.fill(&card, &panel::draw_dot(dot));
            dot_pictures.push((dot, pictures, picture));
        }
        let new_dot = |key, name| steam.new_overlay(key, name, DOT_METRES, 12);
        let dots = [
            new_dot(c"doreenos.vr.left", c"DoreenOS left finger")?,
            new_dot(c"doreenos.vr.right", c"DoreenOS right finger")?,
        ];
        let wide = panel::METRES;
        let frame = steam.new_overlay(c"doreenos.vr.panel", c"DoreenOS panel", wide, 10)?;
        let paper = steam.new_overlay(c"doreenos.vr.page", c"DoreenOS page", wide, 11)?;

        let [a, b, c, d, e, f] = store::load(&folder.join(FINGERTIPS))?.unwrap_or_default();
        let window = desktop::active_window();
        log.say("in SteamVR");
        Ok(Panel {
            log,
            folder: folder.to_owned(),
            keys: Keys::default(),
            frames: Frames::new(),
            frame,
            paper,
            dots,
            dots_shown: [None; 2],
            pictures: card.pictures(panel::FRAME_PIXELS)?,
            dot_pictures,
            capture: None,
            look: Look {
                place: Place::Looking,
                border: Border::Normal,
                readout: None,
                lit: None,
                part: None,
            },
            drawn: None,
            page: Page::start(&folder.join(BROWSER))?,
            watch: server::watch(token.clone())?,
            token,
            found: None,
            open_at: None,
            open: false,
            failed: false,
            broken: false,
            painted: false,
            paper_shown: false,
            blank: None,
            board: None,
            saved: store::load(&folder.join(PLACE))?.map(Saved::from_numbers),
            grab: Grab::default(),
            kept: None,
            offsets: [Vec3::new(a, b, c), Vec3::new(d, e, f)],
            adjusting: None,
            seen: [None; 2],
            shown_since: Instant::now(),
            told: WAITING,
            fingers: Default::default(),
            on_page: None,
            way: Way::Browser,
            touches: 0,
            unnoticed: None,
            missed: 0,
            last_touch: None,
            lit: None,
            visible: true,
            shown: false,
            window,
            check: None,
            processes: vec![std::process::id()],
            card,
            steam,
        })
    }

    /// One look at everything.
    fn step(&mut self) -> anyhow::Result<()> {
        self.steam.update()?;
        self.take_keys()?;
        self.run_check();
        self.show_or_hide()?;
        self.listen()?;
        if self.shown {
            self.take_hands()?;
            self.draw()?;
        }
        self.watch_window();
        self.report();
        Ok(())
    }

    /// Tells DoreenOS how it goes, for the PC window.
    fn report(&mut self) {
        let last = self.seen.into_iter().flatten().max();
        let last = last.map_or(self.shown_since, |seen| seen.max(self.shown_since));
        let word = match () {
            () if !self.visible => HIDDEN,
            () if last.elapsed() > NO_HAND => NO_HANDS,
            () => SHOWN,
        };
        if word != self.told {
            tell(word);
            self.told = word;
        }
    }

    fn take_keys(&mut self) -> anyhow::Result<()> {
        let mut asked = false;
        for key in self.keys.pressed() {
            self.log.say(&format!("key: {key:?}"));
            if self.check.take().is_some() {
                self.log.say("check stopped by a key");
            }
            match key {
                Key::ShowOrHide => self.visible = !self.visible,
                Key::BringBack => (asked, self.visible) = (true, true),
                Key::Adjust => {
                    let on = self.adjusting.is_none() || !self.visible;
                    self.visible = true;
                    self.adjust(on.then_some(1));
                }
            }
        }
        // The key puts it back where it was left in the cockpit. If it is there already, or the
        // cockpit moved, a second press puts it in front of the head.
        let place = |board: Option<Board>| board.map(|board| board.pose);
        let is_there = self.shown && place(self.board) == place(self.saved.map(|s| s.board));
        if asked {
            let head = self.steam.head();
            let new = head.and_then(|h| placed(self.saved, h, !is_there));
            if let Some(new) = new {
                self.board = Some(new);
                self.place(new)?;
                // The panel moved, not the fingers.
                self.let_go();
                self.grab = Grab::default();
            }
        }
        Ok(())
    }

    /// Moves the overlays to where the board is.
    fn place(&self, board: Board) -> anyhow::Result<()> {
        self.steam.place(self.frame, &board.pose)?;
        self.steam.resize(self.frame, board.width)?;
        let (width, middle) = panel::page_in(board.width);
        let at = board.pose.to_room(middle);
        self.steam.place(self.paper, &Pose { at, ..board.pose })?;
        self.steam.resize(self.paper, width)
    }

    /// The comparison with and without the panel, while it runs.
    fn run_check(&mut self) {
        let Some(check) = &mut self.check else {
            return;
        };
        let used = || {
            let (work, memory) = desktop::usage(&self.processes);
            Used {
                frames: self.steam.frame_counts(),
                work,
                memory,
            }
        };
        match check.step(Instant::now(), used) {
            Step::Wait => {}
            Step::Say(line) => {
                self.log.say(&line);
                self.page.ask(Ask::Processes);
            }
            Step::Done(lines) => {
                self.check = None;
                self.log.say(&lines);
            }
        }
    }

    fn show_or_hide(&mut self) -> anyhow::Result<()> {
        let wanted = self.visible && self.check.as_ref().is_none_or(Check::shows);
        if wanted == self.shown || (wanted && self.board.is_none()) {
            return Ok(());
        }
        self.log.say(if wanted {
            "panel shown"
        } else {
            "panel hidden"
        });
        self.shown = wanted;
        self.page.ask(Ask::Visible(wanted));
        if !wanted {
            // A hidden panel can't be touched or held.
            self.let_go();
            self.grab = Grab::default();
            self.dots_shown = [None; 2];
            self.paper_shown = false;
            for overlay in [self.frame, self.paper, self.dots[0], self.dots[1]] {
                self.steam.show(overlay, false)?;
            }
        }
        self.shown_since = Instant::now();
        self.drawn = None; // drawn and shown again in `draw`
        Ok(())
    }

    /// What DoreenOS and the browser have to say.
    fn listen(&mut self) -> anyhow::Result<()> {
        for news in self.watch.try_iter() {
            match news {
                Ok(found) => {
                    let let_in = if found.let_in {
                        ""
                    } else {
                        ", but it doesn't let us in"
                    };
                    self.log
                        .say(&format!("DoreenOS is at {}{let_in}", found.addr));
                    self.found = Some(found);
                    self.open_at = Some(Instant::now());
                }
                Err(why) => {
                    self.log.say(&format!("no DoreenOS: {why}"));
                    self.found = None;
                }
            }
        }
        if self.open_at.is_some_and(|at| at <= Instant::now()) {
            self.open_at = None;
            if let Some(found) = self.found.as_ref().filter(|found| found.let_in) {
                self.page.ask(Ask::Open(found.clone(), self.token.clone()));
            }
        }
        let news: Vec<News> = self.page.news().collect();
        for news in news {
            match news {
                News::Picture(item) => {
                    self.capture = Some(self.card.capture(&item, panel::PAGE_PIXELS)?);
                    self.blank = Some(Instant::now());
                }
                News::Opened(Ok(())) => {
                    self.log.say("the page is open");
                    (self.open, self.failed) = (true, false);
                    self.page.ask(Ask::Processes);
                }
                News::Opened(Err(why)) => {
                    self.log.say(&why);
                    (self.open, self.failed) = (false, true);
                    self.open_at = Some(Instant::now() + AGAIN);
                }
                News::Noticed(what) => {
                    if what.starts_with("pointerdown") {
                        (self.unnoticed, self.missed) = (None, 0);
                    }
                    self.log.say(&format!("page: {what}"));
                }
                News::Processes(numbers) => {
                    self.processes = numbers;
                    self.processes.push(std::process::id());
                }
                News::Say(what) => self.log.say(&what),
                News::Broken(why) => {
                    self.log.say(&why);
                    (self.open, self.broken) = (false, true);
                }
            }
        }
        if self.unnoticed.is_some_and(|at| at.elapsed() > NOTICED) {
            self.unnoticed = None;
            self.missed += 1;
            self.log.say("the page noticed nothing of that touch");
            if self.missed == 2 {
                self.touch_by_script("the page doesn't notice touches");
            }
        }
        if self.blank.is_some_and(|since| since.elapsed() > AGAIN) && self.shown && self.open {
            self.blank = None;
            self.log.say("no picture of the page came");
        }
        Ok(())
    }

    /// The other way to touch the page, from now on.
    fn touch_by_script(&mut self, why: &str) {
        if self.way == Way::Browser {
            self.way = Way::Script;
            self.log
                .say(&format!("{why}: touches are made inside the page now"));
        }
    }

    /// Ends every touch without a tap.
    fn let_go(&mut self) {
        for finger in &mut self.fingers {
            finger.stop();
        }
        if self.on_page.take().is_some() {
            self.log.say("touch taken back");
            self.page.ask(Ask::Touch(PageTouch::Cancel, self.way));
        }
    }

    fn take_hands(&mut self) -> anyhow::Result<()> {
        let Some(mut board) = self.board else {
            return Ok(());
        };
        let hands = Side::BOTH.map(|side| self.steam.pointer(side));
        self.hold(&hands, &mut board)?;
        for i in 0..2 {
            let tip = hands[i]
                .as_ref()
                .map(|hand| hand.pose.to_room(hand.tip + self.offsets[i]));
            let dot = self.dots[i];
            if let Some(at) = tip {
                self.steam.place(dot, &Pose { at, ..board.pose })?;
            }
            if tip.is_some() {
                self.seen[i] = Some(Instant::now());
            }
            let kind = tip.map(|_| self.dot(i));
            if kind != self.dots_shown[i] {
                let picture = self
                    .dot_pictures
                    .iter()
                    .find(|(dot, ..)| Some(*dot) == kind);
                if let Some((_, _, picture)) = picture {
                    self.steam.paint(dot, *picture)?;
                }
                self.steam.show(dot, kind.is_some())?;
                self.dots_shown[i] = kind;
            }
            if self.grab.holding() {
                continue; // no touches while it moves
            }
            let touch = self.fingers[i].step(tip.map(|tip| board.pose.to_own(tip)));
            if let Some(touch) = touch {
                self.touched(i, touch, board.width, &hands)?;
            }
        }
        Ok(())
    }

    /// What this hand's dot says.
    fn dot(&self, hand: usize) -> Dot {
        let adjusted = self.adjusting.as_ref().map(|adjusting| adjusting.hand);
        match () {
            () if self.grab.is_held_by(hand) => Dot::Holding,
            () if adjusted == Some(hand) => [Dot::Left, Dot::Right][hand],
            () if self.fingers[hand].is_down() => Dot::Pressing,
            () if self.grab.is_near(hand) => Dot::AtBorder,
            () => Dot::Pointing,
        }
    }

    fn is_seen(&self, hand: usize) -> bool {
        self.seen[hand].is_some_and(|seen| seen.elapsed() < GAP)
    }

    /// Starts adjusting this hand's dot, or stops adjusting.
    fn adjust(&mut self, hand: Option<usize>) {
        self.let_go();
        self.adjusting = hand.map(|hand| Adjusting {
            hand,
            note: None,
            sure: None,
        });
    }

    /// Lets the hands move and resize the panel.
    fn hold(&mut self, hands: &[Option<Pointer>; 2], board: &mut Board) -> anyhow::Result<()> {
        let held = self.grab.holding();
        let pinches = [0, 1].map(|i| {
            hands[i].as_ref().map(|hand| Pinch {
                frame: Pose {
                    at: hand
                        .pose
                        .to_room((hand.tip + hand.thumb) * 0.5 + self.offsets[i]),
                    ..hand.pose
                },
                gap: (hand.tip - hand.thumb).length(),
            })
        });
        self.grab.step(pinches, board);
        self.look.border = match () {
            () if self.grab.holding() => Border::Held,
            () if self.grab.is_near(0) || self.grab.is_near(1) => Border::Near,
            () => Border::Normal,
        };
        if self.grab.holding() {
            self.board = Some(*board);
            self.place(*board)?;
            self.let_go();
        }
        if self.grab.holding() == held {
            return Ok(());
        }
        let what = if held { "let go" } else { "held" };
        let (at, width) = (board.pose.at, board.width);
        self.log
            .say(&format!("panel {what}: {width:.2} m wide, at {at:.2?}"));
        if held && let Some(head) = self.steam.head().and_then(Pose::level) {
            let new = Saved {
                board: *board,
                from_head: head.pose_to_own(board.pose),
            };
            store::save(&self.folder.join(PLACE), &new.to_numbers())?;
            self.saved = Some(new);
            self.kept = Some(Instant::now());
        }
        Ok(())
    }

    /// A finger did something on a panel this wide.
    fn touched(
        &mut self,
        hand: usize,
        touch: Touch,
        wide: f32,
        hands: &[Option<Pointer>; 2],
    ) -> anyhow::Result<()> {
        let place = |spot| panel::in_page(spot, wide);
        let touch = match touch {
            Touch::Down(spot) => {
                if let Some(button) = panel::button_at(&self.look, spot, wide) {
                    self.last_touch = Some(Instant::now());
                    self.lit = Some((Instant::now(), button));
                    return self.press(button, hand, hands);
                }
                let (x, y) = place(spot);
                if self.on_page.is_some() || !self.paper_shown || !panel::on_page((x, y)) {
                    return Ok(());
                }
                self.on_page = Some(hand);
                self.touches += 1;
                self.unnoticed = Some(Instant::now());
                let (count, side, way) = (self.touches, Side::BOTH[hand].name(), self.way);
                self.log.say(&format!(
                    "touch {count}, {side} hand, at {x:.0},{y:.0}, {way:?}"
                ));
                PageTouch::Down(x, y)
            }
            _ if self.on_page != Some(hand) => return Ok(()),
            Touch::Move(spot) => {
                let (x, y) = place(spot);
                PageTouch::Move(x, y)
            }
            Touch::Up => {
                self.on_page = None;
                let (along, deep) = self.fingers[hand].furthest;
                let (along, deep) = (along * 100.0, deep * 100.0);
                self.log.say(&format!(
                    "lifted: the finger went {along:.1} cm along and {deep:.1} cm in"
                ));
                PageTouch::Up
            }
            Touch::Cancel => {
                self.on_page = None;
                self.log
                    .say("touch taken back: the finger was lost or too deep");
                PageTouch::Cancel
            }
        };
        self.last_touch = Some(Instant::now());
        self.page.ask(Ask::Touch(touch, self.way));
        Ok(())
    }

    /// `hand` tapped a button that isn't on the page.
    fn press(
        &mut self,
        button: Button,
        hand: usize,
        hands: &[Option<Pointer>; 2],
    ) -> anyhow::Result<()> {
        match button {
            // The hand that taps can't adjust itself, so it is about the other one.
            Button::Fingertips => {
                let other = self.adjusting.is_none().then_some(1 - hand);
                self.adjust(other);
            }
            Button::Done => self.adjust(None),
            Button::Hand(hand) => self.adjust(Some(hand)),
            Button::Hide => {
                self.log.say("hidden by its button");
                self.visible = false;
            }
            Button::Check => {
                let stopped = self.check.take().is_some();
                if !stopped {
                    self.check = Some(Check::new(Instant::now()));
                    self.page.ask(Ask::Processes);
                }
                self.log.say(if stopped {
                    "check stopped"
                } else {
                    "check started: 3 minutes, the panel comes and goes by itself. Stay parked"
                });
            }
            Button::TryAgain => {
                self.log.say("trying the page again");
                if std::mem::take(&mut self.broken) {
                    // The old browser ends when nobody asks it anything any more.
                    self.page = Page::start(&self.folder.join(BROWSER))?;
                    (self.capture, self.painted) = (None, false);
                }
                self.failed = false;
                self.open_at = Some(Instant::now());
            }
            Button::Move(way) => self.move_dot(way, hand, hands)?,
            Button::Reset => {
                let Some(adjusting) = &mut self.adjusting else {
                    return Ok(());
                };
                let first = adjusting.sure.is_none_or(|at| at.elapsed() > SURE);
                adjusting.sure = first.then(Instant::now);
                if !first {
                    let hand = adjusting.hand;
                    self.save_dot(hand, Vec3::ZERO)?;
                }
            }
        }
        Ok(())
    }

    /// `tapped` asked to move the dot of the hand that is being adjusted.
    fn move_dot(
        &mut self,
        way: align::Way,
        tapped: usize,
        hands: &[Option<Pointer>; 2],
    ) -> anyhow::Result<()> {
        let Some(adjusting) = &mut self.adjusting else {
            return Ok(());
        };
        let hand = adjusting.hand;
        if tapped == hand {
            // Moving the dot of the finger that taps moves the finger away from the button.
            adjusting.note = Some((Instant::now(), Note::OtherHand));
            return Ok(());
        }
        let Some(pointer) = &hands[hand] else {
            return Ok(());
        };
        let to = self.offsets[hand] + pointer.directions.step(way);
        self.save_dot(hand, to)
    }

    fn save_dot(&mut self, hand: usize, to: Vec3) -> anyhow::Result<()> {
        self.offsets[hand] = to;
        let [l, r] = self.offsets;
        store::save(
            &self.folder.join(FINGERTIPS),
            &[l.x, l.y, l.z, r.x, r.y, r.z],
        )?;
        if let Some(adjusting) = &mut self.adjusting {
            adjusting.note = Some((Instant::now(), Note::Saved));
        }
        let name = Side::BOTH[hand].name();
        self.log.say(&format!("{name} dot is now at {to:?}"));
        Ok(())
    }

    /// What belongs in the place of the page now.
    fn wanted_place(&self) -> Place {
        if let Some(adjusting) = &self.adjusting {
            let note = adjusting.note.filter(|(at, _)| at.elapsed() < NOTE);
            return Place::Adjust(Adjust {
                hand: adjusting.hand,
                moved: self
                    .offsets
                    .map(|far| (far.length() * 1000.0).round() as u32),
                seen: [self.is_seen(0), self.is_seen(1)],
                note: note.map(|(_, note)| note),
                sure: adjusting.sure.is_some_and(|at| at.elapsed() < SURE),
            });
        }
        match &self.found {
            _ if self.broken || self.failed => Place::Failed,
            None => Place::Looking,
            Some(found) if !found.let_in => Place::NotLetIn,
            Some(_) if self.painted && self.open => Place::Page,
            Some(_) => Place::Opening,
        }
    }

    fn wanted_readout(&self) -> Option<Readout> {
        let board = self.board.filter(|_| self.grab.holding());
        match board {
            Some(board) if self.grab.resizing() => {
                Some(Readout::Wide((board.width * 100.0).round() as u32))
            }
            Some(_) => Some(Readout::Moving),
            None => {
                let kept = self.kept.is_some_and(|at| at.elapsed() < NOTE);
                kept.then_some(Readout::Saved)
            }
        }
    }

    /// Puts what changed on show.
    fn draw(&mut self) -> anyhow::Result<()> {
        if self.board.is_none() {
            return Ok(());
        }
        if let Some(capture) = &mut self.capture {
            if let Some(picture) = capture.next(&self.card)? {
                self.steam.paint(self.paper, picture)?;
                self.frames.redrawn();
                self.painted = true;
                if let Some(since) = self.blank.take() {
                    let took = since.elapsed().as_millis();
                    self.log.say(&format!("first picture after {took} ms"));
                }
            }
            if let Some(size) = capture.wrong_size() {
                self.log
                    .say(&format!("a picture had another size: {size:?}"));
            }
        }
        self.look.place = self.wanted_place();
        self.look.readout = self.wanted_readout();
        let paper = self.look.place == Place::Page;
        if paper != self.paper_shown {
            self.steam.show(self.paper, paper)?;
            self.paper_shown = paper;
        }

        self.look.part = self.check.as_ref().map(Check::part);
        self.look.lit = self
            .lit
            .filter(|(at, _)| at.elapsed() < LIT)
            .map(|(_, button)| button);
        // A new picture only when it would look different: drawing is the costly part.
        if self.drawn.as_ref() == Some(&self.look) {
            return Ok(());
        }
        let picture = self.pictures.fill(&self.card, &panel::draw(&self.look));
        self.steam.paint(self.frame, picture)?;
        if self.drawn.is_none() {
            self.steam.show(self.frame, true)?;
        }
        self.drawn = Some(self.look);
        Ok(())
    }

    fn watch_window(&mut self) {
        let now = desktop::active_window();
        if now == self.window {
            return;
        }
        // Which windows the player uses is their business, unless a touch did it.
        if self.last_touch.is_some_and(|at| at.elapsed() < SUSPICIOUS) {
            self.log.say(&format!(
                "RIGHT AFTER A TOUCH the active window became: {now}"
            ));
            self.touch_by_script("the active window changed");
        }
        self.window = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A head that looks along -z.
    fn head(x: f32) -> Pose {
        Pose {
            right: Vec3::new(1.0, 0.0, 0.0),
            up: Vec3::UP,
            out: Vec3::new(0.0, 0.0, 1.0),
            at: Vec3::new(x, 1.2, 0.0),
        }
    }

    #[test]
    fn it_comes_back_where_the_player_put_it() {
        let mut board = placed(None, head(0.0), true).unwrap();
        board.pose.at = Vec3::new(0.2, 1.0, -0.3);
        board.width = 0.2;
        let from_head = head(0.0).pose_to_own(board.pose);
        let saved = Saved { board, from_head };
        let saved = Some(Saved::from_numbers(saved.to_numbers()));
        // A restart: the same place in the room, wherever the head is.
        assert_eq!(placed(saved, head(0.1), true), Some(board));
        // The key: the same place as seen from the head.
        let back = placed(saved, head(3.0), false).unwrap();
        assert!((back.pose.at - Vec3::new(3.2, 1.0, -0.3)).length() < 1e-4);
        assert_eq!(back.width, 0.2);
        // Out of reach after a restart: in front of the head.
        let front = placed(saved, head(3.0), true).unwrap();
        assert!((front.pose.at.x - 3.0).abs() < 1e-4);
    }
}
