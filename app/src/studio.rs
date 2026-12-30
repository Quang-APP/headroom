//! Everything the app knows while it runs, and what can be done with it.
use crate::{files, i18n::{self, Lang, tr}, library::Library, presets};
use dsp::Sample;
use engine::{Engine, build::Health, core::{Cmd, News}, files::{Ask, Got, Roots}, io::{Line, Setup}, seq::Mode};
use rack::{Rack, scan};
use serde::{Deserialize, Serialize};
use song::{undo::Undo, *};
use std::{collections::{HashMap, HashSet}, path::{Path, PathBuf}, sync::{Arc, atomic::Ordering::*, mpsc}, time::{Duration, Instant}};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)] pub enum Dock { #[default] Rack, Roll, Mixer }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)] pub enum Shelf { #[default] Sounds, Instruments, Effects, Plugins, Project }
/// What a tool does under the pointer.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)] pub enum Tool { #[default] Draw, Paint, Erase, Mute, Slice, Select }

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Prefs {
    pub lang: Lang, pub dark: bool, pub calm: bool, pub scale: f32, pub frames: u32, pub to: String, pub from: String, pub alone: bool, pub threads: usize,
    pub browser: bool, pub browser_w: f32, pub shelf: Shelf, pub dock: Dock, pub dock_h: f32, pub show_list: bool, pub show_dock: bool, pub learn: bool,
    pub recent: Vec<PathBuf>, pub folders: Vec<PathBuf>, pub plugin_folders: Vec<PathBuf>, pub stars: Vec<String>, pub last_dir: Option<PathBuf>, pub size: [f32; 2], pub max: bool,
    pub grid_roll: i64, pub grid_list: i64, pub ghost: bool, pub in_key: bool, pub click: bool, pub count_in: bool, pub quantize: bool, pub octave: i32, pub seen: HashSet<String>, pub above: bool, pub good_frames: Option<u32>, pub example: bool,
}
impl Default for Prefs { fn default() -> Self { Prefs { lang: Lang::En, dark: true, calm: false, scale: 1.0, frames: 128, to: String::new(), from: String::new(), alone: false, threads: 0, browser: true, browser_w: 236.0, shelf: Shelf::Sounds, dock: Dock::Rack, dock_h: 0.5, show_list: true, show_dock: true, learn: true, recent: vec![], folders: vec![], plugin_folders: vec![], stars: vec![], last_dir: None, size: [1440.0, 900.0], max: false, grid_roll: STEP, grid_list: 0, ghost: true, in_key: true, click: false, count_in: true, quantize: true, octave: 0, seen: HashSet::new(), above: true, good_frames: None, example: false } } }

pub struct Toast { pub text: String, pub bad: bool, pub born: Instant, pub act: Option<(&'static str, Act)> }
/// Longer work that runs beside the app.
pub struct Job { pub what: &'static str, pub done: Arc<std::sync::atomic::AtomicU32>, pub stop: Arc<std::sync::atomic::AtomicBool> }

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    New, Open, OpenAt(PathBuf), Save, SaveAs, Export, Undo, Redo, Play, Stop, Record, Loop(bool), Mode(Mode), Quit, Click, Show(Shown), Reveal(PathBuf), Settings, ConnectAi, Recover(PathBuf), Help, NewPattern, CopyPattern, Example(usize), Panic, Learn, AddTrack, Browse, Scan(bool), Close(Id), CollectStates,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Shown { List, Rack, Roll, Mixer }
/// What has to be asked before it happens.
#[derive(Clone, Debug, PartialEq)] pub enum Asked { Lose(Act), Export, Settings, Mcp, Keys, Recover(PathBuf, String), Tour }
pub enum Mail { Open(PathBuf), SaveTo(PathBuf), Exported(Result<PathBuf, String>), Stems(Result<PathBuf, String>), Folder(PathBuf), PluginFolder(PathBuf), Scanned(scan::Known), ExportTo(PathBuf, files::Export), Replace(Id, PathBuf), Measured(Vec<(u32, u32, f32)>), McpRoot(PathBuf), McpBinary(PathBuf) }

/// What the pointer is carrying from one part of the window to another.
#[derive(Clone, Debug, PartialEq)] pub enum Cargo { File(PathBuf), Kind(String, Option<usize>), Plugin(rack::Found), Pattern(Id), Curve(Id), Audio(Id) }

pub struct Studio {
    pub song: Song, pub undo: Undo, pub path: Option<PathBuf>, saved_disk: Option<String>, kept: Song, pub prefs: Prefs, preferences: crate::preferences::Store,
    pub engine: Engine, line: Option<Line>, parked: Option<engine::Core>, pub trouble: Option<String>, pub rack: Arc<Rack>, pub known: scan::Known, pub scanning: Option<(usize, usize, String)>, scan_rx: Option<mpsc::Receiver<(usize, usize, String)>>,
    pub pat: Id, pub ch: Id, pub track: Id, pub brush: What, pub tool: Tool, pub panels: Vec<Panel>, pub picked: HashSet<usize>, pub clips: HashSet<Id>, pub toasts: Vec<Toast>, pub jobs: Vec<Job>, pub asked: Option<Asked>,
    pub playing: bool, pub recording: bool, pub count: bool, pub lib: Library, pub search: String, pub cargo: Option<Cargo>, touched: Option<(&'static str, Option<u64>)>, pub mail: (mpsc::Sender<Mail>, mpsc::Receiver<Mail>), pub midi: Option<engine::midi::Midi>, pub held: HashMap<egui::Key, (Id, u8)>, pub down: HashMap<u8, f32>, open_notes: HashMap<(Id,u8), (Id,bool,f64,f32)>, tape: Option<Tape>, seen_overruns: [u32;4], pending_imports: std::collections::VecDeque<PendingImport>, import_group:u64, importing_group:u64, import_tick:i64,
    pub hearing: Option<crate::compare::Hearing>, pub last_vel: f32, pub last_len: i64, pub last_clip: i64, pub board: Vec<Note>, pub clip_board: Vec<Clip>, retried: Instant, lost: Option<Instant>, autosaved: Instant, dirty_since: Option<Instant>, pub quit: bool, pub peaks: HashMap<(usize, usize), Arc<Vec<(f32, f32)>>>, pub ctx: Option<egui::Context>, pub trying: Option<PathBuf>, wait_try: Option<(String, f32)>, pub export: files::Export, touches: HashMap<Id, u32>, pub last_touch: Option<(Id, u32)>, edited_at: HashMap<Id, Instant>, pub learned: Option<Aim>, pub started: Instant, pub measure: Option<Measure>, pub mcp_setup: Option<crate::ui::mcp::Setup>,
}
/// A floating window with the controls of one device.
#[derive(Clone, Debug)] pub struct Panel { pub id: Id, pub pos: egui::Pos2, pub born: Instant, pub tab: usize, pub fresh: bool }
/// A recording under way.
struct Tape { l: Vec<f32>, r: Vec<f32>, from: f64, dropped:u32 }
struct PendingImport{path:PathBuf,lane:Option<u16>,tick:i64,group:u64}
/// Looks for the shortest delay that runs clean.
pub struct Measure { pub at: usize, pub since: Instant, pub found: Vec<engine::io::DelayProbe>, start: Option<(u32,u32)>, was: u32 }
pub const SIZES: [u32; 6] = [32, 64, 128, 256, 512, 1024];

pub fn library_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("HEADROOM_LIBRARY").filter(|p| !p.is_empty()) { return p.into(); }
    if let Ok(e) = std::env::current_exe() && let Some(d) = e.parent() { for p in [d.join("library"), d.join("../share/headroom/library")] { if p.is_dir() { return p.canonicalize().unwrap_or(p); } } }
    desk::data().join("library")
}
fn prefs_file() -> PathBuf { desk::config().join("settings.json") }

impl Studio {
    pub fn new() -> Studio {
        let (preferences, prefs, warning) = crate::preferences::Store::open(prefs_file()); i18n::set(prefs.lang);
        let exe = std::env::current_exe().unwrap_or_else(|_| "headroom".into()); let rack = Rack::new(exe); let lib = library_dir(); *rack.roots.lock().unwrap() = vec![("".into(), lib.clone())];
        let threads = if prefs.threads > 0 { prefs.threads } else { std::thread::available_parallelism().map_or(1, |n| engine::io::automatic_workers(n.get())) }; let frames = prefs.frames;
        let (engine, core) = Engine::new(48000.0, threads, Roots { library: lib.clone(), song: None }, rack.clone(), false, move || { desk::hurry(frames, 48000); });
        let mut engine = engine; let midi = engine.midi.take().map(engine::midi::Midi::open); let mut song = files::fresh(); let known: scan::Known = std::fs::read(desk::config().join("plugins.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(); let undo = Undo::new(&song); let (pat, ch) = (song.patterns[0].id, song.channels.first().map_or(0, |c| c.id)); song.name.clear();
        let mut s = Studio { kept: song.clone(), undo, path: None, saved_disk: None, preferences, engine, line: None, parked: Some(core), trouble: None, rack, known, scanning: None, scan_rx: None, pat, ch, track: MASTER, brush: What::Pattern(pat), tool: Tool::Draw, panels: vec![], picked: HashSet::new(), clips: HashSet::new(), toasts: vec![], jobs: vec![], asked: None, playing: false, recording: false, count: false, lib: Library::new(&lib, &prefs.folders), search: String::new(), cargo: None, touched: None, mail: mpsc::channel(), midi, held: HashMap::new(), down: HashMap::new(), open_notes: HashMap::new(), tape: None, seen_overruns:[0;4], pending_imports:Default::default(), import_group:0, importing_group:0, import_tick:0, hearing: None, last_vel: 0.8, last_len: STEP, last_clip: 0, board: vec![], clip_board: vec![], retried: Instant::now(), lost: None, autosaved: Instant::now(), dirty_since: None, quit: false, peaks: HashMap::new(), ctx: None, trying: None, wait_try: None, export: Default::default(), touches: HashMap::new(), last_touch: None, edited_at: HashMap::new(), learned: None, started: Instant::now(), measure: None, mcp_setup: None, prefs, song };
        if let Some(warning) = warning { eprintln!("Headroom preferences: {warning}"); s.tell_bad(tr("Some settings could not be read. Valid settings were kept.")); }
        s.open_line(); s.engine.shared.hand_pattern.store(pat,Relaxed); s.engine.sync(&s.song, Mode::Pattern(pat)); s.engine.send(Cmd::Click(s.prefs.click)); s
    }

    // Sound ------------------------------------------------------------------------------------
    pub fn setup(&self) -> Setup { Setup { to: self.prefs.to.clone(), from: self.prefs.from.clone(), input: !self.prefs.from.is_empty(), frames: self.prefs.frames, rate: 48000, alone: self.prefs.alone, wait: self.lost.is_some_and(|t| t.elapsed().as_secs() < 20) } }
    pub fn open_line(&mut self) {
        if let Some(l) = self.line.take() { self.parked = Some(l.close()); } let Some(core) = self.parked.take() else { return };
        // Another card or no microphone is better than no sound, so a chosen one that is gone doesn't stop the rest.
        let full = self.setup(); let ways = [full.clone(), Setup { to: String::new(), ..full.clone() }, Setup { to: String::new(), from: String::new(), input: false, ..full.clone() }];
        let mut core = Some(core); let mut tried: Vec<&Setup> = vec![]; let mut wrong = None;
        for w in &ways { if tried.contains(&w) { continue; } tried.push(w); match Line::open(core.take().unwrap(), w) { Ok(l) => { self.line = Some(l); self.trouble = None; return; } Err((c, e)) => { core = Some(c); wrong.get_or_insert(e); } } }
        self.parked = core; self.trouble = wrong;
    }
    /// Opens the line again when the card was pulled out or the sound server went away, and goes on doing so until there is sound.
    fn revive(&mut self) {
        let lost = match &self.line { Some(l) => l.status().failed, None => self.trouble.clone() }; let Some(why) = lost else { return };
        let told = self.trouble.is_some(); self.trouble = Some(why); if !told { self.retried = Instant::now(); self.lost = Some(self.retried); self.tell(tr("The sound stopped. Trying to get it back.")); } if self.retried.elapsed().as_secs_f32() < 2.0 { return; }
        self.retried = Instant::now(); self.open_line(); if self.trouble.is_none() { self.lost = None; self.tell(tr("The sound is back.")); }
    }
    pub fn status(&self) -> engine::io::Status { self.line.as_ref().map(|l| l.status()).unwrap_or_default() }
    /// Milliseconds from a key to the sound: one block that fills and one that plays, and what the system adds.
    pub fn delay_ms(&self) -> f32 { let s = self.status(); let f = if s.frames > 0 { s.frames } else { self.prefs.frames }; (f as f32 * 2.0 / 48.0).max(s.delay * 1000.0) }
    pub fn mode(&self) -> Mode { self.engine.mode() }
    pub fn play(&mut self, on: bool) { if on { self.hear_stop(); } if on == self.playing { return; } self.playing = on; self.engine.play(on); if !on { self.stop_recording(); } }
    pub fn seek(&mut self, t: i64) { self.engine.seek(t.max(0) as f64); }
    pub fn now(&self) -> f64 { self.engine.shared.now() }
    pub fn set_mode(&mut self, m: Mode) { if self.mode() != m { self.engine.sync(&self.song, m); if !self.playing { self.engine.seek(0.0); } } }
    pub fn pick_pattern(&mut self, p: Id) { if self.song.pattern(p).is_none() { return; } self.pat = p; self.engine.shared.hand_pattern.store(p,Relaxed); self.picked.clear(); self.brush = What::Pattern(p); if let Mode::Pattern(q) = self.mode() && q != p { self.engine.sync(&self.song, Mode::Pattern(p)); } }
    pub fn pick_channel(&mut self, c: Id) { if self.ch != c { self.ch = c; self.picked.clear(); } if let Some(c) = self.song.channel(c) { self.track = c.track; } }
    pub fn note_on(&mut self, ch: Id, key: u8, vel: f32) { self.engine.note_on(ch, key, vel); self.down.insert(key, vel); }
    pub fn note_off(&mut self, ch: Id, key: u8) { self.engine.note_off(ch, key); self.down.remove(&key); }
    /// Plays a sound file once, to hear it.
    pub fn try_file(&mut self, p: &Path) { let n = self.engine.store.roots.name(p); self.trying = Some(p.into()); match self.engine.store.get(&Ask::Sample(n.clone())) { Some(Got::Sample(s)) => { self.engine.send(Cmd::Try(Some(s), 0.8)); } Some(Got::Failed(e)) => self.tell_bad(format!("{}: {e}", p.file_name().unwrap_or_default().to_string_lossy())), _ => self.wait_try = Some((n, 0.8)) } }
    pub fn try_stop(&mut self) { self.trying = None; self.wait_try = None; self.engine.send(Cmd::Try(None, 0.0)); }

    // Changes ----------------------------------------------------------------------------------
    /// Says that the song was changed. Changes with the same tag become one step back.
    pub fn touch(&mut self, what: &'static str, tag: Option<u64>) { self.touched = Some((what, tag)); }
    pub fn dirty(&self) -> bool { !song::undo::same(&self.song, &self.kept) }
    /// Passes changes on, once a frame.
    pub fn commit(&mut self) { if let Some((w, t)) = self.touched.take() { self.undo.note(&self.song, w, t); let m = self.good_mode(); self.engine.sync(&self.song, m); self.tidy(); if self.dirty_since.is_none() { self.dirty_since = Some(Instant::now()); } } }
    fn good_mode(&self) -> Mode { match self.mode() { Mode::Pattern(p) if self.song.pattern(p).is_none() => Mode::Pattern(self.song.patterns[0].id), m => m } }
    /// Lets go of what no longer exists.
    fn tidy(&mut self) {
        if self.song.pattern(self.pat).is_none() { self.pat = self.song.patterns[0].id; self.picked.clear(); } if self.song.channel(self.ch).is_none() { self.ch = self.song.channels.first().map_or(0, |c| c.id); self.picked.clear(); } if self.song.track(self.track).is_none() { self.track = MASTER; }
        let ok = match self.brush { What::Pattern(p) => self.song.pattern(p).is_some(), What::Audio(c) => self.song.channel(c).is_some(), What::Curve(c) => self.song.curve(c).is_some() }; if !ok { self.brush = What::Pattern(self.pat); }
        let song = &self.song; self.panels.retain(|p| song.device(p.id).is_some()); self.clips.retain(|c| song.clips.iter().any(|x| x.id == *c)); let n = song.pattern(self.pat).map_or(0, |p| p.of(self.ch).len()); self.picked.retain(|i| *i < n); self.rack.keep(|i| song.device(i).is_some_and(|d| d.outside.is_some()));
    }
    fn swap(&mut self, s: Song) { for l in self.rack.all() { let new = s.device(l.id).and_then(|d| d.outside.as_ref()).map(|o| o.state.clone()); let old = self.song.device(l.id).and_then(|d| d.outside.as_ref()).map(|o| o.state.clone()); if let (Some(n), Some(o)) = (new, old) && !Arc::ptr_eq(&n, &o) && *n != *o && !n.is_empty() { l.load(n); } } self.song = s; self.picked.clear(); self.touched = None; let m = self.good_mode(); self.engine.sync(&self.song, m); self.tidy(); if self.dirty_since.is_none() { self.dirty_since = Some(Instant::now()); } }
    pub fn tell(&mut self, s: impl Into<String>) { self.toasts.push(Toast { text: s.into(), bad: false, born: Instant::now(), act: None }); if self.toasts.len() > 4 { self.toasts.remove(0); } }
    pub fn tell_bad(&mut self, s: impl Into<String>) { self.tell(s); self.toasts.last_mut().unwrap().bad = true; }
    pub fn offer(&mut self, s: impl Into<String>, what: &'static str, a: Act) { self.tell(s); self.toasts.last_mut().unwrap().act = Some((what, a)); }
    pub fn show_dock(&mut self, d: Dock) { self.prefs.dock = d; self.prefs.show_dock = true; }

    // Devices ----------------------------------------------------------------------------------
    pub fn open_panel(&mut self, id: Id) {
        if let Some(l) = self.rack.link(id) && l.face { let title = format!("{} – {}", self.song.device(id).map_or("", |d| d.name()), self.owner(id)); l.show(&title, self.prefs.above); return; }
        if let Some(i) = self.panels.iter().position(|p| p.id == id) { let p = self.panels.remove(i); self.panels.push(p); return; }
        let n = self.panels.len() as f32; self.panels.push(Panel { id, pos: egui::pos2(300.0 + n * 36.0, 90.0 + n * 32.0), born: Instant::now(), tab: 0, fresh: true }); if self.panels.len() > 6 { self.panels.remove(0); }
    }
    pub fn toggle_panel(&mut self, id: Id) { if let Some(l) = self.rack.link(id) && l.face && l.open.load(Relaxed) { l.hide(); return; } if let Some(i) = self.panels.iter().position(|p| p.id == id) { self.panels.remove(i); } else { self.open_panel(id); } }
    pub fn owner(&self, id: Id) -> String { self.song.channel(id).map(|c| c.name.clone()).or_else(|| self.song.slot(id).map(|s| s.0.name.clone())).unwrap_or_default() }
    pub fn health(&self, id: Id) -> Health { if let Some(r) = self.rack.link(id).and_then(|l| l.reason()) { return Health::Broken(r); } self.engine.health(id) }
    /// Turns a knob from the interface.
    pub fn turn(&mut self, id: Id, i: usize, v: f32) { if let Some(d) = self.song.device_mut(id) { if let Some(x) = d.v.get_mut(i) { *x = v; d.preset.clear(); } } self.last_touch = Some((id, i as u32)); self.touch("Turn a knob", Some((id as u64) << 20 | i as u64)); }
    pub fn new_channel(&mut self, name: &str, d: Device) -> Id { let c = self.song.add_channel(name, d); self.pick_channel(c); self.touch("Add a sound", None); c }
    pub fn device_of(&self, c: &Cargo) -> Option<(String, Device)> { match c { Cargo::Kind(k, p) => { let mut d = Device::new(k); let mut name = d.name().to_string(); if let Some(p) = p.and_then(|p| presets::all().get(p)) { p.put(&mut d); name = p.name.into(); } Some((name, d)) } Cargo::Plugin(f) => Some((f.name.clone(), Device::outside(Outside { format: f.format.clone(), path: self.store_path(&f.path), uid: f.uid.clone(), name: f.name.clone(), maker: f.maker.clone(), state: Default::default(), instrument: f.instrument }))), Cargo::File(p) => { let n = self.engine.store.roots.name(p); let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default(); let name = files::nice(p); let mut d = Device::new(if ext == "sfz" || ext.starts_with("sf2") { "keys" } else { "sampler" }); d.sound = n; Some((name, d)) } _ => None } }
    fn store_path(&self, p: &str) -> String { self.engine.store.roots.name(Path::new(p)) }
    /// Makes a sound of what was picked in the browser.
    pub fn add(&mut self, c: &Cargo) -> Option<Id> { let (name, d) = self.device_of(c)?; if d.is_instrument() { let id = self.new_channel(&name, d); if self.song.device(id).is_some_and(|d| d.outside.is_some()) { self.wants_face(id); } Some(id) } else { let t = self.track; let id = self.song.add_effect(t, d)?; self.touch("Add an effect", None); self.show_dock(Dock::Mixer); self.wants_face(id); if self.song.device(id).is_some_and(|d| d.outside.is_none()) { self.open_panel(id); } Some(id) } }
    fn wants_face(&mut self, id: Id) { self.edited_at.insert(id | FACE, Instant::now()); }
    pub fn replace(&mut self, id: Id, c: &Cargo) { let Some((name, d)) = self.device_of(c) else { return }; if let Some(ch) = self.song.channel_mut(id) { if !d.is_instrument() { return; } let old = ch.inst.name().to_string(); if ch.name == old || ch.name.starts_with("Sampler") || ch.name.starts_with(&old) { ch.name = name; } ch.inst = d; } else if let Some(s) = self.song.slot_mut(id) { if d.is_instrument() { return; } s.dev = d; } self.touch("Change the sound", None); if self.song.device(id).is_some_and(|d| d.outside.is_some()) { self.panels.retain(|p| p.id != id); self.wants_face(id); } }
    /// A recording as a clip in the playlist.
    pub fn add_clip_file(&mut self,p:&Path,lane:u16,t:i64){
        if self.pending_imports.is_empty(){self.tell(tr("Audio import queued"));}
        self.pending_imports.push_back(PendingImport{path:p.into(),lane:Some(lane),tick:t,group:0});
    }
    pub fn import_dropped(&mut self,files:Vec<PathBuf>){
        if files.is_empty(){return;}if self.pending_imports.is_empty(){self.tell(tr("Audio import queued"));}self.import_group=self.import_group.wrapping_add(1).max(1);
        for path in files{self.pending_imports.push_back(PendingImport{path,lane:None,tick:0,group:self.import_group});}
    }
    fn tick_import(&mut self){
        let Some(front)=self.pending_imports.front()else{return;};
        if crate::library::is_set(&front.path){
            let p=self.pending_imports.pop_front().unwrap().path;
            let ok=self.add(&Cargo::File(p)).is_some();self.finish_import(ok);return;
        }
        let name=self.engine.store.roots.name(&front.path);
        let Some(got)=self.engine.store.get(&Ask::Sample(name.clone()))else{return;};
        let item=self.pending_imports.pop_front().unwrap();
        let s=match got{Got::Sample(s)=>s,Got::Failed(e)=>{self.finish_import(false);self.tell_bad(e);return},_=>{self.finish_import(false);return}};
        if item.lane.is_none() && s.secs()<=2.5{let ok=self.add(&Cargo::File(item.path)).is_some();self.finish_import(ok);return;}
        if self.importing_group!=item.group{self.importing_group=item.group;self.import_tick=0;}
        let lane=item.lane.unwrap_or_else(||self.song.clips.iter().map(|c| c.lane.saturating_add(1)).max().unwrap_or(0));
        let t=if item.lane.is_some(){item.tick}else{self.import_tick};
        let id=self.place_clip_file(&item.path,name,s,lane,t);
        if item.lane.is_none(){self.import_tick=self.song.clips.iter().find(|x|x.id==id).map_or(t,|c|c.end());}
        self.clips=[id].into();self.prefs.show_list=true;self.finish_import(true);
    }
    fn finish_import(&mut self,ok:bool){if self.pending_imports.is_empty(){self.toasts.retain(|t|t.text!=tr("Audio import queued"));if ok{self.tell(tr("Audio imported"));}}}
    fn place_clip_file(&mut self,p:&Path,n:String,s:Arc<Sample>,lane:u16,t:i64)->Id {
        let ch = self.song.channels.iter().find(|c| c.audio.as_ref().is_some_and(|a| a.file == n)).map(|c| c.id); let ch = match ch { Some(c) => c, None => { let tempo = files::tempo_in(p).or(s.tempo); /* untagged vocals keep original timing; opt in to fitting */ let id = self.song.add_audio(&files::nice(p), &n, s.secs(), tempo); let c = self.song.channel_mut(id).unwrap(); if tempo.is_some() { c.audio.as_mut().unwrap().tempo = tempo; } id } };
        let c = self.song.add_clip(What::Audio(ch), lane, t); self.touch("Add a recording", None); c
    }
    pub fn shape(&mut self, s: &Arc<Sample>, n: usize) -> Arc<Vec<(f32, f32)>> { if self.peaks.len() > 600 { self.peaks.clear(); } let k = (Arc::as_ptr(s) as usize, n); self.peaks.entry(k).or_insert_with(|| Arc::new(s.shape(0.0, s.len() as f64, n))).clone() }

    // Automation -------------------------------------------------------------------------------
    pub fn automate(&mut self, a: Aim) { let now = self.place_of(a); let name = self.song.aim_name(a); let bar = self.song.bar(); let len = if self.song.len() > 0 { ((self.song.len() + bar - 1) / bar * bar).min(bar * 64) } else { bar * 4 }; let c = self.song.add_curve(&name, a, now, len); let used: HashSet<u16> = self.song.clips.iter().map(|c| c.lane).collect(); let lane = (0..).find(|l| !used.contains(l)).unwrap_or(0); self.song.add_clip(What::Curve(c), lane, 0); self.brush = What::Curve(c); self.prefs.show_list = true; self.touch("Automate", None); self.tell(tr("A curve for it lies in the playlist")); }
    /// Where a knob stands, from 0 to 1.
    pub fn place_of(&self, a: Aim) -> f32 { use engine::seq::{TEMPO, unfader}; match a { Aim::Tempo => ((self.song.tempo - TEMPO.0) / (TEMPO.1 - TEMPO.0)).clamp(0.0, 1.0), Aim::ChannelVol(c) => self.song.channel(c).map_or(0.8, |c| unfader(c.vol)), Aim::TrackVol(c) => self.song.track(c).map_or(0.8, |c| unfader(c.vol)), Aim::ChannelPan(c) => self.song.channel(c).map_or(0.5, |c| c.pan * 0.5 + 0.5), Aim::TrackPan(c) => self.song.track(c).map_or(0.5, |c| c.pan * 0.5 + 0.5), Aim::Wet(s) => self.song.slot(s).map_or(1.0, |s| s.1.wet), Aim::Knob(d, i) => match self.song.device(d) { Some(x) if x.outside.is_none() => x.info().and_then(|k| k.params.get(i as usize)).map_or(0.0, |p| p.to_knob(x.v[i as usize])), Some(_) => self.rack.link(d).and_then(|l| l.values.get(i as usize).map(|v| v.get())).unwrap_or(0.0), None => 0.0 } } }

    /// Puts what `a` stands for at a place from 0 to 1.
    pub fn put(&mut self, a: Aim, v: f32) {
        use engine::seq::{TEMPO, fader}; let v = v.clamp(0.0, 1.0); let key = |x: u64| Some(x << 8 | 77);
        match a { Aim::Tempo => { self.song.tempo = (TEMPO.0 + v * (TEMPO.1 - TEMPO.0)).round(); self.touch("Tempo", key(0)); } Aim::ChannelVol(c) => { if let Some(c) = self.song.channel_mut(c) { c.vol = fader(v); } self.touch("Volume", key(c as u64)); } Aim::ChannelPan(c) => { if let Some(c) = self.song.channel_mut(c) { c.pan = v * 2.0 - 1.0; } self.touch("Pan", key(c as u64)); } Aim::TrackVol(c) => { if let Some(c) = self.song.track_mut(c) { c.vol = fader(v); } self.touch("Volume", key(c as u64)); } Aim::TrackPan(c) => { if let Some(c) = self.song.track_mut(c) { c.pan = v * 2.0 - 1.0; } self.touch("Pan", key(c as u64)); } Aim::Wet(s) => { if let Some(s) = self.song.slot_mut(s) { s.wet = v; } self.touch("Turn a knob", key(s as u64)); }
            Aim::Knob(d, i) => match self.song.device(d).map(|x| (x.outside.is_some(), x.info().and_then(|k| k.params.get(i as usize)).map(|p| p.from_knob(v)))) { Some((false, Some(v))) => self.turn(d, i as usize, v), Some((true, _)) => { if let Some(x) = self.rack.link(d).and_then(|l| l.values.get(i as usize).map(|x| x.set(v))) { let _ = x; } self.engine.poke(d, i as usize, v); } _ => {} } }
    }
    /// A knob of a keyboard on a cable was turned.
    fn wire(&mut self, n: u8, v: f32) {
        if let Some(a) = self.learned.take() { self.song.wires.retain(|_, x| *x != a); self.song.wires.insert(n, a); self.touch("Link a knob", None); self.tell(tr("Linked. That knob turns it now.")); } if let Some(a) = self.song.wires.get(&n).copied() { self.put(a, v); }
    }
    /// The next knob turned on the keyboard will turn this one. Again to let it be.
    pub fn link(&mut self, a: Aim) { if self.song.wires.values().any(|x| *x == a) { self.song.wires.retain(|_, x| *x != a); self.touch("Link a knob", None); self.learned = None; } else { self.learned = Some(a); self.tell(tr("Now turn a knob on your keyboard.")); } }
    pub fn keyboards(&self) -> Vec<String> { self.midi.as_ref().map_or(vec![], |m| m.names()) }

    // Recording --------------------------------------------------------------------------------
    pub fn record(&mut self) { if self.recording { self.stop_recording(); return; } self.recording = true; let input = !self.prefs.from.is_empty(); if input { self.tape = Some(Tape { l: vec![], r: vec![], from: self.now(), dropped:self.engine.shared.recording_drops.load(Relaxed) }); while self.engine.rec.pop().is_ok() {} self.engine.send(Cmd::Record(true)); } if !self.playing { if self.prefs.count_in { self.count = true; let n = self.song.beats as u32; self.engine.send(Cmd::CountIn(n)); } self.play(true); } }
    fn stop_recording(&mut self) {
        if !self.recording { return; } self.recording = false; self.count = false; let t = self.now(); let keys:Vec<(Id,u8)>=self.open_notes.keys().copied().collect();for (ch,k) in keys{self.end_note(ch,k,t);}
        if let Some(mut tape) = self.tape.take() { self.engine.send(Cmd::Record(false)); std::thread::sleep(Duration::from_millis(30)); while let Ok(x) = self.engine.rec.pop() { tape.l.push(x[0]); tape.r.push(x[1]); }
            let missed=self.engine.shared.recording_drops.load(Relaxed).wrapping_sub(tape.dropped); if missed>0{self.tell_bad(tr("Recording lost {frames} input frames; inspect the take.").replace("{frames}",&missed.to_string()));}
            if tape.l.len() > 2400 { let dir = files::home().join("Recordings"); let _ = std::fs::create_dir_all(&dir); let p = files::free(&dir, "Take", "wav"); match engine::files::write(&p, &tape.l, &tape.r, 48000, engine::files::Kind::Wav24) { Ok(()) => { let lane = { let used: HashSet<u16> = self.song.clips.iter().map(|c| c.lane).collect(); (0..).find(|l| !used.contains(l)).unwrap_or(0) }; let n = self.engine.store.roots.name(&p); let id = self.song.add_audio(&files::nice(&p), &n, tape.l.len() as f32 / 48000.0, Some(self.song.tempo)); let at = if self.mode() == Mode::Song { tape.from as i64 } else { 0 }; self.song.add_clip(What::Audio(id), lane, at); self.touch("Record", None); self.tell(tr("The recording lies in the playlist")); } Err(e) => self.tell_bad(e) } } }
    }
    fn start_note(&mut self,ch:Id,pat:Id,pattern:bool,k:u8,v:f32,t:f64){self.open_notes.insert((ch,k),(pat,pattern,t,v));}
    fn end_note(&mut self,ch:Id,k:u8,t:f64){let Some((pat,pattern,a,v))=self.open_notes.remove(&(ch,k))else{return;};if self.song.pattern(pat).is_none()||self.song.channel(ch).is_none(){return;} let len = self.song.pattern(pat).map_or(self.song.bar(), |p| p.len(self.song.bar())); let mut d = t - a; if d < 0.0 { d += len as f64; } let g = self.prefs.grid_roll.max(STEP / 4); let mut s = a as i64; if self.prefs.quantize { s = (s + g / 2) / g * g; } let s = if pattern { s % len.max(1) } else { s }; let n = Note::new(s, (d as i64).max(STEP / 4), k, v); if let Some(l) = self.song.notes_mut(pat, ch) { l.push(n); } self.song.sort_notes(pat, ch); self.touch("Record notes", None); }

    // Once a frame -----------------------------------------------------------------------------
    /// True when the screen should keep moving.
    pub fn tick(&mut self) -> bool {
        self.engine.tick(); self.tick_import(); for n in self.engine.news() { match n { News::Down(ch,pat,pattern,k,v,t) => if self.recording { self.start_note(ch,pat,pattern,k,v,t) }, News::Up(ch,k,t) => if self.recording { self.end_note(ch,k,t) }, News::Go => self.count = false, News::Key(k, v) => if v > 0.0 { self.down.insert(k, v); } else { self.down.remove(&k); }, News::Turn(n, v) => self.wire(n, v), News::End => { self.playing = false; self.recording = false; } } }
        let over=[self.engine.shared.command_overruns.load(Relaxed),self.engine.shared.event_overruns.load(Relaxed),self.engine.shared.recording_drops.load(Relaxed),self.engine.shared.tape_overruns.load(Relaxed)];
        if over[0]!=self.seen_overruns[0] {self.play(false);self.stop_recording();self.open_notes.clear();self.held.clear();self.down.clear();self.tell_bad(tr("Audio command queue overloaded; playback stopped safely. Try a larger buffer."));}
        if over[1]!=self.seen_overruns[1] {self.play(false);self.stop_recording();self.open_notes.clear();self.tell_bad(tr("MIDI recording lost events; recording stopped. Inspect the take."));}
        if over[2]!=self.seen_overruns[2] {self.stop_recording();}
        if over[3]!=self.seen_overruns[3] && !self.toasts.iter().any(|t|t.text==tr("Too many overlapping audio clips on one channel; split them into separate channels.")){self.tell_bad(tr("Too many overlapping audio clips on one channel; split them into separate channels."));}
        self.seen_overruns=over;
        if let Some(t) = &mut self.tape { while let Ok(x) = self.engine.rec.pop() { t.l.push(x[0]); t.r.push(x[1]); } }
        if let Some((n, v)) = self.wait_try.clone() { match self.engine.store.get(&Ask::Sample(n)) { Some(Got::Sample(s)) => { self.engine.send(Cmd::Try(Some(s), v)); self.wait_try = None; } Some(Got::Failed(e)) => { self.wait_try = None; self.tell_bad(e); } _ => {} } } else if self.trying.is_some() && !self.engine.shared.trying.load(Relaxed) { self.trying = None; }
        for l in self.rack.all() { l.turned(); let t = l.touches.load(Relaxed); if self.touches.insert(l.id, t).is_some_and(|o| o != t) { self.last_touch = Some((l.id, l.touched.load(Relaxed))); } if l.edited() { self.edited_at.insert(l.id, Instant::now()); } }
        // A plugin that was just added shows itself as soon as it is there.
        let faces: Vec<Id> = self.edited_at.keys().filter(|k| *k & FACE != 0).map(|k| k & !FACE).collect(); for id in faces { if self.rack.link(id).is_some() && matches!(self.engine.health(id), Health::Good) { self.edited_at.remove(&(id | FACE)); self.open_panel(id); } else if self.song.device(id).is_none_or(|d| d.outside.is_none()) || matches!(self.health(id), Health::Broken(_)) { self.edited_at.remove(&(id | FACE)); if let Health::Broken(e) = self.health(id) { self.tell_bad(format!("{}: {}", self.song.device(id).map_or("", |d| d.name()), i18n::find(&e))); } } }
        // What was turned inside a plugin goes into the song once the hand rests.
        let rested: Vec<Id> = self.edited_at.iter().filter(|(k, t)| *k & FACE == 0 && t.elapsed().as_millis() > 1200).map(|k| *k.0).collect(); for id in rested { self.edited_at.remove(&id); self.keep_state(id); }
        while let Ok(m) = self.mail.1.try_recv() { self.letter(m); }
        if let Some(r) = &self.scan_rx { while let Ok(x) = r.try_recv() { self.scanning = Some(x); } }
        self.engine.shared.hand.store(self.ch, Relaxed);self.engine.shared.hand_pattern.store(self.pat,Relaxed);
        self.hearing(); self.measuring(); if self.dirty_since.is_some() && self.autosaved.elapsed().as_secs() > 45 { self.autosave(); }
        self.revive();
        self.playing || self.recording || self.measure.is_some() || self.trying.is_some() || self.hearing.is_some() || !self.down.is_empty() || self.scanning.is_some() || !self.jobs.is_empty() || !self.pending_imports.is_empty()
    }
    /// Asks a plugin for its state and writes it into the song.
    pub fn keep_state(&mut self, id: Id) { let Some(l) = self.rack.link(id) else { return }; let Some(b) = l.save() else { return }; if let Some(o) = self.song.device_mut(id).and_then(|d| d.outside.as_mut()) && *o.state != b { o.state = Arc::new(b); self.undo.amend(&self.song); let m = self.mode(); self.engine.sync(&self.song, m); if self.dirty_since.is_none() { self.dirty_since = Some(Instant::now()); } } }
    pub fn keep_states(&mut self) { let ids: Vec<Id> = self.rack.all().iter().filter(|l| l.reason().is_none()).map(|l| l.id).collect(); for i in ids { self.keep_state(i); } self.edited_at.retain(|k, _| k & FACE != 0); }
    fn autosave(&mut self) { self.autosaved = Instant::now(); self.dirty_since = None; let p = files::autosave_file(); let _ = std::fs::create_dir_all(p.parent().unwrap()); let s = self.song.clone(); let from = self.path.clone(); std::thread::spawn(move || { let _ = files::put(&p, serde_json::to_string(&files::Kept { from, song: s }).unwrap_or_default().as_bytes()); }); }
    pub fn plugin_late(&self)->u32{self.rack.all().iter().fold(0u32,|n,l|n.wrapping_add(l.late()))}
    fn measuring(&mut self) {
        if self.measure.is_none(){return;}let plugin_late=self.plugin_late();let Some(m)=&mut self.measure else{return;};
        let s=&self.engine.shared;let late_now=s.late.load(Relaxed).wrapping_add(plugin_late);
        if m.since.elapsed().as_millis() < 400 { return; }
        if m.start.is_none() {
            // Allow the new device time to negotiate. Keep lifetime late
            // count intact; compare only callbacks in this actual trial.
            m.start=Some((s.blocks.load(Relaxed),late_now));
            s.peak_load.set(0.0);
            m.since = Instant::now();
            // start remains Some, so next calls must not reset anything.
            return;
        }
        if m.since.elapsed().as_millis() < 2500 { return; }
        let (blocks, late) = m.start.unwrap();
        let st = self.line.as_ref().map(|l| l.status()).unwrap_or_default();
        let probe = engine::io::DelayProbe {
            requested: SIZES[m.at], actual: st.frames,
            callbacks: s.blocks.load(Relaxed).wrapping_sub(blocks),
            late:late_now.wrapping_sub(late),
            peak: s.peak_load.get(), running: st.running,
        };
        m.found.push(probe);
        m.at += 1;
        let n = m.at;
        // Don't stop at two silent/no-callback/overloaded tests or host
        // quantum mismatches. Prefer two genuinely clean negotiated sizes.
        let ready = m.found.len() >= 2 && m.found[m.found.len()-2..].iter().all(|p|
            p.clean() && p.requested == p.actual);
        if n < SIZES.len() && !ready {
            self.prefs.frames = SIZES[n]; self.open_line();
            let m = self.measure.as_mut().unwrap(); m.since = Instant::now(); m.start = None;
            return;
        }
        let m = self.measure.take().unwrap();
        let best = engine::io::shortest_clean(&m.found);
        self.prefs.frames = best.map_or(m.was, |p| p.requested);
        self.prefs.good_frames = best.map(|p| p.requested);
        self.open_line(); let ms = self.delay_ms();
        match best {
            Some(p) => self.tell(tr("Runs clean at {f} frames, about {ms} ms from key to sound.").replace("{f}", &p.actual.to_string()).replace("{ms}", &format!("{:.1}", ms.max(p.actual as f32*2.0/48.0)))),
            None => self.tell_bad(tr("No size ran without gaps. Close other programs and measure again.")),
        }
        let _ = self.mail.0.send(Mail::Measured(m.found.iter().map(|p|(p.requested,p.late,p.peak)).collect()));
    }
    pub fn start_measure(&mut self) {
        if self.line.is_none() { self.open_line(); }
        self.measure = Some(Measure { at: 0, since: Instant::now(), found: vec![], start: None, was: self.prefs.frames });
        self.prefs.frames = SIZES[0]; self.open_line();
    }

    pub fn load(&mut self, p: &Path) { match std::fs::read_to_string(p).map_err(|e| e.to_string()).and_then(|raw| Song::read(&raw).map(|s|(s,raw))) { Ok((s,raw)) => { self.put_song(s, Some(p.into())); self.saved_disk=Some(raw); self.remember(p); } Err(e) if e == "newer" => self.tell_bad(tr("This song was made with a newer version of the app.")), Err(e) => self.tell_bad(format!("{} {e}", tr("This file can't be opened."))) } }
    pub fn put_song(&mut self, s: Song, path: Option<PathBuf>) { self.hear_stop(); self.play(false); self.try_stop(); self.peaks.clear(); self.engine.send(Cmd::Panic); self.panels.clear(); self.picked.clear(); self.clips.clear(); self.rack.keep(|_| false); self.engine.store.set_song_root(path.as_ref().and_then(|p| p.parent().map(Into::into))); self.song = s; self.path = path; self.saved_disk=None; self.kept = self.song.clone(); self.undo = Undo::new(&self.song); self.touched = None; self.dirty_since = None; self.pat = self.song.patterns[0].id; self.engine.shared.hand_pattern.store(self.pat,Relaxed); self.pending_imports.clear();self.ch = self.song.channels.first().map_or(0, |c| c.id); self.track = MASTER; self.brush = What::Pattern(self.pat); let m = if self.song.clips.is_empty() { Mode::Pattern(self.pat) } else { Mode::Song }; self.engine.sync(&Song::new(), Mode::Song); self.engine.tick(); self.engine.sync(&self.song, m); self.engine.seek(0.0); }
    fn remember(&mut self, p: &Path) { self.prefs.recent.retain(|r| r != p); self.prefs.recent.insert(0, p.into()); self.prefs.recent.truncate(12); self.prefs.last_dir = p.parent().map(Into::into); }
    pub fn save_to(&mut self, p: &Path) {
        self.keep_states();
        self.commit();
        let mut writing = self.song.clone();
        writing.name = files::nice(p);
        let mut roots = self.engine.store.roots.clone();
        roots.song = p.parent().map(Into::into);
        let prepared = (|| -> Result<_, String> {
            let mut rebase = engine::files::MediaRebase::new(&self.engine.store.roots, &roots)?;
            if !rebase.changed() { return Ok(None); }
            rebase.apply(&mut writing)?;
            Ok(Some(self.undo.mapped(|s| rebase.apply(s))?))
        })();
        let history = match prepared { Ok(h) => h, Err(e) => { self.tell_bad(format!("{} {e}", tr("Couldn't save."))); return; } };
        let same=self.path.as_ref().is_some_and(|old|old==p || old.canonicalize().ok().zip(p.canonicalize().ok()).is_some_and(|(a,b)|a==b));
        let expected=if same{self.saved_disk.as_deref()}else{None};
        let serialized=writing.write();
        match engine::files::write_project(p,&serialized,expected) {
            Ok(()) => {
                self.song = writing;
                if let Some(history) = history { self.undo = history; }
                self.undo.amend(&self.song);
                self.kept = self.song.clone();
                self.path = Some(p.into()); self.saved_disk=Some(serialized);
                if self.engine.store.set_song_root(roots.song) {
                    self.try_stop();
                    self.peaks.clear();
                    let mode = self.good_mode();
                    self.engine.sync(&self.song, mode);
                }
                self.dirty_since = None;
                let _ = std::fs::remove_file(files::autosave_file());
                self.remember(p);
                self.tell(tr("Saved"));
                if let Some(Asked::Lose(a)) = self.asked.take() { self.act_now(a); }
            }
            Err(e) => self.tell_bad(format!("{} {e}", tr("Couldn't save.")))
        }
    }
    fn letter(&mut self, m: Mail) { match m { Mail::Open(p) => self.act(Act::OpenAt(p)), Mail::SaveTo(p) => { let p = if p.extension().is_some_and(|e| e == crate::EXT) { p } else { let mut s = p.into_os_string(); s.push("."); s.push(crate::EXT); s.into() }; self.save_to(&p); } Mail::Exported(r) => { self.jobs.retain(|j| j.what != "Exporting"); match r { Ok(p) => { let n = p.file_name().unwrap_or_default().to_string_lossy().to_string(); self.offer(format!("{} {n}", tr("Exported")), "Show", Act::Reveal(p)); } Err(e) if e == "stopped" => {} Err(e) => self.tell_bad(e) } } Mail::Stems(r) => self.letter(Mail::Exported(r)), Mail::Folder(p) => { if !self.prefs.folders.contains(&p) { self.prefs.folders.push(p); } self.lib = Library::new(&library_dir(), &self.prefs.folders); } Mail::PluginFolder(p) => { if !self.prefs.plugin_folders.contains(&p) { self.prefs.plugin_folders.push(p); } self.act(Act::Scan(false)); } Mail::Scanned(k) => { let new = self.known != k; self.known = k; self.scanning = None; self.scan_rx = None; let _ = files::put(&desk::config().join("plugins.json"), &serde_json::to_vec(&self.known).unwrap_or_default()); let n: usize = self.known.values().map(|s| s.found.len()).sum(); if new || self.prefs.shelf == Shelf::Plugins { self.tell(tr("{n} plugins found").replace("{n}", &n.to_string())) }; } Mail::ExportTo(p,e) => files::start_export(self,p,e), Mail::Replace(id, p) => self.replace(id, &Cargo::File(p)), Mail::Measured(_) => {}, Mail::McpRoot(p) => { if matches!(self.asked, Some(Asked::Mcp)) && let Some(setup) = &mut self.mcp_setup { setup.pick_root(p); } }, Mail::McpBinary(p) => { if matches!(self.asked, Some(Asked::Mcp)) && let Some(setup) = &mut self.mcp_setup { setup.pick_binary(p); } } } }
    /// Shows the system's file window without stopping the app.
    pub fn choose(&mut self, a: desk::Ask, f: impl FnOnce(PathBuf) -> Mail + Send + 'static) { let tx = self.mail.0.clone(); let ctx = self.ctx.clone(); std::thread::spawn(move || { if let Some(p) = desk::choose(&a) { let _ = tx.send(f(p)); if let Some(c) = ctx { c.request_repaint(); } } }); }
    pub fn plugins(&self) -> Vec<&rack::Found> { let mut v: Vec<&rack::Found> = self.known.values().flat_map(|s| s.found.iter()).collect(); v.sort_by_key(|f| f.name.to_lowercase()); v }

    pub fn act(&mut self, a: Act) { let loses = matches!(a, Act::New | Act::Open | Act::OpenAt(_) | Act::Quit | Act::Example(_)); if loses && self.dirty() && !self.song.is_empty() { self.asked = Some(Asked::Lose(a)); return; } self.act_now(a); }
    pub fn act_now(&mut self, a: Act) { match a {
        Act::New => { self.put_song(files::fresh(), None); }
        Act::Open => { let dir = self.prefs.last_dir.clone().or_else(|| Some(files::home())); self.choose(desk::Ask { title: tr("Open a song").into(), save: false, folder: false, kinds: vec![(tr("Songs").into(), vec![crate::EXT])], name: String::new(), dir }, Mail::Open); }
        Act::OpenAt(p) => self.load(&p),
        Act::Save => if let Some(p) = self.path.clone() { self.save_to(&p); } else { self.act_now(Act::SaveAs); },
        Act::SaveAs => { let name = self.path.as_ref().map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string()).unwrap_or_else(|| format!("{}.{}", if self.song.name.is_empty() { tr("New song") } else { &self.song.name }, crate::EXT)); let dir = self.path.as_ref().and_then(|p| p.parent().map(Into::into)).or_else(|| { let h = files::home(); let _ = std::fs::create_dir_all(&h); Some(h) }); self.choose(desk::Ask { title: tr("Save the song").into(), save: true, folder: false, kinds: vec![(tr("Songs").into(), vec![crate::EXT])], name, dir }, Mail::SaveTo); }
        Act::Export => {if self.jobs.iter().any(|j|j.what=="Exporting"){self.tell_bad(tr("An export is already running."));}else{self.asked=Some(Asked::Export);}}
        Act::Undo => if let Some((s, _)) = self.undo.undo() { self.swap(s); }, Act::Redo => if let Some((s, _)) = self.undo.redo() { self.swap(s); },
        Act::Play => { let on = !self.playing; self.play(on); } Act::Stop => { self.play(false); self.engine.send(Cmd::Panic); self.engine.seek(0.0); }
        Act::Record => self.record(), Act::Loop(on) => { if on && self.song.round.is_none() { let b = self.song.bar(); self.song.round = Some((0, b * 4)); } else if !on { self.song.round = None; } self.touch("Loop", None); }
        Act::Mode(m) => self.set_mode(m), Act::Quit => self.quit = true, Act::Click => { self.prefs.click = !self.prefs.click; self.engine.send(Cmd::Click(self.prefs.click)); }
        Act::Show(s) => match s { Shown::List => { self.prefs.show_list = !self.prefs.show_list || !self.prefs.show_dock; } Shown::Rack => self.flip(Dock::Rack), Shown::Roll => self.flip(Dock::Roll), Shown::Mixer => self.flip(Dock::Mixer) },
        Act::Reveal(p) => desk::reveal(&p), Act::Settings => self.asked = Some(Asked::Settings), Act::ConnectAi => self.asked = Some(Asked::Mcp), Act::Help => self.asked = Some(Asked::Keys), Act::Recover(p) => { if let Some(k) = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<files::Kept>(&b).ok()) { let mut s = k.song; s.mend(); let from = k.from; self.put_song(s, None); self.path = from; self.kept = Song::new(); self.dirty_since = Some(Instant::now()); } }
        Act::NewPattern => { let p = self.song.new_pattern(); self.pick_pattern(p); self.touch("New pattern", None); } Act::CopyPattern => if let Some(p) = self.song.copy_pattern(self.pat) { self.pick_pattern(p); self.touch("Copy the pattern", None); },
        Act::Example(i) => { let s = files::example(i); self.put_song(s, None); } Act::Panic => self.engine.send(Cmd::Panic), Act::Learn => self.prefs.learn = !self.prefs.learn, Act::Browse => self.prefs.browser = !self.prefs.browser,
        Act::AddTrack => { let t = self.song.add_track("Bus"); self.track = t; self.touch("Add a mixer track", None); }
        Act::Scan(all) => { if self.scanning.is_some() { return; } let exe = std::env::current_exe().unwrap_or_default(); let mut dirs = scan::places(); dirs.extend(self.prefs.plugin_folders.clone()); dirs.push(library_dir().join("Plugins")); let mut known = self.known.clone(); let tx = self.mail.0.clone(); let (t, r) = mpsc::channel(); self.scan_rx = Some(r); self.scanning = Some((0, 0, String::new())); let ctx = self.ctx.clone(); std::thread::spawn(move || { scan::scan(&exe, &dirs, &mut known, all, |i, n, p| { let _ = t.send((i, n, files::nice(p))); if let Some(c) = &ctx { c.request_repaint(); } }); let _ = tx.send(Mail::Scanned(known)); if let Some(c) = &ctx { c.request_repaint(); } }); }
        Act::Close(id) => { self.panels.retain(|p| p.id != id); } Act::CollectStates => self.keep_states(),
    } }
    fn flip(&mut self, d: Dock) { if self.prefs.show_dock && self.prefs.dock == d { if self.prefs.show_list { self.prefs.show_dock = false; } } else { self.show_dock(d); } }
    pub fn flush_prefs(&mut self, force: bool) {
        let failed = self.preferences.failed();
        if let Some(result) = self.preferences.flush(&self.prefs, force) {
            match result {
                Ok(()) if failed => self.tell(tr("Settings saved.")),
                Err(e) if !failed || force => { eprintln!("Headroom settings: {e}"); self.tell_bad(tr("Settings could not be saved. Retrying; check the settings folder.")); }
                _ => {}
            }
        }
    }
    pub fn leave(&mut self) { self.flush_prefs(true); self.play(false); if let Some(l) = self.line.take() { l.close(); } if !self.dirty() || self.quit { let _ = std::fs::remove_file(files::autosave_file()); } }
}
/// Marks a plugin whose window should open once it is there.
const FACE: Id = 1 << 31;
