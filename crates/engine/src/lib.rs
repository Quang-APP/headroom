//! Turns a song into sound.
pub mod build;
pub mod core;
pub mod files;
pub mod encode;
pub mod io;
pub mod midi;
pub mod pool;
pub mod render;
pub mod seq;
pub use build::Engine;
pub use core::{Core, Knobs, Meter, Shared};
pub use dsp::{AtomF, Ev, Material, Sample, Tap, View};
