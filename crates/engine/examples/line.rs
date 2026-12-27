//! Plays a small song through the real sound system for a while and says how it went.
use engine::{io::*, seq::Mode, *}; use song::*; use std::{sync::Arc, time::Duration};
fn main() {
    let a: Vec<String> = std::env::args().collect(); let frames = a.get(1).and_then(|s| s.parse().ok()).unwrap_or(128); let secs = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(5u64); let many = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(4usize);
    for p in places() { println!("{p:?}"); }
    let mut s = Song::new(); let p = s.patterns[0].id; for i in 0..many { let c = s.add_channel("w", Device::new(["wave", "fm", "bass", "drums"][i % 4])); for j in (i % 3..16).step_by(3) { s.toggle_step(p, c, j); } let t = s.channel(c).unwrap().track; for k in ["eq", "comp", "reverb"] { s.add_effect(t, Device::new(k)); } } s.add_effect(MASTER, Device::new("limiter"));
    let (mut e, c) = Engine::new(48000.0, 3, files::Roots::default(), Arc::new(build::Nobody), false, move || { hurry(frames, 48000); }); e.sync(&s, Mode::Pattern(p)); e.play(true);
    let l = Line::open(c, &Setup { frames, ..Default::default() }).map_err(|e| e.1).unwrap(); let mut most = 0.0f32;
    for i in 0..secs * 4 { std::thread::sleep(Duration::from_millis(250)); e.tick(); if i == 1 { e.shared.late.store(0, std::sync::atomic::Ordering::Relaxed); e.shared.peak_load.set(0.0); } most = most.max(e.shared.peak_load.get()); }
    println!("{:?} load {:.1}% peak {:.1}% late {} blocks {}", l.status(), e.shared.load.get() * 100.0, most * 100.0, e.shared.late.load(std::sync::atomic::Ordering::Relaxed), e.shared.blocks.load(std::sync::atomic::Ordering::Relaxed)); l.close();
}
