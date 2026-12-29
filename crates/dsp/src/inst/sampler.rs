use super::{Glide, choose};
use crate::{env::*, fx::tone::{MODES, Multi, MultiC}, sample, util::*, *};
use Curve::*;
pub const PARAMS: &[P] = &[
    pick("mode", "Play", &["Once", "While held", "Loop"], 0, "Once plays to the end, whatever the note's length: right for drums. While held stops with the note."),
    p("tune", "Tune", -24.0, 24.0, 0.0, Step, Unit::Semi, "Semitones up or down."), p("fine", "Fine", -100.0, 100.0, 0.0, Lin, Unit::Cents, "A hundredth of a semitone at a time."),
    p("start", "Start", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Where in the recording it begins."), p("end", "End", 0.0, 1.0, 1.0, Lin, Unit::Pct, "Where it ends."),
    p("ls", "Loop start", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Where the loop jumps back to."), p("xf", "Loop fade", 0.0, 0.5, 0.02, Lin, Unit::Pct, "Hides the seam of the loop."),
    switch("rev", "Backwards", false, "Plays the recording from its end."), switch("key", "Follow key", true, "Off plays every note at the same pitch."), switch("cut", "Cut itself", true, "A new hit silences the last one, as on a real drum machine."),
    p("a", "Attack", 0.0005, 5.0, 0.0005, Exp, Unit::Secs, "Time to rise."), p("h", "Hold", 0.0, 5.0, 0.0, Pow(3.0), Unit::Secs, "Stays at the top this long."), p("d", "Decay", 0.005, 10.0, 1.0, Exp, Unit::Secs, "Time to fall to the sustain level."), p("s", "Sustain", 0.0, 1.0, 1.0, Lin, Unit::Pct, "The level that stays."), p("r", "Release", 0.001, 10.0, 0.05, Exp, Unit::Secs, "Time to die away after the note."),
    pick("ft", "Filter", MODES, 1, "What the filter lets through."), p("cut_hz", "Cutoff", 20.0, 20000.0, 20000.0, Exp, Unit::Hz, "How much of the highs gets through."), p("res", "Resonance", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Makes the edge ring."), p("fenv", "Filter envelope", -1.0, 1.0, 0.0, Lin, Unit::Pct, "Opens or closes the filter with every note."), p("fdec", "Filter decay", 0.005, 5.0, 0.2, Exp, Unit::Secs, "How fast it comes back."),
    p("penv", "Pitch drop", -48.0, 48.0, 0.0, Lin, Unit::Semi, "Starts higher or lower and slides into place."), p("pdec", "Drop time", 0.002, 2.0, 0.05, Exp, Unit::Secs, "How fast it slides."),
    p("glide", "Glide", 0.0, 1.0, 0.0, Pow(2.5), Unit::Secs, "Time to slide from one note to the next."), p("vel", "Velocity", 0.0, 1.0, 0.8, Lin, Unit::Pct, "How much harder notes are louder."), p("vol", "Volume", -36.0, 18.0, 0.0, Lin, Unit::Db, "Level."),
];
#[derive(Clone, Copy)] struct Voice { id: u32, age: u32, key: f32, vel: f32, pan: f32, fine: f32, pos: f64, gl: Glide, env: Env, f: [Multi; 2], fe: f32, pe: f32, on: bool, cutting: bool, cut: f32, dir: bool, from: f64, to: f64 }
impl Default for Voice { fn default() -> Self { Voice { id: 0, age: 0, key: 60.0, vel: 1.0, pan: 0.0, fine: 0.0, pos: 0.0, gl: Glide::at(60.0), env: Env::default(), f: Default::default(), fe: 1.0, pe: 1.0, on: false, cutting: false, cut: 1.0, dir: true, from: 0.0, to: 0.0 } } }
pub struct Sampler { sr: f32, v: [f32; PARAMS.len()], voices: [Voice; 24], s: Arc<Sample>, clock: u32, last: f32, bend: f32, vol: Smooth, view: Arc<View> }
impl Sampler { pub fn new(sr: f32) -> Self { sample::warm(); Sampler { sr, v: std::array::from_fn(|i| PARAMS[i].def), voices: [Voice::default(); 24], s: Arc::new(Sample::default()), clock: 0, last: 60.0, bend: 0.0, vol: Smooth::new(1.0), view: Default::default() } } }
impl Player for Sampler {
    fn hear(&mut self, _: &Ctx, e: Ev) { let v = &self.v; match e {
        Ev::On { id, key, vel, pan, fine } => { if self.s.is_empty() { return; } let retrigger = v[9] > 0.5 && self.voices.iter().any(|x| x.on); if v[9] > 0.5 { for x in &mut self.voices { x.cutting = true; } } self.clock += 1; let i = choose(&self.voices, |v| v.on, |v| !v.cutting && v.env.held(), |v| v.age); let n = self.s.len() as f64; let (a, b) = (v[3].min(v[4]) as f64 * n, v[4].max(v[3]) as f64 * n); let rev = v[7] > 0.5; let from = if v[22] > 0.0 { self.last } else { key as f32 }; self.last = key as f32; let mut g = Glide::at(from); if v[22] > 0.0 { g.to(key as f32, v[22] * self.sr); }
            // A new cut-self voice fades in as the old voices fade out. An isolated hit keeps its attack.
            let mut env = Env::default(); env.on(); if v[10] <= 0.00051 { env.v = 1.0; } self.voices[i] = Voice { id, age: self.clock, key: key as f32, vel: lerp(1.0, vel * vel, v[23]), pan, fine, pos: if rev { b - 1.0 } else { a }, gl: g, env, on: b - a > 1.0, dir: !rev, from: a, to: b, cut: if retrigger { 0.0 } else { 1.0 }, ..Default::default() }; }
        Ev::Off { id } => if v[0] > 0.5 { for x in &mut self.voices { if x.id == id { x.env.off(); } } }, Ev::Slide { key, secs } => { let n = secs * self.sr; for x in &mut self.voices { x.gl.to(key as f32, n); } self.last = key as f32; } Ev::Bend(b) => self.bend = b, Ev::Wheel(_) => {}
        Ev::Stop => for x in &mut self.voices { if v[0] > 0.5 { x.env.off(); } else { x.cutting = true; } }, Ev::Panic => for x in &mut self.voices { x.on = false; } } }
    fn play(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let v = self.v; let s = &*self.s; let sr = self.sr; let ec = Adsr { a: v[10], h: v[11], d: v[12], s: v[13], r: v[14] }.at(sr); let root = s.root.unwrap_or(60) as f32; let fade = pole(0.002, sr); let lp = v[0] > 1.5; let filt = v[16] < 19900.0 || v[18] != 0.0 || v[15] as usize > 1; let base = s.sr / sr;
        for x in &mut self.voices { if !x.on { continue; } let mut at = 0; while at < l.len() && x.on {
            let n = (l.len() - at).min(32); let k = if v[8] > 0.5 { x.gl.go(n as f32) - root } else { 0.0 }; let st = k + v[1] + v[2] * 0.01 + x.fine + self.bend + x.pe * v[20]; x.pe *= pole(v[21] / n as f32 * 0.4, sr); let step = ((st / 12.0).exp2() * base) as f64; let fc = MultiC::new(v[15] as usize, v[16] * (x.fe * v[18] * 7.0).exp2(), v[17], sr); x.fe *= pole(v[19] / n as f32 * 0.4, sr); let (pl, pr) = pan(x.pan); let close = (step - 1.0).abs() < 1e-6;
            let ls = x.from + (x.to - x.from) * v[5] as f64; let span = (x.to - ls).max(16.0); let xf = (span * v[6] as f64).min(ls).max(0.0);
            for i in at..at + n {
                let mut y = if close { s.at(x.pos) } else { s.sinc(x.pos, step as f32) };
                if lp { if x.dir { if xf > 1.0 && x.pos > x.to - xf { let t = ((x.pos - (x.to - xf)) / xf) as f32; let z = s.at(x.pos - span); let (a, b) = ((1.0 - t).sqrt(), t.sqrt()); y = [y[0] * a + z[0] * b, y[1] * a + z[1] * b]; } x.pos += step; if x.pos >= x.to { x.pos -= span; } } else { x.pos -= step; if x.pos <= ls { x.pos += span; } } }
                else { let edge = if x.dir { x.to - x.pos } else { x.pos - x.from }; if edge < 64.0 * step { let g = (edge / (64.0 * step)).max(0.0) as f32; y[0] *= g; y[1] *= g; } x.pos += if x.dir { step } else { -step }; if edge <= 0.0 { x.on = false; break; } }
                let e = x.env.next(&ec); if x.cutting { x.cut *= fade; } else { x.cut += (1.0 - x.cut) * (1.0 - fade); } let a = e * x.cut * x.vel; if filt { y = [x.f[0].run(&fc, y[0]), x.f[1].run(&fc, y[1])]; } l[i] += y[0] * a * pl; r[i] += y[1] * a * pr;
            }
            if !x.env.busy() || x.cut < 1e-4 { x.on = false; } at += n; }
            if x.age == self.clock { self.view.num[0].set(if x.on { (x.pos / s.len().max(1) as f64) as f32 } else { -1.0 }); } }
        for i in 0..l.len() { let g = self.vol.next(); l[i] *= g; r[i] *= g; }
    }
}
impl Device for Sampler {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; if i == 24 { self.vol.to(gain(v), 480); } }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) { if self.busy() || !c.events.is_empty() { split(c, l.len(), self, l, r); } }
    fn reset(&mut self) { for x in &mut self.voices { x.on = false; } self.vol.jump(self.vol.goal); self.view.num[0].set(-1.0); self.clock = 0; }
    fn load(&mut self, m: Material) -> Material { let new = match m { Material::One(s) => s, _ => Arc::new(Sample::default()) }; for x in &mut self.voices { x.on = false; } Material::One(std::mem::replace(&mut self.s, new)) }
    fn view(&self) -> Option<Arc<View>> { Some(self.view.clone()) }
    fn busy(&self) -> bool { self.voices.iter().any(|v| v.on) }
}

pub const SLICER: &[P] = &[
    pick("by", "Cut by", &["Hits", "1/4", "1/8", "1/16"], 0, "Hits finds where the sound jumps. The others cut in even steps."), p("sense", "Sensitivity", 0.0, 1.0, 0.5, Lin, Unit::Pct, "Higher finds softer hits too."),
    p("beats", "Loop length", 1.0, 64.0, 8.0, Step, Unit::Count, "How many beats the loop is long, for cutting in even steps."), p("base", "First key", 24.0, 84.0, 60.0, Step, Unit::Count, "The key that plays the first slice. The next slices follow upwards."),
    p("tune", "Tune", -24.0, 24.0, 0.0, Step, Unit::Semi, "Semitones up or down."), p("rel", "Release", 0.001, 2.0, 0.02, Exp, Unit::Secs, "How softly a slice ends with its note."), switch("full", "Play whole slice", true, "Plays a slice to its end, even if the note is short."), switch("rev", "Backwards", false, "Plays every slice from its end."),
    p("vel", "Velocity", 0.0, 1.0, 0.6, Lin, Unit::Pct, "How much harder notes are louder."), p("vol", "Volume", -36.0, 18.0, 0.0, Lin, Unit::Db, "Level."),
];
/// Where the slices of a loop begin, in frames.
pub fn slices(s: &Sample, v: &[f32]) -> Vec<usize> { if s.is_empty() { return vec![]; } match v[0] as usize { 0 => s.onsets(v[1]), k => { let per = [1.0, 2.0, 4.0][k - 1]; let n = (v[2] * per).max(1.0) as usize; (0..n).map(|i| i * s.len() / n).collect() } } }
/// One turn through a sample's slices. The cuts are worked out elsewhere and travel inside the sample set.
pub struct Slicer { sr: f32, v: [f32; SLICER.len()], set: Arc<super::keys::Set>, voices: [Voice; 12], clock: u32, vol: Smooth, view: Arc<View> }
impl Slicer { pub fn new(sr: f32) -> Self { sample::warm(); Slicer { sr, v: std::array::from_fn(|i| SLICER[i].def), set: Default::default(), voices: [Voice::default(); 12], clock: 0, vol: Smooth::new(1.0), view: Default::default() } } }
impl Player for Slicer {
    fn hear(&mut self, _: &Ctx, e: Ev) { match e {
        Ev::On { id, key, vel, pan, fine } => { let i = key as i32 - self.v[3] as i32; let Some(s) = self.set.regions.first().map(|r| r.sample.clone()) else { return }; let cuts = &self.set.cuts; if i < 0 || i as usize >= cuts.len() { return; } let i = i as usize; let (a, b) = (cuts[i] as f64, cuts.get(i + 1).map_or(s.len(), |c| *c) as f64); let retrigger = self.voices.iter().any(|x| x.on); for x in &mut self.voices { x.cutting = true; } self.clock += 1; let k = choose(&self.voices, |v| v.on, |v| !v.cutting, |v| v.age); let rev = self.v[7] > 0.5; let mut env = Env::default(); env.on(); if a < 1.0 || rev { env.v = 1.0; } self.voices[k] = Voice { id, age: self.clock, vel: lerp(1.0, vel * vel, self.v[8]), pan, fine, pos: if rev { b - 1.0 } else { a }, dir: !rev, env, on: b - a > 1.0, from: a, to: b, cut: if retrigger { 0.0 } else { 1.0 }, ..Default::default() }; self.view.num[1].set(i as f32); }
        Ev::Off { id } => if self.v[6] < 0.5 { for x in &mut self.voices { if x.id == id { x.env.off(); } } }, Ev::Stop => for x in &mut self.voices { x.cutting = true; }, Ev::Panic => for x in &mut self.voices { x.on = false; }, _ => {} } }
    fn play(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let Some(s) = self.set.regions.first().map(|r| &*r.sample) else { return }; let v = self.v; let ec = Adsr { a: 0.0006, h: 0.0, d: 1.0, s: 1.0, r: v[5] }.at(self.sr); let fade = pole(0.002, self.sr);
        for x in &mut self.voices { if !x.on { continue; } let step = (((v[4] + x.fine) / 12.0).exp2() * s.sr / self.sr) as f64; let (pl, pr) = pan(x.pan);
            for i in 0..l.len() { let edge = if x.dir { x.to - x.pos } else { x.pos - x.from }; if edge <= 0.0 { x.on = false; break; } let mut y = if (step - 1.0).abs() < 1e-6 { s.at(x.pos) } else { s.sinc(x.pos, step as f32) }; if edge < 96.0 * step { let g = (edge / (96.0 * step)) as f32; y[0] *= g; y[1] *= g; } x.pos += if x.dir { step } else { -step }; let e = x.env.next(&ec); if x.cutting { x.cut *= fade; } else { x.cut += (1.0 - x.cut) * (1.0 - fade); } let a = e * x.cut * x.vel; l[i] += y[0] * a * pl; r[i] += y[1] * a * pr; }
            if !x.env.busy() || x.cut < 1e-4 { x.on = false; } if x.age == self.clock { self.view.num[0].set(if x.on { (x.pos / s.len().max(1) as f64) as f32 } else { -1.0 }); } }
        for i in 0..l.len() { let g = self.vol.next(); l[i] *= g; r[i] *= g; }
    }
}
impl Device for Slicer {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; if i == 9 { self.vol.to(gain(v), 480); } }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) { if self.busy() || !c.events.is_empty() { split(c, l.len(), self, l, r); } }
    fn reset(&mut self) { for x in &mut self.voices { x.on = false; } self.vol.jump(self.vol.goal); self.view.num[0].set(-1.0); }
    fn load(&mut self, m: Material) -> Material { let new = match m { Material::Many(s) => s, _ => Default::default() }; for x in &mut self.voices { x.on = false; } Material::Many(std::mem::replace(&mut self.set, new)) }
    fn view(&self) -> Option<Arc<View>> { Some(self.view.clone()) }
    fn busy(&self) -> bool { self.voices.iter().any(|v| v.on) }
}
