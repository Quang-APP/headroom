use crate::{env::*, filter::*, fx::{Mix, blend}, util::*, *};
use Curve::*;

pub const REVERB: &[P] = &[
    p("size", "Size", 0.0, 1.0, 0.55, Lin, Unit::Pct, "From a closet to a cathedral."),
    p("decay", "Decay", 0.1, 30.0, 2.2, Exp, Unit::Secs, "How long the tail lasts. Fast songs want short ones."),
    p("pre", "Pre-delay", 0.0, 0.25, 0.012, Pow(2.0), Unit::Secs, "A gap before the room answers. It keeps the sound itself clear and up front."),
    p("damp", "Soften highs", 500.0, 20000.0, 6500.0, Exp, Unit::Hz, "Highs above this die away sooner, as in a room with curtains."),
    p("low", "Cut lows", 20.0, 1000.0, 180.0, Exp, Unit::Hz, "Keeps bass out of the room. Almost every mix gets clearer with this."),
    p("diff", "Smoothness", 0.0, 1.0, 0.75, Lin, Unit::Pct, "Low lets you hear single echoes, high is a cloud."),
    p("mod", "Shimmer", 0.0, 1.0, 0.3, Lin, Unit::Pct, "Slow movement in the tail, so it never sounds metallic."),
    p("early", "First echoes", 0.0, 1.0, 0.4, Lin, Unit::Pct, "The first bounces off the walls. They tell the ear how near you are."),
    p("width", "Width", 0.0, 1.0, 1.0, Lin, Unit::Pct, "How far it reaches to the sides."),
    p("duck", "Step aside", 0.0, 1.0, 0.0, Lin, Unit::Pct, "The tail goes down while the sound plays and comes back in the gaps."),
    p("mix", "Mix", 0.0, 1.0, 0.25, Lin, Unit::Pct, "How much room. 100% on a send track."),
];
#[derive(Clone)] struct All { l: Line }
impl All {
    /// `d` has to be longer than the run.
    #[inline] fn run(&mut self, d: f32, g: f32, x: &mut [f32]) { let n = x.len(); let i = d as usize; let f = d - i as f32; let mut t = [0.0f32; RUN + 1]; self.l.span(i, &mut t[..n + 1]); let mut v = [0.0f32; RUN]; for k in 0..n { let y = t[k + 1] + (t[k] - t[k + 1]) * f; let w = x[k] - g * y; v[k] = w; x[k] = y + g * w; } self.l.push(&v[..n]); }
}
const N: usize = 16;
/// The heart of the reverb: sixteen lines that feed each other.
pub struct Hall { sr: f32, lines: Vec<Line>, lp: [One; N], lfo: [f32; N], inc: [f32; N], len: [f32; N], g: [f32; N], diff: [Vec<All>; 2], size: f32, pub decay: f32, pub damp: f32, pub modd: f32, pub smooth: f32 }
const PR: [f32; N] = [1531., 1789., 2053., 2287., 2549., 2803., 3061., 3319., 3581., 3847., 4099., 4357., 4621., 4889., 5147., 5407.];
const DF: [[f32; 5]; 2] = [[151., 233., 379., 547., 811.], [163., 251., 367., 571., 787.]];
impl Hall {
    pub fn new(sr: f32) -> Self { let k = sr / 48000.0; let mut r = Rng::new(12); Hall { sr, lines: PR.iter().map(|n| Line::new((n * k * 1.7) as usize + 200)).collect(), lp: Default::default(), lfo: std::array::from_fn(|i| i as f32 / N as f32), inc: std::array::from_fn(|_| (0.18 + r.unit() * 0.75) / sr), len: PR, g: [0.0; N], diff: std::array::from_fn(|c| DF[c].iter().map(|n| All { l: Line::new((n * k * 1.5) as usize + 40) }).collect()), size: 0.55, decay: 2.2, damp: 6500.0, modd: 0.3, smooth: 0.75 } }
    pub fn size(&mut self, s: f32) { self.size = s; self.fit(); }
    pub fn fit(&mut self) { let k = self.sr / 48000.0 * (0.16 + self.size * 1.5); for i in 0..N { self.len[i] = (PR[i] * k).max(40.0); self.g[i] = 10f32.powf(-3.0 * self.len[i] / self.sr / self.decay.max(0.05)); } }
    pub fn clear(&mut self) { for l in &mut self.lines { l.clear(); } for d in &mut self.diff { for a in d { a.l.clear(); } } self.lp = Default::default(); }
    /// Turns the sound into its echoes.
    pub fn run(&mut self, l: &mut [f32], r: &mut [f32]) { for (a, b) in l.chunks_mut(RUN).zip(r.chunks_mut(RUN)) { self.some(a, b); } }
    fn some(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len(); let a = one(self.damp, self.sr); let depth = self.modd * self.modd * self.sr * 0.00042; let gd = self.smooth * 0.68; let sz = self.sr / 48000.0 * (0.5 + self.size * 0.9);
        for (i, d) in self.diff[0].iter_mut().enumerate() { d.run((DF[0][i] * sz).max(RUN as f32 + 2.0), gd, l); } for (i, d) in self.diff[1].iter_mut().enumerate() { d.run((DF[1][i] * sz).max(RUN as f32 + 2.0), gd, r); }
        let mut s = [[0.0f32; RUN]; N]; let mut t = [0.0f32; RUN + 8];
        for i in 0..N {
            let at = |p: f32| self.len[i] + depth * (1.0 + sin1(p)); let d0 = at(self.lfo[i]); self.lfo[i] += self.inc[i] * n as f32; if self.lfo[i] >= 1.0 { self.lfo[i] -= 1.0; } let step = (at(self.lfo[i]) - d0) / n as f32;
            // Everything this run can reach, one after another in memory.
            let far = d0.max(d0 + step * n as f32) as usize + 2; self.lines[i].span(far, &mut t[..n + 7]); let base = far as f32 - d0; let z = &mut self.lp[i]; let g = self.g[i]; let o = &mut s[i];
            for (k, o) in o[..n].iter_mut().enumerate() { let p = base + k as f32 * (1.0 - step); let j = p as usize; let f = p - j as f32; let w = &t[j - 1..j + 3]; *o = z.lp(a, hermite(w[0], w[1], w[2], w[3], f)) * g; }
        }
        let (mut x, mut y) = ([0.0f32; RUN], [0.0f32; RUN]); x[..n].copy_from_slice(l); y[..n].copy_from_slice(r); l.fill(0.0); r.fill(0.0);
        for i in 0..N / 2 { let k = if i & 1 == 0 { 0.36 } else { -0.36 }; for j in 0..n { l[j] += s[i * 2][j] * k; r[j] += s[i * 2 + 1][j] * k; } }
        // Hadamard: every line goes to every other, nothing is lost or gained.
        let mut h = N / 2; while h > 0 { let mut i = 0; while i < N { for j in i..i + h { let (u, v) = s.split_at_mut(j + h); let (u, v) = (&mut u[j], &mut v[0]); for k in 0..RUN { let (a, b) = (u[k], v[k]); u[k] = a + b; v[k] = a - b; } } i += h * 2; } h /= 2; }
        for i in 0..N { let e = if i & 1 == 0 { &x } else { &y }; let g = if i & 2 == 0 { 0.5 } else { -0.5 }; let v = &mut s[i]; for k in 0..RUN { v[k] = v[k] * 0.25 + e[k] * g; } self.lines[i].push(&v[..n]); }
    }
}
pub struct Reverb { sr: f32, v: [f32; REVERB.len()], hall: Hall, pre: [Line; 2], hp: [Svf; 2], mix: Mix, env: f32, size: f32, hush: usize }
const TAPS: [(f32, f32, f32); 10] = [(0.0043, 0.84, -0.7), (0.0097, 0.72, 0.6), (0.0151, 0.63, -0.3), (0.0197, 0.55, 0.8), (0.0263, 0.5, -0.9), (0.0331, 0.42, 0.2), (0.0397, 0.37, -0.5), (0.0473, 0.31, 0.9), (0.0561, 0.26, -0.1), (0.0689, 0.2, 0.5)];
impl Reverb { pub fn new(sr: f32) -> Self { let mut h = Hall::new(sr); h.fit(); Reverb { sr, v: std::array::from_fn(|i| REVERB[i].def), hall: h, pre: [Line::new((sr * 0.42) as usize), Line::new((sr * 0.42) as usize)], hp: Default::default(), mix: Mix::new(0.25), env: 0.0, size: 0.55, hush: 0 } } }
impl Device for Reverb {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; let v = &self.v; self.hall.decay = v[1]; self.hall.damp = v[3]; self.hall.smooth = v[5]; self.hall.modd = v[6]; self.mix.0.to(v[10], 480); self.hall.fit(); }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let v = self.v; let quiet = l.iter().chain(r.iter()).all(|x| x.abs() < 1e-7);
        // Once the tail has gone there is nothing left to work out.
        if quiet { self.hush += l.len(); if self.hush as f32 > (v[1] * 2.2 + 0.7) * self.sr { return; } } else { self.hush = 0; }
        if (self.size - v[0]).abs() > 1e-4 { self.size += (v[0] - self.size) * 0.06; self.hall.size(self.size); } else if self.size != v[0] { self.size = v[0]; self.hall.size(v[0]); }
        let hp = SvfC::new(v[4], 0.7, self.sr); let d = v[2] * self.sr; let es = self.sr * (0.35 + v[0] * 1.6); let (ea, er) = (pole(0.01, self.sr), pole(0.25, self.sr)); let w = v[8];
        for (l, r) in l.chunks_mut(RUN).zip(r.chunks_mut(RUN)) {
            let n = l.len(); let (mut a, mut b) = ([0.0f32; RUN], [0.0f32; RUN]); for i in 0..n { a[i] = self.hp[0].hp(&hp, l[i]); b[i] = self.hp[1].hp(&hp, r[i]); } self.pre[0].push(&a[..n]); self.pre[1].push(&b[..n]);
            self.pre[0].reads(d, &mut a[..n]); self.pre[1].reads(d, &mut b[..n]); self.hall.run(&mut a[..n], &mut b[..n]);
            if v[7] > 0.0 { let mut t = [0.0f32; RUN]; for &(q, g, p) in &TAPS { self.pre[usize::from(p >= 0.0)].reads(d + q * es, &mut t[..n]); let g = g * v[7] * 0.35; let (ga, gb) = (g * (1.0 - p), g * (1.0 + p)); for i in 0..n { a[i] += t[i] * ga; b[i] += t[i] * gb; } } }
            for i in 0..n { let m = (a[i] + b[i]) * 0.5; let s = (a[i] - b[i]) * 0.5 * w; let e = l[i].abs().max(r[i].abs()); self.env = e + (self.env - e) * if e > self.env { ea } else { er }; let k = 1.0 / (1.0 + self.env * v[9] * 14.0); let (dry, wet) = self.mix.next(); l[i] = l[i] * dry + (m + s) * wet * k; r[i] = r[i] * dry + (m - s) * wet * k; }
        }
    }
    fn reset(&mut self) { self.hall.clear(); for p in &mut self.pre { p.clear(); } self.hp = Default::default(); self.size = self.v[0]; self.hall.size(self.v[0]); self.mix.0.jump(self.v[10]); self.env = 0.0; }
}

pub const DELAY: &[P] = &[
    pick("sync", "Time in", &["Seconds", "Beats"], 1, "Beats keeps the echoes in time with the song."),
    p("beat", "Time", 0.0, 16.0, 10.0, Step, Unit::Beats, "Length of one echo. 1/8. (dotted) is the classic for melodies."),
    p("time", "Time", 0.001, 2.0, 0.35, Exp, Unit::Secs, "Length of one echo when it runs freely."),
    pick("mode", "Sides", &["Stereo", "Ping-pong", "Wide"], 1, "Ping-pong throws the echo from left to right."),
    p("fb", "Feedback", 0.0, 1.05, 0.42, Lin, Unit::Pct, "How many echoes. Above 100% it grows by itself: careful."),
    p("hp", "Cut lows", 20.0, 2000.0, 220.0, Exp, Unit::Hz, "Thinner echoes stay out of the way."),
    p("lp", "Cut highs", 400.0, 20000.0, 5200.0, Exp, Unit::Hz, "Darker echoes sit further back."),
    p("sat", "Warmth", 0.0, 1.0, 0.2, Lin, Unit::Pct, "Each echo gets a little more worn, like tape."),
    p("mod", "Wobble", 0.0, 1.0, 0.1, Lin, Unit::Pct, "Slight drift in pitch."),
    p("duck", "Step aside", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Echoes go down while the sound plays and come back in the gaps."),
    p("mix", "Mix", 0.0, 1.0, 0.3, Lin, Unit::Pct, "How loud the echoes are."),
];
pub struct Delay { sr: f32, v: [f32; DELAY.len()], line: [Line; 2], t: f32, lp: [Svf; 2], hp: [Svf; 2], mix: Mix, ph: f32, env: f32, fade: f32, old: f32 }
impl Delay { pub fn new(sr: f32) -> Self { Delay { sr, v: std::array::from_fn(|i| DELAY[i].def), line: [Line::new((sr * 6.2) as usize), Line::new((sr * 6.2) as usize)], t: 0.0, lp: Default::default(), hp: Default::default(), mix: Mix::new(0.3), ph: 0.0, env: 0.0, fade: 1.0, old: 0.0 } } }
impl Device for Delay {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; self.mix.0.to(self.v[10], 480); }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let v = self.v; let goal = (if v[0] > 0.5 { beats(v[1]) * 60.0 / c.tempo.max(10.0) } else { v[2] }).min(6.0) * self.sr;
        if self.t == 0.0 { self.t = goal; }
        // A new time fades over instead of whooping through all pitches.
        if goal != self.t && self.fade >= 1.0 { self.old = self.t; self.t = goal; self.fade = 0.0; }
        let (hp, lp) = (SvfC::new(v[5], 0.7, self.sr), SvfC::new(v[6], 0.7, self.sr)); let g = 1.0 + v[7] * 2.0; let (ea, er) = (pole(0.01, self.sr), pole(0.25, self.sr)); let mode = v[3] as usize;
        for i in 0..l.len() {
            let x = [l[i], r[i]]; self.ph = (self.ph + 0.7 / self.sr).fract(); let w = (1.0 + sin1(self.ph)) * v[8] * v[8] * self.sr * 0.0022;
            if self.fade < 1.0 { self.fade += 1.0 / (self.sr * 0.04); }
            let mut y = [0.0; 2]; for c in 0..2 { let k = if mode == 2 && c == 1 { 0.5 } else { 1.0 }; let a = self.line[c].cubic(self.t * k + w); y[c] = if self.fade < 1.0 { lerp(self.line[c].cubic(self.old * k + w), a, self.fade.max(0.0)) } else { a }; }
            let mut f = [0.0; 2]; for c in 0..2 { let s = self.lp[c].lp(&lp, y[c]); let s = self.hp[c].hp(&hp, s); f[c] = if v[7] > 0.0 || v[4] > 0.95 { tanh(s * g) / g } else { s }; }
            if mode == 1 { let m = (x[0] + x[1]) * 0.5; self.line[0].put(m + f[1] * v[4]); self.line[1].put(f[0] * if v[4] > 0.05 { 1.0 } else { v[4] * 20.0 }); } else { for c in 0..2 { self.line[c].put(x[c] + f[c] * v[4]); } }
            let e = x[0].abs().max(x[1].abs()); self.env = e + (self.env - e) * if e > self.env { ea } else { er }; let k = 1.0 / (1.0 + self.env * v[9] * 14.0);
            let (dry, wet) = self.mix.next(); l[i] = x[0] * dry + y[0] * wet * k; r[i] = x[1] * dry + y[1] * wet * k;
        }
    }
    fn reset(&mut self) { for p in &mut self.line { p.clear(); } self.lp = Default::default(); self.hp = Default::default(); self.t = 0.0; self.fade = 1.0; self.mix.0.jump(self.v[10]); }
}

pub const CHORUS: &[P] = &[
    p("rate", "Rate", 0.02, 8.0, 0.6, Exp, Unit::Hz, "How fast the copies drift."),
    p("depth", "Depth", 0.0, 1.0, 0.45, Lin, Unit::Pct, "How far they drift out of tune."),
    p("voices", "Copies", 1.0, 4.0, 3.0, Step, Unit::Count, "More copies, thicker sound."),
    p("time", "Delay", 0.002, 0.04, 0.012, Exp, Unit::Secs, "How late the copies are."),
    p("low", "Keep bass clean", 20.0, 600.0, 120.0, Exp, Unit::Hz, "Everything below stays as it was."),
    p("width", "Width", 0.0, 1.0, 1.0, Lin, Unit::Pct, "How far the copies are spread."),
    p("mix", "Mix", 0.0, 1.0, 0.5, Lin, Unit::Pct, "How loud the copies are."),
];
pub struct Chorus { sr: f32, v: [f32; CHORUS.len()], line: [Line; 2], ph: f32, hp: [One; 2], mix: Mix }
impl Chorus { pub fn new(sr: f32) -> Self { Chorus { sr, v: std::array::from_fn(|i| CHORUS[i].def), line: [Line::new((sr * 0.08) as usize), Line::new((sr * 0.08) as usize)], ph: 0.0, hp: Default::default(), mix: Mix::new(0.5) } }
    /// The moved copies alone, for a run of up to 16.
    fn copies(&mut self, l: &[f32], r: &[f32], o: &mut [f32], p: &mut [f32]) {
        let v = self.v; let n = l.len(); let a = one(v[4], self.sr); let mut t = [0.0f32; 16]; for (c, x) in [l, r].into_iter().enumerate() { for i in 0..n { t[i] = self.hp[c].hp(a, x[i]); } self.line[c].push(&t[..n]); } o.fill(0.0); p.fill(0.0);
        let many = v[2] as usize; let d = v[1] * (0.0045 / v[0].max(0.15).sqrt()).min(0.011); let from = self.ph; self.ph += v[0] / self.sr * n as f32; let to = self.ph; if self.ph >= 1.0 { self.ph -= 1.0; } let g = 1.0 / (many as f32).sqrt();
        for k in 0..many { let f = k as f32 / many as f32; let base = v[3] * (1.0 + 0.23 * k as f32); let s = if many == 1 { 0.0 } else { (f * 2.0 - 1.0 + 1.0 / many as f32) * v[5] }; for (c, (out, g)) in [(&mut *o, g * (1.0 - s * 0.6)), (&mut *p, g * (1.0 + s * 0.6))].into_iter().enumerate() {
            // The delay glides in a straight line over the run.
            let turn = f + c as f32 * 0.25; let at = |ph: f32| ((base + d * (1.0 + sin1(ph + turn))) * self.sr).max(3.0); let (d0, d1) = (at(from), at(to)); let step = (d1 - d0) / n as f32; let last = n as f32 - 1.0;
            let far = (d0 + last).max(d1) as usize + 4; let mut b = [0.0f32; 64]; let near = d0.min(d1) as usize; let len = (far - near + 4).min(64); self.line[c].span(far, &mut b[..len.min(far + 1)]); let start = far as f32 - d0 - last; let rate = 1.0 - step;
            for (i, y) in out[..n].iter_mut().enumerate() { let q = start + i as f32 * rate; let j = (q as usize).clamp(1, 61); let h = &b[j - 1..j + 3]; *y += hermite(h[0], h[1], h[2], h[3], q - j as f32) * g; } } }
    } }
impl Device for Chorus {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; self.mix.0.to(self.v[6], 480); }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) { for (l, r) in l.chunks_mut(16).zip(r.chunks_mut(16)) { let n = l.len(); let (mut a, mut b) = ([0.0f32; 16], [0.0f32; 16]); self.copies(l, r, &mut a[..n], &mut b[..n]); for i in 0..n { let (d, w) = self.mix.next(); l[i] = l[i] * d + a[i] * w; r[i] = r[i] * d + b[i] * w; } } }
    fn reset(&mut self) { for p in &mut self.line { p.clear(); } self.hp = Default::default(); self.mix.0.jump(self.v[6]); }
}

pub const FLANGER: &[P] = &[
    p("rate", "Rate", 0.01, 8.0, 0.2, Exp, Unit::Hz, "How fast it sweeps."), p("depth", "Depth", 0.0, 1.0, 0.7, Lin, Unit::Pct, "How far it sweeps."), p("time", "Delay", 0.0002, 0.012, 0.0014, Exp, Unit::Secs, "Where the sweep starts."),
    p("fb", "Feedback", -0.95, 0.95, 0.55, Lin, Unit::Pct, "Makes it ring. Negative values sound hollow."), p("side", "Sides", 0.0, 0.5, 0.25, Lin, Unit::Pct, "Lets left and right sweep apart."), p("mix", "Mix", 0.0, 1.0, 0.5, Lin, Unit::Pct, "Strongest at 50%."),
];
pub struct Flanger { sr: f32, v: [f32; 6], line: [Line; 2], ph: f32, z: [f32; 2] }
impl Flanger { pub fn new(sr: f32) -> Self { Flanger { sr, v: std::array::from_fn(|i| FLANGER[i].def), line: [Line::new((sr * 0.03) as usize), Line::new((sr * 0.03) as usize)], ph: 0.0, z: [0.0; 2] } } }
impl Device for Flanger {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) { let v = self.v; for i in 0..l.len() { self.ph = (self.ph + v[0] / self.sr).fract(); for (c, x) in [&mut l[i], &mut r[i]].into_iter().enumerate() { let s = 0.5 + 0.5 * sin1(self.ph + c as f32 * v[4]); let d = (v[2] + s * s * v[1] * 0.008) * self.sr; self.line[c].put(*x + tanh(self.z[c] * v[3])); let y = self.line[c].cubic(d); self.z[c] = y; let g = 1.0 / (1.0 + v[3].abs() * 0.6); *x = blend(*x, y * g * 1.4, v[5]); } } }
    fn reset(&mut self) { for p in &mut self.line { p.clear(); } self.z = [0.0; 2]; }
}

pub const PHASER: &[P] = &[
    p("rate", "Rate", 0.01, 8.0, 0.3, Exp, Unit::Hz, "How fast it swirls."), p("depth", "Depth", 0.0, 1.0, 0.7, Lin, Unit::Pct, "How far it moves."), p("hz", "Center", 80.0, 6000.0, 700.0, Exp, Unit::Hz, "Around which frequency it moves."),
    p("fb", "Feedback", 0.0, 0.95, 0.4, Lin, Unit::Pct, "Sharper, more vocal."), p("stages", "Stages", 1.0, 6.0, 3.0, Step, Unit::Count, "More stages, more notches."), p("side", "Sides", 0.0, 0.5, 0.2, Lin, Unit::Pct, "Lets left and right move apart."), p("mix", "Mix", 0.0, 1.0, 0.5, Lin, Unit::Pct, "Strongest at 50%."),
];
pub struct Phaser { sr: f32, v: [f32; 7], z: [[f32; 12]; 2], fb: [f32; 2], ph: f32 }
impl Phaser { pub fn new(sr: f32) -> Self { Phaser { sr, v: std::array::from_fn(|i| PHASER[i].def), z: Default::default(), fb: [0.0; 2], ph: 0.0 } } }
impl Device for Phaser {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let v = self.v; let n = v[4] as usize * 2; let mut a = [0.0; 2];
        for i in 0..l.len() {
            self.ph = (self.ph + v[0] / self.sr).fract();
            if i & 15 == 0 { for c in 0..2 { let hz = v[2] * (sin1(self.ph + c as f32 * v[5]) * v[1] * 2.2).exp2(); let t = (std::f32::consts::PI * (hz / self.sr).min(0.45)).tan(); a[c] = (t - 1.0) / (t + 1.0); } }
            for (c, x) in [&mut l[i], &mut r[i]].into_iter().enumerate() { let mut y = *x + tanh(self.fb[c]) * v[3]; for k in 0..n { let o = a[c] * y + self.z[c][k]; self.z[c][k] = y - a[c] * o; y = o; } self.fb[c] = y; *x = blend(*x, y, v[6]) * (1.0 + 0.2 * v[6]); }
        }
    }
    fn reset(&mut self) { self.z = Default::default(); self.fb = [0.0; 2]; }
}

pub const STEREO: &[P] = &[
    p("width", "Width", 0.0, 2.0, 1.0, Lin, Unit::Pct, "0% is mono, 200% is very wide. Check in mono that nothing disappears."),
    p("bass", "Mono below", 20.0, 500.0, 20.0, Exp, Unit::Hz, "Keeps everything below in the middle. 120 Hz is a good place."),
    p("pan", "Balance", -1.0, 1.0, 0.0, Lin, Unit::Pan, "Left or right."),
    p("haas", "Spread", 0.0, 0.03, 0.0, Pow(2.0), Unit::Secs, "Delays one side a little, which makes a mono sound wide."),
    p("gain", "Level", -60.0, 24.0, 0.0, Lin, Unit::Db, "Louder or quieter."),
    switch("flip", "Flip phase", false, "Turns the wave upside down, for two recordings of the same thing that cancel each other."),
    switch("mono", "Mono", false, "Both sides the same. Listen like this now and then: many phones and clubs do."),
];
pub struct Stereo { sr: f32, v: [f32; 7], hp: Svf, g: [Smooth; 2], w: Smooth, line: Line }
impl Stereo { pub fn new(sr: f32) -> Self { Stereo { sr, v: std::array::from_fn(|i| STEREO[i].def), hp: Default::default(), g: [Smooth::new(1.0); 2], w: Smooth::new(1.0), line: Line::new((sr * 0.04) as usize) } } }
impl Device for Stereo {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; let v = &self.v; let g = if v[4] < -59.5 { 0.0 } else { gain(v[4]) } * if v[5] > 0.5 { -1.0 } else { 1.0 }; let (a, b) = (1.0 - v[2].max(0.0), 1.0 + v[2].min(0.0)); self.g[0].to(g * a, 480); self.g[1].to(g * b, 480); self.w.to(if v[6] > 0.5 { 0.0 } else { v[0] }, 480); }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) { let c = SvfC::new(self.v[1], 0.7, self.sr); let on = self.v[1] > 21.0; let d = self.v[3] * self.sr; for i in 0..l.len() { let m = (l[i] + r[i]) * 0.5; let mut s = (l[i] - r[i]) * 0.5; if on { s = self.hp.hp(&c, s); } s *= self.w.next(); l[i] = (m + s) * self.g[0].next(); let y = m - s; self.line.put(y); r[i] = if d > 0.0 { self.line.read(d) } else { y } * self.g[1].next(); } }
    fn reset(&mut self) { self.hp = Default::default(); self.line.clear(); self.w.jump(self.w.goal); for g in &mut self.g { g.jump(g.goal); } }
}

/// A little of everything after a synth, one knob each, so that a sound is finished without a mixer.
pub struct Polish { sr: f32, ch: Chorus, dl: Delay, rv: Hall, hp: [Svf; 2], pub drive: Smooth, pub chorus: Smooth, pub echo: Smooth, pub room: Smooth, hush: usize, _l: Lfo }
impl Polish {
    pub fn new(sr: f32) -> Self { let mut dl = Delay::new(sr); dl.set(10, 1.0); dl.set(4, 0.38); dl.reset(); let mut rv = Hall::new(sr); rv.decay = 2.6; rv.damp = 7000.0; rv.size(0.6); let mut ch = Chorus::new(sr); ch.set(1, 0.5); Polish { sr, ch, dl, rv, hp: Default::default(), drive: Smooth::new(0.0), chorus: Smooth::new(0.0), echo: Smooth::new(0.0), room: Smooth::new(0.0), hush: 1 << 40, _l: Lfo::new(1) } }
    pub fn reset(&mut self) { self.ch.reset(); self.dl.reset(); self.rv.clear(); self.hush = 1 << 40; for s in [&mut self.drive, &mut self.chorus, &mut self.echo, &mut self.room] { s.jump(s.goal); } }
    pub fn busy(&self) -> bool { (self.hush as f32) < self.sr * 7.0 && (self.echo.goal > 0.0 || self.room.goal > 0.0 || self.hush == 0) }
    pub fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32], sounding: bool) {
        if sounding { self.hush = 0; } else { self.hush = self.hush.saturating_add(l.len()); if !self.busy() { return; } }
        if self.drive.goal > 0.0 || !self.drive.still() { for i in 0..l.len() { let d = self.drive.next(); let g = 1.0 + d * d * 14.0; let k = 1.0 / g.powf(0.62); l[i] = tanh(l[i] * g) * k; r[i] = tanh(r[i] * g) * k; } }
        if self.chorus.goal > 0.0 || !self.chorus.still() { for (l, r) in l.chunks_mut(16).zip(r.chunks_mut(16)) { let n = l.len(); let (mut a, mut b) = ([0.0f32; 16], [0.0f32; 16]); self.ch.copies(l, r, &mut a[..n], &mut b[..n]); for i in 0..n { let m = self.chorus.next(); l[i] = l[i] * (1.0 - m * 0.4) + a[i] * m * 0.8; r[i] = r[i] * (1.0 - m * 0.4) + b[i] * m * 0.8; } } }
        if self.echo.goal > 0.0 || !self.echo.still() { let n = l.len(); let (mut a, mut b) = ([0.0; MAX], [0.0; MAX]); a[..n].copy_from_slice(l); b[..n].copy_from_slice(r); self.dl.run(c, &mut a[..n], &mut b[..n]); for i in 0..n { let m = self.echo.next(); l[i] += a[i] * m; r[i] += b[i] * m; } }
        if self.room.goal > 0.0 || !self.room.still() { let h = SvfC::new(200.0, 0.7, self.sr); for (l, r) in l.chunks_mut(RUN).zip(r.chunks_mut(RUN)) { let n = l.len(); let (mut a, mut b) = ([0.0f32; RUN], [0.0f32; RUN]); for i in 0..n { a[i] = self.hp[0].hp(&h, l[i]); b[i] = self.hp[1].hp(&h, r[i]); } self.rv.run(&mut a[..n], &mut b[..n]); for i in 0..n { let m = self.room.next(); l[i] = l[i] * (1.0 - m * 0.3) + a[i] * m; r[i] = r[i] * (1.0 - m * 0.3) + b[i] * m; } } }
    }
}
