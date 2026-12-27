use crate::{filter::*, fx::blend, util::*, *};
use Curve::*;

/// What time does within two beats of the song.
pub const TIMES: &[&str] = &["Straight", "Repeat 1/4", "Repeat 1/8", "Repeat 1/16", "Repeat 1/32", "Build-up repeat", "Half speed", "Half speed, 1 bar", "Reverse 1/8", "Reverse 1/4", "Tape stop", "Tape stop, last beat", "Triplet repeat", "Scratch", "Skip back"];
pub const GATES: &[&str] = &["Open", "Gate 1/4", "Gate 1/8", "Gate 1/16", "Trance A", "Trance B", "Offbeats", "Triplets", "Swell 1/4", "Fall 1/8", "Chop 3-3-2", "Fade in, 1 bar", "Fade out, 1 bar"];
pub const STUTTER: &[P] = &[
    pick("time", "Time", TIMES, 2, "How the last bar is played again: repeated, slowed or backwards. Automate it for fills."),
    pick("gate", "Volume", GATES, 0, "A rhythm of loud and quiet on top."),
    p("depth", "Volume depth", 0.0, 1.0, 1.0, Lin, Unit::Pct, "How quiet the quiet parts get."),
    p("edge", "Soft edges", 0.0005, 0.05, 0.003, Exp, Unit::Secs, "Rounds the cuts, so they do not click."),
    p("mix", "Mix", 0.0, 1.0, 1.0, Lin, Unit::Pct, "Automate this from 0 to 100% to switch it in for a moment."),
];
pub struct Stutter { sr: f32, v: [f32; 5], line: [Line; 2], d: f32, old: f32, fade: f32, g: f32, mix: Smooth, free: f64 }
impl Stutter { pub fn new(sr: f32) -> Self { Stutter { sr, v: std::array::from_fn(|i| STUTTER[i].def), line: [Line::new((sr * 8.0) as usize), Line::new((sr * 8.0) as usize)], d: 0.0, old: 0.0, fade: 1.0, g: 1.0, mix: Smooth::new(1.0), free: 0.0 } } }
/// How many beats back to listen, at beat `b`.
pub fn back(t: usize, b: f64) -> f32 {
    let rep = |n: f64| { let k = b.rem_euclid(1.0f64.max(n)); (k - k.rem_euclid(n)) as f32 };
    let bar = b.rem_euclid(4.0);
    match t {
        1 => { let k = b.rem_euclid(4.0); (k - k.rem_euclid(1.0)) as f32 }
        2 => rep(0.5), 3 => rep(0.25), 4 => rep(0.125),
        5 => { let k = bar; let n = if k < 2.0 { 0.5 } else if k < 3.0 { 0.25 } else if k < 3.5 { 0.125 } else { 0.0625 }; let from = if k < 2.0 { 0.0 } else if k < 3.0 { 2.0 } else if k < 3.5 { 3.0 } else { 3.5 }; let j = k - from; (j - j.rem_euclid(n)) as f32 }
        6 => (b.rem_euclid(2.0) * 0.5) as f32, 7 => (bar * 0.5) as f32,
        8 => (b.rem_euclid(0.5) * 2.0) as f32, 9 => (b.rem_euclid(1.0) * 2.0) as f32,
        10 => { let k = bar / 4.0; (k * k * 2.0) as f32 } 11 => if bar < 3.0 { 0.0 } else { let k = bar - 3.0; (k * k * 0.5) as f32 },
        12 => rep(1.0 / 3.0), 13 => { let k = b.rem_euclid(1.0) as f32; 0.25 * (1.0 - (k * 4.0 * std::f32::consts::PI).cos()) * 0.5 + if k > 0.5 { 0.12 } else { 0.0 } }
        14 => { let k = b.rem_euclid(1.0); if k >= 0.75 { 0.5 } else { 0.0 } } _ => 0.0,
    }
}
pub fn level(t: usize, b: f64) -> f32 {
    let sq = |n: f64, w: f64| if b.rem_euclid(n) / n < w { 1.0 } else { 0.0 }; let step = |m: &[u8]| { let i = (b.rem_euclid(4.0) * 4.0) as usize & 15; m[i] as f32 };
    match t {
        1 => sq(1.0, 0.5), 2 => sq(0.5, 0.5), 3 => sq(0.25, 0.5), 4 => step(&[1, 0, 1, 1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1, 0, 1]), 5 => step(&[1, 1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1, 1, 0, 1, 1]), 6 => 1.0 - sq(0.5, 0.5), 7 => sq(1.0 / 3.0, 0.55),
        8 => { let k = b.rem_euclid(1.0) as f32; k * k } 9 => { let k = b.rem_euclid(0.5) as f32 * 2.0; (1.0 - k).powi(2) } 10 => { let i = (b.rem_euclid(2.0) * 4.0) as usize; let on = [1, 1, 0, 1, 1, 0, 1, 0][i & 7]; on as f32 } 11 => (b.rem_euclid(4.0) / 4.0) as f32, 12 => 1.0 - (b.rem_euclid(4.0) / 4.0) as f32, _ => 1.0,
    }
}
impl Device for Stutter {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; self.mix.to(self.v[4], 240); }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let per = c.tempo as f64 / 60.0 / c.sr as f64; let spb = (1.0 / per) as f32; let v = self.v; let edge = 1.0 / (v[3] * self.sr); let gs = pole(v[3] * 0.4, self.sr);
        let start = if c.playing { c.beat } else { self.free };
        for i in 0..l.len() {
            let b = start + i as f64 * per; self.line[0].put(l[i]); self.line[1].put(r[i]);
            let d = (back(v[0] as usize, b) * spb).min(self.sr * 7.9);
            // A jump fades over, a slide is followed.
            if (d - self.d).abs() > 3.5 { if self.fade >= 1.0 { self.old = self.d; } self.fade = 0.0; }
            self.d = d;
            let rd = |ln: &Line, d: f32| if d < 1.0 { ln.read(d) } else { ln.cubic(d) };
            let (mut a, mut e) = (rd(&self.line[0], d), rd(&self.line[1], d));
            if self.fade < 1.0 { a = lerp(rd(&self.line[0], self.old), a, self.fade); e = lerp(rd(&self.line[1], self.old), e, self.fade); self.fade += edge; }
            let g = 1.0 - (1.0 - level(v[1] as usize, b)) * v[2]; self.g = g + (self.g - g) * gs;
            let m = self.mix.next(); l[i] = blend(l[i], a * self.g, m); r[i] = blend(r[i], e * self.g, m);
        }
        self.free = start + l.len() as f64 * per;
    }
    fn reset(&mut self) { for p in &mut self.line { p.clear(); } self.d = 0.0; self.fade = 1.0; self.g = 1.0; self.mix.jump(self.v[4]); }
}

pub const PUMP: &[P] = &[
    pick("by", "Follows", &["The beat", "Another track"], 0, "The beat is steady and needs nothing else. Another track follows the real kick."),
    p("beat", "Every", 0.0, 16.0, 11.0, Step, Unit::Beats, "How often it ducks. 1/4 is four on the floor."),
    p("depth", "Depth", 0.0, 1.0, 0.8, Lin, Unit::Pct, "How far the sound goes down."),
    p("len", "Length", 0.05, 1.0, 0.7, Lin, Unit::Pct, "How much of the beat it takes to come back."),
    p("curve", "Curve", -1.0, 1.0, 0.25, Lin, Unit::Pct, "Left comes back early, right hangs low and then rushes up."),
    p("hold", "Hold", 0.0, 0.6, 0.08, Lin, Unit::Pct, "Stays down for this part of the beat."),
    p("low", "Only below", 60.0, 20000.0, 20000.0, Exp, Unit::Hz, "Ducks only the bass and leaves the highs alone."),
    p("shift", "Shift", -0.5, 0.5, 0.0, Lin, Unit::Pct, "Moves the dip earlier or later."),
];
pub struct Pump { sr: f32, v: [f32; PUMP.len()], g: f32, ph: f32, free: f64, was: f32, slow: f32, lo: [One; 2], view: Arc<View> }
impl Pump { pub fn new(sr: f32) -> Self { Pump { sr, v: std::array::from_fn(|i| PUMP[i].def), g: 1.0, ph: 1.0, free: 0.0, was: 0.0, slow: 0.0, lo: Default::default(), view: Default::default() } } }
/// The gain at `x` (0 to 1) of the dip.
pub fn dip(x: f32, depth: f32, len: f32, curve: f32, hold: f32) -> f32 { let k = ((x - hold) / (len - hold * len).max(0.02)).clamp(0.0, 1.0); let e = k.powf((curve * 1.8).exp2()); let s = e * e * (3.0 - 2.0 * e); 1.0 - depth * (1.0 - lerp(e, s, 0.5)) }
impl Device for Pump {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let v = self.v; let per = c.tempo as f64 / 60.0 / c.sr as f64; let len = beats(v[1]) as f64; let start = if c.playing { c.beat } else { self.free }; let gs = pole(0.0025, self.sr); let split = v[6] < 19000.0; let a = one(v[6], self.sr); let mut low = 1.0f32;
        for i in 0..l.len() {
            let x = if v[0] > 0.5 {
                self.ph += (per / len) as f32;
                if let Some(s) = c.side { let e = s[0][i].abs().max(s[1][i].abs()); self.was = if e > self.was { e } else { self.was * 0.9993 }; self.slow += (e - self.slow) * 0.0006; if e > 0.05 && e >= self.was && self.ph > 0.18 && e > self.slow * 1.6 { self.ph = 0.0; } }
                self.ph.min(1.0)
            } else { (((start + i as f64 * per) / len) as f32 + 0.0 - v[7]).rem_euclid(1.0) };
            let g = dip(x, v[2], v[3], v[4], v[5]); self.g = g + (self.g - g) * gs; low = low.min(self.g);
            if split { let (p, q) = (self.lo[0].lp(a, l[i]), self.lo[1].lp(a, r[i])); l[i] += p * (self.g - 1.0); r[i] += q * (self.g - 1.0); } else { l[i] *= self.g; r[i] *= self.g; }
            if i == 0 { self.view.num[1].set(x); }
        }
        self.free = start + l.len() as f64 * per; self.view.num[0].set(low);
    }
    fn reset(&mut self) { self.g = 1.0; self.ph = 1.0; self.lo = Default::default(); }
    fn view(&self) -> Option<Arc<View>> { Some(self.view.clone()) }
}
