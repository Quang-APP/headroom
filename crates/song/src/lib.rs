//! A song as it is written down: what to play, with what, and where it goes. Everything here is plain data that
//! is cheap to copy, so every step can be kept for undo.
pub mod edit;
pub mod theory;
pub mod undo;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{collections::BTreeMap, sync::Arc};

pub type Id = u32;
/// Ticks in a quarter note.
pub const PPQ: i64 = 960;
/// A step of the rack: a sixteenth.
pub const STEP: i64 = PPQ / 4;
pub const VERSION: u32 = 1;
/// Highest number of beats in a song: ten hours at 120.
pub const LONGEST: i64 = PPQ * 72_000;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Note { pub t: i64, pub len: i64, pub key: u8, pub vel: f32, #[serde(default, skip_serializing_if = "zero")] pub pan: f32, /// Hundredths of a semitone.
    #[serde(default, skip_serializing_if = "zero")] pub fine: f32, /// Does not sound itself, but pulls what sounds to its own pitch.
    #[serde(default, skip_serializing_if = "no")] pub slide: bool }
fn zero(v: &f32) -> bool { *v == 0.0 }
fn no(v: &bool) -> bool { !*v }
impl Note { pub fn new(t: i64, len: i64, key: u8, vel: f32) -> Note { Note { t, len, key, vel, pan: 0.0, fine: 0.0, slide: false } } pub fn end(&self) -> i64 { self.t + self.len } }

/// A plugin from outside: which one, and all it remembers.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
pub struct Outside { /// "clap", "vst3".
    pub format: String, pub path: String, pub uid: String, pub name: String, #[serde(default)] pub maker: String, #[serde(default, with = "b64")] pub state: Arc<Vec<u8>>, #[serde(default)] pub instrument: bool }

/// An instrument or effect with its knobs. Knobs are kept by name in the file, so that old songs open in newer versions.
#[derive(Clone, PartialEq, Debug)]
pub struct Device { pub kind: String, pub v: Vec<f32>, /// The file a sampler plays, or the name of a sound set.
    pub sound: String, pub preset: String, pub outside: Option<Box<Outside>> }
#[derive(Serialize, Deserialize)]
struct Written { kind: String, #[serde(default, skip_serializing_if = "BTreeMap::is_empty")] knobs: BTreeMap<String, f32>, #[serde(default, skip_serializing_if = "String::is_empty")] sound: String, #[serde(default, skip_serializing_if = "String::is_empty")] preset: String, #[serde(default, skip_serializing_if = "Option::is_none")] outside: Option<Box<Outside>> }
impl Serialize for Device { fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
    let knobs = match dsp::kind(&self.kind) { Some(k) => k.params.iter().zip(&self.v).filter(|(p, v)| **v != p.def).map(|(p, v)| (p.id.to_string(), *v)).collect(), None => self.v.iter().enumerate().map(|(i, v)| (i.to_string(), *v)).collect() };
    Written { kind: self.kind.clone(), knobs, sound: self.sound.clone(), preset: self.preset.clone(), outside: self.outside.clone() }.serialize(s) } }
impl<'d> Deserialize<'d> for Device { fn deserialize<D: Deserializer<'d>>(d: D) -> Result<Self, D::Error> {
    let w = Written::deserialize(d)?; let v = match dsp::kind(&w.kind) { Some(k) => k.params.iter().map(|p| w.knobs.get(p.id).map_or(p.def, |v| if v.is_finite() { v.clamp(p.min, p.max) } else { p.def })).collect(), None => { let mut m: Vec<(usize, f32)> = w.knobs.iter().filter_map(|(k, v)| k.parse().ok().map(|k| (k, *v))).collect(); m.sort_by_key(|m| m.0); let mut o = vec![]; for (i, v) in m { if i < 100_000 { while o.len() <= i { o.push(0.0); } o[i] = v; } } o } };
    Ok(Device { kind: w.kind, v, sound: w.sound, preset: w.preset, outside: w.outside }) } }
impl Device {
    pub fn new(kind: &str) -> Device { Device { kind: kind.into(), v: dsp::kind(kind).map_or(vec![], |k| k.params.iter().map(|p| p.def).collect()), sound: String::new(), preset: String::new(), outside: None } }
    pub fn outside(o: Outside) -> Device { Device { kind: "outside".into(), v: vec![], sound: String::new(), preset: String::new(), outside: Some(Box::new(o)) } }
    pub fn with(mut self, knobs: &[(&str, f32)]) -> Device { for (k, v) in knobs { let i = self.knob(k).unwrap_or_else(|| panic!("{} has no {k}", self.kind)); self.v[i] = *v; } self }
    pub fn knob(&self, id: &str) -> Option<usize> { dsp::kind(&self.kind)?.params.iter().position(|p| p.id == id) }
    pub fn info(&self) -> Option<&'static dsp::Kind> { dsp::kind(&self.kind) }
    pub fn name(&self) -> &str { match &self.outside { Some(o) => &o.name, None => self.info().map_or("?", |k| k.name) } }
    pub fn is_instrument(&self) -> bool { match &self.outside { Some(o) => o.instrument, None => self.info().is_some_and(|k| k.class == dsp::Class::Instrument) } }
}

/// Plays chords as runs of single notes.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Arp { pub on: bool, /// 0 up, 1 down, 2 up and down, 3 by chance, 4 as played.
    pub way: u8, /// Length of one note, in ticks.
    pub step: i64, pub octaves: u8, /// Part of the step that sounds.
    pub gate: f32 }
impl Default for Arp { fn default() -> Self { Arp { on: false, way: 0, step: STEP, octaves: 1, gate: 0.8 } } }

/// One sound of the rack: an instrument, or a recording that lies in the playlist.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Channel { pub id: Id, pub name: String, pub color: u8, pub inst: Device, pub vol: f32, pub pan: f32, #[serde(default)] pub tune: i32, #[serde(default)] pub mute: bool, #[serde(default)] pub solo: bool, /// The mixer track it goes to.
    pub track: Id, /// The key that plays steps.
    pub key: u8, #[serde(default = "one")] pub swing: f32, #[serde(default)] pub arp: Arp, /// Plays the key above by so many semitones as well: 0, 4, 7 is a chord.
    #[serde(default)] pub chord: Vec<i8>, /// How far each hit may stray, 0 to 1.
    #[serde(default)] pub human: f32, /// For recordings: how fast it was, so that it can follow the song.
    #[serde(default)] pub audio: Option<Audio> }
fn one() -> f32 { 1.0 }
/// How a recording lies in the song.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Audio { pub file: String, /// Quarter notes a minute of the recording, if it should follow the song.
    pub tempo: Option<f32>, /// Semitones.
    #[serde(default)] pub pitch: f32, #[serde(default = "one")] pub gain: f32, #[serde(default)] pub rev: bool, /// Length in seconds as recorded.
    pub secs: f32 }

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Pattern { pub id: Id, pub name: String, pub color: u8, /// A set length in ticks, or 0 to follow what is in it.
    #[serde(default)] pub fixed: i64, /// Notes by channel, sorted by time.
    pub notes: BTreeMap<Id, Arc<Vec<Note>>> }
impl Pattern {
    pub fn of(&self, ch: Id) -> &[Note] { self.notes.get(&ch).map_or(&[], |n| n.as_slice()) }
    /// Whole bars, at least one.
    pub fn len(&self, bar: i64) -> i64 { if self.fixed > 0 { return self.fixed; } let end = self.notes.values().flat_map(|n| n.iter()).map(|n| n.t + n.len.min(STEP)).max().unwrap_or(0); ((end + bar - 1) / bar).max(1) * bar }
    pub fn is_empty(&self) -> bool { self.notes.values().all(|n| n.is_empty()) }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Point { pub t: i64, /// 0 to 1, the place on the knob.
    pub v: f32, /// How the way from the last point here bends: -1 to 1. 2 is a jump.
    #[serde(default)] pub bend: f32 }
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, PartialOrd, Ord)]
pub enum Aim { /// Knob `1` of the device `0`. A device is known by the channel or effect it sits in.
    Knob(Id, u32), ChannelVol(Id), ChannelPan(Id), TrackVol(Id), TrackPan(Id), /// How much of an effect is heard.
    Wet(Id), Tempo }
/// A curve that turns a knob.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Curve { pub id: Id, pub name: String, pub color: u8, pub aim: Aim, pub points: Vec<Point> }
impl Curve {
    pub fn len(&self) -> i64 { self.points.last().map_or(PPQ * 4, |p| p.t).max(STEP) }
    pub fn at(&self, t: i64) -> f32 { curve(&self.points, t) }
}
pub fn curve(p: &[Point], t: i64) -> f32 { if p.is_empty() { return 0.0; } let i = p.partition_point(|p| p.t <= t); if i == 0 { return p[0].v; } if i == p.len() { return p[i - 1].v; } let (a, b) = (&p[i - 1], &p[i]); if b.bend > 1.5 { return a.v; } let x = (t - a.t) as f32 / (b.t - a.t).max(1) as f32; a.v + (b.v - a.v) * bent(x, b.bend) }
#[inline] pub fn bent(x: f32, k: f32) -> f32 { if k.abs() < 0.01 { x } else if k > 0.0 { x.powf(1.0 + k * 5.0) } else { 1.0 - (1.0 - x).powf(1.0 - k * 5.0) } }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum What { Pattern(Id), /// A recording: the channel that holds it.
    Audio(Id), Curve(Id) }
/// Something that lies in the playlist.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Clip { pub id: Id, pub what: What, pub lane: u16, pub t: i64, pub len: i64, /// Where inside it begins.
    #[serde(default)] pub off: i64, #[serde(default)] pub mute: bool, /// Ticks to come in and to go out, for recordings.
    #[serde(default)] pub fade: (i64, i64), #[serde(default = "one")] pub gain: f32 }
impl Clip { pub fn end(&self) -> i64 { self.t + self.len } }
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
pub struct Lane { pub name: String, #[serde(default)] pub color: Option<u8>, #[serde(default)] pub mute: bool, #[serde(default)] pub solo: bool, #[serde(default = "one")] pub high: f32 }

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Slot { pub id: Id, pub dev: Device, pub on: bool, /// Blend of the whole effect with what came in.
    pub wet: f32, /// The track it listens to, if any.
    #[serde(default)] pub side: Option<Id> }
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Track { pub id: Id, pub name: String, pub color: u8, pub vol: f32, pub pan: f32, #[serde(default = "one")] pub width: f32, #[serde(default)] pub mute: bool, #[serde(default)] pub solo: bool, pub slots: Vec<Slot>, /// Where it goes. The master has none.
    pub out: Option<Id>, /// Copies that go elsewhere as well, with their level.
    #[serde(default)] pub sends: Vec<(Id, f32)> }
impl Track { pub fn new(id: Id, name: &str, color: u8) -> Track { Track { id, name: name.into(), color, vol: 1.0, pan: 0.0, width: 1.0, mute: false, solo: false, slots: vec![], out: Some(MASTER), sends: vec![] } } }
pub const MASTER: Id = 1;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Mark { pub t: i64, pub name: String }

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Song {
    pub version: u32, pub name: String, pub tempo: f32, /// Beats in a bar, and which note is one beat.
    pub beats: u8, pub unit: u8, /// 0 to 1: how late every second sixteenth comes.
    pub swing: f32, pub key: theory::Key,
    pub channels: Vec<Arc<Channel>>, pub patterns: Vec<Arc<Pattern>>, pub curves: Vec<Arc<Curve>>, pub clips: Arc<Vec<Clip>>, pub lanes: Vec<Arc<Lane>>, pub tracks: Vec<Arc<Track>>, #[serde(default)] pub marks: Vec<Mark>,
    /// The part that repeats, if any.
    #[serde(default)] pub round: Option<(i64, i64)>, #[serde(default)] pub notes: String, pub next: Id,
    /// What the knobs of a keyboard on a cable turn, by their number.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")] pub wires: BTreeMap<u8, Aim>,
}
impl Default for Song { fn default() -> Self { Song::new() } }
impl Song {
    pub fn new() -> Song {
        let mut m = Track::new(MASTER, "Master", 0); m.out = None;
        let mut s = Song { version: VERSION, name: String::new(), tempo: 120.0, beats: 4, unit: 4, swing: 0.0, key: Default::default(), channels: vec![], patterns: vec![], curves: vec![], clips: Default::default(), lanes: (0..40).map(|_| Arc::new(Lane { high: 1.0, ..Default::default() })).collect(), tracks: vec![Arc::new(m)], marks: vec![], round: None, notes: String::new(), next: 2, wires: BTreeMap::new() };
        s.add_pattern("Pattern 1"); s
    }
    pub fn id(&mut self) -> Id { self.next += 1; self.next - 1 }
    pub fn bar(&self) -> i64 { PPQ * 4 * self.beats as i64 / self.unit.max(1) as i64 }
    pub fn beat(&self) -> i64 { PPQ * 4 / self.unit.max(1) as i64 }
    pub fn channel(&self, id: Id) -> Option<&Arc<Channel>> { self.channels.iter().find(|c| c.id == id) }
    pub fn channel_mut(&mut self, id: Id) -> Option<&mut Channel> { self.channels.iter_mut().find(|c| c.id == id).map(Arc::make_mut) }
    pub fn pattern(&self, id: Id) -> Option<&Arc<Pattern>> { self.patterns.iter().find(|c| c.id == id) }
    pub fn pattern_mut(&mut self, id: Id) -> Option<&mut Pattern> { self.patterns.iter_mut().find(|c| c.id == id).map(Arc::make_mut) }
    pub fn curve(&self, id: Id) -> Option<&Arc<Curve>> { self.curves.iter().find(|c| c.id == id) }
    pub fn curve_mut(&mut self, id: Id) -> Option<&mut Curve> { self.curves.iter_mut().find(|c| c.id == id).map(Arc::make_mut) }
    pub fn track(&self, id: Id) -> Option<&Arc<Track>> { self.tracks.iter().find(|c| c.id == id) }
    pub fn track_mut(&mut self, id: Id) -> Option<&mut Track> { self.tracks.iter_mut().find(|c| c.id == id).map(Arc::make_mut) }
    pub fn slot(&self, id: Id) -> Option<(&Arc<Track>, &Slot)> { self.tracks.iter().find_map(|t| t.slots.iter().find(|s| s.id == id).map(|s| (t, s))) }
    pub fn slot_mut(&mut self, id: Id) -> Option<&mut Slot> { let t = self.tracks.iter_mut().find(|t| t.slots.iter().any(|s| s.id == id))?; Arc::make_mut(t).slots.iter_mut().find(|s| s.id == id) }
    /// The device in a channel or an effect slot.
    pub fn device(&self, id: Id) -> Option<&Device> { self.channel(id).map(|c| &c.inst).or_else(|| self.slot(id).map(|s| &s.1.dev)) }
    pub fn device_mut(&mut self, id: Id) -> Option<&mut Device> { if self.channels.iter().any(|c| c.id == id) { return self.channel_mut(id).map(|c| &mut c.inst); } self.slot_mut(id).map(|s| &mut s.dev) }
    /// The end of the last clip.
    pub fn len(&self) -> i64 { self.clips.iter().map(|c| c.end()).max().unwrap_or(0) }
    pub fn is_empty(&self) -> bool { self.clips.is_empty() && self.patterns.iter().all(|p| p.is_empty()) }
    pub fn what_len(&self, w: What) -> i64 { match w { What::Pattern(p) => self.pattern(p).map_or(self.bar(), |p| p.len(self.bar())), What::Curve(c) => self.curve(c).map_or(self.bar(), |c| c.len()), What::Audio(c) => self.channel(c).and_then(|c| c.audio.as_ref()).map_or(self.bar(), |a| self.audio_len(a)) } }
    /// Length of a recording in ticks: with the song's tempo if it follows it.
    pub fn audio_len(&self, a: &Audio) -> i64 { ((a.secs * a.tempo.unwrap_or(self.tempo) / 60.0) as f64 * PPQ as f64).round().max(1.0) as i64 }
    pub fn what_name(&self, w: What) -> String { match w { What::Pattern(p) => self.pattern(p).map(|p| p.name.clone()), What::Curve(c) => self.curve(c).map(|c| c.name.clone()), What::Audio(c) => self.channel(c).map(|c| c.name.clone()) }.unwrap_or_default() }
    pub fn what_color(&self, w: What) -> u8 { match w { What::Pattern(p) => self.pattern(p).map(|p| p.color), What::Curve(c) => self.curve(c).map(|c| c.color), What::Audio(c) => self.channel(c).map(|c| c.color) }.unwrap_or(0) }
    pub fn write(&self) -> String { serde_json::to_string(self).unwrap() }
    pub fn read(s: &str) -> Result<Song, String> { let mut s: Song = serde_json::from_str(s).map_err(|e| e.to_string())?; if s.version > VERSION { return Err("newer".into()); } s.mend(); Ok(s) }
}

pub mod b64 {
    use super::*;
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    pub fn serialize<S: Serializer>(v: &Arc<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> { let mut o = String::with_capacity(v.len() * 4 / 3 + 4); for c in v.chunks(3) { let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; for i in 0..4 { o.push(if i <= c.len() { A[(n >> (18 - i * 6)) as usize & 63] as char } else { '=' }); } } s.serialize_str(&o) }
    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<Arc<Vec<u8>>, D::Error> { let s = String::deserialize(d)?; let mut o = Vec::with_capacity(s.len() * 3 / 4); let (mut n, mut k) = (0u32, 0); for b in s.bytes() { let Some(v) = A.iter().position(|a| *a == b) else { continue }; n = n << 6 | v as u32; k += 1; if k == 4 { o.extend([(n >> 16) as u8, (n >> 8) as u8, n as u8]); n = 0; k = 0; } } if k == 3 { o.extend([(n >> 10) as u8, (n >> 2) as u8]); } else if k == 2 { o.push((n >> 4) as u8); } Ok(Arc::new(o)) }
}
