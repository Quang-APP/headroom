use crate::{filter::*, fx::tone::clip, util::*, *};
use Curve::*;
pub const PIECES: &[&str] = &["Kick", "Snare", "Clap", "Closed hat", "Open hat", "Tom", "Rim", "Cowbell", "Cymbal", "Shaker", "Zap"];
pub const PARAMS: &[P] = &[
    pick("piece", "Piece", PIECES, 0, "What it is meant to be."),
    p("tune", "Tune", 20.0, 2000.0, 48.0, Exp, Unit::Hz, "Pitch of the body. Try to match the kick to the key of the song."),
    p("decay", "Decay", 0.01, 6.0, 0.35, Exp, Unit::Secs, "How long it rings."),
    p("punch", "Punch", 0.0, 60.0, 26.0, Lin, Unit::Count, "Starts this many semitones higher and falls."),
    p("drop", "Drop time", 0.002, 0.4, 0.03, Exp, Unit::Secs, "How fast it falls."),
    p("body", "Body", 0.0, 1.0, 1.0, Lin, Unit::Pct, "Level of the drum itself."),
    p("noise", "Noise", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Level of the hiss: snare wires, air, sizzle."),
    p("ndec", "Noise decay", 0.005, 4.0, 0.15, Exp, Unit::Secs, "How long the noise lasts."),
    p("tone", "Noise tone", 200.0, 16000.0, 3500.0, Exp, Unit::Hz, "Darker or brighter noise."),
    p("click", "Click", 0.0, 1.0, 0.3, Lin, Unit::Pct, "The very first tick."),
    p("drive", "Drive", 0.0, 1.0, 0.15, Lin, Unit::Pct, "Louder and rougher."),
    p("wide", "Width", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Spreads the noise left and right. Keep kicks in the middle."),
    p("human", "Loose", 0.0, 1.0, 0.1, Lin, Unit::Pct, "Every hit is a little different, as from a hand."),
    p("vel", "Velocity", 0.0, 1.0, 0.7, Lin, Unit::Pct, "How much harder hits are louder."),
    p("vol", "Volume", -36.0, 12.0, -3.0, Lin, Unit::Db, "Level."),
];
#[derive(Clone, Copy, Default)] struct Hit { on: bool, t: f32, ph: [f32; 6], tune: f32, vel: f32, amp: f32, nz: f32, pit: f32, bp: [Svf; 2], hp: [Svf; 2], lp: Svf, loose: f32, pan: f32, cut: f32, cutting: bool, burst: u32, over: [Over4; 2], noise: u32 }
pub struct Drums { sr: f32, v: [f32; PARAMS.len()], h: [Hit; 6], at: usize, rng: Rng, vol: Smooth }
impl Drums { pub fn new(sr: f32) -> Self { Drums { sr, v: std::array::from_fn(|i| PARAMS[i].def), h: Default::default(), at: 0, rng: Rng::new(99), vol: Smooth::new(0.7) } } }
/// The six rough squares inside a cymbal, against its own pitch.
const METAL: [f32; 6] = [1.0, 1.342, 1.2312, 1.6532, 1.9523, 2.1523];
impl Player for Drums {
    fn hear(&mut self, _: &Ctx, e: Ev) { match e {
        Ev::On { key, vel, pan, fine, .. } => { for h in &mut self.h { h.cutting = true; } self.at = (self.at + 1) % 6; let lo = self.rng.both() * self.v[12]; self.h[self.at] = Hit { on: true, tune: ((key as f32 - 60.0 + fine) / 12.0 + lo * 0.03).exp2(), vel: lerp(1.0, vel * vel, self.v[13]), amp: 1.0, nz: 1.0, pit: 1.0, loose: lo, pan, cut: 1.0, noise: self.rng.next(), ph: std::array::from_fn(|i| if i == 0 { 0.0 } else { i as f32 * 0.13 }), ..Default::default() }; }
        Ev::Panic => for h in &mut self.h { h.on = false; }, _ => {} } }
    fn play(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let v = self.v; let sr = self.sr; let piece = v[0] as usize; let kp = pole(v[4], sr); let fade = pole(0.003, sr); let g = 1.0 + v[10] * v[10] * 14.0; let gk = 1.0 / g.powf(0.5);
        for q in 0..6 {
            let h = &mut self.h[q]; if !h.on { continue; }
            // The retrigger fade overlaps hits. Each hit must keep its own filter and noise history.
            let mut noise = Rng(h.noise);
            let ka = pole(v[2] * 0.22 * (1.0 + h.loose * 0.15), sr); let kn = pole(v[7] * 0.22 * (1.0 + h.loose * 0.2), sr); let metal = matches!(piece, 3 | 4 | 8);
            let tone = v[8] * h.tune.sqrt() * (1.0 + h.loose * 0.12); let bc = SvfC::new(tone, if piece == 2 { 1.6 } else if metal { 0.9 } else { 0.6 }, sr); let hc = SvfC::new((tone * 0.35).max(90.0), 0.7, sr); let lc = SvfC::new((v[1] * h.tune * 9.0).clamp(300.0, 18000.0), 0.6, sr); let (pl, pr) = pan(h.pan); let vel = h.vel;
            for i in 0..l.len() {
                h.t += 1.0 / sr; if h.cutting { h.cut *= fade; } h.amp *= ka; h.pit *= kp;
                let hzz = v[1] * h.tune * (h.pit * v[3] / 12.0).exp2();
                let mut b = match piece {
                    0 | 10 => { h.ph[0] = (h.ph[0] + hzz / sr).fract(); sin1(h.ph[0]) }
                    1 | 5 => { h.ph[0] = (h.ph[0] + hzz / sr).fract(); h.ph[1] = (h.ph[1] + hzz * 1.593 / sr).fract(); sin1(h.ph[0]) + if piece == 1 { 0.6 } else { 0.22 } * sin1(h.ph[1]) * h.amp }
                    6 => { h.ph[0] = (h.ph[0] + hzz / sr).fract(); h.ph[1] = (h.ph[1] + hzz * 2.71 / sr).fract(); tanh((sin1(h.ph[0]) + sin1(h.ph[1])) * 2.0) }
                    7 => { let mut s = 0.0; for (j, k) in [1.0, 1.481].iter().enumerate() { h.ph[j] = (h.ph[j] + hzz * k / sr).fract(); s += if h.ph[j] < 0.5 { 0.6 } else { -0.6 }; } s }
                    3 | 4 | 8 => { let mut s = 0.0; for (j, k) in METAL.iter().enumerate() { h.ph[j] = (h.ph[j] + hzz * k / sr).fract(); s += if h.ph[j] < 0.5 { 0.3 } else { -0.3 }; } s }
                    _ => 0.0,
                };
                if piece == 7 { b = h.lp.lp(&lc, b); }
                // A clap is a few hands that never land together.
                if piece == 2 { let k = (h.t / 0.0105) as u32; if k > h.burst && h.burst < 3 { h.burst += 1; h.nz = 1.0; } h.nz *= if h.burst < 3 { pole(0.0042, sr) } else { kn }; } else if piece == 9 { let a = (h.t / 0.012).min(1.0); h.nz *= kn; b = 0.0; h.amp = h.nz * a; } else { h.nz *= kn; }
                let (n0, n1) = (noise.both(), noise.both()); let wd = v[11];
                let mut o = [0.0; 2];
                for c in 0..2 { let n = if c == 0 { n0 } else { lerp(n0, n1, wd) }; let src = if metal { n * v[6] + b * v[5] * 1.6 } else { n * v[6] }; let e = if metal { h.amp } else if piece == 9 { h.amp } else { h.nz }; let f = h.bp[c].run(&bc, src); let f = h.hp[c].hp(&hc, if metal { f.hp + f.bp } else { f.bp * 1.7 + f.hp * 0.35 }); o[c] = f * e; if !metal { o[c] += b * h.amp * v[5]; } if h.t < 0.006 { o[c] += (n0 * 0.5 + 0.7 * sin1(h.t * 2400.0)) * (-h.t * 1100.0).exp() * v[9]; } }
                for (c, x) in o.iter_mut().enumerate() { if v[10] > 0.0 { *x = h.over[c].run(*x * g, |y| clip(0, y)) * gk * 1.2; } }
                let a = vel * h.cut; l[i] += o[0] * a * pl; r[i] += o[1] * a * pr;
            }
            h.noise = noise.0;
            if (h.amp < 2e-4 || metal && h.amp < 2e-4) && (h.nz < 2e-4 || v[6] == 0.0) || h.cut < 1e-4 { h.on = false; }
        }
        for i in 0..l.len() { let g = self.vol.next(); l[i] *= g; r[i] *= g; }
    }
}
impl Device for Drums {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; if i == 14 { self.vol.to(gain(v), 480); } }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) { if self.busy() || !c.events.is_empty() { split(c, l.len(), self, l, r); } }
    fn reset(&mut self) { self.h = Default::default(); self.vol.jump(self.vol.goal); self.rng = Rng::new(99); }
    fn busy(&self) -> bool { self.h.iter().any(|h| h.on) }
}
