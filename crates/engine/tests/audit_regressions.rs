use engine::{build::Nobody, encode::AudioWriter, files::{self, Kind, Roots, MediaGuard}, render::{Want,render_stream_checked},seq::Mode,Engine};
use song::{Song,Device,What,Outside};
use std::{path::PathBuf,sync::{Arc,atomic::{AtomicUsize,Ordering::Relaxed}}};
static NEXT:AtomicUsize=AtomicUsize::new(0);
struct Temp(PathBuf);
impl Temp{fn new()->Self{let p=std::env::temp_dir().join(format!("headroom-audit-{}-{}",std::process::id(),NEXT.fetch_add(1,Relaxed)));std::fs::create_dir(&p).unwrap();Self(p)}}
impl Drop for Temp{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
#[test]
fn encoders_stream_partial_blocks_and_refuse_collision(){
    let tmp=Temp::new();let n=10007;
    let l:Vec<f32>=(0..n).map(|i|((i as f32)*0.13).sin()*0.3).collect();
    let r:Vec<f32>=(0..n).map(|i|((i as f32)*0.19).sin()*0.23).collect();
    for(kind,i)in [Kind::Wav16,Kind::Wav24,Kind::Wav32,Kind::Flac,Kind::Ogg,Kind::Mp3].into_iter().zip(0..){
        let out=tmp.0.join(format!("{i}.{}",kind.ext()));
        let mut w=AudioWriter::new(&out,48000,kind).unwrap();
        for(a,b)in l.chunks(137).zip(r.chunks(137)){w.block(a,b).unwrap();}
        assert!(!out.exists(),"partial output exposed");
        w.finish(false).unwrap();
        let decoded=files::read_bounded(&out,2).unwrap();
        if matches!(kind,Kind::Ogg|Kind::Mp3){assert!(decoded.len().abs_diff(n)<3000,"{kind:?} {}",decoded.len());}
        else{assert_eq!(decoded.len(),n,"{kind:?}");assert!(decoded.l.iter().zip(&l).all(|(a,b)|(a-b).abs()<0.0002),"{kind:?}");}
        assert!(decoded.l.iter().any(|v|v.abs()>0.12),"{kind:?}");
        let before=std::fs::read(&out).unwrap();
        let mut collision=AudioWriter::new(&out,48000,kind).unwrap();
        collision.block(&l[..128],&r[..128]).unwrap();
        assert!(collision.finish(false).is_err());
        assert_eq!(std::fs::read(&out).unwrap(),before);
    }
    let short=tmp.0.join("short.mp3");let mut w=AudioWriter::new(&short,48000,Kind::Mp3).unwrap();
    w.block(&l[..128],&r[..128]).unwrap();w.finish(false).unwrap();
    assert!(files::read_bounded(&short,2).unwrap().len()>0);
    assert!(AudioWriter::new(&tmp.0.join("unsupported.mp3"),96000,Kind::Mp3).is_err());
    let abandoned=tmp.0.join("cancel.wav");
    {let mut w=AudioWriter::new(&abandoned,48000,Kind::Wav24).unwrap();w.block(&l,&r).unwrap();}
    assert!(!abandoned.exists());
    let cancel=tmp.0.join("final-cancel.flac");
    let mut w=AudioWriter::new(&cancel,48000,Kind::Flac).unwrap();w.block(&l,&r).unwrap();
    assert!(w.finish_checked(false,||false).is_err());
    assert!(!cancel.exists());
    assert!(std::fs::read_dir(&tmp.0).unwrap().all(|p|!p.unwrap().file_name().to_string_lossy().starts_with(".headroom-audio")));
}
#[test]
fn project_revision_conflict_and_live_lock_do_not_overwrite(){
    let tmp=Temp::new();let p=tmp.0.join("song.headroom");
    files::write_project(&p,"initial",None).unwrap();
    assert!(files::write_project(&p,"blind",None).is_err());
    files::write_project(&p,"editor",Some("initial")).unwrap();
    std::fs::write(&p,"external edit").unwrap();
    assert!(files::write_project(&p,"stale edit",Some("editor")).is_err());
    let lock=files::lock_project(&p).unwrap();
    assert!(files::write_project(&p,"locked",Some("external edit")).is_err());
    drop(lock);
    assert_eq!(std::fs::read_to_string(&p).unwrap(),"external edit");
    files::write_project(&p,"new edit",Some("external edit")).unwrap();
}
#[test]
fn export_rejects_missing_media_and_plugins(){
    let tmp=Temp::new();
    let mut song=Song::new();let audio=song.add_audio("missing",&tmp.0.join("missing.wav").to_string_lossy(),0.2,None);
    song.add_clip(What::Audio(audio),0,0);
    let error=render_stream_checked(&song,&Want::default(),Roots::default(),Arc::new(Nobody),100000,None,&mut |_|true,&mut|_,_|true).unwrap_err();
    assert!(error.contains("Cannot render every source"),"{error}");
    let mut song=Song::new();
    let ch=song.add_channel("failed",Device::outside(Outside{instrument:true,..Default::default()}));
    let pat=song.patterns[0].id;song.toggle_step(pat,ch,0);
    let error=render_stream_checked(&song,&Want{mode:Mode::Pattern(pat),..Want::default()},Roots::default(),Arc::new(Nobody),100000,None,&mut |_|true,&mut|_,_|true).unwrap_err();
    assert!(error.contains("no plugins here"),"{error}");
}
#[test]
fn manually_assigned_tempo_is_identical_with_or_without_media_guard(){
    let tmp=Temp::new();let p=tmp.0.join("clip.wav");
    let l:Vec<f32>=(0..24000).map(|i|((i as f32)*0.053).sin()*0.15).collect();
    files::write(&p,&l,&l,48000,Kind::Wav32).unwrap();
    // An ACID chunk advertises 90 BPM, but the user intentionally assigned
    // 120 BPM in this project, matching the song. Unity transform must share
    // PCM without accidentally restoring the embedded tempo.
    let mut bytes=std::fs::read(&p).unwrap();
    bytes.extend(b"acid");bytes.extend(24u32.to_le_bytes());bytes.extend([0;20]);bytes.extend(90.0f32.to_le_bytes());
    let n=bytes.len() as u32-8;bytes[4..8].copy_from_slice(&n.to_le_bytes());std::fs::write(&p,bytes).unwrap();
    assert_eq!(files::read(&p).unwrap().tempo,Some(90.));
    let mut s=Song::new();s.tempo=120.;let ch=s.add_audio("clip",&p.to_string_lossy(),0.5,Some(120.));
    s.add_clip(What::Audio(ch),0,0);
    let want=Want{tail:0.,..Want::default()};
    let mut a=vec![];let mut b=vec![];
    render_stream_checked(&s,&want,Roots::default(),Arc::new(Nobody),100000,None,&mut |_|true,&mut|l,_|{a.extend_from_slice(l);true}).unwrap();
    let guard=MediaGuard{check:Arc::new(|p|Ok(p.to_owned())),max_seconds:5,errors:Default::default(),decoded_bytes:Default::default(),decoded_limit:2*1024*1024};
    render_stream_checked(&s,&want,Roots::default(),Arc::new(Nobody),100000,Some(guard),&mut |_|true,&mut|l,_|{b.extend_from_slice(l);true}).unwrap();
    assert_eq!(a,b);assert!(a.iter().any(|x|x.abs()>0.05));
}
#[test]
fn command_overrun_stops_transport_and_does_not_leave_playing_notes(){
    let (mut engine,mut core)=Engine::new(48000.,0,Roots::default(),Arc::new(Nobody),false,||{});
    let mut song=Song::new();let ch=song.add_channel("wave",Device::new("wave"));let pat=song.patterns[0].id;
    engine.sync(&song,Mode::Pattern(pat));engine.play(true);engine.note_on(ch,60,0.4);
    for i in 0..5000{engine.seek(i as f64);}
    assert!(engine.shared.command_overruns.load(Relaxed)>0);
    let mut l=[0.;128];let mut r=l;core.render(&mut l,&mut r,None);
    assert!(!engine.shared.playing.load(Relaxed));
    engine.tick();
    core.render(&mut l,&mut r,None);
    engine.play(true);core.render(&mut l,&mut r,None);
    assert!(engine.shared.playing.load(Relaxed));
}
#[test]
fn nine_overlapping_audio_clips_do_not_silently_disappear(){
    let tmp=Temp::new();let p=tmp.0.join("steady.wav");
    let signal=vec![0.04;4800];files::write(&p,&signal,&signal,48000,Kind::Wav32).unwrap();
    fn render_many(p:&std::path::Path,n:usize)->Vec<f32>{
        let mut s=Song::new();let ch=s.add_audio("sound",&p.to_string_lossy(),0.1,None);
        for i in 0..n{s.add_clip(What::Audio(ch),i as u16,0);}
        let mut out=vec![];render_stream_checked(&s,&Want{tail:0.,..Want::default()},Roots::default(),Arc::new(Nobody),100000,None,&mut |_|true,&mut|l,_|{out.extend_from_slice(l);true}).unwrap();out
    }
    let a=render_many(&p,1);let b=render_many(&p,9);
    assert!(a.len()>1000 && b.len()>1000);
    assert!((b[1000]/a[1000]-9.).abs()<0.1,"{} {}",a[1000],b[1000]);
}
#[test]
fn recording_ring_overflow_is_counted(){
    let (mut engine,mut core)=Engine::new(48000.,0,Roots::default(),Arc::new(Nobody),false,||{});
    let song=Song::new();engine.sync(&song,Mode::Song);engine.play(true);
    engine.send(engine::core::Cmd::Record(true));
    let mut l=[0.;128];let mut r=l;let input=[0.15;128];
    // 12 seconds of capacity; emulate a temporarily blocked nonaudio thread.
    for _ in 0..(48000*13/128){core.render(&mut l,&mut r,Some((&input,&input)));}
    assert!(engine.shared.recording_drops.load(Relaxed)>0);
    assert!(engine.rec.pop().is_ok());
}
#[test]
fn live_note_news_keeps_original_destination_when_selection_changes(){
    use engine::core::News;
    let (mut engine,mut core)=Engine::new(48000.,0,Roots::default(),Arc::new(Nobody),false,||{});
    let mut song=Song::new();let a=song.add_channel("A",Device::new("wave"));let b=song.add_channel("B",Device::new("wave"));
    let pa=song.patterns[0].id;let pb=song.new_pattern();
    engine.sync(&song,Mode::Pattern(pa));
    engine.shared.hand_pattern.store(pb,Relaxed); // current selected ID must not rewrite the audio plan ID
    engine.play(true);engine.note_on(a,60,0.5);
    let mut l=[0.;128];let mut r=l;core.render(&mut l,&mut r,None);
    assert!(engine.news().iter().any(|e|matches!(e,News::Down(ch,pat,true,60,_,_) if *ch==a&&*pat==pa)));
    engine.sync(&song,Mode::Pattern(pb));engine.shared.hand.store(b,Relaxed);engine.note_off(a,60);
    core.render(&mut l,&mut r,None);
    assert!(engine.news().iter().any(|e|matches!(e,News::Up(ch,60,_) if *ch==a)));
}
