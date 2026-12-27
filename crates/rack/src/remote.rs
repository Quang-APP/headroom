//! The app's end of a plugin.
use crate::{child::*, plug::Param, shared::*};
use dsp::{AtomF, Ctx, Device, Ev, MAX};
use engine::build::{Host, Opened};
use song::{Id, Outside};
use std::{collections::HashMap, io::{BufRead, Write}, path::PathBuf, process::{Child, ChildStdin, Command, Stdio}, sync::{Arc, Condvar, Mutex, atomic::{AtomicBool, AtomicU32, Ordering::*}}, time::{Duration, Instant}};

/// One open plugin, seen from the app.
pub struct Link {
    pub id: Id, pub params: Mutex<Arc<Vec<Param>>>, pub values: Vec<AtomF>, pub face: bool, pub open: AtomicBool, /// Why it is no longer there.
    pub gone: Mutex<Option<String>>, map: Arc<Map>, say: Mutex<ChildStdin>, child: Mutex<Child>, answers: Mutex<HashMap<u32, Vec<u8>>>, bell: Condvar, n: AtomicU32, /// The knob touched last in the plugin's window, and how often one was.
    pub touched: AtomicU32, pub touches: AtomicU32, seen: AtomicU32, closing: AtomicBool,
}
impl Link {
    fn tell(&self, s: &Say) { if let Ok(mut v) = serde_json::to_vec(s) { v.push(b'\n'); let _ = self.say.lock().unwrap().write_all(&v); } }
    fn ask(&self, f: impl FnOnce(u32) -> Say, most: Duration) -> Option<Vec<u8>> { let n = self.n.fetch_add(1, Relaxed); self.tell(&f(n)); let end = Instant::now() + most; let mut a = self.answers.lock().unwrap(); loop { if let Some(v) = a.remove(&n) { return Some(v); } let now = Instant::now(); if now >= end || self.gone.lock().unwrap().is_some() { return None; } a = self.bell.wait_timeout(a, (end - now).min(Duration::from_millis(100))).unwrap().0; } }
    pub fn show(&self, title: &str, above: bool) { self.tell(&Say::Show { title: title.into(), above }); }
    pub fn hide(&self) { self.tell(&Say::Hide); }
    /// Everything the plugin remembers. Waits for it.
    pub fn save(&self) -> Option<Vec<u8>> { self.ask(Say::Save, Duration::from_secs(5)) }
    pub fn load(&self, state: Arc<Vec<u8>>) { self.tell(&Say::Load { state }); }
    pub fn text(&self, i: usize, v: f32) -> String { self.ask(|n| Say::Text { n, i: i as u32, v }, Duration::from_millis(300)).map(|v| String::from_utf8_lossy(&v).into()).unwrap_or_default() }
    /// Blocks it wasn't ready for in time.
    pub fn late(&self) -> u32 { self.map.late.load(Relaxed) }
    /// Something changed inside since the last look.
    pub fn edited(&self) -> bool { let e = self.map.edits.load(Relaxed); self.seen.swap(e, Relaxed) != e }
    /// Knobs turned in the plugin's window since the last look. Only one place may call this.
    pub fn turned(&self) { while let Some(t) = self.map.told() { if let Some(v) = self.values.get(t.i as usize) { v.set(t.v); self.touched.store(t.i, Relaxed); self.touches.fetch_add(1, Relaxed); } } }
    pub fn reason(&self) -> Option<String> { self.gone.lock().unwrap().clone() }
    /// Time to go. Doesn't wait.
    fn end(&self) { self.closing.store(true, Relaxed); self.tell(&Say::Quit); }
}
impl Drop for Link { fn drop(&mut self) { self.end(); let c = self.child.get_mut().unwrap(); let t = Instant::now(); while t.elapsed().as_millis() < 300 { if matches!(c.try_wait(), Ok(Some(_))) { return; } std::thread::sleep(Duration::from_millis(5)); } let _ = c.kill(); let _ = c.wait(); } }

/// All open plugins.
pub struct Rack { exe: PathBuf, links: Mutex<HashMap<Id, Arc<Link>>>, /// Files that come with the app, by the short name songs use for them.
    pub roots: Mutex<Vec<(String, PathBuf)>>, /// How long the sound may wait for a plugin. Without a limit for rendering.
    pub patient: AtomicBool }
impl Rack {
    pub fn new(exe: PathBuf) -> Arc<Rack> { Arc::new(Rack { exe, links: Default::default(), roots: Default::default(), patient: AtomicBool::new(false) }) }
    pub fn link(&self, id: Id) -> Option<Arc<Link>> { self.links.lock().unwrap().get(&id).cloned() }
    pub fn all(&self) -> Vec<Arc<Link>> { self.links.lock().unwrap().values().cloned().collect() }
    /// Forgets plugins the song no longer has.
    pub fn keep(&self, f: impl Fn(Id) -> bool) { let dead: Vec<_> = { let mut l = self.links.lock().unwrap(); let k: Vec<Id> = l.keys().copied().filter(|k| !f(*k)).collect(); k.iter().filter_map(|k| l.remove(k)).collect() }; if !dead.is_empty() { for d in &dead { d.end(); } std::thread::spawn(move || drop(dead)); } }
    pub fn real(&self, p: &str) -> PathBuf { if let Some(r) = p.strip_prefix("@/") { for (n, d) in self.roots.lock().unwrap().iter() { if let Some(r) = r.strip_prefix(n.as_str()) { return d.join(r.trim_start_matches('/')); } } } p.into() }
    pub fn start(&self, id: Id, o: &Outside, sr: f32) -> Result<(Arc<Link>, Remote), String> {
        let map = Arc::new(Map::make(sr).map_err(|e| e.to_string())?); let mut c = Command::new(&self.exe); c.arg("--plug").stdin(Stdio::piped()).stdout(Stdio::piped());
        // The Surge that comes with the app finds its sounds beside it.
        let real = self.real(&o.path); if let Some(d) = real.parent().map(|p| p.join("Surge data")).filter(|d| d.is_dir()) { c.env("SURGE_DATA_HOME", d); }
        #[cfg(windows)] { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
        let mut child = c.spawn().map_err(|e| e.to_string())?; let mut say = child.stdin.take().unwrap(); let out = child.stdout.take().unwrap();
        let mut v = serde_json::to_vec(&Say::Start { map: map.path.clone(), format: o.format.clone(), path: real, uid: o.uid.clone(), sr, state: o.state.clone() }).map_err(|e| e.to_string())?; v.push(b'\n'); let _ = say.write_all(&v);
        let (tx, rx) = std::sync::mpsc::channel::<Result<(Vec<Param>, Vec<f32>, u32, bool), String>>(); let slot: Arc<std::sync::OnceLock<std::sync::Weak<Link>>> = Default::default(); let (s2, m2) = (slot.clone(), map.clone());
        std::thread::spawn(move || { let mut r = std::io::BufReader::new(out); let mut l = String::new(); let mut tx = Some(tx);
            loop { l.clear(); if !matches!(r.read_line(&mut l), Ok(n) if n > 0) { break; } let Ok(a) = serde_json::from_str::<Answer>(&l) else { continue };
                match a { Answer::Ready { params, values, latency, face } => { if let Some(t) = tx.take() { let _ = t.send(Ok((params, values, latency, face))); } } Answer::Failed(e) => { if let Some(t) = tx.take() { let _ = t.send(Err(e)); } }
                    a => { let t = Instant::now(); while s2.get().is_none() && t.elapsed().as_secs() < 5 { std::thread::sleep(Duration::from_millis(2)); } let Some(k) = s2.get().and_then(|w| w.upgrade()) else { break };
                        match a { Answer::Saved { n, state } => { k.answers.lock().unwrap().insert(n, state.to_vec()); k.bell.notify_all(); } Answer::Text { n, text } => { k.answers.lock().unwrap().insert(n, text.into_bytes()); k.bell.notify_all(); } Answer::Open(o) => k.open.store(o, Relaxed), Answer::Values(v) => for (a, b) in k.values.iter().zip(v) { a.set(b); }, Answer::Params(p) => *k.params.lock().unwrap() = Arc::new(p), _ => {} } } } }
            m2.state.store(GONE, SeqCst); if let Some(t) = tx.take() { let _ = t.send(Err("It crashed while being opened.".into())); }
            if let Some(k) = s2.get().and_then(|w| w.upgrade()) { if !k.closing.load(Relaxed) { *k.gone.lock().unwrap() = Some("It crashed. The song is safe.".into()); } k.open.store(false, Relaxed); k.bell.notify_all(); std::thread::sleep(Duration::from_millis(200)); let _ = k.child.lock().unwrap().try_wait(); } });
        let r = rx.recv_timeout(Duration::from_secs(40)).unwrap_or(Err("It took too long to open.".into())); let (params, values, _, face) = match r { Ok(x) => x, Err(e) => { let _ = child.kill(); let _ = child.wait(); return Err(e); } };
        let link = Arc::new(Link { id, values: values.into_iter().map(AtomF::new).collect(), params: Mutex::new(Arc::new(params)), face, open: false.into(), gone: Mutex::new(None), map: map.clone(), say: Mutex::new(say), child: Mutex::new(child), answers: Default::default(), bell: Condvar::new(), n: 1.into(), touched: 0.into(), touches: 0.into(), seen: 0.into(), closing: false.into() }); let _ = slot.set(Arc::downgrade(&link));
        Ok((link.clone(), Remote { map, turns: Vec::with_capacity(EVENTS), missed: 0, owed: None, patient: self.patient.load(Relaxed) }))
    }
}
impl Host for Rack { fn open(&self, id: Id, o: &Outside, sr: f32) -> Result<Opened, String> { let (l, r) = self.start(id, o, sr)?; let knobs = l.values.len(); let old = self.links.lock().unwrap().insert(id, l); if let Some(o) = old { std::thread::spawn(move || drop(o)); } Ok(Opened { dev: Box::new(r), knobs }) } }

/// The plugin as the sound thread sees it.
pub struct Remote { map: Arc<Map>, turns: Vec<Turn>, missed: u32, owed: Option<u32>, patient: bool }
impl Device for Remote {
    fn set(&mut self, i: usize, v: f32) { let t = Turn { i: i as u32, v }; if let Some(x) = self.turns.iter_mut().find(|x| x.i == t.i) { x.v = v; } else if self.turns.len() < EVENTS { self.turns.push(t); } }
    fn run(&mut self, c: &Ctx, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX); let quiet = |l: &mut [f32], r: &mut [f32]| { l.fill(0.0); r.fill(0.0); }; if self.map.state.load(Relaxed) != READY { return quiet(l, r); }
        // It is still busy with an earlier block: leave it alone until it is back.
        if let Some(o) = self.owed { if self.map.done.load(Acquire) != o { self.missed += 1; return quiet(l, r); } self.owed = None; }
        let b = unsafe { self.map.block() }; b.frames = n as u32; b.playing = c.playing as u32; b.tempo = c.tempo; b.beat = c.beat;
        let mut k = 0; for e in c.events { if k >= EVENTS { break; } let mut x = Note { at: e.at, ..Default::default() }; match e.ev { Ev::On { id, key, vel, pan, fine } => { x.what = ON; x.id = id; x.key = key as i32; x.a = vel; x.b = pan; x.c = fine; } Ev::Off { id } => { x.what = OFF; x.id = id; } Ev::Slide { key, secs } => { x.what = SLIDE; x.key = key as i32; x.a = secs; } Ev::Bend(v) => { x.what = BEND; x.a = v; } Ev::Wheel(v) => { x.what = WHEEL; x.a = v; } Ev::Stop => x.what = STOP, Ev::Panic => x.what = PANIC } b.note[k] = x; k += 1; } b.events = k as u32;
        for (o, t) in b.turn.iter_mut().zip(&self.turns) { *o = *t; } b.turns = self.turns.len() as u32; self.turns.clear();
        b.sound[0][..n].copy_from_slice(&l[..n]); b.sound[1][..n].copy_from_slice(&r[..n]); b.side = 0; if let Some(s) = c.side { b.side = 1; b.beside[0][..n].copy_from_slice(&s[0][..n]); b.beside[1][..n].copy_from_slice(&s[1][..n]); }
        let q = self.map.go(); let most = if self.patient { Duration::from_secs(10) } else { Duration::from_micros((n as f64 / c.sr as f64 * 3e6) as u64).max(Duration::from_millis(4)) };
        if self.map.back(q, most) { let b = unsafe { self.map.block() }; l[..n].copy_from_slice(&b.sound[0][..n]); r[..n].copy_from_slice(&b.sound[1][..n]); } else { self.owed = Some(q); self.map.late.fetch_add(1, Relaxed); quiet(l, r); }
    }
    fn reset(&mut self) { self.map.reset.fetch_add(1, Relaxed); }
    fn latency(&self) -> usize { self.map.latency.load(Relaxed) as usize }
}
