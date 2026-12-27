//! Song files, exports and the places they go.
use crate::{i18n::tr, presets, studio::{Job, Mail, Studio, library_dir}};
use engine::{files::{Kind, Roots}, render::{Want, loudness, render}, seq::Mode};
use serde::{Deserialize, Serialize};
use song::*;
use std::{path::{Path, PathBuf}, sync::{Arc, atomic::Ordering::*}};

/// Writes a file so that a crash halfway leaves the old one whole.
pub fn put(p: &Path, b: &[u8]) -> Result<(), String> { use std::io::Write; let tmp = p.with_extension("part"); let r = (|| { let mut f = std::fs::File::create(&tmp)?; f.write_all(b)?; f.sync_all()?; drop(f); std::fs::rename(&tmp, p) })(); if r.is_err() { let _ = std::fs::remove_file(&tmp); } r.map_err(|e: std::io::Error| e.to_string()) }
pub fn nice(p: &Path) -> String { p.file_stem().map_or(String::new(), |s| s.to_string_lossy().replace('_', " ").trim().to_string()) }
/// Where songs and recordings go when nothing else was chosen.
pub fn home() -> PathBuf { let h = std::env::home_dir().unwrap_or_default(); let m = std::env::var_os("XDG_MUSIC_DIR").map(PathBuf::from).or_else(|| { let s = std::fs::read_to_string(h.join(".config/user-dirs.dirs")).ok()?; let l = s.lines().find_map(|l| l.strip_prefix("XDG_MUSIC_DIR="))?; let l = l.trim_matches('"'); Some(match l.strip_prefix("$HOME/") { Some(r) => h.join(r), None => l.into() }) }).unwrap_or_else(|| h.join("Music")); m.join(crate::NAME) }
/// The first name with a number that is not taken.
pub fn free(dir: &Path, name: &str, ext: &str) -> PathBuf { (1..).map(|n| dir.join(format!("{name} {n}.{ext}"))).find(|p| !p.exists()).unwrap() }
#[derive(Serialize, Deserialize)] pub struct Kept { pub from: Option<PathBuf>, pub song: Song }
pub fn autosave_file() -> PathBuf { desk::data().join("autosave").join(format!("{}.json", std::process::id())) }
/// Songs that were open when the app went away without a word.
pub fn lost() -> Option<(PathBuf, String)> {
    let d = desk::data().join("autosave"); let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(d).ok()?.flatten().filter_map(|e| { let p = e.path(); let pid: u32 = p.file_stem()?.to_string_lossy().parse().ok()?; let x = p.extension()?; if (x != "json" && x != "lost") || pid == std::process::id() || alive(pid) { return None; } Some((e.metadata().ok()?.modified().ok()?, p)) }).collect(); v.sort();
    let (p, k) = v.into_iter().rev().find_map(|(_, p)| Some((serde_json::from_slice::<Kept>(&std::fs::read(&p).ok()?).ok()?, p))).map(|(k, p)| (p, k))?; let new = autosave_file(); let name = k.from.as_ref().map(|p| nice(p)).unwrap_or_default(); std::fs::rename(&p, new.with_extension("lost")).ok()?; Some((new.with_extension("lost"), name))
}
fn alive(pid: u32) -> bool { desk::running(pid, "headroom") }
/// "Break 174bpm.wav" says how fast it is.
pub fn tempo_in(p: &Path) -> Option<f32> { let s = p.file_stem()?.to_string_lossy().to_lowercase(); let i = s.find("bpm")?; let a: String = s[..i].trim_end_matches([' ', '_', '-']).chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().chars().rev().collect(); let b: String = s[i + 3..].trim_start_matches([' ', '_', '-']).chars().take_while(|c| c.is_ascii_digit()).collect(); a.parse().ok().or_else(|| b.parse().ok()).filter(|t: &f32| (40.0..300.0).contains(t)) }

/// What a new song starts with: four drums and nothing in the way.
pub fn fresh() -> Song { let mut s = Song::new(); for n in ["Kick", "Clap", "Hat", "Snare"] { let mut d = Device::new("drums"); if let Some(p) = presets::named("drums", match n { "Kick" => "Round kick", "Clap" => "Clap", "Hat" => "Closed hat", _ => "Snare" }) { p.put(&mut d); } s.add_channel(n, d); } let i = s.add_effect(MASTER, Device::new("limiter")); let _ = i; s }
pub fn example(i: usize) -> Song { crate::library::examples().get(i).and_then(|(_, p)| std::fs::read_to_string(p).ok()).and_then(|s| Song::read(&s).ok()).unwrap_or_else(fresh) }

#[derive(Clone, PartialEq, Debug)] pub struct Export { pub kind: Kind, pub rate: u32, pub what: u8, pub tail: bool, pub stems: bool }
impl Default for Export { fn default() -> Self { Export { kind: Kind::Wav24, rate: 48000, what: 0, tail: true, stems: false } } }
pub fn start_export(st: &mut Studio, to: PathBuf) {
    st.keep_states(); let to = if st.export.stems || to.extension().is_some_and(|e| e == st.export.kind.ext()) { to } else { let mut s = to.into_os_string(); s.push("."); s.push(st.export.kind.ext()); s.into() }; let (song, e, host) = (st.song.clone(), st.export.clone(), st.rack.clone()); let roots = Roots { library: library_dir(), song: st.path.as_ref().and_then(|p| p.parent().map(Into::into)) };
    let mode = match e.what { 1 => Mode::Pattern(st.pat), _ => Mode::Song }; let part = if e.what == 2 { st.song.round } else { None }; let job = Job { what: "Exporting", done: Default::default(), stop: Default::default() }; let (done, stop, tx, ctx) = (job.done.clone(), job.stop.clone(), st.mail.0.clone(), st.ctx.clone()); st.jobs.push(job); let exe = std::env::current_exe().unwrap_or_default(); let _ = host;
    std::thread::spawn(move || {
        // Plugins get a second copy of their own, so that the song can play on.
        let host = rack::Rack::new(exe); host.patient.store(true, Relaxed); *host.roots.lock().unwrap() = vec![("".into(), roots.library.clone())];
        let list: Vec<Option<(Id, String)>> = if e.stems { song.tracks.iter().skip(1).map(|t| Some((t.id, t.name.clone()))).collect() } else { vec![None] }; let n = list.len().max(1) as f32; let mut r = Ok(to.clone());
        if e.stems { let _ = std::fs::create_dir_all(&to); }
        for (i, t) in list.iter().enumerate() { let w = Want { sr: e.rate, mode, part, tail: if e.tail { 4.0 } else { 0.0 }, only: t.as_ref().map(|t| t.0) }; let out = render(&song, &w, roots.clone(), host.clone(), &mut |k| { done.store((((i as f32 + k) / n) * 100.0) as u32, Relaxed); if let Some(c) = &ctx { c.request_repaint(); } !stop.load(Relaxed) });
            let Some(o) = out else { r = Err("stopped".into()); break }; let p = match t { Some((_, name)) => to.join(format!("{:02} {}.{}", i + 1, name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-"), e.kind.ext())), None => to.clone() }; if let Err(x) = engine::files::write(&p, &o.l, &o.r, o.sr, e.kind) { r = Err(x); break; } }
        let _ = tx.send(Mail::Exported(r)); if let Some(c) = ctx { c.request_repaint(); }
    });
}
/// `headroom --render song.headroom out.wav`: makes a sound file without a window.
pub fn render_cli(a: Vec<std::ffi::OsString>) -> i32 {
    let (Some(i), Some(o)) = (a.first(), a.get(1)) else { eprintln!("--render <song> <file>"); return 2 }; let i = PathBuf::from(i); let o = PathBuf::from(o); let s = match std::fs::read_to_string(&i).map_err(|e| e.to_string()).and_then(|s| Song::read(&s)) { Ok(s) => s, Err(e) => { eprintln!("{e}"); return 1; } };
    let kind = match o.extension().and_then(|e| e.to_str()) { Some("mp3") => Kind::Mp3, Some("ogg") => Kind::Ogg, Some("flac") => Kind::Flac, _ => Kind::Wav24 }; let host = rack::Rack::new(std::env::current_exe().unwrap_or_default()); host.patient.store(true, Relaxed); *host.roots.lock().unwrap() = vec![("".into(), library_dir())]; let host: Arc<rack::Rack> = host;
    let t = std::time::Instant::now(); let Some(x) = render(&s, &Want { sr: 48000, mode: if s.clips.is_empty() { Mode::Pattern(s.patterns[0].id) } else { Mode::Song }, part: None, tail: 4.0, only: None }, Roots { library: library_dir(), song: i.parent().map(Into::into) }, host, &mut |_| true) else { return 1 };
    let (loud, peak) = loudness(&x.l, &x.r, x.sr as f32); println!("{:.1} s of sound in {:.1} s, {loud:.1} LUFS, peak {peak:.1} dB", x.l.len() as f32 / x.sr as f32, t.elapsed().as_secs_f32()); match engine::files::write(&o, &x.l, &x.r, x.sr, kind) { Ok(()) => 0, Err(e) => { eprintln!("{e}"); 1 } }
}
pub fn export_dialog(st: &mut Studio) { let e = st.export.clone(); let dir = st.prefs.last_dir.clone().or_else(|| Some(home())); if let Some(d) = &dir { let _ = std::fs::create_dir_all(d); } let base = if st.song.name.is_empty() { tr("New song").to_string() } else { st.song.name.clone() }; if e.stems { st.choose(desk::Ask { title: tr("Choose a folder for the tracks").into(), save: false, folder: true, kinds: vec![], name: String::new(), dir }, move |p| Mail::ExportTo(p.join(format!("{base} tracks")))); } else { st.choose(desk::Ask { title: tr("Export the song").into(), save: true, folder: false, kinds: vec![(tr("Sound").into(), vec![e.kind.ext()])], name: format!("{base}.{}", e.kind.ext()), dir }, Mail::ExportTo); } }
