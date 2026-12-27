//! Filters. The state variable one keeps its shape while its cutoff moves fast.
use super::util::*;
use std::f32::consts::PI;

#[derive(Clone, Copy, Default)]
pub struct Svf { a: f32, b: f32 }
#[derive(Clone, Copy, Default)]
pub struct SvfC { g: f32, k: f32, a1: f32, a2: f32, a3: f32 }
impl SvfC {
    /// `q` from 0.5 up.
    #[inline] pub fn new(hz: f32, q: f32, sr: f32) -> Self { let g = (PI * (hz / sr).clamp(1e-5, 0.49)).tan(); Self::from_g(g, 1.0 / q) }
    #[inline] pub fn damping(&self) -> f32 { self.k }
    #[inline] pub fn from_g(g: f32, k: f32) -> Self { let a1 = 1.0 / (1.0 + g * (g + k)); let a2 = g * a1; SvfC { g, k, a1, a2, a3: g * a2 } }
}
pub struct Out { pub lp: f32, pub bp: f32, pub hp: f32 }
impl Svf {
    #[inline] pub fn run(&mut self, c: &SvfC, x: f32) -> Out {
        let v3 = x - self.b; let v1 = c.a1 * self.a + c.a2 * v3; let v2 = self.b + c.a2 * self.a + c.a3 * v3;
        self.a = 2.0 * v1 - self.a; self.b = 2.0 * v2 - self.b;
        Out { lp: v2, bp: v1, hp: x - c.k * v1 - v2 }
    }
    #[inline] pub fn lp(&mut self, c: &SvfC, x: f32) -> f32 { self.run(c, x).lp }
    #[inline] pub fn hp(&mut self, c: &SvfC, x: f32) -> f32 { self.run(c, x).hp }
}

/// Four poles in a row with the feedback bent softly, the way transistor ladders do it.
#[derive(Clone, Copy, Default)]
pub struct Ladder { s: [f32; 4] }
impl Ladder {
    /// `g` = tan(pi f / sr), `k` 0 to 4.
    #[inline] pub fn run(&mut self, g: f32, k: f32, x: f32) -> f32 {
        let gg = g / (1.0 + g);
        let mut s = 0.0;
        for i in 0..4 { s = s * gg + self.s[i] / (1.0 + g); }
        let g4 = gg * gg * gg * gg;
        // Solve the loop, then bend what goes in.
        let y = (g4 * x + s) / (1.0 + k * g4);
        let mut u = tanh(x * (1.0 + k * 0.25) - k * y);
        for i in 0..4 { let v = (u - self.s[i]) * gg; let o = v + self.s[i]; self.s[i] = o + v; u = o; }
        u
    }
}

#[derive(Clone, Copy, Default)]
pub struct One { z: f32 }
impl One {
    #[inline] pub fn lp(&mut self, a: f32, x: f32) -> f32 { self.z += (x - self.z) * a; self.z }
    #[inline] pub fn hp(&mut self, a: f32, x: f32) -> f32 { self.z += (x - self.z) * a; x - self.z }
}
#[inline] pub fn one(hz: f32, sr: f32) -> f32 { 1.0 - (-2.0 * PI * (hz / sr).min(0.49)).exp() }

/// Two poles and two zeros, for the equalizer.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Bq { pub b: [f64; 3], pub a: [f64; 2] }
#[derive(Clone, Copy, Default)]
pub struct BqS { x: [f64; 2], y: [f64; 2] }
impl BqS {
    #[inline] pub fn run(&mut self, c: &Bq, x: f32) -> f32 {
        let x = x as f64;
        let y = c.b[0] * x + c.b[1] * self.x[0] + c.b[2] * self.x[1] - c.a[0] * self.y[0] - c.a[1] * self.y[1];
        self.x = [x, self.x[0]]; self.y = [y, self.y[0]];
        y as f32
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape { Bell, LowShelf, HighShelf, LowCut, HighCut, Notch, Band }
impl Bq {
    pub const FLAT: Bq = Bq { b: [1.0, 0.0, 0.0], a: [0.0, 0.0] };
    pub fn new(s: Shape, hz: f32, q: f32, gain_db: f32, sr: f32) -> Bq {
        let (hz, q, sr) = ((hz as f64).min(sr as f64 * 0.49), q.max(0.05) as f64, sr as f64);
        let w = std::f64::consts::TAU * hz / sr; let (sn, cs) = w.sin_cos(); let al = sn / (2.0 * q);
        let a = 10f64.powf(gain_db as f64 / 40.0);
        let (b, d) = match s {
            // A bell that keeps its width near the top of the range (after Orfanidis: the gain at half the rate is matched).
            Shape::Bell => return bell(w, q, gain_db as f64),
            Shape::LowShelf => { let r = 2.0 * a.sqrt() * al; ([a * ((a + 1.0) - (a - 1.0) * cs + r), 2.0 * a * ((a - 1.0) - (a + 1.0) * cs), a * ((a + 1.0) - (a - 1.0) * cs - r)], [(a + 1.0) + (a - 1.0) * cs + r, -2.0 * ((a - 1.0) + (a + 1.0) * cs), (a + 1.0) + (a - 1.0) * cs - r]) }
            Shape::HighShelf => { let r = 2.0 * a.sqrt() * al; ([a * ((a + 1.0) + (a - 1.0) * cs + r), -2.0 * a * ((a - 1.0) + (a + 1.0) * cs), a * ((a + 1.0) + (a - 1.0) * cs - r)], [(a + 1.0) - (a - 1.0) * cs + r, 2.0 * ((a - 1.0) - (a + 1.0) * cs), (a + 1.0) - (a - 1.0) * cs - r]) }
            Shape::LowCut => ([(1.0 + cs) / 2.0, -(1.0 + cs), (1.0 + cs) / 2.0], [1.0 + al, -2.0 * cs, 1.0 - al]),
            Shape::HighCut => ([(1.0 - cs) / 2.0, 1.0 - cs, (1.0 - cs) / 2.0], [1.0 + al, -2.0 * cs, 1.0 - al]),
            Shape::Notch => ([1.0, -2.0 * cs, 1.0], [1.0 + al, -2.0 * cs, 1.0 - al]),
            Shape::Band => ([al, 0.0, -al], [1.0 + al, -2.0 * cs, 1.0 - al]),
        };
        Bq { b: [b[0] / d[0], b[1] / d[0], b[2] / d[0]], a: [d[1] / d[0], d[2] / d[0]] }
    }
    /// How much it lets through at `hz`, in dB.
    pub fn at(&self, hz: f32, sr: f32) -> f32 {
        let w = std::f64::consts::TAU * hz as f64 / sr as f64;
        let (s1, c1) = w.sin_cos(); let (s2, c2) = (2.0 * w).sin_cos();
        let n = (self.b[0] + self.b[1] * c1 + self.b[2] * c2).powi(2) + (self.b[1] * s1 + self.b[2] * s2).powi(2);
        let d = (1.0 + self.a[0] * c1 + self.a[1] * c2).powi(2) + (self.a[0] * s1 + self.a[1] * s2).powi(2);
        (10.0 * (n / d).max(1e-20).log10()) as f32
    }
}
fn bell(w0: f64, q: f64, db: f64) -> Bq {
    if db.abs() < 1e-3 { return Bq::FLAT; }
    let pi = std::f64::consts::PI;
    let g = 10f64.powf(db / 20.0); let gb = 10f64.powf(db / 40.0);
    // Edges of the bell where it has half its dB.
    let dw = 2.0 * ((w0 / 2.0).tan()).atan().min(pi * 0.98) / q * gb.max(1.0 / gb).sqrt().min(1.0);
    let dw = dw.min(pi * 0.95);
    let f = (g * g - gb * gb).abs(); let g00 = (g * g - 1.0).abs(); let f00 = (gb * gb - 1.0).abs();
    let num = (w0 * w0 - pi * pi).powi(2) + g * g / 1.0 * f00 * pi * pi * dw * dw / f;
    let den = (w0 * w0 - pi * pi).powi(2) + f00 * pi * pi * dw * dw / f;
    let g1 = (num / den).sqrt();
    let g01 = (g * g - g1).abs(); let g11 = (g * g - g1 * g1).abs(); let f01 = (gb * gb - g1).abs(); let f11 = (gb * gb - g1 * g1).abs();
    let w2 = (g11 / g00).sqrt() * (w0 / 2.0).tan().powi(2);
    let dww = (1.0 + (f00 / f11).sqrt() * w2) * (dw / 2.0).tan();
    let c = f11 * dww * dww - 2.0 * w2 * (f01 - (f00 * f11).sqrt());
    let d = 2.0 * w2 * (g01 - (g00 * g11).sqrt());
    let a = ((c + d) / f).max(0.0).sqrt(); let b = ((g * g * c + gb * gb * d) / f).max(0.0).sqrt();
    let n = 1.0 + w2 + a;
    Bq { b: [(g1 + w2 + b) / n, -2.0 * (g1 - w2) / n, (g1 - b + w2) / n], a: [-2.0 * (1.0 - w2) / n, (1.0 + w2 - a) / n] }
}

#[cfg(test)]
mod test {
    use super::*;
    #[test] fn bells() {
        for hz in [40.0, 200.0, 1000.0, 5000.0, 12000.0] { for g in [-18.0, -6.0, 3.0, 12.0] { for q in [0.4, 1.0, 6.0] {
            let b = Bq::new(Shape::Bell, hz, q, g, 48000.0);
            assert!((b.at(hz, 48000.0) - g).abs() < 0.1, "{hz} {g} {q}: {}", b.at(hz, 48000.0));
            assert!(b.at(1.0, 48000.0).abs() < 0.5, "low {hz} {g} {q} {}", b.at(1.0, 48000.0));
            assert!(b.a[1].abs() < 1.0);
        } } }
        let c = Bq::new(Shape::LowCut, 100.0, 0.707, 0.0, 48000.0);
        assert!((c.at(100.0, 48000.0) + 3.0).abs() < 0.1 && c.at(25.0, 48000.0) < -23.0);
        let s = Bq::new(Shape::HighShelf, 4000.0, 0.7, 6.0, 48000.0);
        assert!((s.at(20000.0, 48000.0) - 6.0).abs() < 0.4 && s.at(50.0, 48000.0).abs() < 0.1);
    }
    #[test] fn ladder_holds() {
        let mut l = Ladder::default(); let mut peak = 0.0f32; let mut r = Rng::new(3);
        for i in 0..96000 { let g = (std::f32::consts::PI * (200.0 + 9000.0 * (i as f32 / 96000.0)) / 48000.0).tan(); peak = peak.max(l.run(g, 4.2, r.both()).abs()); }
        assert!(peak.is_finite() && peak < 2.0, "{peak}");
    }
}
