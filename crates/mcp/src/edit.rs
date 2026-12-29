//! Transactional edits of the very same Song model used by the desktop application.
use crate::paths::Scope;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use song::*;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};
pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
/// An existing numeric ID or the alias of an object created earlier in this batch.
pub enum Ref {
    Id(Id),
    Alias(String),
}
impl Ref {
    fn get(&self, a: &HashMap<String, Id>) -> Result<Id> {
        match self {
            Self::Id(n) => Ok(*n),
            Self::Alias(s) => a
                .get(s)
                .copied()
                .ok_or_else(|| format!("Unknown batch alias {s:?}; create it in an earlier edit")),
        }
    }
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewNote {
    /// Start in ticks, relative to the pattern. 960 ticks = quarter note.
    t: i64,
    len: i64,
    key: u8,
    vel: f32,
    #[serde(default)]
    pan: f32,
    #[serde(default)]
    fine: f32,
    #[serde(default)]
    slide: bool,
}
impl NewNote {
    fn make(self) -> Result<Note> {
        let n = Note {
            t: self.t,
            len: self.len,
            key: self.key,
            vel: self.vel,
            pan: self.pan,
            fine: self.fine,
            slide: self.slide,
        };
        check_note(&n)?;
        Ok(n)
    }
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewPoint {
    t: i64,
    v: f32,
    #[serde(default)]
    bend: f32,
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewMark {
    t: i64,
    name: String,
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NotesMode {
    Append,
    Replace,
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClipKind {
    Pattern,
    Audio,
    Curve,
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    Channel,
    Pattern,
    Track,
    Effect,
    Clip,
    Curve,
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    ChannelVolume { channel: Ref },
    ChannelPan { channel: Ref },
    TrackVolume { track: Ref },
    TrackPan { track: Ref },
    Wet { effect: Ref },
    Knob { device: Ref, knob: String },
    Tempo,
}
impl Target {
    fn resolve(self, s: &Song, a: &HashMap<String, Id>) -> Result<Aim> {
        Ok(match self {
            Self::ChannelVolume { channel } => Aim::ChannelVol(channel_id(s, channel.get(a)?)?),
            Self::ChannelPan { channel } => Aim::ChannelPan(channel_id(s, channel.get(a)?)?),
            Self::TrackVolume { track } => Aim::TrackVol(track_id(s, track.get(a)?)?),
            Self::TrackPan { track } => Aim::TrackPan(track_id(s, track.get(a)?)?),
            Self::Wet { effect } => {
                let id = effect.get(a)?;
                need(s.slot(id), "effect", id)?;
                Aim::Wet(id)
            }
            Self::Knob { device, knob } => {
                let id = device.get(a)?;
                let d = need(s.device(id), "device", id)?;
                Aim::Knob(
                    id,
                    d.knob(&knob).ok_or_else(|| {
                        format!("Unknown native knob {knob:?}; use headroom_device_catalog")
                    })? as u32,
                )
            }
            Self::Tempo => Aim::Tempo,
        })
    }
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    /// Set global settings. Omitted fields stay unchanged. Use clear_loop to remove loop.
    Song {
        name: Option<String>,
        tempo: Option<f32>,
        beats: Option<u8>,
        unit: Option<u8>,
        swing: Option<f32>,
        key_root: Option<u8>,
        key_scale: Option<u8>,
        notes: Option<String>,
        loop_ticks: Option<[i64; 2]>,
        clear_loop: Option<bool>,
    },
    /// Add a built-in instrument with a mixer track. Discover IDs/knobs from headroom_device_catalog.
    AddChannel {
        name: String,
        kind: String,
        #[serde(default)]
        knobs: BTreeMap<String, f32>,
        sample: Option<String>,
        preset: Option<String>,
        alias: Option<String>,
    },
    /// Import an authorized local audio file as an audio channel. Decode only on this explicit request.
    ImportAudio {
        name: String,
        path: String,
        tempo: Option<f32>,
        alias: Option<String>,
    },
    /// Set channel strip, performance or audio clip source settings.
    Channel {
        id: Ref,
        name: Option<String>,
        color: Option<u8>,
        volume: Option<f32>,
        pan: Option<f32>,
        tune: Option<i32>,
        mute: Option<bool>,
        solo: Option<bool>,
        track: Option<Ref>,
        key: Option<u8>,
        swing: Option<f32>,
        human: Option<f32>,
        chord: Option<Vec<i8>>,
        arp_on: Option<bool>,
        arp_way: Option<u8>,
        arp_step: Option<i64>,
        arp_octaves: Option<u8>,
        arp_gate: Option<f32>,
        audio_pitch: Option<f32>,
        audio_gain: Option<f32>,
        audio_reverse: Option<bool>,
        audio_tempo: Option<f32>,
        clear_audio_tempo: Option<bool>,
    },
    /// Create a reusable musical pattern, fixed=0 for automatic length.
    AddPattern {
        name: String,
        fixed: Option<i64>,
        alias: Option<String>,
    },
    Pattern {
        id: Ref,
        name: Option<String>,
        color: Option<u8>,
        fixed: Option<i64>,
    },
    /// Append or replace ALL notes in one pattern/channel. Notes are sorted by time and pitch.
    Notes {
        pattern: Ref,
        channel: Ref,
        mode: NotesMode,
        notes: Vec<NewNote>,
    },
    /// Transform selected note indices from headroom_inspect, or all when indices are omitted.
    TransformNotes {
        pattern: Ref,
        channel: Ref,
        indices: Option<Vec<usize>>,
        transpose: Option<i16>,
        shift: Option<i64>,
        quantize_grid: Option<i64>,
        quantize_strength: Option<f32>,
        strum_gap: Option<i64>,
        velocity_scale: Option<f32>,
        length_scale: Option<f32>,
        delete: Option<bool>,
    },
    /// Place a pattern, imported audio channel, or automation curve on the playlist.
    PlaceClip {
        kind: ClipKind,
        source: Ref,
        lane: u16,
        t: i64,
        len: Option<i64>,
        offset: Option<i64>,
        gain: Option<f32>,
        alias: Option<String>,
    },
    Clip {
        id: Ref,
        lane: Option<u16>,
        t: Option<i64>,
        len: Option<i64>,
        offset: Option<i64>,
        mute: Option<bool>,
        gain: Option<f32>,
        fade_in: Option<i64>,
        fade_out: Option<i64>,
    },
    /// Split a clip at a tick inside it, preserving its source offset.
    SliceClip {
        id: Ref,
        t: i64,
        alias: Option<String>,
    },
    /// Give a clip its own source copy, so edits do not affect other instances.
    UniqueClip {
        id: Ref,
        alias: Option<String>,
    },
    AddTrack {
        name: String,
        alias: Option<String>,
    },
    Track {
        id: Ref,
        name: Option<String>,
        color: Option<u8>,
        volume: Option<f32>,
        pan: Option<f32>,
        width: Option<f32>,
        mute: Option<bool>,
        solo: Option<bool>,
    },
    /// Set an output route; feedback cycles and master routing are rejected.
    Route {
        from: Ref,
        to: Ref,
    },
    /// Set or remove a send; level=0 removes it.
    Send {
        from: Ref,
        to: Ref,
        level: f32,
    },
    AddEffect {
        track: Ref,
        kind: String,
        #[serde(default)]
        knobs: BTreeMap<String, f32>,
        preset: Option<String>,
        alias: Option<String>,
    },
    /// Effect mix, bypass, optional sidechain, optional position in track chain.
    Effect {
        id: Ref,
        enabled: Option<bool>,
        wet: Option<f32>,
        sidechain: Option<Ref>,
        clear_sidechain: Option<bool>,
        position: Option<usize>,
    },
    /// Update named native device parameters, sample path or replace device kind. External plugins cannot be loaded by this server.
    Device {
        id: Ref,
        kind: Option<String>,
        #[serde(default)]
        knobs: BTreeMap<String, f32>,
        sample: Option<String>,
        preset: Option<String>,
    },
    /// Create normalized automation points for a device, mixer strip or tempo.
    AddAutomation {
        name: String,
        target: Target,
        points: Vec<NewPoint>,
        alias: Option<String>,
    },
    Automation {
        id: Ref,
        name: Option<String>,
        color: Option<u8>,
        target: Option<Target>,
        points: Option<Vec<NewPoint>>,
    },
    Lane {
        lane: u16,
        name: Option<String>,
        color: Option<u8>,
        clear_color: Option<bool>,
        mute: Option<bool>,
        solo: Option<bool>,
        height: Option<f32>,
    },
    /// Replace song markers with the supplied list.
    Markers {
        markers: Vec<NewMark>,
    },
    /// Assign or remove a MIDI CC mapping (0–127).
    Midi {
        cc: u8,
        target: Option<Target>,
    },
    /// Duplicate a channel, pattern, clip or curve; duplicated channels share the original mixer track, like the GUI.
    Duplicate {
        kind: TargetKind,
        id: Ref,
        alias: Option<String>,
    },
    /// Remove an object and its dependent references. Master cannot be removed.
    Remove {
        kind: TargetKind,
        id: Ref,
    },
}
fn need<T>(v: Option<T>, what: &str, id: Id) -> Result<T> {
    v.ok_or_else(|| format!("Unknown {what} ID {id}; inspect the current project"))
}
fn channel_id(s: &Song, id: Id) -> Result<Id> {
    need(s.channel(id), "channel", id)?;
    Ok(id)
}
fn track_id(s: &Song, id: Id) -> Result<Id> {
    need(s.track(id), "track", id)?;
    Ok(id)
}
fn range(v: f32, min: f32, max: f32, what: &str) -> Result<f32> {
    if v.is_finite() && (min..=max).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{what} must be in [{min}, {max}]"))
    }
}
fn tick(v: i64, what: &str) -> Result<i64> {
    if (0..=LONGEST).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{what} must be in [0, {LONGEST}] ticks"))
    }
}
fn text(v: String, what: &str) -> Result<String> {
    if v.len() > 16384 || v.contains('\0') {
        Err(format!("{what} is too long or contains NUL"))
    } else {
        Ok(v)
    }
}
fn color(v: u8) -> Result<u8> {
    if v < song::edit::COLORS {
        Ok(v)
    } else {
        Err("Color index must be 0..11".into())
    }
}
fn bounded(v: i64, min: i64, max: i64, label: &str) -> Result<i64> {
    if (min..=max).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{label} must be in [{min}, {max}]"))
    }
}
fn check_note(n: &Note) -> Result<()> {
    tick(n.t, "Note start")?;
    bounded(n.len, 1, LONGEST, "Note duration")?;
    if n.t + n.len > LONGEST || n.key > 127 {
        return Err("Note extends beyond song limit or MIDI key >127".into());
    }
    range(n.vel, 0.01, 1., "Velocity")?;
    range(n.pan, -1., 1., "Note pan")?;
    range(n.fine, -1200., 1200., "Fine pitch")?;
    Ok(())
}
fn points(v: Vec<NewPoint>) -> Result<Vec<Point>> {
    if v.len() < 2 || v.len() > 65536 {
        return Err("Automation needs 2..65536 points".into());
    }
    let mut p = Vec::with_capacity(v.len());
    for n in v {
        p.push(Point {
            t: tick(n.t, "Point ticks")?,
            v: range(n.v, 0., 1., "Point value")?,
            bend: if n.bend == 2. {
                2.
            } else {
                range(n.bend, -1., 1., "Bend")?
            },
        });
    }
    p.sort_by_key(|p| p.t);
    if p.windows(2).any(|x| x[0].t == x[1].t) {
        return Err("Automation times must be unique".into());
    }
    Ok(p)
}
fn alias(a: &mut HashMap<String, Id>, name: Option<String>, id: Id) -> Result<Value> {
    if let Some(n) = name {
        if n.is_empty() || n.len() > 100 || a.insert(n, id).is_some() {
            return Err("Batch aliases must be unique, nonempty and <=100 characters".into());
        }
    }
    Ok(json!({"id":id}))
}
fn new_device(kind: String, instrument: bool) -> Result<Device> {
    let k = dsp::kind(&kind)
        .ok_or_else(|| format!("Unknown native device {kind:?}. Use headroom_device_catalog."))?;
    if (k.class == dsp::Class::Instrument) != instrument {
        return Err("Instrument/effect category mismatch".into());
    }
    Ok(Device::new(&kind))
}
fn apply_preset(d: &mut Device, preset: Option<String>) -> Result<()> {
    if let Some(p) = preset {
        crate::presets::named(&d.kind, &p)
            .ok_or_else(|| {
                format!(
                    "Unknown preset {p:?} for {}; inspect device catalog",
                    d.kind
                )
            })?
            .put(d);
    }
    Ok(())
}
fn patch_device(
    d: &mut Device,
    knobs: BTreeMap<String, f32>,
    sample: Option<String>,
    scope: &Scope,
) -> Result<()> {
    if d.outside.is_some() {
        return Err(
            "External plugin parameters are opaque; edit them in the native application".into(),
        );
    }
    if let Some(p) = sample {
        if !matches!(d.kind.as_str(), "sampler" | "slicer" | "keys") {
            return Err("This instrument does not accept sample paths".into());
        }
        let name = scope.asset_name(&p)?;
        if d.kind == "keys" {
            if !name.to_ascii_lowercase().ends_with(".sfz")
                && !name
                    .split_once('#')
                    .is_some_and(|(f, _)| f.to_ascii_lowercase().ends_with(".sf2"))
            {
                return Err("Keys expects an SFZ file or a SoundFont file.sf2#bank:preset".into());
            }
        } else {
            scope.check_audio(&scope.asset(&p)?)?;
        }
        d.sound = name;
    }
    for (n, v) in knobs {
        let i = d
            .knob(&n)
            .ok_or_else(|| format!("{} does not have knob {n:?}", d.kind))?;
        let p = &d.info().unwrap().params[i];
        d.v[i] = range(v, p.min, p.max, &n)?;
    }
    Ok(())
}
macro_rules! set {
    ($obj:expr,$field:ident,$x:expr) => {
        if let Some(v) = $x {
            $obj.$field = v;
        }
    };
    ($obj:expr,$field:ident,$x:expr,$f:expr) => {
        if let Some(v) = $x {
            $obj.$field = ($f)(v)?;
        }
    };
}
pub fn batch(s: &mut Song, edits: Vec<Edit>, scope: &Scope) -> Result<Value> {
    if edits.is_empty() || edits.len() > 256 {
        return Err("Provide 1..256 edits per transaction".into());
    }
    let mut a = HashMap::new();
    let mut results = Vec::new();
    for (index, e) in edits.into_iter().enumerate() {
        if s.next > u32::MAX - 1024 {
            return Err("ID space exhausted; use a fresh project".into());
        }
        let v = one(s, e, scope, &mut a)
            .map_err(|e| format!("Edit {index}: {e}; transaction not applied"))?;
        limits(s)?;
        results.push(v);
    }
    validate(s)?;
    Ok(json!({"edits":results,"aliases":a}))
}
fn one(s: &mut Song, e: Edit, scope: &Scope, a: &mut HashMap<String, Id>) -> Result<Value> {
    match e {
        Edit::Song {
            name,
            tempo,
            beats,
            unit,
            swing,
            key_root,
            key_scale,
            notes,
            loop_ticks,
            clear_loop,
        } => {
            set!(s, name, name, |v| text(v, "Song name"));
            set!(s, tempo, tempo, |v| range(v, 10., 522., "Tempo BPM"));
            if let Some(v) = beats {
                s.beats = bounded(v.into(), 1, 32, "Beats per bar")? as u8
            }
            if let Some(v) = unit {
                if !matches!(v, 1 | 2 | 4 | 8 | 16) {
                    return Err("Time signature denominator must be 1,2,4,8,16".into());
                }
                s.unit = v
            }
            set!(s, swing, swing, |v| range(v, 0., 1., "Swing"));
            if let Some(v) = key_root {
                s.key.root = bounded(v.into(), 0, 11, "Key root")? as u8
            }
            if let Some(v) = key_scale {
                s.key.scale =
                    bounded(v.into(), 0, song::theory::SCALES.len() as i64 - 1, "Scale")? as u8
            }
            set!(s, notes, notes, |v| text(v, "Song notes"));
            if clear_loop == Some(true) {
                s.round = None
            }
            if let Some([x, y]) = loop_ticks {
                tick(x, "Loop start")?;
                tick(y, "Loop end")?;
                if y <= x {
                    return Err("Loop end must follow start".into());
                }
                s.round = Some((x, y))
            }
            Ok(json!({"updated":"song"}))
        }
        Edit::AddChannel {
            name,
            kind,
            knobs,
            sample,
            preset,
            alias: n,
        } => {
            let mut d = new_device(kind, true)?;
            apply_preset(&mut d, preset)?;
            patch_device(&mut d, knobs, sample, scope)?;
            let id = s.add_channel(&text(name, "Channel name")?, d);
            let track = s.channel(id).unwrap().track;
            let mut v = alias(a, n, id)?;
            v["track"] = json!(track);
            Ok(v)
        }
        Edit::ImportAudio {
            name,
            path,
            tempo,
            alias: n,
        } => {
            let p = scope.asset(&path)?;
            scope.check_audio(&p)?;
            let sample = engine::files::scan_bounded(&p, scope.max_seconds, |_,_,_,_|Ok(()))?;
            let secs = sample.frames as f32 / sample.sr as f32;
            if !secs.is_finite() || secs <= 0. || secs > scope.max_seconds as f32 {
                return Err("Audio duration exceeds configured limit".into());
            }
            let tempo = tempo
                .map(|v| range(v, 10., 600., "Audio source BPM"))
                .transpose()?
                .or(sample.tempo);
            let id = s.add_audio(
                &text(name, "Audio name")?,
                &scope.asset_name(&path)?,
                secs,
                tempo,
            );
            let track = s.channel(id).unwrap().track;
            let mut v = alias(a, n, id)?;
            v["track"] = json!(track);
            v["seconds"] = json!(secs);
            v["sample_rate"] = json!(sample.sr);
            Ok(v)
        }
        Edit::Channel {
            id,
            name,
            color: c,
            volume,
            pan,
            tune,
            mute,
            solo,
            track,
            key,
            swing,
            human,
            chord,
            arp_on,
            arp_way,
            arp_step,
            arp_octaves,
            arp_gate,
            audio_pitch,
            audio_gain,
            audio_reverse,
            audio_tempo,
            clear_audio_tempo,
        } => {
            let id = id.get(a)?;
            let track = track.map(|x| track_id(s, x.get(a)?)).transpose()?;
            let ch = need(s.channel_mut(id), "channel", id)?;
            set!(ch, name, name, |v| text(v, "Channel name"));
            set!(ch, color, c, color);
            set!(ch, vol, volume, |v| range(v, 0., 4., "Volume"));
            set!(ch, pan, pan, |v| range(v, -1., 1., "Pan"));
            if let Some(v) = tune {
                ch.tune = bounded(v.into(), -48, 48, "Channel tuning semitones")? as i32
            }
            set!(ch, mute, mute);
            set!(ch, solo, solo);
            set!(ch, track, track);
            if let Some(v) = key {
                ch.key = bounded(v.into(), 0, 127, "MIDI key")? as u8
            }
            set!(ch, swing, swing, |v| range(v, 0., 1., "Channel swing"));
            set!(ch, human, human, |v| range(v, 0., 1., "Humanize"));
            if let Some(v) = chord {
                if v.len() > 12 || v.iter().any(|x| !(-48..=48).contains(x)) {
                    return Err("Chord: <=12 offsets of -48..48 semitones".into());
                }
                ch.chord = v
            }
            set!(ch.arp, on, arp_on);
            if let Some(v) = arp_way {
                ch.arp.way = bounded(v.into(), 0, 4, "Arp direction")? as u8
            }
            set!(ch.arp, step, arp_step, |v| bounded(
                v,
                STEP / 8,
                PPQ * 4,
                "Arp gate step"
            ));
            if let Some(v) = arp_octaves {
                ch.arp.octaves = bounded(v.into(), 1, 6, "Arp octaves")? as u8
            }
            set!(ch.arp, gate, arp_gate, |v| range(v, 0.01, 1., "Arp gate"));
            if audio_pitch.is_some()
                || audio_gain.is_some()
                || audio_reverse.is_some()
                || audio_tempo.is_some()
                || clear_audio_tempo == Some(true)
            {
                let au = ch.audio.as_mut().ok_or("Channel is not audio")?;
                set!(au, pitch, audio_pitch, |v| range(
                    v,
                    -48.,
                    48.,
                    "Audio pitch"
                ));
                set!(au, gain, audio_gain, |v| range(v, 0., 8., "Audio gain"));
                set!(au, rev, audio_reverse);
                if clear_audio_tempo == Some(true) {
                    au.tempo = None
                }
                if let Some(v) = audio_tempo {
                    au.tempo = Some(range(v, 10., 600., "Audio source BPM")?)
                }
            }
            Ok(json!({"id":id}))
        }
        Edit::AddPattern {
            name,
            fixed,
            alias: n,
        } => {
            let id = s.add_pattern(&text(name, "Pattern name")?);
            if let Some(f) = fixed {
                s.pattern_mut(id).unwrap().fixed = tick(f, "Fixed length")?
            }
            alias(a, n, id)
        }
        Edit::Pattern {
            id,
            name,
            color: c,
            fixed,
        } => {
            let id = id.get(a)?;
            let p = need(s.pattern_mut(id), "pattern", id)?;
            set!(p, name, name, |v| text(v, "Pattern name"));
            set!(p, color, c, color);
            set!(p, fixed, fixed, |v| tick(v, "Fixed length"));
            Ok(json!({"id":id}))
        }
        Edit::Notes {
            pattern,
            channel,
            mode,
            notes,
        } => {
            let p = pattern.get(a)?;
            let ch = channel.get(a)?;
            if need(s.channel(ch), "channel", ch)?.audio.is_some() {
                return Err("Audio channels contain clips, not MIDI notes".into());
            }
            if notes.len() > 100000 {
                return Err("Too many notes in one operation".into());
            }
            let mut v = notes
                .into_iter()
                .map(NewNote::make)
                .collect::<Result<Vec<_>>>()?;
            let n = need(s.notes_mut(p, ch), "pattern", p)?;
            match mode {
                NotesMode::Append => n.append(&mut v),
                NotesMode::Replace => *n = v,
            }
            let count = n.len();
            if count == 0 {
                s.pattern_mut(p).unwrap().notes.remove(&ch);
            } else {
                s.sort_notes(p, ch)
            }
            Ok(json!({"pattern":p,"channel":ch,"count":count}))
        }
        Edit::TransformNotes {
            pattern,
            channel,
            indices,
            transpose,
            shift,
            quantize_grid,
            quantize_strength,
            strum_gap,
            velocity_scale,
            length_scale,
            delete,
        } => {
            let p = pattern.get(a)?;
            let ch = channel_id(s, channel.get(a)?)?;
            let n = need(s.notes_mut(p, ch), "pattern", p)?;
            let indexes = indices.unwrap_or_else(|| (0..n.len()).collect());
            let set: HashSet<usize> = indexes.iter().copied().collect();
            if set.len() != indexes.len() || indexes.iter().any(|i| *i >= n.len()) {
                return Err("Note indices must be unique and within the inspected note list".into());
            }
            let count = indexes.len();
            if delete == Some(true) {
                let mut i = 0;
                n.retain(|_| {
                    let keep = !set.contains(&i);
                    i += 1;
                    keep
                });
            } else {
                let mut selected: Vec<Note> = indexes.iter().map(|i| n[*i]).collect();
                if let Some(grid) = quantize_grid {
                    let grid = bounded(grid, 1, LONGEST, "Quantize grid")?;
                    let strength =
                        range(quantize_strength.unwrap_or(1.), 0., 1., "Quantize strength")?;
                    song::edit::quantize(&mut selected, grid, strength)
                }
                if let Some(gap) = strum_gap {
                    let gap = bounded(gap, 0, PPQ, "Strum spacing")?;
                    song::edit::strum(&mut selected, gap)
                }
                for x in &mut selected {
                    if let Some(t) = transpose {
                        x.key = bounded(x.key as i64 + t as i64, 0, 127, "Transposed pitch")? as u8
                    }
                    if let Some(t) = shift {
                        x.t = tick(
                            x.t.checked_add(t).ok_or("Note shift overflow")?,
                            "Shifted note start",
                        )?
                    }
                    if let Some(v) = velocity_scale {
                        x.vel = (x.vel * range(v, 0.01, 10., "Velocity scale")?).clamp(0.01, 1.)
                    }
                    if let Some(v) = length_scale {
                        x.len = (x.len as f64 * range(v, 0.01, 100., "Length scale")? as f64)
                            .round()
                            .max(1.) as i64
                    }
                    check_note(x)?
                }
                for (i, x) in indexes.into_iter().zip(selected) {
                    n[i] = x;
                }
            }
            if n.is_empty() {
                s.pattern_mut(p).unwrap().notes.remove(&ch);
            } else {
                s.sort_notes(p, ch)
            }
            Ok(json!({"pattern":p,"channel":ch,"affected":count}))
        }
        Edit::PlaceClip {
            kind,
            source,
            lane,
            t,
            len,
            offset,
            gain,
            alias: n,
        } => {
            let id = source.get(a)?;
            let what = match kind {
                ClipKind::Pattern => {
                    need(s.pattern(id), "pattern", id)?;
                    What::Pattern(id)
                }
                ClipKind::Audio => {
                    if need(s.channel(id), "channel", id)?.audio.is_none() {
                        return Err("Not an audio channel".into());
                    }
                    What::Audio(id)
                }
                ClipKind::Curve => {
                    need(s.curve(id), "automation", id)?;
                    What::Curve(id)
                }
            };
            let id = s.add_clip(
                what,
                bounded(lane.into(), 0, 499, "Lane index")? as u16,
                tick(t, "Clip start")?,
            );
            let c = s.clip_mut(id).unwrap();
            set!(c, len, len, |x| bounded(x, 1, LONGEST, "Clip length"));
            set!(c, off, offset, |x| tick(x, "Clip offset"));
            set!(c, gain, gain, |x| range(x, 0., 8., "Clip gain"));
            check_clip(c)?;
            alias(a, n, id)
        }
        Edit::Clip {
            id,
            lane,
            t,
            len,
            offset,
            mute,
            gain,
            fade_in,
            fade_out,
        } => {
            let id = id.get(a)?;
            if let Some(lane) = lane {
                bounded(lane.into(), 0, 499, "Lane")?;
                while s.lanes.len() <= lane as usize {
                    s.lanes.push(Arc::new(Lane {
                        high: 1.,
                        ..Default::default()
                    }))
                }
            }
            let c = need(s.clip_mut(id), "clip", id)?;
            set!(c, lane, lane);
            set!(c, t, t, |v| tick(v, "Clip start"));
            set!(c, len, len, |v| bounded(v, 1, LONGEST, "Clip length"));
            set!(c, off, offset, |v| tick(v, "Clip offset"));
            set!(c, mute, mute);
            set!(c, gain, gain, |v| range(v, 0., 8., "Clip gain"));
            if let Some(v) = fade_in {
                c.fade.0 = tick(v, "Fade in")?
            }
            if let Some(v) = fade_out {
                c.fade.1 = tick(v, "Fade out")?
            }
            check_clip(c)?;
            Ok(json!({"id":id}))
        }
        Edit::SliceClip { id, t, alias: n } => {
            let old = id.get(a)?;
            let id = need(
                s.slice(old, tick(t, "Slice")?),
                "clip or interior slice tick",
                old,
            )?;
            for id in [old, id] {
                if let Some(c) = s.clip_mut(id) {
                    c.fade.0 = c.fade.0.min(c.len);
                    c.fade.1 = c.fade.1.min(c.len)
                }
            }
            alias(a, n, id)
        }
        Edit::UniqueClip { id, alias: n } => {
            let id = id.get(a)?;
            let src = need(s.make_unique(id), "clip", id)?;
            alias(a, n, src)
        }
        Edit::AddTrack { name, alias: n } => {
            let id = s.add_track(&text(name, "Track name")?);
            alias(a, n, id)
        }
        Edit::Track {
            id,
            name,
            color: c,
            volume,
            pan,
            width,
            mute,
            solo,
        } => {
            let id = id.get(a)?;
            let t = need(s.track_mut(id), "track", id)?;
            set!(t, name, name, |v| text(v, "Track name"));
            set!(t, color, c, color);
            set!(t, vol, volume, |v| range(v, 0., 4., "Track volume"));
            set!(t, pan, pan, |v| range(v, -1., 1., "Track pan"));
            set!(t, width, width, |v| range(v, 0., 2., "Stereo width"));
            set!(t, mute, mute);
            set!(t, solo, solo);
            Ok(json!({"id":id}))
        }
        Edit::Route { from, to } => {
            let f = track_id(s, from.get(a)?)?;
            let t = track_id(s, to.get(a)?)?;
            if !s.route(f, t) {
                return Err("Routing rejected: master or feedback cycle".into());
            }
            Ok(json!({"from":f,"to":t}))
        }
        Edit::Send { from, to, level } => {
            let f = track_id(s, from.get(a)?)?;
            let t = track_id(s, to.get(a)?)?;
            let level = range(level, 0., 4., "Send level")?;
            if level == 0. {
                s.track_mut(f).unwrap().sends.retain(|x| x.0 != t)
            } else if !s.send(f, t, level) {
                return Err("Send rejected: master, same output or feedback cycle".into());
            }
            Ok(json!({"from":f,"to":t,"level":level}))
        }
        Edit::AddEffect {
            track,
            kind,
            knobs,
            preset,
            alias: n,
        } => {
            let t = track_id(s, track.get(a)?)?;
            let mut d = new_device(kind, false)?;
            apply_preset(&mut d, preset)?;
            patch_device(&mut d, knobs, None, scope)?;
            let id = s.add_effect(t, d).unwrap();
            alias(a, n, id)
        }
        Edit::Effect {
            id,
            enabled,
            wet,
            sidechain,
            clear_sidechain,
            position,
        } => {
            let id = id.get(a)?;
            let t = need(s.slot(id), "effect", id)?.0.id;
            let side = sidechain.map(|x| track_id(s, x.get(a)?)).transpose()?;
            if let Some(side) = side {
                if side == t || s.would_loop(side, t) {
                    return Err("Sidechain would introduce feedback".into());
                }
            }
            let sl = s.slot_mut(id).unwrap();
            set!(sl, on, enabled);
            set!(sl, wet, wet, |v| range(v, 0., 1., "Wet"));
            if clear_sidechain == Some(true) {
                sl.side = None
            }
            if side.is_some() {
                sl.side = side
            }
            if let Some(pos) = position {
                let slots = &mut s.track_mut(t).unwrap().slots;
                let cur = slots.iter().position(|x| x.id == id).unwrap();
                if pos >= slots.len() {
                    return Err("Effect position outside track chain".into());
                }
                let slot = slots.remove(cur);
                slots.insert(pos, slot)
            }
            Ok(json!({"id":id}))
        }
        Edit::Device {
            id,
            kind,
            knobs,
            sample,
            preset,
        } => {
            let id = id.get(a)?;
            let is_ch = s.channel(id).is_some();
            let old = need(s.device(id), "device", id)?;
            if old.outside.is_some() {
                return Err(
                    "Replacement of an external plugin is intentionally excluded; use the app"
                        .into(),
                );
            }
            if let Some(k) = kind {
                let d = new_device(k, is_ch)?;
                *s.device_mut(id).unwrap() = d;
                s.drop_curves(|x| matches!(x,Aim::Knob(d,_) if d==id));
                s.wires.retain(|_, x| !matches!(x,Aim::Knob(d,_) if *d==id));
            }
            let d = s.device_mut(id).unwrap();
            apply_preset(d, preset)?;
            patch_device(d, knobs, sample, scope)?;
            Ok(json!({"id":id}))
        }
        Edit::AddAutomation {
            name,
            target,
            points: p,
            alias: n,
        } => {
            let aim = target.resolve(s, a)?;
            let p = points(p)?;
            let id = s.add_curve(
                &text(name, "Automation name")?,
                aim,
                p[0].v,
                p.last().unwrap().t,
            );
            s.curve_mut(id).unwrap().points = p;
            alias(a, n, id)
        }
        Edit::Automation {
            id,
            name,
            color: c,
            target,
            points: p,
        } => {
            let id = id.get(a)?;
            let aim = target.map(|x| x.resolve(s, a)).transpose()?;
            let cve = need(s.curve_mut(id), "automation", id)?;
            set!(cve, name, name, |v| text(v, "Automation name"));
            set!(cve, color, c, color);
            set!(cve, aim, aim);
            if let Some(p) = p {
                cve.points = points(p)?
            }
            Ok(json!({"id":id}))
        }
        Edit::Lane {
            lane,
            name,
            color: c,
            clear_color,
            mute,
            solo,
            height,
        } => {
            bounded(lane.into(), 0, 499, "Lane")?;
            while s.lanes.len() <= lane as usize {
                s.lanes.push(Arc::new(Lane {
                    high: 1.,
                    ..Default::default()
                }))
            }
            let l = Arc::make_mut(&mut s.lanes[lane as usize]);
            set!(l, name, name, |v| text(v, "Lane name"));
            if clear_color == Some(true) {
                l.color = None
            }
            if let Some(v) = c {
                l.color = Some(color(v)?)
            }
            set!(l, mute, mute);
            set!(l, solo, solo);
            set!(l, high, height, |v| range(v, 0.2, 8., "Lane height"));
            Ok(json!({"lane":lane}))
        }
        Edit::Markers { markers } => {
            if markers.len() > 10000 {
                return Err("Too many markers".into());
            }
            let mut m = Vec::with_capacity(markers.len());
            for x in markers {
                m.push(Mark {
                    t: tick(x.t, "Marker time")?,
                    name: text(x.name, "Marker name")?,
                })
            }
            m.sort_by_key(|x| x.t);
            s.marks = m;
            Ok(json!({"count":s.marks.len()}))
        }
        Edit::Midi { cc, target } => {
            if cc > 127 {
                return Err("MIDI CC must be 0..127".into());
            }
            if let Some(t) = target {
                let aim = t.resolve(s, a)?;
                s.wires.insert(cc, aim);
            } else {
                s.wires.remove(&cc);
            }
            Ok(json!({"cc":cc}))
        }
        Edit::Duplicate { kind, id, alias: n } => {
            let id = id.get(a)?;
            let new = match kind {
                TargetKind::Channel => need(s.copy_channel(id), "channel", id)?,
                TargetKind::Pattern => need(s.copy_pattern(id), "pattern", id)?,
                TargetKind::Clip => {
                    let mut c = *need(s.clips.iter().find(|c| c.id == id), "clip", id)?;
                    c.id = s.id();
                    Arc::make_mut(&mut s.clips).push(c);
                    c.id
                }
                TargetKind::Curve => {
                    let mut c = (**need(s.curve(id), "automation", id)?).clone();
                    c.id = s.id();
                    let id = c.id;
                    s.curves.push(Arc::new(c));
                    id
                }
                TargetKind::Track | TargetKind::Effect => {
                    return Err(
                        "Duplicate track/effect not supported; add with same settings".into(),
                    );
                }
            };
            alias(a, n, new)
        }
        Edit::Remove { kind, id } => {
            let id = id.get(a)?;
            match kind {
                TargetKind::Channel => {
                    channel_id(s, id)?;
                    s.remove_channel(id)
                }
                TargetKind::Pattern => {
                    need(s.pattern(id), "pattern", id)?;
                    s.remove_pattern(id)
                }
                TargetKind::Track => {
                    track_id(s, id)?;
                    if id == MASTER {
                        return Err("Master cannot be removed".into());
                    }
                    s.remove_track(id)
                }
                TargetKind::Effect => {
                    need(s.slot(id), "effect", id)?;
                    s.remove_effect(id)
                }
                TargetKind::Clip => {
                    need(s.clips.iter().find(|c| c.id == id), "clip", id)?;
                    Arc::make_mut(&mut s.clips).retain(|c| c.id != id)
                }
                TargetKind::Curve => {
                    need(s.curve(id), "automation", id)?;
                    s.curves.retain(|c| c.id != id);
                    Arc::make_mut(&mut s.clips).retain(|c| c.what != What::Curve(id))
                }
            }
            let valid = |aim: Aim| aim_valid(s, aim);
            let mut w = s.wires.clone();
            w.retain(|_, aim| valid(*aim));
            s.wires = w;
            Ok(json!({"removed":id}))
        }
    }
}
fn check_clip(c: &Clip) -> Result<()> {
    tick(c.t, "Clip time")?;
    bounded(c.len, 1, LONGEST, "Clip length")?;
    tick(c.off, "Clip offset")?;
    if c.t + c.len > LONGEST
        || c.off + c.len > LONGEST
        || c.fade.0 < 0
        || c.fade.1 < 0
        || c.fade.0 > c.len
        || c.fade.1 > c.len
    {
        return Err("Clip time/offset/fades exceed valid extent".into());
    }
    Ok(())
}
fn aim_valid(s: &Song, aim: Aim) -> bool {
    match aim {
        Aim::Tempo => true,
        Aim::ChannelVol(id) | Aim::ChannelPan(id) => s.channel(id).is_some(),
        Aim::TrackVol(id) | Aim::TrackPan(id) => s.track(id).is_some(),
        Aim::Wet(id) => s.slot(id).is_some(),
        Aim::Knob(id, i) => s
            .device(id)
            .is_some_and(|d| d.outside.is_some() || (i as usize) < d.v.len()),
    }
}
fn limits(s: &Song) -> Result<()> {
    if s.channels.len() > 512
        || s.tracks.len() > 512
        || s.patterns.len() > 4096
        || s.curves.len() > 4096
        || s.clips.len() > 100000
        || s.lanes.len() > 500
        || s.tracks.iter().map(|t| t.slots.len()).sum::<usize>() > 4096
    {
        return Err("Project exceeds MCP size limits".into());
    }
    Ok(())
}
pub fn validate(s: &Song) -> Result<()> {
    limits(s)?;
    if s.version > VERSION || s.next < 2 || s.next > u32::MAX - 1024 {
        return Err("Unsupported version/ID space".into());
    }
    let mut ids = HashSet::new();
    let mut id_check = |id: Id| {
        if id == 0 || id >= s.next || !ids.insert(id) {
            Err(format!("Invalid or duplicate ID {id}"))
        } else {
            Ok(())
        }
    };
    let mut graph: HashMap<Id, Vec<Id>> = s.tracks.iter().map(|t| (t.id, Vec::new())).collect();
    let mut edge = |from: Id, to: Id| -> Result<()> {
        if !graph.contains_key(&to) {
            return Err(format!("Unknown destination track {to}"));
        }
        graph
            .get_mut(&from)
            .ok_or_else(|| format!("Unknown source track {from}"))?
            .push(to);
        Ok(())
    };
    for t in &s.tracks {
        id_check(t.id)?;
        for sl in &t.slots {
            id_check(sl.id)?;
            if let Some(side) = sl.side {
                edge(side, t.id)?;
            }
        }
        if let Some(out) = t.out {
            edge(t.id, out)?;
        }
        for (to, _) in &t.sends {
            edge(t.id, *to)?;
        }
    }
    let mut indegree: HashMap<Id, usize> = graph.keys().map(|&x| (x, 0)).collect();
    for edges in graph.values() {
        for to in edges {
            *indegree.get_mut(to).unwrap() += 1;
        }
    }
    let mut ready: Vec<Id> = indegree
        .iter()
        .filter_map(|(&id, &n)| (n == 0).then_some(id))
        .collect();
    let mut seen = 0;
    while let Some(id) = ready.pop() {
        seen += 1;
        for to in &graph[&id] {
            let n = indegree.get_mut(to).unwrap();
            *n -= 1;
            if *n == 0 {
                ready.push(*to)
            }
        }
    }
    if seen != graph.len() {
        return Err("Mixer output, send or sidechain feedback cycle".into());
    }

    if s.track(MASTER).is_none() {
        return Err("Missing master".into());
    }
    let mut note_count = 0usize;
    for c in &s.channels {
        id_check(c.id)?;
        track_id(s, c.track)?;
    }
    for p in &s.patterns {
        id_check(p.id)?;
        for (ch, notes) in &p.notes {
            channel_id(s, *ch)?;
            note_count += notes.len();
            if note_count > 500000 {
                return Err("Project contains more than 500000 notes".into());
            }
            for n in notes.iter() {
                check_note(n)?
            }
        }
    }
    for c in &s.curves {
        id_check(c.id)?;
        if !aim_valid(s, c.aim) {
            return Err(format!("Invalid automation target in {}", c.id));
        }
    }
    for c in s.clips.iter() {
        id_check(c.id)?;
        check_clip(c)?;
        if c.lane as usize >= s.lanes.len() {
            return Err("Invalid clip lane".into());
        }
        match c.what {
            What::Pattern(p) => {
                need(s.pattern(p), "pattern", p)?;
            }
            What::Audio(ch) => {
                if need(s.channel(ch), "channel", ch)?.audio.is_none() {
                    return Err("Clip refers to a non-audio channel".into());
                }
            }
            What::Curve(c) => {
                need(s.curve(c), "automation", c)?;
            }
        }
    }
    Ok(())
}
