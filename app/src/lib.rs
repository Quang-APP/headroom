//! Headroom: a music studio.
pub mod compare;
pub mod files;
pub mod i18n;
pub mod library;
pub mod presets;
mod preferences;
pub mod shell;
pub mod studio;
pub mod ui;

pub const NAME: &str = "Headroom";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How song files end.
pub const EXT: &str = "headroom";
