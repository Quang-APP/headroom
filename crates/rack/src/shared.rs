//! What the app and a plugin's own process share: one block of memory and a way to wake each other.
use dsp::{AtomF, MAX};
use std::{cell::UnsafeCell, path::{Path, PathBuf}, sync::atomic::{AtomicU32, Ordering::*}, time::{Duration, Instant}};

pub const MAGIC: u32 = 0x4852_4d31;
pub const EVENTS: usize = 1024;
pub const BACK: usize = 1024;
#[repr(C)] #[derive(Clone, Copy, Default, Debug)]
pub struct Note { pub at: u32, pub what: u32, pub id: u32, pub key: i32, pub a: f32, pub b: f32, pub c: f32 }
pub const ON: u32 = 0; pub const OFF: u32 = 1; pub const SLIDE: u32 = 2; pub const BEND: u32 = 3; pub const WHEEL: u32 = 4; pub const STOP: u32 = 5; pub const PANIC: u32 = 6;
#[repr(C)] #[derive(Clone, Copy, Default, Debug)]
pub struct Turn { pub i: u32, pub v: f32 }

pub const STARTING: u32 = 0; pub const READY: u32 = 1; pub const GONE: u32 = 2;

/// Written by one side while the other waits, so no lock is needed inside.
#[repr(C)]
pub struct Block { pub frames: u32, pub events: u32, pub turns: u32, pub playing: u32, pub side: u32, pub tempo: f32, pub beat: f64, pub note: [Note; EVENTS], pub turn: [Turn; EVENTS], pub sound: [[f32; MAX]; 2], pub beside: [[f32; MAX]; 2] }
#[repr(C)]
pub struct Shared {
    pub magic: AtomicU32, pub state: AtomicU32, pub sr: AtomF, pub latency: AtomicU32,
    /// The round the app wants, and the last one the plugin finished.
    pub ask: AtomicU32, pub done: AtomicU32, pub asleep: AtomicU32, pub waiting: AtomicU32,
    pub reset: AtomicU32, pub bypass: AtomicU32,
    /// Knobs turned in the plugin's own window.
    pub back_in: AtomicU32, pub back_out: AtomicU32, pub back: [UnsafeCell<Turn>; BACK],
    /// Goes up whenever something in the plugin changed that a saved song should know.
    pub edits: AtomicU32, pub late: AtomicU32,
    pub block: UnsafeCell<Block>,
}
unsafe impl Sync for Shared {} unsafe impl Send for Shared {}

pub struct Map { p: *mut Shared, len: usize, pub path: PathBuf, own: bool, wake: Wake }
unsafe impl Send for Map {} unsafe impl Sync for Map {}
impl std::ops::Deref for Map { type Target = Shared; fn deref(&self) -> &Shared { unsafe { &*self.p } } }

#[cfg(target_os = "linux")]
mod sys {
    use super::*;
    pub struct Wake;
    impl Wake {
        pub fn new(_: &Path) -> Wake { Wake }
        /// Sleeps while the number is still `old`.
        pub fn sleep(&self, a: &AtomicU32, old: u32, most: Duration, _: bool) { let t = libc::timespec { tv_sec: most.as_secs() as i64, tv_nsec: most.subsec_nanos() as i64 }; unsafe { libc::syscall(libc::SYS_futex, a.as_ptr(), libc::FUTEX_WAIT, old, &t, 0, 0); } }
        pub fn wake(&self, a: &AtomicU32, _: bool) { unsafe { libc::syscall(libc::SYS_futex, a.as_ptr(), libc::FUTEX_WAKE, 1, 0, 0, 0); } }
    }
    pub fn map(p: &Path, len: usize, make: bool) -> std::io::Result<*mut Shared> {
        use std::os::fd::AsRawFd;
        let f = std::fs::OpenOptions::new().read(true).write(true).create_new(make).open(p)?; if make { f.set_len(len as u64)?; }
        let m = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED | libc::MAP_POPULATE, f.as_raw_fd(), 0) };
        if m == libc::MAP_FAILED { return Err(std::io::Error::last_os_error()); } unsafe { libc::mlock(m, len); } Ok(m as *mut Shared)
    }
    pub fn unmap(p: *mut Shared, len: usize) { unsafe { libc::munmap(p as *mut _, len); } }
    pub fn dir() -> PathBuf { PathBuf::from("/dev/shm") }
}
#[cfg(windows)]
mod sys {
    use super::*;
    use windows_sys::Win32::{Foundation::*, System::{Memory::*, Threading::*}};
    use std::os::windows::io::AsRawHandle;
    /// Events with names both sides can work out from the name of the file.
    pub struct Wake { go: HANDLE, done: HANDLE }
    unsafe impl Send for Wake {} unsafe impl Sync for Wake {}
    impl Wake {
        pub fn new(p: &Path) -> Wake { let n = p.file_name().unwrap_or_default().to_string_lossy().to_string(); let ev = |s: &str| { let w: Vec<u16> = format!("Local\\{n}-{s}").encode_utf16().chain([0]).collect(); unsafe { CreateEventW(std::ptr::null(), 0, 0, w.as_ptr()) } }; Wake { go: ev("go"), done: ev("done") } }
        pub fn sleep(&self, a: &AtomicU32, old: u32, most: Duration, go: bool) { if a.load(SeqCst) == old { unsafe { WaitForSingleObject(if go { self.go } else { self.done }, most.as_millis().max(1) as u32); } } }
        pub fn wake(&self, _: &AtomicU32, go: bool) { unsafe { SetEvent(if go { self.go } else { self.done }); } }
    }
    impl Drop for Wake { fn drop(&mut self) { unsafe { CloseHandle(self.go); CloseHandle(self.done); } } }
    pub fn map(p: &Path, len: usize, make: bool) -> std::io::Result<*mut Shared> {
        let f = std::fs::OpenOptions::new().read(true).write(true).create_new(make).open(p)?; if make { f.set_len(len as u64)?; }
        unsafe { let h = CreateFileMappingW(f.as_raw_handle() as HANDLE, std::ptr::null(), PAGE_READWRITE, 0, len as u32, std::ptr::null()); if h.is_null() { return Err(std::io::Error::last_os_error()); }
            let m = MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, len); CloseHandle(h); if m.Value.is_null() { return Err(std::io::Error::last_os_error()); } Ok(m.Value as *mut Shared) }
    }
    pub fn unmap(p: *mut Shared, _: usize) { unsafe { UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: p as *mut _ }); } }
    pub fn dir() -> PathBuf { std::env::temp_dir() }
}
use sys::Wake;

impl Map {
    pub fn make(sr: f32) -> std::io::Result<Map> {
        static N: AtomicU32 = AtomicU32::new(0); let len = size_of::<Shared>();
        for _ in 0..100 { let path = sys::dir().join(format!("headroom-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
            match sys::map(&path, len, true) { Ok(p) => { let m = Map { p, len, wake: Wake::new(&path), path, own: true }; m.sr.set(sr); m.magic.store(MAGIC, SeqCst); return Ok(m); } Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {} Err(e) => return Err(e) } }
        Err(std::io::Error::other("no room for shared memory"))
    }
    pub fn open(path: &Path) -> std::io::Result<Map> { let p = sys::map(path, size_of::<Shared>(), false)?; let m = Map { p, len: size_of::<Shared>(), wake: Wake::new(path), path: path.into(), own: false }; if m.magic.load(SeqCst) != MAGIC { return Err(std::io::Error::other("not ours")); } Ok(m) }
    /// Only for the side whose turn it is.
    #[allow(clippy::mut_from_ref)] pub unsafe fn block(&self) -> &mut Block { unsafe { &mut *self.block.get() } }
    /// Once both sides have it open the name can go, so that nothing stays behind after a crash.
    pub fn forget_name(&self) { let _ = std::fs::remove_file(&self.path); }

    /// The app's side: the block is written, let the plugin work on it.
    pub fn go(&self) -> u32 { let n = self.ask.load(Relaxed).wrapping_add(1); self.ask.store(n, SeqCst); if self.asleep.load(SeqCst) != 0 { self.wake.wake(&self.ask, true); } n }
    /// Waits for the plugin. False when it took too long.
    pub fn back(&self, n: u32, most: Duration) -> bool {
        let end=Instant::now()+most;
        for i in 0..400 { if self.done.load(Acquire)==n{return true;} if i&31==0&&Instant::now()>=end{return false;} std::hint::spin_loop(); }
        loop { let d = self.done.load(SeqCst); if d == n { return true; } let now = Instant::now(); if now >= end || self.state.load(Relaxed) == GONE { return false; } self.waiting.store(1, SeqCst); if self.done.load(SeqCst) == d { self.wake.sleep(&self.done, d, end - now, false); } self.waiting.store(0, SeqCst); }
    }
    /// The plugin's side: waits for the next round.
    pub fn next(&self, last: u32, most: Duration) -> Option<u32> {
        for _ in 0..200 { let n = self.ask.load(Acquire); if n != last { return Some(n); } std::hint::spin_loop(); }
        self.asleep.store(1, SeqCst); if self.ask.load(SeqCst) == last { self.wake.sleep(&self.ask, last, most, true); } self.asleep.store(0, SeqCst);
        let n = self.ask.load(SeqCst); (n != last).then_some(n)
    }
    pub fn finish(&self, n: u32) { self.done.store(n, SeqCst); if self.waiting.load(SeqCst) != 0 { self.wake.wake(&self.done, false); } }
    pub fn tell(&self, i: u32, v: f32) { let a = self.back_in.load(Relaxed); if a.wrapping_sub(self.back_out.load(Acquire)) as usize >= BACK { return; } unsafe { *self.back[a as usize % BACK].get() = Turn { i, v }; } self.back_in.store(a.wrapping_add(1), Release); }
    pub fn told(&self) -> Option<Turn> { let o = self.back_out.load(Relaxed); if o == self.back_in.load(Acquire) { return None; } let t = unsafe { *self.back[o as usize % BACK].get() }; self.back_out.store(o.wrapping_add(1), Release); Some(t) }
}
impl Drop for Map { fn drop(&mut self) { if self.own { self.forget_name(); } sys::unmap(self.p, self.len); } }
