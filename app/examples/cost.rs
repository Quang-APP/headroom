//! What every ready-made sound costs while a chord of four keys is held, as a part of one core.
use headroom::presets;
fn main() {
    let sr = 48000.0; let n = 128; let mut o: Vec<(f64, String)> = vec![]; let want = std::env::args().nth(1);
    for p in presets::all() { if want.as_deref().is_some_and(|w| w != p.kind && w != p.name) { continue; } let Some(k) = dsp::kind(p.kind) else { continue }; if matches!(p.kind, "keys" | "sampler" | "slicer") { continue; } let mut d = song::Device::new(p.kind); p.put(&mut d); let mut dev = dsp::make(p.kind, sr, &d.v).unwrap(); let mut spent = 0.0; let mut rng = 1u32; let blocks = 750;
        for b in 0..blocks { let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]); let mut ev = vec![]; if k.class == dsp::Class::Instrument { if b % 94 == 0 { for (i, key) in [48u8, 55, 60, 64].iter().enumerate() { ev.push(dsp::Event { at: 0, ev: dsp::Ev::On { id: (b * 8 + i + 1) as u32, key: *key, vel: 0.8, pan: 0.0, fine: 0.0 } }); } } if b % 94 == 80 { for i in 0..4 { ev.push(dsp::Event { at: 0, ev: dsp::Ev::Off { id: ((b - 80) * 8 + i + 1) as u32 } }); } } } else { for (l, r) in l.iter_mut().zip(&mut r) { rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5; *l = rng as i32 as f32 / 8e9; *r = *l; } }
            let t = std::time::Instant::now(); dev.run(&dsp::Ctx { sr, tempo: 120.0, beat: (b * n) as f64 / 24000.0, playing: true, events: &ev, side: None }, &mut l, &mut r); spent += t.elapsed().as_secs_f64(); }
        o.push((spent / (blocks * n) as f64 * sr as f64 * 100.0, format!("{} {}", p.kind, p.name))); }
    o.sort_by(|a, b| b.0.total_cmp(&a.0)); for (c, n) in o.iter().take(30) { println!("{c:6.2}% {n}"); } println!("mean {:.2}%", o.iter().map(|x| x.0).sum::<f64>() / o.len() as f64);
}
