//! What every kind of plugin looks like from inside its own process.
use crate::shared::*;
use dsp::{AtomF, MAX};
use serde::{Deserialize, Serialize};
use std::{sync::{Mutex, atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*}}, time::{Duration, Instant}};

/// A knob of a plugin. Values run from 0 to 1.
#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
pub struct Param { pub name: String, #[serde(default)] pub group: String, pub def: f32, /// 0 for a knob that glides.
    #[serde(default)] pub steps: u32, #[serde(default)] pub hidden: bool }

/// The side that lives on the main thread.
pub trait Plug {
    fn params(&self) -> Vec<Param>;
    fn value(&self, i: usize) -> f32;
    fn text(&self, i: usize, v: f32) -> String;
    fn save(&mut self) -> Vec<u8>;
    fn load(&mut self, b: &[u8]) -> bool;
    fn latency(&self) -> u32;
    fn has_face(&self) -> bool;
    /// Puts the plugin's own controls into a window and says how big they are.
    fn face_open(&mut self, parent: u64, scale: f32) -> Option<(u32, u32)>;
    fn face_close(&mut self);
    fn face_can_resize(&self) -> bool;
    /// The size the plugin takes when offered this one.
    fn face_size(&mut self, w: u32, h: u32) -> (u32, u32);
    /// Often, on the main thread.
    fn idle(&mut self, b: &Bench);
    fn on_fd(&mut self, who: usize, fd: i32, flags: u32);
    fn on_timer(&mut self, who: usize, id: u32);
    /// Turned off and on again with the sound held.
    fn restart(&mut self);
}
/// The side that lives on the sound thread.
pub trait Sound: Send { fn run(&mut self, b: &mut Block, m: &Map); fn reset(&mut self); fn start(&mut self) {} fn stop(&mut self) {} }

/// Things a plugin asks its host for. There is one plugin in a process, so there is one of these.
pub struct Bench {
    pub fds: Mutex<Vec<(i32, u32, usize)>>, pub timers: Mutex<Vec<Timer>>, next: AtomicU32,
    pub callback: AtomicBool, pub restart: AtomicBool, pub closed: AtomicBool, pub edited: AtomicBool, pub latency: AtomicBool, pub rescan: AtomicBool, pub values: AtomicBool, pub resize: AtomicU64,
    /// 0 plays, 1 wants quiet, 2 is quiet.
    pub hold: AtomicU32,
    /// Knob values that came with the sound and still have to reach the plugin's window.
    pub shown: std::sync::OnceLock<Vec<(AtomF, AtomicBool)>>,
}
pub struct Timer { pub id: u32, pub every: Duration, pub at: Instant, pub who: usize }
pub static BENCH: Bench = Bench { fds: Mutex::new(vec![]), timers: Mutex::new(vec![]), next: AtomicU32::new(1), callback: AtomicBool::new(false), restart: AtomicBool::new(false), closed: AtomicBool::new(false), edited: AtomicBool::new(false), latency: AtomicBool::new(false), rescan: AtomicBool::new(false), values: AtomicBool::new(false), resize: AtomicU64::new(0), hold: AtomicU32::new(0), shown: std::sync::OnceLock::new() };
impl Bench {
    pub fn timer(&self, every: u64, who: usize) -> u32 { let id = self.next.fetch_add(1, Relaxed); let every = Duration::from_millis(every.max(5)); self.timers.lock().unwrap().push(Timer { id, every, at: Instant::now() + every, who }); id }
    pub fn show(&self, i: usize, v: f32) { if let Some(s) = self.shown.get().and_then(|s| s.get(i)) { s.0.set(v); s.1.store(true, Release); } }
}
thread_local! { pub static ON_SOUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

#[derive(Clone, Copy, Debug)]
pub enum Act { On { id: i32, key: i16, vel: f32 }, Off { id: i32, key: i16 }, Choke { id: i32, key: i16 }, Tune { id: i32, key: i16, semis: f32 }, Pan { id: i32, key: i16, pan: f32 }, Bend(f32), Wheel(f32) }
#[derive(Clone, Copy, Default)] struct Voice { id: u32, key: i32, on: bool, fine: f32, from: f32, to: f32, left: f32, len: f32, told: f32, age: u32 }
/// Keeps track of the notes a plugin holds, and glides them the way slide notes want it.
pub struct Voices { v: [Voice; 128], bend: f32, own_bend: bool, tick: u32 }
impl Voices {
    pub fn new(own_bend: bool) -> Voices { Voices { v: [Voice::default(); 128], bend: 0.0, own_bend, tick: 0 } }
    pub fn clear(&mut self) { self.v.fill(Voice::default()); }
    pub fn work(&mut self, b: &Block, sr: f32, mut out: impl FnMut(u32, Act)) {
        let n = b.frames.min(MAX as u32); let mut e = 0; let mut at = 0u32;
        while at <= n {
            while e < b.events as usize && b.note[e].at <= at || e < b.events as usize && at >= n { let x = b.note[e]; e += 1; self.hear(x, sr, at.min(n.saturating_sub(1)), &mut out); }
            if at >= n { break; }
            let mut to = n; if self.v.iter().any(|v| v.on && v.left > 0.0) { to = to.min(at + 32); } if e < b.events as usize { to = to.min(b.note[e].at.max(at + 1)); }
            let d = (to - at) as f32;
            for v in self.v.iter_mut().filter(|v| v.on && v.left > 0.0) { v.left = (v.left - d).max(0.0); let s = v.from + (v.to - v.from) * (1.0 - v.left / v.len); v.told = s; let bend = if self.own_bend { 0.0 } else { self.bend }; out(at, Act::Tune { id: v.id as i32, key: v.key as i16, semis: s + v.fine + bend }); }
            at = to;
        }
    }
    fn hear(&mut self, x: Note, sr: f32, at: u32, out: &mut impl FnMut(u32, Act)) {
        self.tick += 1; let bend = if self.own_bend { 0.0 } else { self.bend };
        match x.what {
            ON => { let i = self.v.iter().position(|v| !v.on).unwrap_or_else(|| self.v.iter().enumerate().min_by_key(|v| v.1.age).unwrap().0);
                if self.v[i].on { out(at, Act::Off { id: self.v[i].id as i32, key: self.v[i].key as i16 }); }
                self.v[i] = Voice { id: x.id, key: x.key, on: true, fine: x.c, age: self.tick, ..Default::default() }; out(at, Act::On { id: x.id as i32, key: x.key as i16, vel: x.a });
                if x.c + bend != 0.0 { out(at, Act::Tune { id: x.id as i32, key: x.key as i16, semis: x.c + bend }); } if x.b != 0.0 { out(at, Act::Pan { id: x.id as i32, key: x.key as i16, pan: x.b }); } }
            OFF => if let Some(v) = self.v.iter_mut().find(|v| v.on && v.id == x.id) { v.on = false; out(at, Act::Off { id: v.id as i32, key: v.key as i16 }); }
            SLIDE => for v in self.v.iter_mut().filter(|v| v.on) { v.from = v.told; v.to = (x.key - v.key) as f32; v.len = (x.a * sr).max(1.0); v.left = v.len; }
            BEND => { self.bend = x.a; if self.own_bend { out(at, Act::Bend(x.a)); } else { for v in self.v.iter().filter(|v| v.on) { out(at, Act::Tune { id: v.id as i32, key: v.key as i16, semis: v.told + v.fine + x.a }); } } }
            WHEEL => out(at, Act::Wheel(x.a)),
            STOP => for v in self.v.iter_mut().filter(|v| v.on) { v.on = false; out(at, Act::Off { id: v.id as i32, key: v.key as i16 }); }
            _ => for v in self.v.iter_mut() { if v.on { v.on = false; out(at, Act::Choke { id: v.id as i32, key: v.key as i16 }); } }
        }
    }
}

/// Which plugin a file holds.
#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
pub struct Found { pub format: String, pub path: String, pub uid: String, pub name: String, #[serde(default)] pub maker: String, #[serde(default)] pub version: String, #[serde(default)] pub instrument: bool, #[serde(default)] pub kinds: String, /// One line on what it does.
    #[serde(default)] pub help: String, /// Its place in a big collection, and whether its maker says to start there.
    #[serde(default)] pub group: String, #[serde(default)] pub good: bool }

pub fn text(p: *const std::ffi::c_char) -> String { if p.is_null() { return String::new(); } unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().trim().to_string() }
