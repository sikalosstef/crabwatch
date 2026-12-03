//! Software pixel-art renderer: everything is drawn at "logical" pixel resolution
//! into a small ARGB canvas, then blown up by an integer scale for the window.

use crate::config::{Config, Layout};
use crate::state::{Activity, CrabView, Usage, Window};

// ---------------------------------------------------------------- canvas

/// Pixels are stored at screen resolution. Drawing calls take *logical* (sprite)
/// coordinates; each logical pixel covers floor(x*s)..floor((x+1)*s) screen pixels,
/// so fractional scales like 2.5x work. Text is drawn on the fine screen grid with
/// its own pixel size `ts`, so it can be smaller than a sprite pixel.
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>, // 0xAARRGGBB, straight alpha
    pub s: f32,
    pub ts: i32,
    /// Optional horizontal clip (screen pixels, [x0, x1)) for scrolling text.
    pub clip: Option<(i32, i32)>,
    /// Where each creature's card is (screen px: x, y, w, h, view index), for hover.
    pub hits: Vec<(i32, i32, i32, i32, usize)>,
}

impl Canvas {
    /// A 1:1 canvas (logical pixel = screen pixel).
    pub fn new(w: i32, h: i32) -> Self {
        Self::scaled(w, h, 1.0, 1)
    }

    /// Canvas for a `lw` x `lh` logical area at scale `s`, text pixel size `ts`.
    pub fn scaled(lw: i32, lh: i32, s: f32, ts: i32) -> Self {
        let w = (lw as f32 * s).ceil().max(1.0) as i32;
        let h = (lh as f32 * s).ceil().max(1.0) as i32;
        Self { w, h, px: vec![0; (w * h) as usize], s, ts: ts.max(1), clip: None, hits: Vec::new() }
    }

    /// Logical coordinate -> screen pixel edge.
    pub fn edge(&self, v: i32) -> i32 {
        (v as f32 * self.s).floor() as i32
    }

    /// Plot one screen pixel.
    pub fn raw(&mut self, x: i32, y: i32, c: u32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        if let Some((a, b)) = self.clip {
            if x < a || x >= b {
                return;
            }
        }
        let i = (y * self.w + x) as usize;
        let a = c >> 24;
        if a == 255 {
            self.px[i] = c;
        } else if a > 0 {
            self.px[i] = blend(self.px[i], c);
        }
    }

    pub fn raw_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for yy in y.max(0)..(y + h).min(self.h) {
            for xx in x.max(0)..(x + w).min(self.w) {
                self.raw(xx, yy, c);
            }
        }
    }

    /// Plot one logical pixel.
    pub fn put(&mut self, x: i32, y: i32, c: u32) {
        self.rect(x, y, 1, 1, c);
    }

    /// Fill a logical rectangle.
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let (x0, y0) = (self.edge(x), self.edge(y));
        let (x1, y1) = (self.edge(x + w), self.edge(y + h));
        self.raw_rect(x0, y0, x1 - x0, y1 - y0, c);
    }

    /// Convert to premultiplied BGRA (the layout UpdateLayeredWindow wants).
    pub fn to_premul(&self, out: &mut [u32]) {
        for (o, &c) in out.iter_mut().zip(self.px.iter()) {
            let a = c >> 24;
            *o = if a == 0 {
                0
            } else {
                let r = ((c >> 16) & 255) * a / 255;
                let g = ((c >> 8) & 255) * a / 255;
                let b = (c & 255) * a / 255;
                (a << 24) | (r << 16) | (g << 8) | b
            };
        }
    }
}

fn blend(dst: u32, src: u32) -> u32 {
    let sa = (src >> 24) as f32 / 255.0;
    let da = (dst >> 24) as f32 / 255.0;
    let oa = sa + da * (1.0 - sa);
    if oa <= 0.0 {
        return 0;
    }
    let ch = |shift: u32| {
        let s = ((src >> shift) & 255) as f32;
        let d = ((dst >> shift) & 255) as f32;
        ((s * sa + d * da * (1.0 - sa)) / oa).round() as u32
    };
    ((oa * 255.0).round() as u32) << 24 | ch(16) << 16 | ch(8) << 8 | ch(0)
}

pub const fn rgb(c: u32) -> u32 {
    0xFF00_0000 | c
}

pub fn alpha(c: u32, a: f32) -> u32 {
    let a = (a.clamp(0.0, 1.0) * ((c >> 24) as f32)).round() as u32;
    (a << 24) | (c & 0x00FF_FFFF)
}

pub fn shade(c: u32, f: f32) -> u32 {
    let ch = |s: u32| ((((c >> s) & 255) as f32 * f).clamp(0.0, 255.0)) as u32;
    (c & 0xFF00_0000) | ch(16) << 16 | ch(8) << 8 | ch(0)
}

fn hash(n: i32) -> u32 {
    let mut x = (n as u32) ^ 0x9E37_79B9;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

// ---------------------------------------------------------------- colours

pub const CRAB_COLORS: [u32; 7] = [
    rgb(0xD97757), // Claude orange (main agent)
    rgb(0x3FB6A8), // teal
    rgb(0x9B7BDB), // purple
    rgb(0x6CBF4E), // green
    rgb(0x4E8FD9), // blue
    rgb(0xD96B9E), // pink
    rgb(0xD9A84A), // gold
];

pub fn body_color(i: usize) -> u32 {
    if i == 0 {
        CRAB_COLORS[0]
    } else {
        CRAB_COLORS[1 + (i - 1) % 6]
    }
}

/// Main agents get their mascot's colour; subagents keep the shared palette.
pub fn mascot_color(v: &CrabView) -> u32 {
    if v.color != 0 {
        return body_color(v.color);
    }
    match v.mascot {
        1 => rgb(0x34B98F), // octopus green (Codex / ChatGPT)
        2 => rgb(0x7D8CF2), // cat periwinkle (Gemini)
        _ => body_color(0), // crab orange (Claude)
    }
}

pub fn activity_color(a: Activity) -> u32 {
    rgb(match a {
        Activity::Idle => 0x9AA3AE,
        Activity::Thinking => 0xF2B880,
        Activity::Reading => 0xA8E0C8,
        Activity::Editing => 0xF6D743,
        Activity::Running => 0x6BE07B,
        Activity::Web => 0x79B8F2,
        Activity::Search => 0x8FC8FF,
        Activity::Browser => 0x6FA8FF,
        Activity::Computer => 0xC8D0DA,
        Activity::Sheet => 0x5CCF5C,
        Activity::Cad => 0x4EC3E0,
        Activity::Git => 0xF39C3D,
        Activity::Build => 0xB8C4D0,
        Activity::Test => 0xA8E05C,
        Activity::Data => 0x6FB7FF,
        Activity::Docs => 0xEFEADB,
        Activity::Design => 0xFF8FB1,
        Activity::Planning => 0xC3B4F5,
        Activity::Delegating => 0x8FDDEA,
        Activity::Tooling => 0xF6D743,
        Activity::Asking => 0xFFD84A,
        Activity::Permission => 0xFFA040,
        Activity::Compacting => 0xB08CF0,
        Activity::Done => 0x6BE07B,
        Activity::Limit => 0xFF5A4E,
        Activity::Error => 0xFF5A4E,
    })
}

fn pc(ch: u8) -> Option<u32> {
    Some(rgb(match ch {
        b'k' => 0x26262B,
        b'w' => 0xF7F4EC,
        b'y' => 0xF6D743,
        b'Y' => 0xD9A520,
        b'o' => 0xF39C3D,
        b'r' => 0xE5533D,
        b'g' => 0x5CCF5C,
        b'G' => 0x2E9E4F,
        b'b' => 0x4A8FE7,
        b'B' => 0x2F5FB3,
        b'p' => 0x7A4FD6,
        b'P' => 0xB9A8F0,
        b'c' => 0x8FDDEA,
        b's' => 0x9AAABF,
        b'S' => 0x5B6B80,
        b'l' => 0xEFEADB,
        b'L' => 0xB5AE97,
        b'm' => 0xA8D8C0,
        b'n' => 0x8B5A2B,
        b'i' => 0xFF8FB1,
        _ => return None,
    }))
}

// ---------------------------------------------------------------- 3x5 font

fn glyph(c: char) -> [u8; 5] {
    match c.to_ascii_uppercase() {
        'A' => [2, 5, 7, 5, 5],
        'B' => [6, 5, 6, 5, 6],
        'C' => [3, 4, 4, 4, 3],
        'D' => [6, 5, 5, 5, 6],
        'E' => [7, 4, 6, 4, 7],
        'F' => [7, 4, 6, 4, 4],
        'G' => [3, 4, 5, 5, 3],
        'H' => [5, 5, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7],
        'J' => [1, 1, 1, 5, 2],
        'K' => [5, 5, 6, 5, 5],
        'L' => [4, 4, 4, 4, 7],
        'M' => [5, 7, 7, 5, 5],
        'N' => [6, 5, 5, 5, 5],
        'O' => [2, 5, 5, 5, 2],
        'P' => [6, 5, 6, 4, 4],
        'Q' => [2, 5, 5, 6, 3],
        'R' => [6, 5, 6, 5, 5],
        'S' => [3, 4, 2, 1, 6],
        'T' => [7, 2, 2, 2, 2],
        'U' => [5, 5, 5, 5, 7],
        'V' => [5, 5, 5, 5, 2],
        'W' => [5, 5, 7, 7, 5],
        'X' => [5, 5, 2, 5, 5],
        'Y' => [5, 5, 2, 2, 2],
        'Z' => [7, 1, 2, 4, 7],
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [6, 1, 2, 4, 7],
        '3' => [6, 1, 2, 1, 6],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 6, 1, 6],
        '6' => [3, 4, 7, 5, 7],
        '7' => [7, 1, 2, 2, 2],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 6],
        ':' => [0, 2, 0, 2, 0],
        '/' => [1, 1, 2, 4, 4],
        '?' => [6, 1, 2, 0, 2],
        '!' => [2, 2, 2, 0, 2],
        '.' => [0, 0, 0, 0, 2],
        '-' | '_' => [0, 0, 7, 0, 0],
        '+' => [0, 2, 7, 2, 0],
        '%' => [5, 1, 2, 4, 5],
        ',' => [0, 0, 0, 2, 4],
        ';' => [0, 2, 0, 2, 4],
        '\'' => [2, 2, 0, 0, 0],
        '"' => [5, 5, 0, 0, 0],
        '`' => [4, 2, 0, 0, 0],
        '(' => [1, 2, 2, 2, 1],
        ')' => [4, 2, 2, 2, 4],
        '[' => [3, 2, 2, 2, 3],
        ']' => [6, 2, 2, 2, 6],
        '{' => [3, 2, 6, 2, 3],
        '}' => [6, 2, 3, 2, 6],
        '<' => [1, 2, 4, 2, 1],
        '>' => [4, 2, 1, 2, 4],
        '=' => [0, 7, 0, 7, 0],
        '*' => [0, 5, 2, 5, 0],
        '#' => [5, 7, 5, 7, 5],
        '&' => [2, 5, 2, 5, 3],
        '@' => [2, 5, 7, 4, 3],
        '$' => [3, 6, 2, 3, 6],
        '~' => [0, 3, 6, 0, 0],
        '|' => [2, 2, 2, 2, 2],
        '\\' => [4, 4, 2, 1, 1],
        '^' => [2, 5, 0, 0, 0],
        '\u{2713}' => [0, 1, 5, 2, 0], // check (step done)
        '\u{25B6}' => [4, 6, 7, 6, 4], // play arrow (step in progress)
        '\u{25CB}' => [0, 2, 5, 2, 0], // ring (step to do)
        '\u{00B7}' => [0, 0, 2, 0, 0], // middle dot
        _ => [0, 0, 0, 0, 0],
    }
}

/// Text drawn as part of the sprite art (one font pixel = one logical pixel).
pub fn art_text(cv: &mut Canvas, x: i32, y: i32, s: &str, c: u32) {
    for (i, ch) in s.chars().enumerate() {
        let g = glyph(ch);
        for (row, bits) in g.iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) != 0 {
                    cv.put(x + i as i32 * 4 + col, y + row as i32, c);
                }
            }
        }
    }
}

/// Width of UI text in screen pixels.
pub fn text_px(cv: &Canvas, s: &str) -> i32 {
    let n = s.chars().count() as i32;
    if n == 0 { 0 } else { (n * 4 - 1) * cv.ts }
}

/// Height of UI text in logical pixels (rounded up).
pub fn text_rows(s: f32, ts: i32) -> i32 {
    ((5 * ts) as f32 / s).ceil() as i32
}

/// How many characters of UI text fit in `logical_w`.
pub fn text_fit(cv: &Canvas, logical_w: i32) -> usize {
    (((logical_w as f32 * cv.s) as i32 + cv.ts) / (4 * cv.ts)).max(1) as usize
}

fn text_raw(cv: &mut Canvas, sx: i32, sy: i32, s: &str, c: u32) {
    let t = cv.ts;
    for (i, ch) in s.chars().enumerate() {
        let g = glyph(ch);
        for (row, bits) in g.iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) != 0 {
                    cv.raw_rect(sx + (i as i32 * 4 + col) * t, sy + row as i32 * t, t, t, c);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// UI text on the fine grid, anchored at logical (x, y), with an optional dark outline.
pub fn ui_text(cv: &mut Canvas, x: i32, y: i32, align: Align, s: &str, c: u32, outline: u32) {
    let w = text_px(cv, s);
    let ax = cv.edge(x);
    let sx = match align {
        Align::Left => ax,
        Align::Center => ax - w / 2,
        Align::Right => ax - w,
    };
    let sy = cv.edge(y);
    text_at(cv, sx, sy, s, c, outline);
}

/// UI text at screen coordinates, with an optional outline.
fn text_at(cv: &mut Canvas, sx: i32, sy: i32, s: &str, c: u32, outline: u32) {
    if outline >> 24 > 0 {
        let o = (cv.ts / 2).max(1);
        for (dx, dy) in [(-o, 0), (o, 0), (0, -o), (0, o)] {
            text_raw(cv, sx + dx, sy + dy, s, outline);
        }
    }
    text_raw(cv, sx, sy, s, c);
}

/// A line of coloured text segments inside logical [x, x+w). Centred if it fits,
/// otherwise it scrolls like a ticker (pausing at the start of each loop).
pub fn ticker(cv: &mut Canvas, x: i32, w: i32, y: i32, segs: &[(&str, u32)], t: f32, anim: bool, outline: u32) {
    let space = 4 * cv.ts;
    let segs: Vec<(&str, u32)> = segs.iter().copied().filter(|(s, _)| !s.is_empty()).collect();
    if segs.is_empty() {
        return;
    }
    let total: i32 = segs.iter().map(|(s, _)| text_px(cv, s)).sum::<i32>() + space * (segs.len() as i32 - 1);
    let (x0, x1) = (cv.edge(x), cv.edge(x + w));
    let sy = cv.edge(y);
    let draw = |cv: &mut Canvas, mut sx: i32| {
        for (s, c) in &segs {
            text_at(cv, sx, sy, s, *c, outline);
            sx += text_px(cv, s) + space;
        }
    };
    if total <= x1 - x0 {
        draw(cv, x0 + (x1 - x0 - total) / 2);
        return;
    }
    let gap = space * 4;
    let period = total + gap;
    let speed = 9.0 * cv.ts as f32; // screen px per second
    let pause = 1.6;
    let cycle = period as f32 / speed + pause;
    let ph = if anim { t % cycle } else { 0.0 };
    let off = ((ph - pause).max(0.0) * speed) as i32;
    let old = cv.clip;
    cv.clip = Some((x0, x1));
    draw(cv, x0 - off);
    if off > 0 {
        draw(cv, x0 - off + period);
    }
    cv.clip = old;
}

// ---------------------------------------------------------------- crab

/// Size of the crab sprite box in logical pixels.
pub const CRAB_W: i32 = 32;
pub const CRAB_H: i32 = 26;

struct Pen<'a> {
    cv: &'a mut Canvas,
    ox: i32,
    oy: i32,
}

impl Pen<'_> {
    fn put(&mut self, x: i32, y: i32, c: u32) {
        self.cv.put(self.ox + x, self.oy + y, c);
    }
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.cv.rect(self.ox + x, self.oy + y, w, h, c);
    }
    fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: u32) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let (mut x, mut y, mut err) = (x0, y0, dx + dy);
        loop {
            self.put(x, y, c);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }
    /// Mouse pointer with its tip at (x, y).
    fn cursor(&mut self, x: i32, y: i32) {
        let k = pc(b'k').unwrap();
        let w = pc(b'w').unwrap();
        for (dx, dy) in [(0, 0), (0, 1), (0, 2), (0, 3), (1, 1), (1, 2), (1, 3), (2, 2), (2, 3), (1, 4), (3, 3)] {
            self.put(x + dx, y + dy, k);
        }
        self.put(x + 1, y + 2, w);
    }
    fn blit(&mut self, x: i32, y: i32, rows: &[&str]) {
        self.blit_ex(x, y, rows, 0, false);
    }
    /// rot: quarter turns clockwise (square bitmaps only); flip: mirror horizontally.
    fn blit_ex(&mut self, x: i32, y: i32, rows: &[&str], rot: i32, flip: bool) {
        let h = rows.len() as i32;
        for (ry, row) in rows.iter().enumerate() {
            let w = row.len() as i32;
            for (rx, ch) in row.bytes().enumerate() {
                if let Some(c) = pc(ch) {
                    let (mut px, py) = (rx as i32, ry as i32);
                    if flip {
                        px = w - 1 - px;
                    }
                    let (qx, qy) = match rot.rem_euclid(4) {
                        1 => (h - 1 - py, px),
                        2 => (w - 1 - px, h - 1 - py),
                        3 => (py, w - 1 - px),
                        _ => (px, py),
                    };
                    self.put(x + qx, y + qy, c);
                }
            }
        }
    }
}

enum Eyes {
    Look(i32, i32),
    Wide(i32, i32),
    Closed,
    Happy,
    X,
}

enum Mouth {
    Smile,
    Small,
    Open,
    Sad,
    Snore,
}

enum Arms {
    Down,
    BothUp,
    RightUp,
}

const BULB: [&str; 9] = [
    "..yyy..", ".yyyyy.", "yyywyyy", "yywyyyy", "yyyyyyy", ".yyyyy.", "..yYy..", "..sSs..", "..SsS..",
];
const HARD_HAT: [&str; 5] = [
    "....yyyyyyyy....",
    "..yyyyywyyyyyy..",
    ".yyyyyywyyyyyyy.",
    ".yyyyyyyyyyyyyy.",
    "YYYYYYYYYYYYYYYY",
];
const WRENCH: [&str; 9] = ["s.s", "s.s", "sss", ".s.", ".s.", ".s.", ".S.", ".S.", ".S."];
const BOLT: [&str; 6] = ["...yy", "..yy.", ".yyyy", "..yy.", ".yy..", ".y..."];
const CHECK: [&str; 7] = [
    "........g", ".......gG", "g.....gG.", "Gg...gG..", ".Gg.gG...", "..GgG....", "...G.....",
];
const SPIRAL: [&str; 9] = [
    "ppppppppp", "p.......p", "p.ppppp.p", "p.p...p.p", "p.p.p.p.p", "p.p.ppp.p", "p.p.....p", "p.ppppppp",
    "p........",
];
const BUBBLE_Q: [&str; 10] = [
    ".yyyyyyy.", "yyykkkyyy", "yykyyykyy", "yyyyykkyy", "yyyykyyyy", "yyyyyyyyy", "yyyykyyyy", ".yyyyyyy.",
    "..yy.....", ".y.......",
];
const BUBBLE_EX: [&str; 10] = [
    ".ooooooo.", "ooookoooo", "ooookoooo", "ooookoooo", "ooookoooo", "ooooooooo", "ooookoooo", ".ooooooo.",
    "..oo.....", ".o.......",
];
const BATTERY: [&str; 6] =
    ["SSSSSSSSSS.", "S........SS", "S........SS", "S........SS", "S........SS", "SSSSSSSSSS."];
const FIRE: [&str; 8] = [
    "....o....", "...oy..o.", "..oyo.oo.", ".oyyo.oyo", ".oyyyoyyo", "oyywyyyyo", "oyywwyyro", ".rrrrrrr.",
];
const GLOBE_MASK: [&str; 9] = [
    "..xxxxx..", ".xxxxxxx.", "xxxxxxxxx", "xxxxxxxxx", "xxxxxxxxx", "xxxxxxxxx", "xxxxxxxxx", ".xxxxxxx.",
    "..xxxxx..",
];
const GLOBE_LAND: [&str; 9] = [
    "..gg....ggg.....g.",
    ".gggg..gggg....gg.",
    "..ggg...gg...gggg.",
    "...g.....g..ggg...",
    "....gg.......g....",
    "...ggg...g.......g",
    "....g...ggg....ggg",
    ".........g.....gg.",
    "..........gg......",
];

/// Draw one crab with its activity prop. `t` = global seconds, used for animation.
pub fn draw_crab(cv: &mut Canvas, ox: i32, oy: i32, v: &CrabView, t: f32, anim: bool, empty: bool) {
    let f = if anim { t } else { 0.0 };
    let tick = |rate: f32| (f * rate).floor() as i32;
    let act = v.activity;
    let celebrate = act == Activity::Done && v.phase < 6.0 && !empty;
    let sleeping = (act == Activity::Done && !celebrate) || empty;
    let working = act.is_working();

    let base = if empty { rgb(0xB0A49A) } else { mascot_color(v) };
    let body = if act == Activity::Limit { shade(base, 0.8) } else { base };
    let dark = shade(body, 0.78);
    let light = shade(body, 1.13);
    let by = if working || celebrate { -(tick(if celebrate { 6.0 } else { 4.0 }).rem_euclid(2)) } else { 0 };

    let mut p = Pen { cv, ox, oy };
    let sweep = if anim { ((f * 1.3).sin() * 5.0).round() as i32 } else { 0 };

    // Pose table.
    let (eyes, mouth, arms, glasses) = match act {
        _ if empty || sleeping => (Eyes::Closed, Mouth::Snore, Arms::Down, false),
        Activity::Done => (Eyes::Happy, Mouth::Smile, Arms::BothUp, false),
        Activity::Idle => (Eyes::Look(0, 0), Mouth::Smile, Arms::Down, false),
        Activity::Thinking => (Eyes::Look(0, -1), Mouth::Small, Arms::Down, false),
        Activity::Reading => (Eyes::Look(-1, 0), Mouth::Small, Arms::Down, true),
        Activity::Editing => (Eyes::Look(1, 0), Mouth::Small, Arms::Down, false),
        Activity::Running => (Eyes::Look(-1, 1), Mouth::Small, Arms::Down, false),
        Activity::Web => (Eyes::Look(0, -1), Mouth::Small, Arms::Down, true),
        Activity::Search => (Eyes::Look(sweep.signum(), -1), Mouth::Small, Arms::Down, false),
        Activity::Browser => (Eyes::Look(-1, 1), Mouth::Small, Arms::Down, false),
        Activity::Computer => (Eyes::Look(0, -1), Mouth::Small, Arms::Down, false),
        Activity::Sheet => (Eyes::Look(0, -1), Mouth::Small, Arms::Down, true),
        Activity::Cad => (Eyes::Look(0, -1), Mouth::Small, Arms::Down, false),
        Activity::Git => (Eyes::Look(0, -1), Mouth::Smile, Arms::Down, false),
        Activity::Build => (Eyes::Look(1, -1), Mouth::Small, Arms::Down, false),
        Activity::Test => (Eyes::Look(1, 0), Mouth::Small, Arms::Down, false),
        Activity::Data => (Eyes::Look(0, -1), Mouth::Small, Arms::Down, true),
        Activity::Docs => (Eyes::Look(-1, 1), Mouth::Smile, Arms::Down, false),
        Activity::Design => (Eyes::Look(1, -1), Mouth::Smile, Arms::Down, false),
        Activity::Planning => (Eyes::Look(1, 0), Mouth::Smile, Arms::Down, false),
        Activity::Delegating => (Eyes::Look(0, 0), Mouth::Smile, Arms::Down, false),
        Activity::Tooling => (Eyes::Look(1, -1), Mouth::Small, Arms::Down, false),
        Activity::Asking | Activity::Permission => (Eyes::Wide(1, -1), Mouth::Open, Arms::RightUp, false),
        Activity::Compacting => (Eyes::X, Mouth::Small, Arms::Down, false),
        Activity::Limit => (Eyes::X, Mouth::Sad, Arms::Down, false),
        Activity::Error => (Eyes::Wide(0, 0), Mouth::Sad, Arms::Down, false),
    };

    // ---- props behind the body
    if act == Activity::Delegating && !sleeping {
        // broadcast arcs
        let lit = tick(3.0).rem_euclid(3);
        for (i, r) in [3, 5, 7].iter().enumerate() {
            let c = if i as i32 == lit { pc(b'c').unwrap() } else { alpha(pc(b'c').unwrap(), 0.35) };
            for dx in -r..=*r {
                let dy = (((r * r - dx * dx) as f32).sqrt()).round() as i32;
                p.put(16 + dx, 9 - dy + by, c);
            }
        }
    }

    let pink = pc(b'i').unwrap();
    // ---- cat tail (behind the body)
    if v.mascot == 2 {
        let swish = if anim { tick(2.0).rem_euclid(2) } else { 0 };
        let tail: [(i32, i32); 6] = if swish == 0 {
            [(23, 21), (24, 21), (25, 20), (25, 19), (25, 18), (26, 17)]
        } else {
            [(23, 21), (24, 21), (25, 20), (26, 19), (26, 18), (27, 17)]
        };
        for (i, (tx, ty)) in tail.iter().enumerate() {
            p.put(*tx, ty + by, if i == 5 { light } else { dark });
        }
    }

    // ---- body
    match v.mascot {
        1 => {
            // octopus: domed head, tentacles instead of legs
            p.rect(11, 12 + by, 10, 1, light);
            p.rect(10, 13 + by, 12, 1, body);
            p.rect(9, 14 + by, 14, 8, body);
            p.rect(11, 13 + by, 8, 1, light);
            p.rect(22, 14 + by, 1, 8, dark);
            p.put(13, 14 + by, dark);
            p.put(19, 15 + by, dark);
            p.put(17, 13 + by, dark);
        }
        2 => {
            // cat: ears on a crab-shaped body
            p.rect(9, 15 + by, 14, 8, body);
            p.rect(10, 15 + by, 12, 1, light);
            p.rect(9, 22 + by, 14, 1, dark);
            p.rect(22, 15 + by, 1, 8, dark);
            p.put(10, 12 + by, body);
            p.rect(10, 13 + by, 2, 1, body);
            p.rect(10, 14 + by, 3, 1, body);
            p.put(21, 12 + by, dark);
            p.rect(20, 13 + by, 2, 1, dark);
            p.rect(19, 14 + by, 3, 1, dark);
            p.put(10, 13 + by, pink);
            p.put(21, 13 + by, pink);
        }
        _ => {
            p.rect(9, 15 + by, 14, 8, body);
            p.rect(10, 15 + by, 12, 1, light);
            p.rect(9, 22 + by, 14, 1, dark);
            p.rect(22, 15 + by, 1, 8, dark);
        }
    }

    // ---- legs
    let lift = if working && anim { tick(4.0).rem_euclid(2) } else { -1 };
    if v.mascot == 1 {
        let wave = if anim { tick(if working { 5.0 } else { 2.0 }) } else { 0 };
        for i in 0..5 {
            let tx = 9 + i * 3;
            let c = if i % 2 == 1 { dark } else { body };
            p.rect(tx, 22 + by, 2, 2, c);
            let curl = (wave + i).rem_euclid(2) == 0;
            p.put(if curl { tx - 1 } else { tx + 2 }, 24, c);
            p.put(if curl { tx } else { tx + 1 }, 24, c);
        }
    } else {
        for (i, lx) in [10, 12, 19, 21].iter().enumerate() {
            let top = 23 + by;
            let lifted = lift >= 0 && (i as i32 % 2) == lift;
            let bottom = if lifted { 23 } else { 24 };
            for y in top..=bottom {
                p.put(*lx, y, if i % 2 == 1 { dark } else { body });
            }
        }
    }

    // ---- arms
    let wave = tick(5.0).rem_euclid(2);
    let arm_up = |p: &mut Pen, x: i32, claw_l: i32, claw_r: i32, lift: i32| {
        p.rect(x, 13 + by - lift, 2, 6 + lift, body);
        p.put(claw_l, 12 + by - lift, body);
        p.put(claw_r, 12 + by - lift, body);
    };
    match arms {
        Arms::Down => {
            p.rect(7, 18 + by, 2, 2, body);
            p.rect(23, 18 + by, 2, 2, dark);
        }
        Arms::BothUp => {
            arm_up(&mut p, 6, 5, 8, wave);
            arm_up(&mut p, 24, 23, 26, 1 - wave);
            p.put(8, 18 + by, body);
            p.put(23, 18 + by, body);
        }
        Arms::RightUp => {
            p.rect(7, 18 + by, 2, 2, body);
            arm_up(&mut p, 24, 23, 26, wave);
            p.put(23, 18 + by, body);
        }
    }

    // ---- face
    let k = pc(b'k').unwrap();
    let blink = anim && (f % 3.7) < 0.14;
    if glasses {
        let frame = pc(b'p').unwrap();
        let lens = alpha(pc(b'c').unwrap(), 0.85);
        for lx in [11, 18] {
            p.rect(lx, 16 + by, 4, 4, frame);
            p.rect(lx + 1, 17 + by, 2, 2, lens);
        }
        p.rect(15, 17 + by, 3, 1, frame);
    }
    for (i, ex) in [12, 19].iter().enumerate() {
        let ex = *ex;
        let y = 17 + by;
        match eyes {
            Eyes::Look(dx, dy) | Eyes::Wide(dx, dy) => {
                let wide = matches!(eyes, Eyes::Wide(..));
                let (dx, dy) = if glasses { (dx.clamp(0, 1), dy.clamp(0, 0)) } else { (dx, dy) };
                if blink {
                    p.rect(ex + dx, y + 1 + dy, if wide { 2 } else { 1 }, 1, k);
                } else if wide {
                    p.rect(ex + dx - if i == 0 { 1 } else { 0 }, y + dy, 2, 2, k);
                    p.put(ex + dx - if i == 0 { 1 } else { 0 }, y + dy, pc(b'w').unwrap());
                } else {
                    p.rect(ex + dx, y + dy, 1, 2, k);
                }
            }
            Eyes::Closed => p.rect(ex - (i == 0) as i32, y + 1, 2, 1, k),
            Eyes::Happy => {
                p.put(ex - 1, y + 1, k);
                p.put(ex, y, k);
                p.put(ex + 1, y + 1, k);
            }
            Eyes::X => {
                for (dx, dy) in [(-1, -1), (1, -1), (0, 0), (-1, 1), (1, 1)] {
                    p.put(ex + dx, y + 1 + dy, k);
                }
            }
        }
    }
    let w = pc(b'w').unwrap();
    let my = 20 + by;
    match mouth {
        Mouth::Smile => {
            p.put(14, my, w);
            p.put(17, my, w);
            p.rect(15, my + 1, 2, 1, w);
        }
        Mouth::Small => p.rect(15, my + 1, 2, 1, w),
        Mouth::Open => {
            p.rect(15, my, 2, 2, k);
            p.rect(15, my + 1, 2, 1, rgb(0xC0392B));
        }
        Mouth::Sad => {
            p.rect(15, my, 2, 1, w);
            p.put(14, my + 1, w);
            p.put(17, my + 1, w);
        }
        Mouth::Snore => {
            if tick(1.0).rem_euclid(2) == 0 {
                p.put(15, my + 1, w);
            } else {
                p.rect(15, my, 2, 2, w);
            }
        }
    }
    if v.mascot == 2 {
        // whiskers + nose
        let wh = alpha(pc(b'l').unwrap(), 0.85);
        for (wx, wy) in [(7, 20), (6, 20), (7, 22), (6, 22), (24, 20), (25, 20), (24, 22), (25, 22)] {
            p.put(wx, wy + by, wh);
        }
        p.rect(15, 19 + by, 2, 1, pink);
    }
    if celebrate {
        let blush = alpha(pc(b'i').unwrap(), 0.8);
        p.put(10, my, blush);
        p.put(21, my, blush);
    }

    // ---- props in front
    let float = |rate: f32| ((f * rate).sin() * 1.2).round() as i32;
    if sleeping {
        // drifting Zs
        let colors = [b'g', b'P', b'y'];
        for i in 0..3 {
            let ph = ((f * 0.45 + i as f32 / 3.0) % 1.0) as f32;
            let zx = 22 + (ph * 7.0) as i32;
            let zy = 13 - (ph * 13.0) as i32;
            let a = if ph < 0.15 { ph / 0.15 } else if ph > 0.8 { (1.0 - ph) / 0.2 } else { 1.0 };
            let c = alpha(pc(colors[i]).unwrap(), if anim { a } else { 1.0 - i as f32 * 0.3 });
            let zy = if anim { zy } else { 11 - i as i32 * 5 };
            let zx = if anim { zx } else { 22 + i as i32 * 3 };
            art_text(p.cv, ox + zx, oy + zy, "Z", c);
        }
        return;
    }
    match act {
        Activity::Thinking => {
            let y = 3 + float(2.5);
            p.blit(13, y, &BULB);
            if tick(3.0).rem_euclid(2) == 0 {
                let ray = pc(b'o').unwrap();
                for (x, yy) in [(11, 2), (21, 2), (10, 6), (22, 6), (16, 0)] {
                    p.put(x, y + yy - 1, ray);
                }
            }
            let dot = alpha(pc(b'w').unwrap(), 0.8);
            p.put(14, 13 + by, dot);
        }
        Activity::Reading => {
            // paper held on the left; the highlighted line moves down as it reads
            let paper = pc(b'l').unwrap();
            let edge = pc(b'L').unwrap();
            p.rect(0, 11 + by, 7, 11, paper);
            p.rect(6, 11 + by, 1, 11, edge);
            p.rect(0, 21 + by, 7, 1, edge);
            let cur = tick(3.0).rem_euclid(4);
            for r in 0..4 {
                let c = if r == cur { pc(b'b').unwrap() } else { edge };
                let len = 3 + (hash(r * 7) % 3) as i32;
                p.rect(1, 13 + r * 2 + by, len, 1, c);
            }
            p.rect(7, 18 + by, 2, 2, body); // holding arm in front
        }
        Activity::Editing => {
            p.blit(8, 10 + by, &HARD_HAT);
            let swing = tick(4.0).rem_euclid(2) * 2;
            p.blit(25, 8 + swing + by, &WRENCH);
            if swing == 2 && anim {
                let y = pc(b'y').unwrap();
                let o = pc(b'o').unwrap();
                let h = hash(tick(4.0));
                for i in 0..4 {
                    let sx = 27 + ((h >> (i * 3)) % 4) as i32;
                    let sy = 7 + ((h >> (i * 5 + 1)) % 4) as i32;
                    p.put(sx, sy + by, if i % 2 == 0 { y } else { o });
                }
            }
        }
        Activity::Running => {
            // terminal in front
            let frame = pc(b'S').unwrap();
            p.rect(0, 12 + by, 12, 10, frame);
            p.rect(1, 14 + by, 10, 7, pc(b'k').unwrap());
            p.rect(1, 13 + by, 10, 1, pc(b'g').unwrap());
            for (i, c) in [b'r', b'y', b'w'].iter().enumerate() {
                p.put(8 + i as i32, 13 + by, pc(*c).unwrap());
            }
            let scroll = tick(2.5);
            let green = pc(b'g').unwrap();
            for r in 0..3 {
                let n = scroll + r;
                let len = 2 + (hash(n) % 7) as i32;
                p.rect(2, 15 + r * 2 + by, len, 1, if hash(n) % 5 == 0 { pc(b'c').unwrap() } else { green });
            }
            if tick(2.0).rem_euclid(2) == 0 {
                p.rect(2, 20 + by, 2, 1, w);
            }
            p.rect(7, 18 + by, 2, 2, body);
        }
        Activity::Web => {
            let off = tick(3.0);
            let y0 = 2 + float(2.0);
            for (ry, row) in GLOBE_MASK.iter().enumerate() {
                for (rx, m) in row.bytes().enumerate() {
                    if m != b'x' {
                        continue;
                    }
                    let land = GLOBE_LAND[ry].as_bytes()[((rx as i32 + off).rem_euclid(18)) as usize] == b'g';
                    let mut c = pc(if land { b'g' } else { b'b' }).unwrap();
                    if rx >= 6 || ry >= 7 {
                        c = shade(c, 0.78);
                    }
                    if rx == 2 && ry == 2 {
                        c = pc(b'w').unwrap();
                    }
                    p.put(12 + rx as i32, y0 + ry as i32, c);
                }
            }
        }
        Activity::Search => {
            // magnifying glass sweeping back and forth over the crab's head
            let (cx, cy) = (16 + sweep, 6 + float(2.2));
            let ring = pc(b's').unwrap();
            let ring_d = pc(b'S').unwrap();
            let lens = alpha(pc(b'c').unwrap(), 0.45);
            for yy in -5..=5 {
                for xx in -5..=5 {
                    let d = ((xx * xx + yy * yy) as f32).sqrt();
                    if d <= 3.2 {
                        p.put(cx + xx, cy + yy, lens);
                    } else if d <= 4.4 {
                        p.put(cx + xx, cy + yy, if xx + yy > 1 { ring_d } else { ring });
                    }
                }
            }
            p.put(cx - 1, cy - 2, w);
            p.put(cx - 2, cy - 1, w);
            let handle = pc(b'n').unwrap();
            for i in 0..4 {
                p.rect(cx + 3 + i, cy + 3 + i, 2, 1, handle);
            }
        }
        Activity::Browser => {
            // browser window with a pointer clicking around the page
            p.rect(0, 11 + by, 13, 11, pc(b'S').unwrap());
            p.rect(1, 12 + by, 11, 9, pc(b'w').unwrap());
            p.rect(0, 11 + by, 13, 1, pc(b's').unwrap());
            for (i, c) in [b'r', b'y', b'g'].iter().enumerate() {
                p.put(1 + i as i32, 11 + by, pc(*c).unwrap());
            }
            p.rect(2, 13 + by, 9, 1, pc(b'L').unwrap());
            p.rect(2, 15 + by, 5, 2, pc(b'b').unwrap());
            p.rect(8, 15 + by, 3, 2, pc(b'g').unwrap());
            p.rect(2, 18 + by, 8, 1, pc(b'L').unwrap());
            p.rect(2, 20 + by, 6, 1, pc(b'L').unwrap());
            let spots = [(9, 15), (4, 18), (5, 15), (8, 20), (3, 13)];
            let k = tick(1.2).rem_euclid(spots.len() as i32) as usize;
            let (cx, cy) = spots[k];
            if (f * 1.2).fract() < 0.3 && anim {
                let ring = alpha(pc(b'b').unwrap(), 0.6);
                for (dx, dy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                    p.put(cx + dx, cy + dy + by, ring);
                }
            }
            p.cursor(cx, cy + by);
            p.rect(7, 18 + by, 2, 2, body);
        }
        Activity::Computer => {
            // monitor above the head + a mouse in the right claw
            let frame = pc(b'S').unwrap();
            p.rect(9, 1, 14, 10, frame);
            p.rect(10, 2, 12, 7, pc(b'B').unwrap());
            p.rect(11, 3, 6, 4, pc(b'w').unwrap());
            p.rect(11, 3, 6, 1, pc(b'b').unwrap());
            p.rect(18, 3, 3, 1, pc(b'y').unwrap());
            p.rect(18, 5, 3, 1, pc(b'g').unwrap());
            p.rect(15, 11, 2, 2, frame);
            p.rect(13, 13, 6, 1, frame);
            let path = [(13, 4), (19, 3), (16, 6), (20, 5)];
            let k = tick(1.0).rem_euclid(path.len() as i32) as usize;
            let (cx, cy) = path[k];
            p.cursor(cx, cy);
            let m = pc(b'l').unwrap();
            p.rect(24, 18 + by, 4, 4, m);
            p.rect(24, 21 + by, 4, 1, pc(b'L').unwrap());
            p.rect(26, 18 + by, 1, 2, pc(b'S').unwrap());
            if tick(2.0).rem_euclid(2) == 0 {
                p.rect(24, 18 + by, 2, 2, pc(b'b').unwrap());
            }
        }
        Activity::Sheet => {
            // spreadsheet filling up cell by cell
            let y0 = 1 + float(1.8);
            p.rect(8, y0, 16, 12, pc(b'G').unwrap());
            p.rect(9, y0 + 1, 14, 10, pc(b'w').unwrap());
            p.rect(9, y0 + 1, 14, 2, pc(b'g').unwrap());
            let grid = pc(b'L').unwrap();
            for gx in [13, 18] {
                p.rect(gx, y0 + 3, 1, 8, grid);
            }
            for gy in [5, 8] {
                p.rect(9, y0 + gy, 14, 1, grid);
            }
            let cells: [(i32, i32); 9] =
                [(10, 3), (14, 3), (19, 3), (10, 6), (14, 6), (19, 6), (10, 9), (14, 9), (19, 9)];
            let n = if anim { tick(2.5).rem_euclid(11) as usize } else { 6 };
            for (i, (cx, cy)) in cells.iter().enumerate() {
                if i < n {
                    let len = 2 + (hash(i as i32 * 13) % 2) as i32;
                    p.rect(*cx, y0 + cy, len, 1, if i % 3 == 2 { pc(b'G').unwrap() } else { pc(b'S').unwrap() });
                }
            }
            if let Some((cx, cy)) = cells.get(n) {
                let sel = pc(b'g').unwrap();
                p.rect(cx - 1, y0 + cy - 1, 5, 1, sel);
                p.rect(cx - 1, y0 + cy + 1, 5, 1, sel);
                p.put(cx - 1, y0 + cy, sel);
                p.put(cx + 3, y0 + cy, sel);
            }
        }
        Activity::Cad => {
            // spinning wireframe part
            let a = if anim { f * 1.3 } else { 0.6 };
            let tilt: f32 = 0.45;
            let (sa, ca) = a.sin_cos();
            let (st, ct) = tilt.sin_cos();
            let (cx, cy, r) = (16.0, 6.5 + float(1.5) as f32, 4.2);
            let mut pts = [(0i32, 0i32, 0f32); 8];
            for (i, pt) in pts.iter_mut().enumerate() {
                let x = if i & 1 == 0 { -r } else { r };
                let y = if i & 2 == 0 { -r * 0.8 } else { r * 0.8 };
                let z = if i & 4 == 0 { -r } else { r };
                let (x1, z1) = (x * ca - z * sa, x * sa + z * ca);
                let (y2, z2) = (y * ct - z1 * st, y * st + z1 * ct);
                *pt = ((cx + x1).round() as i32, (cy + y2).round() as i32, z2);
            }
            let edges = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];
            let back = alpha(pc(b'B').unwrap(), 0.9);
            let front = pc(b'c').unwrap();
            let mut sorted = edges;
            sorted.sort_by(|e1, e2| {
                let z = |e: &(usize, usize)| pts[e.0].2 + pts[e.1].2;
                z(e1).partial_cmp(&z(e2)).unwrap_or(std::cmp::Ordering::Equal)
            });
            for (i, (u, v_)) in sorted.iter().enumerate() {
                p.line(pts[*u].0, pts[*u].1, pts[*v_].0, pts[*v_].1, if i < 5 { back } else { front });
            }
            for pt in pts.iter().filter(|q| q.2 > 0.0) {
                p.put(pt.0, pt.1, pc(b'o').unwrap());
            }
        }
        Activity::Git => {
            // commit graph: a feature branch merging back into main
            let main = pc(b'b').unwrap();
            let br = pc(b'o').unwrap();
            p.rect(12, 1, 1, 12, main);
            p.line(12, 10, 18, 7, br);
            p.rect(18, 4, 1, 4, br);
            p.line(18, 4, 12, 2, br);
            let commits = [(12, 11, main), (18, 7, br), (18, 5, br), (12, 6, main), (12, 2, main)];
            let lit = tick(2.0).rem_euclid(commits.len() as i32 + 1) as usize;
            for (i, (cx, cy, c)) in commits.iter().enumerate() {
                p.rect(cx - 1, cy - 1, 3, 3, if i < lit { *c } else { alpha(*c, 0.35) });
                if i + 1 == lit {
                    p.put(*cx, *cy, w);
                }
            }
        }
        Activity::Build => {
            // two meshing gears
            let gear = |p: &mut Pen, cx: i32, cy: i32, r: f32, teeth: i32, rot: f32, c: u32| {
                let shadow = shade(c, 0.72);
                let reach = (r + 1.6).ceil() as i32;
                for yy in -reach..=reach {
                    for xx in -reach..=reach {
                        let d = ((xx * xx + yy * yy) as f32).sqrt();
                        let ang = (yy as f32).atan2(xx as f32) - rot;
                        let tooth = (ang * teeth as f32 / 2.0).sin() > 0.35;
                        let solid = (d <= r && d > 1.1) || (d <= r + 1.5 && d > r && tooth);
                        if solid {
                            p.put(cx + xx, cy + yy, if xx + yy > 0 { shadow } else { c });
                        }
                    }
                }
            };
            let a = if anim { f * 2.2 } else { 0.0 };
            gear(&mut p, 13, 6, 3.2, 8, a, pc(b's').unwrap());
            gear(&mut p, 20, 9, 2.2, 6, -a * 1.4 + 0.4, pc(b'o').unwrap());
            if tick(3.0).rem_euclid(3) == 0 && anim {
                p.put(17, 3, pc(b'y').unwrap());
                p.put(23, 6, pc(b'y').unwrap());
            }
        }
        Activity::Test => {
            // bubbling flask
            const FLASK: [&str; 9] =
                [".sssss.", "..s.s..", "..s.s..", "..s.s..", ".s...s.", "s.....s", "s.....s", "s.....s", ".sssss."];
            let (fx, fy) = (24, 10 + by);
            let level = if anim { tick(1.5).rem_euclid(2) } else { 0 };
            p.rect(fx + 1, fy + 5 + level, 5, 3 - level, pc(b'g').unwrap());
            p.rect(fx + 2, fy + 4 + level, 3, 1, pc(b'g').unwrap());
            p.blit(fx, fy, &FLASK);
            let bub = pc(b'm').unwrap();
            for i in 0..3 {
                let ph = (f * 0.9 + i as f32 / 3.0) % 1.0;
                let yy = fy + 6 - (ph * 11.0) as i32;
                let xx = fx + 3 + ((ph * 9.0 + i as f32).sin() * 1.2).round() as i32;
                p.put(xx, yy, bub);
            }
            p.rect(23, 18 + by, 2, 2, body);
        }
        Activity::Data => {
            // live bar chart
            let axis = pc(b'S').unwrap();
            p.rect(9, 1, 1, 11, axis);
            p.rect(9, 11, 14, 1, axis);
            for (i, c) in [b'b', b'g', b'o', b'p'].iter().enumerate() {
                let wave = if anim { (f * 1.7 + i as f32 * 1.3).sin() * 0.5 + 0.5 } else { 0.3 + i as f32 * 0.2 };
                let h = 2 + (wave * 7.0).round() as i32;
                let bx = 11 + i as i32 * 3;
                p.rect(bx, 11 - h, 2, h, pc(*c).unwrap());
                p.rect(bx, 11 - h, 2, 1, shade(pc(*c).unwrap(), 1.25));
            }
        }
        Activity::Docs => {
            // page being written with a quill
            let paper = pc(b'l').unwrap();
            let edge = pc(b'L').unwrap();
            p.rect(0, 10 + by, 8, 12, paper);
            p.rect(7, 10 + by, 1, 12, edge);
            p.rect(0, 21 + by, 8, 1, edge);
            let ink = pc(b'S').unwrap();
            let total = 5 * 6;
            let prog = if anim { tick(6.0).rem_euclid(total + 6).min(total) } else { 17 };
            let (line_i, col) = (prog / 6, prog % 6);
            for r in 0..5 {
                let len = if r < line_i { 6 } else if r == line_i { col } else { 0 };
                p.rect(1, 12 + r * 2 + by, len, 1, ink);
            }
            let (qx, qy) = (1 + col.min(5), 12 + line_i.min(4) * 2 + by);
            p.put(qx, qy, pc(b'k').unwrap());
            p.line(qx + 1, qy - 1, qx + 4, qy - 4, pc(b'w').unwrap());
            p.line(qx + 2, qy - 1, qx + 5, qy - 4, pc(b'P').unwrap());
            p.put(qx + 5, qy - 5, pc(b'w').unwrap());
            p.rect(7, 18 + by, 2, 2, body);
        }
        Activity::Design => {
            // rainbow brush stroke
            let rainbow = [b'r', b'o', b'y', b'g', b'b', b'p'];
            let head = if anim { 7 + ((f * 9.0) as i32).rem_euclid(22) } else { 22 };
            let yat = |x: i32| 6 + ((x as f32 * 0.55).sin() * 2.5).round() as i32;
            for x in 7..=head.min(25) {
                let c = pc(rainbow[((x - 7) / 3) as usize % rainbow.len()]).unwrap();
                p.rect(x, yat(x), 1, 2, c);
            }
            let (bx, byy) = (head.min(25), yat(head.min(25)));
            p.put(bx + 1, byy - 1, pc(b's').unwrap());
            p.put(bx + 2, byy - 2, pc(b's').unwrap());
            p.line(bx + 3, byy - 3, bx + 5, byy - 5, pc(b'n').unwrap());
            // palette
            p.rect(24, 16 + by, 7, 5, pc(b'L').unwrap());
            p.rect(25, 15 + by, 5, 1, pc(b'L').unwrap());
            for (i, c) in [b'r', b'y', b'b', b'g'].iter().enumerate() {
                p.put(25 + (i as i32 % 2) * 3, 16 + (i as i32 / 2) * 2 + by, pc(*c).unwrap());
            }
            p.put(29, 19 + by, pc(b'k').unwrap());
        }
        Activity::Planning => {
            let board = pc(b'n').unwrap();
            p.rect(24, 10 + by, 8, 11, board);
            p.rect(25, 12 + by, 6, 8, pc(b'l').unwrap());
            p.rect(26, 9 + by, 4, 2, pc(b's').unwrap());
            let (d, t_) = v.tasks;
            let checked = if t_ > 0 { ((d * 3 + t_ - 1) / t_.max(1)) as i32 } else { tick(1.5).rem_euclid(4) };
            for r in 0..3 {
                let yy = 13 + r * 2 + by;
                if r < checked {
                    p.put(26, yy, pc(b'g').unwrap());
                } else {
                    p.put(26, yy, pc(b'L').unwrap());
                }
                p.rect(28, yy, 2, 1, pc(b'L').unwrap());
            }
            p.rect(23, 18 + by, 2, 2, body);
        }
        Activity::Delegating => {
            let band = pc(b'p').unwrap();
            p.rect(11, 11 + by, 10, 1, band);
            p.rect(9, 12 + by, 2, 1, band);
            p.rect(21, 12 + by, 2, 1, band);
            p.rect(8, 13 + by, 1, 2, band);
            p.rect(23, 13 + by, 1, 2, band);
            let cup = pc(b'b').unwrap();
            p.rect(6, 15 + by, 3, 4, cup);
            p.rect(23, 15 + by, 3, 4, cup);
            p.put(6, 15 + by, pc(b'B').unwrap());
            p.put(25, 15 + by, pc(b'B').unwrap());
        }
        Activity::Tooling => {
            let ph = tick(4.0).rem_euclid(2);
            if ph == 0 || !anim {
                p.blit(10, 4 + by, &BOLT);
            }
            if ph == 1 || !anim {
                p.blit(18, 2 + by, &BOLT);
            }
        }
        Activity::Asking | Activity::Permission => {
            let bob = tick(3.0).rem_euclid(2);
            let bubble: &[&str] = if act == Activity::Asking { &BUBBLE_Q } else { &BUBBLE_EX };
            p.blit(16, 0 + bob, bubble);
        }
        Activity::Compacting => {
            p.blit_ex(12, 2, &SPIRAL, tick(6.0), false);
        }
        Activity::Done => {
            let jump = tick(5.0).rem_euclid(2);
            p.blit(12, 2 - jump, &CHECK);
            // confetti
            let palette = [b'y', b'g', b'b', b'p', b'r', b'i', b'c'];
            for i in 0..10 {
                let h = hash(i * 31);
                let x = (h % 32) as i32;
                let speed = 6.0 + (h >> 8) as f32 % 6.0;
                let y = ((f * speed + (h >> 12) as f32 % 30.0) % 30.0) as i32 - 4;
                p.put(x, y, pc(palette[i as usize % palette.len()]).unwrap());
            }
        }
        Activity::Limit => {
            p.blit(11, 4, &BATTERY);
            if tick(2.0).rem_euclid(2) == 0 || !anim {
                p.rect(12, 5, 2, 4, pc(b'r').unwrap());
            }
            art_text(p.cv, ox + 25, oy + 4, "!", pc(b'r').unwrap());
        }
        Activity::Error => {
            let flip = tick(5.0).rem_euclid(2) == 1;
            p.blit_ex(12, 7 + by, &FIRE, 0, flip);
        }
        Activity::Idle => {}
    }
}

// ---------------------------------------------------------------- scene

pub const CELL_W: i32 = 40;
const CRAB_X: i32 = (CELL_W - CRAB_W) / 2;

pub struct CellMetrics {
    pub h: i32,
    crab_y: i32,
    status_y: i32,
    task_y: i32,
    bar_y: i32,
    timer_y: i32,
}

/// Screen pixels per font pixel for UI text.
pub fn text_pixel(cfg: &Config) -> i32 {
    ((cfg.scale * cfg.text_size as f32 / 100.0).round() as i32).max(1)
}

pub fn metrics(cfg: &Config) -> CellMetrics {
    let th = text_rows(cfg.scale, text_pixel(cfg));
    let crab_y = if cfg.show_labels { 2 + th } else { 2 };
    let mut y = crab_y + CRAB_H + 1;
    let status_y = y;
    if cfg.show_labels {
        y += th + 1;
    }
    let task_y = y;
    if cfg.show_task {
        y += th + 1;
    }
    let bar_y = y + 1;
    let timer_y = bar_y + 4;
    let h = if cfg.show_timer { timer_y + th + 2 } else { y + 1 };
    CellMetrics { h, crab_y, status_y, task_y, bar_y, timer_y }
}

fn fmt_elapsed(d: std::time::Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}H{:02}", s / 3600, (s / 60) % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn truncate(s: &str, n: usize) -> String {
    let clean: String = s.chars().filter(|c| c.is_ascii()).collect();
    let clean = if clean.trim().is_empty() { "claude".to_string() } else { clean };
    clean.chars().take(n).collect()
}

/// Upper-case ASCII the 3x5 font can draw; other characters are dropped.
fn printable(s: &str, max: usize) -> String {
    let t: String = s.chars().filter(|c| c.is_ascii() && !c.is_ascii_control()).take(max).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase()
}

fn usage_color(used: f32) -> u32 {
    rgb(if used < 50.0 {
        0x6BE07B
    } else if used < 80.0 {
        0xF6D743
    } else if used < 95.0 {
        0xFFA040
    } else {
        0xFF5A4E
    })
}

/// Hourglass (9x13 logical) whose sand runs out as `used` goes 0 -> 100.
fn hourglass(cv: &mut Canvas, x: i32, y: i32, used: f32, t: f32, anim: bool) {
    let mut p = Pen { cv, ox: x, oy: y };
    let wood = pc(b'n').unwrap();
    let glass = alpha(pc(b'c').unwrap(), 0.55);
    let sand = usage_color(used);
    let hw = [3, 3, 3, 2, 1, 0, 1, 2, 3, 3, 3]; // half-width of rows 1..=11
    p.rect(0, 0, 9, 1, wood);
    p.rect(0, 12, 9, 1, wood);
    // interior cells of each bulb, ordered the way sand settles
    let mut top = Vec::new(); // fills from the neck upwards
    for r in (1..=5).rev() {
        for dx in -hw[r - 1]..=hw[r - 1] {
            top.push((4 + dx, r as i32));
        }
    }
    let mut bottom = Vec::new(); // piles up from the base
    for r in (7..=11).rev() {
        for dx in -hw[r - 1]..=hw[r - 1] {
            bottom.push((4 + dx, r as i32));
        }
    }
    for (r, h) in hw.iter().enumerate() {
        let yy = r as i32 + 1;
        p.put(4 - h - 1, yy, glass);
        p.put(4 + h + 1, yy, glass);
        for dx in -h..=*h {
            p.put(4 + dx, yy, alpha(pc(b'w').unwrap(), 0.12));
        }
    }
    let f = (used / 100.0).clamp(0.0, 1.0);
    let n_top = ((1.0 - f) * top.len() as f32).round() as usize;
    let n_bot = (f * bottom.len() as f32).round() as usize;
    for &(cx, cy) in top.iter().take(n_top) {
        p.put(cx, cy, sand);
    }
    for &(cx, cy) in bottom.iter().take(n_bot) {
        p.put(cx, cy, shade(sand, 0.85));
    }
    if anim && n_top > 0 && f < 1.0 {
        // a trickle of grains through the neck
        let k = ((t * 6.0) as i32).rem_euclid(3);
        p.put(4, 6, sand);
        let fall_to = 11 - (n_bot as i32 / 5).min(4);
        let mut yy = 7 + k;
        while yy < fall_to {
            p.put(4, yy, sand);
            yy += 3;
        }
    }
}

/// The usage card: 5-hour window always, weekly window when past the threshold.
#[allow(clippy::too_many_arguments)]
fn usage_card(
    cv: &mut Canvas,
    x: i32,
    y: i32,
    h: i32,
    five: Option<Window>,
    week: Option<Window>,
    t: f32,
    anim: bool,
    outline: u32,
) {
    let th = text_rows(cv.s, cv.ts);
    let section = th + 1 + 4 + th; // "5H 23%", bar, "IN 2H10M"
    let need = section + if five.is_some() && week.is_some() { 3 + section } else { 0 };
    let mid = CELL_W / 2;
    let mut yy = y + 2;
    let glass = h - 4 - need >= 14;
    if glass {
        let used = five.or(week).map(|w| w.used).unwrap_or(0.0);
        hourglass(cv, x + mid - 4, yy, used, t, anim);
        yy += 15;
    }
    let row = |cv: &mut Canvas, yy: &mut i32, label: &str, w: Window| {
        let c = usage_color(w.used);
        let s = format!("{label} {:.0}%", w.used);
        ui_text(cv, x + mid, *yy, Align::Center, &s, c, outline);
        *yy += th + 1;
        let (bx, bw) = (x + 3, CELL_W - 6);
        cv.rect(bx - 1, *yy - 1, bw + 2, 4, rgb(0x0B0D10));
        cv.rect(bx, *yy, bw, 2, rgb(0x2C3138));
        let fw = ((bw as f32) * (w.used / 100.0).clamp(0.0, 1.0)).round() as i32;
        cv.rect(bx, *yy, fw, 2, c);
        cv.rect(bx, *yy, fw, 1, shade(c, 1.2));
        *yy += 4;
        if w.resets_at != 0 {
            let s = format!("IN {}", crate::hook::until(w.resets_at)).to_uppercase();
            ui_text(cv, x + mid, *yy, Align::Center, &s, rgb(0x9AA3AE), outline);
        }
        *yy += th + 3;
    };
    if let Some(w) = five {
        row(cv, &mut yy, "5H", w);
    }
    if let Some(w) = week {
        row(cv, &mut yy, "WEEK", w);
    }
}

/// Draw the whole overlay at screen resolution.
pub fn scene(cfg: &Config, views: &[CrabView], usage: &Usage, t: f32, empty: bool, hover: Option<usize>) -> Canvas {
    let m = metrics(cfg);
    let max = cfg.max_crabs as usize;
    let overflow = views.len().saturating_sub(max);
    let shown = &views[..views.len().min(max)];
    let n = shown.len() + (overflow > 0) as usize;
    let n = n.max(1);

    let now_u = crate::state::now_unix();
    let five = usage.five.and_then(|w| w.live(now_u));
    let week = usage.week.and_then(|w| w.live(now_u)).filter(|w| w.used >= cfg.weekly_over as f32);
    let show_usage = cfg.show_usage && (five.is_some() || week.is_some()) && !shown.is_empty();

    // positions (logical)
    let mut pos = Vec::with_capacity(n);
    let (mut x, mut y) = (1, 1);
    let usage_pos = (x, y);
    for (i, v) in shown.iter().enumerate() {
        if i > 0 || show_usage {
            let gap = if v.first_of_group { 5 } else { 2 };
            match cfg.layout {
                Layout::Horizontal => x += CELL_W + gap,
                Layout::Vertical => y += m.h + gap,
            }
        }
        pos.push((x, y));
    }
    if overflow > 0 || shown.is_empty() {
        if !pos.is_empty() {
            match cfg.layout {
                Layout::Horizontal => x += CELL_W + 2,
                Layout::Vertical => y += m.h + 2,
            }
        }
        pos.push((x, y));
    }
    let w = x + CELL_W + 1;
    let h = y + m.h + 1;

    // Hover panel: placed on the screen-inner side of the cards (above them in a bottom
    // corner, below in a top corner) and aligned to the anchored edge, so the cards
    // themselves never move when it opens.
    let panel = hover.and_then(|i| shown.get(i)).map(|v| panel_lines(cfg, v, w));
    let (pw, ph) = panel.as_ref().map(|p| (p.w, p.h)).unwrap_or((0, 0));
    let total_w = w.max(pw + 2);
    let right = cfg.corner.is_right();
    let ox = if right { total_w - w } else { 0 };
    let below = !cfg.corner.is_bottom();
    let oy = if panel.is_some() && !below { ph + 2 } else { 0 };
    let total_h = h + if panel.is_some() { ph + 2 } else { 0 };
    for p in pos.iter_mut() {
        p.0 += ox;
        p.1 += oy;
    }
    let usage_pos = (usage_pos.0 + ox, usage_pos.1 + oy);
    let panel_at = (if right { total_w - pw - 1 } else { 1 }, if below { h + 1 } else { 1 });

    let mut cv = Canvas::scaled(total_w, total_h, cfg.scale, text_pixel(cfg));
    for (i, &(x, y)) in pos.iter().enumerate().take(shown.len()) {
        let (x0, y0) = (cv.edge(x), cv.edge(y));
        cv.hits.push((x0, y0, cv.edge(x + CELL_W) - x0, cv.edge(y + m.h) - y0, i));
    }
    if let (Some(i), true) = (hover, panel.is_some()) {
        let (x0, y0) = (cv.edge(panel_at.0), cv.edge(panel_at.1));
        cv.hits.push((x0, y0, cv.edge(panel_at.0 + pw) - x0, cv.edge(panel_at.1 + ph) - y0, i));
    }
    let anim = cfg.animations;
    let ta = if anim { t } else { 0.0 };
    let bg = alpha(rgb(0x14171C), cfg.background as f32 / 100.0);
    let outline = alpha(rgb(0x0B0D10), if cfg.background < 70 { 0.85 } else { 0.0 });
    let fit = text_fit(&cv, CELL_W - 3);
    let mid = CELL_W / 2;

    let card = |cv: &mut Canvas, x: i32, y: i32, flash: Option<(u32, f32)>| {
        cv.rect(x + 1, y, CELL_W - 2, m.h, bg);
        cv.rect(x, y + 1, 1, m.h - 2, bg);
        cv.rect(x + CELL_W - 1, y + 1, 1, m.h - 2, bg);
        if let Some((c, a)) = flash {
            let c = alpha(c, a);
            cv.rect(x + 1, y, CELL_W - 2, 1, c);
            cv.rect(x + 1, y + m.h - 1, CELL_W - 2, 1, c);
            cv.rect(x, y + 1, 1, m.h - 2, c);
            cv.rect(x + CELL_W - 1, y + 1, 1, m.h - 2, c);
            cv.rect(x + 1, y + 1, CELL_W - 2, m.h - 2, alpha(c, 0.18 * a));
        }
    };

    if shown.is_empty() {
        let (x, y) = pos[0];
        if empty {
            card(&mut cv, x, y, None);
            let v = CrabView {
                label: "claude".into(),
                activity: Activity::Idle,
                phase: 99.0,
                elapsed: None,
                tasks: (0, 0),
                color: 0,
                sub: false,
                first_of_group: true,
                task: String::new(),
                detail: String::new(), mascot: 0, goal: String::new(), steps: Vec::new(),
            };
            draw_crab(&mut cv, x + CRAB_X, y + m.crab_y, &v, t, anim, true);
            if cfg.show_labels {
                ui_text(&mut cv, x + mid, y + 2, Align::Center, "CLAUDE", rgb(0xC8CDD4), outline);
                ui_text(&mut cv, x + mid, y + m.status_y, Align::Center, "ZZZ", rgb(0x9AA3AE), outline);
            }
        }
        return cv;
    }

    if show_usage {
        let (ux, uy) = usage_pos;
        let worst = five.iter().chain(week.iter()).map(|w| w.used).fold(0.0f32, f32::max);
        let flash = if worst >= 95.0 {
            Some((rgb(0xFF5A4E), if anim { 0.55 + 0.45 * (ta * 6.0).sin() } else { 1.0 }))
        } else {
            None
        };
        card(&mut cv, ux, uy, flash);
        usage_card(&mut cv, ux, uy, m.h, five, week, t, anim, outline);
    }

    for (v, &(x, y)) in shown.iter().zip(pos.iter()) {
        let pulse = 0.55 + 0.45 * (ta * 6.0).sin();
        let flash = if v.activity.needs_you() {
            Some((activity_color(v.activity), if anim { pulse } else { 1.0 }))
        } else if v.activity == Activity::Done && v.phase < 5.0 {
            Some((activity_color(Activity::Done), if anim { pulse * (1.0 - v.phase / 5.0) } else { 0.8 }))
        } else {
            None
        };
        card(&mut cv, x, y, flash);
        draw_crab(&mut cv, x + CRAB_X, y + m.crab_y, v, t, anim, false);

        if cfg.show_labels {
            let name = truncate(&v.label, fit).to_uppercase();
            let nc = if v.sub { shade(body_color(v.color), 1.25) } else { rgb(0xF2EDE6) };
            ui_text(&mut cv, x + mid, y + 2, Align::Center, &name, nc, outline);
            let word = if v.activity == Activity::Done && v.phase >= 6.0 { "DONE" } else { v.activity.word() };
            let wc = activity_color(v.activity);
            let detail = if cfg.show_detail { printable(&v.detail, 80) } else { String::new() };
            let dc = rgb(0xAEB6C0);
            let both = text_px(&cv, word) + 4 * cv.ts + text_px(&cv, &detail);
            if detail.is_empty() || both <= cv.edge(x + CELL_W - 2) - cv.edge(x + 2) {
                ticker(&mut cv, x + 2, CELL_W - 4, y + m.status_y, &[(word, wc), (&detail, dc)], ta, anim, outline);
            } else {
                // status word stays put, the detail scrolls beside it
                ui_text(&mut cv, x + 2, y + m.status_y, Align::Left, word, wc, outline);
                let wx = ((cv.edge(x + 2) + text_px(&cv, word) + 3 * cv.ts) as f32 / cv.s).ceil() as i32;
                ticker(&mut cv, wx, x + CELL_W - 2 - wx, y + m.status_y, &[(&detail, dc)], ta, anim, outline);
            }
        }
        if cfg.show_task {
            let task = printable(&v.task, 120);
            ticker(&mut cv, x + 2, CELL_W - 4, y + m.task_y, &[(&task, rgb(0xF2E3C9))], ta + v.color as f32, anim, outline);
        }
        if cfg.show_timer {
            // progress bar
            let bx = x + 3;
            let bw = CELL_W - 6;
            let by = y + m.bar_y;
            cv.rect(bx - 1, by - 1, bw + 2, 4, rgb(0x0B0D10));
            cv.rect(bx, by, bw, 2, rgb(0x2C3138));
            let (d, tot) = v.tasks;
            let fill_c = if v.activity == Activity::Done { activity_color(Activity::Done) } else { mascot_color(v) };
            if tot > 0 {
                let fw = (bw as u32 * d.min(tot) / tot) as i32;
                cv.rect(bx, by, fw, 2, fill_c);
                cv.rect(bx, by, fw, 1, shade(fill_c, 1.2));
                // tick marks between steps
                if tot <= 12 {
                    for i in 1..tot {
                        let tx = bx + (bw as u32 * i / tot) as i32;
                        cv.rect(tx, by, 1, 2, alpha(rgb(0x0B0D10), 0.6));
                    }
                }
            } else if v.activity.is_working() {
                let seg = 8;
                let off = if anim { ((ta * 18.0) as i32).rem_euclid(bw + seg) - seg } else { 0 };
                for i in 0..seg {
                    let xx = off + i;
                    if xx >= 0 && xx < bw {
                        cv.rect(bx + xx, by, 1, 2, alpha(fill_c, 0.35 + 0.65 * i as f32 / seg as f32));
                    }
                }
            } else if v.activity == Activity::Done {
                cv.rect(bx, by, bw, 2, alpha(fill_c, 0.7));
            }
            // timer + steps
            if let Some(e) = v.elapsed {
                ui_text(&mut cv, x + 2, y + m.timer_y, Align::Left, &fmt_elapsed(e), rgb(0xC8CDD4), outline);
            }
            if tot > 0 {
                let s = format!("{}/{}", d, tot);
                ui_text(&mut cv, x + CELL_W - 2, y + m.timer_y, Align::Right, &s, rgb(0x9AA3AE), outline);
            }
        }
    }
    if overflow > 0 {
        let (x, y) = *pos.last().unwrap();
        card(&mut cv, x, y, None);
        let s = format!("+{}", overflow);
        ui_text(&mut cv, x + mid, y + m.h / 2 - 2, Align::Center, &s, rgb(0xF2EDE6), outline);
    }
    if let (Some(p), Some(v)) = (panel, hover.and_then(|i| shown.get(i))) {
        draw_panel(&mut cv, panel_at.0, panel_at.1, &p, v, cfg);
    }
    cv
}

// ---------------------------------------------------------------- hover panel

struct PanelLine {
    icon: Option<(char, u32)>,
    text: String,
    color: u32,
    gap_before: bool,
}

struct Panel {
    w: i32,
    h: i32,
    line_h: i32,
    lines: Vec<PanelLine>,
}

/// Word-wrap to `n` characters per line.
fn wrap(s: &str, n: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        let word: String = word.chars().take(n).collect();
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > n {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(&word);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Lay out the hover panel for one creature: name, goal, then every step.
fn panel_lines(cfg: &Config, v: &CrabView, cards_w: i32) -> Panel {
    let ts = text_pixel(cfg);
    let s = cfg.scale;
    let th = text_rows(s, ts);
    let line_h = th + 1;
    let w = cards_w.max(124) - 2;
    let icon_w = ((6 * ts) as f32 / s).ceil() as i32;
    let chars = |logical: i32| ((((logical as f32) * s) as i32 + ts) / (4 * ts)).max(4) as usize;
    let full = chars(w - 6);
    let indented = chars(w - 6 - icon_w);
    let dim = rgb(0x9AA3AE);
    let mut lines = Vec::new();

    let title = format!("{}  \u{00B7}  {}", printable(&v.label, 40), v.activity.word());
    lines.push(PanelLine { icon: None, text: title, color: mascot_color(v), gap_before: false });
    if !v.goal.trim().is_empty() {
        for (k, l) in wrap(&printable(&v.goal, 300), full).into_iter().take(3).enumerate() {
            lines.push(PanelLine { icon: None, text: l, color: rgb(0xF2E3C9), gap_before: k == 0 });
        }
    }
    if v.steps.is_empty() {
        lines.push(PanelLine { icon: None, text: "NO TASK LIST YET".into(), color: dim, gap_before: true });
    } else {
        let (done, total) = (v.steps.iter().filter(|s| s.0 == 2).count(), v.steps.len());
        lines.push(PanelLine { icon: None, text: format!("STEPS  {done}/{total}"), color: dim, gap_before: true });
        let max_steps = 14;
        for (status, text) in v.steps.iter().take(max_steps) {
            let (icon, color) = match status {
                2 => (('\u{2713}', rgb(0x6BE07B)), rgb(0x8C949E)),
                1 => (('\u{25B6}', rgb(0xF6A24A)), rgb(0xF2EDE6)),
                _ => (('\u{25CB}', rgb(0x6B737D)), rgb(0xC8CDD4)),
            };
            let text = if text.trim().is_empty() { "(unnamed step)".to_string() } else { printable(text, 200) };
            for (k, l) in wrap(&text, indented).into_iter().take(2).enumerate() {
                lines.push(PanelLine { icon: if k == 0 { Some(icon) } else { None }, text: l, color, gap_before: false });
            }
        }
        if total > max_steps {
            lines.push(PanelLine { icon: None, text: format!("+{} MORE", total - max_steps), color: dim, gap_before: false });
        }
    }
    if !v.detail.trim().is_empty() {
        let d = format!("NOW: {}", printable(&v.detail, 120));
        for (k, l) in wrap(&d, full).into_iter().take(2).enumerate() {
            lines.push(PanelLine { icon: None, text: l, color: activity_color(v.activity), gap_before: k == 0 });
        }
    }
    let gaps = lines.iter().filter(|l| l.gap_before).count() as i32;
    let h = 3 + lines.len() as i32 * line_h + gaps * 2 + 2;
    Panel { w, h, line_h, lines }
}

fn draw_panel(cv: &mut Canvas, x: i32, y: i32, p: &Panel, v: &CrabView, cfg: &Config) {
    let bg = alpha(rgb(0x14171C), (cfg.background as f32 / 100.0).max(0.9));
    let border = alpha(mascot_color(v), 0.9);
    cv.rect(x + 1, y, p.w - 2, p.h, bg);
    cv.rect(x, y + 1, 1, p.h - 2, bg);
    cv.rect(x + p.w - 1, y + 1, 1, p.h - 2, bg);
    cv.rect(x + 1, y, p.w - 2, 1, border);
    cv.rect(x + 1, y + p.h - 1, p.w - 2, 1, border);
    cv.rect(x, y + 1, 1, p.h - 2, border);
    cv.rect(x + p.w - 1, y + 1, 1, p.h - 2, border);
    let icon_w = ((6 * cv.ts) as f32 / cv.s).ceil() as i32;
    let none = 0;
    let mut yy = y + 3;
    let mut in_steps = false;
    for l in &p.lines {
        if l.gap_before {
            yy += 2;
        }
        if l.text.starts_with("STEPS") {
            in_steps = true;
        }
        let tx = x + 3 + if in_steps && !l.text.starts_with("STEPS") && !l.text.starts_with("NOW:") { icon_w } else { 0 };
        if l.text.starts_with("NOW:") {
            in_steps = false;
        }
        if let Some((ic, c)) = l.icon {
            ui_text(cv, x + 3, yy, Align::Left, &ic.to_string(), c, none);
        }
        ui_text(cv, tx, yy, Align::Left, &l.text, l.color, none);
        yy += p.line_h;
    }
}

/// The application icon: a dark rounded tile with the pixel crab and a small
/// three-colour status bar (crab / octopus / cat). Sizes under 32 px use the plain
/// crab, which stays readable when that small.
pub fn app_icon(size: i32) -> Canvas {
    if size < 32 {
        return icon(size);
    }
    let mut out = Canvas::new(size, size);
    // rounded tile with a soft vertical gradient; edges antialiased by 4x4 supersampling
    let r = size as f32 * 0.19;
    let n = size as f32;
    for y in 0..size {
        for x in 0..size {
            let mut cover = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                    let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                    let cx = px.clamp(r, n - r);
                    let cy = py.clamp(r, n - r);
                    if (px - cx).powi(2) + (py - cy).powi(2) <= r * r {
                        cover += 1;
                    }
                }
            }
            if cover == 0 {
                continue;
            }
            let t = y as f32 / n;
            let lerp = |a: f32, b: f32| (a + (b - a) * t) as u32;
            let c = (lerp(0x33 as f32, 0x17 as f32) << 16) | (lerp(0x37 as f32, 0x19 as f32) << 8) | lerp(0x41 as f32, 0x1E as f32);
            let a = (cover * 255 / 16) as u32;
            out.px[(y * size + x) as usize] = (a << 24) | c;
        }
    }
    // thin highlight along the top edge
    let rim = alpha(rgb(0xFFFFFF), 0.10);
    for x in (r as i32)..(size - r as i32) {
        out.raw(x, (size as f32 * 0.02).max(1.0) as i32, rim);
    }

    // pixel crab, integer-scaled and centred a little above the middle
    let mut sprite = Canvas::new(CRAB_W, CRAB_H);
    let v = CrabView {
        label: String::new(),
        activity: Activity::Idle,
        phase: 0.0,
        elapsed: None,
        tasks: (0, 0),
        color: 0,
        sub: false,
        first_of_group: true,
        task: String::new(),
        detail: String::new(), mascot: 0, goal: String::new(), steps: Vec::new(),
    };
    draw_crab(&mut sprite, 0, 0, &v, 0.0, false, false);
    let (bx, by, bw, bh) = (6, 14, 20, 11); // crab bounding box in the sprite
    let k = ((size as f32 * 0.70) / bw as f32).floor().max(1.0) as i32;
    let ox = (size - bw * k) / 2;
    let oy = (size as f32 * 0.40) as i32 - bh * k / 2;
    for sy in 0..bh {
        for sx in 0..bw {
            let p = sprite.px[((by + sy) * sprite.w + bx + sx) as usize];
            if p >> 24 != 0 {
                out.raw_rect(ox + sx * k, oy + sy * k, k, k, p);
            }
        }
    }
    // status bar: crab orange, octopus green, cat periwinkle
    let bar_y = oy + bh * k + (size as f32 * 0.09) as i32;
    let bar_h = ((size as f32 * 0.06) as i32).max(2);
    let seg = (bw * k) / 3;
    let gap = (size / 64).max(1);
    for (i, c) in [0xD97757u32, 0x34B98F, 0x7D8CF2].iter().enumerate() {
        out.raw_rect(ox + i as i32 * seg + gap, bar_y, seg - 2 * gap, bar_h, rgb(*c));
    }
    out
}

/// Crab head for the tray icon (32x32, straight alpha).
pub fn icon(size: i32) -> Canvas {
    let mut big = Canvas::new(CRAB_W, CRAB_W);
    let v = CrabView {
        label: String::new(),
        activity: Activity::Idle,
        phase: 0.0,
        elapsed: None,
        tasks: (0, 0),
        color: 0,
        sub: false,
        first_of_group: true,
        task: String::new(),
        detail: String::new(), mascot: 0, goal: String::new(), steps: Vec::new(),
    };
    draw_crab(&mut big, 0, -2, &v, 0.0, false, false);
    // crop to the body area (x 6..26, y 10..26) and scale to `size`
    let (cx, cy, cw) = (5, 8, 22);
    let mut out = Canvas::new(size, size);
    for y in 0..size {
        for x in 0..size {
            let sx = cx + x * cw / size;
            let sy = cy + y * cw / size;
            if sx < big.w && sy < big.h {
                out.px[(y * size + x) as usize] = big.px[(sy * big.w + sx) as usize];
            }
        }
    }
    out
}
