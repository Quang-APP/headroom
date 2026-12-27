use super::*;
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_void};
type Cb = unsafe extern "C" fn(*mut c_void, *mut f32, *mut f32, *const f32, *const f32, u32, u32);
#[repr(C)] struct Pw { _p: [u8; 0] }
#[repr(C)] struct Alsa { _p: [u8; 0] }
unsafe extern "C" {
    fn hr_pw_open(rate: u32, frames: u32, to: *const c_char, from: *const c_char, input: c_int, cb: Cb, user: *mut c_void) -> *mut Pw; fn hr_pw_close(h: *mut Pw); fn hr_pw_state(h: *mut Pw) -> c_int; fn hr_pw_frames(h: *mut Pw) -> u32; fn hr_pw_delay(h: *mut Pw) -> c_long;
    fn hr_pw_list(cb: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, c_int), user: *mut c_void) -> c_int;
    fn hr_alsa_open(rate: u32, frames: u32, cb: Cb, user: *mut c_void) -> *mut Alsa; fn hr_alsa_close(h: *mut Alsa); fn hr_alsa_dead(h: *mut Alsa) -> c_int;
}
enum Way { Pw(*mut Pw), Alsa(*mut Alsa) }
pub struct Line { way: Way, core: *mut Core, frames: u32, rate: u32 }
unsafe impl Send for Line {}
unsafe extern "C" fn fill(u: *mut c_void, l: *mut f32, r: *mut f32, il: *const f32, ir: *const f32, n: u32, _: u32) {
    // Safety: `u` is the boxed core, which only this thread touches while the line is open; the buffers hold `n` frames.
    unsafe { let c = &mut *(u as *mut Core); let n = n as usize; let input = (!il.is_null()).then(|| (std::slice::from_raw_parts(il, n), std::slice::from_raw_parts(ir, n))); c.render(std::slice::from_raw_parts_mut(l, n), std::slice::from_raw_parts_mut(r, n), input); }
}
impl Line {
    pub fn open(core: Core, s: &Setup) -> Result<Line, (Core, String)> {
        let core = Box::into_raw(Box::new(core)); let (to, from) = (CString::new(s.to.as_str()).unwrap_or_default(), CString::new(s.from.as_str()).unwrap_or_default());
        let p = unsafe { hr_pw_open(s.rate, s.frames, to.as_ptr(), from.as_ptr(), s.input as c_int, fill, core as *mut c_void) }; if !p.is_null() { return Ok(Line { way: Way::Pw(p), core, frames: s.frames, rate: s.rate }); }
        if s.wait { return Err((*unsafe { Box::from_raw(core) }, "PipeWire isn't there yet".into())); }
        let p = unsafe { hr_alsa_open(s.rate, s.frames, fill, core as *mut c_void) }; if !p.is_null() { return Ok(Line { way: Way::Alsa(p), core, frames: s.frames, rate: s.rate }); }
        Err((*unsafe { Box::from_raw(core) }, "Neither PipeWire nor ALSA answered".into()))
    }
    pub fn status(&self) -> Status { match self.way { Way::Pw(p) => { let st = unsafe { hr_pw_state(p) }; Status { running: st == 2, failed: (st < 0).then(|| "PipeWire closed the line".to_string()), system: "PipeWire", frames: unsafe { hr_pw_frames(p) }, delay: unsafe { hr_pw_delay(p) } as f32 * 1e-6 } } Way::Alsa(p) => { let dead = unsafe { hr_alsa_dead(p) } != 0; Status { running: !dead, failed: dead.then(|| "ALSA closed the line".to_string()), system: "ALSA", frames: self.frames, delay: self.frames as f32 * 2.0 / self.rate as f32 } } } }
    pub fn close(self) -> Core { unsafe { match self.way { Way::Pw(p) => hr_pw_close(p), Way::Alsa(p) => hr_alsa_close(p) } *Box::from_raw(self.core) } }
}
pub fn places() -> Vec<Place> {
    let mut v: Vec<Place> = vec![];
    unsafe extern "C" fn one(u: *mut c_void, id: *const c_char, name: *const c_char, input: c_int) { unsafe { let t = |p| CStr::from_ptr(p).to_string_lossy().into_owned(); (*(u as *mut Vec<Place>)).push(Place { id: t(id), name: t(name), input: input == 1 }); } }
    unsafe { hr_pw_list(one, &mut v as *mut _ as *mut c_void); } v
}
