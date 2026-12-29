use dsp::*;

fn close_drum_hits(block: usize, drive: f32, noise: f32) -> Vec<f32> {
    let sr = 48000.0;
    let kind = kind("drums").unwrap();
    let mut params: Vec<_> = kind.params.iter().map(|p| p.def).collect();
    for (id, value) in [("drive", drive), ("click", 0.0), ("noise", noise), ("human", 0.0)] {
        params[kind.params.iter().position(|p| p.id == id).unwrap()] = value;
    }
    let mut d = make("drums", sr, &params).unwrap();
    let hit = |id, key| Ev::On { id, key, vel: 0.8, pan: 0.0, fine: 0.0 };
    let events = [(0, hit(1, 60)), (2400, hit(2, 62)), (2600, hit(3, 60))];
    let mut out = vec![];
    // The first 4800 frames contain both the new hit and the previous hit's short fade.
    for at in (0..4800).step_by(block) {
        let n = block.min(4800-at);
        let ev: Vec<_> = events.iter().filter(|(t, _)| *t >= at && *t < at+n)
            .map(|(t, e)| Event { at: (*t-at) as u32, ev: *e }).collect();
        let mut l = vec![0.0; n];
        let mut r = vec![0.0; n];
        let c = Ctx { sr, tempo: 120.0, beat: at as f64/24000.0, playing: true, events: &ev, side: None };
        d.run(&c, &mut l, &mut r);
        out.extend(l);
    }
    out
}

#[test]
fn close_drum_retriggers_are_independent_of_audio_block_size() {
    for noise in [0.0, 0.6] {
      let reference = close_drum_hits(32, 0.75, noise);
      for block in [64, 128, 257, 512] {
        let other = close_drum_hits(block, 0.75, noise);
        let worst = reference.iter().zip(other).map(|(a,b)| (a-b).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.002, "noise {noise}, block {block}: sample difference {worst}");
      }
    }
}

fn sampler_retrigger(cut: bool, slicer: bool) -> Vec<f32> {
    use std::sync::Arc;
    let sr = 48000.0;
    let k = kind(if slicer { "slicer" } else { "sampler" }).unwrap();
    let mut p: Vec<_> = k.params.iter().map(|p| p.def).collect();
    if !slicer { p[k.params.iter().position(|p| p.id == "cut").unwrap()] = if cut { 1.0 } else { 0.0 }; }
    let mut d = make(k.id, sr, &p).unwrap();
    // A continuous synthetic tone, deliberately aligned at the two retriggers.
    // Each individual voice peaks at 0.8, safely below full scale.
    let sample = Sample { sr, l: (0..12000).map(|i| 0.8 * (i as f32 * std::f32::consts::TAU / 120.0).cos()).collect(), ..Default::default() };
    let sample = Arc::new(sample);
    if slicer {
        let mut set = inst::keys::Set { cuts: vec![0], regions: vec![inst::keys::Region {
            lo: 0, hi: 127, vlo: 0, vhi: 127, root: 60.0, gain: 0.0, pan: 0.0,
            turn: 0, turns: 1, sample, start: 0, end: 12000, lp: None,
            env: env::Adsr::default(), choke: 0, track: 1.0, release: false, cut: 0.0,
        }], ..Default::default() };
        set.index();
        d.load(Material::Many(Arc::new(set)));
    } else { d.load(Material::One(sample)); }
    let mut l = vec![0.0; 256];
    let mut r = l.clone();
    let mut out = vec![];
    let hit = |id| Ev::On { id, key: 60, vel: 1.0, pan: 0.0, fine: 0.0 };
    let events = [(0, hit(1)), (1200, hit(2)), (1320, hit(3))];
    for at in (0..4096).step_by(256) {
        l.fill(0.0); r.fill(0.0);
        let ev: Vec<_> = events.iter().filter(|(t, _)| *t >= at && *t < at+256)
            .map(|(t,e)| Event { at: (*t-at) as u32, ev: *e }).collect();
        let c = Ctx { sr, tempo: 120.0, beat: at as f64/24000.0, playing: true, events: &ev, side: None };
        d.run(&c, &mut l, &mut r);
        out.extend(&l);
    }
    out
}

#[test]
fn cut_self_retrigger_does_not_double_the_peak() {
    let a = sampler_retrigger(true, false);
    let peak = a.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
    assert!(peak < 0.81, "cut-self retrigger peak {peak}");
    // Polyphonic mode must still mix the voices, not silently limit them.
    let b = sampler_retrigger(false, false);
    let peak = b.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
    assert!(peak > 1.5, "polyphonic peak {peak}");
}

#[test]
fn slicer_retrigger_does_not_double_the_peak() {
    let peak = sampler_retrigger(true, true).iter().map(|x| x.abs()).fold(0.0f32, f32::max);
    assert!(peak < 0.81, "slicer retrigger peak {peak}");
}
