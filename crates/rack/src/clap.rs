//! Opens CLAP plugins.
use crate::{plug::*, shared::*};
use clap_sys::{audio_buffer::*, entry::*, events::*, ext::{audio_ports::*, gui::*, latency::*, log::*, note_ports::*, params::*, posix_fd_support::*, state::*, thread_check::*, timer_support::*}, factory::plugin_factory::*, fixedpoint::*, host::*, id::*, plugin::*, process::*, stream::*, version::*};
use dsp::MAX;
use std::{collections::HashMap, ffi::{CStr, CString, c_char, c_void}, path::Path, sync::{Arc, atomic::Ordering::*}};

pub struct Lib { entry: *const clap_plugin_entry, _lib: libloading::Library, factory: *const clap_plugin_factory }
pub fn open_lib(p: &Path) -> Result<Lib, String> { unsafe {
    let lib = crate::plug_lib(p)?; let entry: *const clap_plugin_entry = *lib.get::<*const clap_plugin_entry>(b"clap_entry\0").map_err(|_| "This file holds no CLAP plugin.".to_string())?;
    let path = CString::new(p.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?; let e = &*entry; if !clap_version_is_compatible(e.clap_version) { return Err("Made for another version of CLAP.".into()); }
    if !(e.init.ok_or("no init")?)(path.as_ptr()) { return Err("The plugin refused to start.".into()); }
    let factory = (e.get_factory.ok_or("no factory")?)(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory; if factory.is_null() { return Err("The file holds no plugins.".into()); }
    Ok(Lib { entry, _lib: lib, factory })
} }
impl Lib {
    pub fn list(&self, path: &Path) -> Vec<Found> { unsafe { let f = &*self.factory; let n = f.get_plugin_count.map_or(0, |c| c(self.factory)); (0..n).filter_map(|i| { let d = (f.get_plugin_descriptor?)(self.factory, i); if d.is_null() { return None; } let d = &*d; let mut kinds = vec![]; let mut p = d.features; if !p.is_null() { while !(*p).is_null() { kinds.push(text(*p)); p = p.add(1); } }
        Some(Found { format: "clap".into(), path: path.to_string_lossy().into(), uid: text(d.id), name: text(d.name), maker: text(d.vendor), version: text(d.version), instrument: kinds.iter().any(|k| k == "instrument"), help: text(d.description), group: kinds.iter().find_map(|k| k.strip_prefix("group:")).unwrap_or("").into(), good: kinds.iter().any(|k| k == "recommended"), kinds: kinds.into_iter().filter(|k| !k.starts_with("group:")).collect::<Vec<_>>().join(" ") }) }).collect() } }
}

unsafe extern "C" fn get_ext(_: *const clap_host, id: *const c_char) -> *const c_void {
    static LOG: clap_host_log = clap_host_log { log: Some(log) }; static CHECK: clap_host_thread_check = clap_host_thread_check { is_main_thread: Some(is_main), is_audio_thread: Some(is_sound) };
    static PAR: clap_host_params = clap_host_params { rescan: Some(p_rescan), clear: Some(p_clear), request_flush: Some(nothing) }; static STATE: clap_host_state = clap_host_state { mark_dirty: Some(dirty) }; static LAT: clap_host_latency = clap_host_latency { changed: Some(lat) };
    static GUI: clap_host_gui = clap_host_gui { resize_hints_changed: Some(nothing), request_resize: Some(g_resize), request_show: Some(yes), request_hide: Some(yes), closed: Some(g_closed) };
    static TIMER: clap_host_timer_support = clap_host_timer_support { register_timer: Some(t_on), unregister_timer: Some(t_off) }; static FD: clap_host_posix_fd_support = clap_host_posix_fd_support { register_fd: Some(fd_on), modify_fd: Some(fd_mod), unregister_fd: Some(fd_off) };
    static PORTS: clap_host_audio_ports = clap_host_audio_ports { is_rescan_flag_supported: Some(no_flag), rescan: Some(flags) }; static NOTES: clap_host_note_ports = clap_host_note_ports { supported_dialects: Some(dialects), rescan: Some(flags) };
    let id = unsafe { CStr::from_ptr(id) };
    macro_rules! ext { ($($n:ident => $s:ident),*) => { $(if id == $n { return &raw const $s as *const c_void; })* } }
    ext!(CLAP_EXT_LOG => LOG, CLAP_EXT_THREAD_CHECK => CHECK, CLAP_EXT_PARAMS => PAR, CLAP_EXT_STATE => STATE, CLAP_EXT_LATENCY => LAT, CLAP_EXT_GUI => GUI, CLAP_EXT_TIMER_SUPPORT => TIMER, CLAP_EXT_AUDIO_PORTS => PORTS, CLAP_EXT_NOTE_PORTS => NOTES);
    if cfg!(unix) { ext!(CLAP_EXT_POSIX_FD_SUPPORT => FD); }
    std::ptr::null()
}
unsafe extern "C" fn log(_: *const clap_host, s: clap_log_severity, m: *const c_char) { if s >= CLAP_LOG_WARNING { eprintln!("plugin: {}", text(m)); } }
unsafe extern "C" fn is_main(_: *const clap_host) -> bool { crate::child::on_main() }
unsafe extern "C" fn is_sound(_: *const clap_host) -> bool { ON_SOUND.get() }
unsafe extern "C" fn nothing(_: *const clap_host) {}
unsafe extern "C" fn yes(_: *const clap_host) -> bool { true }
unsafe extern "C" fn flags(_: *const clap_host, _: u32) { BENCH.restart.store(true, Relaxed); }
unsafe extern "C" fn no_flag(_: *const clap_host, _: u32) -> bool { false }
unsafe extern "C" fn dialects(_: *const clap_host) -> clap_note_dialect { CLAP_NOTE_DIALECT_CLAP | CLAP_NOTE_DIALECT_MIDI }
unsafe extern "C" fn dirty(_: *const clap_host) { BENCH.edited.store(true, Relaxed); }
unsafe extern "C" fn lat(_: *const clap_host) { BENCH.latency.store(true, Relaxed); }
unsafe extern "C" fn p_rescan(_: *const clap_host, f: clap_param_rescan_flags) { if f & (CLAP_PARAM_RESCAN_ALL | CLAP_PARAM_RESCAN_INFO) != 0 { BENCH.rescan.store(true, Relaxed); } if f & CLAP_PARAM_RESCAN_VALUES != 0 { BENCH.values.store(true, Relaxed); BENCH.edited.store(true, Relaxed); } }
unsafe extern "C" fn p_clear(_: *const clap_host, _: clap_id, _: clap_param_clear_flags) {}
unsafe extern "C" fn g_resize(_: *const clap_host, w: u32, h: u32) -> bool { BENCH.resize.store((w as u64) << 32 | h as u64, Relaxed); true }
unsafe extern "C" fn g_closed(_: *const clap_host, _: bool) { BENCH.closed.store(true, Relaxed); }
unsafe extern "C" fn t_on(_: *const clap_host, ms: u32, id: *mut clap_id) -> bool { unsafe { *id = BENCH.timer(ms as u64, 0); } true }
unsafe extern "C" fn t_off(_: *const clap_host, id: clap_id) -> bool { BENCH.timers.lock().unwrap().retain(|t| t.id != id); true }
unsafe extern "C" fn fd_on(_: *const clap_host, fd: i32, f: clap_posix_fd_flags) -> bool { BENCH.fds.lock().unwrap().push((fd, f, 0)); true }
unsafe extern "C" fn fd_mod(_: *const clap_host, fd: i32, f: clap_posix_fd_flags) -> bool { for x in BENCH.fds.lock().unwrap().iter_mut().filter(|x| x.0 == fd) { x.1 = f; } true }
unsafe extern "C" fn fd_off(_: *const clap_host, fd: i32) -> bool { BENCH.fds.lock().unwrap().retain(|x| x.0 != fd); true }
unsafe extern "C" fn req_restart(_: *const clap_host) { BENCH.restart.store(true, Relaxed); }
unsafe extern "C" fn req_callback(_: *const clap_host) { BENCH.callback.store(true, Release); }

struct Knob { id: u32, cookie: usize, min: f64, max: f64, steps: bool }
struct Table { knobs: Vec<Knob>, by_id: HashMap<u32, usize> }
pub struct Clap { p: *const clap_plugin, sr: f64, _lib: Lib, _host: Box<clap_host>, params: Option<&'static clap_plugin_params>, state: Option<&'static clap_plugin_state>, gui: Option<&'static clap_plugin_gui>, latency: Option<&'static clap_plugin_latency>, timer: Option<&'static clap_plugin_timer_support>, fd: Option<&'static clap_plugin_posix_fd_support>, table: Arc<Table>, open: bool }
macro_rules! call { ($p:expr, $f:ident $(, $a:expr)*) => { ((*$p).$f.unwrap())($p $(, $a)*) } }

#[repr(C)] #[derive(Clone, Copy)] union Any { h: clap_event_header, note: clap_event_note, ex: clap_event_note_expression, par: clap_event_param_value, midi: clap_event_midi }
struct Port { ch: Vec<Vec<f32>>, _ptr: Vec<*mut f32> }
pub struct ClapSound { p: *const clap_plugin, table: Arc<Table>, ev: Vec<Any>, voices: Voices, ins: Vec<Port>, outs: Vec<Port>, in_b: Vec<clap_audio_buffer>, out_b: Vec<clap_audio_buffer>, map: *const Map, steady: i64, sr: f64, notes: bool, midi: bool, going: bool }
unsafe impl Send for ClapSound {}

pub fn open(path: &Path, uid: &str, sr: f32, map: &Map) -> Result<(Clap, ClapSound), String> { unsafe {
    let lib = open_lib(path)?; let s = |t: &str| CString::new(t).unwrap().into_raw() as *const c_char;
    let host = Box::new(clap_host { clap_version: CLAP_VERSION, host_data: std::ptr::null_mut(), name: s("Headroom"), vendor: s("Headroom"), url: s(""), version: s(env!("CARGO_PKG_VERSION")), get_extension: Some(get_ext), request_restart: Some(req_restart), request_process: Some(nothing), request_callback: Some(req_callback) });
    let id = CString::new(uid).map_err(|e| e.to_string())?; let p = ((*lib.factory).create_plugin.ok_or("no way to make it")?)(lib.factory, &*host, id.as_ptr()); if p.is_null() { return Err("The file no longer holds this plugin.".into()); }
    if !call!(p, init) { call!(p, destroy); return Err("The plugin refused to start.".into()); }
    let ext = |id: &CStr| (*p).get_extension.map_or(std::ptr::null(), |g| g(p, id.as_ptr()));
    macro_rules! get { ($t:ty, $id:ident) => {{ let x = ext($id) as *const $t; if x.is_null() { None } else { Some(&*x) } }} }
    let params = get!(clap_plugin_params, CLAP_EXT_PARAMS); let ports = get!(clap_plugin_audio_ports, CLAP_EXT_AUDIO_PORTS); let note = get!(clap_plugin_note_ports, CLAP_EXT_NOTE_PORTS);
    let mut c = Clap { p, sr: sr as f64, _lib: lib, _host: host, params, state: get!(clap_plugin_state, CLAP_EXT_STATE), gui: get!(clap_plugin_gui, CLAP_EXT_GUI), latency: get!(clap_plugin_latency, CLAP_EXT_LATENCY), timer: get!(clap_plugin_timer_support, CLAP_EXT_TIMER_SUPPORT), fd: get!(clap_plugin_posix_fd_support, CLAP_EXT_POSIX_FD_SUPPORT), table: Arc::new(Table { knobs: vec![], by_id: HashMap::new() }), open: false };
    c.table = Arc::new(c.look());
    let side = |inp: bool| -> Vec<Port> { let Some(x) = ports else { return vec![] }; (0..(x.count.unwrap())(p, inp)).map(|i| { let mut f: clap_audio_port_info = std::mem::zeroed(); (x.get.unwrap())(p, i, inp, &mut f); let mut ch: Vec<Vec<f32>> = (0..f.channel_count.max(1)).map(|_| vec![0.0; MAX]).collect(); let ptr = ch.iter_mut().map(|c| c.as_mut_ptr()).collect(); Port { ch, _ptr: ptr } }).collect() };
    let mut ins = side(true); let mut outs = side(false);
    let buf = |v: &mut Vec<Port>| v.iter_mut().map(|p| clap_audio_buffer { data32: p._ptr.as_mut_ptr(), data64: std::ptr::null_mut(), channel_count: p.ch.len() as u32, latency: 0, constant_mask: 0 }).collect::<Vec<_>>();
    let (in_b, out_b) = (buf(&mut ins), buf(&mut outs));
    let (mut notes, mut midi) = (false, false); if let Some(n) = note && (n.count.unwrap())(p, true) > 0 { let mut i: clap_note_port_info = std::mem::zeroed(); (n.get.unwrap())(p, 0, true, &mut i); notes = i.supported_dialects & CLAP_NOTE_DIALECT_CLAP != 0; midi = i.supported_dialects & (CLAP_NOTE_DIALECT_MIDI | CLAP_NOTE_DIALECT_MIDI_MPE) != 0; }
    if !call!(p, activate, sr as f64, 1, MAX as u32) { return Err("The plugin can't run at this rate.".into()); }
    let s = ClapSound { p, table: c.table.clone(), ev: Vec::with_capacity(8192), voices: Voices::new(!notes && midi), ins, outs, in_b, out_b, map, steady: 0, sr: sr as f64, notes, midi, going: false };
    Ok((c, s))
} }
impl Clap {
    fn info(&self, i: usize) -> Option<clap_param_info> { unsafe { let x = self.params?; let mut f: clap_param_info = std::mem::zeroed(); (x.get_info?)(self.p, i as u32, &mut f).then_some(f) } }
    fn look(&self) -> Table { let n = self.params.map_or(0, |x| unsafe { (x.count.unwrap())(self.p) }) as usize; let knobs: Vec<Knob> = (0..n).map(|i| match self.info(i) { Some(f) => Knob { id: f.id, cookie: f.cookie as usize, min: f.min_value, max: f.max_value, steps: f.flags & CLAP_PARAM_IS_STEPPED != 0 }, None => Knob { id: u32::MAX, cookie: 0, min: 0.0, max: 1.0, steps: false } }).collect(); let by_id = knobs.iter().enumerate().map(|(i, k)| (k.id, i)).collect(); Table { knobs, by_id } }
}
impl Knob { fn real(&self, v: f32) -> f64 { let x = self.min + (self.max - self.min) * v.clamp(0.0, 1.0) as f64; if self.steps { x.round() } else { x } } fn unit(&self, v: f64) -> f32 { if self.max > self.min { ((v - self.min) / (self.max - self.min)).clamp(0.0, 1.0) as f32 } else { 0.0 } } }
impl Plug for Clap {
    fn params(&self) -> Vec<Param> { (0..self.table.knobs.len()).map(|i| match self.info(i) { Some(f) => Param { name: text(f.name.as_ptr()), group: text(f.module.as_ptr()), def: self.table.knobs[i].unit(f.default_value), steps: if f.flags & CLAP_PARAM_IS_STEPPED != 0 { (f.max_value - f.min_value).clamp(0.0, 4096.0) as u32 } else { 0 }, hidden: f.flags & (CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_READONLY) != 0 || f.flags & CLAP_PARAM_IS_AUTOMATABLE == 0 }, None => Param { hidden: true, ..Default::default() } }).collect() }
    fn value(&self, i: usize) -> f32 { unsafe { let (Some(x), Some(k)) = (self.params, self.table.knobs.get(i)) else { return 0.0 }; let mut v = 0.0; if (x.get_value.unwrap())(self.p, k.id, &mut v) { k.unit(v) } else { 0.0 } } }
    fn text(&self, i: usize, v: f32) -> String { unsafe { let (Some(x), Some(k)) = (self.params, self.table.knobs.get(i)) else { return String::new() }; let mut b = [0 as c_char; 256]; if x.value_to_text.is_some_and(|f| f(self.p, k.id, k.real(v), b.as_mut_ptr(), 256)) { b[255] = 0; text(b.as_ptr()) } else { format!("{:.2}", k.real(v)) } } }
    fn save(&mut self) -> Vec<u8> { unsafe { let Some(x) = self.state else { return vec![] }; let mut o: Vec<u8> = vec![]; unsafe extern "C" fn w(s: *const clap_ostream, b: *const c_void, n: u64) -> i64 { unsafe { (*((*s).ctx as *mut Vec<u8>)).extend_from_slice(std::slice::from_raw_parts(b as *const u8, n as usize)); n as i64 } } let s = clap_ostream { ctx: &raw mut o as *mut c_void, write: Some(w) }; if (x.save.unwrap())(self.p, &s) { o } else { vec![] } } }
    fn load(&mut self, b: &[u8]) -> bool { unsafe { let Some(x) = self.state else { return false }; let mut left = b; unsafe extern "C" fn r(s: *const clap_istream, o: *mut c_void, n: u64) -> i64 { unsafe { let l = &mut *((*s).ctx as *mut &[u8]); let k = l.len().min(n as usize); std::ptr::copy_nonoverlapping(l.as_ptr(), o as *mut u8, k); *l = &l[k..]; k as i64 } } let s = clap_istream { ctx: &raw mut left as *mut c_void, read: Some(r) }; (x.load.unwrap())(self.p, &s) } }
    fn latency(&self) -> u32 { self.latency.map_or(0, |x| unsafe { (x.get.unwrap())(self.p) }) }
    fn has_face(&self) -> bool { self.gui.is_some_and(|g| unsafe { (g.is_api_supported.unwrap())(self.p, API.as_ptr(), false) }) }
    fn face_open(&mut self, parent: u64, scale: f32) -> Option<(u32, u32)> { unsafe { let g = self.gui?; if !(g.create?)(self.p, API.as_ptr(), false) { return None; } self.open = true; if let Some(f) = g.set_scale { f(self.p, scale as f64); } let (mut w, mut h) = (0, 0); if let Some(f) = g.get_size { f(self.p, &mut w, &mut h); }
        #[cfg(unix)] let specific = clap_window_handle { x11: parent as _ }; #[cfg(windows)] let specific = clap_window_handle { win32: parent as _ };
        let win = clap_window { api: API.as_ptr(), specific }; if !(g.set_parent?)(self.p, &win) { self.face_close(); return None; } if let Some(f) = g.show { f(self.p); } if w == 0 { if let Some(f) = g.get_size { f(self.p, &mut w, &mut h); } } Some((w.max(64), h.max(32))) } }
    fn face_close(&mut self) { if self.open && let Some(g) = self.gui { self.open = false; unsafe { if let Some(f) = g.hide { f(self.p); } if let Some(f) = g.destroy { f(self.p); } } } }
    fn face_can_resize(&self) -> bool { self.gui.and_then(|g| g.can_resize).is_some_and(|f| unsafe { f(self.p) }) }
    fn face_size(&mut self, mut w: u32, mut h: u32) -> (u32, u32) { let Some(g) = self.gui else { return (w, h) }; unsafe { if let Some(f) = g.adjust_size { f(self.p, &mut w, &mut h); } if let Some(f) = g.set_size { f(self.p, w, h); } } (w, h) }
    fn idle(&mut self, b: &Bench) { if b.callback.swap(false, AcqRel) { unsafe { call!(self.p, on_main_thread); } } }
    fn on_fd(&mut self, _: usize, fd: i32, flags: u32) { if let Some(f) = self.fd.and_then(|f| f.on_fd) { unsafe { f(self.p, fd, flags); } } }
    fn on_timer(&mut self, _: usize, id: u32) { if let Some(f) = self.timer.and_then(|f| f.on_timer) { unsafe { f(self.p, id); } } }
    fn restart(&mut self) { unsafe { call!(self.p, deactivate); call!(self.p, activate, self.sr, 1, MAX as u32); } }
}
#[cfg(unix)] const API: &CStr = CLAP_WINDOW_API_X11; #[cfg(windows)] const API: &CStr = CLAP_WINDOW_API_WIN32;

fn head<T>(time: u32, type_: u16) -> clap_event_header { clap_event_header { size: size_of::<T>() as u32, time, space_id: CLAP_CORE_EVENT_SPACE_ID, type_, flags: 0 } }
unsafe extern "C" fn e_size(l: *const clap_input_events) -> u32 { unsafe { (&*((*l).ctx as *const Vec<Any>)).len() as u32 } }
unsafe extern "C" fn e_get(l: *const clap_input_events, i: u32) -> *const clap_event_header { unsafe { (&*((*l).ctx as *const Vec<Any>)).get(i as usize).map_or(std::ptr::null(), |e| &e.h) } }
unsafe extern "C" fn e_push(l: *const clap_output_events, e: *const clap_event_header) -> bool { unsafe {
    let s = &*((*l).ctx as *const ClapSound); let h = &*e; if h.space_id != CLAP_CORE_EVENT_SPACE_ID { return true; }
    if h.type_ == CLAP_EVENT_PARAM_VALUE { let v = &*(e as *const clap_event_param_value); if let Some(i) = s.table.by_id.get(&v.param_id) { let m = &*s.map; m.tell(*i as u32, s.table.knobs[*i].unit(v.value)); m.edits.fetch_add(1, Relaxed); } } true
} }
impl Sound for ClapSound {
    fn start(&mut self) { if !self.going { self.going = unsafe { call!(self.p, start_processing) }; } }
    fn stop(&mut self) { if self.going { unsafe { call!(self.p, stop_processing); } self.going = false; } }
    fn reset(&mut self) { self.voices.clear(); unsafe { call!(self.p, reset); } }
    fn run(&mut self, b: &mut Block, _: &Map) { unsafe {
        let n = b.frames as usize; self.ev.clear();
        for t in &b.turn[..b.turns as usize] { if let Some(k) = self.table.knobs.get(t.i as usize) { let par = clap_event_param_value { header: head::<clap_event_param_value>(0, CLAP_EVENT_PARAM_VALUE), param_id: k.id, cookie: k.cookie as *mut c_void, note_id: -1, port_index: -1, channel: -1, key: -1, value: k.real(t.v) }; self.ev.push(Any { par }); } }
        let (notes, midi) = (self.notes, self.midi); let ev = &mut self.ev;
        self.voices.work(b, self.sr as f32, |at, a| { if ev.len() + 1 >= ev.capacity() { return; }
            let note = |t: u16, id: i32, key: i16, vel: f32| Any { note: clap_event_note { header: head::<clap_event_note>(at, t), note_id: id, port_index: 0, channel: 0, key, velocity: vel as f64 } };
            let m = |a: u8, b: u8, c: u8| Any { midi: clap_event_midi { header: head::<clap_event_midi>(at, CLAP_EVENT_MIDI), port_index: 0, data: [a, b, c] } };
            let ex = |k: clap_note_expression, id: i32, key: i16, v: f64| Any { ex: clap_event_note_expression { header: head::<clap_event_note_expression>(at, CLAP_EVENT_NOTE_EXPRESSION), expression_id: k, note_id: id, port_index: 0, channel: 0, key, value: v } };
            match a { Act::On { id, key, vel } => if notes { ev.push(note(CLAP_EVENT_NOTE_ON, id, key, vel)) } else if midi { ev.push(m(0x90, key as u8, (vel * 127.0).clamp(1.0, 127.0) as u8)) }
                Act::Off { id, key } => if notes { ev.push(note(CLAP_EVENT_NOTE_OFF, id, key, 0.5)) } else if midi { ev.push(m(0x80, key as u8, 64)) }
                Act::Choke { id, key } => if notes { ev.push(note(CLAP_EVENT_NOTE_CHOKE, id, key, 0.0)) } else if midi { ev.push(m(0x80, key as u8, 127)) }
                Act::Tune { id, key, semis } => if notes { ev.push(ex(CLAP_NOTE_EXPRESSION_TUNING, id, key, semis as f64)) }
                Act::Pan { id, key, pan } => if notes { ev.push(ex(CLAP_NOTE_EXPRESSION_PAN, id, key, pan as f64 * 0.5 + 0.5)) }
                Act::Wheel(v) => if midi { ev.push(m(0xB0, 1, (v * 127.0).clamp(0.0, 127.0) as u8)) }
                Act::Bend(v) => if midi { let x = ((v / 2.0).clamp(-1.0, 1.0) * 8191.0 + 8192.0) as u16; ev.push(m(0xE0, x as u8 & 127, (x >> 7) as u8 & 127)) } } });
        for (i, p) in self.ins.iter_mut().enumerate() { for (c, x) in p.ch.iter_mut().enumerate() { let from: Option<&[f32; MAX]> = if c > 1 { None } else if i == 0 { Some(&b.sound[c]) } else if i == 1 && b.side != 0 { Some(&b.beside[c]) } else { None }; match from { Some(f) => x[..n].copy_from_slice(&f[..n]), None => x[..n].fill(0.0) } } if i == 0 && p.ch.len() == 1 { for (x, r) in p.ch[0][..n].iter_mut().zip(&b.sound[1]) { *x = (*x + r) * 0.5; } } }
        let beat = b.beat.max(0.0); let mut tr: clap_event_transport = std::mem::zeroed(); tr.header = head::<clap_event_transport>(0, CLAP_EVENT_TRANSPORT); tr.flags = CLAP_TRANSPORT_HAS_TEMPO | CLAP_TRANSPORT_HAS_BEATS_TIMELINE | CLAP_TRANSPORT_HAS_SECONDS_TIMELINE | CLAP_TRANSPORT_HAS_TIME_SIGNATURE | if b.playing != 0 { CLAP_TRANSPORT_IS_PLAYING } else { 0 };
        tr.song_pos_beats = (beat * CLAP_BEATTIME_FACTOR as f64) as i64; tr.song_pos_seconds = (beat * 60.0 / b.tempo as f64 * CLAP_SECTIME_FACTOR as f64) as i64; tr.tempo = b.tempo as f64; tr.bar_number = (beat / 4.0) as i32; tr.bar_start = (beat / 4.0).floor() as i64 * 4 * CLAP_BEATTIME_FACTOR; tr.tsig_num = 4; tr.tsig_denom = 4;
        let ie = clap_input_events { ctx: &raw mut self.ev as *mut c_void, size: Some(e_size), get: Some(e_get) }; let oe = clap_output_events { ctx: self as *mut ClapSound as *mut c_void, try_push: Some(e_push) };
        for o in &mut self.out_b { o.constant_mask = 0; }
        let pr = clap_process { steady_time: self.steady, frames_count: n as u32, transport: &tr, audio_inputs: self.in_b.as_ptr(), audio_outputs: self.out_b.as_mut_ptr(), audio_inputs_count: self.in_b.len() as u32, audio_outputs_count: self.out_b.len() as u32, in_events: &ie, out_events: &oe };
        let ok = if self.going { call!(self.p, process, &pr) } else { CLAP_PROCESS_ERROR }; self.steady += n as i64;
        match self.outs.first() { Some(o) if ok != CLAP_PROCESS_ERROR => { b.sound[0][..n].copy_from_slice(&o.ch[0][..n]); let r = if o.ch.len() > 1 { 1 } else { 0 }; b.sound[1][..n].copy_from_slice(&o.ch[r][..n]); } _ => { b.sound[0][..n].fill(0.0); b.sound[1][..n].fill(0.0); } }
    } }
}
