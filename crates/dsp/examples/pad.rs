//! One synth holding chords, for a look at where the time goes: `pad wave a_on=1 a_table=1 …`
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect(); let k = dsp::kind(&a[0]).unwrap(); let mut v: Vec<f32> = k.params.iter().map(|p| p.def).collect(); for x in &a[1..] { let (n, x) = x.split_once('=').unwrap(); v[k.params.iter().position(|p| p.id == n).unwrap()] = x.parse().unwrap(); } let mut d = dsp::make(&a[0], 48000.0, &v).unwrap(); let t = std::time::Instant::now(); let blocks = 600;
    for b in 0..blocks { let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]); let mut ev = vec![]; if b % 94 == 0 { for (i, key) in [48u8, 55, 60, 64].iter().enumerate() { ev.push(dsp::Event { at: 0, ev: dsp::Ev::On { id: b * 8 + i as u32 + 1, key: *key, vel: 0.8, pan: 0.0, fine: 0.0 } }); } } if b % 94 == 80 { for i in 0..4 { ev.push(dsp::Event { at: 0, ev: dsp::Ev::Off { id: (b - 80) * 8 + i + 1 } }); } } d.run(&dsp::Ctx { sr: 48000.0, tempo: 120.0, beat: 0.0, playing: true, events: &ev, side: None }, &mut l, &mut r); }
    println!("{:.2}%", t.elapsed().as_secs_f64() / (blocks as f64 * 128.0 / 48000.0) * 100.0);
}
