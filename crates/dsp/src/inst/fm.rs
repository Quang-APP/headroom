use super::{Glide, choose};
use crate::{env::*, filter::*, fx::space::Polish, util::*, *};
use Curve::*;

/// Who shakes whom: `(from, to)`, and who is heard.
pub const PLANS: &[(&str, &[(usize, usize)], &[usize])] = &[
    ("4 > 3 > 2 > 1", &[(3, 2), (2, 1), (1, 0)], &[0]), ("(4 + 3) > 2 > 1", &[(3, 1), (2, 1), (1, 0)], &[0]), ("4 > 1, 3 > 2 > 1", &[(3, 0), (2, 1), (1, 0)], &[0]), ("4 > 3 > 1, 2 > 1", &[(3, 2), (2, 0), (1, 0)], &[0]),
    ("2 > 1, 4 > 3", &[(1, 0), (3, 2)], &[0, 2]), ("4 > 1, 2, 3", &[(3, 0), (3, 1), (3, 2)], &[0, 1, 2]), ("4 > 3, 1, 2", &[(3, 2)], &[0, 1, 2]), ("All heard", &[], &[0, 1, 2, 3]),
];
const NAMES: [&str; 8] = { let mut o = [""; 8]; let mut i = 0; while i < 8 { o[i] = PLANS[i].0; i += 1; } o };
macro_rules! op { ($o:literal, $r:expr, $l:expr, $d:expr, $s:expr) => { [
    p(concat!($o, "_ratio"), "Ratio", 0.25, 16.0, $r, Exp, Unit::None, "Pitch of this sine against the note. Whole numbers sound clean, others like bells and metal."), p(concat!($o, "_fine"), "Fine", -50.0, 50.0, 0.0, Lin, Unit::Cents, "Slightly off makes it move."),
    p(concat!($o, "_level"), "Level", 0.0, 1.0, $l, Lin, Unit::Pct, "For a sine that is heard: loudness. For one that shakes another: brightness."), p(concat!($o, "_a"), "Attack", 0.0005, 8.0, 0.001, Exp, Unit::Secs, "Time to rise."), p(concat!($o, "_d"), "Decay", 0.005, 15.0, $d, Exp, Unit::Secs, "Time to fall."),
    p(concat!($o, "_s"), "Sustain", 0.0, 1.0, $s, Lin, Unit::Pct, "What stays while the note is held."), p(concat!($o, "_r"), "Release", 0.005, 10.0, 0.25, Exp, Unit::Secs, "Time to die away after the note."), p(concat!($o, "_vel"), "Velocity", 0.0, 1.0, 0.5, Lin, Unit::Pct, "Harder notes make this sine stronger."),
] } }
const REST: [P; 13] = [
    P { id: "plan", name: "Plan", min: 0.0, max: 7.0, def: 4.0, curve: Step, unit: Unit::Pick(&NAMES), help: "Which sine shakes which. The ones at the end of a chain are heard." }, p("fb", "Feedback", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Sine 4 shakes itself: from a sine to a saw to noise."), p("bright", "Brightness", 0.0, 2.0, 1.0, Lin, Unit::Pct, "All the shaking at once. The one knob to automate."),
    p("key", "Soften highs", 0.0, 1.0, 0.4, Lin, Unit::Pct, "Higher notes get less bright, as real keys do."), p("cut", "Cutoff", 200.0, 20000.0, 20000.0, Exp, Unit::Hz, "A low pass over everything."), p("trem", "Tremolo", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Swings from left to right, like an electric piano."), p("tremr", "Tremolo rate", 0.1, 12.0, 4.5, Exp, Unit::Hz, "How fast it swings."), p("vib", "Vibrato", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Shakes the pitch a little."),
    p("glide", "Glide", 0.0, 1.0, 0.0, Pow(2.5), Unit::Secs, "Time to slide from one note to the next."), p("chorus", "Chorus", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Wider and softer."), p("echo", "Echo", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Echoes in time with the song."), p("room", "Room", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Space around the sound."), p("vol", "Volume", -36.0, 12.0, -6.0, Lin, Unit::Db, "Level of the whole synth."),
];
const fn all() -> [P; 45] { let o: [[P; 8]; 4] = [op!("o1", 1.0, 0.8, 2.0, 0.6), op!("o2", 1.0, 0.4, 0.6, 0.2), op!("o3", 2.0, 0.0, 1.0, 0.3), op!("o4", 1.0, 0.0, 0.5, 0.0)]; let mut r = [REST[0]; 45]; let mut i = 0; while i < 32 { r[i] = o[i / 8][i % 8]; i += 1; } while i < 45 { r[i] = REST[i - 32]; i += 1; } r }
pub const PARAMS: &[P] = &all();
#[derive(Clone, Copy, Default)] struct Voice { id: u32, age: u32, key: f32, vel: f32, pan: f32, fine: f32, gl: Glide, env: [Env; 4], ph: [f32; 4], fb: [f32; 2], since: f32, f: [Svf; 1], on: bool }
pub struct Fm { sr: f32, v: Vec<f32>, voices: Vec<Voice>, clock: u32, bend: f32, last: f32, trem: f32, polish: Polish, vol: Smooth, idx: [Smooth; 4] }
impl Fm { pub fn new(sr: f32) -> Self { Fm { sr, v: PARAMS.iter().map(|p| p.def).collect(), voices: vec![Voice::default(); 24], clock: 0, bend: 0.0, last: 60.0, trem: 0.0, polish: Polish::new(sr), vol: Smooth::new(0.5), idx: [Smooth::new(0.0); 4] } }
    fn heard(&self) -> &'static [usize] { PLANS[self.v[32] as usize].2 } }
impl Voice { fn busy(&self, heard: &[usize]) -> bool { self.on && heard.iter().any(|o| self.env[*o].busy()) } fn held(&self) -> bool { self.env.iter().any(|e| e.held()) } }
impl Player for Fm {
    fn hear(&mut self, _: &Ctx, e: Ev) { let heard = self.heard(); match e {
        Ev::On { id, key, vel, pan, fine } => { self.clock += 1; let i = choose(&self.voices, |v| v.busy(heard), |v| v.held(), |v| v.age); let g = self.v[40] * self.sr; let from = if g > 1.0 { self.last } else { key as f32 }; self.last = key as f32; let v = &mut self.voices[i]; let ringing = v.busy(heard); *v = Voice { id, age: self.clock, key: key as f32, vel, pan, fine, gl: Glide::at(from), env: if ringing { v.env } else { Default::default() }, ph: if ringing { v.ph } else { Default::default() }, on: true, ..Default::default() }; if g > 1.0 { v.gl.to(key as f32, g); } for e in &mut v.env { e.on(); } }
        Ev::Off { id } => for v in &mut self.voices { if v.id == id { for e in &mut v.env { e.off(); } } }, Ev::Slide { key, secs } => { let n = secs * self.sr; for v in &mut self.voices { v.gl.to(key as f32, n); v.key = key as f32; } self.last = key as f32; } Ev::Bend(b) => self.bend = b, Ev::Wheel(_) => {}
        Ev::Stop => for v in &mut self.voices { for e in &mut v.env { e.off(); } }, Ev::Panic => { for v in &mut self.voices { *v = Voice::default(); } self.polish.reset(); } } }
    fn play(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let sr = self.sr; let p = &self.v[..]; let (_, links, heard) = PLANS[p[32] as usize]; let ec: [AdsrC; 4] = std::array::from_fn(|i| { let b = i * 8; Adsr { a: p[b + 3], h: 0.0, d: p[b + 4], s: p[b + 5], r: p[b + 6] }.at(sr) });
        let hear: [bool; 4] = std::array::from_fn(|i| heard.contains(&i)); let fbk = p[33] * p[33] * 0.55; let fc = SvfC::new(p[36], 0.65, sr); let cut = p[36] < 19000.0; let norm = 0.9 / (heard.len() as f32).sqrt(); let n = l.len(); let idx: [f32; 4] = std::array::from_fn(|i| self.idx[i].skip(n as u32));
        for v in &mut self.voices {
            if !v.busy(heard) { continue; }
            let vib = if p[39] > 0.0 { sin1(v.since * 5.3) * p[39] * 0.5 * (v.since * 3.0 - 0.3).clamp(0.0, 1.0) } else { 0.0 }; v.since += n as f32 / sr;
            let base = hz(v.gl.go(n as f32) + v.fine + self.bend + vib) / sr; let soft = (-(v.key - 60.0) / 12.0 * p[35]).exp2().min(1.6);
            let inc: [f32; 4] = std::array::from_fn(|i| base * p[i * 8] * (p[i * 8 + 1] / 1200.0).exp2()); let lv: [f32; 4] = std::array::from_fn(|i| { let q = idx[i]; let ve = lerp(1.0, v.vel * v.vel, p[i * 8 + 7]); if hear[i] { q * q * ve } else { q * q * ve * 1.5 * p[34] * soft } });
            let (gl, gr) = pan(v.pan);
            // One operator after the other for a run of samples: whoever bends another comes before it.
            for (l, r) in l.chunks_mut(RUN).zip(r.chunks_mut(RUN)) { let n = l.len(); let mut m = [[0.0f32; RUN]; 4]; let mut out = [0.0f32; RUN];
                for o in (0..4).rev() {
                    let mut x = m[o]; let mut ph = v.ph[o]; for q in &mut x[..n] { ph += inc[o]; if ph >= 1.0 { ph -= ph.floor(); } *q += ph; } v.ph[o] = ph;
                    if o == 3 && fbk > 0.0 { let [mut a, mut b] = v.fb; for q in &mut x[..n] { let y = sin1(*q + (a + b) * 0.5 * fbk); b = a; a = y; *q = y; } v.fb = [a, b]; } else { sines(&mut x[..n]); }
                    for q in &mut x[..n] { *q *= v.env[o].next(&ec[o]) * lv[o]; } for &(a, b) in links { if a == o { for i in 0..n { m[b][i] += x[i]; } } } if hear[o] { for i in 0..n { out[i] += x[i]; } }
                }
                for i in 0..n { let mut y = out[i] * norm; if cut { y = v.f[0].lp(&fc, y); } l[i] += y * gl; r[i] += y * gr; } }
        }
    }
}
impl Device for Fm {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; if i < 32 && i % 8 == 2 { self.idx[i / 8].to(v, 480); } match i { 44 => self.vol.to(gain(v), 480), 41 => self.polish.chorus.to(v, 480), 42 => self.polish.echo.to(v, 480), 43 => self.polish.room.to(v, 480), _ => {} } }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let heard = self.heard(); let on = self.voices.iter().any(|v| v.busy(heard)) || !c.events.is_empty(); if on { split(c, l.len(), self, l, r); }
        if self.v[37] > 0.0 && on { let d = self.v[37]; for i in 0..l.len() { self.trem = (self.trem + self.v[38] / self.sr).fract(); let s = sin1(self.trem) * d * 0.7; l[i] *= 1.0 - s.max(0.0); r[i] *= 1.0 + s.min(0.0); } }
        self.polish.run(c, l, r, on); for i in 0..l.len() { let g = self.vol.next(); l[i] *= g; r[i] *= g; }
    }
    fn reset(&mut self) { for v in &mut self.voices { *v = Voice::default(); } self.polish.reset(); self.vol.jump(self.vol.goal); for s in &mut self.idx { s.jump(s.goal); } self.clock = 0; self.bend = 0.0; }
    fn busy(&self) -> bool { let h = self.heard(); self.voices.iter().any(|v| v.busy(h)) || self.polish.busy() }
}
