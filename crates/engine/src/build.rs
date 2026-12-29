//! The other side of the engine: it watches the song and tells the sound thread what changed.
use crate::{core::*, files::{Ask, Got, Roots, Store}, seq::{self, Mode}};
use dsp::{Device as Sound, Ev, Material, Sample, View};
use rtrb::{Consumer, Producer};
use song::*;
use std::{collections::HashMap, sync::{Arc, mpsc}};

/// A plugin that was opened. It may arrive late.
pub struct Opened { pub dev: Box<dyn Sound>, pub knobs: usize }
/// Opens plugins from outside. Called on any thread.
pub trait Host: Send + Sync { fn open(&self, id: Id, o: &Outside, sr: f32) -> Result<Opened, String>; }
pub struct Nobody; impl Host for Nobody { fn open(&self, _: Id, _: &Outside, _: f32) -> Result<Opened, String> { Err("no plugins here".into()) } }
struct Silence; impl Sound for Silence { fn set(&mut self, _: usize, _: f32) {} fn run(&mut self, _: &dsp::Ctx, _: &mut [f32], _: &mut [f32]) {} fn reset(&mut self) {} fn busy(&self) -> bool { false } }

#[derive(Clone, PartialEq, Debug)] pub enum Health { Good, Opening, Broken(String) }
struct Handle { kind: String, knobs: Arc<Knobs>, view: Option<Arc<View>>, latency: usize, sound: String, cut: [f32; 3], health: Health, latency_now: Option<Arc<dyn Fn() -> usize + Send + Sync>> }
struct Strip { knobs: Arc<Knobs>, meter: Arc<Meter> }

pub struct Engine {
    tx: Producer<Cmd>, trash: Consumer<Trash>, news: Consumer<News>, pub rec: Consumer<[f32; 2]>, /// Taken by whoever listens to keyboards.
    pub midi: Option<Producer<(u8, u8, u8)>>, pub shared: Arc<Shared>, pub sr: f32, pub store: Store, host: Arc<dyn Host>,
    last: Song, mode: Mode, handles: HashMap<Id, Handle>, strips: HashMap<Id, Strip>, wets: HashMap<Id, Arc<Knobs>>, waves: HashMap<Id, Ask>, cache: seq::Cache, bent: Vec<Arc<Knobs>>, fresh: bool, late: (mpsc::Sender<(Id, String, Result<Opened, String>)>, mpsc::Receiver<(Id, String, Result<Opened, String>)>), ready: HashMap<Id, Opened>, pub wait: bool, plans: u64, seen: std::collections::HashSet<Id>,
}
fn ident(d: &Device) -> String { match &d.outside { Some(o) => format!("{}|{}|{}", o.format, o.path, o.uid), None => d.kind.clone() } }

impl Engine {
    /// `wait` makes everything ready before it goes on, for rendering.
    pub fn new(sr: f32, threads: usize, roots: Roots, host: Arc<dyn Host>, wait: bool, ready: impl Fn() + Send + Clone + 'static) -> (Engine, Core) {
        Self::new_guarded(sr, threads, roots, host, wait, ready, None)
    }
    pub fn new_guarded(sr: f32, threads: usize, roots: Roots, host: Arc<dyn Host>, wait: bool, ready: impl Fn() + Send + Clone + 'static, guard: Option<crate::files::MediaGuard>) -> (Engine, Core) {
        let (core, ends) = Core::new(sr, threads, ready);
        let e = Engine { tx: ends.tx, trash: ends.trash, news: ends.news, rec: ends.rec, midi: Some(ends.midi), shared: core.shared.clone(), sr, store: Store::new_guarded(roots, guard), host, last: Song::new(), mode: Mode::Song, handles: HashMap::new(), strips: HashMap::new(), wets: HashMap::new(), waves: HashMap::new(), cache: Default::default(), bent: vec![], fresh: true, late: mpsc::channel(), ready: HashMap::new(), wait, plans: 0, seen: Default::default() };
        (e, core)
    }
    pub fn send(&mut self, c: Cmd) { let _ = self.tx.push(c); }
    pub fn play(&mut self, on: bool) { self.send(Cmd::Play(on)); }
    pub fn seek(&mut self, t: f64) { self.send(Cmd::Seek(t)); }
    pub fn note_on(&mut self, ch: Id, key: u8, vel: f32) { self.send(Cmd::Live(ch, Ev::On { id: 0, key, vel, pan: 0.0, fine: 0.0 })); }
    pub fn note_off(&mut self, ch: Id, key: u8) { self.send(Cmd::Live(ch, Ev::Off { id: key as u32 })); }
    pub fn view(&self, id: Id) -> Option<&Arc<View>> { self.handles.get(&id)?.view.as_ref() }
    pub fn meter(&self, id: Id) -> Option<&Arc<Meter>> { self.strips.get(&id).map(|s| &s.meter) }
    pub fn health(&self, id: Id) -> Health { self.handles.get(&id).map_or(Health::Good, |h| h.health.clone()) }
    /// Where a knob stands right now, with any curve on it.
    pub fn live(&self, id: Id, i: usize) -> Option<f32> { let k = &self.handles.get(&id)?.knobs; let a = k.auto.get(i)?.get(); (!a.is_nan()).then_some(a) }
    pub fn live_strip(&self, id: Id, i: usize) -> Option<f32> { let a = self.strips.get(&id)?.knobs.auto.get(i)?.get(); (!a.is_nan()).then_some(a) }
    /// Turns a knob of a plugin directly. Its value lives in the plugin, not in the song.
    pub fn poke(&mut self, id: Id, i: usize, v: f32) { if let Some(b) = self.handles.get(&id).and_then(|h| h.knobs.base.get(i)) { b.set(v); } }
    /// Opens this device anew at the next change.
    pub fn forget(&mut self, id: Id) { self.handles.remove(&id); self.ready.remove(&id); self.fresh = true; }
    pub fn mode(&self) -> Mode { self.mode }
    pub fn plans(&self) -> u64 { self.plans }
    pub fn news(&mut self) -> Vec<News> { let mut v = vec![]; while let Ok(n) = self.news.pop() { v.push(n); } v }
    pub fn sample(&mut self, name: &str) -> Option<Arc<Sample>> { match self.store.get(&Ask::Sample(name.into())) { Some(Got::Sample(s)) => Some(s), _ => None } }

    /// Call often: drops what the sound thread gave back, and hands over what has arrived.
    /// True when something changed that may be seen.
    pub fn tick(&mut self) -> bool {
        while self.trash.pop().is_ok() {} let mut any = false;
        for (a, g) in self.store.news() { any = true; self.arrived(&a, &g); }
        while let Ok((id, what, r)) = self.late.1.try_recv() { any = true; if self.handles.get(&id).is_none_or(|h| h.kind != what) { continue; } match r { Ok(o) => { let h = self.handles.get_mut(&id).unwrap(); h.knobs = Arc::new(Knobs::new(std::iter::repeat_n(f32::NAN, o.knobs))); h.latency = o.dev.latency(); h.view = o.dev.view(); h.health = Health::Good; self.ready.insert(id, o); self.fresh = true; } Err(e) => self.handles.get_mut(&id).unwrap().health = Health::Broken(e) } }
        if self.fresh { let s = self.last.clone(); self.sync(&s, self.mode); }
        if any { self.cache.tidy(); } any
    }
    fn arrived(&mut self, a: &Ask, g: &Got) {
        let ids: Vec<Id> = self.waves.iter().filter(|w| w.1 == a).map(|w| *w.0).collect(); for id in ids { if let Got::Sample(s) = g { self.send(Cmd::Wave(id, Some(s.clone()))); } }
        let song = self.last.clone(); for c in &song.channels { if c.audio.is_none() && want(&c.inst).as_ref() == Some(a) { if let Some(h) = self.handles.get_mut(&c.id) { h.health = if let Got::Failed(e) = g { Health::Broken(e.clone()) } else { Health::Good }; } if let Some(m) = material(&c.inst, g) { self.send(Cmd::Load(c.id, m)); } } }
    }
    /// Asks for a device's sound and puts it in when it is there.
    fn feed(&mut self, id: Id, d: &Device) -> Material { let Some(a) = want(d) else { return Material::None }; let g = if self.wait { Some(self.store.now(&a)) } else { self.store.get(&a) }; match g { Some(g) => { if let Got::Failed(e) = &g { if let Some(h) = self.handles.get_mut(&id) { h.health = Health::Broken(e.clone()); } } material(d, &g).unwrap_or_default() } None => { if let Some(h) = self.handles.get_mut(&id) { h.health = Health::Opening; } Material::None } } }

    /// Brings the sound in line with the song.
    pub fn sync(&mut self, s: &Song, mode: Mode) {
        let first = std::mem::take(&mut self.fresh); let old = std::mem::replace(&mut self.last, s.clone()); let mut plan = first || mode != self.mode; self.mode = mode;
        plan |= s.tempo != old.tempo || s.beats != old.beats || s.unit != old.unit || s.swing != old.swing || s.round != old.round || !Arc::ptr_eq(&s.clips, &old.clips) || s.channels.len() != old.channels.len() || s.tracks.len() != old.tracks.len();
        fn moved<T>(a: &[Arc<T>], b: &[Arc<T>]) -> bool { a.len() != b.len() || a.iter().zip(b).any(|(a, b)| !Arc::ptr_eq(a, b)) } plan |= moved(&s.patterns, &old.patterns) || moved(&s.curves, &old.curves) || moved(&s.lanes, &old.lanes);
        // Things that are only turned need no new plan.
        for (i, c) in s.channels.iter().enumerate() {
            let was = old.channels.get(i); if !first && was.is_some_and(|o| Arc::ptr_eq(o, c)) { continue; }
            let st = self.strips.entry(c.id).or_insert_with(|| { plan = true; Strip { knobs: Arc::new(Knobs::new([c.vol, c.pan])), meter: Default::default() } }); st.knobs.base[0].set(c.vol); st.knobs.base[1].set(c.pan);
            plan |= was.is_none_or(|o| o.id != c.id || o.mute != c.mute || o.solo != c.solo || o.track != c.track || o.tune != c.tune || o.key != c.key || o.swing != c.swing || o.arp != c.arp || o.chord != c.chord || o.human != c.human || o.audio != c.audio || ident(&o.inst) != ident(&c.inst));
            if c.audio.is_none() { self.turn(c.id, &c.inst); }
        }
        for (i, t) in s.tracks.iter().enumerate() {
            let was = old.tracks.get(i); if !first && was.is_some_and(|o| Arc::ptr_eq(o, t)) { continue; }
            let st = self.strips.entry(t.id).or_insert_with(|| { plan = true; Strip { knobs: Arc::new(Knobs::new([t.vol, t.pan])), meter: Default::default() } }); st.knobs.base[0].set(t.vol); st.knobs.base[1].set(t.pan);
            plan |= was.is_none_or(|o| o.id != t.id || o.mute != t.mute || o.solo != t.solo || o.width != t.width || o.out != t.out || o.sends != t.sends || o.slots.len() != t.slots.len() || o.slots.iter().zip(&t.slots).any(|(a, b)| a.id != b.id || a.on != b.on || a.side != b.side || ident(&a.dev) != ident(&b.dev)));
            for q in &t.slots { self.wets.entry(q.id).or_insert_with(|| Arc::new(Knobs::new([1.0]))).base[0].set(q.wet); self.turn(q.id, &q.dev); }
        }
        if plan { self.plan(s, mode); }
    }
    /// Passes knobs on, and a new sound if there is one.
    fn turn(&mut self, id: Id, d: &Device) {
        let Some(h) = self.handles.get_mut(&id) else { return }; if h.kind != ident(d) { return; }
        if d.outside.is_none() { for (i, v) in d.v.iter().enumerate() { if let Some(b) = h.knobs.base.get(i) && b.get() != *v { dsp::warm(&d.kind, i, *v); b.set(*v); } } }
        let cut = cutting(d); if h.sound != d.sound || h.cut != cut { h.sound = d.sound.clone(); h.cut = cut; h.health = Health::Good; let m = self.feed(id, d); if !matches!(m, Material::None) || d.sound.is_empty() { self.send(Cmd::Load(id, m)); } }
    }
    fn unit(&mut self, id: Id, d: &Device) -> Option<Unit> {
        let kind = ident(d);
        if self.handles.get(&id).is_some_and(|h| h.kind == kind) { let o = self.ready.remove(&id)?; let k = self.handles[&id].knobs.clone(); return Some(Unit::new(id, o.dev, k, true)); }
        self.ready.remove(&id); let mut health = Health::Good; let mut known = true;
        let (mut dev, knobs): (Box<dyn Sound>, Knobs) = if let Some(o) = &d.outside {
            if self.wait { match self.host.open(id, o, self.sr) { Ok(x) => { let n = x.knobs; (x.dev, Knobs::new(std::iter::repeat_n(f32::NAN, n))) } Err(e) => { health = Health::Broken(e); (Box::new(Silence), Knobs::new([])) } } }
            else { health = Health::Opening; let (host, o, sr, tx, k) = (self.host.clone(), (**o).clone(), self.sr, self.late.0.clone(), kind.clone()); std::thread::spawn(move || { let _ = tx.send((id, k, host.open(id, &o, sr))); }); (Box::new(Silence), Knobs::new([])) }
        } else { match dsp::make(&d.kind, self.sr, &d.v) { Some(x) => (x, Knobs::new(d.v.iter().copied())), None => { health = Health::Broken("unknown device".into()); known = false; (Box::new(Silence), Knobs::new([])) } } };
        let knobs = Arc::new(knobs); self.handles.insert(id, Handle { kind, knobs: knobs.clone(), view: dev.view(), latency: dev.latency(), sound: d.sound.clone(), cut: cutting(d), health, latency_now: None });
        let m = self.feed(id, d); if !matches!(m, Material::None) { let _ = dev.load(m); } Some(Unit::new(id, dev, knobs, known))
    }
    /// A plugin's delay changed while it runs.
    pub fn relate(&mut self, id: Id, f: Arc<dyn Fn() -> usize + Send + Sync>) { if let Some(h) = self.handles.get_mut(&id) { h.latency_now = Some(f); } }
    /// Opens a plugin anew, after it fell over.
    pub fn reopen(&mut self, id: Id) { self.handles.remove(&id); self.fresh = true; }

    fn plan(&mut self, s: &Song, mode: Mode) {
        self.plans += 1; let sq = seq::build(s, mode, &mut self.cache); let mut sq = sq; let any_solo = s.channels.iter().any(|c| c.solo);
        // Order of the tracks: whatever feeds another comes before it.
        let n = s.tracks.len(); let at: HashMap<Id, usize> = s.tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect(); let mut into: Vec<Vec<usize>> = vec![vec![]; n]; for (i, t) in s.tracks.iter().enumerate() { for o in t.out.iter().chain(t.sends.iter().map(|s| &s.0)) { if let Some(&o) = at.get(o) { into[o].push(i); } } for q in &t.slots { if let Some(&k) = q.side.as_ref().and_then(|x| at.get(x)) && k != i { into[i].push(k); } } }
        let mut level = vec![0usize; n]; for _ in 0..n { let mut same = true; for i in 0..n { let l = into[i].iter().map(|j| level[*j] + 1).max().unwrap_or(0).min(n); if l > level[i] { level[i] = l; same = false; } } if same { break; } }
        if let Some(&m) = at.get(&MASTER) { level[m] = level.iter().copied().max().unwrap_or(0) + 1; } let mut order: Vec<usize> = (0..n).collect(); order.sort_by_key(|i| level[*i]); let mut place = vec![0; n]; for (p, i) in order.iter().enumerate() { place[*i] = p; }
        // Solo keeps what leads to a track and what it leads to.
        let mut keep = vec![true; n]; if s.tracks.iter().any(|t| t.solo) { keep = vec![false; n]; for i in 0..n { if s.tracks[i].solo { let mut up = vec![i]; while let Some(k) = up.pop() { if std::mem::replace(&mut keep[k], true) && k != i { continue; } up.extend(into[k].iter().copied().filter(|j| !keep[*j])); } } } let mut down: Vec<usize> = (0..n).filter(|i| s.tracks[*i].solo).collect(); while let Some(k) = down.pop() { keep[k] = true; for o in s.tracks[k].out.iter().chain(s.tracks[k].sends.iter().map(|s| &s.0)) { if let Some(&o) = at.get(o) && !keep[o] { down.push(o); } } } }

        let mut chans = Vec::with_capacity(s.channels.len()); let mut late_c = vec![];
        for c in &s.channels {
            let audio = c.audio.as_ref(); let known = if audio.is_some() { self.waves.contains_key(&c.id) } else { self.handles.contains_key(&c.id) }; let unit = if audio.is_none() { self.unit(c.id, &c.inst) } else { None }; let fresh = unit.is_some() || !known;
            let mut state = fresh.then(|| Box::new(ChanState::new(unit)));
            let way = audio.map(|a| { let ask = fit(a, s.tempo); let changed = self.waves.get(&c.id) != Some(&ask); if changed { self.waves.insert(c.id, ask.clone()); } if changed || fresh { let got = if self.wait { Some(self.store.now(&ask)) } else { self.store.get(&ask) }; if let Some(Got::Sample(w)) = got { if let Some(st) = &mut state { st.wave = Some(w); } else { let _ = self.tx.push(Cmd::Wave(c.id, Some(w))); } } } AudioWay { follow: a.tempo.is_some(), gain: a.gain, speed: 1.0 } });
            late_c.push(self.handles.get(&c.id).map_or(0, |h| h.latency)); let st = &self.strips[&c.id];
            chans.push(Chan { id: c.id, strip: st.knobs.clone(), meter: st.meter.clone(), on: !c.mute && (!any_solo || c.solo), seq: sq.chans.remove(&c.id).unwrap_or_default(), arp: c.arp, chord: c.chord.clone().into(), tune: c.tune, key: c.key, audio: way, state, fresh });
        }
        let known: Vec<Id> = self.wets.keys().copied().collect(); let _ = known;
        let mut nodes: Vec<TrackNode> = Vec::with_capacity(n); let mut late_t = vec![0usize; n];
        for &i in &order {
            let t = &s.tracks[i]; let mut from: Vec<(From, (Id, u8), f32, usize)> = vec![];
            for (k, c) in s.channels.iter().enumerate() { if at.get(&c.track) == Some(&i) { from.push((From::Chan(k), (c.id, 0), 1.0, late_c[k])); } }
            for (j, o) in s.tracks.iter().enumerate() { if o.out == Some(t.id) { from.push((From::Track(place[j]), (o.id, 1), 1.0, late_t[j])); } if let Some(x) = o.sends.iter().find(|x| x.0 == t.id) { from.push((From::Track(place[j]), (o.id, 2), x.1, late_t[j])); } }
            let most = from.iter().map(|f| f.3).max().unwrap_or(0); let edges = from.into_iter().map(|(f, key, g, l)| Edge { from: f, key, gain: g, delay: most - l, state: Some(Box::new(EdgeState::new(most - l, g))) }).collect();
            let mut own = 0; let slots = t.slots.iter().map(|q| { let fx = self.unit(q.id, &q.dev).map(|u| Box::new(Fx::new(u))); own += self.handles.get(&q.id).map_or(0, |h| h.latency); SlotNode { id: q.id, on: q.on, wet: self.wets[&q.id].clone(), side: q.side.and_then(|x| at.get(&x)).map(|x| place[*x]), fx } }).collect();
            late_t[i] = most + own; let st = &self.strips[&t.id]; let fresh = !self.last_tracks(t.id); nodes.push(TrackNode { id: t.id, on: keep[i] && !t.mute, strip: st.knobs.clone(), width: t.width, meter: st.meter.clone(), edges, slots, state: Some(Box::default()), fresh });
        }
        let mut levels = vec![]; let mut a = 0; while a < n { let mut b = a + 1; while b < n && level[order[b]] == level[order[a]] { b += 1; } levels.push((a, b)); a = b; }
        let mut bends = vec![]; let mut bent = vec![];
        for (aim, b) in sq.bends { let t = match aim { Aim::Tempo => Turn::Tempo, Aim::Knob(d, i) => { let Some(h) = self.handles.get(&d) else { continue }; if i as usize >= h.knobs.auto.len() { continue; } Turn::Knob(h.knobs.clone(), i as usize, s.device(d).and_then(|d| d.info()).and_then(|k| k.params.get(i as usize))) } Aim::ChannelVol(c) | Aim::TrackVol(c) => { let Some(x) = self.strips.get(&c) else { continue }; Turn::Level(x.knobs.clone(), 0) } Aim::ChannelPan(c) | Aim::TrackPan(c) => { let Some(x) = self.strips.get(&c) else { continue }; Turn::Pan(x.knobs.clone(), 1) } Aim::Wet(q) => { let Some(x) = self.wets.get(&q) else { continue }; Turn::Knob(x.clone(), 0, None) } }; if let Turn::Knob(k, ..) | Turn::Level(k, _) | Turn::Pan(k, _) = &t { bent.push(k.clone()); }
            if let Turn::Knob(k, i, Some(p)) = &t { let _ = (k, i); if let Some(dev) = match aim { Aim::Knob(d, _) => s.device(d), _ => None } { if matches!(p.unit, dsp::Unit::Pick(_)) { for v in 0..=p.max as usize { let i = match aim { Aim::Knob(_, i) => i as usize, _ => 0 }; dsp::warm(&dev.kind, i, v as f32); } } } } bends.push((t, b)); }
        let free = self.bent.iter().filter(|o| !bent.iter().any(|b| Arc::ptr_eq(o, b))).cloned().collect(); self.bent = bent;
        let latency = at.get(&MASTER).map_or(0, |m| late_t[*m]);
        let p = Plan { chans: Cells::new(chans), tracks: Cells::new(nodes), levels, bends, mode, tempo: s.tempo, len: match mode { Mode::Pattern(_) => sq.pat_len, Mode::Song => sq.song_len }, round: s.round.map(|(a, b)| (a as f64, b as f64)), beat: s.beat() as f64, beats: s.beats as u32, latency, free };
        self.send(Cmd::Plan(Box::new(p)));
        // Forget what is gone.
        let ids: std::collections::HashSet<Id> = s.channels.iter().map(|c| c.id).chain(s.tracks.iter().flat_map(|t| t.slots.iter().map(|q| q.id).chain([t.id]))).collect(); self.handles.retain(|k, _| ids.contains(k)); self.strips.retain(|k, _| ids.contains(k)); self.wets.retain(|k, _| ids.contains(k)); self.waves.retain(|k, _| ids.contains(k)); self.ready.retain(|k, _| ids.contains(k)); self.seen = ids_tracks(s);
    }
    fn last_tracks(&self, id: Id) -> bool { self.seen.contains(&id) }
}
fn ids_tracks(s: &Song) -> std::collections::HashSet<Id> { s.tracks.iter().map(|t| t.id).collect() }
/// Knobs of a slicer that move its cuts.
fn cutting(d: &Device) -> [f32; 3] { if d.kind == "slicer" { [d.v[0], d.v[1], d.v[2]] } else { [0.0; 3] } }
fn want(d: &Device) -> Option<Ask> { if d.sound.is_empty() { return None; } match d.kind.as_str() { "sampler" | "slicer" => Some(Ask::Sample(d.sound.clone())), "keys" => Some(Ask::Set(d.sound.clone())), _ => None } }
fn material(d: &Device, g: &Got) -> Option<Material> { Some(match (d.kind.as_str(), g) { ("sampler", Got::Sample(s)) => Material::One(s.clone()), ("slicer", Got::Sample(s)) => { let cuts = dsp::inst::sampler::slices(s, &d.v); let n = s.len() as u32; Material::Many(Arc::new(dsp::inst::keys::Set { name: String::new(), regions: vec![dsp::inst::keys::Region { lo: 0, hi: 127, vlo: 0, vhi: 127, root: 60.0, gain: 0.0, pan: 0.0, turn: 0, turns: 1, sample: s.clone(), start: 0, end: n, lp: None, env: Default::default(), choke: 0, track: 1.0, release: false, cut: 0.0 }], by_key: vec![], cuts, once: true })) } ("keys", Got::Set(s)) => Material::Many(s.clone()), _ => return None }) }
/// What a recording has to become to lie in a song of this tempo.
pub fn fit(a: &Audio, tempo: f32) -> Ask { let ratio = a.tempo.map_or(1.0, |t| t as f64 / tempo as f64); Ask::Fit(a.file.clone(), (ratio * 1e6).round() as u64, (a.pitch * 100.0).round() as i32, a.rev, a.tempo.map_or(0, |_| (tempo * 100.0).round() as u32)) }
