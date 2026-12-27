//! Looks for plugins on this computer. Each file is opened in a process of its own and remembered until it changes.
use crate::{child::Answer, plug::Found};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io::BufRead, path::{Path, PathBuf}, process::{Command, Stdio}, time::Duration};

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Seen { pub stamp: u64, pub found: Vec<Found>, #[serde(default)] pub failed: String }
pub type Known = BTreeMap<String, Seen>;

pub fn places() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    #[cfg(unix)] { if let Some(h) = std::env::home_dir() { v.extend([h.join(".clap"), h.join(".vst3")]); } for d in ["/usr/lib", "/usr/local/lib", "/usr/lib64"] { v.extend([Path::new(d).join("clap"), Path::new(d).join("vst3")]); } }
    #[cfg(windows)] { for e in ["CommonProgramFiles", "LOCALAPPDATA"] { if let Some(d) = std::env::var_os(e) { let d = PathBuf::from(d); let d = if e == "LOCALAPPDATA" { d.join("Programs").join("Common") } else { d }; v.extend([d.join("CLAP"), d.join("VST3")]); } } }
    if let Some(p) = std::env::var_os("CLAP_PATH") { v.extend(std::env::split_paths(&p)); } v
}
fn stamp(p: &Path) -> u64 { let f = crate::scan::binary(p).unwrap_or_else(|| p.into()); std::fs::metadata(f).ok().map_or(0, |m| m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()) ^ m.len().rotate_left(40)) }
pub fn binary(p: &Path) -> Option<PathBuf> { if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vst3")) { crate::vst::binary(p) } else { Some(p.into()) } }
/// Every plugin file below these folders.
pub fn files(dirs: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(d: &Path, deep: u32, o: &mut Vec<PathBuf>) { let Ok(r) = std::fs::read_dir(d) else { return }; for e in r.flatten() { let p = e.path(); if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("clap") || e.eq_ignore_ascii_case("vst3")) { o.push(p); } else if deep > 0 && p.is_dir() { walk(&p, deep - 1, o); } } }
    let mut o = vec![]; for d in dirs { walk(d, 4, &mut o); } o.sort(); o.dedup(); o
}
/// Asks one file what it holds, for at most `most`.
pub fn ask(exe: &Path, p: &Path, most: Duration) -> Result<Vec<Found>, String> {
    let mut c = Command::new(exe).arg("--look").arg(p).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?; let out = c.stdout.take().unwrap(); let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let mut l = String::new(); let _ = std::io::BufReader::new(out).read_line(&mut l); let _ = tx.send(l); });
    let r = match rx.recv_timeout(most) { Ok(l) => match serde_json::from_str(&l) { Ok(Answer::Found(f)) => Ok(f), Ok(Answer::Failed(e)) => Err(e), _ => Err("It crashed while being opened.".into()) }, Err(_) => Err("It took too long to open.".into()) }; let _ = c.kill(); let _ = c.wait(); r
}
/// Brings the list up to date, telling after each file how far it is.
pub fn scan(exe: &Path, dirs: &[PathBuf], known: &mut Known, all: bool, mut tell: impl FnMut(usize, usize, &Path)) {
    let f = files(dirs); let names: std::collections::BTreeSet<String> = f.iter().map(|p| p.to_string_lossy().into()).collect(); known.retain(|k, _| names.contains(k));
    for (i, p) in f.iter().enumerate() { tell(i, f.len(), p); let k = p.to_string_lossy().to_string(); let s = stamp(p); if !all && known.get(&k).is_some_and(|x| x.stamp == s) { continue; } if binary(p).is_none() { known.insert(k, Seen { stamp: s, found: vec![], failed: "This plugin is made for another system.".into() }); continue; }
        let (found, failed) = match ask(exe, p, Duration::from_secs(30)) { Ok(f) => (f, String::new()), Err(e) => (vec![], e) }; known.insert(k, Seen { stamp: s, found, failed }); }
}
