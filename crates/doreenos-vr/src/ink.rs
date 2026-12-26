//! Draws what the panel's own pictures are made of: boxes with cut corners, lines, signs and words,
//! in DoreenOS's colours. Places are in the page's own pixels (CSS pixels).

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::sync::OnceLock;
use tiny_skia::{
    Color, FillRule, LineCap, Paint, Path, PathBuilder, Pixmap, PremultipliedColorU8, Rect, Stroke,
    Transform,
};

pub type Rgb = [u8; 3];

/// DoreenOS's colours, as in the web page's style sheet.
pub const VOID: Rgb = [0x08, 0x09, 0x0b];
pub const GLASS: Rgb = [0x11, 0x14, 0x18];
pub const OFF: Rgb = [0x1c, 0x22, 0x29];
pub const DIM: Rgb = [0x4a, 0x58, 0x68];
pub const HOLO: Rgb = [0xdd, 0xe6, 0xf0];
pub const LABEL: Rgb = [0x8d, 0x9a, 0xaa];
pub const TEXT: Rgb = [0xff; 3];
pub const GOOD: Rgb = [0x4c, 0xff, 0xb0];
pub const WARNING: Rgb = [0xff, 0xb3, 0x47];
pub const DANGER: Rgb = [0xff, 0x3b, 0x3b];
const VIOLET: Rgb = [0x8f, 0x7c, 0xff];

/// `color` with only this part of it left over `under`.
pub fn faded(color: Rgb, under: Rgb, part: f32) -> Rgb {
    std::array::from_fn(|i| {
        (f32::from(under[i]) + (f32::from(color[i]) - f32::from(under[i])) * part) as u8
    })
}

/// Left, top, right, bottom.
pub type Corners = [f32; 4];

/// The corners of a box from its place and size, as design programs give them.
pub const fn at(x: f32, y: f32, width: f32, height: f32) -> Corners {
    [x, y, x + width, y + height]
}

#[derive(Debug, Clone, Copy)]
pub enum Face {
    Medium,
    SemiBold,
    Bold,
    Mono,
}

impl Face {
    fn font(self) -> &'static FontRef<'static> {
        static FONTS: OnceLock<[FontRef; 4]> = OnceLock::new();
        let fonts = FONTS.get_or_init(|| {
            [
                include_bytes!("../font/rajdhani-500.ttf").as_slice(),
                include_bytes!("../font/rajdhani-600.ttf"),
                include_bytes!("../font/rajdhani-700.ttf"),
                include_bytes!("../font/share-tech-mono-400.ttf"),
            ]
            .map(|file| FontRef::try_from_slice(file).expect("the fonts are part of the program"))
        });
        &fonts[self as usize]
    }

    /// How far the standing line is under the top of a line of text, for a size of 1.
    fn ascent(self) -> f32 {
        match self {
            Face::Mono => 0.885,
            _ => 0.93,
        }
    }

    /// The space added after each letter, for a size of 1.
    fn spacing(self) -> f32 {
        match self {
            Face::Medium | Face::Mono => 0.02,
            Face::SemiBold => 0.075,
            Face::Bold => 0.095,
        }
    }
}

/// How words look.
#[derive(Debug, Clone, Copy)]
pub struct Type {
    pub face: Face,
    pub size: f32,
    pub color: Rgb,
}

pub const fn font(face: Face, size: f32, color: Rgb) -> Type {
    Type { face, size, color }
}

/// The sign in front of a message: its shape says the same as its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Circle,
    Triangle,
    Square,
}

/// A picture being drawn.
pub struct Sheet {
    map: Pixmap,
    /// How many real pixels go into one of the page's.
    scale: f32,
}

impl Sheet {
    /// An empty, see-through picture of this many real pixels.
    pub fn new((width, height): (u32, u32), scale: f32) -> Sheet {
        let map = Pixmap::new(width, height).expect("the size is not zero");
        Sheet { map, scale }
    }

    fn scaled(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }

    pub fn fill(&mut self, path: &Path, color: Rgb) {
        let scaled = self.scaled();
        self.map
            .fill_path(path, &paint(color), FillRule::Winding, scaled, None);
    }

    pub fn stroke(&mut self, path: &Path, width: f32, color: Rgb) {
        self.stroke_with(path, width, LineCap::Butt, color);
    }

    fn stroke_with(&mut self, path: &Path, width: f32, line_cap: LineCap, color: Rgb) {
        let stroke = Stroke {
            width,
            line_cap,
            ..Stroke::default()
        };
        let scaled = self.scaled();
        self.map
            .stroke_path(path, &paint(color), &stroke, scaled, None);
    }

    /// A line through these points.
    pub fn line(&mut self, points: &[(f32, f32)], width: f32, color: Rgb) {
        self.stroke(&through(points, false), width, color);
    }

    /// A line with round ends.
    pub fn round_line(&mut self, points: [(f32, f32); 2], width: f32, color: Rgb) {
        self.stroke_with(&through(&points, false), width, LineCap::Round, color);
    }

    pub fn rect(&mut self, [left, top, right, bottom]: Corners, color: Rgb) {
        let rect = Rect::from_ltrb(left, top, right, bottom).expect("a valid box");
        self.fill(&PathBuilder::from_rect(rect), color);
    }

    pub fn disc(&mut self, (x, y): (f32, f32), radius: f32, color: Rgb) {
        self.fill(&circle(x, y, radius), color);
    }

    /// A circle's line, `width` wide, with its middle at `radius`.
    pub fn ring(&mut self, (x, y): (f32, f32), radius: f32, width: f32, color: Rgb) {
        self.stroke(&circle(x, y, radius), width, color);
    }

    /// A box with all four corners cut off, filled and with a line just inside it.
    pub fn cut_box(&mut self, place: Corners, cut: f32, fill: Option<Rgb>, line: (f32, Rgb)) {
        if let Some(fill) = fill {
            self.fill(&cut_corners(place, cut), fill);
        }
        let inside = inset(place, line.0 / 2.0);
        self.stroke(&cut_corners(inside, cut), line.0, line.1);
    }

    /// The outer `band` of a box with cut corners, filled; the inside stays as it is.
    pub fn cut_ring(&mut self, place: Corners, cut: f32, band: f32, color: Rgb) {
        let mut path = PathBuilder::new();
        path.push_path(&cut_corners(place, cut));
        let [left, top, right, bottom] = inset(place, band);
        path.push_rect(Rect::from_ltrb(left, top, right, bottom).expect("a valid box"));
        let path = path.finish().expect("a valid shape");
        let scaled = self.scaled();
        self.map
            .fill_path(&path, &paint(color), FillRule::EvenOdd, scaled, None);
    }

    /// The marks on the top left and bottom right corner of a box with cut corners: `arms` is how
    /// far they go down and along.
    pub fn bracket(&mut self, place: Corners, cut: f32, arms: (f32, f32), width: f32, color: Rgb) {
        let [left, top, right, bottom] = inset(place, width / 2.0);
        let (down, along) = arms;
        let first = [
            (left, top + down),
            (left, top + cut),
            (left + cut, top),
            (left + along, top),
        ];
        self.line(&first, width, color);
        self.line(
            &first.map(|(x, y)| (left + right - x, top + bottom - y)),
            width,
            color,
        );
    }

    pub fn sign(&mut self, sign: Sign, (x, y): (f32, f32), size: f32, color: Rgb) {
        match sign {
            Sign::Circle => self.disc((x, y), size * 0.38, color),
            Sign::Triangle => {
                let (half, up) = (size * 0.45, size * 0.4);
                let points = [(x, y - up), (x + half, y + up), (x - half, y + up)];
                self.fill(&through(&points, true), color);
            }
            Sign::Square => {
                let half = size * 0.38;
                self.rect([x - half, y - half, x + half, y + half], color);
            }
        }
    }

    /// The DoreenOS emblem, `size` times as large as in the logo's own 120 x 120 box.
    pub fn emblem(&mut self, (x, y): (f32, f32), size: f32) {
        let place = |(px, py): (f32, f32)| (x + (px - 60.0) * size, y + (py - 60.0) * size);
        let arcs = [
            ([(65.46, 21.15), (96.37, 39.0), (96.37, 74.7)], HOLO),
            ([(23.63, 74.7), (23.63, 39.0), (54.54, 21.15)], HOLO),
            ([(90.92, 84.15), (60.0, 102.0), (29.08, 84.15)], VIOLET),
        ];
        for (points, color) in arcs {
            self.line(&points.map(place), 13.0 * size, color);
        }
        self.fill(&hexagon(x, y, 13.0 * 0.86 * size), HOLO);
    }

    /// Writes from `x`, with the top of the line at `top`.
    pub fn write(&mut self, words: &str, x: f32, top: f32, font: Type) {
        self.letters(words, x, top + font.face.ascent() * font.size, font);
    }

    /// Writes in the middle of a box.
    pub fn write_in(&mut self, words: &str, [left, top, right, bottom]: Corners, font: Type) {
        // Capitals, which is all our boxes have, are this part of the size tall.
        const TALL: f32 = 0.64;
        let x = (left + right - self.width(words, font)) / 2.0;
        self.letters(words, x, (top + bottom + TALL * font.size) / 2.0, font);
    }

    /// How wide these words are, without the space after the last letter.
    pub fn width(&self, words: &str, font: Type) -> f32 {
        let scaled = font.face.font().as_scaled(PxScale::from(font.size));
        let letters: f32 = words
            .chars()
            .map(|c| scaled.h_advance(scaled.glyph_id(c)))
            .sum();
        let gaps = words.chars().count().saturating_sub(1) as f32;
        letters * em(scaled.font) + gaps * font.face.spacing() * font.size
    }

    /// Writes from `x`, standing on the line `y`.
    fn letters(&mut self, words: &str, x: f32, y: f32, font: Type) {
        let face = font.face.font();
        let size = PxScale::from(font.size * self.scale * em(face));
        let scaled = face.as_scaled(size);
        let (mut x, y) = (x * self.scale, y * self.scale);
        for c in words.chars() {
            let id = face.glyph_id(c);
            let glyph = id.with_scale_and_position(size, ab_glyph::point(x, y));
            x += scaled.h_advance(id) + font.face.spacing() * font.size * self.scale;
            let Some(outline) = face.outline_glyph(glyph) else {
                continue; // a space
            };
            let corner = outline.px_bounds().min;
            outline.draw(|dx, dy, cover| {
                let (px, py) = (corner.x as i32 + dx as i32, corner.y as i32 + dy as i32);
                self.blend(px, py, font.color, cover.min(1.0));
            });
        }
    }

    /// Lays a colour over one real pixel. Only for places that are solid already.
    fn blend(&mut self, x: i32, y: i32, color: Rgb, part: f32) {
        let (width, height) = (self.map.width() as i32, self.map.height() as i32);
        if !(0..width).contains(&x) || !(0..height).contains(&y) {
            return;
        }
        let pixel = &mut self.map.pixels_mut()[(y * width + x) as usize];
        let [r, g, b] = faded(color, [pixel.red(), pixel.green(), pixel.blue()], part);
        *pixel = PremultipliedColorU8::from_rgba(r, g, b, 255).expect("a solid colour is valid");
    }

    /// The glass behind DoreenOS's pages: a soft light from the top and the middle, fine lines, and
    /// two hatched corners, as in the PC window's style sheet.
    pub fn glass(&mut self, place: Corners) {
        let [left, top, right, bottom] = place;
        let (width, height) = (right - left, bottom - top);
        let light = |x: f32, y: f32, wide: f32, high: f32, middle: f32| {
            let far = ((x - width / 2.0) / (wide * width)).hypot((y - middle) / (high * height));
            0.10 * (1.0 - far).max(0.0)
        };
        let real = place.map(|side| (side * self.scale).round() as i32);
        for py in real[1]..real[3] {
            for px in real[0]..real[2] {
                let x = (px as f32 + 0.5) / self.scale - left;
                let y = (py as f32 + 0.5) / self.scale - top;
                self.blend(px, py, VOID, 1.0);
                // The far corners are darker.
                let far = ((x / width - 0.5).hypot(y / height - 0.5) * 2.0_f32.sqrt() - 0.5) * 2.0;
                self.blend(px, py, [0; 3], 0.2 * far.clamp(0.0, 1.0));
                self.blend(px, py, HOLO, light(x, y, 0.38, 0.42, height / 2.0));
                self.blend(px, py, HOLO, light(x, y, 0.75, 0.22, 0.0));
                if y % 3.0 < 1.0 {
                    self.blend(px, py, HOLO, 0.02);
                }
                self.blend(px, py, HOLO, hatch(x, y, width, height));
            }
        }
    }

    /// Copies a finished picture of the same size over this one.
    pub fn copy(&mut self, other: &Sheet) {
        self.map.data_mut().copy_from_slice(other.map.data());
    }

    /// The picture's pixels with ordinary (not premultiplied) transparency, as SteamVR wants them.
    pub fn pixels(&self) -> Vec<u8> {
        let plain = |pixel: &PremultipliedColorU8| {
            if pixel.is_opaque() {
                return [pixel.red(), pixel.green(), pixel.blue(), 255];
            }
            let c = pixel.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        };
        self.map.pixels().iter().flat_map(plain).collect()
    }
}

/// `ab_glyph` counts a font's size from its highest to its lowest point; designs count the em.
fn em(font: &FontRef) -> f32 {
    font.height_unscaled() / font.units_per_em().unwrap_or(1000.0)
}

/// How strong the hatching is at this place on the glass.
fn hatch(x: f32, y: f32, width: f32, height: f32) -> f32 {
    /// The size of the hatched pieces, and how much of the first is above the top.
    const PIECE: (f32, f32) = (456.0, 301.0);
    const ABOVE: f32 = 101.0;
    let across = |x: f32, y: f32| (x - y).rem_euclid(7.0) < 1.4;
    let (px, py) = (x / PIECE.0, (y + ABOVE) / PIECE.1);
    if py < 1.0 && px < 0.33 + 0.67 * py {
        return if across(x, y) {
            0.05 * (0.3 + 0.7 * px)
        } else {
            0.0
        };
    }
    let (px, py) = (
        (x - (width - PIECE.0)) / PIECE.0,
        (y - (height - PIECE.1 + ABOVE)) / PIECE.1,
    );
    if py > 0.0 && px > 0.57 * py {
        return if across(x, y) {
            0.05 * (1.0 - 0.7 * px)
        } else {
            0.0
        };
    }
    0.0
}

fn paint(color: Rgb) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(color[0], color[1], color[2], 255));
    paint
}

fn circle(x: f32, y: f32, radius: f32) -> Path {
    PathBuilder::from_circle(x, y, radius).expect("a valid circle")
}

fn through(points: &[(f32, f32)], close: bool) -> Path {
    let mut path = PathBuilder::new();
    path.move_to(points[0].0, points[0].1);
    for (x, y) in &points[1..] {
        path.line_to(*x, *y);
    }
    if close {
        path.close();
    }
    path.finish().expect("a valid line")
}

/// The six corners of a hexagon that stands on one of them, from the top on.
pub fn hexagon_corners(x: f32, y: f32, radius: f32) -> [(f32, f32); 6] {
    std::array::from_fn(|i| {
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_3).sin_cos();
        (x + radius * sin, y - radius * cos)
    })
}

pub fn hexagon(x: f32, y: f32, radius: f32) -> Path {
    through(&hexagon_corners(x, y, radius), true)
}

fn inset([left, top, right, bottom]: Corners, by: f32) -> Corners {
    [left + by, top + by, right - by, bottom - by]
}

fn cut_corners([l, t, r, b]: Corners, cut: f32) -> Path {
    let points = [
        (l + cut, t),
        (r - cut, t),
        (r, t + cut),
        (r, b - cut),
        (r - cut, b),
        (l + cut, b),
        (l, b - cut),
        (l, t + cut),
    ];
    through(&points, true)
}
