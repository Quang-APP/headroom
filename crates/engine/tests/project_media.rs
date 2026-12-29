//! Project-relative media is not process-relative and must be identical in
//! the asynchronous editor and synchronous offline renderer.
use engine::{build::{Nobody, Health}, files::{self, Ask, Got, MediaRebase, Roots, Store}, render, seq::Mode, Engine, Core};
use song::{Device, Note, Song, What, PPQ, MASTER};
use std::{path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicUsize, Ordering}}, time::{Duration, Instant}};

use std::{alloc::{GlobalAlloc, Layout, System}, cell::Cell};
thread_local! { static WATCH: Cell<bool> = const { Cell::new(false) }; static HITS: Cell<u32> = const { Cell::new(0) }; }
struct Watch;
unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let _ = WATCH.try_with(|w| if w.get() { HITS.with(|h| h.set(h.get()+1)); });
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let _ = WATCH.try_with(|w| if w.get() { HITS.with(|h| h.set(h.get()+1)); });
        unsafe { System.dealloc(p,l) }
    }
}
#[global_allocator] static ALLOC: Watch = Watch;
fn callback(c: &mut Core, l: &mut [f32], r: &mut [f32]) {
    WATCH.with(|w| w.set(true)); c.render(l,r,None); WATCH.with(|w| w.set(false));
}
static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("headroom-project-media-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&p).unwrap(); Self(p)
    }
}
impl Drop for Temp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
const RATE: usize = 48000;
fn tone(path: &Path, hz: f32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let pcm: Vec<f32> = (0..RATE*3/4).map(|i| 0.35 * (i as f32 * hz * std::f32::consts::TAU / RATE as f32).sin()).collect();
    files::write(path, &pcm, &pcm, RATE as u32, files::Kind::Wav16).unwrap();
}
fn power(x: &[f32], hz: f64) -> f64 {
    let mut re=0.0; let mut im=0.0;
    for (i, &y) in x.iter().enumerate() {
        let at=std::f64::consts::TAU*hz*i as f64 / RATE as f64;
        re += y as f64*at.cos(); im += y as f64*at.sin();
    }
    (re*re+im*im).sqrt()*2.0/x.len() as f64
}
fn set_power(s: &dsp::Sample, hz: f64) -> f64 {
    // SFZ/SoundFont media is packed to save RAM, so .l may be empty.
    let pcm: Vec<_> = (0..s.len()).map(|i| s.at(i as f64)[0]).collect();
    power(&pcm, hz)
}
fn audio(g: Got) -> Arc<dsp::Sample> { match g { Got::Sample(s) => s, Got::Failed(e) => panic!("media load failed: {e}"), _ => panic!("expected sample") } }
fn get(store: &mut Store, ask: &Ask) -> Got {
    let until=Instant::now()+Duration::from_secs(10);
    loop {
        store.news();
        if let Some(g)=store.get(ask) { return g; }
        assert!(Instant::now()<until, "media job did not finish: {ask:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn workers_use_current_project_and_distinguish_identical_relative_names() {
    let t=Temp::new();
    let a=t.0.join("a"); let b=t.0.join("b"); let library=t.0.join("library");
    tone(&a.join("Audio/tone.wav"),660.0);
    tone(&b.join("Audio/tone.wav"),880.0);
    tone(&library.join("library.wav"),440.0);
    for path in [&a, &b] { std::fs::write(path.join("instrument.sfz"), "<region> sample=Audio/tone.wav key=60\n").unwrap(); }
    let mut store=Store::new(Roots { library:library.clone(), song:None });
    let ask=Ask::Sample("./Audio/tone.wav".into());
    let fit=Ask::Fit("./Audio/tone.wav".into(),1_000_000,0,false,0);
    let set=Ask::Set("./instrument.sfz".into());
    let shared=Ask::Sample("@/library.wav".into());
    let lib=audio(get(&mut store,&shared));
    // Direct assignment was the original desktop operation: get must snapshot
    // the roots even when the store's threads were started before root existed.
    store.roots.song=Some(a.clone());
    let sa=audio(get(&mut store,&ask)); assert!(power(&sa.l,660.0)>0.3);
    assert!(power(&audio(get(&mut store,&fit)).l,660.0)>0.3);
    match get(&mut store,&set) { Got::Set(v)=>assert!(set_power(&v.regions[0].sample,660.0)>0.3), _=>panic!("relative SFZ must load") }
    assert!(Arc::ptr_eq(&sa,&audio(store.now(&ask))));
    // Same serialized ask, different physical file: neither the source,
    // fitted recording nor instrument sets may reuse project A's cached PCM.
    let old=Arc::downgrade(&sa);
    store.set_song_root(Some(b.clone()));
    drop(sa);
    let until=Instant::now()+Duration::from_secs(10);
    while old.upgrade().is_some() {
        store.news(); assert!(Instant::now()<until,"old project PCM was retained"); std::thread::sleep(Duration::from_millis(2));
    }
    let sb=audio(get(&mut store,&ask)); assert!(power(&sb.l,880.0)>0.3 && power(&sb.l,660.0)<0.01);
    assert!(power(&audio(get(&mut store,&fit)).l,880.0)>0.3);
    match get(&mut store,&set) { Got::Set(v)=>assert!(set_power(&v.regions[0].sample,880.0)>0.3), _=>panic!("second SFZ must load") }
    assert!(Arc::ptr_eq(&lib,&audio(get(&mut store,&shared))),"library cache need not be invalidated");
}

#[test]
fn stale_async_results_and_failures_do_not_cross_projects() {
    let t=Temp::new(); let a=t.0.join("old"); let b=t.0.join("new");
    tone(&a.join("Audio/tone.wav"),660.0);
    tone(&b.join("Audio/tone.wav"),880.0);
    let ask=Ask::Sample("./Audio/tone.wav".into()); let fit=Ask::Fit("./Audio/tone.wav".into(),1_000_000,0,false,0);
    let missing=Ask::Sample("./Audio/restored.wav".into());
    tone(&b.join("Audio/restored.wav"),440.0);
    let mut store=Store::new(Roots {library:PathBuf::new(),song:Some(a)});
    assert!(store.get(&ask).is_none());
    assert!(store.get(&fit).is_none());
    assert!(matches!(get(&mut store,&missing),Got::Failed(_)));
    assert!(matches!(store.get(&missing),Some(Got::Failed(_))),"failure is briefly cached, not rescheduled every frame");
    // Queue a new old-scope job, switch before its result is consumed.
    let other=Ask::Fit("./Audio/tone.wav".into(),1_000_000,1200,false,0);
    assert!(store.get(&other).is_none());
    store.set_song_root(Some(b));
    assert!(store.get(&ask).is_none()); assert!(store.get(&fit).is_none());
    let until=Instant::now()+Duration::from_secs(10);
    while store.waiting()>0 {
        for (key,result) in store.news() {
            if key==ask || key==fit { assert!(power(&audio(result).l,880.0)>0.3,"old-scope completion leaked"); }
            else { panic!("a completion from the old project was delivered: {key:?}"); }
        }
        assert!(Instant::now()<until); std::thread::sleep(Duration::from_millis(2));
    }
    assert!(power(&audio(get(&mut store,&missing)).l,440.0)>0.3);
    assert!(power(&audio(get(&mut store,&ask)).l,880.0)>0.3);
}

fn song() -> (Song, u32, u32) {
    let mut song=Song::new();
    let audio=song.add_audio("Audio lane","./Audio/tone.wav",0.75,None);
    song.add_clip(What::Audio(audio),0,PPQ*4);
    let mut instrument=Device::new("sampler"); instrument.sound="./Audio/tone.wav".into();
    let sampler=song.add_channel("Sampler",instrument);
    let pattern=song.patterns[0].id;
    song.notes_mut(pattern,sampler).unwrap().push(Note::new(0,PPQ*2,60,1.0));
    song.add_clip(What::Pattern(pattern),1,PPQ*8);
    (song,audio,sampler)
}
fn blocks(e: &mut Engine, c: &mut Core, song: &Song, audio: u32, sampler: u32) -> Vec<f32> {
    HITS.with(|h| h.set(0));
    e.sync(song,Mode::Song);
    let until=Instant::now()+Duration::from_secs(10);
    loop {
        e.tick();
        callback(c,&mut [],&mut []); // Install plan and late media without advancing the clock.
        if e.health(audio)==Health::Good && e.health(sampler)==Health::Good { break; }
        assert!(Instant::now()<until,"editor media not ready: {:?}, {:?}",e.health(audio),e.health(sampler));
        std::thread::sleep(Duration::from_millis(2));
    }
    e.seek(0.0); e.play(true);
    let (mut l,mut r)=([0.0;128],[0.0;128]); let mut pcm=Vec::new();
    while pcm.len()<RATE*11/2 { callback(c,&mut l,&mut r); e.tick(); pcm.extend_from_slice(&l); }
    assert_eq!(HITS.with(|h| h.get()),0,"media callback allocated/freed on the sound thread");
    pcm
}
fn check(pcm: &[f32], good: f64, wrong: f64) {
    for at in [2,4] {
        let section=&pcm[RATE*at + RATE/10..RATE*at+RATE/2];
        assert!(power(section,good)>0.1,"audio lane/sampler at {at}s not audible");
        assert!(power(section,wrong)<0.01,"wrong project's media at {at}s");
    }
}
#[test]
fn editor_callback_and_offline_render_match_after_open_and_reopen() {
    let t=Temp::new();let a=t.0.join("A");let b=t.0.join("B");
    tone(&a.join("Audio/tone.wav"),660.0);tone(&b.join("Audio/tone.wav"),880.0);
    let (song,audio,sampler)=song();
    let (mut e,mut c)=Engine::new(RATE as f32,0,Roots::default(),Arc::new(Nobody),false,||{});
    e.store.set_song_root(Some(a.clone()));
    check(&blocks(&mut e,&mut c,&song,audio,sampler),660.0,880.0);
    let offline=render::render(&song,&render::Want{tail:0.0,..Default::default()},Roots{song:Some(a),..Default::default()},Arc::new(Nobody),&mut |_|true).unwrap();
    check(&offline.l,660.0,880.0);
    // Exactly the open-project sequence in Studio: empty plan, new roots,
    // identical channel IDs and serialized relative media, then new plan.
    e.play(false);
    e.store.set_song_root(Some(b.clone()));
    e.sync(&Song::new(),Mode::Song);e.tick();
    check(&blocks(&mut e,&mut c,&song,audio,sampler),880.0,660.0);
    let offline=render::render(&song,&render::Want{tail:0.0,..Default::default()},Roots{song:Some(b),..Default::default()},Arc::new(Nobody),&mut |_|true).unwrap();
    check(&offline.l,880.0,660.0);
}

#[test]
fn save_as_rebases_all_media_and_preserves_undo_redo_identity() {
    let t=Temp::new();let old=t.0.join("original/sub");let same_parent=t.0.join("original");let target=t.0.join("elsewhere");let library=t.0.join("library");
    for p in [&old,&target,&library] { std::fs::create_dir_all(p).unwrap(); }
    let (mut song,audio,sampler)=song();
    let mut sfz=Device::new("keys");sfz.sound="./Piano.sfz".into();let sfz=song.add_channel("SFZ",sfz);
    let mut sf2=Device::new("keys");sf2.sound="./Bank.sf2#128:5".into();let sf2=song.add_channel("SF2",sf2);
    let mut slicer=Device::new("slicer");slicer.sound="./Audio/tone.wav".into();let slicer=song.add_channel("Slicer",slicer);
    let mut library_sample=Device::new("sampler");library_sample.sound="@/library.wav".into();let library_sample=song.add_channel("Library",library_sample);
    let absolute=old.join("Audio/tone.wav");
    let mut x=Device::new("sampler");x.sound=absolute.to_string_lossy().into();let absolute_id=song.add_channel("Absolute",x);
    let mut slot=Device::new("sampler");slot.sound="./Audio/tone.wav".into();let slot=song.add_effect(MASTER,slot).unwrap();
    let original=song.clone();let mut undo=song::undo::Undo::new(&song);
    song.tempo=90.0;undo.note(&song,"tempo",None);
    song.tempo=130.0;undo.note(&song,"tempo",None);
    let before=song.clone();
    let from=Roots{library:library.clone(),song:Some(old)};
    let to=Roots{library:library.clone(),song:Some(target)};
    let mut rebase=MediaRebase::new(&from,&to).unwrap();let mut writing=song.clone();rebase.apply(&mut writing).unwrap();
    let mut history=undo.mapped(|s|rebase.apply(s)).unwrap();
    let verify=|s: &Song| {
        assert_eq!(to.find(&s.channel(audio).unwrap().audio.as_ref().unwrap().file),from.find("./Audio/tone.wav"));
        for id in [sampler,slicer] {assert_eq!(to.find(&s.channel(id).unwrap().inst.sound),from.find("./Audio/tone.wav"));}
        assert_eq!(to.find(&s.channel(sfz).unwrap().inst.sound),from.find("./Piano.sfz"));
        assert_eq!(to.find(&s.channel(sf2).unwrap().inst.sound),from.find("./Bank.sf2#128:5"));
        assert_eq!(to.find(&s.slot(slot).unwrap().1.dev.sound),from.find("./Audio/tone.wav"));
        assert_eq!(s.channel(library_sample).unwrap().inst.sound,"@/library.wav");
        assert_eq!(s.channel(absolute_id).unwrap().inst.sound,absolute.to_string_lossy());
    };
    verify(&writing);
    assert_eq!(song,before,"preparing Save As must not mutate original");
    let step=history.undo().unwrap().0;verify(&step);assert_eq!(step.tempo,90.0);
    assert!(Arc::ptr_eq(step.channel(audio).unwrap(),writing.channel(audio).unwrap()),"undo media sharing preserved");
    let step=history.undo().unwrap().0;verify(&step);assert_eq!(step.tempo,120.0);
    let step=history.redo().unwrap().0;verify(&step);assert_eq!(step.tempo,90.0);
    let mut portable=original;
    let mut rebase=MediaRebase::new(&from,&Roots{library,song:Some(same_parent)}).unwrap();rebase.apply(&mut portable).unwrap();
    assert_eq!(portable.channel(audio).unwrap().audio.as_ref().unwrap().file,"./sub/Audio/tone.wav");
    assert_eq!(portable.channel(sf2).unwrap().inst.sound,"./sub/Bank.sf2#128:5");
}

fn replace_paths(s: &mut Song, audio: u32, sampler: u32, name: &str) {
    s.channel_mut(audio).unwrap().audio.as_mut().unwrap().file=name.into();
    s.device_mut(sampler).unwrap().sound=name.into();
}
fn play_without_file_news(e:&mut Engine,c:&mut Core)->Vec<f32> {
    e.seek(0.0); e.play(true);
    let mut pcm=Vec::new();let(mut l,mut r)=([0f32;128],[0f32;128]);
    while pcm.len()<RATE*11/2 {
        callback(c,&mut l,&mut r);
        pcm.extend_from_slice(&l);
    }
    pcm
}
fn silent_sources(pcm:&[f32]) {
    for at in [2,4] {
        let section=&pcm[RATE*at + RATE/10..RATE*at+RATE/2];
        assert!(section.iter().all(|x|x.abs()<1e-6),"old recording/instrument leaked at {at}s");
    }
}
#[test]
fn replacing_source_never_plays_previous_file_and_hidden_media_retries() {
    let t=Temp::new(); let root=t.0.join("project");
    tone(&root.join("Audio/tone.wav"),660.0);
    tone(&root.join("Audio/replacement.wav"),880.0);
    let (mut song,audio,sampler)=song();
    let (mut e,mut c)=Engine::new(RATE as f32,0,Roots{song:Some(root.clone()),..Default::default()},Arc::new(Nobody),false,||{});
    check(&blocks(&mut e,&mut c,&song,audio,sampler),660.0,880.0);

    // Do not deliver any worker news while the replacement is being decoded:
    // the render callback must not keep sounding the old source.
    e.play(false);
    replace_paths(&mut song,audio,sampler,"./Audio/replacement.wav");
    e.sync(&song,Mode::Song);
    HITS.with(|h|h.set(0));
    silent_sources(&play_without_file_news(&mut e,&mut c));
    assert_eq!(HITS.with(|h|h.get()),0,"clearing previous media allocates/frees on callback");
    check(&blocks(&mut e,&mut c,&song,audio,sampler),880.0,660.0);

    // An actual missing replacement is also silent, both while pending and
    // after failure. Restoring it must work even without waveform UI polling.
    e.play(false);
    replace_paths(&mut song,audio,sampler,"./Audio/not-yet.wav");
    e.sync(&song,Mode::Song);
    HITS.with(|h|h.set(0));
    silent_sources(&play_without_file_news(&mut e,&mut c));
    let until=Instant::now()+Duration::from_secs(10);
    while !matches!(e.health(audio),Health::Broken(_)) || !matches!(e.health(sampler),Health::Broken(_)) {
        e.tick();callback(&mut c,&mut [],&mut []);
        assert!(Instant::now()<until);std::thread::sleep(Duration::from_millis(2));
    }
    silent_sources(&play_without_file_news(&mut e,&mut c));
    assert_eq!(HITS.with(|h|h.get()),0,"failed source clears must not allocate/free on callback");
    tone(&root.join("Audio/not-yet.wav"),440.0);
    // Before the retry deadline there is no requeue even after many editor ticks.
    for _ in 0..1000 { e.tick(); assert_eq!(e.store.waiting(),0); }
    assert!(matches!(e.health(audio),Health::Broken(_)));
    assert!(matches!(e.health(sampler),Health::Broken(_)));
    // No direct Store::get, Engine::sample, panel or waveform calls here.
    check(&blocks(&mut e,&mut c,&song,audio,sampler),440.0,880.0);
}
