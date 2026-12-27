//! Headroom's own instruments and effects. Nothing here allocates or waits once it plays.
pub mod env;
pub mod filter;
pub mod fx;
pub mod inst;
pub mod sample;
pub mod table;
pub mod util;

use std::sync::{Arc, atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed}};
pub use sample::Sample;

/// The longest piece of sound a device is asked for at once.
pub const MAX: usize = 256;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Curve { Lin, /// Even steps in octaves, for frequencies and times.
    Exp, /// Finer at the bottom.
    Pow(f32), /// Whole numbers.
    Step }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unit { None, Pct, Db, Hz, Secs, Semi, Cents, Pan, Ratio, Switch, Pick(&'static [&'static str]), Beats, Deg, Count }

/// One knob of a device.
#[derive(Clone, Copy, Debug)]
pub struct P { pub id: &'static str, pub name: &'static str, pub min: f32, pub max: f32, pub def: f32, pub curve: Curve, pub unit: Unit, pub help: &'static str }
#[allow(clippy::too_many_arguments)]
pub const fn p(id: &'static str, name: &'static str, min: f32, max: f32, def: f32, curve: Curve, unit: Unit, help: &'static str) -> P { P { id, name, min, max, def, curve, unit, help } }
pub const fn pick(id: &'static str, name: &'static str, all: &'static [&'static str], def: usize, help: &'static str) -> P { P { id, name, min: 0.0, max: (all.len() - 1) as f32, def: def as f32, curve: Curve::Step, unit: Unit::Pick(all), help } }
pub const fn switch(id: &'static str, name: &'static str, def: bool, help: &'static str) -> P { P { id, name, min: 0.0, max: 1.0, def: if def { 1.0 } else { 0.0 }, curve: Curve::Step, unit: Unit::Switch, help } }

/// Note lengths a tempo-bound time can take, in quarter notes.
pub const BEATS: &[f32] = &[0.0625, 0.083_333_336, 0.125, 0.166_666_67, 0.1875, 0.25, 0.333_333_34, 0.375, 0.5, 0.666_666_7, 0.75, 1.0, 1.5, 2.0, 4.0, 8.0, 16.0];
pub const BEAT_NAMES: &[&str] = &["1/64", "1/32T", "1/32", "1/16T", "1/32.", "1/16", "1/8T", "1/16.", "1/8", "1/4T", "1/8.", "1/4", "1/4.", "1/2", "1 bar", "2 bars", "4 bars"];
pub fn beats(v: f32) -> f32 { BEATS[(v.max(0.0).round() as usize).min(BEATS.len() - 1)] }

impl P {
    /// The place of a value on the knob, 0 to 1.
    pub fn to_knob(&self, v: f32) -> f32 {
        let v = v.clamp(self.min, self.max);
        match self.curve {
            Curve::Exp => (v / self.min).ln() / (self.max / self.min).ln(),
            Curve::Pow(k) => ((v - self.min) / (self.max - self.min)).powf(1.0 / k),
            _ => (v - self.min) / (self.max - self.min).max(1e-9),
        }
    }
    pub fn from_knob(&self, k: f32) -> f32 {
        let k = k.clamp(0.0, 1.0);
        match self.curve {
            Curve::Exp => self.min * (self.max / self.min).powf(k),
            Curve::Pow(e) => self.min + (self.max - self.min) * k.powf(e),
            Curve::Step => (self.min + (self.max - self.min) * k).round(),
            Curve::Lin => self.min + (self.max - self.min) * k,
        }
    }
    pub fn show(&self, v: f32) -> String {
        match self.unit {
            Unit::Pct => format!("{:.0}%", v * 100.0),
            Unit::Db => if v <= self.min && self.min <= -59.0 { "-inf dB".into() } else { format!("{v:+.1} dB") },
            Unit::Hz => if v >= 1000.0 { format!("{:.2} kHz", v / 1000.0) } else if v < 10.0 { format!("{v:.2} Hz") } else { format!("{v:.0} Hz") },
            Unit::Secs => if v < 0.1 { format!("{:.1} ms", v * 1000.0) } else if v < 1.0 { format!("{:.0} ms", v * 1000.0) } else { format!("{v:.2} s") },
            Unit::Semi => format!("{v:+.0} st"),
            Unit::Cents => format!("{v:+.0} ct"),
            Unit::Pan => if v.abs() < 0.005 { "C".into() } else if v < 0.0 { format!("L{:.0}", -v * 100.0) } else { format!("R{:.0}", v * 100.0) },
            Unit::Ratio => if v >= 99.0 { "inf:1".into() } else { format!("{v:.1}:1") },
            Unit::Switch => if v > 0.5 { "On".into() } else { "Off".into() },
            Unit::Pick(n) => n[(v.round() as usize).min(n.len() - 1)].into(),
            Unit::Beats => BEAT_NAMES[(v.round() as usize).min(BEAT_NAMES.len() - 1)].into(),
            Unit::Deg => format!("{v:.0}\u{b0}"),
            Unit::Count => format!("{v:.0}"),
            Unit::None => format!("{v:.2}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ev {
    /// `fine` in semitones.
    On { id: u32, key: u8, vel: f32, pan: f32, fine: f32 },
    Off { id: u32 },
    /// Every sounding note glides to `key` in `secs`.
    Slide { key: u8, secs: f32 },
    /// Semitones up or down for everything that sounds.
    Bend(f32),
    /// Modulation wheel, 0 to 1.
    Wheel(f32),
    /// Lets go of every note.
    Stop,
    /// Silence, now.
    Panic,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event { pub at: u32, pub ev: Ev }

pub struct Ctx<'a> { pub sr: f32, pub tempo: f32, /// Where the song is at the first frame, in quarter notes.
    pub beat: f64, pub playing: bool, pub events: &'a [Event], /// What the device listens to beside its own input.
    pub side: Option<[&'a [f32]; 2]> }

#[derive(Default)]
pub struct AtomF(AtomicU32);
impl AtomF { pub fn new(v: f32) -> Self { AtomF(AtomicU32::new(v.to_bits())) } #[inline] pub fn get(&self) -> f32 { f32::from_bits(self.0.load(Relaxed)) } #[inline] pub fn set(&self, v: f32) { self.0.store(v.to_bits(), Relaxed) } }

pub const TAP: usize = 8192;
/// The last bit of sound that went by, for drawing. The screen may read while the sound writes.
pub struct Tap { b: Vec<[AtomF; 2]>, at: AtomicUsize }
impl Tap {
    pub fn new() -> Self { Tap { b: (0..TAP).map(|_| Default::default()).collect(), at: AtomicUsize::new(0) } }
    pub fn put(&self, l: &[f32], r: &[f32]) { let mut a = self.at.load(Relaxed); for i in 0..l.len() { let c = &self.b[a & (TAP - 1)]; c[0].set(l[i]); c[1].set(r[i]); a = a.wrapping_add(1); } self.at.store(a, Relaxed); }
    /// The last `n` frames, oldest first.
    pub fn last(&self, n: usize, out: &mut Vec<[f32; 2]>) { let a = self.at.load(Relaxed); out.clear(); for i in 0..n.min(TAP) { let c = &self.b[a.wrapping_sub(n.min(TAP)).wrapping_add(i) & (TAP - 1)]; out.push([c[0].get(), c[1].get()]); } }
    pub fn at(&self) -> usize { self.at.load(Relaxed) }
}
impl Default for Tap { fn default() -> Self { Self::new() } }

/// What a device shows of itself while it works.
#[derive(Default)]
pub struct View { pub num: [AtomF; 8], pub tap: Option<Tap>, pub tap2: Option<Tap> }

pub trait Device: Send {
    /// A knob moved. The value is the real one, in the knob's unit.
    fn set(&mut self, i: usize, v: f32);
    /// Instruments get silence to fill, effects the sound to change. At most [`MAX`] frames.
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]);
    /// Forgets everything that still rings.
    fn reset(&mut self);
    /// How many frames late the sound comes out.
    fn latency(&self) -> usize { 0 }
    fn view(&self) -> Option<Arc<View>> { None }
    /// Sound material that was changed while playing. Gives back the old one, to be dropped elsewhere.
    fn load(&mut self, m: Material) -> Material { m }
    /// Something still sounds, or may.
    fn busy(&self) -> bool { true }
}
/// Sounds a device plays from.
#[derive(Clone, Default)]
pub enum Material { #[default] None, One(Arc<Sample>), Many(Arc<inst::keys::Set>) }

/// Calls `play` for the stretches between events and `hear` for each event.
pub fn split(c: &Ctx, n: usize, me: &mut impl Player, l: &mut [f32], r: &mut [f32]) {
    let mut at = 0;
    for e in c.events { let t = (e.at as usize).min(n); if t > at { me.play(c, &mut l[at..t], &mut r[at..t]); at = t; } me.hear(c, e.ev); }
    if at < n { me.play(c, &mut l[at..n], &mut r[at..n]); }
}
pub trait Player { fn hear(&mut self, c: &Ctx, e: Ev); fn play(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]); }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Class { Instrument, Effect }
pub struct Kind { pub id: &'static str, pub name: &'static str, pub class: Class, pub group: &'static str, pub help: &'static str, pub params: &'static [P], pub make: fn(f32) -> Box<dyn Device> }

pub fn kinds() -> &'static [Kind] { static K: std::sync::OnceLock<Vec<Kind>> = std::sync::OnceLock::new(); K.get_or_init(|| { let mut v = inst::kinds(); v.extend(fx::kinds()); v }) }
pub fn kind(id: &str) -> Option<&'static Kind> { kinds().iter().find(|k| k.id == id) }

/// Prepares what a value needs before the sound thread may use it (tables that have to be worked out).
/// Call it from any other thread first.
pub fn warm(kind: &str, i: usize, v: f32) { if kind == "wave" && (i == inst::wave::A_TABLE || i == inst::wave::B_TABLE) { table::get(v.round() as usize); } }

/// A device with every knob at its place.
pub fn make(id: &str, sr: f32, values: &[f32]) -> Option<Box<dyn Device>> {
    let k = kind(id)?;
    let mut d = (k.make)(sr);
    for (i, p) in k.params.iter().enumerate() { let v = values.get(i).copied().unwrap_or(p.def); warm(id, i, v); d.set(i, v); }
    d.reset();
    Some(d)
}
