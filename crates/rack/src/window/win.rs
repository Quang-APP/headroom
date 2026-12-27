//! The same window on Windows.
use std::sync::{Once, atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::{BLACK_BRUSH, GetStockObject}, System::LibraryLoader::GetModuleHandleW, UI::{HiDpi::*, WindowsAndMessaging::*}};
#[derive(Debug, PartialEq)] pub enum Heard { Close, Size(u32, u32) }
/// There is one window in each of these processes, so what it hears can lie here.
static CLOSE: AtomicBool = AtomicBool::new(false); static SIZE: AtomicU64 = AtomicU64::new(0);
pub struct Window { pub id: usize, pub size: (u32, u32), resizable: bool, above: bool }
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
unsafe extern "system" fn ear(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { match m { WM_CLOSE => { CLOSE.store(true, SeqCst); 0 } WM_SIZE => { if w != SIZE_MINIMIZED as usize { let (x, y) = (l as u32 & 0xFFFF, l as u32 >> 16); SIZE.store((x as u64) << 32 | y as u64, SeqCst); } 0 } _ => unsafe { DefWindowProcW(h, m, w, l) } } }
impl Window {
    fn style(resizable: bool) -> u32 { WS_OVERLAPPEDWINDOW & !(if resizable { 0 } else { WS_THICKFRAME | WS_MAXIMIZEBOX }) | WS_CLIPCHILDREN }
    fn outer(&self, w: u32, h: u32) -> (i32, i32) { let mut r = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }; unsafe { AdjustWindowRectExForDpi(&mut r, Self::style(self.resizable), 0, 0, GetDpiForWindow(self.id as HWND).max(96)); } (r.right - r.left, r.bottom - r.top) }
    pub fn new(title: &str, w: u32, h: u32, above: bool) -> Result<Window, Box<dyn std::error::Error>> {
        static ONCE: Once = Once::new(); let name = wide("HeadroomPlugin"); unsafe { let inst = GetModuleHandleW(std::ptr::null()); ONCE.call_once(|| { let mut c: WNDCLASSEXW = std::mem::zeroed(); c.cbSize = size_of::<WNDCLASSEXW>() as u32; c.lpfnWndProc = Some(ear); c.hInstance = inst; c.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW); c.hbrBackground = GetStockObject(BLACK_BRUSH); c.hIcon = LoadIconW(inst, 1 as _); c.lpszClassName = name.as_ptr(); RegisterClassExW(&c); });
            let id = CreateWindowExW(0, name.as_ptr(), wide(title).as_ptr(), Self::style(true), CW_USEDEFAULT, CW_USEDEFAULT, w as i32, h as i32, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null()); if id.is_null() { return Err(std::io::Error::last_os_error().into()); } CLOSE.store(false, SeqCst); SIZE.store(0, SeqCst); Ok(Window { id: id as usize, size: (w, h), resizable: true, above }) }
    }
    pub fn title(&mut self, t: &str) -> Result<(), Box<dyn std::error::Error>> { unsafe { SetWindowTextW(self.id as HWND, wide(t).as_ptr()); } Ok(()) }
    pub fn fit(&mut self, w: u32, h: u32, resizable: bool) { self.size = (w, h); self.resizable = resizable; let (a, b) = self.outer(w, h); unsafe { let h = self.id as HWND; let vis = GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE; SetWindowLongW(h, GWL_STYLE, (Self::style(resizable) | vis) as i32); SetWindowPos(h, std::ptr::null_mut(), 0, 0, a, b, SWP_NOMOVE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE); } }
    pub fn show(&self) { unsafe { let h = self.id as HWND; ShowWindow(h, SW_SHOWNORMAL); SetWindowPos(h, if self.above { HWND_TOPMOST } else { HWND_TOP }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW); SetForegroundWindow(h); } }
    pub fn next(&mut self) -> Option<Heard> { if CLOSE.swap(false, SeqCst) { return Some(Heard::Close); } let z = SIZE.swap(0, SeqCst); let s = ((z >> 32) as u32, z as u32); (z != 0 && s.0 > 0 && s.1 > 0 && s != self.size).then_some(Heard::Size(s.0, s.1)) }
    pub fn scale(&self) -> f32 { (unsafe { GetDpiForWindow(self.id as HWND) } as f32 / 96.0).clamp(1.0, 4.0) }
}
impl Drop for Window { fn drop(&mut self) { unsafe { DestroyWindow(self.id as HWND); } } }
