//! Opens VST3 plugins.
#![allow(non_snake_case)]
use crate::{plug::*, shared::*};
use dsp::MAX;
use std::{cell::{RefCell, UnsafeCell}, collections::HashMap, ffi::{c_char, c_void}, path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::*}}};
use vst3::{Class, ComPtr, ComRef, ComWrapper, Interface, Steinberg::{*, Vst::*}};
#[cfg(unix)] use vst3::Steinberg::Linux::*;
use vst3::Steinberg::Vst::{BusDirections_::*, ControllerNumbers_::*, Event_::EventTypes_::*, MediaTypes_::*, NoteExpressionTypeIDs_::*, ParameterInfo_::ParameterFlags_::*, ProcessContext_::StatesAndFlags_::*, ProcessModes_::*, RestartFlags_::*, SymbolicSampleSizes_::*};

const YES: tresult = kResultOk as tresult; const NO: tresult = kResultFalse as tresult;

/// The file inside a plugin's folder that has the code.
pub fn binary(p: &Path) -> Option<PathBuf> {
    if p.is_file() { return Some(p.into()); }
    let (dir, ext) = if cfg!(windows) { ("x86_64-win", "vst3") } else { ("x86_64-linux", "so") };
    let d = p.join("Contents").join(dir); let f = d.join(p.file_stem()?).with_extension("");
    let mut f = f.into_os_string(); f.push("."); f.push(ext); let f = PathBuf::from(f); if f.is_file() { return Some(f); }
    std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).find(|e| e.extension().is_some_and(|x| x == ext))
}
pub struct Lib { factory: std::mem::ManuallyDrop<ComPtr<IPluginFactory>>, _lib: libloading::Library }
pub fn open_lib(p: &Path) -> Result<Lib, String> { unsafe {
    let f = binary(p).ok_or("This plugin is made for another system.")?; let lib = crate::plug_lib(&f)?;
    #[cfg(unix)] { let h = libc::dlopen(std::ffi::CString::new(f.to_string_lossy().as_bytes()).unwrap().as_ptr(), libc::RTLD_NOW | libc::RTLD_NOLOAD); if let Ok(e) = lib.get::<unsafe extern "C" fn(*mut c_void) -> bool>(b"ModuleEntry\0") && !e(h) { return Err("The plugin refused to start.".into()); } }
    #[cfg(windows)] if let Ok(e) = lib.get::<unsafe extern "system" fn() -> bool>(b"InitDll\0") && !e() { return Err("The plugin refused to start.".into()); }
    let g = lib.get::<unsafe extern "system" fn() -> *mut IPluginFactory>(b"GetPluginFactory\0").map_err(|_| "This file holds no VST3 plugin.".to_string())?; let factory = ComPtr::from_raw(g()).ok_or("The file holds no plugins.")?;
    if let Some(f3) = factory.cast::<IPluginFactory3>() { f3.setHostContext(context() as *mut FUnknown); }
    Ok(Lib { factory: std::mem::ManuallyDrop::new(factory), _lib: lib })
} }
fn hex(t: &TUID) -> String { t.iter().map(|b| format!("{:02X}", *b as u8)).collect() }
fn unhex(s: &str) -> Option<TUID> { if s.len() != 32 || !s.is_ascii() { return None; } let mut t = [0 as c_char; 16]; for (i, o) in t.iter_mut().enumerate() { *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()? as c_char; } Some(t) }
fn wide(s: &[u16]) -> String { String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]).trim().to_string() }
fn wide128(s: &String128) -> String { wide(&s.map(|c| c as u16)) }
impl Lib {
    pub fn list(&self, path: &Path) -> Vec<Found> { unsafe { let f = &*self.factory; let f2 = f.cast::<IPluginFactory2>(); let mut info: PFactoryInfo = std::mem::zeroed(); f.getFactoryInfo(&mut info);
        (0..f.countClasses()).filter_map(|i| { let mut c: PClassInfo = std::mem::zeroed(); if f.getClassInfo(i, &mut c) != YES || text(c.category.as_ptr()) != "Audio Module Class" { return None; }
            let mut o = Found { format: "vst3".into(), path: path.to_string_lossy().into(), uid: hex(&c.cid), name: text(c.name.as_ptr()), maker: text(info.vendor.as_ptr()), ..Default::default() };
            let mut c2: PClassInfo2 = std::mem::zeroed(); if let Some(f2) = &f2 && f2.getClassInfo2(i, &mut c2) == YES { o.kinds = text(c2.subCategories.as_ptr()); o.version = text(c2.version.as_ptr()); let v = text(c2.vendor.as_ptr()); if !v.is_empty() { o.maker = v; } } o.instrument = o.kinds.contains("Instrument"); Some(o) }).collect() } }
}

// What the plugin may ask of us. ---------------------------------------------------------------
struct Host; impl Class for Host { #[cfg(unix)] type Interfaces = (IHostApplication, IRunLoop, IPlugInterfaceSupport); #[cfg(windows)] type Interfaces = (IHostApplication, IPlugInterfaceSupport); }
fn put_name(name: *mut String128, s: &str) { unsafe { let n = &mut *name; n.fill(0); for (o, c) in n.iter_mut().take(127).zip(s.encode_utf16()) { *o = c as _; } } }
impl IHostApplicationTrait for Host {
    unsafe fn getName(&self, name: *mut String128) -> tresult { put_name(name, "Headroom"); YES }
    unsafe fn createInstance(&self, cid: *mut TUID, _: *mut TUID, obj: *mut *mut c_void) -> tresult { unsafe { let id = vst3::Steinberg::FUnknown::IID; let _ = id; let c: [u8; 16] = (*cid).map(|b| b as u8);
        if c == IMessage::IID { *obj = ComWrapper::new(Message { id: RefCell::new(vec![0]), list: ComWrapper::new(List::default()).to_com_ptr().unwrap() }).to_com_ptr::<IMessage>().unwrap().into_raw() as *mut c_void; return YES; }
        if c == IAttributeList::IID { *obj = ComWrapper::new(List::default()).to_com_ptr::<IAttributeList>().unwrap().into_raw() as *mut c_void; return YES; } *obj = std::ptr::null_mut(); NO } }
}
impl IPlugInterfaceSupportTrait for Host { unsafe fn isPlugInterfaceSupported(&self, iid: *const TUID) -> tresult { let c: [u8; 16] = unsafe { *iid }.map(|b| b as u8); if [IComponent::IID, IAudioProcessor::IID, IEditController::IID, IConnectionPoint::IID, IMidiMapping::IID, INoteExpressionController::IID, IPlugView::IID, IProcessContextRequirements::IID].contains(&c) { YES } else { NO } } }
#[cfg(unix)] enum Handler { Fd(ComPtr<IEventHandler>), Time(ComPtr<ITimerHandler>) }
#[cfg(unix)] struct Send_<T>(T); #[cfg(unix)] unsafe impl<T> Send for Send_<T> {}
#[cfg(unix)] static HANDLERS: Mutex<Vec<(usize, Send_<Handler>)>> = Mutex::new(vec![]);
#[cfg(unix)] static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
#[cfg(unix)] mod runloop { use super::*;
    pub unsafe fn on_fd(h: *mut IEventHandler, fd: i32) -> tresult { let Some(h) = (unsafe { ComRef::from_raw(h) }) else { return NO }; let n = NEXT.fetch_add(1, Relaxed); HANDLERS.lock().unwrap().push((n, Send_(Handler::Fd(h.to_com_ptr())))); BENCH.fds.lock().unwrap().push((fd, 1, n)); YES }
    pub unsafe fn off_fd(h: *mut IEventHandler) -> tresult { let mut l = HANDLERS.lock().unwrap(); let gone: Vec<usize> = l.iter().filter(|x| matches!(&x.1.0, Handler::Fd(p) if p.as_ptr() == h)).map(|x| x.0).collect(); let mut dead = vec![]; for g in &gone { if let Some(i) = l.iter().position(|x| x.0 == *g) { dead.push(l.remove(i)); } } drop(l); BENCH.fds.lock().unwrap().retain(|f| !gone.contains(&f.2)); YES }
    pub unsafe fn on_time(h: *mut ITimerHandler, ms: u64) -> tresult { let Some(h) = (unsafe { ComRef::from_raw(h) }) else { return NO }; let n = NEXT.fetch_add(1, Relaxed); HANDLERS.lock().unwrap().push((n, Send_(Handler::Time(h.to_com_ptr())))); BENCH.timer(ms, n); YES }
    pub unsafe fn off_time(h: *mut ITimerHandler) -> tresult { let mut l = HANDLERS.lock().unwrap(); let gone: Vec<usize> = l.iter().filter(|x| matches!(&x.1.0, Handler::Time(p) if p.as_ptr() == h)).map(|x| x.0).collect(); let mut dead = vec![]; for g in &gone { if let Some(i) = l.iter().position(|x| x.0 == *g) { dead.push(l.remove(i)); } } drop(l); BENCH.timers.lock().unwrap().retain(|f| !gone.contains(&f.who)); YES }
}
#[cfg(unix)] macro_rules! runloop { ($t:ident) => { impl IRunLoopTrait for $t {
    unsafe fn registerEventHandler(&self, h: *mut IEventHandler, fd: FileDescriptor) -> tresult { unsafe { runloop::on_fd(h, fd) } } unsafe fn unregisterEventHandler(&self, h: *mut IEventHandler) -> tresult { unsafe { runloop::off_fd(h) } }
    unsafe fn registerTimer(&self, h: *mut ITimerHandler, ms: TimerInterval) -> tresult { unsafe { runloop::on_time(h, ms as u64) } } unsafe fn unregisterTimer(&self, h: *mut ITimerHandler) -> tresult { unsafe { runloop::off_time(h) } } } } }
#[cfg(unix)] runloop!(Host);
/// The one host object, alive as long as the process.
fn context() -> *mut IHostApplication { static C: std::sync::OnceLock<usize> = std::sync::OnceLock::new(); *C.get_or_init(|| ComWrapper::new(Host).to_com_ptr::<IHostApplication>().unwrap().into_raw() as usize) as *mut IHostApplication }

struct Message { id: RefCell<Vec<u8>>, list: ComPtr<IAttributeList> } impl Class for Message { type Interfaces = (IMessage,); }
impl IMessageTrait for Message { unsafe fn getMessageID(&self) -> FIDString { self.id.borrow().as_ptr() as FIDString } unsafe fn setMessageID(&self, id: FIDString) { let mut v = text(id).into_bytes(); v.push(0); *self.id.borrow_mut() = v; } unsafe fn getAttributes(&self) -> *mut IAttributeList { self.list.as_ptr() } }
enum Attr { Int(i64), Float(f64), Str(Vec<TChar>), Bin(Vec<u8>) }
#[derive(Default)] struct List(RefCell<HashMap<String, Attr>>); impl Class for List { type Interfaces = (IAttributeList,); }
impl IAttributeListTrait for List {
    unsafe fn setInt(&self, id: IAttributeList_::AttrID, v: int64) -> tresult { self.0.borrow_mut().insert(text(id), Attr::Int(v)); YES }
    unsafe fn getInt(&self, id: IAttributeList_::AttrID, v: *mut int64) -> tresult { match self.0.borrow().get(&text(id)) { Some(Attr::Int(x)) => { unsafe { *v = *x }; YES } _ => NO } }
    unsafe fn setFloat(&self, id: IAttributeList_::AttrID, v: f64) -> tresult { self.0.borrow_mut().insert(text(id), Attr::Float(v)); YES }
    unsafe fn getFloat(&self, id: IAttributeList_::AttrID, v: *mut f64) -> tresult { match self.0.borrow().get(&text(id)) { Some(Attr::Float(x)) => { unsafe { *v = *x }; YES } _ => NO } }
    unsafe fn setString(&self, id: IAttributeList_::AttrID, s: *const TChar) -> tresult { let mut v = vec![]; let mut p = s; unsafe { while *p != 0 { v.push(*p); p = p.add(1); } } v.push(0); self.0.borrow_mut().insert(text(id), Attr::Str(v)); YES }
    unsafe fn getString(&self, id: IAttributeList_::AttrID, s: *mut TChar, n: uint32) -> tresult { match self.0.borrow().get(&text(id)) { Some(Attr::Str(x)) => { let k = x.len().min(n as usize / 2); unsafe { std::ptr::copy_nonoverlapping(x.as_ptr(), s, k); if k > 0 { *s.add(k - 1) = 0; } } YES } _ => NO } }
    unsafe fn setBinary(&self, id: IAttributeList_::AttrID, d: *const c_void, n: uint32) -> tresult { let v = unsafe { std::slice::from_raw_parts(d as *const u8, n as usize) }.to_vec(); self.0.borrow_mut().insert(text(id), Attr::Bin(v)); YES }
    unsafe fn getBinary(&self, id: IAttributeList_::AttrID, d: *mut *const c_void, n: *mut uint32) -> tresult { match self.0.borrow().get(&text(id)) { Some(Attr::Bin(x)) => { unsafe { *d = x.as_ptr() as *const c_void; *n = x.len() as u32; } YES } _ => NO } }
}
struct Stream { b: RefCell<(Vec<u8>, usize)> } impl Class for Stream { type Interfaces = (IBStream,); }
impl IBStreamTrait for Stream {
    unsafe fn read(&self, o: *mut c_void, n: int32, got: *mut int32) -> tresult { let mut b = self.b.borrow_mut(); let k = b.0.len().saturating_sub(b.1).min(n.max(0) as usize); unsafe { std::ptr::copy_nonoverlapping(b.0.as_ptr().add(b.1.min(b.0.len())), o as *mut u8, k); if !got.is_null() { *got = k as i32; } } b.1 += k; YES }
    unsafe fn write(&self, i: *mut c_void, n: int32, got: *mut int32) -> tresult { let mut b = self.b.borrow_mut(); let n = n.max(0) as usize; let at = b.1; if b.0.len() < at + n { b.0.resize(at + n, 0); } unsafe { std::ptr::copy_nonoverlapping(i as *const u8, b.0.as_mut_ptr().add(at), n); if !got.is_null() { *got = n as i32; } } b.1 += n; YES }
    unsafe fn seek(&self, p: int64, mode: int32, r: *mut int64) -> tresult { let mut b = self.b.borrow_mut(); let base = match mode { 1 => b.1 as i64, 2 => b.0.len() as i64, _ => 0 }; b.1 = (base + p).max(0) as usize; if !r.is_null() { unsafe { *r = b.1 as i64; } } YES }
    unsafe fn tell(&self, r: *mut int64) -> tresult { if !r.is_null() { unsafe { *r = self.b.borrow().1 as i64; } } YES }
}
fn stream(b: Vec<u8>) -> ComWrapper<Stream> { ComWrapper::new(Stream { b: RefCell::new((b, 0)) }) }
fn raw(s: &ComWrapper<Stream>) -> ComPtr<IBStream> { s.to_com_ptr::<IBStream>().unwrap() }

/// Knobs turned in the window go to the sound this way.
struct Hands { by_id: HashMap<u32, usize>, out: Mutex<rtrb::Producer<(u32, f32)>> } impl Class for Hands { type Interfaces = (IComponentHandler, IComponentHandler2); }
impl IComponentHandlerTrait for Hands { unsafe fn beginEdit(&self, _: ParamID) -> tresult { YES } unsafe fn performEdit(&self, id: ParamID, v: ParamValue) -> tresult { if let Some(i) = self.by_id.get(&id) { let _ = self.out.lock().unwrap().push((*i as u32, v as f32)); BENCH.edited.store(true, Relaxed); } YES } unsafe fn endEdit(&self, _: ParamID) -> tresult { YES }
    unsafe fn restartComponent(&self, f: int32) -> tresult { let f = f as u32; if f & (kReloadComponent | kIoChanged | kLatencyChanged) as u32 != 0 { BENCH.restart.store(true, Relaxed); BENCH.latency.store(true, Relaxed); } if f & kParamValuesChanged as u32 != 0 { BENCH.values.store(true, Relaxed); BENCH.edited.store(true, Relaxed); } if f & kParamTitlesChanged as u32 != 0 { BENCH.rescan.store(true, Relaxed); } YES } }
impl IComponentHandler2Trait for Hands { unsafe fn setDirty(&self, _: TBool) -> tresult { BENCH.edited.store(true, Relaxed); YES } unsafe fn requestOpenEditor(&self, _: FIDString) -> tresult { NO } unsafe fn startGroupEdit(&self) -> tresult { YES } unsafe fn finishGroupEdit(&self) -> tresult { YES } }

struct Frame; #[cfg(unix)] impl Class for Frame { type Interfaces = (IPlugFrame, IRunLoop); } #[cfg(windows)] impl Class for Frame { type Interfaces = (IPlugFrame,); }
#[cfg(unix)] runloop!(Frame);
impl IPlugFrameTrait for Frame { unsafe fn resizeView(&self, view: *mut IPlugView, r: *mut ViewRect) -> tresult { unsafe { let q = &mut *r; let (w, h) = ((q.right - q.left).max(1), (q.bottom - q.top).max(1)); BENCH.resize.store((w as u64) << 32 | h as u64, Relaxed); if let Some(v) = ComRef::from_raw(view) { v.onSize(r); } } YES } }

// Lists the sound thread fills without asking for memory. --------------------------------------
struct Queue { d: UnsafeCell<(u32, [(i32, f64); 16], usize)> } impl Class for Queue { type Interfaces = (IParamValueQueue,); }
impl IParamValueQueueTrait for Queue { unsafe fn getParameterId(&self) -> ParamID { unsafe { (*self.d.get()).0 } } unsafe fn getPointCount(&self) -> int32 { unsafe { (*self.d.get()).2 as i32 } }
    unsafe fn getPoint(&self, i: int32, at: *mut int32, v: *mut ParamValue) -> tresult { unsafe { let d = &*self.d.get(); if i < 0 || i as usize >= d.2 { return NO; } *at = d.1[i as usize].0; *v = d.1[i as usize].1; } YES }
    unsafe fn addPoint(&self, at: int32, v: ParamValue, i: *mut int32) -> tresult { unsafe { let d = &mut *self.d.get(); let k = d.2.min(15); d.1[k] = (at, v); d.2 = k + 1; if !i.is_null() { *i = k as i32; } } YES } }
struct Changes { q: Vec<ComWrapper<Queue>>, n: UnsafeCell<usize> } impl Class for Changes { type Interfaces = (IParameterChanges,); }
impl Changes { fn new(n: usize) -> ComWrapper<Changes> { ComWrapper::new(Changes { q: (0..n).map(|_| ComWrapper::new(Queue { d: UnsafeCell::new((0, [(0, 0.0); 16], 0)) })).collect(), n: UnsafeCell::new(0) }) }
    fn clear(&self) { unsafe { *self.n.get() = 0; } } fn add(&self, id: u32, at: i32, v: f64) { unsafe { let n = &mut *self.n.get(); if *n >= self.q.len() { return; } *self.q[*n].d.get() = (id, [(at, v); 16], 1); *n += 1; } }
    fn each(&self, mut f: impl FnMut(u32, f64)) { unsafe { for q in &self.q[..*self.n.get()] { let d = &*q.d.get(); if d.2 > 0 { f(d.0, d.1[d.2 - 1].1); } } } } }
impl IParameterChangesTrait for Changes { unsafe fn getParameterCount(&self) -> int32 { unsafe { *self.n.get() as i32 } } unsafe fn getParameterData(&self, i: int32) -> *mut IParamValueQueue { unsafe { if i < 0 || i as usize >= *self.n.get() { return std::ptr::null_mut(); } self.q[i as usize].as_com_ref::<IParamValueQueue>().unwrap().as_ptr() } }
    unsafe fn addParameterData(&self, id: *const ParamID, i: *mut int32) -> *mut IParamValueQueue { unsafe { let n = &mut *self.n.get(); if *n >= self.q.len() { return std::ptr::null_mut(); } *self.q[*n].d.get() = (*id, [(0, 0.0); 16], 0); *n += 1; if !i.is_null() { *i = *n as i32 - 1; } self.q[*n - 1].as_com_ref::<IParamValueQueue>().unwrap().as_ptr() } } }
struct Events(UnsafeCell<Vec<Event>>); impl Class for Events { type Interfaces = (IEventList,); }
impl IEventListTrait for Events { unsafe fn getEventCount(&self) -> int32 { unsafe { (*self.0.get()).len() as i32 } } unsafe fn getEvent(&self, i: int32, e: *mut Event) -> tresult { unsafe { match (&*self.0.get()).get(i as usize) { Some(x) => { *e = *x; YES } None => NO } } } unsafe fn addEvent(&self, e: *mut Event) -> tresult { unsafe { let v = &mut *self.0.get(); if v.len() < v.capacity() { v.push(*e); } } YES } }

// The plugin itself. ---------------------------------------------------------------------------
struct Knob { id: u32, steps: i32 }
pub struct Vst { comp: ComPtr<IComponent>, proc_: ComPtr<IAudioProcessor>, ctl: ComPtr<IEditController>, view: Option<ComPtr<IPlugView>>, frame: ComPtr<IPlugFrame>, knobs: Arc<Vec<Knob>>, sr: f64, face: bool, _hands: ComWrapper<Hands>, _lib: Lib, shown: Vec<(dsp::AtomF, AtomicBool)> }
struct Bus { ch: Vec<Vec<f32>>, ptr: Vec<*mut f32> }
pub struct VstSound { proc_: ComPtr<IAudioProcessor>, comp: ComPtr<IComponent>, knobs: Arc<Vec<Knob>>, by_id: Arc<HashMap<u32, usize>>, voices: Voices, ins: Vec<Bus>, outs: Vec<Bus>, in_b: Vec<AudioBusBuffers>, out_b: Vec<AudioBusBuffers>, turns: ComWrapper<Changes>, back: ComWrapper<Changes>, ev: ComWrapper<Events>, ev_out: ComWrapper<Events>, edits: rtrb::Consumer<(u32, f32)>, bend: Option<u32>, wheel: Option<u32>, sr: f64, at: i64, going: bool, hears: bool }
unsafe impl Send for VstSound {}

pub fn open(path: &Path, uid: &str, sr: f32) -> Result<(Vst, VstSound), String> { unsafe {
    let lib = open_lib(path)?; let cid = unhex(uid).ok_or("no such plugin")?; let f = &*lib.factory;
    let make = |cid: &TUID, iid: &[u8; 16]| { let mut o: *mut c_void = std::ptr::null_mut(); if f.createInstance(cid.as_ptr(), iid.as_ptr() as FIDString, &mut o) == YES && !o.is_null() { Some(o) } else { None } };
    let comp = ComPtr::from_raw(make(&cid, &IComponent::IID).ok_or("The file no longer holds this plugin.")? as *mut IComponent).unwrap(); let host = context() as *mut FUnknown;
    if comp.initialize(host) != YES { return Err("The plugin refused to start.".into()); }
    let proc_ = comp.cast::<IAudioProcessor>().ok_or("The plugin makes no sound.")?;
    let ctl = match comp.cast::<IEditController>() { Some(c) => c, None => { let mut id: TUID = [0; 16]; if comp.getControllerClassId(&mut id) != YES { return Err("The plugin has no controls.".into()); } let c = ComPtr::from_raw(make(&id, &IEditController::IID).ok_or("The plugin has no controls.")? as *mut IEditController).unwrap(); c.initialize(host);
        if let (Some(a), Some(b)) = (comp.cast::<IConnectionPoint>(), c.cast::<IConnectionPoint>()) { a.connect(b.as_ptr()); b.connect(a.as_ptr()); } c } };
    let mut knobs = vec![]; for i in 0..ctl.getParameterCount() { let mut p: ParameterInfo = std::mem::zeroed(); ctl.getParameterInfo(i, &mut p); knobs.push(Knob { id: p.id, steps: p.stepCount }); }
    let by_id: HashMap<u32, usize> = knobs.iter().enumerate().map(|(i, k)| (k.id, i)).collect(); let (tx, rx) = rtrb::RingBuffer::new(4096); let hands = ComWrapper::new(Hands { by_id: by_id.clone(), out: Mutex::new(tx) }); ctl.setComponentHandler(hands.to_com_ptr::<IComponentHandler>().unwrap().into_raw());
    { let s = stream(vec![]); let p = raw(&s); if comp.getState(p.as_ptr()) == YES { s.b.borrow_mut().1 = 0; ctl.setComponentState(p.as_ptr()); } }
    let map_cc = |cc: i16| { let m = ctl.cast::<IMidiMapping>()?; let mut id = 0; (m.getMidiControllerAssignment(0, 0, cc, &mut id) == YES).then_some(id) }; let (bend, wheel) = (map_cc(kPitchBend as i16), map_cc(kCtrlModWheel as i16));
    let (ni, no) = (comp.getBusCount(kAudio as i32, kInput as i32), comp.getBusCount(kAudio as i32, kOutput as i32)); let mut si = vec![SpeakerArr::kStereo; ni.max(0) as usize]; let mut so = vec![SpeakerArr::kStereo; no.max(0) as usize]; proc_.setBusArrangements(si.as_mut_ptr(), ni, so.as_mut_ptr(), no);
    let buses = |dir: i32, n: i32| -> Vec<Bus> { (0..n).map(|i| { let mut b: BusInfo = std::mem::zeroed(); comp.getBusInfo(kAudio as i32, dir, i, &mut b); let mut a: SpeakerArrangement = 0; let c = if proc_.getBusArrangement(dir, i, &mut a) == YES { a.count_ones() } else { b.channelCount.max(0) as u32 }; let on = i == 0 || dir == kInput as i32 && i == 1; comp.activateBus(kAudio as i32, dir, i, on as TBool); let mut ch: Vec<Vec<f32>> = (0..c).map(|_| vec![0.0; MAX]).collect(); let ptr = ch.iter_mut().map(|c| c.as_mut_ptr()).collect(); Bus { ch, ptr } }).collect() };
    let mut ins = buses(kInput as i32, ni); let mut outs = buses(kOutput as i32, no); let hears = comp.getBusCount(kEvent as i32, kInput as i32) > 0; for i in 0..comp.getBusCount(kEvent as i32, kInput as i32) { comp.activateBus(kEvent as i32, kInput as i32, i, 1); }
    let buf = |v: &mut Vec<Bus>| v.iter_mut().map(|b| { let mut x: AudioBusBuffers = std::mem::zeroed(); x.numChannels = b.ch.len() as i32; x.__field0.channelBuffers32 = b.ptr.as_mut_ptr() as *mut *mut _; x }).collect::<Vec<_>>(); let (in_b, out_b) = (buf(&mut ins), buf(&mut outs));
    let knobs = Arc::new(knobs); let by_id = Arc::new(by_id);
    let v = Vst { comp: comp.clone(), proc_: proc_.clone(), ctl, view: None, frame: ComWrapper::new(Frame).to_com_ptr().unwrap(), knobs: knobs.clone(), sr: sr as f64, face: false, _hands: hands, _lib: lib, shown: vec![] };
    v.up()?; let _ = &v.shown;
    let s = VstSound { proc_, comp, knobs, by_id, voices: Voices::new(bend.is_some()), ins, outs, in_b, out_b, turns: Changes::new(1100), back: Changes::new(256), ev: ComWrapper::new(Events(UnsafeCell::new(Vec::with_capacity(4096)))), ev_out: ComWrapper::new(Events(UnsafeCell::new(Vec::with_capacity(1024)))), edits: rx, bend, wheel, sr: sr as f64, at: 0, going: false, hears };
    let mut v = v; v.face = ComPtr::from_raw(v.ctl.createView(c"editor".as_ptr())).is_some_and(|x| x.isPlatformTypeSupported(PLACE) == YES); Ok((v, s))
} }
use vst3::Steinberg::Vst::SpeakerArr;
#[cfg(unix)] const PLACE: FIDString = kPlatformTypeX11EmbedWindowID; #[cfg(windows)] const PLACE: FIDString = kPlatformTypeHWND;
impl Vst {
    fn up(&self) -> Result<(), String> { unsafe { let mut s = ProcessSetup { processMode: kRealtime as i32, symbolicSampleSize: kSample32 as i32, maxSamplesPerBlock: MAX as i32, sampleRate: self.sr }; let r = self.proc_.setupProcessing(&mut s); if r != YES && r != kNotImplemented as tresult { return Err("The plugin can't run at this rate.".into()); } let r = self.comp.setActive(1); if r != YES && r != kNotImplemented as tresult { return Err("The plugin refused to start.".into()); } Ok(()) } }
}
impl Plug for Vst {
    fn params(&self) -> Vec<Param> { (0..self.knobs.len()).map(|i| unsafe { let mut p: ParameterInfo = std::mem::zeroed(); self.ctl.getParameterInfo(i as i32, &mut p); let t = wide128(&p.title); let f = p.flags as u32; Param { hidden: f & (kIsReadOnly | kIsHidden) as u32 != 0 || f & kCanAutomate as u32 == 0 || t.is_empty() || t.starts_with("MIDI CC "), name: t, group: String::new(), def: p.defaultNormalizedValue as f32, steps: p.stepCount.max(0) as u32 } }).collect() }
    fn value(&self, i: usize) -> f32 { self.knobs.get(i).map_or(0.0, |k| unsafe { self.ctl.getParamNormalized(k.id) } as f32) }
    fn text(&self, i: usize, v: f32) -> String { let Some(k) = self.knobs.get(i) else { return String::new() }; unsafe { let mut s: String128 = [0; 128]; if self.ctl.getParamStringByValue(k.id, v as f64, &mut s) == YES { wide128(&s) } else { format!("{v:.2}") } } }
    fn save(&mut self) -> Vec<u8> { unsafe { let (a, b) = (stream(vec![]), stream(vec![])); self.comp.getState(raw(&a).as_ptr()); self.ctl.getState(raw(&b).as_ptr()); let a = a.b.borrow(); let b = b.b.borrow(); let mut o = (a.0.len() as u32).to_le_bytes().to_vec(); o.extend(&a.0); o.extend(&b.0); o } }
    fn load(&mut self, b: &[u8]) -> bool { if b.len() < 4 { return false; } let n = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize; if b.len() < 4 + n { return false; } unsafe { let c = b[4..4 + n].to_vec(); let ok = self.comp.setState(raw(&stream(c.clone())).as_ptr()); self.ctl.setComponentState(raw(&stream(c)).as_ptr()); if b.len() > 4 + n { self.ctl.setState(raw(&stream(b[4 + n..].to_vec())).as_ptr()); } ok == YES } }
    fn latency(&self) -> u32 { unsafe { self.proc_.getLatencySamples() } }
    fn has_face(&self) -> bool { self.face }
    fn face_open(&mut self, parent: u64, scale: f32) -> Option<(u32, u32)> { unsafe { let v = ComPtr::from_raw(self.ctl.createView(c"editor".as_ptr()))?; if v.isPlatformTypeSupported(PLACE) != YES { return None; } v.setFrame(self.frame.as_ptr()); if scale != 1.0 && let Some(s) = v.cast::<IPlugViewContentScaleSupport>() { s.setContentScaleFactor(scale); }
        let mut r: ViewRect = std::mem::zeroed(); v.getSize(&mut r); if v.attached(parent as *mut c_void, PLACE) != YES { v.setFrame(std::ptr::null_mut()); return None; } let mut q: ViewRect = std::mem::zeroed(); if v.getSize(&mut q) == YES && q.right > q.left { r = q; } self.view = Some(v); Some(((r.right - r.left).max(64) as u32, (r.bottom - r.top).max(32) as u32)) } }
    fn face_close(&mut self) { if let Some(v) = self.view.take() { unsafe { v.removed(); v.setFrame(std::ptr::null_mut()); } } }
    fn face_can_resize(&self) -> bool { self.view.as_ref().is_some_and(|v| unsafe { v.canResize() == YES }) }
    fn face_size(&mut self, w: u32, h: u32) -> (u32, u32) { let Some(v) = &self.view else { return (w, h) }; let mut r = ViewRect { left: 0, top: 0, right: w as i32, bottom: h as i32 }; unsafe { v.checkSizeConstraint(&mut r); v.onSize(&mut r); } ((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32) }
    fn idle(&mut self, b: &Bench) { if let Some(s) = b.shown.get() { for (k, s) in self.knobs.iter().zip(s) { if s.1.swap(false, AcqRel) { unsafe { self.ctl.setParamNormalized(k.id, s.0.get() as f64); } } } } }
    #[cfg(unix)] fn on_fd(&mut self, who: usize, fd: i32, _: u32) { let h = { HANDLERS.lock().unwrap().iter().find(|h| h.0 == who).and_then(|h| if let Handler::Fd(p) = &h.1.0 { Some(p.clone()) } else { None }) }; if let Some(h) = h { unsafe { h.onFDIsSet(fd); } } }
    #[cfg(unix)] fn on_timer(&mut self, who: usize, _: u32) { let h = { HANDLERS.lock().unwrap().iter().find(|h| h.0 == who).and_then(|h| if let Handler::Time(p) = &h.1.0 { Some(p.clone()) } else { None }) }; if let Some(h) = h { unsafe { h.onTimer(); } } }
    #[cfg(windows)] fn on_fd(&mut self, _: usize, _: i32, _: u32) {} #[cfg(windows)] fn on_timer(&mut self, _: usize, _: u32) {}
    fn restart(&mut self) { unsafe { self.comp.setActive(0); } let _ = self.up(); }
}
impl Sound for VstSound {
    fn start(&mut self) { if !self.going { unsafe { self.proc_.setProcessing(1); } self.going = true; } }
    fn stop(&mut self) { if self.going { unsafe { self.proc_.setProcessing(0); } self.going = false; } }
    fn reset(&mut self) { let _ = &self.comp; self.stop(); self.start(); self.voices.clear(); }
    fn run(&mut self, b: &mut Block, m: &Map) { unsafe {
        let n = b.frames as usize; self.turns.clear(); self.back.clear(); let ev = &mut *self.ev.0.get(); ev.clear(); (*self.ev_out.0.get()).clear();
        while let Ok((i, v)) = self.edits.pop() { self.turns.add(self.knobs[i as usize].id, 0, v as f64); m.tell(i, v); }
        for t in &b.turn[..b.turns as usize] { if let Some(k) = self.knobs.get(t.i as usize) { let v = if k.steps > 0 { (t.v * k.steps as f32).round() / k.steps as f32 } else { t.v }; self.turns.add(k.id, 0, v as f64); BENCH.show(t.i as usize, v); } }
        let (turns, bend, wheel) = (&self.turns, self.bend, self.wheel);
        if self.hears { self.voices.work(b, self.sr as f32, |at, a| { if ev.len() + 1 >= ev.capacity() { return; } let mut e: Event = std::mem::zeroed(); e.sampleOffset = at as i32;
            match a { Act::On { id, key, vel } => { e.r#type = kNoteOnEvent as u16; e.__field0.noteOn = NoteOnEvent { channel: 0, pitch: key, tuning: 0.0, velocity: vel, length: 0, noteId: id }; }
                Act::Off { id, key } | Act::Choke { id, key } => { e.r#type = kNoteOffEvent as u16; e.__field0.noteOff = NoteOffEvent { channel: 0, pitch: key, velocity: 0.5, noteId: id, tuning: 0.0 }; }
                Act::Tune { id, semis, .. } => { e.r#type = kNoteExpressionValueEvent as u16; e.__field0.noteExpressionValue = NoteExpressionValueEvent { typeId: kTuningTypeID as u32, noteId: id, value: (0.5 + semis as f64 / 240.0).clamp(0.0, 1.0) }; }
                Act::Pan { id, pan, .. } => { e.r#type = kNoteExpressionValueEvent as u16; e.__field0.noteExpressionValue = NoteExpressionValueEvent { typeId: kPanTypeID as u32, noteId: id, value: (pan as f64 * 0.5 + 0.5).clamp(0.0, 1.0) }; }
                Act::Bend(v) => { if let Some(i) = bend { turns.add(i, at as i32, (0.5 + v as f64 / 4.0).clamp(0.0, 1.0)); } return; } Act::Wheel(v) => { if let Some(i) = wheel { turns.add(i, at as i32, v.clamp(0.0, 1.0) as f64); } return; } } ev.push(e); }); }
        for (i, p) in self.ins.iter_mut().enumerate() { let one = p.ch.len() == 1; for (c, x) in p.ch.iter_mut().enumerate() { let from: Option<&[f32; MAX]> = if c > 1 { None } else if i == 0 { Some(&b.sound[c]) } else if i == 1 && b.side != 0 { Some(&b.beside[c]) } else { None }; match from { Some(f) => x[..n].copy_from_slice(&f[..n]), None => x[..n].fill(0.0) } if one && i == 0 { for (x, r) in x[..n].iter_mut().zip(&b.sound[1]) { *x = (*x + r) * 0.5; } } } self.in_b[i].silenceFlags = 0; }
        let mut c: ProcessContext = std::mem::zeroed(); let beat = b.beat.max(0.0); c.state = (kProjectTimeMusicValid | kTempoValid | kBarPositionValid | kTimeSigValid | kContTimeValid) as u32 | if b.playing != 0 { kPlaying as u32 } else { 0 }; c.sampleRate = self.sr; c.projectTimeSamples = (beat * 60.0 / b.tempo as f64 * self.sr) as i64; c.continousTimeSamples = self.at; c.projectTimeMusic = beat; c.barPositionMusic = (beat / 4.0).floor() * 4.0; c.tempo = b.tempo as f64; c.timeSigNumerator = 4; c.timeSigDenominator = 4;
        for o in &mut self.out_b { o.silenceFlags = 0; }
        let mut d = ProcessData { processMode: kRealtime as i32, symbolicSampleSize: kSample32 as i32, numSamples: n as i32, numInputs: self.in_b.len() as i32, numOutputs: self.out_b.len() as i32, inputs: self.in_b.as_mut_ptr(), outputs: self.out_b.as_mut_ptr(), inputParameterChanges: self.turns.as_com_ref::<IParameterChanges>().unwrap().as_ptr(), outputParameterChanges: self.back.as_com_ref::<IParameterChanges>().unwrap().as_ptr(), inputEvents: self.ev.as_com_ref::<IEventList>().unwrap().as_ptr(), outputEvents: self.ev_out.as_com_ref::<IEventList>().unwrap().as_ptr(), processContext: &mut c };
        let ok = self.going && { let r = self.proc_.process(&mut d); r == YES || r == kNotImplemented as tresult }; self.at += n as i64;
        self.back.each(|id, v| if let Some(i) = self.by_id.get(&id) { BENCH.show(*i, v as f32); });
        match self.outs.first() { Some(o) if ok && !o.ch.is_empty() => { let r = if o.ch.len() > 1 { 1 } else { 0 }; b.sound[0][..n].copy_from_slice(&o.ch[0][..n]); b.sound[1][..n].copy_from_slice(&o.ch[r][..n]); } _ => { b.sound[0][..n].fill(0.0); b.sound[1][..n].fill(0.0); } }
    } }
}
