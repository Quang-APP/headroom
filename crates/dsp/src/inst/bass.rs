use super::Glide;
use crate::{env::*, filter::*, fx::tone::clip, util::*, *};
use Curve::*;
pub const PARAMS: &[P] = &[
    p("decay", "Decay", 0.05, 8.0, 1.6, Exp, Unit::Secs, "How long the bass rings by itself."),
    pick("hold", "Length", &["Rings out", "As long as the note"], 1, "Rings out ignores where the note ends. The other stops with it."),
    p("rel", "Release", 0.005, 2.0, 0.06, Exp, Unit::Secs, "How softly it stops at the end of the note."),
    p("punch", "Punch", 0.0, 48.0, 18.0, Lin, Unit::Count, "Starts this many semitones higher and drops at once. It is what you feel as a kick."),
    p("drop", "Drop time", 0.003, 0.3, 0.028, Exp, Unit::Secs, "How fast the pitch falls into place."),
    p("click", "Click", 0.0, 1.0, 0.25, Lin, Unit::Pct, "A tick at the start, so that it is heard on small speakers."),
    p("wave", "Wave", 0.0, 1.0, 0.0, Lin, Unit::Pct, "From a pure sine to a rounder, fuller wave."),
    pick("type", "Grit type", crate::fx::tone::CLIPS, 0, "How the sound is bent."),
    p("drive", "Grit", 0.0, 1.0, 0.3, Lin, Unit::Pct, "Harmonics on top of the sub. Phones can only play these."),
    p("tone", "Tone", 100.0, 12000.0, 2500.0, Exp, Unit::Hz, "Takes the highs off the grit."),
    p("glide", "Slide", 0.0, 1.0, 0.09, Pow(2.5), Unit::Secs, "Time to slide when notes overlap."),
    p("sub", "Clean sub", 0.0, 1.0, 0.4, Lin, Unit::Pct, "Mixes the pure sine back under the grit."),
    p("vel", "Velocity", 0.0, 1.0, 0.3, Lin, Unit::Pct, "How much harder notes are louder."),
    p("vol", "Volume", -36.0, 12.0, -3.0, Lin, Unit::Db, "Level."),
];
pub struct Bass { sr: f32, v: [f32; PARAMS.len()], ph: f32, gl: Glide, id: u32, held: Vec<(u32, u8)>, amp: Env, pit: f32, t: f32, vel: Smooth, on: bool, over: Over4, lp: [Svf; 2], dc: DcBlock, rng: Rng, bend: f32, pan: f32, fine: f32, vol: Smooth, last: f32, ghost: f32 }
impl Bass { pub fn new(sr: f32) -> Self { Bass { sr, v: std::array::from_fn(|i| PARAMS[i].def), ph: 0.0, gl: Glide::at(36.0), id: 0, held: Vec::with_capacity(64), amp: Env::default(), pit: 0.0, t: 9.0, vel: Smooth::new(0.0), on: false, over: Default::default(), lp: Default::default(), dc: Default::default(), rng: Rng::new(5), bend: 0.0, pan: 0.0, fine: 0.0, vol: Smooth::new(0.7), last: 0.0, ghost: 0.0 } } }
impl Player for Bass {
    fn hear(&mut self, _: &Ctx, e: Ev) { match e {
        Ev::On { id, key, vel, pan, fine } => { let over = !self.held.is_empty() && self.v[10] > 0.0; if self.held.len() < 60 { self.held.push((id, key)); } self.id = id; self.pan = pan; self.fine = fine; let g = lerp(1.0, vel * vel, self.v[12]);
            if over { self.gl.to(key as f32, self.v[10] * self.sr); self.vel.to(g, 256); } else { self.gl = Glide::at(key as f32); self.ghost = self.last; self.ph = 0.0; self.amp.kill(); self.amp.on(); self.pit = 1.0; self.t = 0.0; self.vel.jump(g); self.on = true; } }
        Ev::Off { id } => { self.held.retain(|h| h.0 != id); if self.v[1] > 0.5 && self.id == id { if let Some(&(i, k)) = self.held.last() { self.id = i; self.gl.to(k as f32, self.v[10] * self.sr); } else { self.amp.off(); } } }
        Ev::Slide { key, secs } => self.gl.to(key as f32, secs * self.sr), Ev::Bend(b) => self.bend = b, Ev::Wheel(_) => {} Ev::Stop => { self.held.clear(); self.amp.off(); } Ev::Panic => { self.held.clear(); self.amp.kill(); self.on = false; } } }
    fn play(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let v = self.v; let ec = Adsr { a: 0.0006, h: 0.0, d: v[0] * 2.2, s: 0.0, r: v[2] * 2.0 }.at(self.sr); let kd = pole(v[4], self.sr); let g = 1.0 + v[8] * v[8] * 24.0; let ty = v[7] as usize; let fc = SvfC::new(v[9], 0.65, self.sr); let (pl, pr) = pan(self.pan);
        for i in 0..l.len() {
            if !self.amp.busy() && self.ghost.abs() < 1e-5 { self.on = false; break; }
            let k = self.gl.go(1.0) + self.fine + self.bend + self.pit * v[3]; self.pit *= kd; self.ph += hz(k) / self.sr; if self.ph >= 1.0 { self.ph -= 1.0; }
            let s = sin1(self.ph); let w = if v[6] > 0.0 { lerp(s, tanh(s * (1.0 + v[6] * 3.0) + 0.25 * v[6] * sin1(self.ph * 2.0)), v[6]) } else { s };
            let e = self.amp.next(&ec) * self.vel.next(); let x = w * e;
            let d = self.over.run(x * g, |x| clip(ty, x)); let d = self.dc.run(d); let d = self.lp[0].lp(&fc, d); let d = self.lp[1].lp(&fc, d) * 0.8;
            let grit = v[8].min(0.25) * 4.0; let mut y = lerp(x, d + x * v[11] * 0.5, grit);
            if self.t < 0.02 { let c = (-self.t * 900.0).exp(); y += (self.rng.both() * 0.5 + sin1(self.t * 3200.0) * 0.6) * c * v[5] * self.vel.now; self.t += 1.0 / self.sr; }
            // What was sounding is not cut off, but gone within a few thousandths of a second.
            self.ghost *= 0.985; y += self.ghost; self.last = y; let o = y * self.vol.next(); l[i] += o * pl; r[i] += o * pr;
        }
    }
}
impl Device for Bass {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; if i == 13 { self.vol.to(gain(v), 480); } }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) { if self.on || !c.events.is_empty() { split(c, l.len(), self, l, r); } }
    fn reset(&mut self) { let v = self.v; *self = Bass::new(self.sr); self.v = v; self.vol.jump(gain(v[13])); }
    fn busy(&self) -> bool { self.on }
}
