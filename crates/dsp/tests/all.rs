//! Every device, with every knob at its ends: no bad numbers, nothing that runs away, nothing slow.
use dsp::{util::*, *};
use std::sync::Arc;

fn material(id: &str) -> Material {
    let sr = 44100.0; let mut r = Rng::new(8); let l: Vec<f32> = (0..66150).map(|i| { let t = i as f32 / sr; (sin1(t * 220.0) * 0.5 + r.both() * 0.1) * (-(t % 0.375) * 6.0).exp() }).collect();
    let s = Arc::new(Sample { sr, l, ..Default::default() });
    match id { "sampler" => Material::One(s), "slicer" | "keys" => { let cuts = s.onsets(0.5); let n = s.len() as u32; let mut set = inst::keys::Set { regions: vec![inst::keys::Region { lo: 0, hi: 127, vlo: 0, vhi: 127, root: 60.0, gain: 0.0, pan: 0.0, turn: 0, turns: 1, sample: s, start: 0, end: n, lp: Some((20000, 60000)), env: env::Adsr { a: 0.001, h: 0.0, d: 1.0, s: 1.0, r: 0.3 }, choke: 0, track: 1.0, release: false, cut: 0.0 }], cuts, ..Default::default() }; set.index(); Material::Many(Arc::new(set)) } _ => Material::None }
}
/// Plays a few notes (or noise bursts) through a device; gives back peak, loudness and time taken per second of sound.
fn play(k: &Kind, v: &[f32], secs: f32, keep: Option<&mut Vec<f32>>) -> (f32, f32, f64) {
    let sr = 48000.0; let mut d = make(k.id, sr, v).unwrap(); let _ = d.load(material(k.id)); let mut r = Rng::new(3);
    let n = 128; let blocks = (secs * sr) as usize / n; let (mut pk, mut e) = (0.0f32, 0.0f64); let mut out = vec![]; let side: Vec<f32> = (0..n).map(|i| sin1(i as f32 * 0.01)).collect(); let t0 = std::time::Instant::now();
    for b in 0..blocks {
        let (mut l, mut rr) = (vec![0.0; n], vec![0.0; n]); let mut ev = vec![];
        if k.class == Class::Instrument { if b % 90 == 0 { for (j, key) in [60u8, 64, 67].iter().enumerate() { ev.push(Event { at: j as u32 * 7, ev: Ev::On { id: (b * 4 + j) as u32 + 1, key: *key, vel: 0.8, pan: 0.0, fine: 0.0 } }); } } if b % 90 == 70 { for j in 0..3 { ev.push(Event { at: 9, ev: Ev::Off { id: (b / 90 * 90 * 4 + j) as u32 + 1 } }); } } if b % 90 == 30 { ev.push(Event { at: 3, ev: Ev::Slide { key: 55, secs: 0.05 } }); } }
        else { for i in 0..n { let t = (b * n + i) as f32 / sr; let g = (-(t % 0.5) * 8.0).exp() * 0.6; l[i] = (sin1(t * 110.0) + r.both() * 0.4) * g; rr[i] = (sin1(t * 165.0) + r.both() * 0.4) * g; } }
        let c = Ctx { sr, tempo: 120.0, beat: b as f64 * n as f64 / sr as f64 * 2.0, playing: true, events: &ev, side: Some([&side, &side]) };
        d.run(&c, &mut l, &mut rr); for i in 0..n { assert!(l[i].is_finite() && rr[i].is_finite(), "{} gave a bad number at {b}", k.id); pk = pk.max(l[i].abs()).max(rr[i].abs()); e += (l[i] * l[i] + rr[i] * rr[i]) as f64; } if keep.is_some() { out.extend(l.iter().zip(&rr).flat_map(|(a, b)| [*a, *b])); }
    }
    let t = t0.elapsed().as_secs_f64() / secs as f64; if let Some(k) = keep { *k = out; } (pk, (e / (blocks * n * 2) as f64).sqrt() as f32, t)
}
#[test] fn plain() { for k in kinds() { let v: Vec<f32> = k.params.iter().map(|p| p.def).collect(); let (pk, rms, t) = play(k, &v, 4.0, None); println!("{:9} peak {:6.2} dB  rms {:6.2} dB  {:5.2}% of a core", k.id, db(pk), db(rms), t * 100.0); assert!(rms > 1e-4, "{} is silent", k.id); assert!(pk < 4.0, "{} too loud: {pk}", k.id); assert!(t < 0.2, "{} too slow: {t}", k.id); } }
#[test] fn ends() { for k in kinds() { for (i, p) in k.params.iter().enumerate() { for x in [p.min, p.max] { let mut v: Vec<f32> = k.params.iter().map(|p| p.def).collect(); v[i] = x; let (pk, _, _) = play(k, &v, 0.8, None); assert!(pk < 200.0, "{} {} at {x}: {pk}", k.id, p.id); } } } }
#[test] fn any() { let mut r = Rng::new(1234); for k in kinds() { for round in 0..60 { let v: Vec<f32> = k.params.iter().map(|p| p.from_knob(r.unit())).collect(); let (pk, _, _) = play(k, &v, 0.8, None); assert!(pk < 200.0, "{} round {round}: {pk} {v:?}", k.id); } } }
#[test] fn knobs() { for k in kinds() { let mut ids = std::collections::HashSet::new(); for p in k.params { assert!(ids.insert(p.id), "{} has {} twice", k.id, p.id); assert!(p.def >= p.min && p.def <= p.max, "{} {}", k.id, p.id); assert!((p.from_knob(p.to_knob(p.def)) - p.def).abs() < (p.max - p.min) * 0.01 + 1e-3); assert!(!p.help.is_empty()); } } }
