//! Envelopes and slow waves.
use super::util::*;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Stage { #[default] Idle, Attack, Hold, Decay, Sustain, Release }
/// Attack, hold, decay, sustain, release. Falls the way sound does: quickly first, then slower.
#[derive(Clone, Copy, Default)]
pub struct Env { stage: Stage, pub v: f32, left: f32 }
#[derive(Clone, Copy, Default, Debug)]
pub struct Adsr { pub a: f32, pub h: f32, pub d: f32, pub s: f32, pub r: f32 }
#[derive(Clone, Copy, Default)]
pub struct AdsrC { a: f32, h: f32, d: f32, s: f32, r: f32 }
impl Adsr { pub fn at(&self, sr: f32) -> AdsrC { let k = |t: f32| 1.0 - (-1.0 / (t.max(0.0005) * sr * 0.22)).exp(); AdsrC { a: 1.0 / (self.a.max(0.0004) * sr), h: self.h * sr, d: k(self.d), s: self.s, r: k(self.r) } } }
impl Env {
    pub fn on(&mut self) { self.stage = Stage::Attack; }
    pub fn off(&mut self) { if self.stage != Stage::Idle { self.stage = Stage::Release; } }
    pub fn kill(&mut self) { *self = Env::default(); }
    #[inline] pub fn busy(&self) -> bool { self.stage != Stage::Idle }
    #[inline] pub fn held(&self) -> bool { !matches!(self.stage, Stage::Idle | Stage::Release) }
    #[inline] pub fn next(&mut self, c: &AdsrC) -> f32 {
        match self.stage {
            Stage::Idle => {}
            Stage::Attack => { self.v += c.a; if self.v >= 1.0 { self.v = 1.0; self.left = c.h; self.stage = if c.h > 0.0 { Stage::Hold } else { Stage::Decay }; } }
            Stage::Hold => { self.left -= 1.0; if self.left <= 0.0 { self.stage = Stage::Decay; } }
            Stage::Decay => { self.v += (c.s - self.v) * c.d; if (self.v - c.s).abs() < 1e-4 { self.v = c.s; self.stage = Stage::Sustain; if c.s <= 0.0 { self.stage = Stage::Idle; } } }
            Stage::Sustain => { self.v += (c.s - self.v) * 0.002; }
            Stage::Release => { self.v -= (self.v + 0.0008) * c.r; if self.v <= 0.0002 { self.v = 0.0; self.stage = Stage::Idle; } }
        }
        self.v
    }
    /// The same, `n` frames at once.
    #[inline] pub fn step(&mut self, c: &AdsrC, n: usize) -> f32 { for _ in 0..n { self.next(c); } self.v }
}

pub const SHAPES: &[&str] = &["Sine", "Triangle", "Saw up", "Saw down", "Square", "Steps", "Drift"];
#[derive(Clone, Copy)]
pub struct Lfo { pub ph: f32, rng: Rng, a: f32, b: f32 }
impl Lfo {
    pub fn new(seed: u32) -> Self { let mut rng = Rng::new(seed); let (a, b) = (rng.both(), rng.both()); Lfo { ph: 0.0, rng, a, b } }
    pub fn at(&mut self, ph: f32) { self.ph = ph - ph.floor(); }
    /// Moves on by `inc` turns. -1 to 1.
    #[inline] pub fn next(&mut self, shape: usize, inc: f32) -> f32 {
        self.ph += inc;
        if self.ph >= 1.0 { self.ph -= self.ph.floor(); self.a = self.b; self.b = self.rng.both(); }
        wave(shape, self.ph, self.a, self.b)
    }
}
pub fn wave(shape: usize, p: f32, a: f32, b: f32) -> f32 {
    match shape {
        0 => sin1(p),
        1 => if p < 0.25 { p * 4.0 } else if p < 0.75 { 2.0 - p * 4.0 } else { p * 4.0 - 4.0 },
        2 => p * 2.0 - 1.0,
        3 => 1.0 - p * 2.0,
        4 => if p < 0.5 { 1.0 } else { -1.0 },
        5 => a,
        _ => { let k = p * p * (3.0 - 2.0 * p); lerp(a, b, k) }
    }
}
#[cfg(test)]
mod test {
    use super::*;
    #[test] fn shape() {
        let c = Adsr { a: 0.01, h: 0.0, d: 0.1, s: 0.5, r: 0.2 }.at(48000.0);
        let mut e = Env::default(); e.on();
        let mut top = 0.0f32; for _ in 0..600 { top = top.max(e.next(&c)); } assert!(top > 0.98);
        for _ in 0..24000 { e.next(&c); } assert!((e.v - 0.5).abs() < 0.01);
        e.off(); for _ in 0..9600 { e.next(&c); } assert!(e.v < 0.02, "{}", e.v);
        for _ in 0..9600 { e.next(&c); } assert!(!e.busy());
    }
}
