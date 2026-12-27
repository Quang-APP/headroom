//! Effects.
pub mod dynamics;
pub mod eq;
pub mod space;
pub mod time;
pub mod tone;
use crate::{Class, Kind};

pub fn kinds() -> Vec<Kind> {
    macro_rules! k { ($id:literal, $name:literal, $group:literal, $t:path, $params:expr, $help:literal) => { Kind { id: $id, name: $name, class: Class::Effect, group: $group, help: $help, params: $params, make: |sr| Box::new(<$t>::new(sr)) } } }
    vec![
        k!("eq", "Equalizer", "Tone", eq::Eq, eq::PARAMS, "Turns parts of the sound up or down: bass on the left, air on the right. Cut what gets in the way before you boost."),
        k!("filter", "Filter", "Tone", tone::Sweep, tone::SWEEP, "Lets only part of the sound through and can move by itself, for sweeps and wobbles."),
        k!("dist", "Distortion", "Tone", tone::Dist, tone::DIST, "Adds harmonics: a little makes a sound warmer and easier to hear on small speakers, a lot makes it scream."),
        k!("crush", "Bitcrusher", "Tone", tone::Crush, tone::CRUSH, "Lowers the quality on purpose, for the sound of old games and samplers."),
        k!("tape", "Cassette", "Tone", tone::Tape, tone::TAPE, "Wobble, hiss, crackle and dull highs of an old tape. The quickest way to lofi."),
        k!("comp", "Compressor", "Loudness", dynamics::Comp, dynamics::COMP, "Turns loud moments down so that the whole can be louder and steadier. Can listen to another track."),
        k!("limiter", "Limiter", "Loudness", dynamics::Limiter, dynamics::LIMITER, "Stops the sound from ever passing a ceiling. Belongs last on the master."),
        k!("squash", "Squash", "Loudness", dynamics::Squash, dynamics::SQUASH, "Presses bass, middle and highs flat on their own and lifts what is quiet. Modern, bright and in your face."),
        k!("punch", "Punch", "Loudness", dynamics::Punch, dynamics::PUNCH, "Makes the start of each hit stronger or softer, and its tail longer or shorter."),
        k!("gate", "Gate", "Loudness", dynamics::Gate, dynamics::GATE, "Shuts when the sound gets quiet, to clean up noise between notes."),
        k!("reverb", "Reverb", "Space", space::Reverb, space::REVERB, "Puts the sound in a room, a hall or a cave."),
        k!("delay", "Delay", "Space", space::Delay, space::DELAY, "Echoes in time with the song."),
        k!("chorus", "Chorus", "Space", space::Chorus, space::CHORUS, "Copies the sound a few times, slightly out of tune, so that it gets wide and soft."),
        k!("flanger", "Flanger", "Space", space::Flanger, space::FLANGER, "A jet passing by: a very short echo that moves."),
        k!("phaser", "Phaser", "Space", space::Phaser, space::PHASER, "Moving notches that swirl through the sound."),
        k!("stereo", "Stereo", "Space", space::Stereo, space::STEREO, "Width, balance and level. Keeps the bass in the middle, where it belongs."),
        k!("stutter", "Stutter", "Rhythm", time::Stutter, time::STUTTER, "Repeats, slows, reverses and chops what plays, in time with the song."),
        k!("pump", "Pump", "Rhythm", time::Pump, time::PUMP, "Ducks the sound on every beat, as if the kick pushed it away."),
    ]
}

/// Dry and wet, gliding.
#[derive(Clone, Copy)]
pub struct Mix(pub crate::util::Smooth);
impl Mix { pub fn new(v: f32) -> Self { Mix(crate::util::Smooth::new(v)) } #[inline] pub fn next(&mut self) -> (f32, f32) { let m = self.0.next(); ((1.0 - m).min(0.5) * 2.0, m.min(0.5) * 2.0) } }
/// The plain blend, for effects that keep the sound in step with itself.
#[inline] pub fn blend(dry: f32, wet: f32, m: f32) -> f32 { dry + (wet - dry) * m }
