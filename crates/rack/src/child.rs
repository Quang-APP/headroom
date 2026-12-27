//! The process a plugin lives in. When it crashes, only this goes.
use crate::{plug::*, shared::*, window::*};
use dsp::AtomF;
use serde::{Deserialize, Serialize};
use std::{io::{BufRead, Write}, path::PathBuf, sync::{Arc, atomic::{AtomicU64, Ordering::*}, mpsc}, time::{Duration, Instant}};

#[derive(Serialize, Deserialize, Debug)] #[serde(rename_all = "lowercase")]
pub enum Say { Start { map: PathBuf, format: String, path: PathBuf, uid: String, sr: f32, #[serde(with = "song::b64")] state: Arc<Vec<u8>> }, Show { title: String, above: bool }, Hide, Save(u32), #[allow(dead_code)] Load { #[serde(with = "song::b64")] state: Arc<Vec<u8>> }, Text { n: u32, i: u32, v: f32 }, Quit }
#[derive(Serialize, Deserialize, Debug)] #[serde(rename_all = "lowercase")]
pub enum Answer { Ready { params: Vec<Param>, values: Vec<f32>, latency: u32, face: bool }, Failed(String), Saved { n: u32, #[serde(with = "song::b64")] state: Arc<Vec<u8>> }, Text { n: u32, text: String }, Open(bool), Latency(u32), Values(Vec<f32>), Params(Vec<Param>), Found(Vec<Found>) }

static MAIN: AtomicU64 = AtomicU64::new(0);
fn me() -> u64 { thread_local! { static T: u8 = const { 0 }; } T.with(|t| t as *const u8 as u64) }
pub fn on_main() -> bool { MAIN.load(Relaxed) == me() }

/// The way back to the app. What plugins print goes elsewhere, so it can't get mixed in.
struct Out(std::fs::File);
impl Out {
    #[cfg(unix)] fn take() -> Out { use std::os::fd::FromRawFd; unsafe { let k = libc::fcntl(1, libc::F_DUPFD_CLOEXEC, 10); libc::dup2(2, 1); Out(std::fs::File::from_raw_fd(k)) } }
    #[cfg(windows)] fn take() -> Out { use std::os::windows::io::FromRawHandle; use windows_sys::Win32::System::Console::*; unsafe { let h = GetStdHandle(STD_OUTPUT_HANDLE); SetStdHandle(STD_OUTPUT_HANDLE, GetStdHandle(STD_ERROR_HANDLE)); Out(std::fs::File::from_raw_handle(h as _)) } }
    fn say(&mut self, a: &Answer) { let mut s = serde_json::to_vec(a).unwrap_or_default(); s.push(b'\n'); if self.0.write_all(&s).is_err() { quit(); } }
}
fn quit() -> ! { #[cfg(unix)] unsafe { libc::_exit(0) } #[cfg(windows)] std::process::exit(0) }

/// `--look <file>`: says which plugins a file holds.
pub fn look(p: &std::path::Path) -> ! {
    MAIN.store(me(), Relaxed); let mut o = Out::take(); let r = if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("clap")) { crate::clap::open_lib(p).map(|l| { let f = l.list(p); std::mem::forget(l); f }) } else { crate::vst::open_lib(p).map(|l| { let f = l.list(p); std::mem::forget(l); f }) };
    o.say(&match r { Ok(f) => Answer::Found(f), Err(e) => Answer::Failed(e) }); quit()
}

fn sound(map: Arc<Map>, mut s: Box<dyn Sound>, up: mpsc::Sender<()>) {
    ON_SOUND.set(true); let mut last = 0; let mut resets = 0; calm();
    // The first blocks of a plugin are slow, so they are over before anyone listens.
    { let mut b: Box<Block> = unsafe { Box::new(std::mem::zeroed()) }; b.frames = 64; b.tempo = 120.0; s.start(); for _ in 0..8 { s.run(&mut b, &map); b.sound = [[0.0; dsp::MAX]; 2]; } let _ = up.send(()); }
    let mut fast = false; let mut quiet = Instant::now();
    loop {
        if BENCH.hold.load(Acquire) == 1 { s.stop(); BENCH.hold.store(2, Release); }
        let Some(n) = map.next(last, Duration::from_millis(50)) else { if quiet.elapsed().as_secs() > 5 && unsafe { gone() } { quit(); } continue }; last = n; quiet = Instant::now();
        let b = unsafe { map.block() }; b.frames = b.frames.min(dsp::MAX as u32); b.events = b.events.min(EVENTS as u32); b.turns = b.turns.min(EVENTS as u32);
        if !fast { fast = true; desk::hurry(b.frames, map.sr.get() as u32); }
        if BENCH.hold.load(Acquire) != 0 { let f = b.frames as usize; b.sound[0][..f].fill(0.0); b.sound[1][..f].fill(0.0); map.finish(n); continue; }
        s.start(); let r = map.reset.load(Relaxed); if r != resets { resets = r; s.reset(); }
        calm(); s.run(b, &map); let f = b.frames as usize; for c in &mut b.sound { for x in &mut c[..f] { if !x.is_finite() { *x = 0.0; } else { *x = x.clamp(-64.0, 64.0); } } } map.finish(n);
    }
}
/// The app is no longer there.
unsafe fn gone() -> bool { #[cfg(unix)] { unsafe { libc::getppid() == 1 } } #[cfg(windows)] { false } }
fn calm() { #[cfg(target_arch = "x86_64")] #[allow(deprecated)] unsafe { use std::arch::x86_64::*; _mm_setcsr(_mm_getcsr() | 0x8040); } }

/// `--plug`: hosts one plugin, told what to do through its input.
pub fn run() -> ! {
    MAIN.store(me(), Relaxed); let mut o = Out::take();
    // No PR_SET_PDEATHSIG here: it follows the thread that started this process, not the app. When the app goes, stdin closes.
    let mut input = std::io::BufReader::new(std::io::stdin()); let mut line = String::new(); let _ = input.read_line(&mut line);
    let Ok(Say::Start { map, format, path, uid, sr, state }) = serde_json::from_str(&line) else { o.say(&Answer::Failed("not asked for anything".into())); quit() };
    let map = match Map::open(&map) { Ok(m) => Arc::new(m), Err(e) => { o.say(&Answer::Failed(e.to_string())); quit() } }; map.forget_name();
    #[cfg(windows)] unsafe { windows_sys::Win32::System::Ole::OleInitialize(std::ptr::null()); let _ = windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
    let r: Result<(Box<dyn Plug>, Box<dyn Sound>), String> = if format == "clap" { crate::clap::open(&path, &uid, sr, &map).map(|(a, b)| (Box::new(a) as _, Box::new(b) as _)) } else { crate::vst::open(&path, &uid, sr).map(|(a, b)| (Box::new(a) as _, Box::new(b) as _)) };
    let (mut p, s) = match r { Ok(x) => x, Err(e) => { o.say(&Answer::Failed(e)); quit() } };
    if !state.is_empty() { p.load(&state); }
    let params = p.params(); let _ = BENCH.shown.set((0..params.len()).map(|_| (AtomF::new(0.0), false.into())).collect()); let n = params.len();
    let mut latency = p.latency(); map.latency.store(latency, Relaxed); BENCH.edited.store(false, Relaxed); BENCH.restart.store(false, Relaxed);
    { let m = map.clone(); let (tx, rx) = mpsc::channel(); std::thread::Builder::new().name("sound".into()).stack_size(8 << 20).spawn(move || sound(m, s, tx)).unwrap(); let _ = rx.recv_timeout(Duration::from_secs(20)); }
    o.say(&Answer::Ready { params, values: (0..n).map(|i| p.value(i)).collect(), latency, face: p.has_face() }); map.state.store(READY, SeqCst);
    let (tx, rx) = mpsc::channel(); let waker = Waker::new();
    { let w = waker.end(); std::thread::spawn(move || { let mut line = String::new(); loop { line.clear(); match input.read_line(&mut line) { Ok(n) if n > 0 => { if let Ok(s) = serde_json::from_str::<Say>(&line) { let _ = tx.send(s); w.wake(); } } _ => { let _ = tx.send(Say::Quit); w.wake(); std::thread::sleep(Duration::from_secs(3)); std::process::abort() } } } }); }
    let mut win: Option<Window> = None; let mut open = false;
    loop {
        while let Ok(s) = rx.try_recv() { match s {
            Say::Show { title, above } => { if let Some(w) = &mut win { let _ = w.title(&title); w.show(); } else { match Window::new(&title, 640, 400, above) { Ok(mut w) => { let scale = w.scale(); match p.face_open(w.id as u64, scale) { Some((x, y)) => { w.fit(x, y, p.face_can_resize()); w.show(); win = Some(w); } None => p.face_close() } } Err(e) => eprintln!("window: {e}") } } o.say(&Answer::Open(win.is_some())); open = win.is_some(); }
            Say::Hide => { p.face_close(); win = None; }
            Say::Save(n) => { let b = p.save(); o.say(&Answer::Saved { n, state: Arc::new(b) }); }
            Say::Load { state } => { p.load(&state); o.say(&Answer::Values((0..n).map(|i| p.value(i)).collect())); }
            Say::Text { n, i, v } => { let text = p.text(i as usize, v); o.say(&Answer::Text { n, text }); }
            Say::Quit => { p.face_close(); quit() }
            Say::Start { .. } => {} } }
        if let Some(w) = &mut win { while let Some(h) = w.next() { match h { Heard::Close => { p.face_close(); win = None; break; } Heard::Size(x, y) => { w.size = (x, y); if p.face_can_resize() { let (a, b) = p.face_size(x, y); if (a, b) != (x, y) && (a.abs_diff(x) > 1 || b.abs_diff(y) > 1) { w.fit(a, b, true); } } } } } }
        if BENCH.closed.swap(false, AcqRel) { p.face_close(); win = None; }
        let z = BENCH.resize.swap(0, AcqRel); if z != 0 && let Some(w) = &mut win { w.fit((z >> 32) as u32, z as u32, p.face_can_resize()); }
        if open && win.is_none() { open = false; o.say(&Answer::Open(false)); }
        p.idle(&BENCH);
        if BENCH.restart.swap(false, AcqRel) { BENCH.hold.store(1, Release); let t = Instant::now(); while BENCH.hold.load(Acquire) != 2 && t.elapsed().as_millis() < 500 { std::thread::sleep(Duration::from_millis(1)); } if BENCH.hold.load(Acquire) == 2 { p.restart(); } BENCH.hold.store(0, Release); BENCH.latency.store(true, Relaxed); }
        if BENCH.latency.swap(false, AcqRel) { let l = p.latency(); if l != latency { latency = l; map.latency.store(l, Relaxed); o.say(&Answer::Latency(l)); } }
        if BENCH.edited.swap(false, AcqRel) { map.edits.fetch_add(1, Relaxed); }
        if BENCH.values.swap(false, AcqRel) { o.say(&Answer::Values((0..n).map(|i| p.value(i)).collect())); }
        if BENCH.rescan.swap(false, AcqRel) { let mut q = p.params(); q.truncate(n); if q.len() == n { o.say(&Answer::Params(q)); } }
        let now = Instant::now(); let mut due = vec![]; let mut most = Duration::from_millis(if win.is_some() { 15 } else { 60 });
        for t in BENCH.timers.lock().unwrap().iter_mut() { if t.at <= now { due.push((t.who, t.id)); t.at = now + t.every; } most = most.min(t.at.saturating_duration_since(now)); }
        for (w, i) in due { p.on_timer(w, i); }
        for (w, fd, f) in waker.wait(most, win.as_ref()) { p.on_fd(w, fd, f); }
    }
}

#[cfg(unix)] struct Waker([i32; 2]);
#[cfg(unix)] struct End(i32);
#[cfg(unix)] impl End { fn wake(&self) { unsafe { libc::write(self.0, b"x".as_ptr() as *const _, 1); } } }
#[cfg(unix)] impl Waker {
    fn new() -> Waker { let mut f = [0; 2]; unsafe { libc::pipe2(f.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK); } Waker(f) } fn end(&self) -> End { End(self.0[1]) }
    fn wait(&self, most: Duration, w: Option<&Window>) -> Vec<(usize, i32, u32)> {
        let own = BENCH.fds.lock().unwrap().clone(); let mut f = vec![libc::pollfd { fd: self.0[0], events: libc::POLLIN, revents: 0 }]; if let Some(w) = w { f.push(libc::pollfd { fd: w.fd(), events: libc::POLLIN, revents: 0 }); } let k = f.len();
        for x in &own { f.push(libc::pollfd { fd: x.0, events: if x.1 & 1 != 0 { libc::POLLIN } else { 0 } | if x.1 & 2 != 0 { libc::POLLOUT } else { 0 }, revents: 0 }); }
        unsafe { libc::poll(f.as_mut_ptr(), f.len() as _, most.as_millis().max(1) as i32); if f[0].revents != 0 { let mut b = [0u8; 64]; libc::read(self.0[0], b.as_mut_ptr() as *mut _, 64); } }
        own.iter().zip(&f[k..]).filter(|(_, p)| p.revents != 0).map(|(o, p)| (o.2, o.0, if p.revents & libc::POLLIN != 0 { 1 } else { 0 } | if p.revents & libc::POLLOUT != 0 { 2 } else { 0 } | if p.revents & (libc::POLLERR | libc::POLLHUP) != 0 { 4 } else { 0 })).collect()
    }
}
#[cfg(windows)] struct Waker(u32);
#[cfg(windows)] struct End(u32);
#[cfg(windows)] impl End { fn wake(&self) { unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(self.0, 0x400, 0, 0); } } }
#[cfg(windows)] impl Waker {
    fn new() -> Waker { Waker(unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }) } fn end(&self) -> End { End(self.0) }
    fn wait(&self, most: Duration, _: Option<&Window>) -> Vec<(usize, i32, u32)> { use windows_sys::Win32::UI::WindowsAndMessaging::*; unsafe { MsgWaitForMultipleObjects(0, std::ptr::null(), 0, most.as_millis().max(1) as u32, QS_ALLINPUT); let mut m = std::mem::zeroed(); while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 { TranslateMessage(&m); DispatchMessageW(&m); } } vec![] }
}
