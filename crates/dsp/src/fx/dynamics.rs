use crate::{filter::*, fx::blend, util::*, *};
use Curve::*;

pub const COMP: &[P] = &[
    p("thr", "Threshold", -60.0, 0.0, -18.0, Lin, Unit::Db, "Sound above this level gets turned down. Lower it until the needle moves on the loud parts."),
    p("ratio", "Ratio", 1.0, 100.0, 4.0, Exp, Unit::Ratio, "How hard it presses. 2:1 is gentle, 4:1 is firm, inf:1 is a wall."),
    p("att", "Attack", 0.0001, 0.2, 0.01, Exp, Unit::Secs, "How soon it reacts. A slow attack lets the punch of a drum through."),
    p("rel", "Release", 0.005, 2.0, 0.12, Exp, Unit::Secs, "How soon it lets go. In time with the song it breathes, too short and it distorts."),
    p("knee", "Knee", 0.0, 24.0, 6.0, Lin, Unit::Db, "A wide knee starts softly before the threshold."),
    p("gain", "Make-up", -12.0, 36.0, 0.0, Lin, Unit::Db, "Brings the level back after pressing."),
    switch("auto", "Auto make-up", true, "Guesses the make-up level from threshold and ratio."),
    p("hp", "Ignore bass", 20.0, 500.0, 20.0, Exp, Unit::Hz, "The detector does not hear anything below this, so that the kick does not push everything down."),
    p("mix", "Mix", 0.0, 1.0, 1.0, Lin, Unit::Pct, "Blends the pressed sound with the original, which keeps it lively."),
    switch("side", "Listen to other track", false, "Reacts to the track picked as sidechain instead of its own sound: the way to make a pad duck under a kick."),
];
pub struct Comp { sr: f32, v: [f32; COMP.len()], env: f32, hp: [Svf; 2], gain: Smooth, mix: Smooth, view: Arc<View> }
impl Comp { pub fn new(sr: f32) -> Self { Comp { sr, v: std::array::from_fn(|i| COMP[i].def), env: 0.0, hp: Default::default(), gain: Smooth::new(1.0), mix: Smooth::new(1.0), view: Default::default() } } }
/// dB of change for a level: how a compressor bends what goes in.
#[inline] pub fn bend(x: f32, thr: f32, ratio: f32, knee: f32) -> f32 { let o = x - thr; let s = 1.0 / ratio - 1.0; if 2.0 * o < -knee { 0.0 } else if 2.0 * o.abs() <= knee && knee > 0.0 { s * (o + knee * 0.5).powi(2) / (2.0 * knee) } else { s * o } }
impl Device for Comp {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; let v = &self.v; let auto = if v[6] > 0.5 { -bend(0.0, v[0], if v[1] > 90.0 { 1e6 } else { v[1] }, v[4]) * 0.5 } else { 0.0 }; self.gain.to(gain(v[5] + auto), 960); self.mix.to(v[8], 480); }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let v = &self.v; let (at, re) = (pole(v[2], self.sr), pole(v[3], self.sr)); let ratio = if v[1] > 90.0 { 1e6 } else { v[1] };
        let f = SvfC::new(v[7], 0.707, self.sr); let cut = v[7] > 21.0;
        let side = if v[9] > 0.5 { c.side } else { None };
        let (mut low, mut pk) = (0.0f32, 0.0f32);
        for i in 0..l.len() {
            let (mut a, mut b) = match side { Some(s) => (s[0][i], s[1][i]), None => (l[i], r[i]) };
            if cut { a = self.hp[0].hp(&f, a); b = self.hp[1].hp(&f, b); }
            let x = a.abs().max(b.abs()); pk = pk.max(x);
            let want = bend(db(x + 1e-7), v[0], ratio, v[4]);
            self.env = if want < self.env { want + (self.env - want) * at } else { want + (self.env - want) * re };
            low = low.min(self.env);
            let g = gain(self.env) * self.gain.next(); let m = self.mix.next();
            l[i] = blend(l[i], l[i] * g, m); r[i] = blend(r[i], r[i] * g, m);
        }
        self.view.num[0].set(low); self.view.num[1].set(db(pk));
    }
    fn reset(&mut self) { self.env = 0.0; self.hp = Default::default(); self.gain.jump(self.gain.goal); self.mix.jump(self.mix.goal); }
    fn view(&self) -> Option<Arc<View>> { Some(self.view.clone()) }
}

pub const LIMITER: &[P] = &[
    p("gain", "Drive", 0.0, 30.0, 0.0, Lin, Unit::Db, "Pushes the sound into the ceiling. More is louder, until it gets flat and tired."),
    p("ceil", "Ceiling", -12.0, 0.0, -1.0, Lin, Unit::Db, "Nothing gets louder than this. -1 dB keeps streaming sites from distorting."),
    p("rel", "Release", 0.01, 1.0, 0.12, Exp, Unit::Secs, "Short is louder, long is cleaner."),
    switch("link", "Link sides", true, "Turns both sides down together, so the middle stays in the middle."),
];
const LOOK: usize = 96;
// Monotonic queue: each gain enters and leaves at most once, and the
// oldest slot expires before it is reused. Same window minimum as scanning
// all LOOK entries, with bounded stack storage and no allocations.
struct LookMin { slots: [(usize, f32); LOOK], head: usize, len: usize }
impl Default for LookMin { fn default() -> Self { Self { slots: [(0, 1.0); LOOK], head: 0, len: 0 } } }
impl LookMin {
    #[inline] fn push(&mut self, at: usize, value: f32) -> f32 {
        if self.len != 0 && self.slots[self.head].0 == at {
            self.head = (self.head + 1) % LOOK; self.len -= 1;
        }
        while self.len != 0 && self.slots[(self.head + self.len - 1) % LOOK].1 >= value { self.len -= 1; }
        self.slots[(self.head + self.len) % LOOK] = (at, value); self.len += 1;
        self.slots[self.head].1
    }
}
pub struct Limiter { v: [f32; 4], drive: Smooth, sr: f32, line: [Line; 2], hist: [[f32; 12]; 2], want: [LookMin; 2], sum: [f64; 2], held: [[f32; LOOK]; 2], at: usize, env: [f32; 2], view: Arc<View> }
/// What the converter makes between two samples: four points for a gap, worked out from twelve samples.
fn between() -> &'static [[f32; 12]; 3] { static T: std::sync::OnceLock<[[f32; 12]; 3]> = std::sync::OnceLock::new(); T.get_or_init(|| std::array::from_fn(|k| { let f = (k + 1) as f32 * 0.25; let mut o: [f32; 12] = std::array::from_fn(|i| { let x = i as f32 - 5.0 - f; let px = std::f32::consts::PI * x; let w = 0.5 + 0.5 * (px / 6.5).cos(); px.sin() / px * w }); let s: f32 = o.iter().sum(); for v in &mut o { *v /= s; } o })) }
impl Limiter { pub fn new(sr: f32) -> Self { between(); Limiter { v: std::array::from_fn(|i| LIMITER[i].def), drive: Smooth::new(1.0), sr, line: [Line::new(256), Line::new(256)], hist: Default::default(), want: Default::default(), sum: [LOOK as f64; 2], held: [[1.0; LOOK]; 2], at: 0, env: [1.0; 2], view: Default::default() } } }
impl Device for Limiter {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; self.drive.to(gain(self.v[0]), 960); }
    fn latency(&self) -> usize { LOOK + 6 }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let top = gain(self.v[1]) * 0.995; let re = pole(self.v[2] * 0.6, self.sr); let link = self.v[3] > 0.5; let t = between(); let mut low = 1.0f32;
        for i in 0..l.len() {
            let g = self.drive.next(); let x = [l[i] * g, r[i] * g];
            let mut need = [1.0f32; 2];
            for c in 0..2 {
                self.line[c].put(x[c]);
                let h = &mut self.hist[c]; h.copy_within(1.., 0); h[11] = x[c];
                let mut pk = h[5].abs().max(h[6].abs());
                for f in t { let mut s = 0.0; for k in 0..12 { s += h[k] * f[k]; } pk = pk.max(s.abs()); }
                need[c] = if pk > top { top / pk } else { 1.0 };
            }
            if link { let m = need[0].min(need[1]); need = [m, m]; }
            let mut o = [0.0; 2];
            for c in 0..2 {
                // The lowest gain needed within the look-ahead, then a moving average as long: it is down in time, always.
                let mn = self.want[c].push(self.at, need[c]);
                self.env[c] = if mn < self.env[c] { mn } else { mn + (self.env[c] - mn) * re };
                self.sum[c] += self.env[c] as f64 - self.held[c][self.at] as f64; self.held[c][self.at] = self.env[c];
                let g = (self.sum[c] / LOOK as f64) as f32; low = low.min(g);
                o[c] = (self.line[c].get(LOOK + 5) * g).clamp(-top, top);
            }
            self.at = (self.at + 1) % LOOK;
            l[i] = o[0]; r[i] = o[1];
        }
        self.view.num[0].set(db(low));
    }
    fn reset(&mut self) { let v = self.v; let w = self.view.clone(); *self = Limiter::new(self.sr); self.view = w; self.v = v; self.drive.jump(gain(v[0])); }
    fn view(&self) -> Option<Arc<View>> { Some(self.view.clone()) }
}

pub const SQUASH: &[P] = &[
    p("depth", "Depth", 0.0, 1.0, 0.5, Lin, Unit::Pct, "How much of the effect. 20 to 40% is plenty for most sounds."),
    p("time", "Speed", 0.1, 10.0, 1.0, Exp, Unit::None, "Higher is slower and smoother, lower is faster and rougher."),
    p("up", "Lift quiet", 0.0, 1.0, 1.0, Lin, Unit::Pct, "Brings up what is quiet: tails, breath, room."),
    p("down", "Press loud", 0.0, 1.0, 1.0, Lin, Unit::Pct, "Holds down what is loud."),
    p("low", "Low", -18.0, 18.0, 0.0, Lin, Unit::Db, "Level of the bass band."),
    p("mid", "Mid", -18.0, 18.0, 0.0, Lin, Unit::Db, "Level of the middle band."),
    p("high", "High", -18.0, 18.0, 0.0, Lin, Unit::Db, "Level of the high band."),
    p("x1", "Low split", 40.0, 400.0, 120.0, Exp, Unit::Hz, "Where bass ends and the middle begins."),
    p("x2", "High split", 1000.0, 8000.0, 2500.0, Exp, Unit::Hz, "Where the middle ends and the highs begin."),
    p("out", "Output", -24.0, 12.0, 0.0, Lin, Unit::Db, "Level afterwards."),
];
/// Splits in two so that the halves add up flat again.
#[derive(Clone, Copy, Default)]
struct Split2 { a: [Svf; 2], b: [Svf; 2] }
impl Split2 { #[inline] fn run(&mut self, c: &SvfC, x: f32) -> (f32, f32) { let lo = { let y = self.a[0].lp(c, x); self.a[1].lp(c, y) }; let hi = { let y = self.b[0].hp(c, x); self.b[1].hp(c, y) }; (lo, hi) }
    /// Only the turn in phase that the split makes.
    #[inline] fn all(&mut self, c: &SvfC, x: f32) -> f32 { let (l, h) = self.run(c, x); l + h } }
pub struct Squash { sr: f32, v: [f32; SQUASH.len()], s1: [Split2; 2], s2: [Split2; 2], ap: [Split2; 2], env: [f32; 3], g: [f32; 3], mix: Smooth, out: Smooth, view: Arc<View> }
impl Squash { pub fn new(sr: f32) -> Self { Squash { sr, v: std::array::from_fn(|i| SQUASH[i].def), s1: Default::default(), s2: Default::default(), ap: Default::default(), env: [1e-4; 3], g: [1.0; 3], mix: Smooth::new(0.5), out: Smooth::new(1.0), view: Default::default() } } }
impl Device for Squash {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; self.mix.to(self.v[0], 480); self.out.to(gain(self.v[9]), 480); }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        const DOWN: [f32; 3] = [-28.0, -25.0, -30.0]; const UP: [f32; 3] = [-38.0, -36.0, -40.0]; const MAKE: [f32; 3] = [8.0, 5.0, 9.0]; const ATT: [f32; 3] = [0.0478, 0.0224, 0.0135]; const REL: [f32; 3] = [0.282, 0.282, 0.132];
        let v = self.v; let (c1, c2) = (SvfC::new(v[7], 0.7071, self.sr), SvfC::new(v[8], 0.7071, self.sr));
        let at: [f32; 3] = std::array::from_fn(|b| pole(ATT[b] * v[1] * 0.4, self.sr)); let re: [f32; 3] = std::array::from_fn(|b| pole(REL[b] * v[1] * 0.4, self.sr));
        let gs = pole(0.002, self.sr); let band = [gain(v[4]), gain(v[5]), gain(v[6])];
        let mut goal = [1.0f32; 3];
        for i in 0..l.len() {
            let mut b = [[0.0; 2]; 3]; let mut flat = [0.0; 2];
            for (c, x) in [l[i], r[i]].into_iter().enumerate() { let (lo, rest) = self.s1[c].run(&c1, x); let (mi, hi) = self.s2[c].run(&c2, rest); let lo = self.ap[c].all(&c2, lo); b[0][c] = lo; b[1][c] = mi; b[2][c] = hi; flat[c] = lo + mi + hi; }
            for k in 0..3 { let x = b[k][0].abs().max(b[k][1].abs()); let a = if x > self.env[k] { at[k] } else { re[k] }; self.env[k] = x + (self.env[k] - x) * a; }
            if i & 7 == 0 { for k in 0..3 { let e = db(self.env[k] + 1e-6); let dn = if e > DOWN[k] { (DOWN[k] - e) * 0.95 * v[3] } else { 0.0 }; let up = if e < UP[k] { ((UP[k] - e) * 0.76).min(30.0) * v[2] * ((e + 90.0) / 25.0).clamp(0.0, 1.0) } else { 0.0 }; goal[k] = gain(dn + up + MAKE[k]) * band[k]; } }
            let mut o = [0.0; 2]; for k in 0..3 { self.g[k] = goal[k] + (self.g[k] - goal[k]) * gs; o[0] += b[k][0] * self.g[k]; o[1] += b[k][1] * self.g[k]; }
            let m = self.mix.next(); let g = self.out.next(); l[i] = blend(flat[0], o[0], m) * g; r[i] = blend(flat[1], o[1], m) * g;
        }
        for k in 0..3 { self.view.num[k].set(db(self.g[k])); }
    }
    fn reset(&mut self) { self.s1 = Default::default(); self.s2 = Default::default(); self.ap = Default::default(); self.env = [1e-4; 3]; self.g = [1.0; 3]; }
    fn view(&self) -> Option<Arc<View>> { Some(self.view.clone()) }
}

pub const PUNCH: &[P] = &[
    p("att", "Attack", -1.0, 1.0, 0.3, Lin, Unit::Pct, "The first moment of each hit: up for snap, down to push it back."),
    p("sus", "Tail", -1.0, 1.0, 0.0, Lin, Unit::Pct, "What comes after the hit: up for room, down to make it dry and tight."),
    p("out", "Output", -24.0, 12.0, 0.0, Lin, Unit::Db, "Level afterwards."),
];
pub struct Punch { sr: f32, v: [f32; 3], f: [f32; 2], s: [f32; 2], g: f32, out: Smooth }
impl Punch { pub fn new(sr: f32) -> Self { Punch { sr, v: [0.3, 0.0, 0.0], f: [0.0; 2], s: [0.0; 2], g: 1.0, out: Smooth::new(1.0) } } }
impl Device for Punch {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; self.out.to(gain(self.v[2]), 480); }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let k = |t| pole(t, self.sr); let (fa, fr, sa, sr2, ra, rr) = (k(0.0008), k(0.04), k(0.018), k(0.04), k(0.0008), k(0.35)); let gs = k(0.0012);
        for i in 0..l.len() {
            let x = l[i].abs().max(r[i].abs()) + 1e-5;
            let go = |e: f32, a: f32, r: f32| x + (e - x) * if x > e { a } else { r };
            self.f[0] = go(self.f[0], fa, fr); self.f[1] = go(self.f[1], sa, sr2); self.s[0] = go(self.s[0], ra, fr); self.s[1] = go(self.s[1], ra, rr);
            let hit = (self.f[0] / self.f[1].max(1e-5)).max(1.0).ln().min(2.2); let tail = (self.s[1] / self.s[0].max(1e-5)).max(1.0).ln().min(2.5);
            let g = (hit * self.v[0] * 1.3 + tail * self.v[1] * 0.8).exp().min(8.0); self.g = g + (self.g - g) * gs;
            let o = self.out.next() * self.g; l[i] *= o; r[i] *= o;
        }
    }
    fn reset(&mut self) { self.f = [0.0; 2]; self.s = [0.0; 2]; self.g = 1.0; }
}

pub const GATE: &[P] = &[
    p("thr", "Threshold", -80.0, 0.0, -40.0, Lin, Unit::Db, "Opens when the sound is louder than this."),
    p("att", "Attack", 0.0001, 0.05, 0.0005, Exp, Unit::Secs, "How fast it opens."),
    p("hold", "Hold", 0.0, 0.5, 0.03, Pow(2.0), Unit::Secs, "Stays open at least this long."),
    p("rel", "Release", 0.005, 1.0, 0.08, Exp, Unit::Secs, "How fast it closes."),
    p("range", "Closed level", -80.0, 0.0, -80.0, Lin, Unit::Db, "How quiet it gets when closed."),
];
pub struct Gate { sr: f32, v: [f32; 5], open: bool, left: f32, g: f32, env: f32, view: Arc<View> }
impl Gate { pub fn new(sr: f32) -> Self { Gate { sr, v: std::array::from_fn(|i| GATE[i].def), open: false, left: 0.0, g: 0.0, env: 0.0, view: Default::default() } } }
impl Device for Gate {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let (on, off) = (gain(self.v[0]), gain(self.v[0] - 4.0)); let (a, re) = (pole(self.v[1], self.sr), pole(self.v[3] * 0.4, self.sr)); let low = if self.v[4] < -79.0 { 0.0 } else { gain(self.v[4]) }; let er = pole(0.01, self.sr);
        for i in 0..l.len() {
            let x = l[i].abs().max(r[i].abs()); self.env = if x > self.env { x } else { x + (self.env - x) * er };
            if self.env > on { self.open = true; self.left = self.v[2] * self.sr; } else if self.env < off { if self.left > 0.0 { self.left -= 1.0; } else { self.open = false; } }
            let g = if self.open { 1.0 } else { low }; self.g = g + (self.g - g) * if self.open { a } else { re };
            l[i] *= self.g; r[i] *= self.g;
        }
        self.view.num[0].set(db(self.g));
    }
    fn reset(&mut self) { self.open = false; self.g = 0.0; self.env = 0.0; }
    fn view(&self) -> Option<Arc<View>> { Some(self.view.clone()) }
}

#[cfg(test)]
mod look_min_tests {
    use super::*;
    #[test]
    fn sliding_min_matches_reference_for_every_frame() {
        let mut q = LookMin::default(); let mut ring = [1.0f32; LOOK];
        let mut rng = Rng::new(7);
        for i in 0..100_000 {
            let x = match (i / 200) % 5 {
                0 => 1.0,
                1 => (i % 200) as f32 / 200.0,
                2 => 1.0 - (i % 200) as f32 / 200.0,
                3 => if i % 7 == 0 { 0.1 } else { 1.0 },
                _ => rng.both().abs(),
            };
            let at = i % LOOK; ring[at] = x;
            assert_eq!(q.push(at, x), ring.iter().copied().fold(1.0, f32::min));
            assert!(q.len <= LOOK);
        }
    }
}
