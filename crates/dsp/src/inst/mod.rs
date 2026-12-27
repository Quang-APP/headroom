//! Instruments.
pub mod bass;
pub mod drums;
pub mod fm;
pub mod keys;
pub mod sampler;
pub mod wave;
use crate::{Class, Kind};

pub fn kinds() -> Vec<Kind> {
    macro_rules! k { ($id:literal, $name:literal, $group:literal, $t:path, $params:expr, $help:literal) => { Kind { id: $id, name: $name, class: Class::Instrument, group: $group, help: $help, params: $params, make: |sr| Box::new(<$t>::new(sr)) } } }
    vec![
        k!("wave", "Wave Synth", "Synths", wave::Wave, wave::PARAMS, "Two waves that change shape, a sub, noise, filters and movement. Leads, pads, basses and plucks all start here."),
        k!("fm", "FM Synth", "Synths", fm::Fm, fm::PARAMS, "Four sines that shake each other. Bells, electric pianos, glassy keys and hard basses."),
        k!("bass", "Bass 808", "Synths", bass::Bass, bass::PARAMS, "The long, deep bass of hip hop and trap. Slides from note to note."),
        k!("drums", "Drum Synth", "Drums", drums::Drums, drums::PARAMS, "Makes kicks, snares, hats, claps, toms and cymbals from scratch."),
        k!("sampler", "Sampler", "Samples", sampler::Sampler, sampler::PARAMS, "Plays one recording at any pitch: drum hits, vocals, anything you drop on it."),
        k!("slicer", "Slicer", "Samples", sampler::Slicer, sampler::SLICER, "Cuts a loop into its hits and gives each one a key, so you can play the loop your own way."),
        k!("keys", "Real Instruments", "Samples", keys::Keys, keys::PARAMS, "Pianos, strings, guitars and more, recorded note by note."),
    ]
}

/// Picks the voice for a new note: a silent one, else the oldest that was let go, else the oldest.
pub fn choose<V>(all: &[V], busy: impl Fn(&V) -> bool, held: impl Fn(&V) -> bool, age: impl Fn(&V) -> u32) -> usize {
    if let Some(i) = all.iter().position(|v| !busy(v)) { return i; }
    let old = |f: &dyn Fn(&V) -> bool| all.iter().enumerate().filter(|(_, v)| f(v)).min_by_key(|(_, v)| age(v)).map(|(i, _)| i);
    old(&|v| !held(v)).or_else(|| old(&|_| true)).unwrap_or(0)
}
/// A pitch on its way to another.
#[derive(Clone, Copy, Default)]
pub struct Glide { pub now: f32, pub goal: f32, step: f32, left: f32 }
impl Glide {
    pub fn at(k: f32) -> Self { Glide { now: k, goal: k, step: 0.0, left: 0.0 } }
    pub fn to(&mut self, k: f32, frames: f32) { self.goal = k; self.left = frames.max(1.0); self.step = (k - self.now) / self.left; }
    #[inline] pub fn go(&mut self, n: f32) -> f32 { if self.left > 0.0 { self.left -= n; if self.left <= 0.0 { self.now = self.goal; } else { self.now += self.step * n; } } self.now }
}
