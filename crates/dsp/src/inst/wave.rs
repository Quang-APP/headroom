use super::{Glide, choose};
use crate::{env::*, filter::*, fx::{space::Polish, tone::{MODES, Multi, MultiC, clip}}, table, util::*, *};
use Curve::*;

pub const WARPS: &[&str] = &["None", "Bend", "Squeeze", "Sync", "Mirror", "Steps", "FM", "Ring"];
pub const NOISES: &[&str] = &["White", "Dark", "Crackle"];
pub const SUBS: &[&str] = &["Sine", "Triangle", "Square", "Saw"];
pub const FROM: &[&str] = &["None", "Envelope 2", "Envelope 3", "LFO 1", "LFO 2", "Velocity", "Key", "Random", "Wheel", "Macro 1", "Macro 2", "Macro 3", "Macro 4"];
pub const TO: &[&str] = &["None", "Pitch", "A position", "A pitch", "A level", "A warp", "B position", "B pitch", "B level", "B warp", "Noise level", "Cutoff", "Resonance", "Drive", "Pan", "Volume", "Detune", "LFO 1 speed", "LFO 1 depth", "Cutoff 2"];
pub const A_TABLE: usize = 1;
pub const B_TABLE: usize = 14;
macro_rules! osc { ($o:literal, $on:expr, $t:expr) => { [
    switch(concat!($o, "_on"), "On", $on, "Switches this oscillator."),
    P { id: concat!($o, "_table"), name: "Table", min: 0.0, max: (table::NAMES.len() - 1) as f32, def: $t, curve: Step, unit: Unit::Pick(table::NAMES), help: "The family of waves this oscillator moves through." },
    p(concat!($o, "_pos"), "Position", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Which wave of the table sounds. Let an envelope or LFO move it and the sound comes alive."),
    p(concat!($o, "_oct"), "Octave", -4.0, 4.0, 0.0, Step, Unit::Count, "Whole octaves up or down."),
    p(concat!($o, "_semi"), "Semitones", -12.0, 12.0, 0.0, Step, Unit::Semi, "7 semitones up is a fifth: strong and open."),
    p(concat!($o, "_fine"), "Fine", -100.0, 100.0, 0.0, Lin, Unit::Cents, "A few cents apart from the other oscillator makes the sound wider and warmer."),
    p(concat!($o, "_level"), "Level", 0.0, 1.0, 0.75, Lin, Unit::Pct, "How loud this oscillator is."),
    p(concat!($o, "_pan"), "Pan", -1.0, 1.0, 0.0, Lin, Unit::Pan, "Left or right."),
    p(concat!($o, "_uni"), "Unison", 1.0, 16.0, 1.0, Step, Unit::Count, "Plays several copies at once. 7 with some detune is the big supersaw."),
    p(concat!($o, "_det"), "Detune", 0.0, 1.0, 0.2, Lin, Unit::Pct, "How far the copies are out of tune with each other."),
    p(concat!($o, "_wide"), "Spread", 0.0, 1.0, 0.8, Lin, Unit::Pct, "How far the copies are spread left and right."),
    pick(concat!($o, "_warp"), "Warp", WARPS, 0, "Bends the wave while it plays: Sync tears, FM rings, Bend and Squeeze sharpen."),
    p(concat!($o, "_amt"), "Warp amount", 0.0, 1.0, 0.0, Lin, Unit::Pct, "How strongly it is bent."),
] } }
macro_rules! env { ($e:literal, $a:expr, $d:expr, $s:expr, $r:expr) => { [
    p(concat!($e, "_a"), "Attack", 0.0005, 10.0, $a, Exp, Unit::Secs, "Time to rise. Short is a pluck, long is a pad that swells."),
    p(concat!($e, "_d"), "Decay", 0.002, 15.0, $d, Exp, Unit::Secs, "Time to fall to the sustain level."),
    p(concat!($e, "_s"), "Sustain", 0.0, 1.0, $s, Lin, Unit::Pct, "The level that stays while the note is held."),
    p(concat!($e, "_r"), "Release", 0.002, 15.0, $r, Exp, Unit::Secs, "Time to die away after the note ends."),
] } }
macro_rules! lfo { ($l:literal, $s:expr) => { [
    pick(concat!($l, "_shape"), "Wave", SHAPES, 0, "How the movement goes: smooth, sharp, in steps or by chance."),
    pick(concat!($l, "_sync"), "Speed in", &["Hz", "Beats"], $s, "Beats keeps the movement in time with the song."),
    p(concat!($l, "_rate"), "Rate", 0.02, 40.0, 2.0, Exp, Unit::Hz, "Speed when it runs freely."),
    p(concat!($l, "_beat"), "Length", 0.0, 16.0, 8.0, Step, Unit::Beats, "Length of one turn in time with the song."),
    p(concat!($l, "_rise"), "Rise", 0.0, 5.0, 0.0, Pow(2.0), Unit::Secs, "Comes in slowly after the note starts, like a singer's vibrato."),
    switch(concat!($l, "_key"), "Start with note", true, "Begins anew with every note."),
] } }
macro_rules! mods { ($($n:literal $f:expr, $t:expr, $a:expr;)*) => { [$(pick(concat!("m", $n, "_from"), "From", FROM, $f, "What moves."), pick(concat!("m", $n, "_to"), "To", TO, $t, "What gets moved."), p(concat!("m", $n, "_amt"), "Amount", -1.0, 1.0, $a, Lin, Unit::Pct, "How far, and which way.")),*] } }
const REST: [P; 34] = [
    pick("sub_shape", "Sub wave", SUBS, 0, "A plain wave below the rest, for weight."), p("sub_oct", "Sub octave", -3.0, 0.0, -1.0, Step, Unit::Count, "How far below the note it plays."), p("sub_level", "Sub level", 0.0, 1.0, 0.0, Lin, Unit::Pct, "How loud the sub is."),
    pick("noise_type", "Noise", NOISES, 0, "The colour of the noise."), p("noise_level", "Noise level", 0.0, 1.0, 0.0, Lin, Unit::Pct, "A little noise gives breath and bite."),
    switch("f_on", "Filter on", true, "Switches the filter."), pick("f_type", "Filter type", MODES, 1, "Low pass keeps the bass, high pass keeps the highs, band pass keeps the middle. Ladder is the fat analog one."),
    p("f_cut", "Cutoff", 20.0, 20000.0, 20000.0, Exp, Unit::Hz, "The knob that shapes a synth sound most: how much of the highs gets through."), p("f_res", "Resonance", 0.0, 1.0, 0.1, Lin, Unit::Pct, "Makes the edge ring. High values whistle."), p("f_drive", "Drive", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Pushes the sound into the filter for more grit."),
    p("f_env", "Envelope", -1.0, 1.0, 0.0, Lin, Unit::Pct, "How far envelope 2 opens the filter with every note. This is what makes a pluck."), p("f_key", "Follow key", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Higher notes open the filter further, so they stay as bright as low ones."),
    switch("g_on", "Filter 2 on", false, "A second filter after the first."), pick("g_type", "Filter 2 type", MODES, 3, "What the second filter lets through."), p("g_cut", "Cutoff 2", 20.0, 20000.0, 120.0, Exp, Unit::Hz, "Where the second filter works."), p("g_res", "Resonance 2", 0.0, 1.0, 0.1, Lin, Unit::Pct, "Makes its edge ring."),
    pick("mode", "Play", &["Chords", "One note", "Legato"], 0, "Chords plays many notes, One note cuts the last one off, Legato slides on without a new attack."), p("glide", "Glide", 0.0, 1.0, 0.0, Pow(2.5), Unit::Secs, "Time to slide from one note to the next."), p("bend", "Bend range", 0.0, 24.0, 2.0, Step, Unit::Count, "How far the pitch wheel reaches, in semitones."),
    p("vel", "Velocity", 0.0, 1.0, 0.5, Lin, Unit::Pct, "How much harder notes are louder."), p("phase", "Random start", 0.0, 1.0, 1.0, Lin, Unit::Pct, "0% starts every note the same way, for punchy basses. 100% is loose and alive."), p("vib", "Vibrato", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Shakes the pitch a little."), p("drift", "Drift", 0.0, 1.0, 0.1, Lin, Unit::Pct, "Tiny differences from note to note, as in old analog synths."),
    p("mac1", "Macro 1", 0.0, 1.0, 0.0, Lin, Unit::Pct, "A knob of your own: send it to several things below and move them together."), p("mac2", "Macro 2", 0.0, 1.0, 0.0, Lin, Unit::Pct, "A knob of your own."), p("mac3", "Macro 3", 0.0, 1.0, 0.0, Lin, Unit::Pct, "A knob of your own."), p("mac4", "Macro 4", 0.0, 1.0, 0.0, Lin, Unit::Pct, "A knob of your own."),
    p("fx_drive", "Drive", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Warm saturation at the end."), p("fx_chorus", "Chorus", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Wider and softer."), p("fx_echo", "Echo", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Echoes in time with the song."), p("fx_room", "Room", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Space around the sound."),
    p("vol", "Volume", -36.0, 12.0, -6.0, Lin, Unit::Db, "Level of the whole synth."), pick("f_via", "Route", &["All", "A only", "B only"], 0, "Which oscillators go through filter 1."), p("sat", "Bite", 0.0, 1.0, 0.0, Lin, Unit::Pct, "Folds each note into itself, before the filter."),
];
const COUNT: usize = 13 * 2 + 4 * 3 + 6 * 2 + 3 * 8 + REST.len();
const fn all() -> [P; COUNT] {
    let (a, b): ([P; 13], [P; 13]) = (osc!("a", true, 0.0), osc!("b", false, 0.0));
    let (e1, e2, e3): ([P; 4], [P; 4], [P; 4]) = (env!("e1", 0.004, 0.4, 0.8, 0.15), env!("e2", 0.002, 0.35, 0.0, 0.25), env!("e3", 0.5, 1.0, 1.0, 0.5));
    let (l1, l2): ([P; 6], [P; 6]) = (lfo!("l1", 1), lfo!("l2", 0));
    let m: [P; 24] = mods! { "1" 0, 0, 0.0; "2" 0, 0, 0.0; "3" 0, 0, 0.0; "4" 0, 0, 0.0; "5" 0, 0, 0.0; "6" 0, 0, 0.0; "7" 0, 0, 0.0; "8" 0, 0, 0.0; };
    let mut o = [REST[0]; COUNT]; let mut i = 0;
    macro_rules! put { ($($x:ident)*) => { $( let mut j = 0; while j < $x.len() { o[i] = $x[j]; i += 1; j += 1; } )* } }
    put!(a b e1 e2 e3 l1 l2 m REST);
    o
}
pub const PARAMS: &[P] = &all();
const E: usize = 26; const L: usize = E + 12; const M: usize = L + 12; const R: usize = M + 24;
/// The knobs by name, for the code below.
mod k { use super::R; pub const SUB: usize = R; pub const NOISE: usize = R + 3; pub const F: usize = R + 5; pub const G: usize = R + 12; pub const MODE: usize = R + 16; pub const GLIDE: usize = R + 17; pub const BEND: usize = R + 18; pub const VEL: usize = R + 19; pub const PHASE: usize = R + 20; pub const VIB: usize = R + 21; pub const DRIFT: usize = R + 22; pub const MAC: usize = R + 23; pub const FX: usize = R + 27; pub const VOL: usize = R + 31; pub const VIA: usize = R + 32; pub const SAT: usize = R + 33; }

const UNI: usize = 16; const CR: usize = 16;
#[derive(Clone, Copy)]
struct Osc { ph: [f32; UNI], tab: usize }
#[derive(Clone, Copy)]
struct Voice { id: u32, age: u32, key: f32, vel: f32, pan: f32, fine: f32, gl: Glide, env: [Env; 3], lfo: [Lfo; 2], since: f32, osc: [Osc; 2], sub: f32, f: [Multi; 2], g: [Multi; 2], cut: f32, cut2: f32, rnd: f32, drift: [f32; 2], nz: [One; 2], amp: f32, kill: bool, hz: [f32; 2], lv: [f32; 5], pn: [f32; 2], glfo: f32 }
pub struct Wave { sr: f32, v: Vec<f32>, voices: Vec<Voice>, clock: u32, rng: Rng, bend: f32, wheel: f32, held: Vec<(u32, u8, f32, f32, f32)>, last: f32, free: [Lfo; 2], polish: Polish, vol: Smooth, uni: [Uni; 2], cr: usize, view: Arc<View> }
#[derive(Clone, Copy)] struct Uni { n: usize, ratio: [f32; UNI], l: [f32; UNI], r: [f32; UNI], key: (f32, f32, f32) }
impl Uni { fn fit(&mut self, n: usize, det: f32, wide: f32) { let key = (n as f32, det, wide); if self.key == key { return; } self.key = key; self.n = n; let g = 1.0 / (n as f32).sqrt(); let d = det * det * 0.9 + det * 0.1; for i in 0..n { let x = if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 * 2.0 - 1.0 }; let s = x.signum() * x.abs().powf(1.35); self.ratio[i] = (s * d / 12.0).exp2(); let side = if n == 1 { 0.0 } else { x * wide * if (i & 1 == 0) == (i * 2 < n) { 1.0 } else { -1.0 } }; let (l, r) = pan(side); self.l[i] = l * g; self.r[i] = r * g; } } }

impl Wave {
    pub fn new(sr: f32) -> Self {
        let v = Voice { id: 0, age: 0, key: 60.0, vel: 1.0, pan: 0.0, fine: 0.0, gl: Glide::at(60.0), env: Default::default(), lfo: [Lfo::new(1), Lfo::new(2)], since: 0.0, osc: [Osc { ph: [0.0; UNI], tab: 0 }; 2], sub: 0.0, f: Default::default(), g: Default::default(), cut: 1000.0, cut2: 1000.0, rnd: 0.0, drift: [0.0; 2], nz: Default::default(), amp: 0.0, kill: false, hz: [0.0; 2], lv: [0.0; 5], pn: [0.0; 2], glfo: 0.0 };
        table::get(0);
        Wave { sr, v: PARAMS.iter().map(|p| p.def).collect(), voices: vec![v; 32], clock: 0, rng: Rng::new(7), bend: 0.0, wheel: 0.0, held: Vec::with_capacity(64), last: 60.0, free: [Lfo::new(3), Lfo::new(4)], polish: Polish::new(sr), vol: Smooth::new(gain(-6.0)), uni: [Uni { n: 1, ratio: [1.0; UNI], l: [1.0; UNI], r: [1.0; UNI], key: (0.0, 0.0, 0.0) }; 2], cr: 0, view: Default::default() }
    }
    fn start(&mut self, id: u32, key: u8, vel: f32, pan_: f32, fine: f32) {
        let mode = self.v[k::MODE] as usize; let glide = self.v[k::GLIDE] * self.sr; self.clock += 1;
        let i = if mode == 0 { choose(&self.voices, |v| v.env[0].busy(), |v| v.env[0].held(), |v| v.age) } else { 0 };
        let was = self.voices[i].env[0].held() && mode > 0; let ringing = self.voices[i].env[0].busy();
        let from = if glide > 1.0 { self.last } else { key as f32 }; self.last = key as f32;
        let v = &mut self.voices[i];
        v.id = id; v.age = self.clock; v.vel = vel; v.pan = pan_; v.fine = fine; v.kill = false;
        if was && mode == 2 { v.gl.to(key as f32, glide); v.key = key as f32; return; }
        v.gl = Glide::at(from); v.gl.to(key as f32, glide.max(1.0)); if glide <= 1.0 { v.gl = Glide::at(key as f32); }
        v.key = key as f32; v.rnd = self.rng.both(); v.drift = [self.rng.both(), self.rng.both()]; v.since = 0.0;
        for e in &mut v.env[1..] { e.kill(); } if mode == 0 && !ringing { v.env[0].kill(); } for e in &mut v.env { e.on(); }
        for (n, l) in v.lfo.iter_mut().enumerate() { l.at(if self.v[L + n * 6 + 5] > 0.5 { 0.0 } else { self.free[n].ph }); }
        if !ringing {
            let r = self.v[k::PHASE]; for o in &mut v.osc { for (j, p) in o.ph.iter_mut().enumerate() { *p = if j == 0 && r == 0.0 { 0.0 } else { (self.rng.unit() * r + if r == 0.0 { j as f32 * 0.37 } else { 0.0 }).fract() }; } }
            v.sub = 0.0; v.f = Default::default(); v.g = Default::default(); v.nz = Default::default(); v.cut = 0.0; v.cut2 = 0.0; v.amp = 0.0;
        }
    }
}
fn warp(kind: usize, p: f32, a: f32, fm: f32) -> f32 {
    match kind {
        1 => { let m = 0.5 - a * 0.46; if p < m { p * 0.5 / m } else { 0.5 + (p - m) * 0.5 / (1.0 - m) } }
        2 => { let w = 1.0 - a * 0.92; if p < w { p / w } else { 0.0 } }
        3 => (p * (1.0 + a * 7.0)).fract(),
        4 => { let q = if p < 0.5 { p * 2.0 } else { 2.0 - p * 2.0 }; lerp(p, q * 0.999, a) }
        5 => { let n = 2.0 + (1.0 - a) * (1.0 - a) * 62.0; lerp(p, (p * n).floor() / n, (a * 8.0).min(1.0)) }
        6 => { let q = p + fm * a * a * 1.6; q - q.floor() }
        _ => p,
    }
}
impl Player for Wave {
    fn hear(&mut self, _: &Ctx, e: Ev) {
        let mode = self.v[k::MODE] as usize;
        match e {
            Ev::On { id, key, vel, pan, fine } => { if mode > 0 { if self.held.len() < 60 { self.held.push((id, key, vel, pan, fine)); } } self.start(id, key, vel, pan, fine); }
            Ev::Off { id } => { if mode > 0 { self.held.retain(|h| h.0 != id); if self.voices[0].id == id { if let Some(&(id, key, _, _, _)) = self.held.last() { let g = self.v[k::GLIDE] * self.sr; let v = &mut self.voices[0]; v.id = id; v.gl.to(key as f32, g); v.key = key as f32; self.last = key as f32; } else { for e in &mut self.voices[0].env { e.off(); } } } } else { for v in &mut self.voices { if v.id == id && v.env[0].held() { for e in &mut v.env { e.off(); } } } } }
            Ev::Slide { key, secs } => { let n = secs * self.sr; for v in &mut self.voices { if v.env[0].busy() { v.gl.to(key as f32, n); v.key = key as f32; } } self.last = key as f32; }
            Ev::Bend(b) => self.bend = b, Ev::Wheel(w) => self.wheel = w,
            Ev::Stop => { self.held.clear(); for v in &mut self.voices { for e in &mut v.env { e.off(); } } }
            Ev::Panic => { self.held.clear(); for v in &mut self.voices { for e in &mut v.env { e.kill(); } v.amp = 0.0; } self.polish.reset(); }
        }
    }
    fn play(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let sr = self.sr; let p = &self.v[..]; let n = l.len();
        for o in 0..2 { let b = o * 13; self.uni[o].fit(p[b + 8] as usize, p[b + 9], p[b + 10]); }
        let ec: [AdsrC; 3] = std::array::from_fn(|i| Adsr { a: p[E + i * 4], h: 0.0, d: p[E + i * 4 + 1], s: p[E + i * 4 + 2], r: p[E + i * 4 + 3] }.at(sr));
        let inc: [f32; 2] = std::array::from_fn(|i| { let b = L + i * 6; if p[b + 1] > 0.5 { c.tempo / 60.0 / beats(p[b + 3]) / sr } else { p[b + 2] / sr } });
        for i in 0..2 { self.free[i].next(p[L + i * 6] as usize, inc[i] * n as f32); }
        let tabs: [Option<&'static table::Table>; 2] = [table::ready(p[A_TABLE] as usize), table::ready(p[B_TABLE] as usize)];
        let on = [p[0] > 0.5 && tabs[0].is_some(), p[13] > 0.5 && tabs[1].is_some()];
        let fmode = p[k::F + 1] as usize; let gmode = p[k::G + 1] as usize; let via = p[k::VIA] as usize;
        let mut show = (0.0, 0.0, 0.0);
        for v in &mut self.voices {
            if !v.env[0].busy() { continue; }
            let mut at = 0;
            while at < n {
                let m = (n - at).min(CR); let mf = m as f32;
                v.since += mf / sr;
                let e2 = v.env[1].step(&ec[1], m); let e3 = v.env[2].step(&ec[2], m);
                let mut lf = [0.0; 2]; for i in 0..2 { let b = L + i * 6; let sp = if i == 0 { (v.glfo * 3.0).exp2() } else { 1.0 }; lf[i] = v.lfo[i].next(p[b] as usize, inc[i] * sp * mf) * if p[b + 4] > 0.0 { (v.since / p[b + 4]).min(1.0) } else { 1.0 }; }
                let src = [0.0, e2, e3, lf[0], lf[1], v.vel, (v.key - 60.0) / 36.0, v.rnd, self.wheel, p[k::MAC], p[k::MAC + 1], p[k::MAC + 2], p[k::MAC + 3]];
                let mut d = [0.0f32; TO.len()];
                // LFO 1's own depth has to be known before it is used.
                for j in 0..8 { if p[M + j * 3 + 1] as usize == 18 { d[18] += src[p[M + j * 3] as usize] * p[M + j * 3 + 2]; } }
                let l1 = lf[0] * (1.0 + d[18]).max(0.0);
                for j in 0..8 { let (f, t) = (p[M + j * 3] as usize, p[M + j * 3 + 1] as usize); if f == 0 || t == 0 || t == 18 { continue; } d[t] += if f == 3 { l1 } else { src[f] } * p[M + j * 3 + 2]; }
                v.glfo = d[17];
                let vib = if p[k::VIB] > 0.0 { sin1(v.since * 5.4) * p[k::VIB] * 0.55 * (v.since * 3.0 - 0.3).clamp(0.0, 1.0) } else { 0.0 };
                let key = v.gl.go(mf) + v.fine + self.bend * p[k::BEND] / 2.0 + vib + d[1] * 24.0 + v.drift[0] * p[k::DRIFT] * 0.12;
                let base = hz(key);
                let (mut hzs, mut lv, mut pos, mut amt) = ([0.0; 2], [0.0; 2], [0.0; 2], [0.0; 2]);
                for o in 0..2 { let b = o * 13; let s = 2 + o * 4; hzs[o] = base * (p[b + 3] + (p[b + 4] + p[b + 5] * 0.01 + d[s + 1] * 24.0) / 12.0).exp2(); lv[o] = if on[o] { (p[b + 6] + d[s + 2]).clamp(0.0, 1.5) } else { 0.0 }; lv[o] *= lv[o]; pos[o] = (p[b + 2] + d[s]).clamp(0.0, 1.0); amt[o] = (p[b + 12] + d[s + 3]).clamp(0.0, 1.0); }
                let sublv = p[k::SUB + 2] * p[k::SUB + 2]; let nlv = (p[k::NOISE + 1] + d[10]).clamp(0.0, 1.0).powi(2) * 0.7;
                let gvel = lerp(1.0, v.vel * v.vel, p[k::VEL]); let amp = gvel * (1.0 + d[15]).max(0.0);
                let (gl, gr) = pan(v.pan + d[14]); let first = v.cut == 0.0;
                let cut = (p[k::F + 2] * ((p[k::F + 5] * e2 + d[11]) * 7.0 + p[k::F + 6] * (key - 60.0) / 12.0 + v.drift[1] * p[k::DRIFT] * 0.08).exp2()).clamp(20.0, 20000.0); v.cut = if first { cut } else { v.cut * (cut / v.cut).powf(0.6) };
                let cut2 = (p[k::G + 2] * (d[19] * 7.0).exp2()).clamp(20.0, 20000.0); v.cut2 = if first { cut2 } else { v.cut2 * (cut2 / v.cut2).powf(0.6) };
                let res = (p[k::F + 3] + d[12]).clamp(0.0, 1.0); let fc = MultiC::new(fmode, v.cut, res, sr); let gc = MultiC::new(gmode, v.cut2, p[k::G + 3], sr); let drv = 1.0 + (p[k::F + 4] + d[13]).clamp(0.0, 1.0).powi(2) * 15.0; let dk = 1.0 / drv.powf(0.55);
                let sat = p[k::SAT];
                if first { v.lv = [lv[0], lv[1], sublv, nlv, amp]; v.pn = [gl, gr]; v.hz = hzs; }
                let k1 = 1.0 / mf; let dl = [(lv[0] - v.lv[0]) * k1, (lv[1] - v.lv[1]) * k1, (sublv - v.lv[2]) * k1, (nlv - v.lv[3]) * k1, (amp - v.lv[4]) * k1]; let dp = [(gl - v.pn[0]) * k1, (gr - v.pn[1]) * k1];
                let (mut buf, mut other) = ([[0.0f32; CR]; 2], [[0.0f32; CR]; 2]); let mut mb = [0.0f32; CR];
                // B first: A may take its shape from it.
                for o in [1usize, 0] {
                    let b = o * 13; let wk = p[b + 11] as usize; let need = o == 1 && on[1] && matches!(p[11] as usize, 6 | 7);
                    if !(lv[o] > 0.0 || v.lv[o] > 0.0 || need) { continue; }
                    let u = &self.uni[o]; let (pl, pr) = pan(p[b + 7]); let det = 1.0 + d[16] * 0.03; let ow = if o == 0 { on[1] } else { false };
                    let tab = tabs[o].unwrap(); let into = if o == 0 && via == 2 || o == 1 && via == 1 { &mut other } else { &mut buf };
                    for j in 0..u.n {
                        let step = (hzs[o] * (1.0 + (u.ratio[j] - 1.0) * det) / sr).min(0.45); let up = match wk { 3 => 1.0 + amt[o] * 7.0, 1 => 1.0 / (1.0 - amt[o] * 0.92), 2 => 1.0 / (1.0 - amt[o] * 0.92), 4 => 1.0 + amt[o], 6 => 1.0 + amt[o] * 3.0, _ => 1.0 };
                        let ct = tab.cut(pos[o], step * up); let mut ph = v.osc[o].ph[j]; let (wl, wr) = (u.l[j] * pl, u.r[j] * pr); let lv_ = v.lv[o]; let a = amt[o];
                        let (mut ps, mut ys) = ([0.0f32; CR], [0.0f32; CR]); for q in &mut ps[..m] { ph += step; if ph >= 1.0 { ph -= 1.0; } *q = ph; }
                        if wk != 0 { for i in 0..m { ps[i] = warp(wk, ps[i], a, if ow { mb[i] } else { sin1(ps[i]) * 0.5 }); } } ct.fill(&ps[..m], &mut ys[..m]);
                        if wk == 7 && ow { for i in 0..m { ys[i] *= lerp(1.0, mb[i] * 2.0, a); } } if o == 1 && j == 0 { mb = ys; }
                        let [il, ir] = into; for i in 0..m { let g = lv_ + dl[o] * (i + 1) as f32; let y = ys[i] * g; il[i] += y * wl; ir[i] += y * wr; }
                        v.osc[o].ph[j] = ph;
                    }
                }
                let ss = p[k::SUB] as usize; let si = base * p[k::SUB + 1].exp2() / sr; let nt = p[k::NOISE] as usize; let na = one(900.0, sr);
                for i in 0..m {
                    for q in 0..4 { v.lv[q] += dl[q]; }
                    let (mut x, mut y) = (buf[0][i], buf[1][i]);
                    if v.lv[2] > 0.0 { v.sub += si; if v.sub >= 1.0 { v.sub -= 1.0; } let s = match ss { 0 => sin1(v.sub) * 0.7, 1 => wave(1, v.sub, 0.0, 0.0) * 0.7, 2 => (tanh(sin1(v.sub) * 5.0)) * 0.5, _ => { let t = v.sub; let e = (si * 2.0).max(1e-4); let b = if t < e { let q = t / e - 1.0; q * q } else if t > 1.0 - e { let q = (t - 1.0) / e + 1.0; -q * q } else { 0.0 }; (t * 2.0 - 1.0 + b) * 0.45 } } * v.lv[2]; x += s; y += s; }
                    if v.lv[3] > 0.0 { let mut z = [self.rng.both(), self.rng.both()]; match nt { 1 => { for c in 0..2 { z[c] = v.nz[c].lp(na, z[c]) * 3.0; } } 2 => { for c in 0..2 { z[c] = if z[c] > 0.996 { 1.0 } else if z[c] < -0.996 { -1.0 } else { 0.0 }; } } _ => {} } x += z[0] * v.lv[3]; y += z[1] * v.lv[3]; }
                    if sat > 0.0 { let g = 1.0 + sat * 6.0; x = clip(5, x * g) * 0.7; y = clip(5, y * g) * 0.7; }
                    if p[k::F] > 0.5 { if drv > 1.001 { x = tanh(x * drv) * dk; y = tanh(y * drv) * dk; } x = v.f[0].run(&fc, x); y = v.f[1].run(&fc, y); }
                    x += other[0][i]; y += other[1][i];
                    if p[k::G] > 0.5 { x = v.g[0].run(&gc, x); y = v.g[1].run(&gc, y); }
                    v.lv[4] += dl[4]; v.pn[0] += dp[0]; v.pn[1] += dp[1];
                    let a = v.env[0].next(&ec[0]); v.amp += (a - v.amp) * 0.35; let a = v.amp * v.lv[4];
                    l[at + i] += x * a * v.pn[0]; r[at + i] += y * a * v.pn[1];
                }
                v.lv = [lv[0], lv[1], sublv, nlv, amp]; v.pn = [gl, gr];
                if v.age == self.clock { show = (pos[0], pos[1], v.cut); }
                at += m;
            }
            if !v.env[0].busy() { v.amp = 0.0; }
        }
        if show.2 > 0.0 { self.view.num[0].set(show.0); self.view.num[1].set(show.1); self.view.num[2].set(show.2); }
    }
}
impl Device for Wave {
    fn set(&mut self, i: usize, v: f32) { self.v[i] = v; if i == k::VOL { self.vol.to(gain(v), 480); } if (k::FX..k::FX + 4).contains(&i) { let q = &mut self.polish; let s = [&mut q.drive, &mut q.chorus, &mut q.echo, &mut q.room]; for (j, s) in s.into_iter().enumerate() { if i == k::FX + j { s.to(v, 480); } } } }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let sounding = self.voices.iter().any(|v| v.env[0].busy()) || !c.events.is_empty();
        if sounding { split(c, l.len(), self, l, r); }
        self.polish.run(c, l, r, sounding);
        for i in 0..l.len() { let g = self.vol.next() * 0.8; l[i] *= g; r[i] *= g; }
        self.cr = self.voices.iter().filter(|v| v.env[0].busy()).count(); self.view.num[3].set(self.cr as f32);
    }
    fn reset(&mut self) { for v in &mut self.voices { for e in &mut v.env { e.kill(); } v.amp = 0.0; } self.held.clear(); self.polish.reset(); self.vol.jump(self.vol.goal); self.bend = 0.0; self.rng = Rng::new(7); self.clock = 0; }
    fn view(&self) -> Option<Arc<View>> { Some(self.view.clone()) }
    fn busy(&self) -> bool { self.voices.iter().any(|v| v.env[0].busy()) || self.polish.busy() }
}
