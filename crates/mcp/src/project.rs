//! MCP session management and paginated project inspection. No sound engine until a render or media probe.
use crate::{
    edit::{self, Edit, Result},
    paths::{self, Scope, Staging},
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use song::*;
use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Empty {}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Open {
    /// Absolute path or relative to current project directory, within an explicitly configured root.
    path: String,
    #[serde(default)]
    discard_unsaved: bool,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Create {
    name: String,
    tempo: Option<f32>,
    #[serde(default)]
    discard_unsaved: bool,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Close {
    #[serde(default)]
    discard_unsaved: bool,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    revision: u64,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Apply {
    /// Required revision from project inspection; prevents stale agent edits.
    revision: u64,
    /// Apply all operations atomically, or none if any fails.
    edits: Vec<Edit>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Save {
    revision: u64,
    path: Option<String>,
    /// Explicitly allow replacing ONLY the file opened by this session, if its bytes are unchanged. Close its GUI window first.
    #[serde(default)]
    overwrite_opened: bool,
}
#[derive(Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    #[default]
    Summary,
    Channels,
    Patterns,
    Notes,
    Clips,
    Tracks,
    Effects,
    Automation,
    Lanes,
    Markers,
    Midi,
    Song,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Inspect {
    #[serde(default)]
    section: Section,
    /// Required for notes, optional elsewhere for selecting a single object (lane index for lanes).
    id: Option<Id>,
    /// Required for notes, selecting a channel; for effects, optionally filter by owning mixer track ID.
    channel: Option<Id>,
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    /// Omit to list all native device IDs; specify one for complete parameter metadata and native presets.
    kind: Option<String>,
    class: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    path: String,
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Wav16,
    Wav24,
    Wav32,
    Flac,
    Ogg,
    Mp3,
}
impl Format {
    fn kind(self) -> engine::files::Kind {
        use engine::files::Kind;
        match self {
            Self::Wav16 => Kind::Wav16,
            Self::Wav24 => Kind::Wav24,
            Self::Wav32 => Kind::Wav32,
            Self::Flac => Kind::Flac,
            Self::Ogg => Kind::Ogg,
            Self::Mp3 => Kind::Mp3,
        }
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Render {
    revision: u64,
    /// Omit to analyze audio without creating any file.
    path: Option<String>,
    format: Option<Format>,
    sample_rate: Option<u32>,
    /// Omit for arrangement, or supply pattern ID for pattern audition.
    pattern: Option<Id>,
    /// Restrict rendering to tick range [start,end], end exclusive.
    range: Option<[i64; 2]>,
    tail_seconds: Option<f32>,
    /// Isolate one mixer track, preserving native routing.
    track: Option<Id>,
    /// Return up to four seconds of stereo WAV as MCP audio content for capable hosts (explicit opt-in).
    #[serde(default)]
    include_audio_preview: bool,
}
struct State {
    song: Song,
    saved: Option<Song>,
    opened: Option<PathBuf>,
    original: Option<String>,
    revision: u64,
    back: VecDeque<Song>,
    forward: Vec<Song>,
}
impl State {
    fn dirty(&self) -> bool {
        self.saved
            .as_ref()
            .is_none_or(|s| !same_project(s, &self.song))
    }
}
fn same_project(a: &Song, b: &Song) -> bool {
    a.version == b.version && a.next == b.next && a.wires == b.wires && song::undo::same(a, b)
}
pub struct Session {
    pub scope: Scope,
    state: Option<State>,
    next_revision: u64,
}
impl Session {
    pub fn new(scope: Scope) -> Self {
        Self {
            scope,
            state: None,
            next_revision: 1,
        }
    }
    fn state(&self) -> Result<&State> {
        self.state
            .as_ref()
            .ok_or_else(|| "No active project; create or open one first".into())
    }
    fn mut_state(&mut self) -> Result<&mut State> {
        self.state
            .as_mut()
            .ok_or_else(|| "No active project; create or open one first".into())
    }
    fn check_revision(&self, revision: u64) -> Result<()> {
        if self.state()?.revision != revision {
            Err(format!(
                "Stale revision {revision}; current revision is {}. Inspect before retrying.",
                self.state()?.revision
            ))
        } else {
            Ok(())
        }
    }
    fn revision(&mut self) -> u64 {
        let id = self.next_revision;
        self.next_revision += 1;
        id
    }
    fn ensure_replace(&self, allow: bool) -> Result<()> {
        if self.state.as_ref().is_some_and(State::dirty) && !allow {
            Err("Current project has unsaved edits; save it first or explicitly set discard_unsaved=true".into())
        } else {
            Ok(())
        }
    }
    fn set_state(
        &mut self,
        song: Song,
        saved: Option<Song>,
        opened: Option<PathBuf>,
        original: Option<String>,
    ) {
        let revision = self.revision();
        self.state = Some(State {
            song,
            saved,
            opened,
            original,
            revision,
            back: VecDeque::new(),
            forward: Vec::new(),
        })
    }
    pub fn create(&mut self, p: Create) -> Result<Value> {
        self.ensure_replace(p.discard_unsaved)?;
        let mut s = Song::new();
        s.name = p.name;
        if s.name.len() > 16384 || s.name.contains('\0') {
            return Err("Invalid song name".into());
        }
        if let Some(t) = p.tempo {
            if !(10.0..=522.0).contains(&t) {
                return Err("Tempo must be 10..522 BPM".into());
            }
            s.tempo = t
        }
        self.scope.project_dir = self.scope.roots()[0].clone();
        self.set_state(s, None, None, None);
        self.summary()
    }
    pub fn open(&mut self, p: Open) -> Result<Value> {
        self.ensure_replace(p.discard_unsaved)?;
        let file = self.scope.project(&p.path)?;
        let original = paths::read_project(&file)?;
        let raw: Song = serde_json::from_str(&original)
            .map_err(|e| format!("Invalid Headroom project: {e}"))?;
        if raw.version > VERSION {
            return Err("Project requires a newer Headroom version".into());
        }
        // Use the app's native read/mend, retaining the original exact bytes for conflict checks.
        let song = Song::read(&original)?;
        edit::validate(&song)?;
        let repaired = raw != song;
        self.scope.project_dir = file.parent().unwrap().to_owned();
        self.set_state(song.clone(), Some(song), Some(file), Some(original));
        let mut result = self.summary()?;
        result["native_repairs"] = json!(repaired);
        result["asset_validation"] = self.validate()?;
        Ok(result)
    }
    pub fn close(&mut self, p: Close) -> Result<Value> {
        self.ensure_replace(p.discard_unsaved)?;
        self.state = None;
        self.scope.project_dir = self.scope.roots()[0].clone();
        Ok(json!({"closed":true}))
    }
    pub fn info(&self) -> Value {
        json!({"version":env!("CARGO_PKG_VERSION"),"file_version":VERSION,"ticks_per_quarter":PPQ,"sixteenth_ticks":STEP,"master_track_id":MASTER,"roots":self.scope.roots(),"library":self.scope.library,"maximum_render_seconds":self.scope.max_seconds,"project_open":self.state.is_some(),"transport":"stdio","live_audio":false,"external_plugin_execution":false,"workflow":["project_create or project_open","project_inspect / device_catalog","edit with current revision","project_validate","project_render (analysis or export)","project_save"]})
    }
    pub fn summary(&self) -> Result<Value> {
        let st = self.state()?;
        let s = &st.song;
        Ok(
            json!({"revision":st.revision,"dirty":st.dirty(),"path":st.opened,"name":s.name,"tempo":s.tempo,"time_signature":[s.beats,s.unit],"ticks_per_quarter":PPQ,"ticks_per_bar":s.bar(),"swing":s.swing,"key":{"root":s.key.root,"scale":s.key.scale,"name":s.key.name()},"length_ticks":s.len(),"estimated_seconds":s.len() as f64/PPQ as f64*60./s.tempo as f64,"counts":{"channels":s.channels.len(),"tracks":s.tracks.len(),"patterns":s.patterns.len(),"clips":s.clips.len(),"automation_curves":s.curves.len(),"notes":s.patterns.iter().flat_map(|p|p.notes.values()).map(|n|n.len()).sum::<usize>(),"lanes":s.lanes.len()},"initial_pattern_id":s.patterns.first().map(|p|p.id),"master_track_id":MASTER,"undo_available":!st.back.is_empty(),"redo_available":!st.forward.is_empty(),"loop_ticks":s.round}),
        )
    }
    pub fn inspect(&self, p: Inspect) -> Result<Value> {
        let st = self.state()?;
        let s = &st.song;
        let lim = p.limit.unwrap_or(50).clamp(1, 200);
        let rev = st.revision;
        fn page<T>(
            iter: impl Iterator<Item = T>,
            offset: usize,
            lim: usize,
            revision: u64,
            mut f: impl FnMut(T) -> Value,
        ) -> Value {
            let mut all = iter;
            let items: Vec<_> = all.by_ref().skip(offset).take(lim).map(&mut f).collect();
            let next = if all.next().is_some() {
                Some(offset.saturating_add(items.len()))
            } else {
                None
            };
            json!({"revision":revision,"offset":offset,"next_offset":next,"items":items})
        }
        Ok(match p.section {
            Section::Summary => self.summary()?,
            Section::Channels => page(
                s.channels
                    .iter()
                    .filter(|x| p.id.is_none_or(|id| id == x.id)),
                p.offset,
                lim,
                rev,
                |c| json!({"id":c.id,"name":c.name,"color":c.color,"device":device(&c.inst),"volume":c.vol,"pan":c.pan,"tune":c.tune,"mute":c.mute,"solo":c.solo,"track":c.track,"key":c.key,"swing":c.swing,"arp":c.arp,"chord":c.chord,"human":c.human,"audio":c.audio}),
            ),
            Section::Tracks => page(
                s.tracks.iter().filter(|x| p.id.is_none_or(|id| id == x.id)),
                p.offset,
                lim,
                rev,
                |t| json!({"id":t.id,"name":t.name,"color":t.color,"volume":t.vol,"pan":t.pan,"width":t.width,"mute":t.mute,"solo":t.solo,"output":t.out,"sends":t.sends,"effects":t.slots.iter().map(|sl|json!({"id":sl.id,"device":device(&sl.dev),"enabled":sl.on,"wet":sl.wet,"sidechain":sl.side})).take(64).collect::<Vec<_>>(),"effect_count":t.slots.len()}),
            ),
            Section::Effects => page(
                s.tracks
                    .iter()
                    .filter(|t| p.channel.is_none_or(|id| id == t.id))
                    .flat_map(|t| t.slots.iter().enumerate().map(move |(i, sl)| (t.id, i, sl)))
                    .filter(|(_, _, sl)| p.id.is_none_or(|id| id == sl.id)),
                p.offset,
                lim,
                rev,
                |(track, position, sl)| json!({"id":sl.id,"track":track,"position":position,"device":device(&sl.dev),"enabled":sl.on,"wet":sl.wet,"sidechain":sl.side}),
            ),
            Section::Patterns => page(
                s.patterns
                    .iter()
                    .filter(|x| p.id.is_none_or(|id| id == x.id)),
                p.offset,
                lim,
                rev,
                |x| json!({"id":x.id,"name":x.name,"color":x.color,"fixed_ticks":x.fixed,"length_ticks":x.len(s.bar()),"notes_by_channel":x.notes.iter().map(|(ch,n)|json!({"channel":ch,"count":n.len()})).collect::<Vec<_>>()}),
            ),
            Section::Notes => {
                let id = p.id.ok_or("id (pattern ID) required for notes")?;
                let ch = p.channel.ok_or("channel ID required for notes")?;
                let pat = s.pattern(id).ok_or("Unknown pattern")?;
                s.channel(ch).ok_or("Unknown channel")?;
                let mut v = page(
                    pat.of(ch).iter().enumerate(),
                    p.offset,
                    lim,
                    rev,
                    |(i, n)| json!({"index":i,"t":n.t,"len":n.len,"key":n.key,"key_name":song::theory::key_name(n.key),"vel":n.vel,"pan":n.pan,"fine":n.fine,"slide":n.slide}),
                );
                v["total"] = json!(pat.of(ch).len());
                v
            }
            Section::Clips => page(
                s.clips.iter().filter(|x| p.id.is_none_or(|id| id == x.id)),
                p.offset,
                lim,
                rev,
                |c| json!({"id":c.id,"source":c.what,"name":s.what_name(c.what),"lane":c.lane,"t":c.t,"len":c.len,"off":c.off,"mute":c.mute,"fade":c.fade,"gain":c.gain}),
            ),
            Section::Automation => {
                if let Some(id) = p.id {
                    let c = s.curve(id).ok_or("Unknown automation curve")?;
                    let mut v = page(c.points.iter(), p.offset, lim, rev, |p| json!(p));
                    v["curve"] = json!({"id":id,"name":c.name,"aim":c.aim,"target_name":s.aim_name(c.aim),"length_ticks":c.len()});
                    v
                } else {
                    page(
                        s.curves.iter(),
                        p.offset,
                        lim,
                        rev,
                        |c| json!({"id":c.id,"name":c.name,"color":c.color,"aim":c.aim,"target_name":s.aim_name(c.aim),"point_count":c.points.len(),"length_ticks":c.len()}),
                    )
                }
            }
            Section::Lanes => page(
                s.lanes
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| p.id.is_none_or(|id| id as usize == *i)),
                p.offset,
                lim,
                rev,
                |(i, l)| json!({"lane":i,"name":l.name,"color":l.color,"mute":l.mute,"solo":l.solo,"height":l.high}),
            ),
            Section::Markers => page(s.marks.iter(), p.offset, lim, rev, |m| json!(m)),
            Section::Midi => page(
                s.wires.iter(),
                p.offset,
                lim,
                rev,
                |(cc, a)| json!({"cc":cc,"aim":a,"target_name":s.aim_name(*a)}),
            ),
            Section::Song => {
                json!({"revision":rev,"name":s.name,"tempo":s.tempo,"beats":s.beats,"unit":s.unit,"swing":s.swing,"key":s.key,"notes":s.notes.chars().take(16384).collect::<String>(),"loop_ticks":s.round})
            }
        })
    }
    pub fn apply(&mut self, p: Apply) -> Result<Value> {
        self.check_revision(p.revision)?;
        let mut next = self.state()?.song.clone();
        let mut out = edit::batch(&mut next, p.edits, &self.scope)?;
        // COW native model: history shares unchanged patterns, tracks and note vectors.
        if !same_project(&next, &self.state()?.song) {
            let revision = self.revision();
            let st = self.mut_state()?;
            let old = std::mem::replace(&mut st.song, next);
            st.back.push_back(old);
            while st.back.len() > 40
                || st
                    .back
                    .iter()
                    .map(|s| {
                        s.patterns
                            .iter()
                            .flat_map(|p| p.notes.values())
                            .map(|n| n.len())
                            .sum::<usize>()
                    })
                    .sum::<usize>()
                    > 2_000_000
            {
                st.back.pop_front();
            }
            st.forward.clear();
            st.revision = revision;
        }
        out["project"] = self.summary()?;
        Ok(out)
    }
    pub fn undo(&mut self, p: Revision, redo: bool) -> Result<Value> {
        self.check_revision(p.revision)?;
        let revision = self.revision();
        let st = self.mut_state()?;
        if redo {
            let next = st.forward.pop().ok_or("Nothing to redo")?;
            let old = std::mem::replace(&mut st.song, next);
            st.back.push_back(old);
        } else {
            let prev = st.back.pop_back().ok_or("Nothing to undo")?;
            let old = std::mem::replace(&mut st.song, prev);
            st.forward.push(old)
        }
        st.revision = revision;
        self.summary()
    }
    pub fn validate(&self) -> Result<Value> {
        let st = self.state()?;
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let mut blocked = HashSet::new();
        if let Err(e) = edit::validate(&st.song) {
            errors.push(e)
        }
        let check_device = |d: &Device,
                            owner: &str,
                            errors: &mut Vec<String>,
                            warnings: &mut Vec<String>,
                            blocked: &mut HashSet<String>| {
            if d.outside.is_some() {
                warnings.push(format!(
                    "{owner}: external plugin preserved but cannot be executed by the MCP server"
                ));
                blocked.insert("external_plugin".into());
            } else if d.info().is_none() {
                errors.push(format!("{owner}: unknown device {:?}", d.kind));
            }
            if !d.sound.is_empty() && matches!(d.kind.as_str(), "sampler" | "slicer" | "keys") {
                if let Err(e) = self.scope.asset_name(&d.sound) {
                    errors.push(format!("{owner}: asset {:?}: {e}", d.sound));
                }
            } else if matches!(d.kind.as_str(), "sampler" | "slicer" | "keys") && d.sound.is_empty()
            {
                warnings.push(format!("{owner}: sample instrument has no sound selected"));
                blocked.insert("empty_sample".into());
            }
        };
        for c in &st.song.channels {
            if let Some(a) = &c.audio {
                match self
                    .scope
                    .asset(&a.file)
                    .and_then(|p| self.scope.check_audio(&p))
                {
                    Ok(()) => {}
                    Err(e) => errors.push(format!("Audio channel {}: {e}", c.id)),
                }
            } else {
                check_device(
                    &c.inst,
                    &format!("Channel {}", c.id),
                    &mut errors,
                    &mut warnings,
                    &mut blocked,
                )
            }
        }
        for t in &st.song.tracks {
            for sl in &t.slots {
                check_device(
                    &sl.dev,
                    &format!("Effect {}", sl.id),
                    &mut errors,
                    &mut warnings,
                    &mut blocked,
                )
            }
        }
        if st.song.clips.is_empty() {
            warnings.push(
                "No arrangement clips; render a pattern by ID or place patterns on the playlist"
                    .into(),
            )
        }
        let ok = errors.is_empty();
        let renderable = ok && blocked.is_empty();
        let error_count = errors.len();
        let warning_count = warnings.len();
        errors.truncate(100);
        warnings.truncate(100);
        let mut blocked: Vec<_> = blocked.into_iter().collect();
        blocked.sort();
        Ok(
            json!({"revision":st.revision,"valid":ok,"native_render_ready":renderable,"error_count":error_count,"warning_count":warning_count,"errors":errors,"warnings":warnings,"render_blockers":blocked,"note":"Path/check references validated; decoding and SFZ includes are verified by the scoped renderer when requested."}),
        )
    }
    pub fn save(&mut self, p: Save) -> Result<Value> {
        self.check_revision(p.revision)?;
        let state = self.state()?;
        let target = match p.path {
            Some(s) => self.scope.output(&s)?,
            None => state
                .opened
                .clone()
                .ok_or("Specify a new .headroom path for an unsaved project")?,
        };
        if !paths::ext(&target).eq_ignore_ascii_case("headroom") {
            return Err("Output project must use .headroom extension".into());
        }
        let target = self.scope.output(paths::utf8(&target)?)?;
        let replacing = target.exists();
        if replacing
            && (!p.overwrite_opened
                || state.opened.as_ref() != Some(&target)
                || state.original.is_none())
        {
            return Err("Existing output is protected. Choose a NEW file, or explicitly overwrite the unchanged file opened by this session.".into());
        }
        edit::validate(&state.song)?;
        // Rebase only native relative asset links when saving in another directory.
        let parent = target.parent().unwrap();
        let mut song = state.song.clone();
        if parent != self.scope.project_dir {
            let rebase = |s: &str| -> Result<String> {
                if s.starts_with("./")
                    || (!s.starts_with("@/")
                        && !Path::new(s.split('#').next().unwrap_or(s)).is_absolute())
                {
                    self.scope.asset_name(s)
                } else {
                    Ok(s.into())
                }
            };
            for c in &mut song.channels {
                let c = Arc::make_mut(c);
                if let Some(a) = &mut c.audio {
                    a.file = rebase(&a.file)?
                }
                if !c.inst.sound.is_empty()
                    && matches!(c.inst.kind.as_str(), "sampler" | "slicer" | "keys")
                {
                    c.inst.sound = rebase(&c.inst.sound)?
                }
            }
            for t in &mut song.tracks {
                for sl in &mut Arc::make_mut(t).slots {
                    if !sl.dev.sound.is_empty()
                        && matches!(sl.dev.kind.as_str(), "sampler" | "slicer" | "keys")
                    {
                        sl.dev.sound = rebase(&sl.dev.sound)?
                    }
                }
            }
        }
        let bytes = song.write();
        if bytes.len() as u64 > paths::PROJECT_BYTES {
            return Err("Project exceeds 64 MiB limit".into());
        }
        let staging = Staging::new(&target)?;
        let tmp = staging.file(&target);
        staging.write_file(&tmp, bytes.as_bytes())?;
        if replacing {
            staging.commit_replace(&tmp, &target, state.original.as_ref().unwrap())?
        } else {
            staging.commit_new(&tmp, &target)?
        }
        self.scope.project_dir = parent.to_owned();
        // Old undo entries refer to the prior directory; clear history only when moving.
        let moved = self
            .state()?
            .opened
            .as_ref()
            .and_then(|p| p.parent())
            .is_some_and(|p| p != parent);
        let rev = if !same_project(&song, &self.state()?.song) {
            Some(self.revision())
        } else {
            None
        };
        let st = self.mut_state()?;
        st.song = song.clone();
        st.saved = Some(song);
        st.opened = Some(target.clone());
        st.original = Some(bytes);
        if moved {
            st.back.clear();
            st.forward.clear()
        }
        if let Some(r) = rev {
            st.revision = r
        }
        let mut out = self.summary()?;
        out["saved"] = json!(target);
        out["overwrote_unchanged_opened_file"] = json!(replacing);
        out["history_reset_on_directory_change"] = json!(moved);
        Ok(out)
    }
    pub fn asset(&self, p: Asset) -> Result<Value> {
        let f = self.scope.asset(&p.path)?;
        let size = std::fs::metadata(&f).map_err(|e| e.to_string())?.len();
        if paths::ext(&f).eq_ignore_ascii_case("sf2") {
            let list = engine::files::Sf2::open(&f)?.list();
            let lim = p.limit.unwrap_or(60).clamp(1, 200);
            return Ok(
                json!({"path":f,"bytes":size,"preset_count":list.len(),"presets":list.iter().skip(p.offset).take(lim).map(|(b,q,n)|json!({"bank":b,"preset":q,"name":n})).collect::<Vec<_>>(),"next_offset":if p.offset.saturating_add(lim)<list.len(){Some(p.offset+lim)}else{None}}),
            );
        }
        if paths::ext(&f).eq_ignore_ascii_case("sfz") {
            return Ok(
                json!({"path":f,"bytes":size,"format":"sfz","note":"Includes and sample regions validated by scoped renderer; set instrument kind keys."}),
            );
        }
        self.scope.check_audio(&f)?;
        let sample = engine::files::read_bounded(&f, self.scope.max_seconds)?;
        let right = if sample.r.is_empty() {
            &sample.l
        } else {
            &sample.r
        };
        let mut result = measure(&sample.l, right, sample.sr as u32);
        result["path"] = json!(f);
        result["bytes"] = json!(size);
        result["channels"] = json!(if sample.r.is_empty() { 1 } else { 2 });
        result["root_key"] = json!(sample.root);
        result["tempo"] = json!(sample.tempo);
        result["loop_frames"] = json!(sample.lp);
        Ok(result)
    }
    pub fn render(&self, p: Render, cancel: &AtomicBool) -> Result<Value> {
        self.check_revision(p.revision)?;
        let st = self.state()?;
        let validation = self.validate()?;
        if validation["native_render_ready"] != true {
            return Err(format!(
                "Cannot render without resolving validation issues: {}",
                validation
            ));
        }
        let rate = p.sample_rate.unwrap_or(48000);
        if !matches!(rate, 22050 | 32000 | 44100 | 48000 | 88200 | 96000) {
            return Err("Supported sample rates: 22050, 32000, 44100, 48000, 88200, 96000".into());
        }
        let tail = p.tail_seconds.unwrap_or(2.);
        if !(0.0..=10.0).contains(&tail) {
            return Err("tail_seconds must be 0..10".into());
        }
        let mode = match p.pattern {
            Some(id) => {
                st.song.pattern(id).ok_or("Unknown pattern")?;
                engine::seq::Mode::Pattern(id)
            }
            None => engine::seq::Mode::Song,
        };
        let len = match mode {
            engine::seq::Mode::Pattern(id) => st.song.pattern(id).unwrap().len(st.song.bar()),
            engine::seq::Mode::Song => st.song.len(),
        };
        let [begin, end] = p.range.unwrap_or([0, len]);
        if begin < 0 || end <= begin || end > LONGEST {
            return Err(
                "Render needs a nonempty valid tick range; arrange clips or specify pattern ID"
                    .into(),
            );
        }
        if let Some(id) = p.track {
            st.song.track(id).ok_or("Unknown mixer track")?;
        }
        let requested_seconds =
            (end - begin) as f64 / PPQ as f64 * 60. / st.song.tempo as f64 + tail as f64;
        if requested_seconds > self.scope.max_seconds as f64 {
            return Err(
                "Requested range exceeds configured render duration. Select a shorter tick range."
                    .into(),
            );
        }
        let output = p.path.map(|s| self.scope.output(&s)).transpose()?;
        let kind = match (p.format, output.as_ref()) {
            (Some(f), _) => f.kind(),
            (None, Some(p)) => match paths::ext(p).to_ascii_lowercase().as_str() {
                "wav" => engine::files::Kind::Wav24,
                "flac" => engine::files::Kind::Flac,
                "ogg" => engine::files::Kind::Ogg,
                "mp3" => engine::files::Kind::Mp3,
                _ => return Err("Use .wav, .flac, .ogg or .mp3 extension".into()),
            },
            (None, None) => engine::files::Kind::Wav24,
        };
        if let Some(p) = &output {
            if p.exists() {
                return Err(
                    "Render refuses to overwrite existing outputs; choose a new filename".into(),
                );
            }
            if !paths::ext(p).eq_ignore_ascii_case(kind.ext()) {
                return Err("Output extension does not match format".into());
            }
        }
        let scope = self.scope.clone();
        let errors = Arc::new(Mutex::new(Vec::new()));
        let guard = engine::files::MediaGuard {
            check: Arc::new(move |p| scope.asset_path(p)),
            max_seconds: self.scope.max_seconds,
            errors: errors.clone(),
        };
        let start = Instant::now();
        let deadline =
            Duration::from_secs((self.scope.max_seconds as u64).saturating_mul(2).max(30));
        let want = engine::render::Want {
            sr: rate,
            mode,
            part: Some((begin, end)),
            tail,
            only: p.track,
        };
        let mut for_render = st.song.clone();
        for c in &mut for_render.channels {
            let c = Arc::make_mut(c);
            if let Some(a) = &mut c.audio {
                a.file = self.scope.asset_name(&a.file)?;
            } else if !c.inst.sound.is_empty()
                && matches!(c.inst.kind.as_str(), "sampler" | "slicer" | "keys")
            {
                c.inst.sound = self.scope.asset_name(&c.inst.sound)?;
            }
        }
        let out = engine::render::render_limited(
            &for_render,
            &want,
            self.scope.engine_roots(),
            Arc::new(engine::build::Nobody),
            (self.scope.max_seconds as usize * rate as usize).saturating_add(128),
            Some(guard),
            &mut |_| !cancel.load(Ordering::Relaxed) && start.elapsed() < deadline,
        );
        let err = errors.lock().unwrap();
        if !err.is_empty() {
            return Err(format!(
                "Native render failed to load media: {}",
                err.join("; ")
            ));
        }
        drop(err);
        let out = out.ok_or_else(|| {
            if cancel.load(Ordering::Relaxed) {
                "Render cancelled".to_owned()
            } else {
                "Render exceeded the configured frame or time limit".to_owned()
            }
        })?;
        if out.l.iter().chain(&out.r).any(|x| !x.is_finite()) {
            return Err(
                "Native render produced non-finite audio; inspect device and routing settings"
                    .into(),
            );
        }
        let mut result = measure(&out.l, &out.r, out.sr);
        result["revision"] = json!(st.revision);
        result["range_ticks"] = json!([begin, end]);
        result["render_elapsed_seconds"] = json!(start.elapsed().as_secs_f64());
        if cancel.load(Ordering::Relaxed) {
            return Err("Render cancelled before export".into());
        }
        if p.include_audio_preview {
            result["audio_preview_base64"] = json!(preview_wav(&out.l, &out.r, out.sr));
            result["audio_preview_seconds"] =
                json!((out.l.len().min(out.sr as usize * 4)) as f64 / out.sr as f64);
        }
        if let Some(path) = output {
            let stage = Staging::new(&path)?;
            let tmp = stage.file(&path);
            engine::files::write(&tmp, &out.l, &out.r, out.sr, kind)?;
            // Windows FlushFileBuffers requires a write-capable handle. Open the
            // existing staged file without truncating or creating it.
            std::fs::OpenOptions::new()
                .write(true)
                .open(&tmp)
                .and_then(|f| f.sync_all())
                .map_err(|e| format!("Cannot synchronize staged audio export: {e}"))?;
            if cancel.load(Ordering::Relaxed) {
                return Err("Render cancelled before publish".into());
            }
            stage.commit_new(&tmp, &path)?;
            result["exported"] = json!(path)
        }
        Ok(result)
    }
}
fn device(d: &Device) -> Value {
    let knobs = d.info().map(|k| {
        k.params
            .iter()
            .zip(&d.v)
            .map(|(p, v)| (p.id, *v))
            .collect::<std::collections::BTreeMap<_, _>>()
    });
    let outside=d.outside.as_ref().map(|o|json!({"format":o.format,"name":o.name,"uid":o.uid,"maker":o.maker,"instrument":o.instrument,"opaque_state_bytes":o.state.len()}));
    json!({"kind":d.kind,"name":d.name(),"knobs":knobs,"sample":d.sound,"preset":d.preset,"external":outside})
}
pub fn catalog(p: Catalog) -> Result<Value> {
    let class = |k: &dsp::Kind| {
        if k.class == dsp::Class::Instrument {
            "instrument"
        } else {
            "effect"
        }
    };
    if let Some(id) = p.kind {
        let k = dsp::kind(&id).ok_or("Unknown native device kind")?;
        return Ok(
            json!({"kind":k.id,"name":k.name,"class":class(k),"group":k.group,"help":k.help,"parameters":k.params.iter().enumerate().map(|(i,p)|json!({"index":i,"id":p.id,"name":p.name,"min":p.min,"max":p.max,"default":p.def,"unit":format!("{:?}",p.unit),"curve":format!("{:?}",p.curve),"help":p.help})).collect::<Vec<_>>(),"presets":crate::presets::all().iter().filter(|p|p.kind==id).map(|p|json!({"name":p.name,"group":p.group,"help":p.help,"knobs":p.knobs.iter().map(|(i,v)|(k.params[*i].id,*v)).collect::<std::collections::BTreeMap<_,_>>()})).collect::<Vec<_>>()}),
        );
    }
    if p.class
        .as_deref()
        .is_some_and(|s| !matches!(s, "instrument" | "effect"))
    {
        return Err("class is instrument or effect".into());
    }
    Ok(
        json!({"devices":dsp::kinds().iter().filter(|k|p.class.as_deref().is_none_or(|c|c==class(k))).map(|k|json!({"kind":k.id,"name":k.name,"class":class(k),"group":k.group,"help":k.help,"parameter_count":k.params.len()})).collect::<Vec<_>>() }),
    )
}
pub fn theory() -> Value {
    json!({"roots":song::theory::ROOTS,"scales":song::theory::SCALES.iter().enumerate().map(|(i,(n,intervals,help))|json!({"id":i,"name":n,"intervals":intervals,"help":help})).collect::<Vec<_>>(),"chords":song::theory::CHORDS.iter().map(|(n,intervals)|json!({"name":n,"intervals":intervals})).collect::<Vec<_>>(),"ticks_per_quarter":PPQ,"sixteenth_ticks":STEP})
}
fn measure(l: &[f32], r: &[f32], sr: u32) -> Value {
    let n = l.len().min(r.len());
    let (lufs, peak) = engine::render::loudness(&l[..n], &r[..n], sr as f32);
    let mut energy = 0f64;
    let mut el = 0f64;
    let mut er = 0f64;
    let mut xy = 0f64;
    let mut clipped = 0usize;
    let mut nonfinite = 0usize;
    for (&a, &b) in l.iter().zip(r) {
        let (a, b) = (a as f64, b as f64);
        if !a.is_finite() || !b.is_finite() {
            nonfinite += 1;
            continue;
        }
        el += a * a;
        er += b * b;
        xy += a * b;
        energy += a * a + b * b;
        if a.abs() > 1. || b.abs() > 1. {
            clipped += 1
        }
    }
    let db = |x: f64| 20. * x.max(1e-9).log10();
    let rms = db((energy / (n.max(1) * 2) as f64).sqrt());
    let corr = if el > 0. && er > 0. {
        (xy / (el * er).sqrt()).clamp(-1., 1.)
    } else {
        0.
    };
    let hop = n.div_ceil(64).max(1);
    let waveform: Vec<_> = l[..n]
        .chunks(hop)
        .zip(r[..n].chunks(hop))
        .map(|(a, b)| {
            let (min, max) = a.iter().zip(b).fold((0f32, 0f32), |(mn, mx), (&x, &y)| {
                (mn.min(x).min(y), mx.max(x).max(y))
            });
            [min, max]
        })
        .collect();
    json!({"frames":n,"duration_seconds":n as f64/sr as f64,"sample_rate":sr,"integrated_lufs":lufs,"sample_peak_dbfs":peak,"rms_dbfs":rms,"crest_factor_db":peak as f64-rms,"over_full_scale_frames":clipped,"nonfinite_frames":nonfinite,"stereo_correlation":corr,"waveform_min_max":waveform,"silent":energy<1e-12,"note":"Peak is sample peak, not oversampled true peak. Integer/codec exports can clip when frames exceed full scale."})
}

fn preview_wav(l: &[f32], r: &[f32], sr: u32) -> String {
    let n = l.len().min(r.len()).min(sr as usize * 4);
    let bytes = (n * 4) as u32;
    let mut b = Vec::with_capacity(n * 4 + 44);
    b.extend(b"RIFF");
    b.extend((36 + bytes).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(sr.to_le_bytes());
    b.extend((sr * 4).to_le_bytes());
    b.extend(4u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(bytes.to_le_bytes());
    for i in 0..n {
        for v in [l[i], r[i]] {
            b.extend(((v.clamp(-1., 1.) * 32767.).round() as i16).to_le_bytes())
        }
    }
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() {
                A[((v >> (18 - i * 6)) & 63) as usize] as char
            } else {
                '='
            })
        }
    }
    o
}
