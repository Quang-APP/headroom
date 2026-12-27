//! WASAPI. Shared with other programs at the shortest period the card allows, or the card for this app alone.
use super::*;
use ::windows::{Win32::{Devices::FunctionDiscovery::PKEY_Device_FriendlyName, Foundation::*, Media::{Audio::*, KernelStreaming::*, Multimedia::*}, System::{Com::{StructuredStorage::PropVariantToStringAlloc, *}, Threading::*}}, core::*};
use std::sync::{Arc, atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}, mpsc};

struct Shared { stop: AtomicBool, dead: AtomicBool, frames: AtomicU32, delay: AtomicU32, alone: AtomicBool }
pub struct Line { shared: Arc<Shared>, th: Option<std::thread::JoinHandle<Core>> }
/// How samples lie in the card's own buffer.
#[derive(Clone, Copy, PartialEq, Debug)] enum Kind { Float, I16, I24, I32 }
#[derive(Clone, Copy)] struct Form { kind: Kind, chans: usize }

fn enumerator() -> Result<IMMDeviceEnumerator> { unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } }
fn device(id: &str, input: bool) -> Result<IMMDevice> { let e = enumerator()?; let way = if input { eCapture } else { eRender }; unsafe { if !id.is_empty() && let Ok(d) = e.GetDevice(&HSTRING::from(id)) && d.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE) { return Ok(d); } e.GetDefaultAudioEndpoint(way, eConsole) } }
fn form(f: &WAVEFORMATEXTENSIBLE) -> Option<Form> {
    let w = f.Format; let (tag, bits, chans, extra) = (w.wFormatTag as u32, w.wBitsPerSample, w.nChannels as usize, w.cbSize); let sub = f.SubFormat; let valid = unsafe { f.Samples.wValidBitsPerSample };
    let float = tag == WAVE_FORMAT_IEEE_FLOAT || tag == WAVE_FORMAT_EXTENSIBLE && extra >= 22 && sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT; let kind = match (float, bits) { (true, 32) => Kind::Float, (false, 16) => Kind::I16, (false, 24) => Kind::I24, (false, 32) => Kind::I32, _ => return None }; let _ = valid; Some(Form { kind, chans })
}
fn wave(rate: u32, chans: u16, bits: u16, valid: u16, float: bool) -> WAVEFORMATEXTENSIBLE {
    let block = chans * bits / 8; WAVEFORMATEXTENSIBLE { Format: WAVEFORMATEX { wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16, nChannels: chans, nSamplesPerSec: rate, nAvgBytesPerSec: rate * block as u32, nBlockAlign: block, wBitsPerSample: bits, cbSize: 22 }, Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: valid }, dwChannelMask: if chans == 1 { 4 } else { 3 }, SubFormat: if float { KSDATAFORMAT_SUBTYPE_IEEE_FLOAT } else { KSDATAFORMAT_SUBTYPE_PCM } }
}
/// The format the system mixes in, copied out.
unsafe fn mix(c: &IAudioClient) -> Result<WAVEFORMATEXTENSIBLE> { unsafe { let p = c.GetMixFormat()?; let mut f = WAVEFORMATEXTENSIBLE::default(); let n = size_of::<WAVEFORMATEX>() + (*p).cbSize as usize; std::ptr::copy_nonoverlapping(p as *const u8, &mut f as *mut _ as *mut u8, n.min(size_of::<WAVEFORMATEXTENSIBLE>())); CoTaskMemFree(Some(p as _)); Ok(f) } }

struct Out { client: IAudioClient, render: IAudioRenderClient, form: Form, buffer: u32, alone: bool, event: HANDLE }
unsafe fn open_out(s: &Setup) -> Result<Out> { unsafe {
    let d = device(&s.to, false)?; let event = CreateEventW(None, false, false, None)?;
    if s.alone { for (bits, valid, float) in [(32, 32, true), (32, 24, false), (24, 24, false), (32, 32, false), (16, 16, false)] {
        let f = wave(s.rate, 2, bits, valid, float); let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?; if c.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &f.Format, None) != S_OK { continue; }
        let mut least = 0i64; c.GetDevicePeriod(None, Some(&mut least))?; let mut per = (s.frames as i64 * 10_000_000 / s.rate as i64).max(least); let mut c = c; let mut r = c.Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, per, per, &f.Format, None);
        // The card wants whole blocks of its own size: ask again with the size it names.
        if r.as_ref().is_err_and(|e| e.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED) { let n = c.GetBufferSize()?; per = (n as f64 * 1e7 / s.rate as f64 + 0.5) as i64; c = d.Activate(CLSCTX_ALL, None)?; r = c.Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, per, per, &f.Format, None); }
        if r.is_err() { continue; } c.SetEventHandle(event)?; let buffer = c.GetBufferSize()?; return Ok(Out { render: c.GetService()?, client: c, form: form(&f).unwrap(), buffer, alone: true, event }); } }
    let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?; let f = mix(&c)?;
    // The short way, when the card runs at the song's rate.
    if f.Format.nSamplesPerSec == s.rate && let Some(fo) = form(&f) && let Ok(c3) = c.cast::<IAudioClient3>() {
        let (mut def, mut step, mut least, mut most) = (0, 0, 0, 0); if c3.GetSharedModeEnginePeriod(&f.Format, &mut def, &mut step, &mut least, &mut most).is_ok() && step > 0 { let per = (s.frames.div_ceil(step) * step).clamp(least, most);
            if c3.InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, per, &f.Format, None).is_ok() { c3.SetEventHandle(event)?; let buffer = c3.GetBufferSize()?; return Ok(Out { render: c3.GetService()?, client: c3.cast()?, form: fo, buffer, alone: false, event }); } } }
    let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?; let f = wave(s.rate, 2, 32, 32, true); let len = s.frames as i64 * 2 * 10_000_000 / s.rate as i64;
    c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, len, 0, &f.Format, None)?; c.SetEventHandle(event)?; let buffer = c.GetBufferSize()?; Ok(Out { render: c.GetService()?, client: c, form: Form { kind: Kind::Float, chans: 2 }, buffer, alone: false, event })
} }
struct In { client: IAudioClient, cap: IAudioCaptureClient, l: Vec<f32>, r: Vec<f32> }
unsafe fn open_in(s: &Setup) -> Result<In> { unsafe {
    let d = device(&s.from, true)?; let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?; let f = wave(s.rate, 2, 32, 32, true); c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 1_000_000, 0, &f.Format, None)?; c.Start()?; Ok(In { cap: c.GetService()?, client: c, l: Vec::with_capacity(48000), r: Vec::with_capacity(48000) })
} }
impl In {
    unsafe fn fetch(&mut self) { unsafe { while self.cap.GetNextPacketSize().is_ok_and(|n| n > 0) { let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32); if self.cap.GetBuffer(&mut p, &mut n, &mut flags, None, None).is_err() { return; } let quiet = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0; if self.l.len() < 40000 { let b = std::slice::from_raw_parts(p as *const f32, n as usize * 2); for x in b.chunks_exact(2) { self.l.push(if quiet { 0.0 } else { x[0] }); self.r.push(if quiet { 0.0 } else { x[1] }); } } let _ = self.cap.ReleaseBuffer(n); } } }
}
/// Writes both sides in the card's own way. Extra loudspeakers stay silent.
unsafe fn put(p: *mut u8, f: Form, l: &[f32], r: &[f32]) { unsafe {
    let n = l.len(); let size = match f.kind { Kind::I16 => 2, Kind::I24 => 3, _ => 4 }; let step = size * f.chans; std::ptr::write_bytes(p, 0, n * step);
    for i in 0..n { for c in 0..f.chans.min(2) { let x = if f.chans == 1 { (l[i] + r[i]) * 0.5 } else if c == 0 { l[i] } else { r[i] }; let q = p.add(i * step + c * size); let x = x.clamp(-1.0, 1.0); match f.kind { Kind::Float => (q as *mut f32).write_unaligned(x), Kind::I16 => (q as *mut i16).write_unaligned((x * 32767.0) as i16), Kind::I24 => { let v = (x * 8388607.0) as i32; std::ptr::copy_nonoverlapping(v.to_le_bytes().as_ptr(), q, 3); } Kind::I32 => (q as *mut i32).write_unaligned((x as f64 * 2147483647.0) as i32) } } }
} }
unsafe fn run(o: Out, mut mic: Option<In>, core: &mut Core, sh: &Shared, frames: u32) -> Result<()> { unsafe {
    let (mut l, mut r) = (vec![0.0f32; o.buffer as usize], vec![0.0f32; o.buffer as usize]); if let Ok(p) = o.render.GetBuffer(o.buffer) { let _ = p; o.render.ReleaseBuffer(o.buffer, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?; } o.client.Start()?; let mut least = usize::MAX; let mut seen = 0u32;
    while !sh.stop.load(Relaxed) {
        if WaitForSingleObject(o.event, 500) != WAIT_OBJECT_0 { o.client.GetCurrentPadding()?; seen += 1; if seen > 4 { return Err(Error::from(E_FAIL)); } continue; } seen = 0; let free = if o.alone { o.buffer } else { o.buffer - o.client.GetCurrentPadding()? }; let n = free as usize; if n == 0 { continue; }
        let p = o.render.GetBuffer(free)?; if let Some(m) = &mut mic { m.fetch(); } if n < least { least = n; } sh.frames.store(n as u32, Relaxed);
        // The microphone runs on its own clock: keep a little in hand, and let go of what has piled up.
        let input = mic.as_mut().and_then(|m| { let extra = m.l.len().saturating_sub(n * 3 + frames as usize * 2); if extra > 0 { m.l.drain(..extra); m.r.drain(..extra); } (m.l.len() >= n).then(|| (&m.l[..n], &m.r[..n])) }); let had = input.is_some(); core.render(&mut l[..n], &mut r[..n], input); if had && let Some(m) = &mut mic { m.l.drain(..n); m.r.drain(..n); }
        put(p, o.form, &l[..n], &r[..n]); o.render.ReleaseBuffer(free, 0)?;
    }
    let _ = o.client.Stop(); if let Some(m) = &mic { let _ = m.client.Stop(); } let _ = CloseHandle(o.event); Ok(())
} }
impl Line {
    pub fn open(core: Core, s: &Setup) -> std::result::Result<Line, (Core, String)> {
        let shared = Arc::new(Shared { stop: false.into(), dead: false.into(), frames: s.frames.into(), delay: 0.into(), alone: false.into() }); let (sh, s) = (shared.clone(), s.clone()); let (tx, rx) = mpsc::channel::<Option<String>>();
        let th = std::thread::Builder::new().name("sound".into()).spawn(move || { let mut core = core; unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED); let o = match open_out(&s) { Ok(o) => o, Err(e) => { let _ = tx.send(Some(e.message())); return core; } }; let mic = if s.input { open_in(&s).ok() } else { None }; let wait = o.client.GetStreamLatency().unwrap_or(0) as f32 * 1e-7 + if o.alone { 1.0 } else { 1.0 } * o.buffer.min(s.frames * 2) as f32 / s.rate as f32; sh.delay.store(wait.to_bits(), Relaxed); sh.alone.store(o.alone, Relaxed); let _ = tx.send(None); desk::hurry(s.frames, s.rate);
            if run(o, mic, &mut core, &sh, s.frames).is_err() { sh.dead.store(true, Relaxed); } } core }).unwrap();
        match rx.recv() { Ok(None) => Ok(Line { shared, th: Some(th) }), Ok(Some(e)) => Err((th.join().unwrap(), e)), Err(_) => Err((th.join().unwrap(), "The sound card didn't answer".into())) }
    }
    pub fn status(&self) -> Status { let s = &self.shared; let dead = s.dead.load(Relaxed); Status { running: !dead, failed: dead.then(|| "The sound card went away".to_string()), system: if s.alone.load(Relaxed) { "WASAPI alone" } else { "WASAPI" }, frames: s.frames.load(Relaxed), delay: f32::from_bits(s.delay.load(Relaxed)) } }
    pub fn close(mut self) -> Core { self.shared.stop.store(true, Relaxed); self.th.take().unwrap().join().unwrap() }
}
pub fn places() -> Vec<Place> {
    // Another thread, because the one that asks may have set up COM its own way.
    std::thread::spawn(|| { let mut v = vec![]; unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); let Ok(e) = enumerator() else { return v }; for (way, input) in [(eRender, false), (eCapture, true)] { let Ok(l) = e.EnumAudioEndpoints(way, DEVICE_STATE_ACTIVE) else { continue }; for i in 0..l.GetCount().unwrap_or(0) { let mut one = || -> Result<Place> { let d = l.Item(i)?; let id = d.GetId()?; let s = id.to_string().unwrap_or_default(); CoTaskMemFree(Some(id.0 as _)); let p = d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?; let n = PropVariantToStringAlloc(&p)?; let name = n.to_string().unwrap_or_default(); CoTaskMemFree(Some(n.0 as _)); Ok(Place { id: s, name, input }) }; if let Ok(p) = one() { v.push(p); } } } } v }).join().unwrap_or_default()
}
