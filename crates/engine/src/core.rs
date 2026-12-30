//! The part that runs on the sound thread. It never allocates, never waits, never drops anything big.
use crate::{pool::Pool, seq::{self, *}};
use dsp::{Ctx, Device, Ev, Event, MAX, Material, Sample, util::*};
use rtrb::{Consumer, Producer};
use song::{Arp, Id, PPQ};
use std::{cell::UnsafeCell, sync::{Arc, atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}}, time::Instant};
pub use dsp::AtomF;

/// Values that the screen and the sound share. `auto` is what a curve says, or not a number.
pub struct Knobs { pub base: Box<[AtomF]>, pub auto: Box<[AtomF]> }
impl Knobs {
    pub fn new(v: impl IntoIterator<Item = f32>) -> Knobs { let base: Box<[AtomF]> = v.into_iter().map(AtomF::new).collect(); let auto = base.iter().map(|_| AtomF::new(f32::NAN)).collect(); Knobs { base, auto } }
    #[inline] pub fn get(&self, i: usize) -> f32 { let a = self.auto[i].get(); if a.is_nan() { self.base[i].get() } else { a } }
}
#[derive(Default)] pub struct Meter { pub l: AtomF, pub r: AtomF, /// Set when it went over the top.
    pub hot: AtomicBool }
impl Meter {
    fn put(&self, l: f32, r: f32) { if l > self.l.get() { self.l.set(l); } if r > self.r.get() { self.r.set(r); } if l > 1.0 || r > 1.0 { self.hot.store(true, Relaxed); } }
    /// The highest since the last look.
    pub fn take(&self) -> (f32, f32) { let v = (self.l.get(), self.r.get()); self.l.set(0.0); self.r.set(0.0); v }
}
#[derive(Default)] pub struct Shared { pub playing: AtomicBool, pub tick: AtomF, tick_hi: AtomF, /// Part of the time a block may take, 0 to 1.
    pub load: AtomF, pub peak_load: AtomF, pub late: AtomicU32, pub tempo: AtomF, pub master: Option<dsp::Tap>, pub blocks: AtomicU32, pub frames: AtomicU32, pub rate: AtomF, pub voices: AtomicU32, /// The preview still sounds.
    pub trying: AtomicBool, /// The channel that a keyboard on a cable plays.
    pub hand: AtomicU32, pub hand_pattern: AtomicU32, pub in_peak: AtomF, pub command_overruns: AtomicU32, pub recording_drops: AtomicU32, pub event_overruns: AtomicU32, pub tape_overruns: AtomicU32, pub emergency: AtomicBool }
impl Shared {
    fn put_tick(&self, t: f64) { let hi = (t / 65536.0).floor(); self.tick_hi.set(hi as f32); self.tick.set((t - hi * 65536.0) as f32); }
    pub fn now(&self) -> f64 { self.tick_hi.get() as f64 * 65536.0 + self.tick.get() as f64 }
}

/// A device in the graph and what it needs around it.
pub struct Unit { pub dev: Box<dyn Device>, pub knobs: Arc<Knobs>, pub seen: Box<[f32]>, pub id: Id }
impl Unit {
    pub fn new(id: Id, dev: Box<dyn Device>, knobs: Arc<Knobs>, known: bool) -> Unit { let seen = knobs.base.iter().map(|b| if known { b.get() } else { f32::NAN }).collect(); Unit { dev, knobs, seen, id } }
    fn turn(&mut self) { for i in 0..self.seen.len() { let v = self.knobs.get(i); if v != self.seen[i] && !v.is_nan() { self.seen[i] = v; self.dev.set(i, v); } } }
}
#[derive(Clone, Copy, Default)] struct Sounding { id: u32, left: f64, key: u8 }
/// A recording that plays from the playlist.
#[derive(Clone, Copy, Default)] struct Tape { clip: Id, pos: f64, at: f64, g: f32, on: bool }

pub struct Buf { pub l: [f32; MAX], pub r: [f32; MAX] }
impl Default for Buf { fn default() -> Self { Buf { l: [0.0; MAX], r: [0.0; MAX] } } }
const NOTES: usize = 256;
pub struct ChanState { pub unit: Option<Unit>, out: Buf, on: [Sounding; NOTES], n_on: usize, inbox: Vec<Ev>, events: Vec<Event>, vol: [Smooth; 2], first: bool, held: Vec<(u8, f32, f64, u32)>, arp_n: u32, rng: Rng, tapes: [Tape; 64], pub wave: Option<Arc<Sample>>, pub wave_tempo: Option<f32>, quiet: u32, pub busy: bool }
impl ChanState { pub fn new(unit: Option<Unit>) -> Self { ChanState { unit, out: Buf::default(), on: [Sounding::default(); NOTES], n_on: 0, inbox: Vec::with_capacity(256), events: Vec::with_capacity(1024), vol: Default::default(), first: true, held: Vec::with_capacity(64), arp_n: 0, rng: Rng::new(4), tapes: [Tape::default();64], wave: None, wave_tempo: None, quiet: 0, busy: false } } }
pub struct Chan { pub id: Id, pub strip: Arc<Knobs>, pub meter: Arc<Meter>, /// Heard at all, given mutes and solos.
    pub on: bool, pub seq: ChanSeq, pub arp: Arp, pub chord: Box<[i8]>, pub tune: i32, pub key: u8, pub audio: Option<AudioWay>, pub state: Option<Box<ChanState>>, pub fresh: bool }
/// How a recording is read.
#[derive(Clone, Copy)] pub struct AudioWay { /// Follows the song: the recording carries the tempo it was fitted to.
    pub follow: bool, pub gain: f32, pub speed: f64 }

pub struct Fx { pub unit: Unit, wet: Smooth, first: bool, dry: [Line; 2], idle: bool, lat: usize }
impl Fx { pub fn new(unit: Unit) -> Self { let lat = unit.dev.latency(); Fx { unit, wet: Smooth::new(1.0), first: true, dry: [Line::new(lat.max(1) + 8), Line::new(lat.max(1) + 8)], idle: false, lat } } }
pub struct SlotNode { pub id: Id, pub on: bool, pub wet: Arc<Knobs>, /// Index of the track it listens to.
    pub side: Option<usize>, pub fx: Option<Box<Fx>> }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum From { Chan(usize), Track(usize), Input }
pub struct Edge { pub from: From, /// Same place across plans.
    pub key: (Id, u8), pub gain: f32, pub delay: usize, pub state: Option<Box<EdgeState>> }
pub struct EdgeState { g: Smooth, line: [Line; 2], delay: usize }
impl EdgeState { pub fn new(delay: usize, g: f32) -> Self { EdgeState { g: Smooth::new(g), line: [Line::new(delay.max(1)), Line::new(delay.max(1))], delay } } }
pub struct TrackState { out: Buf, vol: [Smooth; 2], width: Smooth, first: bool, quiet: u32 }
impl Default for TrackState { fn default() -> Self { TrackState { out: Buf::default(), vol: Default::default(), width: Smooth::new(1.0), first: true, quiet: 0 } } }
pub struct TrackNode { pub id: Id, pub on: bool, pub strip: Arc<Knobs>, pub width: f32, pub meter: Arc<Meter>, pub edges: Vec<Edge>, pub slots: Vec<SlotNode>, pub state: Option<Box<TrackState>>, pub fresh: bool }

/// What a curve turns, found once.
#[derive(Clone)] pub enum Turn { Knob(Arc<Knobs>, usize, Option<&'static dsp::P>), Level(Arc<Knobs>, usize), Pan(Arc<Knobs>, usize), Tempo }
pub struct Plan { pub chans: Cells<Chan>, pub tracks: Cells<TrackNode>, /// Tracks that may be worked on at the same time.
    pub levels: Vec<(usize, usize)>, pub bends: Vec<(Turn, Vec<Bend>)>, pub mode: Mode, pub tempo: f32, pub len: f64, pub round: Option<(f64, f64)>, pub beat: f64, pub beats: u32, /// The latest any path is.
    pub latency: usize, /// Knobs that curves of the plan before turned and this one does not.
    pub free: Vec<Arc<Knobs>> }
/// Things that different threads work on, each its own.
pub struct Cells<T>(pub Vec<UnsafeCell<T>>);
unsafe impl<T: Send> Sync for Cells<T> {}
impl<T> Cells<T> { pub fn new(v: Vec<T>) -> Self { Cells(v.into_iter().map(UnsafeCell::new).collect()) } pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> { self.0.iter_mut().map(|c| c.get_mut()) } pub fn len(&self) -> usize { self.0.len() } pub fn is_empty(&self) -> bool { self.0.is_empty() } }

pub enum Cmd {
    Plan(Box<Plan>), Play(bool), /// Go to a tick.
    Seek(f64), /// A note from a keyboard, a mouse or a cable: channel and what.
    Live(Id, Ev), Load(Id, Material), Wave(Id, Option<Arc<Sample>>, Option<f32>), /// Plays a recording by itself, or stops it.
    Try(Option<Arc<Sample>>, f32), Click(bool), Panic, /// Keep the input.
    Record(bool), /// Beats to count before it starts.
    CountIn(u32), Wide(bool) }
/// Taken off the sound thread, to be dropped elsewhere.
pub enum Trash { Plan(#[allow(dead_code)] Box<Plan>), Mat(#[allow(dead_code)] Material), Wave(#[allow(dead_code)] Option<Arc<Sample>>) }
/// News for the screen.
#[derive(Clone, Copy, Debug)] pub enum News { /// A live note began or ended at this tick, while playing.
    Down(Id, Id, bool, u8, f32, f64), Up(Id, u8, f64), /// The count-in is over.
    Go, End, /// A key of a keyboard on a cable, 0 when it is let go.
    Key(u8, f32), /// One of its knobs, 0 to 1.
    Turn(u8, f32) }

#[derive(Clone, Copy, Default)] struct Seg { f0: usize, f1: usize, t0: f64, t1: f64, jump: bool }
pub struct Core {
    pub sr: f32, plan: Box<Plan>, pool: Pool, rx: Consumer<Cmd>, trash: Producer<Trash>, deferred_trash:Option<Trash>, news: Producer<News>, pub shared: Arc<Shared>, playing: bool, tick: f64, jump: bool, /// Goes on when the song does not.
    free: f64, count: f64, ids: u32, click: bool, tock: (f32, f32), tries: Option<Arc<Sample>>, try_pos: f64, try_g: f32, try_vol: f32, wide: bool, load: f32, pub offline: bool, input: Buf, rec: Option<Producer<[f32; 2]>>, recording: bool, stopping: bool, pub loop_song: bool, live: [(Id, u8, u32); 64], midi: Consumer<(u8, u8, u8)>, pedal: bool, kept: [bool; 128] }
unsafe impl Send for Core {}

pub struct Ends { pub tx: Producer<Cmd>, pub trash: Consumer<Trash>, pub news: Consumer<News>, pub rec: Consumer<[f32; 2]>, pub midi: Producer<(u8, u8, u8)> }
impl Core {
    pub fn new(sr: f32, threads: usize, ready: impl Fn() + Send + Clone + 'static) -> (Core, Ends) {
        let (tx, rx) = rtrb::RingBuffer::new(4096); let (tt, tr) = rtrb::RingBuffer::new(4096); let (nt, nr) = rtrb::RingBuffer::new(4096); let (rt, rr) = rtrb::RingBuffer::new((sr * 12.0) as usize);
        let (mt, mr) = rtrb::RingBuffer::new(1024); let shared = Arc::new(Shared { master: Some(dsp::Tap::new()), rate: AtomF::new(sr), tempo: AtomF::new(120.0), ..Default::default() });
        let plan = Box::new(Plan { chans: Cells::new(vec![]), tracks: Cells::new(vec![]), levels: vec![], bends: vec![], mode: Mode::Song, tempo: 120.0, len: PPQ as f64 * 4.0, round: None, beat: PPQ as f64, beats: 4, latency: 0, free: vec![] });
        (Core { sr, plan, pool: Pool::new(threads, ready), rx, trash: tt, deferred_trash:None, news: nt, shared, playing: false, tick: 0.0, jump: true, free: 0.0, count: 0.0, ids: 1, click: false, tock: (1.0, 0.0), tries: None, try_pos: 0.0, try_g: 0.0, try_vol: 1.0, wide: false, load: 0.0, offline: false, input: Buf::default(), rec: Some(rt), recording: false, stopping: false, loop_song: true, live: [(0, 0, 0); 64], midi: mr, pedal: false, kept: [false; 128] }, Ends { tx, trash: tr, news: nr, rec: rr, midi: mt })
    }
    fn throw(&mut self,t:Trash){
        if let Err(rtrb::PushError::Full(t))=self.trash.push(t){
            // Only the producer can fill this ring; obey() reserves capacity
            // before each command and extras() checks before retiring a preview.
            // Retain one exceptional retirement instead of leaking it.
            debug_assert!(self.deferred_trash.is_none());
            self.deferred_trash=Some(t);
        }
    }

    /// Fills the buffers, whatever their length.
    pub fn render(&mut self, l: &mut [f32], r: &mut [f32], input: Option<(&[f32], &[f32])>) {
        quiet_floats(); let t0 = Instant::now(); let n = l.len(); let mut at = 0;let deadline=(!self.offline).then(||t0+std::time::Duration::from_secs_f64(n as f64/self.sr.max(1.)as f64*0.85));
        self.obey(); self.keys(); if self.shared.emergency.swap(false,Relaxed){self.playing=false;self.recording=false;self.stop_all();}
        while at < n {
            let m = (n - at).min(MAX);
            match input { Some((a, b)) if a.len() >= at + m && b.len() >= at + m => { self.input.l[..m].copy_from_slice(&a[at..at + m]); self.input.r[..m].copy_from_slice(&b[at..at + m]); } _ => { self.input.l[..m].fill(0.0); self.input.r[..m].fill(0.0); } }
            self.block(&mut l[at..at + m], &mut r[at..at + m],deadline); at += m;
        }
        // A zero-frame call can install a plan, but it is not an audio period.
        // Meter publication is part of the actual callback, so include it
        // in deadline timing, especially with the scope visible in the UI.
        if n == 0 { return; }
        let s = &self.shared;
        if let Some(m) = &s.master { m.put(l, r); }
        s.frames.store(n as u32, Relaxed);
        let have = n as f32 / self.sr; let used = t0.elapsed().as_secs_f32() / have.max(1e-6); self.load += (used - self.load) * 0.05; s.load.set(self.load); if used > s.peak_load.get() { s.peak_load.set(used); } if used > 1.0 && !self.offline { s.late.fetch_add(1, Relaxed); }
        // Spreading work costs a little by itself, so it is only done when there is enough of it.
        if self.wide { if self.load < 0.06 { self.wide = false; } } else if self.load > 0.14 { self.wide = true; }
        s.blocks.fetch_add(1, Relaxed);
    }

    fn live(&mut self, ch: Id, ev: Ev) {
        let (playing, tick) = (self.playing && self.count <= 0.0, self.tick); let ids = &mut self.ids; let live = &mut self.live;
                if let Some(c)=self.plan.chans.iter_mut().find(|c|c.id==ch)&&let Some(s)=c.state.as_mut(){if s.inbox.len()>=250{self.shared.event_overruns.fetch_add(1,Relaxed);self.shared.emergency.store(true,Relaxed);return;}match ev {
                    Ev::On { key, vel, pan, fine, .. } => { *ids = ids.wrapping_add(1).max(1); if let Some(x)=live.iter_mut().find(|x|x.2==0){*x=(ch,key,*ids);}else{self.shared.event_overruns.fetch_add(1,Relaxed);self.shared.emergency.store(true,Relaxed);return;}s.inbox.push(Ev::On { id: *ids, key, vel, pan, fine }); if playing { let (pat,pattern)=match self.plan.mode{Mode::Pattern(p)=>(p,true),_=>(self.shared.hand_pattern.load(Relaxed),false)}; if self.news.push(News::Down(ch,pat,pattern,key,vel,tick)).is_err(){self.shared.event_overruns.fetch_add(1,Relaxed);} } }
                    // The key stands in for the number.
                    Ev::Off { id } => { for x in live.iter_mut() { if x.2 != 0 && x.0 == ch && x.1 == id as u8 { if s.inbox.len()<250{s.inbox.push(Ev::Off{id:x.2});}else{self.shared.event_overruns.fetch_add(1,Relaxed);self.shared.emergency.store(true,Relaxed);}x.2=0; } } if playing { if self.news.push(News::Up(ch,id as u8,tick)).is_err(){self.shared.event_overruns.fetch_add(1,Relaxed);} } }
                    e => s.inbox.push(e) } }
    }
    /// What came from keyboards on a cable since the last block.
    fn keys(&mut self) {
        while let Ok((a, b, c)) = self.midi.pop() { let k = b & 127; let ch = self.shared.hand.load(Relaxed); match a & 0xF0 {
            0x90 if c > 0 => { self.kept[k as usize] = false; self.lift(k); let vel = c as f32 / 127.0; self.live(ch, Ev::On { id: 0, key: k, vel, pan: 0.0, fine: 0.0 }); let _ = self.news.push(News::Key(k, vel)); }
            0x80 | 0x90 => { let _ = self.news.push(News::Key(k, 0.0)); if self.pedal { self.kept[k as usize] = true; } else { self.lift(k); } }
            0xE0 => self.live(ch, Ev::Bend((((c as i32) << 7 | b as i32) - 8192) as f32 / 8192.0 * 2.0)),
            0xB0 => match b { 1 => self.live(ch, Ev::Wheel(c as f32 / 127.0)), 64 => { self.pedal = c >= 64; if !self.pedal { for k in 0..128u8 { if std::mem::take(&mut self.kept[k as usize]) { self.lift(k); } } } } 120 | 123 => { for k in 0..128u8 { self.kept[k as usize] = false; self.lift(k); } } _ => { let _ = self.news.push(News::Turn(b, c as f32 / 127.0)); } },
            _ => {} } }
    }
    /// Lets a key go on every channel it sounds on, since another one may have been chosen meanwhile.
    fn lift(&mut self, k: u8) { for i in 0..self.live.len() { let x = self.live[i]; if x.2 != 0 && x.1 == k { self.live(x.0, Ev::Off { id: k as u32 }); } } }
    fn obey(&mut self) {
        if let Some(t)=self.deferred_trash.take(){if let Err(rtrb::PushError::Full(t))=self.trash.push(t){self.deferred_trash=Some(t);return;}}
        // Reserve one slot for a sample preview completing in this callback.
        while self.trash.slots()>1 { let Ok(c)=self.rx.pop()else{break;}; match c {
            Cmd::Plan(p) => self.swap(p),
            Cmd::Play(on) => { if on != self.playing { self.playing = on; self.jump = true; if !on { self.count = 0.0; self.stopping = true; self.hush(); self.unbend(); } } }
            Cmd::Seek(t) => { self.tick = t.max(0.0); self.jump = true; if self.playing { self.hush(); } self.shared.put_tick(self.tick); }
            Cmd::Live(ch, ev) => self.live(ch, ev),
            Cmd::Load(id, m) => { let mut m = Some(m); let find = self.plan.chans.iter_mut().find(|c| c.id == id).and_then(|c| c.state.as_mut()).and_then(|s| s.unit.as_mut()); if let Some(u) = find { m = Some(u.dev.load(m.take().unwrap())); } if let Some(m) = m { self.throw(Trash::Mat(m)); } }
            Cmd::Wave(id, w, tempo) => { let mut w = w; if let Some(s) = self.plan.chans.iter_mut().find(|c| c.id == id).and_then(|c| c.state.as_mut()) { std::mem::swap(&mut s.wave, &mut w); s.wave_tempo=tempo; if s.wave.is_none() { s.tapes = [Tape::default();64]; } } self.throw(Trash::Wave(w)); }
            Cmd::Try(s, v) => { let old = std::mem::replace(&mut self.tries, s); self.try_pos = 0.0; self.try_g = 0.0; self.try_vol = v; self.throw(Trash::Wave(old)); }
            Cmd::Click(on) => self.click = on, Cmd::Record(on) => self.recording = on, Cmd::CountIn(b) => { self.count = b as f64 * self.plan.beat; }
            Cmd::Wide(on) => self.wide = on,
            Cmd::Panic => self.stop_all()
        } }
    }
    fn stop_all(&mut self) {
        for c in self.plan.chans.iter_mut() { if let Some(s)=c.state.as_mut() {
            s.n_on=0;s.held.clear();s.inbox.clear();s.inbox.push(Ev::Panic);s.tapes=[Tape::default();64];
        }}
        for t in self.plan.tracks.iter_mut(){for s in &mut t.slots{if let Some(f)=&mut s.fx{f.unit.dev.reset();}}}
        self.live=[(0,0,0);64];self.kept=[false;128];self.pedal=false;
    }
    /// Takes over what already sounds, so that a change in the song is never heard as a gap.
    fn swap(&mut self, mut p: Box<Plan>) {
        for c in p.chans.iter_mut() { if !c.fresh && let Some(o) = self.plan.chans.iter_mut().find(|o| o.id == c.id) { std::mem::swap(&mut c.state, &mut o.state); } if c.state.is_none() { continue; } if c.audio.is_some() { let s = c.state.as_mut().unwrap(); for t in &mut s.tapes { if t.on && !c.seq.waves.iter().any(|w| w.clip == t.clip) { t.on = false; } } } }
        for t in p.tracks.iter_mut() {
            let Some(o) = self.plan.tracks.iter_mut().find(|o| o.id == t.id) else { continue };
            if !t.fresh { std::mem::swap(&mut t.state, &mut o.state); }
            for e in &mut t.edges { if let Some(x) = o.edges.iter_mut().find(|x| x.key == e.key && x.state.as_ref().is_some_and(|s| s.delay == e.delay)) { std::mem::swap(&mut e.state, &mut x.state); } }
        }
        // An effect may have moved to another track.
        for t in p.tracks.iter_mut() { for s in &mut t.slots { if s.fx.is_none() { for o in self.plan.tracks.iter_mut() { if let Some(x) = o.slots.iter_mut().find(|x| x.id == s.id) { std::mem::swap(&mut s.fx, &mut x.fx); break; } } } } }
        for k in &p.free { for a in k.auto.iter() { a.set(f32::NAN); } }
        if p.mode != self.plan.mode { self.jump = true; self.hush(); }
        let old = std::mem::replace(&mut self.plan, p); self.throw(Trash::Plan(old));
    }
    /// Lets go of every note the song holds.
    fn hush(&mut self) { for c in self.plan.chans.iter_mut() { if let Some(s) = c.state.as_mut() { for i in 0..s.n_on { if s.inbox.len() < 250 { s.inbox.push(Ev::Off { id: s.on[i].id }); } } s.n_on = 0; s.held.retain(|h| h.3 != 0); for t in &mut s.tapes { t.on = false; } } } }
    fn unbend(&mut self) { for (t, _) in &self.plan.bends { match t { Turn::Knob(k, i, _) | Turn::Level(k, i) | Turn::Pan(k, i) => k.auto[*i].set(f32::NAN), Turn::Tempo => {} } } }

    fn block(&mut self,l:&mut[f32],r:&mut[f32],deadline:Option<Instant>){
        let n = l.len(); let mut segs = [Seg::default(); 6]; let mut ns = 0;
        // Curves first: they may turn the tempo.
        let mut tempo = self.plan.tempo;
        if self.playing && matches!(self.plan.mode, Mode::Song) { for (t, b) in &self.plan.bends { let v = seq::bend_at(b, self.tick); match t { Turn::Tempo => if let Some(v) = v { tempo = seq::TEMPO.0 + (seq::TEMPO.1 - seq::TEMPO.0) * v; }, Turn::Knob(k, i, p) => k.auto[*i].set(v.map_or(f32::NAN, |v| p.map_or(v, |p| p.from_knob(v)))), Turn::Level(k, i) => k.auto[*i].set(v.map_or(f32::NAN, seq::fader)), Turn::Pan(k, i) => k.auto[*i].set(v.map_or(f32::NAN, |v| v * 2.0 - 1.0)) } } }
        let per = tempo as f64 * PPQ as f64 / 60.0 / self.sr as f64; self.shared.tempo.set(tempo);
        let mut at = 0; let moving = self.playing;
        if moving && self.count > 0.0 { let k = ((self.count / per).ceil() as usize).min(n); self.count -= k as f64 * per; at = k; if self.count <= 1e-6 { self.count = 0.0; let _ = self.news.push(News::Go); } }
        let counting = at;
        if moving { while at < n && ns < segs.len() {
            let (from, to) = match (self.plan.round, self.plan.mode) { (_, Mode::Pattern(_)) => (0.0, self.plan.len), (Some((a, b)), _) if self.tick < b => (a, b), _ => (0.0, if self.loop_song { self.plan.len } else { f64::MAX }) };
            if self.tick >= to - 1e-6 { self.tick = from + (self.tick - to).max(0.0) % (to - from).max(1.0); self.jump = true; }
            let k = (((to - self.tick) / per - 1e-3).ceil().max(1.0) as usize).min(n - at); let t1 = (self.tick + k as f64 * per).min(to);
            segs[ns] = Seg { f0: at, f1: at + k, t0: self.tick, t1, jump: self.jump }; ns += 1; self.jump = false; at += k; self.tick = if t1 >= to - 1e-6 { to } else { (t1 * 1e6).round() / 1e6 };
        } }
        let segs = &segs[..ns]; let free = self.free; self.free += n as f64 * per;
        // Sound of the rack.
        let plan = &*self.plan; let (sr, wide) = (self.sr, self.wide); let ids = self.ids; let playing = moving && counting < n;
        let beat = if let Some(s) = segs.first() { (s.t0 - s.f0 as f64 * per) / PPQ as f64 } else { free / PPQ as f64 };
        let song_beat=beat;let tape_overruns=&self.shared.tape_overruns;let event_overruns=&self.shared.event_overruns;let emergency=&self.shared.emergency;
        self.pool.run(plan.chans.len(), wide, &|i| { set_audio_deadline(deadline);let c=unsafe{&mut*plan.chans.0[i].get()};chan(c,n,segs,per,free,playing,sr,tempo,song_beat,ids.wrapping_add((i as u32)<<20),tape_overruns,event_overruns,emergency);set_audio_deadline(None); });
        self.ids = self.ids.wrapping_add(1024) & 0xF_FFFF;
        let input = &self.input;
        for &(a, b) in &plan.levels { self.pool.run(b - a, wide, &|i| { set_audio_deadline(deadline);let t=unsafe{&mut*plan.tracks.0[a+i].get()};track(t,plan,input,n,sr,tempo,song_beat,playing);set_audio_deadline(None); }); }
        if let Some(m) = plan.tracks.0.last() { let m = unsafe { &*m.get() }; if let Some(s) = &m.state { l.copy_from_slice(&s.out.l[..n]); r.copy_from_slice(&s.out.r[..n]); } } else { l.fill(0.0); r.fill(0.0); }
        if self.recording { if let Some(p) = &mut self.rec { for i in counting..n { if self.playing { if p.push([self.input.l[i],self.input.r[i]]).is_err(){self.shared.recording_drops.fetch_add(1,Relaxed);} } } } } let ip = self.input.l[..n].iter().chain(&self.input.r[..n]).fold(0.0f32, |a, b| a.max(b.abs())); if ip > self.shared.in_peak.get() { self.shared.in_peak.set(ip); }
        self.extras(l, r, segs, per, counting);
        self.shared.put_tick(self.tick); self.shared.playing.store(self.playing, Relaxed);
        // Whatever happened before, nothing that is not a number leaves.
        for x in l.iter_mut().chain(r.iter_mut()) { if !x.is_finite() { *x = 0.0; } else { *x = x.clamp(-8.0, 8.0); } }
    }
    /// Click and preview.
    fn extras(&mut self, l: &mut [f32], r: &mut [f32], segs: &[Seg], per: f64, counting: usize) {
        if self.click || counting > 0 { let beat = self.plan.beat; let sr = self.sr;
            let mut hits = [(0usize, false); 8]; let mut k = 0;
            if counting > 0 { let from = self.count + counting as f64 * per; let x = (from / beat).floor() * beat; if x > self.count - 1e-6 || from == x { let f = ((from - x) / per) as usize; if f < counting { hits[0] = (f, false); k = 1; } } }
            if self.click { for s in segs { let mut b = (s.t0 / beat).ceil(); while b * beat < s.t1 && k < 8 { hits[k] = (s.f0 + ((b * beat - s.t0) / per) as usize, b as i64 % self.plan.beats as i64 == 0); k += 1; b += 1.0; } } }
            let mut j = 0; for i in 0..l.len() { while j < k && hits[j].0 <= i { self.tock = (0.0, if hits[j].1 { 1760.0 } else { 1174.0 }); j += 1; } if self.tock.0 < 0.06 { let e = (-self.tock.0 * 90.0).exp() * 0.35; let v = sin1(self.tock.0 * self.tock.1) * e; l[i] += v; r[i] += v; self.tock.0 += 1.0 / sr; } } }
        if let Some(s) = &self.tries { let step = s.sr as f64 / self.sr as f64; let end = s.len() as f64; for i in 0..l.len() { if self.try_pos >= end { break; } self.try_g += (1.0 - self.try_g) * 0.02; let y = s.at(self.try_pos); l[i] += y[0] * self.try_g * self.try_vol; r[i] += y[1] * self.try_g * self.try_vol; self.try_pos += step; } self.shared.trying.store(self.try_pos < end, Relaxed); if self.try_pos>=end && self.trash.slots()>0 { let old=self.tries.take();self.throw(Trash::Wave(old)); } } else { self.shared.trying.store(false, Relaxed); }
    }
    pub fn set_rec(&mut self, on: bool) { self.recording = on; }
    pub fn latency(&self) -> usize { self.plan.latency }
}

/// Notes of `notes` that begin between `a` and `b` (in the pattern's own ticks).
fn between<'a>(notes: &'a [SeqNote], a: f64, b: f64) -> &'a [SeqNote] { let i = notes.partition_point(|n| n.t < a - 1e-6); let j = notes.partition_point(|n| n.t < b - 1e-6); &notes[i..j.max(i)] }

#[allow(clippy::too_many_arguments)]
fn chan(c: &mut Chan, n: usize, segs: &[Seg], per: f64, free: f64, playing: bool, sr: f32, tempo: f32, beat: f64, mut ids:u32,tape_overruns:&AtomicU32,event_overruns:&AtomicU32,emergency:&AtomicBool){
    let Some(s) = c.state.as_mut() else { return }; let s = &mut **s; s.out.l[..n].fill(0.0); s.out.r[..n].fill(0.0); s.events.clear();
    let push=|ev:&mut Vec<Event>,at:usize,e:Ev|{if ev.len()<1000{ev.push(Event{at:at as u32,ev:e});}else{event_overruns.fetch_add(1,Relaxed);emergency.store(true,Relaxed);}};
    // Ends of notes that sound already.
    let block = n as f64 * per; let mut i = 0; if playing || segs.is_empty() { let from = segs.first().map_or(0, |s| s.f0); while i < s.n_on { let x = &mut s.on[i]; if x.left <= block { let f = (from as f64 + x.left / per).max(0.0) as usize; push(&mut s.events, f.min(n - 1), Ev::Off { id: x.id }); s.n_on -= 1; s.on[i] = s.on[s.n_on]; } else { x.left -= block; i += 1; } } }
    // Live notes.
    let mut inbox = std::mem::take(&mut s.inbox); let arp = c.arp.on;
    for e in inbox.drain(..) { match e {
        Ev::On { id, key, vel, .. } if arp => { if s.held.len() < 60 { s.held.push((key, vel, f64::MAX, id)); } }
        Ev::Off { id } if arp && s.held.iter().any(|h| h.3 == id) => s.held.retain(|h| h.3 != id),
        Ev::On { id, key, vel, pan, fine } => { push(&mut s.events, 0, Ev::On { id, key: tuned(key, c.tune), vel, pan, fine }); for (j, d) in c.chord.iter().enumerate().skip(1) { push(&mut s.events, 0, Ev::On { id: id | (j as u32) << 28, key: tuned(key, c.tune + *d as i32), vel, pan, fine }); } }
        Ev::Off { id } => { push(&mut s.events, 0, Ev::Off { id }); for j in 1..c.chord.len() { push(&mut s.events, 0, Ev::Off { id: id | (j as u32) << 28 }); } }
        e => push(&mut s.events, 0, e) } }
    s.inbox = inbox;
    if c.on { for g in segs {
        let mut fire = |s: &mut ChanState, x: &SeqNote, t: f64, most: f64| {
            let f = (g.f0 + ((t - g.t0) / per + 1e-3).max(0.0) as usize).min(n - 1);
            if x.slide { push(&mut s.events, f, Ev::Slide { key: tuned(x.key, c.tune), secs: (x.len / per / sr as f64) as f32 }); return; }
            let len = x.len.min(most).max(1.0);
            if arp { if s.held.len() < 60 { s.held.push((x.key, x.vel, len + (t - g.t0), 0)); } return; }
            for d in if c.chord.is_empty() { &[0i8][..] } else { &c.chord } { ids = ids.wrapping_add(1); let key=tuned(x.key,c.tune+*d as i32);let rest=len-(n-f)as f64*per;if (rest>0.&&s.n_on>=NOTES)||s.events.len()>=999{event_overruns.fetch_add(1,Relaxed);emergency.store(true,Relaxed);continue;}push(&mut s.events,f,Ev::On{id:ids|1<<27,key,vel:x.vel,pan:x.pan,fine:x.fine}); if rest <= 0.0 { push(&mut s.events, (f + (len / per) as usize).min(n - 1).max(f), Ev::Off { id: ids | 1 << 27 }); } else if s.n_on < NOTES { s.on[s.n_on] = Sounding { id: ids | 1 << 27, left: rest, key }; s.n_on += 1; } }
        };
        if g.t0 >= g.t1 { continue; }
        match &c.seq.solo { Some(notes) => { for x in between(notes, g.t0, g.t1) { fire(s, x, x.t, f64::MAX); } }
            None => for q in &c.seq.stays { if q.t >= g.t1 { break; } if q.end <= g.t0 { continue; }
                // The clip may show its pattern more than once.
                let (a, b) = (g.t0.max(q.t) - q.t + q.off, g.t1.min(q.end) - q.t + q.off); let mut k = (a / q.round).floor(); while k * q.round < b { let base = k * q.round; for x in between(&q.notes, a - base, (b - base).min(q.round)) { let t = x.t + base - q.off + q.t; fire(s, x, t, q.end - t); } k += 1.0; } } }
    } }
    if arp { arpeggio(c.arp,c.tune,s,n,segs,per,free,&mut ids,playing,event_overruns,emergency); }
    // By time, ends before beginnings.
    s.events.sort_unstable_by_key(|e| (e.at, match e.ev { Ev::Off { .. } | Ev::Stop | Ev::Panic => 0u8, Ev::Slide { .. } => 2, _ => 1 }));
    let calm = s.events.is_empty();
    if let Some(way) = c.audio { tapes(way, &c.seq.waves, s, n, segs, per, sr, c.on,tape_overruns); s.busy = s.tapes.iter().any(|t| t.on || t.g > 0.0); }
    else if let Some(u) = &mut s.unit { u.turn(); if !calm || u.dev.busy() { s.busy = true; let cx = Ctx { sr, tempo, beat, playing, events: &s.events, side: None }; u.dev.run(&cx, &mut s.out.l[..n], &mut s.out.r[..n]); } else { s.busy = false; } }
    // Level and place.
    let v = if c.on { c.strip.get(0) } else { 0.0 }; let (a, b) = pan(c.strip.get(1)); let (a, b) = (a * v, b * v); if s.first { s.first = false; s.vol[0].jump(a); s.vol[1].jump(b); } else { s.vol[0].to(a, 512); s.vol[1].to(b, 512); }
    if !s.busy { s.vol[0].skip(n as u32); s.vol[1].skip(n as u32); s.quiet = s.quiet.saturating_add(n as u32); return; } s.quiet = 0;
    let (mut pl, mut pr) = (0.0f32, 0.0f32); for i in 0..n { let (x, y) = (s.out.l[i] * s.vol[0].next(), s.out.r[i] * s.vol[1].next()); s.out.l[i] = x; s.out.r[i] = y; pl = pl.max(x.abs()); pr = pr.max(y.abs()); } c.meter.put(pl, pr);
}
#[inline] fn tuned(k: u8, d: i32) -> u8 { (k as i32 + d).clamp(0, 127) as u8 }
#[allow(clippy::too_many_arguments)]
fn arpeggio(a: Arp, tune: i32, s: &mut ChanState, n: usize, segs: &[Seg], per: f64, free: f64, ids:&mut u32,playing:bool,event_overruns:&AtomicU32,emergency:&AtomicBool){
    let whole = [Seg { f0: 0, f1: n, t0: free, t1: free + n as f64 * per, jump: false }]; let segs = if playing { segs } else { &whole }; let step = a.step as f64;
    for g in segs { let mut k = (g.t0 / step - 1e-9).ceil(); while k * step < g.t1 {
        let into = k * step - g.t0; let f = (g.f0 + (into / per) as usize).min(n - 1); let live = s.held.iter().filter(|h| h.2 > into).count(); if live == 0 { s.arp_n = 0; } else {
            let mut keys = [(0u8, 0.0f32); 60]; let mut m = 0; for h in s.held.iter().filter(|h| h.2 > into) { if !keys[..m].iter().any(|x| x.0 == h.0) { keys[m] = (h.0, h.1); m += 1; } } if a.way != 4 { keys[..m].sort_unstable_by_key(|k| k.0); }
            let all = m * a.octaves as usize; let i = s.arp_n as usize; let i = match a.way { 1 => all - 1 - i % all, 2 => { let r = (all * 2).saturating_sub(2).max(1); let q = i % r; if q < all { q } else { r - q } } 3 => s.rng.next() as usize % all, _ => i % all }; s.arp_n = s.arp_n.wrapping_add(1);
            let (key, vel) = keys[i % m]; let key = tuned(key, tune + (i / m) as i32 * 12); *ids = ids.wrapping_add(1); let id=*ids|1<<26;let left=step*a.gate as f64-(n-f)as f64*per;if (left>0.&&s.n_on>=NOTES)||s.events.len()>=999{event_overruns.fetch_add(1,Relaxed);emergency.store(true,Relaxed);k+=1.;continue;}s.events.push(Event{at:f as u32,ev:Ev::On{id,key,vel,pan:0.,fine:0.}});
            let left = step * a.gate as f64 - (n - f) as f64 * per; if left <= 0.0 { if s.events.len() < 1000 { s.events.push(Event { at: ((f as f64 + step * a.gate as f64 / per) as usize).min(n - 1) as u32, ev: Ev::Off { id } }); } } else if s.n_on < NOTES { s.on[s.n_on] = Sounding { id, left, key }; s.n_on += 1; } }
        k += 1.0; } let d = g.t1 - g.t0; for h in &mut s.held { if h.2 < f64::MAX { h.2 -= d; } } s.held.retain(|h| h.2 > 0.0); }
}
/// Recordings in the playlist.
#[allow(clippy::too_many_arguments)]
fn tapes(way: AudioWay, waves: &[Wave], s: &mut ChanState, n: usize, segs: &[Seg], per: f64, sr: f32, on: bool,overruns:&AtomicU32) {
    let Some(w) = s.wave.clone() else { return }; let per_tick = if way.follow { s.wave_tempo.map(|t| w.sr as f64 * 60.0 / t as f64 / PPQ as f64) } else { None }; let step_of = per_tick.map_or(w.sr as f64 / sr as f64 * way.speed, |p| p * per);
    for g in segs {
        if g.jump { for t in &mut s.tapes { t.on = false; } }
        if on { for v in waves { if v.t >= g.t1 { break; } if v.end <= g.t0 || s.tapes.iter().any(|t| t.on && t.clip == v.clip) { continue; }
            let at = (g.t0 - v.t).max(0.0) + v.off; let pos = per_tick.map_or(at / per * step_of, |p| at * p); if let Some(t) = s.tapes.iter_mut().find(|t| !t.on && t.g <= 0.0) { *t = Tape { clip: v.clip, pos, at: 0.0, g: if g.t0 > v.t + 1.0 { 0.0 } else { 1.0 }, on: true }; if v.t > g.t0 { t.at = (v.t - g.t0) / per; } } else {overruns.fetch_add(1,Relaxed);} } }
    }
    let first = segs.first().copied().unwrap_or_default();
    for t in &mut s.tapes { if !t.on && t.g <= 0.0 { continue; }
        let v = waves.iter().find(|v| v.clip == t.clip); let end = w.len() as f64; let mut tick = first.t0; let (fade, gain, a, b) = v.map_or(((0.0, 0.0), 0.0, 0.0, 0.0), |v| (v.fade, v.gain, v.t, v.end)); let close = (step_of - 1.0).abs() < 1e-6; let mut gi = 0;
        for i in 0..n {
            while gi < segs.len() && i >= segs[gi].f1 { gi += 1; } if let Some(g) = segs.get(gi) { if i < g.f0 { continue; } tick = g.t0 + (i - g.f0) as f64 * per; }
            if t.at >= 1.0 { t.at -= 1.0; continue; }
            if t.on && (tick >= b || t.pos >= end || !on || segs.is_empty()) { t.on = false; }
            // A few milliseconds in and out, so that no cut clicks.
            if t.on { t.g = (t.g + 0.01).min(1.0); } else { t.g -= 0.006; if t.g <= 0.0 { t.g = 0.0; break; } }
            let y = if close { w.at(t.pos) } else { w.sinc(t.pos, step_of as f32) }; t.pos += step_of; let mut k = t.g * gain.max(if t.on { 0.0 } else { 1e-9 }) * way.gain; if fade.0 > 0.0 { k *= ((tick - a) / fade.0).clamp(0.0, 1.0) as f32; } if fade.1 > 0.0 { k *= ((b - tick) / fade.1).clamp(0.0, 1.0) as f32; } s.out.l[i] += y[0] * k; s.out.r[i] += y[1] * k;
        } }
}

#[allow(clippy::too_many_arguments)]
fn track(t: &mut TrackNode, plan: &Plan, input: &Buf, n: usize, sr: f32, tempo: f32, beat: f64, playing: bool) {
    let Some(s) = t.state.as_mut() else { return }; let s = &mut **s; s.out.l[..n].fill(0.0); s.out.r[..n].fill(0.0); let mut any = false;
    for e in &mut t.edges {
        // Safety: a level is only worked on once everything it reads from is finished.
        let (l, r, live) = match e.from { From::Chan(i) => { let c = unsafe { &*plan.chans.0[i].get() }; let Some(x) = &c.state else { continue }; (&x.out.l, &x.out.r, x.busy) } From::Track(i) => { let c = unsafe { &*plan.tracks.0[i].get() }; let Some(x) = &c.state else { continue }; (&x.out.l, &x.out.r, x.quiet < 1) } From::Input => (&input.l, &input.r, true) };
        let Some(st) = &mut e.state else { continue }; st.g.to(e.gain, 512); if !live && e.delay == 0 { st.g.skip(n as u32); continue; } any |= live || e.delay > 0;
        if e.delay == 0 { if st.g.still() { let g = st.g.now; for i in 0..n { s.out.l[i] += l[i] * g; s.out.r[i] += r[i] * g; } } else { for i in 0..n { let g = st.g.next(); s.out.l[i] += l[i] * g; s.out.r[i] += r[i] * g; } } }
        else { let [a, b] = &mut st.line; for i in 0..n { let g = st.g.next(); a.put(l[i]); b.put(r[i]); s.out.l[i] += a.get(e.delay) * g; s.out.r[i] += b.get(e.delay) * g; } }
    }
    let (out_l, out_r) = (&mut s.out.l[..n], &mut s.out.r[..n]);
    let mut loud = any;
    // After ten seconds of nothing the effects may rest.
    if any { s.quiet = 0; } else { s.quiet = s.quiet.saturating_add(n as u32); if s.quiet > sr as u32 * 12 { return; } }
    for q in &mut t.slots {
        let Some(f) = &mut q.fx else { continue }; let f = &mut **f; f.unit.turn(); let wet = if q.on { q.wet.get(0) } else { 0.0 }; if f.first { f.first = false; f.wet.jump(wet); } else { f.wet.to(wet, 512); }
        if !q.on && f.wet.still() && f.lat == 0 { if !f.idle { f.idle = true; f.unit.dev.reset(); } continue; } f.idle = false;
        let side = q.side.and_then(|i| plan.tracks.0.get(i)).and_then(|c| unsafe { &*c.get() }.state.as_ref()).map(|x| [&x.out.l[..n], &x.out.r[..n]]);
        let cx = Ctx { sr, tempo, beat, playing, events: &[], side }; let full = f.wet.still() && f.wet.now >= 1.0;
        if full && f.lat == 0 { f.unit.dev.run(&cx, out_l, out_r); continue; }
        let mut dry = Buf::default(); for i in 0..n { f.dry[0].put(out_l[i]); f.dry[1].put(out_r[i]); dry.l[i] = f.dry[0].get(f.lat); dry.r[i] = f.dry[1].get(f.lat); }
        f.unit.dev.run(&cx, out_l, out_r); for i in 0..n { let w = f.wet.next(); out_l[i] = dry.l[i] + (out_l[i] - dry.l[i]) * w; out_r[i] = dry.r[i] + (out_r[i] - dry.r[i]) * w; }
    }
    let v = if t.on { t.strip.get(0) } else { 0.0 }; let (a, b) = pan(t.strip.get(1)); if s.first { s.first = false; s.vol[0].jump(a * v); s.vol[1].jump(b * v); s.width.jump(t.width); } else { s.vol[0].to(a * v, 512); s.vol[1].to(b * v, 512); s.width.to(t.width, 512); }
    let (mut pl, mut pr) = (0.0f32, 0.0f32); let plain = s.width.still() && s.width.now == 1.0; let mut bad = false;
    for i in 0..n { let (mut x, mut y) = (out_l[i], out_r[i]); if !plain { let w = s.width.next(); let m = (x + y) * 0.5; let d = (x - y) * 0.5 * w; x = m + d; y = m - d; } x *= s.vol[0].next(); y *= s.vol[1].next(); if !x.is_finite() || !y.is_finite() { x = 0.0; y = 0.0; bad = true; } out_l[i] = x; out_r[i] = y; pl = pl.max(x.abs()); pr = pr.max(y.abs()); }
    if bad { for q in &mut t.slots { if let Some(f) = &mut q.fx { f.unit.dev.reset(); } } }
    if pl.max(pr) > 1e-6 { loud = true; } if loud { s.quiet = 0; }
    t.meter.put(pl, pr);
}
