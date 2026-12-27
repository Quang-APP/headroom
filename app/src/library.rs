//! Sounds on disk, as the browser shows them.
use crate::studio::library_dir;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)] pub struct Folder { pub name: String, pub path: PathBuf, pub dirs: Vec<Folder>, pub files: Vec<PathBuf> }
pub struct Library { pub roots: Vec<Folder> }
pub fn is_sound(p: &Path) -> bool { p.extension().is_some_and(|e| ["wav", "flac", "ogg", "mp3", "aif", "aiff", "m4a"].iter().any(|x| e.eq_ignore_ascii_case(x))) }
pub fn is_set(p: &Path) -> bool { p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sfz") || e.eq_ignore_ascii_case("sf2")) }
fn walk(p: &Path, deep: u32) -> Folder {
    let mut f = Folder { name: p.file_name().map_or(String::new(), |n| n.to_string_lossy().into()), path: p.into(), ..Default::default() }; let Ok(r) = std::fs::read_dir(p) else { return f };
    for e in r.flatten() { let q = e.path(); if e.file_name().to_string_lossy().starts_with('.') { continue; } if q.is_dir() { if deep > 0 && !["Samples", "Plugins", "Examples"].contains(&&*e.file_name().to_string_lossy()) { let d = walk(&q, deep - 1); if !d.dirs.is_empty() || !d.files.is_empty() { f.dirs.push(d); } } } else if is_sound(&q) || is_set(&q) { f.files.push(q); } }
    // The recordings of an instrument lie beside its .sfz: nobody wants to see them one by one.
    let sets: Vec<String> = f.files.iter().filter(|p| is_set(p)).filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).collect(); f.dirs.retain(|d| !sets.contains(&d.name));
    f.dirs.sort_by_key(|d| d.name.to_lowercase()); f.files.sort_by_key(|d| d.to_string_lossy().to_lowercase()); f
}
impl Library {
    pub fn new(lib: &Path, more: &[PathBuf]) -> Library { let mut roots = walk(lib, 5).dirs; let own = crate::files::home().join("Recordings"); if own.is_dir() { roots.push(walk(&own, 2)); } for m in more { roots.push(walk(m, 6)); } Library { roots } }
    pub fn find(&self, words: &str) -> Vec<PathBuf> { fn go(f: &Folder, w: &[String], path: &str, o: &mut Vec<PathBuf>) { let here = format!("{path} {}", f.name.to_lowercase()); for p in &f.files { let n = format!("{here} {}", p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase()); if w.iter().all(|w| n.contains(w.as_str())) { o.push(p.clone()); } if o.len() >= 400 { return; } } for d in &f.dirs { go(d, w, &here, o); } } let w: Vec<String> = words.to_lowercase().split_whitespace().map(Into::into).collect(); let mut o = vec![]; for r in &self.roots { go(r, &w, "", &mut o); } o }
}
/// Songs that come with the app: name and file.
pub fn examples() -> Vec<(String, PathBuf)> { let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(library_dir().join("Examples")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == crate::EXT)).map(|p| (crate::files::nice(&p), p)).collect(); v.sort(); v }
