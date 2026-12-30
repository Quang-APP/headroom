//! Song files, exports and the places they go.
use crate::{i18n::tr, presets, studio::{Job, Mail, Studio, library_dir}};
use engine::{files::{Kind, Roots}, render::{Want, render_stream_checked}, seq::Mode};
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
struct StemStage(PathBuf);
impl Drop for StemStage{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn stage_stems(to:&Path)->Result<StemStage,String>{
    if to.exists(){return Err("Tracks folder already exists; choose another destination".into());}
    let parent=to.parent().ok_or("Missing tracks parent")?;
    for n in 0..128{
        let p=parent.join(format!(".headroom-stems-{}-{n}",std::process::id()));
        match std::fs::create_dir(&p){
            Ok(())=>{
                let stage=StemStage(p);
                #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&stage.0,std::fs::Permissions::from_mode(0o700)).map_err(|e|e.to_string())?;}
                return Ok(stage)
            },
            Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},
            Err(e)=>return Err(e.to_string()),
        }
    }Err("Cannot prepare tracks folder".into())
}
// Atomic no-replace publication of a complete directory. Ordinary Unix
// rename can replace a racing empty directory, even after an exists() check.
#[cfg(target_os="linux")]
fn publish_stems(from:&Path,to:&Path)->Result<(),String>{
    use std::{ffi::CString,os::unix::ffi::OsStrExt};
    let a=CString::new(from.as_os_str().as_bytes()).map_err(|e|e.to_string())?;
    let b=CString::new(to.as_os_str().as_bytes()).map_err(|e|e.to_string())?;
    let r=unsafe{libc::syscall(libc::SYS_renameat2,libc::AT_FDCWD,a.as_ptr(),libc::AT_FDCWD,b.as_ptr(),libc::RENAME_NOREPLACE)};
    if r==0{Ok(())}else{Err(format!("Cannot publish new tracks folder without replacing an existing directory: {}",std::io::Error::last_os_error()))}
}
#[cfg(windows)]
fn publish_stems(from:&Path,to:&Path)->Result<(),String>{
    use std::os::windows::ffi::OsStrExt;
    #[link(name="kernel32")]unsafe extern "system"{fn MoveFileExW(from:*const u16,to:*const u16,flags:u32)->i32;}
    let wide=|p:&Path|p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let(a,b)=(wide(from),wide(to));
    let r=unsafe{MoveFileExW(a.as_ptr(),b.as_ptr(),0)};
    if r!=0{Ok(())}else{Err(format!("Cannot publish new tracks folder without replacing an existing directory: {}",std::io::Error::last_os_error()))}
}
#[cfg(not(any(target_os="linux",windows)))]
fn publish_stems(_from:&Path,_to:&Path)->Result<(),String>{Err("Atomic no-replace folders unsupported on this platform".into())}
pub fn start_export(st:&mut Studio,to:PathBuf,e:Export){
    if st.jobs.iter().any(|j|j.what=="Exporting"){st.tell_bad(tr("An export is already running."));return;}
    st.keep_states();
    let to=if e.stems||to.extension().is_some_and(|x|x==e.kind.ext()){to}else{let mut p=to.into_os_string();p.push(".");p.push(e.kind.ext());p.into()};
    if to.exists(){st.tell_bad(tr("Export destination already exists; choose another name."));return;}
    let song=st.song.clone();let roots=Roots{library:library_dir(),song:st.path.as_ref().and_then(|p|p.parent().map(Into::into))};
    let mode=match e.what{1=>Mode::Pattern(st.pat),_=>Mode::Song};let part=if e.what==2{st.song.round}else{None};
    let job=Job{what:"Exporting",done:Default::default(),stop:Default::default()};
    let(done,stop,tx,ctx)=(job.done.clone(),job.stop.clone(),st.mail.0.clone(),st.ctx.clone());
    st.jobs.push(job);let exe=std::env::current_exe().unwrap_or_default();
    std::thread::spawn(move||{
        let result=(||->Result<PathBuf,String>{
            let stage=if e.stems{Some(stage_stems(&to)?)}else{None};
            let list:Vec<Option<(Id,String)>>=if e.stems{song.tracks.iter().skip(1).map(|t|Some((t.id,t.name.clone()))).collect()}else{vec![None]};
            if list.is_empty(){return Err("No mixer tracks to export".into());}
            let total=list.len()as f32;
            for(i,t)in list.iter().enumerate(){
                if stop.load(Relaxed){return Err("stopped".into());}
                let host=rack::Rack::new(exe.clone());host.patient.store(true,Relaxed);*host.roots.lock().unwrap()=vec![("".into(),roots.library.clone())];
                let w=Want{sr:e.rate,mode,part,tail:if e.tail{4.}else{0.},only:t.as_ref().map(|t|t.0)};
                let p=match(t,&stage){(Some((_,name)),Some(stage))=>stage.0.join(format!("{:02} {}.{}",i+1,name.replace(['/', '\\', ':','*','?','"','<','>','|'],"-"),e.kind.ext())),_=>to.clone()};
                let mut writer=engine::encode::AudioWriter::new(&p,w.sr,e.kind)?;
                let mut error=None;
                let result=render_stream_checked(&song,&w,roots.clone(),host,usize::MAX,None,&mut|k|{
                    done.store((((i as f32+k)/total)*100.)as u32,Relaxed);if let Some(c)=&ctx{c.request_repaint();}!stop.load(Relaxed)
                },&mut|l,r|match writer.block(l,r){Ok(())=>true,Err(e)=>{error=Some(e);false}});
                if let Some(e)=error{return Err(e);}
                result?;if stop.load(Relaxed){return Err("stopped".into());}
                writer.finish_checked(false,||!stop.load(Relaxed))?;
            }
            if let Some(stage)=stage{if stop.load(Relaxed){return Err("stopped".into());}publish_stems(&stage.0,&to)?;}
            Ok(to.clone())
        })();
        let _=tx.send(Mail::Exported(result));if let Some(c)=ctx{c.request_repaint();}
    });
}
/// `headroom --render song.headroom out.wav`: makes a sound file without a window.
pub fn render_cli(a: Vec<std::ffi::OsString>) -> i32 {
    let (Some(i), Some(o)) = (a.first(), a.get(1)) else { eprintln!("--render <song> <file>"); return 2 }; let i = PathBuf::from(i); let o = PathBuf::from(o); let s = match std::fs::read_to_string(&i).map_err(|e| e.to_string()).and_then(|s| Song::read(&s)) { Ok(s) => s, Err(e) => { eprintln!("{e}"); return 1; } };
    let kind = match o.extension().and_then(|e| e.to_str()) { Some("mp3") => Kind::Mp3, Some("ogg") => Kind::Ogg, Some("flac") => Kind::Flac, _ => Kind::Wav24 }; let host = rack::Rack::new(std::env::current_exe().unwrap_or_default()); host.patient.store(true, Relaxed); *host.roots.lock().unwrap() = vec![("".into(), library_dir())]; let host: Arc<rack::Rack> = host;
    let t=std::time::Instant::now();let mut writer=match engine::encode::AudioWriter::new(&o,48000,kind){Ok(w)=>w,Err(e)=>{eprintln!("{e}");return 1;}};
    let w=Want{sr:48000,mode:if s.clips.is_empty(){Mode::Pattern(s.patterns[0].id)}else{Mode::Song},part:None,tail:4.,only:None};
    let mut meter=engine::render::LoudnessMeter::new(48000.);let mut failure=None;
    let result=render_stream_checked(&s,&w,Roots{library:library_dir(),song:i.parent().map(Into::into)},host,usize::MAX,None,&mut |_|true,&mut|l,r|{
        meter.push(l,r);match writer.block(l,r){Ok(())=>true,Err(e)=>{failure=Some(e);false}}
    });
    if let Some(e)=failure{eprintln!("{e}");return 1;}
    let frames=match result{Ok(n)=>n,Err(e)=>{eprintln!("{e}");return 1;}};
    let (loud,peak)=meter.finish();match writer.finish(false){Ok(())=>{println!("{:.1} s of sound in {:.1} s, {loud:.1} LUFS, peak {peak:.1} dB",frames as f64/48000.,t.elapsed().as_secs_f64());0},Err(e)=>{eprintln!("{e}");1}}

}
pub fn export_dialog(st: &mut Studio) { let e = st.export.clone(); let dir = st.prefs.last_dir.clone().or_else(|| Some(home())); if let Some(d) = &dir { let _ = std::fs::create_dir_all(d); } let base = if st.song.name.is_empty() { tr("New song").to_string() } else { st.song.name.clone() }; if e.stems { st.choose(desk::Ask { title: tr("Choose a folder for the tracks").into(), save: false, folder: true, kinds: vec![], name: String::new(), dir }, move |p| Mail::ExportTo(p.join(format!("{base} tracks")),e)); } else { st.choose(desk::Ask { title: tr("Export the song").into(), save: true, folder: false, kinds: vec![(tr("Sound").into(), vec![e.kind.ext()])], name: format!("{base}.{}", e.kind.ext()), dir }, move |p|Mail::ExportTo(p,e)); } }


#[cfg(test)]
mod audit_tests{
    use super::*;
    #[test]
    fn stem_publish_never_replaces_racing_empty_directory(){
        let root=std::env::temp_dir().join(format!("headroom-stem-race-{}",std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let to=root.join("tracks");let stage=stage_stems(&to).unwrap();
        std::fs::write(stage.0.join("take.wav"),"fixture").unwrap();
        std::fs::create_dir(&to).unwrap(); // appeared after rendering began
        assert!(publish_stems(&stage.0,&to).is_err());
        assert!(std::fs::read_dir(&to).unwrap().next().is_none());
        assert_eq!(std::fs::read_to_string(stage.0.join("take.wav")).unwrap(),"fixture");
        std::fs::remove_dir(&to).unwrap();
        publish_stems(&stage.0,&to).unwrap();
        assert!(to.join("take.wav").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
