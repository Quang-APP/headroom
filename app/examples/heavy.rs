//! A song far bigger than usual: 48 sounds playing chords all the time, three effects on each. Tells how much of its time it takes.
use engine::{build::Nobody, files::Roots, render::{Want, render}, seq::Mode};
use headroom::presets;
use song::*;
fn main() {
    let lib = headroom::studio::library_dir(); let mut s = Song::new(); s.tempo = 128.0; let ps = presets::all(); let inst: Vec<_> = ps.iter().filter(|p| matches!(p.kind, "wave" | "fm" | "808" | "drums")).collect(); let fx = ["eq", "comp", "reverb", "delay", "chorus", "dist", "filter", "stereo"]; let p = s.patterns[0].id;
    let many: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(48); for i in 0..many { let q = inst[i * inst.len() / many]; let mut d = Device::new(q.kind); q.put(&mut d); let c = s.add_channel(&format!("S{i}"), d); s.channel_mut(c).unwrap().vol = 0.25; let t = s.channel(c).unwrap().track; for k in 0..3 { let f = fx[(i + k * 3) % fx.len()]; if dsp::kind(f).is_some() { s.add_effect(t, Device::new(f)); } }
        let v: Vec<Note> = (0..32).flat_map(|b| [0u8, 3, 7, 10].map(|k| Note { t: b * PPQ / 2 + (i as i64 * 37) % 200, len: PPQ / 2 + 200, key: 40 + (i % 3) as u8 * 12 + k, vel: 0.7, pan: 0.0, fine: 0.0, slide: false })).collect(); *s.notes_mut(p, c).unwrap() = v; }
    let l = s.pattern(p).unwrap().len(s.bar()); for i in 0..2 { s.add_clip(What::Pattern(p), 0, i * l); }
    let t = std::time::Instant::now(); let o = render(&s, &Want { tail: 0.5, ..Default::default() }, Roots { library: lib, song: None }, std::sync::Arc::new(Nobody), &mut |_| true).unwrap(); let secs = o.l.len() as f64 / 48000.0; let ok = o.l.iter().all(|x| x.is_finite()); println!("{} sounds, {} effects, {:.0} s of song in {:.1} s: {:.0}% of its time, fine {ok}", s.channels.len(), s.tracks.iter().map(|t| t.slots.len()).sum::<usize>(), secs, t.elapsed().as_secs_f64(), t.elapsed().as_secs_f64() / secs * 100.0);
}
