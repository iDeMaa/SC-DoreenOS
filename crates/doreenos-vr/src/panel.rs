//! What is around the page and in its place: the border to hold the panel by, a strip with a few
//! buttons, the messages while there is no page, and the fingertips to adjust. The look is the
//! Figma section "VR panel".
//!
//! Places are in the page's own pixels (CSS pixels), from the frame's top left corner.

use crate::align::Way;
use crate::ink::{
    Corners, DANGER, DIM, Face, GLASS, GOOD, HOLO, LABEL, OFF, Rgb, Sheet, Sign, TEXT, Type, VOID,
    WARNING, at, faded, font, hexagon, hexagon_corners,
};
use crate::openvr::Side;
use crate::space::Vec3;
use crate::touch::Spot;
use std::sync::OnceLock;

/// The border's band, and the strip between it and the page.
const BAND: f32 = 40.0;
const STRIP: f32 = 100.0;

/// The page's size in its own pixels: the size every wide device's pages are drawn for.
pub const PAGE: (f32, f32) = (1280.0, 800.0);
/// How many real pixels go into one of the page's: some to spare, for a panel close by.
pub const SCALE: f32 = 1.25;
const FRAME: (f32, f32) = (PAGE.0 + 2.0 * BAND, PAGE.1 + 2.0 * BAND + STRIP);
/// Where the page starts in the frame.
const LEFT: f32 = BAND;
const TOP: f32 = BAND + STRIP;
/// The pictures of the page and of the frame, in real pixels.
pub const PAGE_PIXELS: (u32, u32) = ((PAGE.0 * SCALE) as u32, (PAGE.1 * SCALE) as u32);
pub const FRAME_PIXELS: (u32, u32) = ((FRAME.0 * SCALE) as u32, (FRAME.1 * SCALE) as u32);
/// How wide the frame is in the room at first, in metres: the page in it is 50 cm. And the frame's
/// height and the band's width for a width of 1.
pub const METRES: f32 = 0.50 * FRAME.0 / PAGE.0;
pub const TALL: f32 = FRAME.1 / FRAME.0;
pub const HOLD: f32 = BAND / FRAME.0;

/// Whether START CHECK is there: the comparison with and without the panel, for the last test
/// flight. A release has no use for it.
const WITH_CHECK: bool = true;

/// The page's width, and its middle as seen from the frame's, for a frame this wide in metres.
pub fn page_in(wide: f32) -> (f32, Vec3) {
    let metre = wide / FRAME.0;
    // A hair in front of the frame.
    let middle = Vec3::new(0.0, -STRIP / 2.0 * metre, 0.0005);
    (PAGE.0 * metre, middle)
}

/// A touched place on a panel this wide, in the frame's pixels.
fn in_frame((x, y): Spot, wide: f32) -> (f32, f32) {
    let metre = wide / FRAME.0;
    (FRAME.0 / 2.0 + x / metre, FRAME.1 / 2.0 - y / metre)
}

/// The same in the page's pixels, also for a place beside the page.
pub fn in_page(spot: Spot, wide: f32) -> (f32, f32) {
    let (x, y) = in_frame(spot, wide);
    (x - LEFT, y - TOP)
}

/// Whether this place is on the page, given in the page's pixels.
pub fn on_page((x, y): (f32, f32)) -> bool {
    (0.0..PAGE.0).contains(&x) && (0.0..PAGE.1).contains(&y)
}

/// Something to touch that isn't the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Start adjusting the fingertip dots, and stop again.
    Fingertips,
    /// Hide the panel, like the key.
    Hide,
    /// Start or stop the comparison with and without the panel.
    Check,
    /// Open the page again after it failed.
    TryAgain,
    /// Adjust this hand's dot.
    Hand(usize),
    /// Move that dot.
    Move(Way),
    /// Take its correction away.
    Reset,
    /// Stop adjusting.
    Done,
}

/// What is in the place of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The page itself, on an overlay of its own.
    Page,
    Looking,
    Opening,
    NotLetIn,
    Failed,
    /// The fingertips.
    Adjust(Adjust),
}

/// The fingertips as far as they show. Hands are numbered as in [`Side::BOTH`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Adjust {
    /// The hand whose dot moves.
    pub hand: usize,
    /// How far each dot was moved, in millimetres.
    pub moved: [u32; 2],
    pub seen: [bool; 2],
    pub note: Option<Note>,
    /// RESET waits for its second tap.
    pub sure: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Note {
    Saved,
    /// The tap came from the hand that is being adjusted.
    OtherHand,
}

/// The border says whether a pinch would hold the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Border {
    Normal,
    /// A hand is at it.
    Near,
    Held,
}

/// What the strip says about the panel itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readout {
    Moving,
    /// Both hands hold it: how wide it is, in centimetres.
    Wide(u32),
    Saved,
}

/// Everything the frame's picture shows. A new picture is needed only when this changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub place: Place,
    pub border: Border,
    pub readout: Option<Readout>,
    /// The button that was just pressed lights up.
    pub lit: Option<Button>,
    /// Which part of the comparison runs.
    pub part: Option<usize>,
}

/// How a button looks besides lighting up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mood {
    Normal,
    /// What it stands for is on.
    On,
    /// It wants a second tap.
    Armed,
    Disabled,
}

struct Key {
    button: Button,
    place: Corners,
    words: String,
    size: f32,
    mood: Mood,
}

/// A place given from the page's corner.
fn on(x: f32, y: f32, width: f32, height: f32) -> Corners {
    at(LEFT + x, TOP + y, width, height)
}

/// The two cards that choose a hand. They are pressed like buttons but look different.
const CARDS: [Corners; 2] = [on_card(112.0), on_card(284.0)];
const fn on_card(y: f32) -> Corners {
    at(LEFT + 24.0, TOP + y, 280.0, 160.0)
}

/// The buttons on show.
fn keys(look: &Look) -> Vec<Key> {
    let key = |button, place, words: &str, size, mood| Key {
        button,
        place,
        words: words.to_owned(),
        size,
        mood,
    };
    let adjust = match look.place {
        Place::Adjust(adjust) => Some(adjust),
        _ => None,
    };
    let strip = |i: f32| at(56.0 + i * 248.0, 52.0, 236.0, 76.0);
    // While adjusting, only the fingertips count.
    let (on_off, rest) = match adjust {
        Some(_) => (Mood::On, Mood::Disabled),
        None => (Mood::Normal, Mood::Normal),
    };
    let mut keys = vec![
        key(Button::Fingertips, strip(0.0), "FINGERTIPS", 24.0, on_off),
        key(Button::Hide, strip(1.0), "HIDE", 24.0, rest),
    ];
    if WITH_CHECK {
        let (words, mood) = match look.part {
            Some(part) => (
                format!("STOP CHECK {part}/{}", crate::measure::PARTS),
                Mood::On,
            ),
            None => ("START CHECK".to_owned(), rest),
        };
        keys.push(key(Button::Check, strip(2.0), &words, 24.0, mood));
    }
    if look.place == Place::Failed {
        let place = on(500.0, 624.0, 280.0, 84.0);
        keys.push(key(
            Button::TryAgain,
            place,
            "TRY AGAIN",
            24.0,
            Mood::Normal,
        ));
    }
    if let Some(adjust) = adjust {
        let step = if adjust.seen[adjust.hand] {
            Mood::Normal
        } else {
            Mood::Disabled
        };
        // As the hand's owner sees them, from above.
        let mut sides = [(Way::Thumb, "THUMB"), (Way::LittleFinger, "LITTLE FINGER")];
        if Side::BOTH[adjust.hand] == Side::Left {
            sides.reverse();
        }
        for (x, y, (way, words)) in [
            (516.0, 166.0, (Way::Forward, "FORWARD")),
            (516.0, 672.0, (Way::Back, "BACK")),
            (336.0, 420.0, sides[0]),
            (696.0, 420.0, sides[1]),
            (992.0, 166.0, (Way::Nail, "NAIL SIDE")),
            (992.0, 672.0, (Way::Palm, "PALM SIDE")),
        ] {
            let place = on(x, y, 184.0, 88.0);
            keys.push(key(Button::Move(way), place, words, 22.0, step));
        }
        let (words, mood) = match adjust {
            _ if adjust.moved[adjust.hand] == 0 => ("RESET THIS HAND", Mood::Disabled),
            Adjust { sure: true, .. } => ("TAP AGAIN", Mood::Armed),
            _ => ("RESET THIS HAND", Mood::Normal),
        };
        let place = |y| on(24.0, y, 280.0, 84.0);
        keys.push(key(Button::Reset, place(596.0), words, 24.0, mood));
        keys.push(key(Button::Done, place(692.0), "DONE", 24.0, Mood::Normal));
    }
    keys
}

/// The button at this place on a panel this wide.
pub fn button_at(look: &Look, spot: Spot, wide: f32) -> Option<Button> {
    let (x, y) = in_frame(spot, wide);
    let hit = |[left, top, right, bottom]: Corners| {
        (left..=right).contains(&x) && (top..=bottom).contains(&y)
    };
    if matches!(look.place, Place::Adjust(_))
        && let Some(hand) = CARDS.into_iter().position(hit)
    {
        return Some(Button::Hand(hand));
    }
    let key = keys(look).into_iter().find(|key| hit(key.place))?;
    (key.mood != Mood::Disabled).then_some(key.button)
}

/// Draws the frame as plain red, green, blue, alpha pixels.
pub fn draw(look: &Look) -> Vec<u8> {
    let mut sheet = Sheet::new(FRAME_PIXELS, SCALE);
    if look.place != Place::Page {
        // The glass is the same each time, and the slow part.
        static GLASSY: OnceLock<Sheet> = OnceLock::new();
        sheet.copy(GLASSY.get_or_init(|| {
            let mut sheet = Sheet::new(FRAME_PIXELS, SCALE);
            sheet.glass(on(0.0, 0.0, PAGE.0, PAGE.1));
            sheet
        }));
    }
    draw_border(&mut sheet, look);
    match look.place {
        Place::Page => {}
        Place::Adjust(adjust) => draw_adjust(&mut sheet, &adjust),
        Place::Looking => {
            let line = "Is DoreenOS running on your PC?";
            draw_message(&mut sheet, None, "LOOKING FOR DOREENOS", line);
        }
        Place::Opening => draw_message(&mut sheet, None, "OPENING THE PAGE", ""),
        Place::NotLetIn => {
            let line = "Turn the VR panel off and on in Settings on your PC.";
            let sign = Some((Sign::Triangle, WARNING));
            draw_message(&mut sheet, sign, "THE PANEL WASN'T LET IN", line);
        }
        Place::Failed => {
            let line = "If trying again fails too, restart DoreenOS on your PC.";
            let sign = Some((Sign::Square, DANGER));
            draw_message(&mut sheet, sign, "THE PAGE DIDN'T OPEN", line);
        }
    }
    for key in keys(look) {
        draw_key(&mut sheet, &key, look.lit == Some(key.button));
    }
    if let Some(readout) = look.readout {
        draw_readout(&mut sheet, readout);
    }
    sheet.pixels()
}

/// The band to hold the panel by, and the dark strip inside it.
fn draw_border(sheet: &mut Sheet, look: &Look) {
    let (width, height) = FRAME;
    let whole = at(0.0, 0.0, width, height);
    let (band, line, bracket, grips) = match look.border {
        Border::Normal => (GLASS, (2.0, DIM), 4.0, DIM),
        Border::Near => (OFF, (4.0, HOLO), 6.0, HOLO),
        Border::Held => (DIM, (6.0, HOLO), 10.0, HOLO),
    };
    sheet.cut_ring(whole, 28.0, BAND, band);
    let strip = if look.place == Place::Page {
        STRIP + PAGE.1
    } else {
        STRIP
    };
    sheet.rect(at(BAND, BAND, PAGE.0, strip), VOID);
    sheet.cut_box(whole, 28.0, None, line);
    sheet.bracket(whole, 28.0, (84.0, 118.0), bracket, HOLO);
    for i in 0..9 {
        let along = (i as f32 - 4.0) * 14.0;
        let (x, y) = (width / 2.0 + along - 2.0, height / 2.0 + along - 2.0);
        for far in [12.0, height - 28.0] {
            sheet.rect(at(x, far, 4.0, 16.0), grips);
        }
        for far in [12.0, width - 28.0] {
            sheet.rect(at(far, y, 16.0, 4.0), grips);
        }
    }
}

fn draw_key(sheet: &mut Sheet, key: &Key, lit: bool) {
    let (fill, line, bracket, ink) = match key.mood {
        _ if lit => (HOLO, HOLO, HOLO, VOID),
        Mood::Normal => (OFF, DIM, HOLO, TEXT),
        Mood::On => (DIM, HOLO, HOLO, TEXT),
        Mood::Armed => (OFF, WARNING, WARNING, WARNING),
        Mood::Disabled => (VOID, OFF, OFF, DIM),
    };
    sheet.cut_box(key.place, 12.0, Some(fill), (2.0, line));
    sheet.bracket(key.place, 12.0, (26.0, 36.0), 3.0, bracket);
    sheet.write_in(&key.words, key.place, font(Face::SemiBold, key.size, ink));
}

/// Words that end at `right`, with a sign in front of them.
fn draw_note(
    sheet: &mut Sheet,
    sign: Option<Sign>,
    words: &str,
    right: f32,
    middle: f32,
    look: Type,
) {
    let left = right - sheet.width(words, look);
    let line = [left, middle - look.size, right, middle + look.size];
    sheet.write_in(words, line, look);
    if let Some(sign) = sign {
        let size = look.size * 0.86;
        sheet.sign(sign, (left - 13.0 - size / 2.0, middle), size, look.color);
    }
}

fn draw_readout(sheet: &mut Sheet, readout: Readout) {
    let (sign, words, color) = match readout {
        Readout::Moving => (None, "MOVING".to_owned(), TEXT),
        Readout::Wide(cm) if cm >= crate::grab::WIDEST_CM => {
            (Some(Sign::Triangle), format!("{cm} CM, LARGEST"), WARNING)
        }
        Readout::Wide(cm) if cm <= crate::grab::NARROWEST_CM => {
            (Some(Sign::Triangle), format!("{cm} CM, SMALLEST"), WARNING)
        }
        Readout::Wide(cm) => (None, format!("{cm} CM WIDE"), TEXT),
        Readout::Saved => (Some(Sign::Circle), "PLACE SAVED".to_owned(), GOOD),
    };
    let look = font(Face::SemiBold, 30.0, color);
    draw_note(sheet, sign, &words, 1296.0, 90.0, look);
}

/// The emblem with a message under it.
fn draw_message(sheet: &mut Sheet, sign: Option<(Sign, Rgb)>, title: &str, line: &str) {
    let (x, y) = (LEFT + 640.0, TOP + 268.0);
    let tone = sign.map_or(HOLO, |(_, tone)| tone);
    sheet.stroke(&hexagon(x, y, 128.0), 2.0, DIM);
    let corners = hexagon_corners(x, y, 164.0);
    for (i, corner) in corners.into_iter().enumerate() {
        // A short way towards both neighbours.
        let towards = |other: (f32, f32)| {
            let part = 27.0 / 164.0;
            (
                corner.0 + (other.0 - corner.0) * part,
                corner.1 + (other.1 - corner.1) * part,
            )
        };
        let (before, after) = (corners[(i + 5) % 6], corners[(i + 1) % 6]);
        sheet.line(&[towards(before), corner, towards(after)], 4.0, tone);
    }
    sheet.emblem((x, y), 1.14);

    const SIGN: f32 = 32.0;
    let ink = if sign.is_some() { tone } else { TEXT };
    let look = font(Face::Bold, 48.0, ink);
    let extra = if sign.is_some() { 48.0 } else { 0.0 };
    let left = x - (sheet.width(title, look) + extra) / 2.0;
    if let Some((sign, tone)) = sign {
        sheet.sign(sign, (left + 12.0, TOP + 508.0), SIGN, tone);
    }
    sheet.write(title, left + extra, TOP + 478.0, look);
    let look = font(Face::Medium, 28.0, LABEL);
    let left = x - sheet.width(line, look) / 2.0;
    sheet.write(line, left, TOP + 548.0, look);
}

/// A line with round ends: from, to, and half its width.
type Stroke = ((f32, f32), (f32, f32), f32);

/// A right hand from above, in a box of 190 x 330.
const HAND: [Stroke; 8] = [
    ((72.0, 190.0), (72.0, 34.0), 15.0),
    ((103.0, 190.0), (103.0, 118.0), 15.0),
    ((133.0, 192.0), (133.0, 126.0), 14.0),
    ((160.0, 196.0), (160.0, 142.0), 12.0),
    ((92.0, 222.0), (146.0, 222.0), 33.0),
    ((96.0, 250.0), (140.0, 250.0), 30.0),
    ((102.0, 290.0), (134.0, 290.0), 28.0),
    ((66.0, 236.0), (24.0, 180.0), 14.0),
];
/// A finger and its hand from the side.
const FINGER: [Stroke; 2] = [
    ((40.0, 60.0), (170.0, 60.0), 19.0),
    ((190.0, 78.0), (230.0, 84.0), 34.0),
];

/// The fingertips to adjust, in the place of the page.
fn draw_adjust(sheet: &mut Sheet, adjust: &Adjust) {
    let (x, y) = (LEFT, TOP);
    let title = font(Face::Bold, 34.0, TEXT);
    sheet.write("ADJUST FINGERTIPS", x + 24.0, y + 22.0, title);
    let line = "The dot belongs where you feel your fingertip. Each tap moves it 3 mm.";
    sheet.write(line, x + 24.0, y + 66.0, font(Face::Medium, 24.0, LABEL));

    let hand = Side::BOTH[adjust.hand];
    let seen = adjust.seen[adjust.hand];
    let (sign, words, color) = match adjust.note {
        _ if !seen => (
            Sign::Triangle,
            format!("{} HAND NOT SEEN", hand.name()),
            WARNING,
        ),
        Some(Note::OtherHand) => {
            let other = Side::BOTH[1 - adjust.hand].name();
            (
                Sign::Triangle,
                format!("TAP WITH YOUR {other} HAND"),
                WARNING,
            )
        }
        Some(Note::Saved) => (Sign::Circle, "SAVED".to_owned(), GOOD),
        None => (Sign::Circle, String::new(), GOOD),
    };
    if !words.is_empty() {
        let look = font(Face::SemiBold, 26.0, color);
        draw_note(sheet, Some(sign), &words, x + 1256.0, y + 42.5, look);
    }

    for (i, place) in CARDS.into_iter().enumerate() {
        draw_card(sheet, adjust, i, place);
    }
    for (place, words) in [
        (on(320.0, 112.0, 576.0, 664.0), "// FROM ABOVE"),
        (on(912.0, 112.0, 344.0, 664.0), "// FROM THE SIDE"),
    ] {
        sheet.cut_box(place, 10.0, None, (1.0, DIM));
        sheet.bracket(place, 10.0, (24.0, 34.0), 2.0, HOLO);
        let look = font(Face::SemiBold, 20.0, TEXT);
        sheet.write(words, place[0] + 20.0, place[1] + 16.0, look);
    }

    let part = if seen { 1.0 } else { 0.35 };
    let (skin, edge) = (faded(OFF, GLASS, part), faded(LABEL, GLASS, part));
    let from_above = |(px, py): (f32, f32)| {
        let px = if hand == Side::Right { px } else { 190.0 - px };
        (x + 526.3 + px * 0.86, y + 318.0 + py * 0.86)
    };
    let from_side = |(px, py): (f32, f32)| (x + 952.0 + px, y + 400.0 + py);
    for (more, color) in [(5.0, edge), (0.0, skin)] {
        for (from, to, half) in HAND {
            let ends = [from_above(from), from_above(to)];
            sheet.round_line(ends, (2.0 * half + more) * 0.86, color);
        }
        for (from, to, half) in FINGER {
            let ends = [from_side(from), from_side(to)];
            sheet.round_line(ends, 2.0 * half + more, color);
        }
    }
    draw_letter(sheet, from_above((72.0, 34.0)), hand);
    draw_letter(sheet, from_side((34.0, 60.0)), hand);

    // An arrow at each step button, pointing the way the dot goes.
    for (ax, ay, (dx, dy)) in [
        (608.0, 276.0, (0.0, -1.0)),
        (608.0, 652.0, (0.0, 1.0)),
        (428.0, 396.0, (-1.0, 0.0)),
        (788.0, 396.0, (1.0, 0.0)),
        (1084.0, 276.0, (0.0, -1.0)),
        (1084.0, 652.0, (0.0, 1.0)),
    ] {
        // From one arm's end over the point to the other's.
        let point = |back: f32, aside: f32| {
            (
                x + ax + dx * back + dy * aside,
                y + ay + dy * back + dx * aside,
            )
        };
        let arrow = [point(-6.0, -14.0), point(6.0, 0.0), point(-6.0, 14.0)];
        sheet.line(&arrow, 4.0, HOLO);
    }
}

/// One hand's card: whose it is, how far its dot was moved, and whether SteamVR sees it.
fn draw_card(sheet: &mut Sheet, adjust: &Adjust, hand: usize, place: Corners) {
    let [x, y, ..] = place;
    let chosen = hand == adjust.hand;
    let (line, name, value) = if chosen {
        (HOLO, TEXT, TEXT)
    } else {
        (OFF, LABEL, LABEL)
    };
    sheet.cut_box(place, 10.0, None, (1.0, line));
    if chosen {
        sheet.bracket(place, 10.0, (24.0, 34.0), 2.0, HOLO);
        sheet.rect(at(x, y + 24.0, 6.0, 112.0), HOLO);
    }
    let words = format!("{} HAND", Side::BOTH[hand].name());
    let look = font(Face::SemiBold, 26.0, name);
    sheet.write(&words, x + 22.0, y + 16.0, look);
    let words = match adjust.moved[hand] {
        0 => "NOT MOVED".to_owned(),
        far => format!("MOVED {far} MM"),
    };
    let look = font(Face::Mono, 22.0, value);
    sheet.write(&words, x + 22.0, y + 60.0, look);
    let (sign, words, color) = if adjust.seen[hand] {
        (Sign::Circle, "SEEN", GOOD)
    } else {
        (Sign::Triangle, "NOT SEEN", WARNING)
    };
    sheet.sign(sign, (x + 32.0, y + 121.0), 20.0, color);
    let look = font(Face::Mono, 22.0, color);
    sheet.write(words, x + 52.0, y + 108.0, look);
}

/// What the dot on a fingertip says. Each is another shape, so colour is never needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    /// In front of the panel.
    Pointing,
    /// Through it.
    Pressing,
    /// A pinch here takes hold.
    AtBorder,
    /// The panel follows this hand.
    Holding,
    /// This is the dot that moves.
    Left,
    Right,
}

impl Dot {
    pub const ALL: [Dot; 6] = [
        Dot::Pointing,
        Dot::Pressing,
        Dot::AtBorder,
        Dot::Holding,
        Dot::Left,
        Dot::Right,
    ];
}

/// How large a dot's picture is, in real pixels.
pub const DOT_PIXELS: (u32, u32) = (64, 64);

/// A dot as plain red, green, blue, alpha pixels.
pub fn draw_dot(dot: Dot) -> Vec<u8> {
    let mut sheet = Sheet::new(DOT_PIXELS, 1.0);
    let middle = (32.0, 32.0);
    match dot {
        Dot::Pointing => {
            sheet.ring(middle, 24.0, 12.0, VOID);
            sheet.ring(middle, 24.0, 6.0, HOLO);
            sheet.disc(middle, 9.0, VOID);
            sheet.disc(middle, 6.0, HOLO);
        }
        Dot::Pressing => {
            sheet.disc(middle, 30.0, VOID);
            sheet.disc(middle, 26.0, HOLO);
        }
        Dot::AtBorder => {
            draw_angles(&mut sheet, 7.0, 13.0, 12.0, VOID);
            draw_angles(&mut sheet, 7.0, 13.0, 6.0, HOLO);
            sheet.disc(middle, 12.0, VOID);
            sheet.disc(middle, 8.0, HOLO);
        }
        Dot::Holding => {
            sheet.disc(middle, 30.0, VOID);
            draw_angles(&mut sheet, 14.0, 9.0, 7.0, HOLO);
            sheet.disc(middle, 9.0, HOLO);
        }
        Dot::Left => draw_letter(&mut sheet, middle, Side::Left),
        Dot::Right => draw_letter(&mut sheet, middle, Side::Right),
    }
    sheet.pixels()
}

/// An angle in each corner of a dot's picture, this far from its edge and with arms this long.
fn draw_angles(sheet: &mut Sheet, edge: f32, arm: f32, width: f32, color: Rgb) {
    // A dark angle under a light one is as much longer as it is wider.
    let arm = arm + (width - 6.0).max(0.0) / 2.0;
    for (x, dx) in [(edge, arm), (64.0 - edge, -arm)] {
        for (y, dy) in [(edge, arm), (64.0 - edge, -arm)] {
            sheet.line(&[(x + dx, y), (x, y), (x, y + dy)], width, color);
        }
    }
}

/// The dot of the hand that is being adjusted.
fn draw_letter(sheet: &mut Sheet, (x, y): (f32, f32), hand: Side) {
    sheet.disc((x, y), 29.0, VOID);
    sheet.ring((x, y), 26.0, 5.0, HOLO);
    let letter = &hand.name()[..1];
    let place = [x - 32.0, y - 32.0, x + 32.0, y + 32.0];
    sheet.write_in(letter, place, font(Face::Bold, 38.0, TEXT));
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOK: Look = Look {
        place: Place::Page,
        border: Border::Normal,
        readout: None,
        lit: None,
        part: None,
    };
    const ADJUST: Adjust = Adjust {
        hand: 0,
        moved: [21, 0],
        seen: [true; 2],
        note: None,
        sure: false,
    };

    fn with(place: Place) -> Look {
        Look { place, ..LOOK }
    }

    /// Where a finger touches the middle of this place, on a panel of the first width.
    fn middle([l, t, r, b]: Corners) -> Spot {
        let (width, height) = FRAME;
        let (x, y) = ((l + r) / 2.0 - width / 2.0, height / 2.0 - (t + b) / 2.0);
        (x / width * METRES, y / width * METRES)
    }

    #[test]
    fn a_touch_lands_where_the_page_is_seen() {
        let wide = 0.3;
        let (page, middle) = page_in(wide);
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1) < 0.01;
        assert!(near(in_page((middle.x, middle.y), wide), (640.0, 400.0)));
        // The page's top left corner: y is up in the room and down in the page.
        let corner = (-page / 2.0, middle.y + page / 2.0 * 800.0 / 1280.0);
        assert!(near(in_page(corner, wide), (0.0, 0.0)));
        assert!(!on_page((-1.0, 5.0)) && on_page((0.0, 799.0)));
    }

    #[test]
    fn the_page_is_half_a_metre_wide_at_first() {
        assert!((page_in(METRES).0 - 0.50).abs() < 1e-4);
    }

    #[test]
    fn the_button_you_touch_is_the_button_you_see() {
        for (place, count) in [
            (Place::Page, 3),
            (Place::Failed, 4),
            (Place::Adjust(ADJUST), 11),
        ] {
            let look = with(place);
            let keys = keys(&look);
            assert_eq!(keys.len(), count);
            for key in keys {
                let usable = key.mood != Mood::Disabled;
                let touched = button_at(&look, middle(key.place), METRES);
                assert_eq!(touched, usable.then_some(key.button));
                // Clear of the band that a pinch holds.
                let [l, t, r, b] = key.place;
                assert!(l >= BAND && t >= BAND && r <= FRAME.0 - BAND && b <= FRAME.1 - BAND);
            }
        }
        let card = |look: Look, i: usize| button_at(&look, middle(CARDS[i]), METRES);
        let adjusting = with(Place::Adjust(ADJUST));
        assert_eq!(card(adjusting, 1), Some(Button::Hand(1)));
        assert_eq!(card(LOOK, 1), None, "that is the page");
    }

    #[test]
    fn while_adjusting_some_buttons_do_nothing() {
        let usable = |adjust: Adjust, button: Button| {
            let look = with(Place::Adjust(adjust));
            let key = keys(&look).into_iter().find(|key| key.button == button);
            button_at(&look, middle(key.unwrap().place), METRES).is_some()
        };
        let step = Button::Move(Way::Forward);
        assert!(usable(ADJUST, step) && usable(ADJUST, Button::Reset));
        assert!(!usable(ADJUST, Button::Hide) && usable(ADJUST, Button::Fingertips));
        let lost = Adjust {
            seen: [false, true],
            ..ADJUST
        };
        assert!(!usable(lost, step) && usable(lost, Button::Done));
        let right = Adjust { hand: 1, ..ADJUST };
        assert!(!usable(right, Button::Reset), "it was never moved");
    }

    #[test]
    fn the_thumb_is_on_its_own_side() {
        let left_of = |hand| {
            let look = with(Place::Adjust(Adjust { hand, ..ADJUST }));
            let mut keys = keys(&look).into_iter();
            keys.find(|key| key.place[0] == LEFT + 336.0)
                .unwrap()
                .button
        };
        assert_eq!(left_of(0), Button::Move(Way::LittleFinger));
        assert_eq!(left_of(1), Button::Move(Way::Thumb));
    }

    #[test]
    fn pictures_have_the_size_steamvr_is_told() {
        let (width, height) = FRAME_PIXELS;
        for place in [Place::Page, Place::Looking, Place::Adjust(ADJUST)] {
            assert_eq!(draw(&with(place)).len(), (width * height * 4) as usize);
        }
        for dot in Dot::ALL {
            assert_eq!(draw_dot(dot).len(), 64 * 64 * 4);
        }
    }
}
