//! Where the sound goes.
#[cfg(target_os = "linux")] mod linux;
#[cfg(windows)] mod windows;
#[cfg(target_os = "linux")] use linux as sys;
#[cfg(windows)] use windows as sys;
use crate::Core;

#[derive(Clone, Debug, PartialEq)] pub struct Place { /// How the system calls it. Empty is whatever the system prefers.
    pub id: String, pub name: String, pub input: bool }
#[derive(Clone, Debug, PartialEq)] pub struct Setup { pub to: String, pub from: String, pub input: bool, pub frames: u32, pub rate: u32, /// Takes the sound card for this app alone (Windows).
    pub alone: bool, /// Waits for PipeWire instead of falling back to ALSA: right after its server restarted, for example (Linux).
    pub wait: bool }
impl Default for Setup { fn default() -> Self { Setup { to: String::new(), from: String::new(), input: false, frames: 256, rate: 48000, alone: false, wait: false } } }
#[derive(Clone, Debug, PartialEq, Default)] pub struct Status { pub running: bool, pub failed: Option<String>, pub system: &'static str, /// Frames the system really asks for each time.
    pub frames: u32, /// Seconds from the app to the loudspeaker, as far as the system knows.
    pub delay: f32 }
/// An open line to the sound card. Closing it gives the engine's core back.
pub struct Line(sys::Line);
impl Line {
    pub fn open(core: Core, s: &Setup) -> Result<Line, (Core, String)> { sys::Line::open(core, s).map(Line) }
    pub fn status(&self) -> Status { self.0.status() }
    pub fn close(self) -> Core { self.0.close() }
}
pub fn places() -> Vec<Place> { sys::places() }
pub use desk::hurry;
