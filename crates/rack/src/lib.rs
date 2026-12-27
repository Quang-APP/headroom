//! Plugins from outside. Each lives in a process of its own, so a broken one can't take the song with it.
pub mod plug; pub mod shared; pub mod child; pub mod window; mod clap; mod vst; mod remote; pub mod scan;
pub use plug::{Found, Param};
pub use remote::{Rack, Link};
use std::path::Path;

/// Call first thing in `main`: takes over when this process was started to hold a plugin.
pub fn maybe() { let mut a = std::env::args_os().skip(1); match a.next().and_then(|s| s.into_string().ok()).as_deref() { Some("--plug") => child::run(), Some("--look") => if let Some(p) = a.next() { child::look(Path::new(&p)) }, _ => {} } }

/// The file is kept open for as long as the process lives: many plugins don't survive being unloaded.
pub(crate) fn plug_lib(p: &Path) -> Result<libloading::Library, String> { unsafe {
    #[cfg(unix)] let l = libloading::os::unix::Library::open(Some(p), libc::RTLD_NOW | libc::RTLD_LOCAL | libc::RTLD_NODELETE).map(libloading::Library::from); #[cfg(windows)] let l = libloading::os::windows::Library::load_with_flags(p, 0x1100).map(libloading::Library::from);
    l.map_err(|e| { let s = e.to_string(); if s.contains("cannot open shared object") && !s.contains(&*p.file_name().unwrap_or_default().to_string_lossy()) { format!("Something it needs is missing: {s}") } else { s } })
} }
/// What can go wrong with a plugin, as it is told to people. The app looks its translations up by these words.
pub fn words() -> [&'static str; 14] { ["It crashed while being opened.", "It crashed. The song is safe.", "It took too long to open.", "Made for another version of CLAP.", "The file holds no plugins.", "The file no longer holds this plugin.", "The plugin can't run at this rate.", "The plugin has no controls.", "The plugin makes no sound.", "The plugin refused to start.", "This file holds no CLAP plugin.", "This file holds no VST3 plugin.", "This is started by the app.", "This plugin is made for another system."] }
