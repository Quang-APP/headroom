//! Recorded sound.
use crate::util::*;

#[derive(Default, Clone)]
pub struct Sample { pub sr: f32, pub l: Vec<f32>, /// Empty for a mono sound.
    pub r: Vec<f32>, /// Start and end of the part that repeats while a key is held.
    pub lp: Option<(u32, u32)>, pub root: Option<u8>, /// Quarter notes a minute, when the file says so or it was worked out.
    pub tempo: Option<f32>, /// The same sound in 16 bits, both sides together: half the memory, for big sets. `l` and `r` are empty then.
    pub small: Vec<[i16; 2]> }
impl Sample {
    pub fn len(&self) -> usize { if self.small.is_empty() { self.l.len() } else { self.small.len() } }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    /// Goes over to 16 bits.
    pub fn pack(&mut self) { if self.l.is_empty() { return; } let q = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16; self.small = self.l.iter().zip(self.right()).map(|(a, b)| [q(*a), q(*b)]).collect(); self.l = vec![]; self.r = vec![]; }
    pub fn secs(&self) -> f32 { self.len() as f32 / self.sr.max(1.0) }
    pub fn right(&self) -> &[f32] { if self.r.is_empty() { &self.l } else { &self.r } }
    #[inline] fn tap(v: &[f32], i: isize) -> f32 { if i < 0 || i as usize >= v.len() { 0.0 } else { v[i as usize] } }
    /// Between two frames. Good for notes near their own pitch.
    #[inline] pub fn at(&self, p: f64) -> [f32; 2] {
        let i = p.floor(); let f = (p - i) as f32; let i = i as isize;
        if !self.small.is_empty() {
            let s = &self.small;
            // Preserve the same zero-padded interpolation as float samples at
            // the beginning/end. The interior fast path remains unchanged.
            if i >= 1 && i as usize + 2 < s.len() {
                let s = &s[i as usize - 1..i as usize + 3];
                let g = |c: usize| hermite(s[0][c] as f32, s[1][c] as f32, s[2][c] as f32, s[3][c] as f32, f) * (1.0 / 32767.0);
                return [g(0), g(1)];
            }
            let g = |c: usize| {
                let tap = |k: isize| s.get(k as usize).map_or(0.0, |v| v[c] as f32);
                hermite(tap(i - 1), tap(i), tap(i + 1), tap(i + 2), f) * (1.0 / 32767.0)
            };
            return [g(0), g(1)];
        }
        let g = |v: &[f32]| if i >= 1 && (i as usize) + 2 < v.len() { let s = &v[i as usize - 1..i as usize + 3]; hermite(s[0], s[1], s[2], s[3], f) } else { hermite(Self::tap(v, i - 1), Self::tap(v, i), Self::tap(v, i + 1), Self::tap(v, i + 2), f) };
        let a = g(&self.l); [a, if self.r.is_empty() { a } else { g(&self.r) }]
    }
    /// The same with sixteen neighbours, for notes far from it: no whistling when played high.
    #[inline] pub fn sinc(&self, p: f64, step: f32) -> [f32; 2] {
        let t = sinc(); let i = p.floor(); let f = (p - i) as f32; let i = i as isize;
        let cut = if step > 1.02 { ((step - 1.0) * 3.0) as usize + 1 } else { 0 }.min(CUTS - 1); let q = f * PHASES as f32; let k = (q as usize).min(PHASES - 1); let h = q - k as f32;
        let (a, b) = (&t[cut][k], &t[cut][k + 1]); let (mut x, mut y) = (0.0, 0.0);
        let st = i - 7;
        if !self.small.is_empty() {
            if st >= 0 && st as usize + 16 <= self.small.len() {
                let s = &self.small[st as usize..st as usize + 16];
                for j in 0..16 { let w = a[j] + (b[j] - a[j]) * h; x += s[j][0] as f32 * w; y += s[j][1] as f32 * w; }
            } else {
                // The kernel can partially overlap the recording. Padding
                // missing taps with zero avoids chopping valid edge audio.
                for j in 0..16 {
                    if let Some(s) = self.small.get((st + j as isize) as usize) {
                        let w = a[j] + (b[j] - a[j]) * h;
                        x += s[0] as f32 * w; y += s[1] as f32 * w;
                    }
                }
            }
            return [x * (1.0 / 32767.0), y * (1.0 / 32767.0)];
        }
        let mono = self.r.is_empty();
        if st >= 0 && st as usize + 16 <= self.l.len() { let st = st as usize; let s = &self.l[st..st + 16]; for j in 0..16 { let w = a[j] + (b[j] - a[j]) * h; x += s[j] * w; } if !mono { let s = &self.r[st..st + 16]; for j in 0..16 { let w = a[j] + (b[j] - a[j]) * h; y += s[j] * w; } } }
        else { for j in 0..16 { let w = a[j] + (b[j] - a[j]) * h; x += Self::tap(&self.l, st + j as isize) * w; if !mono { y += Self::tap(&self.r, st + j as isize) * w; } } }
        [x, if mono { x } else { y }]
    }
    /// Loudest frame.
    pub fn peak(&self) -> f32 { self.l.iter().chain(&self.r).fold(0.0f32, |a, b| a.max(b.abs())) }
    /// Low and high points for drawing, `n` columns between two frames.
    pub fn shape(&self, from: f64, to: f64, n: usize) -> Vec<(f32, f32)> {
        let w = (to - from) / n as f64;
        (0..n).map(|i| { let a = (from + i as f64 * w).max(0.0) as usize; let b = ((from + (i + 1) as f64 * w) as usize).max(a + 1).min(self.l.len()); if a >= b { return (0.0, 0.0); } let step = ((b - a) / 256).max(1); let (mut lo, mut hi) = (0.0f32, 0.0f32); let mut k = a; while k < b { let v = if self.r.is_empty() { self.l[k] } else { (self.l[k] + self.r[k]) * 0.5 }; lo = lo.min(v); hi = hi.max(v); k += step; } (lo, hi) }).collect()
    }
    /// Where hits begin, in frames: for slicing and for finding the beat.
    pub fn onsets(&self, sense: f32) -> Vec<usize> {
        let hop = (self.sr * 0.005) as usize; if hop == 0 || self.l.len() < hop * 8 { return vec![0]; }
        let r = self.right(); let mut prev = [0.0f32; 3]; let mut flux = vec![]; let mut f = [crate::filter::One::default(); 2]; let (a, b) = (crate::filter::one(250.0, self.sr), crate::filter::one(3000.0, self.sr));
        for c in 0..self.l.len() / hop { let mut e = [0.0f32; 3]; for i in c * hop..(c + 1) * hop { let x = self.l[i] + r[i]; let lo = f[0].lp(a, x); let m = f[1].lp(b, x); e[0] += lo * lo; e[1] += (m - lo) * (m - lo); e[2] += (x - m) * (x - m); } let mut s = 0.0; for k in 0..3 { let v = (1.0 + 600.0 * (e[k] / hop as f32).sqrt()).ln(); s += (v - prev[k]).max(0.0); prev[k] = v; } flux.push(s); }
        let mean = flux.iter().sum::<f32>() / flux.len() as f32; let mut out = vec![]; let mut last = -100isize;
        for i in 0..flux.len() { let lo = i.saturating_sub(12); let hi = (i + 12).min(flux.len()); let local = flux[lo..hi].iter().sum::<f32>() / (hi - lo) as f32; let top = flux[i.saturating_sub(3)..(i + 4).min(flux.len())].iter().fold(0.0f32, |a, b| a.max(*b)); if flux[i] >= top && flux[i] > local * (1.3 + 1.6 * (1.0 - sense)) + mean * (0.3 + 1.2 * (1.0 - sense)) && i as isize - last > 9 { out.push(i.saturating_sub(1) * hop); last = i as isize; } }
        if out.first().is_none_or(|f| *f > hop * 6) { out.insert(0, 0); } out
    }
    /// A guess at the tempo, for loops of a few beats.
    pub fn guess_tempo(&self) -> Option<f32> {
        if let Some(t) = self.tempo { return Some(t); } let s = self.secs(); if !(0.8..40.0).contains(&s) { return None; }
        // A loop is a whole number of beats long: 2, 4, 8, 16, 32.
        let mut best = None; for b in [2.0, 4.0, 8.0, 16.0, 32.0, 64.0] { let t = b * 60.0 / s; if (70.0..175.0).contains(&t) { let d = (t.log2() - 118f32.log2()).abs(); if best.is_none_or(|(_, e)| d < e) { best = Some((t, d)); } } }
        best.map(|b| b.0)
    }
    pub fn turned(&self) -> Sample { let mut s = self.clone(); s.l.reverse(); s.r.reverse(); s.lp = None; s }
}
const PHASES: usize = 64; const CUTS: usize = 10;
type Sinc = Vec<Vec<[f32; 16]>>;
fn sinc() -> &'static Sinc {
    static T: std::sync::OnceLock<Sinc> = std::sync::OnceLock::new();
    T.get_or_init(|| (0..CUTS).map(|c| { let cut = if c == 0 { 0.94 } else { 0.94 / (1.0 + c as f32 / 3.0) }; (0..=PHASES).map(|k| { let f = k as f32 / PHASES as f32; let mut o: [f32; 16] = std::array::from_fn(|j| { let x = j as f32 - 7.0 - f; let w = { let q = (x / 8.0).clamp(-1.0, 1.0); let a = std::f32::consts::PI * q; 0.42 + 0.5 * a.cos() + 0.08 * (2.0 * a).cos() }; let px = std::f32::consts::PI * x * cut; (if px.abs() < 1e-6 { 1.0 } else { px.sin() / px }) * w * cut }); let s: f32 = o.iter().sum(); for v in &mut o { *v /= s; } o }).collect() }).collect())
}
/// Works out the tables before the sound thread needs them.
pub fn warm() { sinc(); }
#[cfg(test)]
mod test {
    use super::*;
    #[test] fn reads_between() {
        let sr = 48000.0; let s = Sample { sr, l: (0..48000).map(|i| (i as f32 * 1000.0 / sr * std::f32::consts::TAU).sin()).collect(), ..Default::default() };
        let mut worst = 0.0f32; for i in 1000..2000 { let p = i as f64 * 1.37 + 0.21; let want = (p as f32 * 1000.0 / sr * std::f32::consts::TAU).sin(); worst = worst.max((s.sinc(p, 1.0)[0] - want).abs()).max((s.at(p)[0] - want).abs()); }
        assert!(worst < 0.01, "{worst}");
    }
    #[test] fn packed_reads_boundaries_like_float() {
        // Deliberately nonzero boundaries, both channels, fractional/retuned
        // reads, and samples shorter than the interpolation kernel.
        for n in [1, 3, 10, 32, 101] {
            let s = Sample { sr: 48000.0,
                l: (0..n).map(|i| 0.6 * (i as f32 * 0.13).cos()).collect(),
                r: (0..n).map(|i| -0.4 * (i as f32 * 0.1).cos()).collect(), ..Default::default() };
            let mut packed = s.clone(); packed.pack();
            for j in -32..(n as i32 * 4 + 32) {
                let p = j as f64 / 4.0;
                for (a,b) in [(s.at(p), packed.at(p)), (s.sinc(p, 0.63),packed.sinc(p, 0.63)),
                    (s.sinc(p, 1.75),packed.sinc(p, 1.75))] {
                    for c in 0..2 { assert!((a[c]-b[c]).abs() < 0.0001,
                        "packed edge n={n} p={p} c={c}: float={} packed={}", a[c],b[c]); }
                }
            }
        }
    }
    #[test] fn finds_hits() {
        let sr = 48000.0; let mut l = vec![0.0; 96000]; let mut r = Rng::new(1); for h in 0..8 { for i in 0..4000 { l[h * 12000 + i] = r.both() * (-(i as f32) / 900.0).exp(); } }
        let s = Sample { sr, l, ..Default::default() }; let o = s.onsets(0.5); assert_eq!(o.len(), 8, "{o:?}"); assert!(o.iter().enumerate().all(|(i, x)| (*x as i32 - i as i32 * 12000).abs() < 600)); assert_eq!(s.guess_tempo().unwrap().round(), 120.0);
    }
}
