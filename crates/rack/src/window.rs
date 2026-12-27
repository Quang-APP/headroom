//! The window a plugin draws its own controls in.
#[cfg(target_os = "linux")]
pub use x11::Window;
#[cfg(target_os = "linux")]
mod x11 {
    use x11rb::{connection::Connection, protocol::{Event, xproto::*}, rust_connection::RustConnection, wrapper::ConnectionExt as _, COPY_DEPTH_FROM_PARENT};
    pub struct Window { c: RustConnection, pub id: u32, closing: u32, pub size: (u32, u32), resizable: bool }
    #[derive(Debug, PartialEq)] pub enum Heard { Close, Size(u32, u32) }
    x11rb::atom_manager! { pub Atoms: AtomsCookie { WM_PROTOCOLS, WM_DELETE_WINDOW, _NET_WM_NAME, UTF8_STRING, _NET_WM_STATE, _NET_WM_STATE_ABOVE, _NET_WM_WINDOW_TYPE, _NET_WM_WINDOW_TYPE_UTILITY, _NET_WM_PID, WM_CLASS, } }
    impl Window {
        pub fn new(title: &str, w: u32, h: u32, above: bool) -> Result<Window, Box<dyn std::error::Error>> {
            let (c, screen) = RustConnection::connect(None)?; let s = &c.setup().roots[screen]; let id = c.generate_id()?; let a = Atoms::new(&c)?.reply()?;
            c.create_window(COPY_DEPTH_FROM_PARENT, id, s.root, 0, 0, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new().background_pixel(s.black_pixel).event_mask(EventMask::STRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_NOTIFY))?;
            c.change_property32(PropMode::REPLACE, id, a.WM_PROTOCOLS, AtomEnum::ATOM, &[a.WM_DELETE_WINDOW])?; c.change_property32(PropMode::REPLACE, id, a._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[a._NET_WM_WINDOW_TYPE_UTILITY])?;
            if above { c.change_property32(PropMode::REPLACE, id, a._NET_WM_STATE, AtomEnum::ATOM, &[a._NET_WM_STATE_ABOVE])?; } c.change_property32(PropMode::REPLACE, id, a._NET_WM_PID, AtomEnum::CARDINAL, &[std::process::id()])?; c.change_property8(PropMode::REPLACE, id, a.WM_CLASS, AtomEnum::STRING, b"headroom\0Headroom\0")?;
            let mut x = Window { c, id, closing: a.WM_DELETE_WINDOW, size: (w, h), resizable: true }; x.title(title)?; x.c.flush()?; x.c.sync()?; Ok(x)
        }
        pub fn title(&mut self, t: &str) -> Result<(), Box<dyn std::error::Error>> { let a = Atoms::new(&self.c)?.reply()?; self.c.change_property8(PropMode::REPLACE, self.id, a._NET_WM_NAME, a.UTF8_STRING, t.as_bytes())?; self.c.change_property8(PropMode::REPLACE, self.id, AtomEnum::WM_NAME, AtomEnum::STRING, t.as_bytes())?; self.c.flush()?; Ok(()) }
        pub fn fit(&mut self, w: u32, h: u32, resizable: bool) { self.size = (w, h); self.resizable = resizable; let mut n = x11rb::properties::WmSizeHints::new(); if !resizable { n.min_size = Some((w as i32, h as i32)); n.max_size = n.min_size; } let _ = n.set_normal_hints(&self.c, self.id); let _ = self.c.configure_window(self.id, &ConfigureWindowAux::new().width(w).height(h)); let _ = self.c.flush(); }
        pub fn show(&self) { let _ = self.c.map_window(self.id); let _ = self.c.configure_window(self.id, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE)); let _ = self.c.flush(); let _ = self.c.sync(); }
        pub fn fd(&self) -> i32 { use std::os::fd::AsRawFd; self.c.stream().as_raw_fd() }
        pub fn next(&mut self) -> Option<Heard> { loop { match self.c.poll_for_event() { Ok(Some(Event::ClientMessage(m))) if m.format == 32 && m.data.as_data32()[0] == self.closing => return Some(Heard::Close), Ok(Some(Event::ConfigureNotify(m))) if m.window == self.id && (m.width as u32, m.height as u32) != self.size => return Some(Heard::Size(m.width as u32, m.height as u32)), Ok(Some(_)) => {} Ok(None) => return None, Err(_) => return Some(Heard::Close) } } }
        /// How much bigger things should be on this screen.
        pub fn scale(&self) -> f32 { let f = || -> Option<f32> { let r = self.c.setup().roots.first()?.root; let p = self.c.get_property(false, r, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 65536).ok()?.reply().ok()?; let s = String::from_utf8_lossy(&p.value).into_owned(); s.lines().find_map(|l| l.strip_prefix("Xft.dpi:")).and_then(|v| v.trim().parse::<f32>().ok()).map(|d| d / 96.0) }; f().unwrap_or(1.0).clamp(1.0, 4.0) }
    }
    impl Drop for Window { fn drop(&mut self) { let _ = self.c.destroy_window(self.id); let _ = self.c.flush(); let _ = self.c.sync(); } }
}
#[cfg(target_os = "linux")] pub use x11::Heard;
#[cfg(windows)] mod win;
#[cfg(windows)] pub use win::{Heard, Window};
