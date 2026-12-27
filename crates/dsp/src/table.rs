//! Wave tables: waves that change shape along a second axis. They are worked out from their harmonics when first
//! needed, once for every half octave, so that high notes never fold back into the sound.
use super::util::*;
use realfft::{RealFftPlanner, num_complex::Complex32 as C};
use std::{f32::consts::{PI, TAU}, sync::OnceLock};

pub const FRAMES: usize = 32;
const TOP: usize = 1024;
const LEVELS: usize = 20;

/// Every frame has a neighbour from its other end before it and three after it, so that reading never has to wrap.
pub struct Level { size: usize, step: usize, d: Vec<f32> }
pub struct Table { levels: Vec<Level> }

pub const NAMES: &[&str] = &["Basic shapes", "Saw to square", "Pulse width", "Sine to saw", "Soft organ", "Harmonic sweep", "Vowels", "Choir", "Bells", "Digital", "Bright glass", "Metal", "Folded sine", "Sync sweep", "Growl", "Reese", "Hollow", "Strings", "Plucked", "Noise bands", "Chip", "Electric piano", "Formant slide", "Odd stack"];

fn saw(n: usize) -> f32 { 2.0 / (PI * n as f32) }
fn formant(h: f32, base: f32, f: &[(f32, f32, f32)]) -> f32 { f.iter().map(|&(hz, w, a)| { let d = (h * base - hz) / w; a * (-0.5 * d * d).exp() }).sum() }
const VOWEL: [[(f32, f32, f32); 4]; 5] = [
    [(730., 90., 1.0), (1090., 110., 0.6), (2440., 170., 0.28), (3400., 250., 0.12)], [(530., 80., 1.0), (1840., 120., 0.5), (2480., 170., 0.3), (3500., 250., 0.12)],
    [(270., 60., 1.0), (2290., 130., 0.42), (3010., 180., 0.3), (3700., 260., 0.1)], [(570., 80., 1.0), (840., 90., 0.7), (2410., 160., 0.14), (3300., 250., 0.07)],
    [(300., 60., 1.0), (870., 90., 0.42), (2240., 160., 0.08), (3200., 250., 0.05)]];

/// The harmonics of frame `x` (0 to 1) of table `t`: strength and place (in turns).
fn spec(t: usize, x: f32, out: &mut [(f32, f32)]) {
    let mut r = Rng::new(77 + t as u32);
    let bump = |v: f32, c: f32, w: f32| (-0.5 * ((v - c) / w).powi(2)).exp();
    // Hash of a harmonic that stays the same from frame to frame.
    let len = out.len();
    let rnd: Vec<f32> = (0..len * 2).map(|_| r.unit()).collect();
    for (i, o) in out.iter_mut().enumerate().skip(1) {
        let n = i as f32; let odd = i % 2 == 1;
        *o = match t {
            0 => { // sine, triangle, saw, square
                let s = if i == 1 { 1.0 } else { 0.0 }; let tri = if odd { 8.0 / (PI * PI * n * n) * if i % 4 == 1 { 1.0 } else { -1.0 } } else { 0.0 }; let sq = if odd { 4.0 / (PI * n) } else { 0.0 };
                let sh = [s, tri, saw(i), sq]; let q = x * 3.0; let k = (q as usize).min(2); let f = q - k as f32; let v = lerp(sh[k], sh[k + 1], f); (v, 0.0) }
            1 => (if odd { lerp(saw(i), 4.0 / (PI * n), x) } else { saw(i) * (1.0 - x) }, 0.0),
            2 => { let w = 0.5 - x * 0.46; (4.0 / (PI * n) * (PI * n * w).sin(), 0.25) }
            3 => (saw(i) * (-(n - 1.0) * (1.0 - x).powi(2) * 3.0).exp() * PI / 2.0, 0.0),
            4 => { let d = [1, 2, 3, 4, 6, 8, 10, 12, 16]; match d.iter().position(|&k| k == i) { Some(k) => { let amt = [1.0, 0.8, 0.55, 0.6, 0.35, 0.45, 0.2, 0.18, 0.25][k]; (amt * bump(k as f32, x * 8.0, 1.3 + 2.0 * (1.0 - x)) + if i == 1 { 0.5 } else { 0.0 }, 0.0) } None => (0.0, 0.0) } }
            5 => { let c = 1.0 + x * x * 46.0; (bump(n, c, 1.2 + c * 0.07) + if i == 1 { 0.5 } else { 0.0 }, 0.0) }
            6 => { let q = x * 4.0; let k = (q as usize).min(3); let f = q - k as f32; let v = lerp(formant(n, 110.0, &VOWEL[k]), formant(n, 110.0, &VOWEL[k + 1]), f); (v * (0.3 + 1.2 / n.sqrt()), 0.0) }
            7 => { let q = x * 4.0; let k = (q as usize).min(3); let f = q - k as f32; let v = lerp(formant(n, 160.0, &VOWEL[k]), formant(n, 160.0, &VOWEL[k + 1]), f); ((v + 0.12 / n) * (0.4 + 0.6 * rnd[i]), rnd[i + len]) }
            8 => { let near = [1.0f32, 2.76, 5.4, 8.93, 13.34, 18.6].iter().enumerate().map(|(k, h)| bump(n, h * (1.0 + x * 0.7), 0.45) / (1.0 + k as f32 * (1.0 - x * 0.7))).sum::<f32>(); (near, rnd[i]) }
            9 => { let v = if ((n * (1.0 + x * 7.0)) as i32) & 3 == 0 { 1.0 } else { 0.25 }; (v / n.powf(0.85), if (i * 7) & 4 == 0 { 0.0 } else { 0.5 }) }
            10 => { let v = (0.5 + 0.5 * (n * (0.35 + x * 1.8)).cos()).powi(3); (v / n.powf(0.62) * (-n * 0.006).exp(), n * n * 0.013 * x) }
            11 => { let v = rnd[i].powi(2) * bump((n + 1.0).log2(), 1.0 + x * 5.0, 1.3); (v + if i == 1 { 0.25 } else { 0.0 }, rnd[i + len]) }
            13 | 12 | 14 | 20 | 21 => (0.0, 0.0),
            15 => (saw(i) * (0.35 + 0.65 * (0.5 + 0.5 * (n * x * PI * 1.5 + rnd[i] * 1.5).cos())), n * rnd[i] * x * 0.05),
            16 => (if odd { 1.0 / n.powf(1.6 - x * 0.9) } else { 0.03 / n }, 0.0),
            17 => (saw(i) * (0.45 + 0.55 * rnd[i]) * (1.0 + 2.2 * bump(n, 4.0 + x * 9.0, 2.0)), rnd[i + len] * 0.6),
            18 => { let pos = 0.08 + x * 0.42; ((PI * n * pos).sin() / n.powf(1.15) * (1.0 + 0.4 * rnd[i]), 0.0) }
            19 => { let c = 3.0 + x * 5.5; (rnd[i] * bump((n + 1.0).log2(), c, 0.6) + if i == 1 { 0.3 } else { 0.0 }, rnd[i + len]) }
            22 => { let f = [(250.0 + x * 900.0, 80.0, 1.0), (900.0 + x * 1900.0, 140.0, 0.7), (2600.0 + x * 1200.0, 220.0, 0.35)]; (formant(n, 98.0, &f) + 0.15 / n, 0.0) }
            _ => (if (i - 1).is_multiple_of(4) || i == 3 { 1.0 / n.powf(1.0 - x * 0.45) } else { 0.25 * x / n }, 0.0),
        };
    }
}
/// Tables that are easier to say as a wave.
fn shape(t: usize, x: f32, p: f32) -> Option<f32> {
    Some(match t {
        12 => ((1.0 + x * 5.0) * (p * TAU).sin() * PI * 0.5).sin(),
        13 => { let q = p * (1.0 + x * 5.0); let f = q - q.floor(); let w = 1.0 - ((p - 0.94) / 0.06).clamp(0.0, 1.0); (f * 2.0 - 1.0) * w }
        14 => { let m = (p * TAU).sin() + 0.6 * (p * TAU * 2.0 + x * 3.0).sin(); (m * (1.2 + x * 6.0) + (p * TAU * 3.0).sin() * x * 2.0).sin() * (1.0 - 0.25 * x) + 0.4 * (p * TAU).sin() }
        20 => { let n = 4.0 + ((1.0 - x) * 12.0).round(); let s = if p < 0.25 { p * 4.0 } else if p < 0.75 { 2.0 - p * 4.0 } else { p * 4.0 - 4.0 }; let q = if p < 0.5 - x * 0.375 { 1.0 } else { -1.0 }; lerp((s * n).round() / n, q, x) }
        21 => ((p * TAU) + (x * 2.6 + 0.2) * (p * TAU).sin() + x * 0.5 * (p * TAU * 7.0).sin()).sin(),
        _ => return None,
    })
}

fn build(t: usize) -> Table {
    let mut plan = RealFftPlanner::<f32>::new();
    let mut harm = vec![vec![C::new(0.0, 0.0); TOP + 1]; FRAMES];
    let mut spec_ = vec![(0.0, 0.0); TOP];
    for (f, h) in harm.iter_mut().enumerate() {
        let x = f as f32 / (FRAMES - 1) as f32;
        if shape(t, x, 0.0).is_some() {
            // Draw it finely, then keep the harmonics.
            let n = 8192; let fft = plan.plan_fft_forward(n);
            let mut a: Vec<f32> = (0..n).map(|i| shape(t, x, i as f32 / n as f32).unwrap()).collect();
            let mut b = fft.make_output_vec(); fft.process(&mut a, &mut b).unwrap();
            for i in 1..TOP { h[i] = b[i] / n as f32; }
        } else {
            spec(t, x, &mut spec_);
            for i in 1..TOP { let (a, ph) = spec_[i]; h[i] = C::from_polar(a * 0.5, ph * TAU - PI / 2.0); }
        }
        // The same loudness for every frame, kept within bounds.
        let e: f32 = h.iter().map(|c| c.norm_sqr() * 2.0).sum::<f32>().sqrt().max(1e-6);
        let k = 0.5 / e; for c in h.iter_mut() { *c *= k; }
    }
    let levels = (0..LEVELS).map(|l| {
        let top = (TOP as f32 * 2f32.powf(-(l as f32) / 2.0)) as usize;
        let size = (top * 4).next_power_of_two().clamp(256, 2048);
        let fft = plan.plan_fft_inverse(size);
        let mut d = Vec::with_capacity((size + 4) * FRAMES);
        for h in &harm {
            let mut b = vec![C::new(0.0, 0.0); size / 2 + 1];
            for i in 1..top.min(size / 2) { b[i] = h[i]; }
            let mut o = fft.make_output_vec(); fft.process(&mut b, &mut o).unwrap(); d.push(o[size - 1]); d.extend_from_slice(&o); d.extend_from_slice(&o[..3]);
        }
        Level { size, step: size + 4, d }
    }).collect();
    Table { levels }
}
static BANK: [OnceLock<Table>; NAMES.len()] = [const { OnceLock::new() }; NAMES.len()];
/// Works the table out if need be. Not for the sound thread.
pub fn get(t: usize) -> &'static Table { let t = t.min(NAMES.len() - 1); BANK[t].get_or_init(|| build(t)) }
/// Only if it is there already.
pub fn ready(t: usize) -> Option<&'static Table> { BANK[t.min(NAMES.len() - 1)].get() }

pub struct Cut<'a> { a: &'a [f32], b: &'a [f32], k: f32, size: f32 }
impl Table {
    /// Two neighbouring frames of the level that fits a note moving `inc` turns a frame.
    #[inline] pub fn cut(&self, pos: f32, inc: f32) -> Cut<'_> {
        let l = (2.0 * (inc.abs() * TOP as f32 * 2.0).max(1e-6).log2()).ceil().clamp(0.0, LEVELS as f32 - 1.0) as usize;
        let l = &self.levels[l];
        let q = pos.clamp(0.0, 1.0) * (FRAMES - 1) as f32; let f = (q as usize).min(FRAMES - 2);
        Cut { a: &l.d[f * l.step..(f + 1) * l.step], b: &l.d[(f + 1) * l.step..(f + 2) * l.step], k: q - f as f32, size: l.size as f32 }
    }
}
impl Cut<'_> {
    /// `p` in turns, 0 to 1.
    #[inline(always)] pub fn at(&self, p: f32) -> f32 {
        let x = p.clamp(0.0, 1.0) * self.size; let i = x as usize; let f = x - i as f32;
        let rd = |t: &[f32]| { let t = &t[i..i + 4]; hermite(t[0], t[1], t[2], t[3], f) };
        let a = rd(self.a); if self.k == 0.0 { return a; } lerp(a, rd(self.b), self.k)
    }
    /// The same for many places at once, four at a time.
    #[cfg(target_arch = "x86_64")]
    #[inline] pub fn fill(&self, p: &[f32], y: &mut [f32]) {
        use std::arch::x86_64::*; let n = p.len().min(y.len()); let w = n / 4 * 4; let last = self.a.len() - 4; let two = self.k != 0.0; assert!(self.b.len() == self.a.len());
        // Safety: SSE2 is part of every x86-64, and every place read is held at `last` or before.
        unsafe {
            let (size, k, half, th, th2, zero, one) = (_mm_set1_ps(self.size), _mm_set1_ps(self.k), _mm_set1_ps(0.5), _mm_set1_ps(1.5), _mm_set1_ps(2.5), _mm_setzero_ps(), _mm_set1_ps(1.0));
            let mut at = 0; while at < w {
                let x = _mm_mul_ps(_mm_min_ps(_mm_max_ps(_mm_loadu_ps(p.as_ptr().add(at)), zero), one), size); let i = _mm_cvttps_epi32(x); let f = _mm_sub_ps(x, _mm_cvtepi32_ps(i)); let mut ix = [0i32; 4]; _mm_storeu_si128(ix.as_mut_ptr() as *mut __m128i, i);
                let rd = |t: *const f32| { let mut r: [__m128; 4] = std::array::from_fn(|q| _mm_loadu_ps(t.add((ix[q] as usize).min(last)))); let [ref mut a, ref mut b, ref mut c, ref mut d] = r; _MM_TRANSPOSE4_PS(a, b, c, d); let (a, b, c, d) = (*a, *b, *c, *d);
                    let c1 = _mm_mul_ps(half, _mm_sub_ps(c, a)); let c2 = _mm_sub_ps(_mm_add_ps(_mm_sub_ps(a, _mm_mul_ps(th2, b)), _mm_add_ps(c, c)), _mm_mul_ps(half, d)); let c3 = _mm_add_ps(_mm_mul_ps(half, _mm_sub_ps(d, a)), _mm_mul_ps(th, _mm_sub_ps(b, c))); _mm_add_ps(_mm_mul_ps(_mm_add_ps(_mm_mul_ps(_mm_add_ps(_mm_mul_ps(c3, f), c2), f), c1), f), b) };
                let mut o = rd(self.a.as_ptr()); if two { let z = rd(self.b.as_ptr()); o = _mm_add_ps(o, _mm_mul_ps(_mm_sub_ps(z, o), k)); } _mm_storeu_ps(y.as_mut_ptr().add(at), o); at += 4;
            }
        }
        for i in w..n { y[i] = self.at(p[i]); }
    }
    #[cfg(not(target_arch = "x86_64"))]
    #[inline] pub fn fill(&self, p: &[f32], y: &mut [f32]) { for (p, y) in p.iter().zip(y) { *y = self.at(*p); } }
}
/// One turn of a wave, for the screen.
pub fn picture(t: usize, pos: f32, n: usize) -> Vec<f32> { let c = get(t).cut(pos, 0.002); (0..n).map(|i| c.at(i as f32 / n as f32 % 1.0)).collect() }

#[cfg(test)]
mod test {
    use super::*;
    #[test] fn all_tables() {
        for t in 0..NAMES.len() { let tb = get(t); for l in &tb.levels { for f in l.d.chunks(l.step).map(|f| &f[1..=l.size]) {
            let rms = (f.iter().map(|x| x * x).sum::<f32>() / f.len() as f32).sqrt(); let peak = f.iter().fold(0.0f32, |a, b| a.max(b.abs()));
            assert!(peak < 6.0 && rms.is_finite(), "{} peak {peak} rms {rms}", NAMES[t]);
        } } }
    }
}
