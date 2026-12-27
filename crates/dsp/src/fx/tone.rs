use crate::{env::*, filter::*, fx::blend, util::*, *};
use Curve::*;

pub const MODES: &[&str] = &["Low pass 12", "Low pass 24", "Ladder", "High pass 12", "High pass 24", "Band pass", "Notch", "Comb"];
pub const SWEEP: &[P] = &[
    pick("type", "Type", MODES, 1, "Low pass keeps the bass, high pass keeps the highs, band pass keeps the middle. Ladder is the fat analog one."),
    p("cut", "Cutoff", 20.0, 20000.0, 2000.0, Exp, Unit::Hz, "Where the filter starts to take away. Automate this one for build-ups."),
    p("res", "Resonance", 0.0, 1.0, 0.2, Lin, Unit::Pct, "Makes the edge ring. High values whistle."),
    p("drive", "Drive", 0.0, 24.0, 0.0, Lin, Unit::Db, "Pushes the sound into the filter for more grit."),
    pick("shape", "Wave", SHAPES, 0, "How the movement goes."),
    pick("sync", "Speed in", &["Hz", "Beats"], 1, "Beats keeps the movement in time with the song."),
    p("rate", "Rate", 0.02, 20.0, 1.0, Exp, Unit::Hz, "Speed of the movement when it runs freely."),
    p("beat", "Length", 0.0, 16.0, 11.0, Step, Unit::Beats, "Length of one movement in time with the song."),
    p("depth", "Movement", -1.0, 1.0, 0.0, Lin, Unit::Pct, "How far the cutoff moves up and down."),
    p("follow", "Follow loudness", -1.0, 1.0, 0.0, Lin, Unit::Pct, "Louder sound opens the filter: auto wah."),
    p("mix", "Mix", 0.0, 1.0, 1.0, Lin, Unit::Pct, "Blends with the original."),
];
/// One channel of any of the filter kinds.
#[derive(Clone, Copy, Default)]
pub struct Multi { a: Svf, b: Svf, l: Ladder }
#[derive(Clone, Copy, Default)]
pub struct MultiC { mode: usize, c: SvfC, c2: SvfC, g: f32, k: f32, make: f32 }
impl MultiC {
    pub fn new(mode: usize, hz: f32, res: f32, sr: f32) -> Self {
        let hz = hz.clamp(16.0, sr * 0.47); let g = (std::f32::consts::PI * hz / sr).tan(); let q = 0.6 + res * res * 14.0;
        MultiC { mode, c: SvfC::from_g(g, 1.0 / q), c2: SvfC::from_g(g, 1.0 / (0.55 + res * 0.4)), g, k: res * 4.1, make: 1.0 / (1.0 + res * res * 0.9) }
    }
}
impl Multi { #[inline] pub fn run(&mut self, m: &MultiC, x: f32) -> f32 {
    match m.mode {
        0 => self.a.lp(&m.c, x) * m.make, 1 => { let y = self.a.lp(&m.c2, x); self.b.lp(&m.c, y) * m.make }
        2 => self.l.run(m.g, m.k, x) * (1.0 + m.k * 0.35), 3 => self.a.hp(&m.c, x) * m.make, 4 => { let y = self.a.hp(&m.c2, x); self.b.hp(&m.c, y) * m.make }
        5 => { let y = self.a.run(&m.c, x).bp * m.c.k(); y * (1.0 + 0.5 * m.k) } _ => { let o = self.a.run(&m.c, x); o.lp + o.hp }
    } } }
impl SvfC { #[inline] pub fn k(&self) -> f32 { self.damping() } }

pub struct Sweep { sr: f32, v: [f32; SWEEP.len()], f: [Multi; 2], comb: [Line; 2], hz: f32, lfo: Lfo, env: f32, drive: Smooth, mix: Smooth, view: Arc<View> }
impl Sweep { pub fn new(sr: f32) -> Self { Sweep { sr, v: std::array::from_fn(|i| SWEEP[i].def), f: Default::default(), comb: [Line::new((sr / 20.0) as usize), Line::new((sr / 20.0) as usize)], hz: 2000.0, lfo: Lfo::new(9), env: 0.0, drive: Smooth::new(1.0), mix: Smooth::new(1.0), view: Default::default() } } }
impl Device for Sweep {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; self.drive.to(gain(self.v[3]), 480); self.mix.to(self.v[10], 480); }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let v = self.v; let mode = v[0] as usize; let mut at = 0; let shape = v[4] as usize;
        while at < l.len() {
            let n = (l.len() - at).min(16);
            let m = if v[5] > 0.5 { let len = beats(v[7]) as f64; let ph = (c.beat + at as f64 * c.tempo as f64 / 60.0 / c.sr as f64) / len; if c.playing { let whole = ph.floor(); let mut rr = Rng::new(whole as i64 as u32 ^ 0x55); let a = rr.both(); let b = Rng::new((whole as i64 + 1) as u32 ^ 0x55).both(); wave(shape, (ph - whole) as f32, a, b) } else { self.lfo.next(shape, n as f32 * c.tempo / 60.0 / c.sr / len as f32) } } else { self.lfo.next(shape, v[6] * n as f32 / self.sr) };
            let goal = v[1] * (m * v[8] * 4.0 + self.env.min(1.0) * v[9] * 6.0).exp2(); let goal = goal.clamp(20.0, 20000.0);
            self.hz *= (goal / self.hz).powf(0.35);
            let k = MultiC::new(mode, self.hz, v[2], self.sr); let er = pole(0.08, self.sr); let ea = pole(0.004, self.sr);
            let d = self.sr / self.hz.max(24.0); let fb = 0.5 + v[2] * 0.485;
            for i in at..at + n {
                let g = self.drive.next(); let x = [l[i], r[i]]; let lv = x[0].abs().max(x[1].abs()); self.env = lv + (self.env - lv) * if lv > self.env { ea } else { er };
                let mx = self.mix.next(); let mut o = [0.0; 2];
                for c in 0..2 { let y = if g > 1.001 { tanh(x[c] * g) / g.sqrt() } else { x[c] }; o[c] = if mode == 7 { let w = y + tanh(self.comb[c].cubic(d - 1.0)) * fb; self.comb[c].put(w); w * (1.0 - fb * 0.6) } else { self.f[c].run(&k, y) }; }
                l[i] = blend(x[0], o[0], mx); r[i] = blend(x[1], o[1], mx);
            }
            at += n;
        }
        self.view.num[0].set(self.hz);
    }
    fn reset(&mut self) { self.f = Default::default(); for c in &mut self.comb { c.clear(); } self.hz = self.v[1]; self.env = 0.0; }
    fn view(&self) -> Option<Arc<View>> { Some(self.view.clone()) }
}

pub const CLIPS: &[&str] = &["Warm", "Tube", "Tape", "Hard", "Fuzz", "Fold", "Rectify"];
pub const DIST: &[P] = &[
    pick("type", "Type", CLIPS, 0, "Warm, Tube and Tape are soft. Hard and Fuzz are for guitars and basses. Fold and Rectify sound like synths."),
    p("drive", "Drive", 0.0, 48.0, 9.0, Lin, Unit::Db, "How hard the sound is pushed."),
    p("bias", "Lean", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Bends one side more than the other, which adds even harmonics."),
    p("tone", "Tone", -1.0, 1.0, 0.0, Lin, Unit::Pct, "Left is darker, right is brighter."),
    p("low", "Keep bass clean", 20.0, 400.0, 20.0, Exp, Unit::Hz, "Everything below stays undistorted, so the bass keeps its weight."),
    p("mix", "Mix", 0.0, 1.0, 1.0, Lin, Unit::Pct, "Blends with the original."),
    p("out", "Output", -36.0, 12.0, 0.0, Lin, Unit::Db, "Level afterwards."),
];
#[inline] pub fn clip(t: usize, x: f32) -> f32 {
    match t {
        0 => tanh(x), 1 => if x > 0.0 { 1.0 - (-x).exp() } else { -0.9 * tanh(-x * 1.1) }, 2 => { let y = x / (1.0 + x.abs().powf(1.6)).powf(1.0 / 1.6); y * 1.02 }
        3 => x.clamp(-1.0, 1.0), 4 => { let y = tanh(x * 2.2); y.signum() * y.abs().sqrt().min(1.0) * 0.9 }, 5 => sin1(x * 0.25), _ => { let y = tanh(x); y.abs() * 1.6 - 0.6 * y.abs().min(0.5) - 0.3 }
    }
}
pub struct Dist { sr: f32, v: [f32; DIST.len()], o: [Over4; 2], dc: [DcBlock; 2], lo: [Split; 2], tilt: [One; 2], g: Smooth, mix: Smooth, out: Smooth, env: [f32; 2] }
#[derive(Clone, Copy, Default)] struct Split { a: One }
impl Dist { pub fn new(sr: f32) -> Self { Dist { sr, v: std::array::from_fn(|i| DIST[i].def), o: Default::default(), dc: Default::default(), lo: Default::default(), tilt: Default::default(), g: Smooth::new(1.0), mix: Smooth::new(1.0), out: Smooth::new(1.0), env: [0.0; 2] } } }
impl Device for Dist {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; self.g.to(gain(self.v[1]), 480); self.mix.to(self.v[5], 480); self.out.to(gain(self.v[6]), 480); }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let v = self.v; let t = v[0] as usize; let b = v[2] * 0.6; let zero = clip(t, b); let keep = v[4] > 21.0; let lo = one(v[4], self.sr); let tc = one(1600.0, self.sr); let (tl, th) = ((1.0 - v[3].max(0.0) * 0.85), (1.0 + v[3].min(0.0) * 0.9)); let (tl, th) = (tl * (1.0 - v[3].min(0.0) * 0.2), th * (1.0 + v[3].max(0.0) * 0.8));
        let (ea, eb) = (pole(0.05, self.sr), pole(0.05, self.sr));
        for i in 0..l.len() {
            let g = self.g.next(); let m = self.mix.next(); let o = self.out.next();
            for (c, x) in [&mut l[i], &mut r[i]].into_iter().enumerate() {
                let dry = *x; let low = if keep { self.lo[c].a.lp(lo, dry) } else { 0.0 }; let hi = dry - low;
                let y = self.o[c].run(hi * g + b, |x| clip(t, x)) - zero; let y = self.dc[c].run(y);
                // Holds the loudness about where it was, so that more drive does not simply mean louder.
                self.env[0] = hi * hi + (self.env[0] - hi * hi) * ea; self.env[1] = y * y + (self.env[1] - y * y) * eb;
                let k = ((self.env[0] + 1e-7) / (self.env[1] + 1e-7)).sqrt().min(1.0).max(0.02);
                let y = y * lerp(k, 1.0, 0.18);
                let d = self.tilt[c].lp(tc, y); let y = d * tl + (y - d) * th;
                *x = blend(dry, y + low, m) * o;
            }
        }
    }
    fn reset(&mut self) { let v = self.v; *self = Dist::new(self.sr); for (i, x) in v.iter().enumerate() { self.set(i, *x); } self.g.jump(self.g.goal); self.mix.jump(self.mix.goal); self.out.jump(self.out.goal); }
}

pub const CRUSH: &[P] = &[
    p("bits", "Bits", 1.0, 16.0, 8.0, Lin, Unit::Count, "Fewer bits make it noisier and rougher."),
    p("rate", "Rate", 200.0, 48000.0, 11025.0, Exp, Unit::Hz, "Lower rates sound like toys and old consoles."),
    p("smooth", "Smooth", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Takes the sharpest edge off."),
    p("mix", "Mix", 0.0, 1.0, 1.0, Lin, Unit::Pct, "Blends with the original."),
];
pub struct Crush { sr: f32, v: [f32; 4], ph: f32, hold: [f32; 2], lp: [One; 2] }
impl Crush { pub fn new(sr: f32) -> Self { Crush { sr, v: std::array::from_fn(|i| CRUSH[i].def), ph: 1.0, hold: [0.0; 2], lp: Default::default() } } }
impl Device for Crush {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let q = (self.v[0] - 1.0).exp2(); let inc = (self.v[1] / self.sr).min(1.0); let a = lerp(1.0, one(self.v[1] * 0.4, self.sr), self.v[2]);
        for i in 0..l.len() { self.ph += inc; if self.ph >= 1.0 { self.ph -= 1.0; self.hold = [(l[i] * q).round() / q, (r[i] * q).round() / q]; } l[i] = blend(l[i], self.lp[0].lp(a, self.hold[0]), self.v[3]); r[i] = blend(r[i], self.lp[1].lp(a, self.hold[1]), self.v[3]); }
    }
    fn reset(&mut self) { self.hold = [0.0; 2]; self.lp = Default::default(); }
}

pub const TAPE: &[P] = &[
    p("wow", "Wobble", 0.0, 1.0, 0.35, Lin, Unit::Pct, "Slow drift in pitch, like a tired motor."),
    p("flut", "Flutter", 0.0, 1.0, 0.2, Lin, Unit::Pct, "Fast, small shakes in pitch."),
    p("age", "Age", 0.0, 1.0, 0.45, Lin, Unit::Pct, "Takes away highs and lows, as if heard from an old speaker."),
    p("sat", "Warmth", 0.0, 1.0, 0.35, Lin, Unit::Pct, "Soft saturation."),
    p("hiss", "Hiss", 0.0, 1.0, 0.15, Lin, Unit::Pct, "Noise of the tape."),
    p("crack", "Crackle", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Dust on a record."),
    p("mix", "Mix", 0.0, 1.0, 1.0, Lin, Unit::Pct, "Blends with the original."),
];
pub struct Tape { sr: f32, v: [f32; TAPE.len()], line: [Line; 2], ph: [f32; 3], drift: Lfo, hp: [Svf; 2], lp: [Svf; 2], nf: [One; 2], rng: Rng, pop: [f32; 2], popf: [Svf; 2], noise: f32 }
impl Tape { pub fn new(sr: f32) -> Self { Tape { sr, v: std::array::from_fn(|i| TAPE[i].def), line: [Line::new((sr * 0.05) as usize), Line::new((sr * 0.05) as usize)], ph: [0.0, 0.3, 0.7], drift: Lfo::new(5), hp: Default::default(), lp: Default::default(), nf: Default::default(), rng: Rng::new(41), pop: [0.0; 2], popf: Default::default(), noise: 0.0 } } }
impl Device for Tape {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let v = self.v; let s = self.sr; let hp = SvfC::new(20.0 + v[2] * v[2] * 330.0, 0.7, s); let lp = SvfC::new(18000.0 * (0.12f32).powf(v[2]), 0.72 + v[2] * 0.3, s); let nf = one(6500.0, s); let g = 1.0 + v[3] * 3.5; let pf = SvfC::new(2600.0, 1.4, s);
        // Noise only while there is sound, or it would hiss at an empty room.
        let live = l.iter().chain(r.iter()).any(|x| x.abs() > 1e-5);
        for i in 0..l.len() {
            self.noise += ((live as u8 as f32) - self.noise) * 0.00004;
            self.ph[0] = (self.ph[0] + 0.55 / s).fract(); self.ph[1] = (self.ph[1] + 6.3 / s).fract(); self.ph[2] = (self.ph[2] + 9.7 / s).fract();
            let w = (sin1(self.ph[0]) * 0.6 + self.drift.next(6, 0.9 / s) * 0.8) * v[0] * v[0] * 0.0042 + (sin1(self.ph[1]) + 0.6 * sin1(self.ph[2])) * v[1] * v[1] * 0.00032;
            let d = (0.0075 + w) * s;
            let click = if v[5] > 0.0 && self.rng.unit() < v[5] * v[5] * 26.0 / s { self.rng.both() * (0.25 + self.rng.unit()) } else { 0.0 }; let side = self.rng.unit();
            for (c, x) in [&mut l[i], &mut r[i]].into_iter().enumerate() {
                self.line[c].put(*x); let mut y = self.line[c].cubic(d);
                if v[3] > 0.0 { y = clip(2, y * g + 0.04 * v[3]) / g.powf(0.75) - 0.04 * v[3] / g.powf(0.75); }
                let n = self.nf[c].lp(nf, self.rng.both()); y += n * v[4] * v[4] * 0.05 * self.noise;
                self.pop[c] = click * if c == 0 { side } else { 1.0 - side }; y += self.popf[c].run(&pf, self.pop[c]).bp * v[5] * 0.9 * self.noise;
                y = self.hp[c].hp(&hp, y); y = self.lp[c].lp(&lp, y); *x = blend(*x, y, v[6]);
            }
        }
    }
    fn reset(&mut self) { for c in &mut self.line { c.clear(); } self.hp = Default::default(); self.lp = Default::default(); self.noise = 0.0; }
}
