//! Notes from a keyboard on a cable. They go straight to the sound thread, without waiting for the screen.
use rtrb::Producer;
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}};
pub type Short = (u8, u8, u8);
pub struct Midi { names: Arc<Mutex<Vec<String>>>, stop: Arc<AtomicBool>, #[cfg(windows)] _line: sys::Line }
impl Midi { pub fn names(&self) -> Vec<String> { self.names.lock().unwrap().clone() } }
impl Drop for Midi { fn drop(&mut self) { self.stop.store(true, Relaxed); } }

#[cfg(target_os = "linux")]
mod sys {
    use super::*; use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" { fn hr_midi_open(name: *const c_char) -> *mut c_void; fn hr_midi_wait(h: *mut c_void, ms: c_int, cb: extern "C" fn(*mut c_void, u8, u8, u8), user: *mut c_void) -> c_int; fn hr_midi_names(h: *mut c_void, out: *mut c_char, n: c_int); fn hr_midi_close(h: *mut c_void); }
    extern "C" fn heard(u: *mut c_void, a: u8, b: u8, c: u8) { let to = unsafe { &mut *(u as *mut Producer<Short>) }; let _ = to.push((a, b, c)); }
    impl Midi {
        pub fn open(mut to: Producer<Short>) -> Midi {
            let m = Midi { names: Default::default(), stop: Default::default() }; let (names, stop) = (m.names.clone(), m.stop.clone());
            let _ = std::thread::Builder::new().name("keyboards".into()).spawn(move || { desk::hurry(128, 48000); while !stop.load(Relaxed) {
                let h = unsafe { hr_midi_open(c"Headroom".as_ptr()) }; if h.is_null() { std::thread::sleep(std::time::Duration::from_secs(5)); continue; }
                while !stop.load(Relaxed) { let mut b = [0u8; 1024]; unsafe { hr_midi_names(h, b.as_mut_ptr() as _, 1024); } let s = String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]).into_owned(); let v: Vec<String> = s.lines().map(Into::into).collect(); { let mut n = names.lock().unwrap(); if *n != v { *n = v; } } if unsafe { hr_midi_wait(h, 250, heard, &mut to as *mut _ as _) } == 0 { break; } }
                unsafe { hr_midi_close(h); } names.lock().unwrap().clear(); } }); m
        }
    }
}
#[cfg(windows)]
pub mod sys {
    use super::*; use ::windows::Win32::Media::{Audio::*, MM_MIM_DATA}; use std::collections::BTreeMap;
    /// Every keyboard has its own thread of the system's, so they take turns at the way in.
    pub struct Line { to: Arc<Mutex<Producer<Short>>> }
    extern "system" fn heard(_: HMIDIIN, msg: u32, user: usize, a: usize, _: usize) { if msg == MM_MIM_DATA { let to = unsafe { &*(user as *const Mutex<Producer<Short>>) }; if let Ok(mut t) = to.lock() { let _ = t.push((a as u8, (a >> 8) as u8 & 127, (a >> 16) as u8 & 127)); } } }
    impl Midi {
        pub fn open(to: Producer<Short>) -> Midi {
            let to = Arc::new(Mutex::new(to)); let m = Midi { names: Default::default(), stop: Default::default(), _line: Line { to: to.clone() } }; let (names, stop) = (m.names.clone(), m.stop.clone());
            let _ = std::thread::Builder::new().name("keyboards".into()).spawn(move || { let mut open: BTreeMap<String, usize> = BTreeMap::new(); while !stop.load(Relaxed) { unsafe {
                // What is there now, by name; two of a kind get a number.
                let mut now: Vec<(String, u32)> = vec![]; for i in 0..midiInGetNumDevs() { let mut c = MIDIINCAPSW::default(); if midiInGetDevCapsW(i as usize, &mut c, size_of::<MIDIINCAPSW>() as u32) != 0 { continue; } let s = c.szPname; let n = String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]); let mut k = n.clone(); let mut j = 2; while now.iter().any(|x| x.0 == k) { k = format!("{n} {j}"); j += 1; } now.push((k, i)); }
                let gone: Vec<String> = open.keys().filter(|k| !now.iter().any(|n| n.0 == **k)).cloned().collect(); for g in gone { let h = HMIDIIN(open.remove(&g).unwrap() as _); let _ = midiInReset(h); let _ = midiInClose(h); }
                for (n, i) in &now { if open.contains_key(n) { continue; } let mut h = HMIDIIN::default(); if midiInOpen(&mut h, *i, Some(heard as *const () as usize), Some(Arc::as_ptr(&to) as usize), CALLBACK_FUNCTION) == 0 { midiInStart(h); open.insert(n.clone(), h.0 as usize); } }
                { let v: Vec<String> = open.keys().cloned().collect(); let mut n = names.lock().unwrap(); if *n != v { *n = v; } } }
                for _ in 0..8 { if stop.load(Relaxed) { break; } std::thread::sleep(std::time::Duration::from_millis(250)); } }
                for h in open.into_values() { unsafe { let _ = midiInReset(HMIDIIN(h as _)); let _ = midiInClose(HMIDIIN(h as _)); } } drop(to); }); m
        }
    }
    impl Drop for Line { fn drop(&mut self) { let _ = &self.to; } }
}
