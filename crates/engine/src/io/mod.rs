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
/// Reserve at least one available logical CPU for the device callback.
pub fn automatic_workers(available: usize) -> usize {
    (available / 2).min(7).min(available.saturating_sub(1))
}

/// A completed latency calibration period. Device quantum can differ
/// from the requested size (PipeWire graph / WASAPI shared mode).
#[derive(Clone, Copy, Debug)]
pub struct DelayProbe {
    pub requested: u32,
    pub actual: u32,
    pub callbacks: u32,
    pub late: u32,
    pub peak: f32,
    pub running: bool,
}
impl DelayProbe {
    pub fn clean(self) -> bool {
        self.running && self.actual > 0 && self.callbacks >= 2 &&
            self.late == 0 && self.peak.is_finite() && self.peak > 0.0 && self.peak < 0.7
    }
}
/// Prefer the shortest measured device quantum, then the request closest
/// to it (avoid claiming 32-frame latency when the device used 1024).
pub fn shortest_clean(probes: &[DelayProbe]) -> Option<DelayProbe> {
    probes.iter().copied().filter(|p| p.clean()).min_by_key(|p| (
        p.actual, p.requested.abs_diff(p.actual), p.requested
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn probe(requested: u32, actual: u32, callbacks: u32, late: u32, peak: f32, running: bool) -> DelayProbe {
        DelayProbe { requested, actual, callbacks, late, peak, running }
    }
    #[test] fn automatic_workers_leave_a_core_for_audio() {
        assert_eq!(automatic_workers(0),0);
        assert_eq!(automatic_workers(1),0);
        assert_eq!(automatic_workers(2),1);
        assert_eq!(automatic_workers(4),2);
        assert_eq!(automatic_workers(64),7);
    }
    #[test] fn no_callbacks_or_overload_are_not_clean() {
        for p in [probe(32,32,0,0,0.0,true),probe(32,32,1,0,0.2,true),
            probe(32,0,500,0,0.2,true),probe(32,32,500,0,0.2,false),
            probe(32,32,500,1,0.2,true),probe(32,32,500,0,0.8,true),
            probe(32,32,500,0,f32::NAN,true)] {
            assert!(!p.clean(),"{p:?}");
        }
        assert!(probe(256,256,400,0,0.35,true).clean());
    }
    #[test] fn actual_quantum_not_requested_quantum_drives_choice() {
        let p=[probe(32,512,200,0,0.3,true),probe(64,512,200,0,0.3,true),
            probe(256,256,400,1,0.3,true),probe(512,512,200,0,0.3,true)];
        assert_eq!(shortest_clean(&p).unwrap().requested,512);
        let p=[p[0],probe(128,128,400,0,0.65,true),p[3]];
        assert_eq!(shortest_clean(&p).unwrap().requested,128);
    }
}

/// An open line to the sound card. Closing it gives the engine's core back.
pub struct Line(sys::Line);
impl Line {
    pub fn open(core: Core, s: &Setup) -> Result<Line, (Core, String)> { sys::Line::open(core, s).map(Line) }
    pub fn status(&self) -> Status { self.0.status() }
    pub fn close(self) -> Core { self.0.close() }
}
pub fn places() -> Vec<Place> { sys::places() }
pub use desk::hurry;
