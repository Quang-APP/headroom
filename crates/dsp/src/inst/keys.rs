use super::{Glide, choose};
use crate::{env::*, filter::*, fx::space::Polish, sample, util::*, *};
use Curve::*;
/// One recording of an instrument, and which notes play it.
#[derive(Clone)] pub struct Region { pub lo: u8, pub hi: u8, pub vlo: u8, pub vhi: u8, pub root: f32, pub gain: f32, pub pan: f32, /// Recordings of the same note that take turns.
    pub turn: u8, pub turns: u8, pub sample: Arc<Sample>, pub start: u32, pub end: u32, pub lp: Option<(u32, u32)>, pub env: Adsr, /// Notes that silence each other, 0 for none.
    pub choke: u8, pub track: f32, /// Plays when the key is let go.
    pub release: bool, pub cut: f32 }
#[derive(Clone, Default)] pub struct Set { pub name: String, pub regions: Vec<Region>, /// Regions by key, so that a note finds its own at once.
    pub by_key: Vec<Vec<u16>>, pub cuts: Vec<usize>, /// Plays to the end, like drums do.
    pub once: bool }
impl Set { pub fn index(&mut self) { self.by_key = (0..128u8).map(|k| self.regions.iter().enumerate().filter(|(_, r)| r.lo <= k && k <= r.hi).map(|(i, _)| i as u16).collect()).collect(); } }
pub const PARAMS: &[P] = &[
    p("att", "Attack", 0.0, 3.0, 0.0, Pow(3.0), Unit::Secs, "Softens the start of each note."), p("rel", "Release", 0.0, 4.0, 1.0, Pow(1.5), Unit::None, "How long notes ring after you let go. 1.00 is as recorded."),
    p("tone", "Tone", -1.0, 1.0, 0.0, Lin, Unit::Pct, "Left is darker, right is brighter."), p("dyn", "Dynamics", 0.0, 1.0, 0.7, Lin, Unit::Pct, "How much louder hard notes are than soft ones."), p("vshift", "Playing", -64.0, 64.0, 0.0, Lin, Unit::Count, "Left takes the gently played recordings, right the hard ones."),
    p("tune", "Octave", -3.0, 3.0, 0.0, Step, Unit::Count, "Whole octaves up or down."), p("fine", "Fine", -100.0, 100.0, 0.0, Lin, Unit::Cents, "A hundredth of a semitone at a time."), p("wide", "Width", 0.0, 2.0, 1.0, Lin, Unit::Pct, "How far it is spread left and right."), p("loose", "Loose", 0.0, 1.0, 0.1, Lin, Unit::Pct, "Tiny differences in pitch and level, as from a hand."),
    p("drive", "Warmth", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Soft saturation."), p("chorus", "Chorus", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Wider and softer."), p("echo", "Echo", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Echoes in time with the song."), p("room", "Room", 0.0, 1.0, 0.12, Lin, Unit::Pct, "Space around the sound."),
    p("glide", "Glide", 0.0, 1.0, 0.0, Pow(2.5), Unit::Secs, "Time to slide from one note to the next."), p("vol", "Volume", -36.0, 18.0, 0.0, Lin, Unit::Db, "Level."),
];
#[derive(Clone, Copy)] struct Voice { on: bool, id: u32, age: u32, reg: u16, key: f32, vel: f32, pos: f64, gl: Glide, env: Env, c: AdsrC, pan: (f32, f32), fine: f32, cutting: bool, cut: f32, edge_in: f32, lp: [One; 2], a: f32 }
pub struct Keys { sr: f32, v: [f32; PARAMS.len()], set: Arc<Set>, voices: Vec<Voice>, clock: u32, turn: [u8; 128], rng: Rng, polish: Polish, shelf: [BqS; 2], tone: Bq, bend: f32, last: f32, vol: Smooth, wide: Smooth, down: [(u32, u8, f32); 32] }
impl Keys { pub fn new(sr: f32) -> Self { sample::warm(); let v = Voice { on: false, id: 0, age: 0, reg: 0, key: 0.0, vel: 0.0, pos: 0.0, gl: Glide::at(60.0), env: Env::default(), c: AdsrC::default(), pan: (1.0, 1.0), fine: 0.0, cutting: false, cut: 1.0, edge_in: 1.0, lp: Default::default(), a: 1.0 }; Keys { sr, v: std::array::from_fn(|i| PARAMS[i].def), set: Default::default(), voices: vec![v; 64], clock: 0, turn: [0; 128], rng: Rng::new(31), polish: Polish::new(sr), shelf: Default::default(), tone: Bq::FLAT, bend: 0.0, last: 60.0, vol: Smooth::new(1.0), wide: Smooth::new(1.0), down: [(0, 0, 0.0); 32] } }
    fn fire(&mut self, id: u32, key: u8, vel: f32, pan_: f32, fine: f32, release: bool) {
        let set = self.set.clone(); let k = (key as i32 + self.v[5] as i32 * 12).clamp(0, 127) as u8; let Some(list) = set.by_key.get(k as usize) else { return }; let mv = ((vel * 127.0 + self.v[4]).round().clamp(1.0, 127.0)) as u8;
        if !release { self.turn[k as usize] = self.turn[k as usize].wrapping_add(1); } let turn = self.turn[k as usize];
        for &ri in list {
            let r = &set.regions[ri as usize]; if r.release != release || mv < r.vlo || mv > r.vhi || (r.turns > 1 && turn % r.turns != r.turn) { continue; }
            if r.choke > 0 { for x in &mut self.voices { if x.on && set.regions[x.reg as usize].choke == r.choke && x.id != id { x.cutting = true; } } }
            self.clock += 1; let i = choose(&self.voices, |v| v.on, |v| v.env.held(), |v| v.age);
            let lo = self.v[8]; let g = gain(r.gain) * lerp(1.0, vel.powf(1.6), self.v[3]) * (1.0 + self.rng.both() * lo * 0.12); let e = Adsr { a: r.env.a + self.v[0], r: (r.env.r * self.v[1]).max(0.004), ..r.env }; let (a, b) = pan((r.pan + pan_).clamp(-1.0, 1.0));
            let from = if self.v[13] > 0.0 && !release { self.last } else { k as f32 }; let mut gl = Glide::at(from); if self.v[13] > 0.0 { gl.to(k as f32, self.v[13] * self.sr); } let mut env = Env::default(); env.on(); if e.a <= 0.002 { env.v = 0.6; }
            let a1 = if r.cut > 0.0 { one(r.cut, self.sr) } else { 1.0 };
            // SFZ regions may start at an arbitrary offset. A sub-ms ramp
            // only for an appreciably nonzero start de-clicks the seam
            // without softening normal recorded zero-start attacks.
            let y = r.sample.at(r.start as f64);
            let edge_in = if y[0].abs().max(y[1].abs()) > 0.01 { 0.0 } else { 1.0 };
            self.voices[i] = Voice { on: true, id, age: self.clock, reg: ri, key: k as f32, vel: g, pos: r.start as f64, gl, env, c: e.at(self.sr), pan: (a, b), fine: fine + self.rng.both() * lo * 0.08, cutting: false, cut: 1.0, edge_in, lp: Default::default(), a: a1 };
        }
        if !release { self.last = k as f32; }
    } }
impl Player for Keys {
    fn hear(&mut self, _: &Ctx, e: Ev) { match e {
        Ev::On { id, key, vel, pan, fine } => { if let Some(d) = self.down.iter_mut().find(|d| d.0 == 0) { *d = (id, key, vel); } self.fire(id, key, vel, pan, fine, false) }
        Ev::Off { id } => { if !self.set.once { for x in &mut self.voices { if x.id == id && x.env.held() { x.env.off(); } } } if let Some(d) = self.down.iter_mut().find(|d| d.0 == id) { let (i, k, v) = *d; *d = (0, 0, 0.0); if !self.set.once { self.fire(i, k, v, 0.0, 0.0, true); } } }
        Ev::Slide { key, secs } => { let n = secs * self.sr; for x in &mut self.voices { x.gl.to(key as f32, n); } self.last = key as f32; } Ev::Bend(b) => self.bend = b, Ev::Wheel(_) => {}
        Ev::Stop => { self.down = [(0, 0, 0.0); 32]; for x in &mut self.voices { if self.set.once { x.cutting = true; } else { x.env.off(); } } } Ev::Panic => { for x in &mut self.voices { x.on = false; } self.polish.reset(); } } }
    fn play(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let set = &*self.set; let fade = pole(0.006, self.sr); let n = l.len(); let edge_step = 1.0 / (self.sr * 0.0008).max(1.0);
        for x in &mut self.voices { if !x.on { continue; } let g = &set.regions[x.reg as usize]; let s = &*g.sample; let k = (x.gl.go(n as f32) - g.root) * g.track + x.fine + self.v[6] * 0.01 + self.bend; let step = ((k / 12.0).exp2() * s.sr / self.sr) as f64; let close = (step - 1.0).abs() < 1e-6; let end = g.end.min(s.len() as u32) as f64;
            let edge_out = (step * (self.sr as f64 * 0.0015).max(1.0)).max(1e-9);
            for i in 0..n {
                let y = if close { s.at(x.pos) } else { s.sinc(x.pos, step as f32) };
                // A nonlooping region can end within a recorded waveform.
                // Fade the last 1.5 ms in output time; leave authored loops
                // untouched. No allocation or extra sample reads per frame.
                let mut edge = x.edge_in;
                if x.edge_in < 1.0 { x.edge_in = (x.edge_in + edge_step).min(1.0); }
                if g.lp.is_none() && end - x.pos < edge_out { edge *= ((end - x.pos) / edge_out).clamp(0.0, 1.0) as f32; }
                x.pos += step;
                if let Some((a, b)) = g.lp { if x.pos >= b as f64 { x.pos -= (b - a) as f64; } } else if x.pos >= end { x.on = false; }
                let e = x.env.next(&x.c); if x.cutting { x.cut *= fade; } let a = e * x.cut * x.vel * edge; let y = if x.a < 1.0 { [x.lp[0].lp(x.a, y[0]), x.lp[1].lp(x.a, y[1])] } else { y }; l[i] += y[0] * a * x.pan.0; r[i] += y[1] * a * x.pan.1; if !x.on { break; }
            }
            if !x.env.busy() || x.cut < 1e-4 { x.on = false; } }
    }
}
impl Device for Keys {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; match i { 2 => self.tone = if v.abs() < 0.01 { Bq::FLAT } else { Bq::new(Shape::HighShelf, 2200.0, 0.5, v * 14.0, self.sr) }, 7 => self.wide.to(v, 480), 9 => self.polish.drive.to(v, 480), 10 => self.polish.chorus.to(v, 480), 11 => self.polish.echo.to(v, 480), 12 => self.polish.room.to(v, 480), 14 => self.vol.to(gain(v), 480), _ => {} } }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) { let on = self.voices.iter().any(|v| v.on) || !c.events.is_empty(); if on { split(c, l.len(), self, l, r); if self.tone != Bq::FLAT { for x in l.iter_mut() { *x = self.shelf[0].run(&self.tone, *x); } for x in r.iter_mut() { *x = self.shelf[1].run(&self.tone, *x); } } } for i in 0..l.len() { let w = self.wide.next(); let g = self.vol.next(); let m = (l[i] + r[i]) * 0.5; let s = (l[i] - r[i]) * 0.5 * w; l[i] = (m + s) * g; r[i] = (m - s) * g; } self.polish.run(c, l, r, on); }
    fn reset(&mut self) { for x in &mut self.voices { x.on = false; } self.polish.reset(); self.vol.jump(self.vol.goal); self.wide.jump(self.wide.goal); self.down = [(0, 0, 0.0); 32]; self.turn = [0; 128]; self.rng = Rng::new(31); self.shelf = Default::default(); }
    fn load(&mut self, m: Material) -> Material { let new = match m { Material::Many(s) => s, _ => Default::default() }; for x in &mut self.voices { x.on = false; } Material::Many(std::mem::replace(&mut self.set, new)) }
    fn busy(&self) -> bool { self.voices.iter().any(|v| v.on) || self.polish.busy() }
}
