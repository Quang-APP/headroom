use dsp::Sample;
use engine::{files::*, seq::Mode, *};
use song::*;
use std::{alloc::{GlobalAlloc, Layout, System}, cell::Cell, sync::Arc};

// Counts what the sound thread takes from memory. It must be nothing.
thread_local!(static WATCH: Cell<bool> = const { Cell::new(false) }; static HITS: Cell<u32> = const { Cell::new(0) });
struct Watch; unsafe impl GlobalAlloc for Watch { unsafe fn alloc(&self, l: Layout) -> *mut u8 { let _ = WATCH.try_with(|w| if w.get() { HITS.with(|h| h.set(h.get() + 1)) }); unsafe { System.alloc(l) } } unsafe fn dealloc(&self, p: *mut u8, l: Layout) { let _ = WATCH.try_with(|w| if w.get() { HITS.with(|h| h.set(h.get() + 1)) }); unsafe { System.dealloc(p, l) } } }
#[global_allocator] static A: Watch = Watch;

struct Rig { e: Engine, c: Core, out: Vec<f32> }
impl Rig {
    fn new(threads: usize) -> Rig { let (e, c) = Engine::new(48000.0, threads, Roots::default(), Arc::new(build::Nobody), false, || {}); let mut l = vec![0.0; 64]; l[0] = 1.0; e.store.put(Ask::Sample("imp".into()), Got::Sample(Arc::new(Sample { sr: 48000.0, l, ..Default::default() }))); Rig { e, c, out: vec![] } }
    fn run(&mut self, frames: usize, block: usize) { let (mut l, mut r) = (vec![0.0; block], vec![0.0; block]); let mut n = 0; while n < frames { WATCH.with(|w| w.set(true)); self.c.render(&mut l, &mut r, None); WATCH.with(|w| w.set(false)); self.out.extend(&l); n += block; } }
    fn hits(&self, over: f32) -> Vec<usize> { self.out.iter().enumerate().filter(|(_, x)| x.abs() > over).map(|(i, _)| i).collect() }
}
fn imp() -> Device { let mut d = Device::new("sampler"); d.sound = "imp".into(); d.with(&[("vel", 0.0), ("a", 0.0005)]) }
fn beat() -> (Song, Id, Id) { let mut s = Song::new(); let c = s.add_channel("Hit", imp()); let p = s.patterns[0].id; for i in [0, 4, 8, 12] { s.toggle_step(p, c, i); } (s, c, p) }

#[test] fn on_time() {
    // At 120 a beat is 24000 frames, whatever the size of the blocks.
    for block in [32, 64, 100, 441, 1024] { let (s, _, p) = beat(); let mut r = Rig::new(0); r.e.sync(&s, Mode::Pattern(p)); r.e.play(true); r.run(48000 * 5, block); let h = r.hits(0.1); assert_eq!(h, (0..12).map(|i| i * 24000).filter(|i| *i < r.out.len()).collect::<Vec<_>>(), "block {block}"); }
}
#[test] fn song_and_clips() {
    let (mut s, _, p) = beat(); s.add_clip(What::Pattern(p), 0, PPQ * 4); let k = s.add_clip(What::Pattern(p), 1, PPQ * 8); s.clip_mut(k).unwrap().off = PPQ; s.clip_mut(k).unwrap().len = PPQ * 6;
    let mut r = Rig::new(2); r.e.sync(&s, Mode::Song); r.e.play(true); r.run(24000 * 16, 128); let b = 24000; assert_eq!(r.hits(0.1), [4, 5, 6, 7, 8, 9, 10, 11, 12, 13].map(|x| x * b).to_vec());
    // From the middle, and with a part that goes round.
    s.round = Some((PPQ * 4, PPQ * 6)); r.out.clear(); r.e.sync(&s, Mode::Song); r.e.seek(PPQ as f64 * 4.0); r.run(b * 6, 128); assert_eq!(r.hits(0.1).len(), 6);
}
#[test] fn delays_line_up() {
    // One track has a limiter, which looks ahead. Both hits must still come out together.
    let (mut s, c, p) = beat(); let c2 = s.add_channel("Two", imp()); for i in [0, 4, 8, 12] { s.toggle_step(p, c2, i); } let t = s.channel(c).unwrap().track; s.add_effect(t, Device::new("limiter").with(&[("ceil", 0.0)])); let _ = c2;
    let mut r = Rig::new(0); r.e.sync(&s, Mode::Pattern(p)); r.e.play(true); r.run(30000, 128); let h = r.hits(0.2); assert!(h.iter().max().unwrap() - h[0] - 24000 < 2, "{h:?}"); assert!(h[0] > 50 && h[0] < 150);
}
#[test] fn nothing_is_taken_from_memory() {
    let mut s = Song::new(); let p = s.patterns[0].id; for k in ["wave", "fm", "bass", "drums"] { let c = s.add_channel(k, Device::new(k)); for i in 0..16 { s.toggle_step(p, c, i); } let ch = s.channel_mut(c).unwrap(); ch.chord = vec![0, 4, 7]; if k == "fm" { ch.arp.on = true; } } let ts: Vec<Id> = s.tracks.iter().map(|t| t.id).collect(); for (i, k) in dsp::kinds().iter().filter(|k| k.class == dsp::Class::Effect).enumerate() { s.add_effect(ts[i % ts.len()], Device::new(k.id)); } s.add_clip(What::Pattern(p), 0, 0);
    let w = s.channels[0].id; let cv = s.add_curve("x", Aim::Knob(w, 1), 0.0, PPQ * 4); s.curve_mut(cv).unwrap().points[1].v = 1.0; s.add_clip(What::Curve(cv), 1, 0);
    let mut r = Rig::new(0); r.e.sync(&s, Mode::Song); r.e.play(true); HITS.with(|h| h.set(0)); r.run(48000, 128);
    for i in 0..40 { s.toggle_step(p, w, i % 16); s.device_mut(w).unwrap().v[1] = (i % 20) as f32; r.e.sync(&s, Mode::Song); r.e.note_on(w, 60, 0.5); r.run(1000, 128); r.e.note_off(w, 60); r.e.tick(); } r.e.play(false); r.run(4800, 128);
    assert_eq!(HITS.with(|h| h.get()), 0); assert!(r.out.iter().all(|x| x.is_finite())); assert!(r.out.iter().any(|x| x.abs() > 0.05));
}
#[test] fn edits_leave_no_gap() {
    // A steady tone while the song around it changes: no jump between two samples may be larger than the tone's own.
    let mut s = Song::new(); let c = s.add_channel("Tone", Device::new("wave").with(&[("e1_s", 1.0), ("f_on", 0.0), ("drift", 0.0), ("phase", 0.0)])); let p = s.patterns[0].id; s.notes_mut(p, c).unwrap().push(Note::new(0, PPQ * 400, 60, 0.8)); s.pattern_mut(p).unwrap().fixed = PPQ * 400;
    let mut r = Rig::new(3); r.e.sync(&s, Mode::Pattern(p)); r.e.play(true); r.run(24000, 128); let step = |o: &[f32]| o.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max); let calm = step(&r.out[12000..]); r.out.clear();
    for i in 0..60 { match i % 6 { 0 => { let t = s.channel(c).unwrap().track; s.add_effect(t, Device::new("eq")); } 1 => { s.add_channel("n", Device::new("fm")); } 2 => { let n = s.new_pattern(); s.add_clip(What::Pattern(n), 0, 0); } 3 => { s.channel_mut(c).unwrap().vol = 0.5 + (i % 5) as f32 * 0.05; } 4 => { let t = s.add_track("bus"); let from = s.channel(c).unwrap().track; s.route(from, t); } _ => { let t = s.channel(c).unwrap().track; let id = s.track(t).unwrap().slots[0].id; s.remove_effect(id); } } r.e.sync(&s, Mode::Pattern(p)); r.e.tick(); r.run(1280, 128); }
    let worst = step(&r.out); assert!(worst < calm * 1.35, "{worst} against {calm}");
}
#[test] fn solo_and_mute() { let (mut s, c, p) = beat(); let c2 = s.add_channel("Two", imp()); s.toggle_step(p, c2, 2); let mut r = Rig::new(0); s.channel_mut(c2).unwrap().solo = true; r.e.sync(&s, Mode::Pattern(p)); r.e.play(true); r.run(48000, 128); assert_eq!(r.hits(0.1), vec![12000]); s.channel_mut(c2).unwrap().solo = false; let t = s.channel(c).unwrap().track; s.track_mut(t).unwrap().solo = true; r.e.sync(&s, Mode::Pattern(p)); r.run(4800, 128); r.out.clear(); r.e.seek(0.0); r.run(48000, 128); assert_eq!(r.hits(0.1), vec![0, 24000]); }
#[test] fn recordings_follow_the_tempo() {
    // Two seconds at 120, with a hit every half second, in a song at 150: hits every 0.4 seconds.
    let mut l = vec![0.0f32; 96000]; for h in 0..4 { for i in 0..400 { l[h * 24000 + i] = (1.0 - i as f32 / 400.0) * if i % 40 < 20 { 0.8 } else { -0.8 }; } } let mut s = Song::new(); s.tempo = 150.0; let c = s.add_audio("Loop", "loop", 2.0, Some(120.0)); s.add_clip(What::Audio(c), 0, 0); assert_eq!(s.clips[0].len, PPQ * 4);
    let mut r = Rig::new(0); r.e.wait = true; r.e.store.put(Ask::Sample("loop".into()), Got::Sample(Arc::new(Sample { sr: 48000.0, l, ..Default::default() }))); r.e.sync(&s, Mode::Song); r.e.play(true); r.run(76800, 128); let h = r.hits(0.25); let mut first = vec![]; for x in h { if first.last().is_none_or(|l| x - l > 6000) { first.push(x); } } assert_eq!(first.len(), 4, "{first:?}"); for (i, f) in first.iter().enumerate() { assert!((*f as i32 - i as i32 * 19200).abs() < 700, "{first:?}"); }
}
#[test] fn curves_turn_knobs() { let (mut s, c, p) = beat(); s.add_clip(What::Pattern(p), 0, 0); let t = s.channel(c).unwrap().track; let v = s.add_curve("v", Aim::TrackVol(t), 0.0, PPQ * 4); { let k = s.curve_mut(v).unwrap(); k.points[1].v = 0.8; } s.add_clip(What::Curve(v), 1, 0); let mut r = Rig::new(0); r.e.sync(&s, Mode::Song); r.e.play(true); r.run(96000, 128); let a: Vec<f32> = [24000, 48000, 72000].iter().map(|i| r.out[*i].abs()).collect(); assert!(a[0] < a[1] && a[1] < a[2] && a[2] > 0.2, "{a:?}"); r.e.play(false); r.run(1000, 128); assert!(r.e.live_strip(t, 0).is_none()); }
#[test] fn files_there_and_back() {
    let d = std::env::temp_dir().join(format!("hr{}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); let l: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect(); let r: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.031).sin() * 0.5).collect();
    for (k, tol) in [(Kind::Wav16, 2e-4), (Kind::Wav24, 1e-6), (Kind::Wav32, 1e-7), (Kind::Flac, 1e-6), (Kind::Ogg, 0.05), (Kind::Mp3, 0.05)] { let p = d.join(format!("a{k:?}.{}", k.ext())); write(&p, &l, &r, 48000, k).unwrap(); let s = read(&p).unwrap_or_else(|e| panic!("{k:?} {e}")); assert_eq!(s.sr, 48000.0); assert!((s.len() as i32 - 48000).abs() < 2500, "{k:?} {}", s.len()); // Lossy files may begin a little late.
        let best = (0..2400usize).map(|o| (0..8000).map(|i| (s.l.get(i + 9000 + o).copied().unwrap_or(9.0) - l[i + 9000]).abs()).fold(0.0f32, f32::max)).take_while(|_| true).fold(9.0f32, f32::min); assert!(best <= tol, "{k:?}: {best}"); }
    if std::env::var("KEEP").is_err() { std::fs::remove_dir_all(&d).unwrap(); }
}
#[test] fn other_peoples_flac() { let d = std::env::var("FLACS").unwrap_or_default(); if d.is_empty() { return; } let mut n = 0; for e in std::fs::read_dir(d).unwrap().flatten() { if e.path().extension().is_some_and(|x| x == "flac") { let s = read(&e.path()).unwrap_or_else(|x| panic!("{:?} {x}", e.path())); assert!(s.len() > 100); n += 1; } } println!("{n} read"); }
#[test] fn renders_like_it_plays() { let (mut s, _, p) = beat(); s.add_clip(What::Pattern(p), 0, 0); s.add_effect(MASTER, Device::new("limiter")); let roots = Roots::default(); s.channels.clear(); let c = s.add_channel("K", Device::new("drums")); let p = s.patterns[0].id; for i in [0, 4, 8, 12] { s.toggle_step(p, c, i); } let o = render::render(&s, &render::Want::default(), roots, Arc::new(build::Nobody), &mut |_| true).unwrap(); assert!(o.l.len() >= 96000 && o.l.len() < 96000 + 48000 * 7); let first = o.l.iter().position(|x| x.abs() > 0.01).unwrap(); assert!(first < 60, "{first}"); let (lufs, pk) = render::loudness(&o.l, &o.r, 48000.0); assert!(lufs > -40.0 && pk <= 0.0, "{lufs} {pk}"); }
#[test] fn close_sampler_notes_do_not_clip() {
    // The default Cut itself setting should crossfade, not sum two full-level hits.
    // Use a synthetic tone to avoid relying on an installed sound library.
    let sr = 48000.0;
    let l = (0..12000).map(|i| 0.8 * (i as f32 * std::f32::consts::TAU / 120.0).cos()).collect();
    for block in [32, 64, 128, 257, 512] {
        let mut r = Rig::new(0);
        r.e.store.put(Ask::Sample("tone".into()), Got::Sample(Arc::new(Sample { sr, l: Vec::clone(&l), ..Default::default() })));
        let mut s = Song::new(); let mut inst = Device::new("sampler"); inst.sound = "tone".into();
        let ch = s.add_channel("Tone", inst); let p = s.patterns[0].id;
        // 48 ticks is exactly 1200 samples at 120 BPM, so the two waves line up.
        for t in [0, 48, 53] { s.notes_mut(p, ch).unwrap().push(Note::new(t, 48, 60, 1.0)); }
        r.e.sync(&s, Mode::Pattern(p)); r.e.play(true); r.run(4096, block);
        let peak = r.out.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        assert!(peak > 0.5 && peak < 0.66, "block {block}: peak {peak}");
    }
}
