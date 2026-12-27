//! Icons that move when their button is touched, part by part: the brush sweeps, the bin opens, a check
//! draws itself. They are lines, drawn on the processor when first needed and kept in one small sheet;
//! once an icon has come to rest nothing is drawn any more.
use super::icons::*;
use egui::{Color32, Context, Id, Painter, Pos2, Rect, Response, TextureHandle, TextureOptions, pos2, vec2};
use glam::{Vec2, vec2 as v2};
use std::{cell::RefCell, collections::HashMap, f32::consts::{PI, TAU}, sync::OnceLock};
use tiny_skia as sk;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Icon(pub u16);

struct Run { p: Vec<Vec2>, closed: bool, len: f32 }
type Part = Vec<Run>;

fn lines() -> &'static Vec<Vec<Part>> {
    static L: OnceLock<Vec<Vec<Part>>> = OnceLock::new();
    L.get_or_init(|| LINES.iter().map(|i| i.iter().map(|d| parse(d)).collect()).collect())
}
fn parse(d: &str) -> Part {
    let mut out: Part = vec![];
    let mut at = 0;
    let b = d.as_bytes();
    while at < b.len() {
        let op = b[at];
        let end = b[at + 1..].iter().position(|c| c.is_ascii_uppercase()).map_or(b.len(), |n| at + 1 + n);
        let v: Vec<f32> = d[at + 1..end].split_ascii_whitespace().filter_map(|n| n.parse().ok()).collect();
        let q = |i: usize| v2(v[i * 2], v[i * 2 + 1]);
        match op {
            b'M' => out.push(Run { p: vec![q(0)], closed: false, len: 0.0 }),
            b'L' => out.last_mut().unwrap().p.push(q(0)),
            b'C' => { let r = &mut out.last_mut().unwrap().p; let a = *r.last().unwrap(); let (c, d, e) = (q(0), q(1), q(2)); let n = ((a.distance(c) + c.distance(d) + d.distance(e)) * 1.4).ceil().clamp(2.0, 24.0) as i32; for i in 1..=n { let t = i as f32 / n as f32; let s = 1.0 - t; r.push(a * s * s * s + c * 3.0 * s * s * t + d * 3.0 * s * t * t + e * t * t * t); } }
            _ => out.last_mut().unwrap().closed = true,
        }
        at = end;
    }
    for r in &mut out { r.len = r.p.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>() + if r.closed { r.p[0].distance(*r.p.last().unwrap()) } else { 0.0 }; }
    out
}

/// How a part can move, on the icon's board of 24 by 24.
#[derive(Clone, Copy)]
enum How {
    /// Swings about a point and comes to rest: degrees, x, y.
    Swing(f32, f32, f32),
    /// Tips over and back: degrees, x, y.
    Tip(f32, f32, f32),
    /// Turns once, by an angle that leaves it looking the same: degrees, x, y.
    Spin(f32, f32, f32),
    /// Goes there and springs back.
    Go(f32, f32),
    /// Leaves in that direction and comes in from the other side.
    Pass(f32, f32),
    /// Draws itself.
    Draw,
    /// Grows or shrinks for a moment: across, down, about x, y.
    Beat(f32, f32, f32, f32),
    /// Pops up from a point.
    Pop(f32, f32),
}
use How::*;
/// Which parts (one bit each), how, after how long, for how long.
type Step = (u32, How, f32, f32);
const ALL: u32 = !0;

fn steps(i: Icon) -> &'static [Step] {
    macro_rules! s { ($($m:expr, $h:expr, $d:expr, $l:expr);* $(;)?) => { { const S: &[Step] = &[$(($m, $h, $d, $l)),*]; S } } }
    match i {
        PLAY => s![ALL, Go(1.8, 0.), 0., 0.45],
        PAUSE => s![1, Beat(1., 0.8, 16., 12.), 0., 0.4; 2, Beat(1., 0.8, 8., 12.), 0.06, 0.4],
        STOP | PADS | WINDOW => s![ALL, Beat(0.84, 0.84, 12., 12.), 0., 0.4],
        RECORD => s![ALL, Beat(1.14, 1.14, 12., 12.), 0., 0.5],
        LOOP | SYNC => s![ALL, Spin(180., 12., 12.), 0., 0.6],
        METRONOME => s![0b1000, Swing(26., 12., 18.), 0., 0.9; 0b0100, Swing(26., 12., 18.), 0., 0.9],
        UNDO => s![ALL, Swing(-20., 12., 13.), 0., 0.6; ALL, Go(-1.6, 0.), 0., 0.45],
        REDO => s![ALL, Swing(20., 12., 13.), 0., 0.6; ALL, Go(1.6, 0.), 0., 0.45],
        MENU => s![1, Go(-1.6, 0.), 0., 0.42; 2, Go(1.6, 0.), 0.05, 0.42; 4, Go(-1.6, 0.), 0.1, 0.42],
        FOLDER | DIR => s![1, Beat(1., 0.9, 12., 20.), 0., 0.5],
        SAVE => s![0b10, Go(0., 2.), 0., 0.45; 0b100, Go(0., -1.4), 0.05, 0.45],
        NEW => s![0b1100, Spin(90., 12., 15.), 0., 0.5],
        DOWNLOAD => s![0b101, Pass(0., 6.), 0., 0.5],
        EXPORT => s![0b11, Pass(0., -6.), 0., 0.5],
        SETTINGS => s![ALL, Spin(60., 12., 12.), 0., 0.7],
        HELP => s![0b110, Swing(16., 12., 13.), 0., 0.7],
        LANGUAGES => s![0b1111, Go(-1., -1.), 0., 0.5; 0b110000, Go(1., 1.), 0.05, 0.5],
        SUN => s![0b111111110, Spin(45., 12., 12.), 0., 0.65; 1, Beat(0.84, 0.84, 12., 12.), 0., 0.5],
        MOON => s![1, Swing(-18., 12., 12.), 0., 0.75],
        PLUS | X => s![ALL, Spin(90., 12., 12.), 0., 0.45],
        MINUS => s![1, Beat(0.6, 1., 12., 12.), 0., 0.4],
        TRASH => s![0b11000, Tip(-22., 3., 6.), 0., 0.6; 0b11000, Go(0., -1.), 0., 0.6; 0b11, Draw, 0.12, 0.3],
        COPY => s![1, Go(1.4, 1.4), 0., 0.5; 2, Go(-1.4, -1.4), 0., 0.5],
        CUT => s![0b11100, Swing(9., 12., 12.), 0., 0.6; 0b10011, Swing(-9., 12., 12.), 0., 0.6],
        PEN => s![ALL, Swing(-12., 3., 21.), 0., 0.7; ALL, Go(1.6, -0.4), 0., 0.55],
        BRUSH => s![ALL, Swing(-16., 20., 4.), 0., 0.75; ALL, Go(-1.4, 1.2), 0., 0.5],
        ERASER => s![ALL, Go(-2.4, 0.6), 0., 0.55; ALL, Swing(-7., 10., 20.), 0., 0.6],
        POINTER => s![ALL, Go(-1.6, -1.6), 0., 0.45],
        MAGNET => s![ALL, Swing(-14., 12., 12.), 0., 0.7],
        SPEAKER => s![0b110, Draw, 0., 0.45],
        MUTE => s![0b110, Draw, 0., 0.34],
        SOLO | DISC => s![ALL, Swing(14., 12., 14.), 0., 0.7],
        MIXER | KNOBS => s![0b001001001, Go(0., 1.6), 0., 0.5; 0b010010010, Go(0., -1.6), 0.04, 0.5],
        PIANO | KEYBOARD | SYNTH => s![0b00100, Go(0., 1.2), 0., 0.25; 0b01000, Go(0., 1.2), 0.08, 0.25; 0b10000, Go(0., 1.2), 0.16, 0.25; 0b10100000, Go(0., 1.2), 0.24, 0.25],
        PLAYLIST => s![0b11, Go(-1.4, 0.), 0., 0.45; 0b111100, Go(1.4, 0.), 0.05, 0.45],
        WAVE | ACTIVITY | CURVE => s![ALL, Draw, 0., 0.55],
        SOUND => s![0b1, Beat(1., 0.5, 2., 12.), 0., 0.45; 0b10, Beat(1., 0.6, 6., 12.), 0.05, 0.45; 0b100, Beat(1., 1.25, 10., 12.), 0.1, 0.45; 0b1000, Beat(1., 0.6, 14., 12.), 0.15, 0.45; 0b10000, Beat(1., 1.3, 18., 12.), 0.2, 0.45; 0b100000, Beat(1., 0.5, 22., 12.), 0.25, 0.45],
        DRUM => s![0b11, Swing(-18., 21., 3.), 0., 0.5; 0b11, Go(0., 1.4), 0., 0.35; 0b1111100, Beat(1.04, 0.94, 12., 20.), 0.08, 0.4],
        GUITAR => s![ALL, Swing(-9., 8., 16.), 0., 0.75],
        PLUG => s![0b1100, Go(0., 1.8), 0., 0.5; 0b11, Go(0., -1.2), 0., 0.5],
        LIBRARY => s![0b1, Swing(10., 16., 20.), 0., 0.6; 0b1110, Go(0., -1.2), 0.06, 0.4],
        SEARCH => s![ALL, Go(-1.6, -1.6), 0., 0.5],
        STAR => s![1, Spin(72., 12., 12.6), 0., 0.65],
        DOWN => s![1, Go(0., 2.2), 0., 0.45],
        UP => s![1, Go(0., -2.2), 0., 0.45],
        RIGHT => s![1, Go(2.2, 0.), 0., 0.45],
        LEFT => s![1, Go(-2.2, 0.), 0., 0.45],
        DOTS => s![4, Go(0., -2.4), 0., 0.34; 1, Go(0., -2.4), 0.07, 0.34; 2, Go(0., -2.4), 0.14, 0.34],
        LOCK => s![2, Go(0., 1.2), 0., 0.4; ALL, Beat(1.06, 0.94, 12., 22.), 0.05, 0.4],
        WAND => s![0b11, Swing(-14., 4., 20.), 0., 0.7; 0b100100, Pop(5., 8.), 0.08, 0.35; 0b1001000, Pop(19., 16.), 0.16, 0.35; 0b10010000, Pop(10., 3.), 0.24, 0.35],
        LEARN => s![ALL, Go(0., -1.6), 0., 0.5; 0b10, Swing(8., 22., 10.), 0.05, 0.7],
        BULB => s![1, Beat(1.1, 1.1, 12., 10.), 0., 0.5],
        CHECK => s![ALL, Draw, 0., 0.42],
        WARNING => s![ALL, Swing(8., 12., 21.), 0., 0.6],
        GAUGE => s![1, Swing(34., 12., 14.), 0., 0.9],
        LAYERS => s![1, Go(0., -1.6), 0., 0.5; 4, Go(0., 1.6), 0., 0.5],
        SHUFFLE => s![ALL, Pass(4., 0.), 0., 0.5],
        UPDOWN => s![0b11, Go(0., 1.8), 0., 0.5; 0b1100, Go(0., -1.8), 0., 0.5],
        NOTE | NOTES => s![ALL, Swing(-10., 10., 20.), 0., 0.7],
        RECENT => s![0b11, Spin(-360., 12., 12.), 0., 0.75],
        RESET => s![ALL, Spin(-360., 12., 12.), 0., 0.7],
        EYE => s![ALL, Beat(1., 0.08, 12., 12.), 0., 0.4],
        POWER => s![1, Go(0., 1.6), 0., 0.45; 2, Draw, 0.05, 0.5],
        TIMER => s![0b10, Swing(40., 12., 14.), 0., 0.8],
        WAVES => s![1, Go(1.6, 0.), 0., 0.6; 2, Go(-1.6, 0.), 0., 0.6; 4, Go(1.6, 0.), 0., 0.6],
        BROWSER => s![2, Go(-2.0, 0.), 0., 0.55],
        DOCK => s![2, Go(0., 2.0), 0., 0.55],
        BELL => s![ALL, Swing(14., 12., 3.), 0., 0.8],
        SPARKLES => s![1, Beat(0.8, 0.8, 12., 12.), 0., 0.5; 0b110, Pop(20., 4.), 0.1, 0.4; 0b1000, Pop(4., 20.), 0.2, 0.4],
        MIC => s![0b100, Beat(1., 0.9, 12., 2.), 0., 0.45; 0b011, Go(0., 1.), 0.05, 0.4],
        _ => s![ALL, Beat(0.88, 0.88, 12., 12.), 0., 0.4],
    }
}

fn out(u: f32) -> f32 { 1.0 - (1.0 - u).powi(3) }
fn inout(u: f32) -> f32 { if u < 0.5 { 4.0 * u * u * u } else { 1.0 - (-2.0 * u + 2.0).powi(3) / 2.0 } }
/// Out quickly, past the middle, and back softly.
fn hump(u: f32) -> f32 { (PI * out(u).powf(1.15)).sin().max(0.0) }
fn back(u: f32) -> f32 { let c = 1.4; 1.0 + (c + 1.0) * (u - 1.0).powi(3) + c * (u - 1.0).powi(2) }

/// The icon on a square of `px` pixels, `t` seconds after it began to move. White, the shape in the alpha.
fn draw(icon: Icon, px: u32, wide: f32, t: Option<f32>) -> Vec<Color32> {
    let parts = &lines()[icon.0 as usize];
    let mut m = sk::Pixmap::new(px, px).unwrap();
    // Two units of room on every side, for what swings out.
    let k = px as f32 / 28.0;
    let paint = sk::Paint { anti_alias: true, ..Default::default() };
    for (n, part) in parts.iter().enumerate() {
        let mut at: Box<dyn Fn(Vec2) -> Vec2> = Box::new(|p| p);
        let (mut keep, mut alpha) = (1.0f32, 1.0f32);
        if let Some(t) = t {
            for &(mask, how, delay, long) in steps(icon) {
                if mask >> n & 1 == 0 { continue; }
                let u = ((t - delay) / long).clamp(0.0, 1.0);
                let turn = |deg: f32, x: f32, y: f32| { let (r, c) = (Vec2::from_angle(deg.to_radians()), v2(x, y)); Box::new(move |p: Vec2| c + r.rotate(p - c)) as Box<dyn Fn(Vec2) -> Vec2> };
                let grow = |sx: f32, sy: f32, x: f32, y: f32| { let (s, c) = (v2(sx, sy), v2(x, y)); Box::new(move |p: Vec2| c + (p - c) * s) as Box<dyn Fn(Vec2) -> Vec2> };
                let f: Box<dyn Fn(Vec2) -> Vec2> = match how {
                    Swing(d, x, y) => turn(d * (-3.4 * u).exp() * (u * TAU * 1.5).sin() * (1.0 - u) * 1.5, x, y),
                    Tip(d, x, y) => turn(d * hump(u), x, y),
                    Spin(d, x, y) => turn(d * back(u), x, y),
                    Go(x, y) => { let d = v2(x, y) * hump(u); Box::new(move |p| p + d) }
                    Pass(x, y) => { let e = inout(u); let d = if e < 0.5 { v2(x, y) * e * 2.0 } else { -v2(x, y) * (1.0 - e) * 2.0 }; alpha *= ((e - 0.5).abs() * 4.0).min(1.0); Box::new(move |p| p + d) }
                    Draw => { keep = if t < delay { 0.0 } else { inout(u) }; Box::new(|p| p) }
                    Beat(sx, sy, x, y) => { let h = hump(u); grow(1.0 + (sx - 1.0) * h, 1.0 + (sy - 1.0) * h, x, y) }
                    Pop(x, y) => { let b = back(u).max(0.0); alpha *= (u * 4.0).min(1.0); grow(b, b, x, y) }
                };
                let g = at;
                at = Box::new(move |p| f(g(p)));
            }
        }
        if keep <= 0.0 || alpha <= 0.0 { continue; }
        for r in part {
            let mut b = sk::PathBuilder::new();
            let q = |p: Vec2| (at(p) + 2.0) * k;
            let s = q(r.p[0]);
            b.move_to(s.x, s.y);
            let mut left = r.len * keep;
            if r.len < 0.05 { b.line_to(s.x + 0.01, s.y); } else {
                let n = r.p.len();
                for i in 1..n + r.closed as usize {
                    let (a, c) = (r.p[i - 1], r.p[i % n]);
                    let d = a.distance(c);
                    if d >= left && keep < 1.0 { let e = q(a.lerp(c, left / d.max(1e-6))); b.line_to(e.x, e.y); break; }
                    left -= d;
                    if i == n { b.close(); } else { let e = q(c); b.line_to(e.x, e.y); }
                }
            }
            let Some(path) = b.finish() else { continue };
            let mut paint = paint.clone();
            paint.set_color(sk::Color::from_rgba(1.0, 1.0, 1.0, alpha).unwrap());
            m.stroke_path(&path, &paint, &sk::Stroke { width: wide * k, line_cap: sk::LineCap::Round, line_join: sk::LineJoin::Round, ..Default::default() }, sk::Transform::identity(), None);
        }
    }
    m.pixels().iter().map(|p| Color32::from_white_alpha(p.alpha())).collect()
}

const SIDE: usize = 512;
#[derive(Default)]
struct Sheet { tex: Option<TextureHandle>, map: HashMap<(Icon, u32, u32, Option<Id>), Pos2>, x: usize, y: usize, row: usize }
thread_local!(static SHEET: RefCell<Sheet> = RefCell::default());

impl Sheet {
    fn cell(&mut self, ctx: &Context, key: (Icon, u32, u32, Option<Id>), t: Option<f32>) -> Rect {
        let px = key.1 as usize;
        let tex = self.tex.get_or_insert_with(|| ctx.load_texture("icons", egui::ColorImage::filled([SIDE, SIDE], Color32::TRANSPARENT), TextureOptions::LINEAR)).clone();
        let known = self.map.get(&key).copied();
        let at = known.unwrap_or_else(|| {
            if self.x + px + 1 > SIDE { self.x = 0; self.y += self.row + 1; self.row = 0; }
            // Full: start over. What was drawn before in this frame is drawn once more right after.
            if self.y + px + 1 > SIDE { self.map.clear(); (self.x, self.y, self.row) = (0, 0, 0); ctx.request_repaint(); }
            let at = pos2(self.x as f32, self.y as f32);
            self.x += px + 1;
            self.row = self.row.max(px);
            self.map.insert(key, at);
            at
        });
        if known.is_none() || t.is_some() {
            let img = egui::ColorImage::new([px, px], draw(key.0, px as u32, key.2 as f32 / 100.0, t));
            tex.clone().set_partial([at.x as usize, at.y as usize], img, TextureOptions::LINEAR);
        }
        Rect::from_min_size(at / SIDE as f32, vec2(px as f32, px as f32) / SIDE as f32)
    }
}

impl Icon {
    pub fn paint(self, p: &Painter, at: Pos2, size: f32, on: bool, c: Color32) { self.show(p, at, size, on, c, None) }
    /// Moves when the pointer comes over `r` and when it is pressed.
    pub fn live(self, p: &Painter, r: &Response, at: Pos2, size: f32, on: bool, c: Color32) {
        let ctx = p.ctx();
        let (hot, now) = (r.hovered() && r.enabled(), ctx.input(|i| i.time));
        let id = r.id.with("motion");
        let (was, mut start): (bool, f64) = ctx.data(|d| d.get_temp(id)).unwrap_or((false, -9.0));
        let long = steps(self).iter().map(|s| s.2 + s.3).fold(0.0, f32::max) as f64;
        if ((hot && !was) || r.clicked()) && now - start > long * 0.6 && !calm() { start = now; }
        if hot != was || start == now { ctx.data_mut(|d| d.insert_temp(id, (hot, start))); }
        let t = now - start;
        if t < long { ctx.request_repaint(); }
        self.show(p, at, size, on, c, (t < long).then_some((id, t as f32)));
    }
    fn show(self, p: &Painter, at: Pos2, size: f32, on: bool, c: Color32, t: Option<(Id, f32)>) {
        let k = p.pixels_per_point();
        let px = (size * 28.0 / 24.0 * k).round().max(8.0) as u32;
        let wide = if on { 215 } else if size < 17.0 { 200 } else { 175 };
        let uv = SHEET.with_borrow_mut(|s| s.cell(p.ctx(), (self, px, wide, t.map(|t| t.0)), t.map(|t| t.1)));
        let tex = SHEET.with_borrow(|s| s.tex.as_ref().unwrap().id());
        let side = px as f32 / k;
        let a = at - vec2(side, side) * 0.5;
        let a = pos2((a.x * k).round() / k, (a.y * k).round() / k);
        p.image(tex, Rect::from_min_size(a, vec2(side, side)), uv, c);
    }
}

thread_local!(static CALM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
/// For people who asked for less motion.
pub fn calm() -> bool { CALM.get() }
pub fn set_calm(on: bool) { CALM.set(on) }

/// 0 to 1 and back, softly.
pub fn ease(ctx: &Context, id: Id, on: bool, secs: f32) -> f32 { if calm() { return on as u8 as f32; } ctx.animate_bool_with_time_and_easing(id, on, secs, |u| 1.0 - (1.0 - u).powi(3)) }
/// Since this first showed: 0 to 1, for things that come in. Starts over after they were gone.
pub fn enter(ctx: &Context, id: Id, delay: f32, secs: f32) -> f32 {
    if calm() { return 1.0; }
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let (mut start, last): (f64, u64) = ctx.data(|d| d.get_temp(id)).unwrap_or((now, 0));
    if frame > last + 2 && last != 0 || last == 0 { start = now; }
    ctx.data_mut(|d| d.insert_temp(id, (start, frame)));
    let u = ((now - start) as f32 - delay) / secs;
    if u < 1.0 { ctx.request_repaint(); }
    out(u.clamp(0.0, 1.0))
}
pub fn soft(u: f32) -> f32 { inout(u.clamp(0.0, 1.0)) }

/// A picture of an icon for the tests: white on nothing.
pub fn still(icon: Icon, px: u32, t: Option<f32>) -> Vec<u8> { draw(icon, px, 1.75, t).iter().flat_map(|c| c.to_array()).collect() }
