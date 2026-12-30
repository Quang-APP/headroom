//! Small tools every device is made of.
use std::f32::consts::{PI, TAU};

#[inline] pub fn db(x: f32) -> f32 { 20.0 * x.max(1e-9).log10() }
#[inline] pub fn gain(db: f32) -> f32 { if db <= -89.9 { 0.0 } else { (db * 0.115_129_25).exp() } }
#[inline] pub fn hz(key: f32) -> f32 { 440.0 * ((key - 69.0) * (1.0 / 12.0)).exp2() }
#[inline] pub fn key_of(hz: f32) -> f32 { 69.0 + 12.0 * (hz.max(1e-3) / 440.0).log2() }
#[inline] pub fn lerp(a: f32, b: f32, k: f32) -> f32 { a + (b - a) * k }

/// tanh that costs little; exact enough for saturation (error below 0.3% up to 5).
#[inline] pub fn tanh(x: f32) -> f32 { let x = x.clamp(-4.97, 4.97); let s = x * x; x * (135135.0 + s * (17325.0 + s * (378.0 + s))) / (135135.0 + s * (62370.0 + s * (3150.0 + s * 28.0))) }
/// `sin1` for many at once.
#[inline] pub fn sines(x: &mut [f32]) {
    for v in x {
        // Safety: turns stay far below what a whole number holds.
        debug_assert!(v.abs() < 1e6); let i = unsafe { v.to_int_unchecked::<i32>() } as f32; let f = *v - i; let q = if f < 0.0 { f + 0.5 } else { f - 0.5 };
        let z = (0.25 - (q.abs() - 0.25).abs()) * std::f32::consts::TAU; let s = z * z; let y = z * (1.0 + s * (-1.0 / 6.0 + s * (1.0 / 120.0 + s * (-1.0 / 5040.0 + s * (1.0 / 362880.0))))); *v = -y.copysign(q);
    }
}
/// sin of `x` turns.
#[inline] pub fn sin1(x: f32) -> f32 {
    let mut p = x - x.floor();
    // Fold into a quarter and use a polynomial: about -110 dB of error.
    let neg = p >= 0.5;
    if neg { p -= 0.5; }
    if p > 0.25 { p = 0.5 - p; }
    let z = p * TAU;
    let s = z * z;
    let v = z * (1.0 + s * (-1.0 / 6.0 + s * (1.0 / 120.0 + s * (-1.0 / 5040.0 + s * (1.0 / 362880.0)))));
    if neg { -v } else { v }
}
/// Equal power pan: -1 is left, 1 is right. In the middle both are 1.
#[inline] pub fn pan(p: f32) -> (f32, f32) { let a = (p.clamp(-1.0, 1.0) + 1.0) * PI * 0.25; (a.cos() * std::f32::consts::SQRT_2, a.sin() * std::f32::consts::SQRT_2) }

#[derive(Clone, Copy)]
pub struct Rng(pub u32);
impl Rng {
    pub fn new(seed: u32) -> Self { Rng(seed.wrapping_mul(2654435761) | 1) }
    #[inline] pub fn next(&mut self) -> u32 { let mut x = self.0; x ^= x << 13; x ^= x >> 17; x ^= x << 5; self.0 = x; x }
    /// 0 to 1.
    #[inline] pub fn unit(&mut self) -> f32 { (self.next() >> 8) as f32 * (1.0 / 16_777_216.0) }
    /// -1 to 1.
    #[inline] pub fn both(&mut self) -> f32 { self.unit() * 2.0 - 1.0 }
}

/// A value that glides to its goal instead of jumping, so that no knob ever clicks.
#[derive(Clone, Copy, Default)]
pub struct Smooth { pub now: f32, pub goal: f32, step: f32, left: u32 }
impl Smooth {
    pub fn new(v: f32) -> Self { Smooth { now: v, goal: v, step: 0.0, left: 0 } }
    #[inline] pub fn to(&mut self, v: f32, frames: u32) { if v != self.goal { self.goal = v; self.left = frames.max(1); self.step = (v - self.now) / self.left as f32; } }
    #[inline] pub fn jump(&mut self, v: f32) { *self = Smooth::new(v) }
    #[inline] pub fn next(&mut self) -> f32 { if self.left > 0 { self.left -= 1; self.now = if self.left == 0 { self.goal } else { self.now + self.step }; } self.now }
    #[inline] pub fn skip(&mut self, n: u32) -> f32 { if self.left > 0 { let k = n.min(self.left); self.left -= k; self.now = if self.left == 0 { self.goal } else { self.now + self.step * k as f32 }; } self.now }
    #[inline] pub fn still(&self) -> bool { self.left == 0 }
}

/// Follows a value with one pole: `t` seconds to get about two thirds of the way.
#[inline] pub fn pole(t: f32, sr: f32) -> f32 { if t <= 0.0 { 0.0 } else { (-1.0 / (t * sr)).exp() } }

#[derive(Clone, Copy, Default)]
pub struct DcBlock { x: f32, y: f32 }
impl DcBlock { #[inline] pub fn run(&mut self, x: f32) -> f32 { let y = x - self.x + 0.9995 * self.y; self.x = x; self.y = y; y } }

/// How many values the block-wise helpers take at once.
pub const RUN: usize = 32;
/// A line of memory to read back from. Its length is a power of two.
#[derive(Clone)]
pub struct Line { b: Vec<f32>, mask: usize, at: usize }
impl Line {
    pub fn new(max: usize) -> Self { let n = (max + 4).next_power_of_two(); Line { b: vec![0.0; n], mask: n - 1, at: 0 } }
    #[inline] pub fn put(&mut self, v: f32) { self.at = (self.at + 1) & self.mask; self.b[self.at] = v; }
    /// `d` = 0 is what was just put in.
    #[inline] pub fn get(&self, d: usize) -> f32 { self.b[(self.at.wrapping_sub(d)) & self.mask] }
    #[inline] pub fn read(&self, d: f32) -> f32 { let i = d as usize; let f = d - i as f32; let (a, b) = (self.get(i), self.get(i + 1)); a + (b - a) * f }
    /// Smoother reading for moving delays.
    #[inline] pub fn cubic(&self, d: f32) -> f32 { let d = d.max(1.0); let i = d as usize; let f = d - i as f32; hermite(self.get(i - 1), self.get(i), self.get(i + 1), self.get(i + 2), f) }
    /// A run of values, the first one `back` behind the newest.
    #[inline] pub fn span(&self, back: usize, out: &mut [f32]) { let a = self.at.wrapping_sub(back) & self.mask; let n = out.len(); let k = n.min(self.b.len() - a); out[..k].copy_from_slice(&self.b[a..a + k]); if k < n { out[k..].copy_from_slice(&self.b[..n - k]); } }
    /// Puts in a run of values.
    #[inline] pub fn push(&mut self, v: &[f32]) { let a = (self.at + 1) & self.mask; let n = v.len(); let k = n.min(self.b.len() - a); self.b[a..a + k].copy_from_slice(&v[..k]); if k < n { self.b[..n - k].copy_from_slice(&v[k..]); } self.at = (self.at + n) & self.mask; }
    /// A run between two values each: `out[k]` is what `read(d)` gives for it. The run of `out.len()` has been put in already.
    #[inline] pub fn reads(&self, d: f32, out: &mut [f32]) { let i = d as usize; let f = d - i as f32; let n = out.len(); let mut t = [0.0f32; RUN + 1]; self.span(i + n, &mut t[..n + 1]); for k in 0..n { out[k] = t[k + 1] + (t[k] - t[k + 1]) * f; } }
    pub fn clear(&mut self) { self.b.fill(0.0) }
    pub fn len(&self) -> usize { self.b.len() - 4 }
}
#[inline] pub fn hermite(a: f32, b: f32, c: f32, d: f32, f: f32) -> f32 {
    let c1 = 0.5 * (c - a); let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d; let c3 = 0.5 * (d - a) + 1.5 * (b - c);
    ((c3 * f + c2) * f + c1) * f + b
}

/// Doubles and halves the rate with a pair of all-pass chains (a half-band filter, about 70 dB deep).
#[derive(Clone, Copy, Default)]
pub struct Half { a: [f32; 8], b: [f32; 8] }
const HA: [f32; 4] = [0.036681502163648017, 0.2746317593794541, 0.56109896978791948, 0.769741833862266];
const HB: [f32; 4] = [0.13654762463195771, 0.42313861743656667, 0.6775400499741616, 0.8898418420040932];
#[inline] fn chain(s: &mut [f32; 8], c: &[f32; 4], mut x: f32) -> f32 { for i in 0..4 { let y = s[i * 2] + c[i] * (x - s[i * 2 + 1]); s[i * 2] = x; s[i * 2 + 1] = y; x = y; } x }
impl Half {
    #[inline] pub fn up(&mut self, x: f32) -> (f32, f32) { (chain(&mut self.a, &HA, x), chain(&mut self.b, &HB, x)) }
    #[inline] pub fn down(&mut self, x0: f32, x1: f32) -> f32 { (chain(&mut self.a, &HA, x1) + chain(&mut self.b, &HB, x0)) * 0.5 }
}
/// Runs `f` at four times the rate.
#[derive(Clone, Copy, Default)]
pub struct Over4 { u1: Half, u2: Half, d1: Half, d2: Half }
impl Over4 {
    #[inline] pub fn run(&mut self, x: f32, mut f: impl FnMut(f32) -> f32) -> f32 {
        let (a, b) = self.u1.up(x);
        let (a0, a1) = self.u2.up(a); let y0 = { let (p, q) = (f(a0), f(a1)); self.d2.down(p, q) };
        let (b0, b1) = self.u2.up(b); let y1 = { let (p, q) = (f(b0), f(b1)); self.d2.down(p, q) };
        self.d1.down(y0, y1)
    }
}

/// Makes the processor treat vanishing numbers as nothing. Without it, quiet tails get slow.
pub fn quiet_floats() {
    #[cfg(target_arch = "x86_64")]
    #[allow(deprecated)]
    unsafe { use std::arch::x86_64::*; _mm_setcsr(_mm_getcsr() | 0x8040); }
}

#[cfg(test)]
mod test {
    use super::*;
    #[test] fn maths() {
        for i in -1000..1000 { let x = i as f32 * 0.01; assert!((sin1(x) - (x * TAU).sin()).abs() < 2e-4, "{x}"); }
        for i in -400..400 { let x = i as f32 * 0.01; assert!((tanh(x) - x.tanh()).abs() < 4e-3); }
        let (l, r) = pan(0.0); assert!((l - 1.0).abs() < 1e-6 && (r - 1.0).abs() < 1e-6);
    }
    #[test] fn half_band() {
        // Up and down again leaves a tone in place, and what folds is far down.
        let mut o = Over4::default();
        let n = 48000; let mut e = 0.0; let mut p = 0.0;
        let f = 997.0 / 48000.0;
        let out: Vec<f32> = (0..n).map(|i| o.run(sin1(i as f32 * f), |x| x)).collect();
        // Fit the tone, look at what is left.
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for i in 1000..n { let a = i as f64 * f as f64 * std::f64::consts::TAU; s += out[i] as f64 * a.sin(); c += out[i] as f64 * a.cos(); }
        let m = (n - 1000) as f64 / 2.0; let (s, c) = (s / m, c / m);
        for i in 1000..n { let a = i as f64 * f as f64 * std::f64::consts::TAU; let y = s * a.sin() + c * a.cos(); e += (out[i] as f64 - y).powi(2); p += y * y; }
        assert!((s * s + c * c).sqrt() > 0.98, "gain {}", (s * s + c * c).sqrt());
        assert!(10.0 * (e / p).log10() < -60.0, "{}", 10.0 * (e / p).log10());
    }
}

#[cfg(test)]
mod quick { use super::*; #[test] fn sines_are_sin1() { for i in -4000..4000 { let x = i as f32 * 0.00317; let mut v = [x]; sines(&mut v); assert!((v[0] - sin1(x)).abs() < 2e-5, "{x}: {} {}", v[0], sin1(x)); } } }

// One common device-callback deadline travels with every worker. External
// plugins may consume only the remaining budget, not a new period per slot.
thread_local! {static AUDIO_DEADLINE:std::cell::Cell<Option<std::time::Instant>>=const{std::cell::Cell::new(None)};}
pub fn set_audio_deadline(deadline:Option<std::time::Instant>){AUDIO_DEADLINE.with(|t|t.set(deadline));}
pub fn audio_deadline()->Option<std::time::Instant>{AUDIO_DEADLINE.with(|t|t.get())}
