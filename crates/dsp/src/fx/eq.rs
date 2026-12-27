use crate::{filter::*, util::*, *};
use Curve::*;
pub const BANDS: usize = 8;
pub const TYPES: &[&str] = &["Bell", "Low shelf", "High shelf", "Low cut", "High cut", "Notch"];
pub const SLOPES: &[&str] = &["12 dB", "24 dB", "48 dB"];
/// Knobs of one band: on, kind, frequency, gain, width, slope.
pub const EACH: usize = 6;
const fn table() -> [P; BANDS * EACH + 1] {
    const ID: [[&str; EACH]; BANDS] = [["on1", "type1", "hz1", "gain1", "q1", "slope1"], ["on2", "type2", "hz2", "gain2", "q2", "slope2"], ["on3", "type3", "hz3", "gain3", "q3", "slope3"], ["on4", "type4", "hz4", "gain4", "q4", "slope4"], ["on5", "type5", "hz5", "gain5", "q5", "slope5"], ["on6", "type6", "hz6", "gain6", "q6", "slope6"], ["on7", "type7", "hz7", "gain7", "q7", "slope7"], ["on8", "type8", "hz8", "gain8", "q8", "slope8"]];
    const HZ: [f32; BANDS] = [30.0, 100.0, 250.0, 700.0, 1800.0, 4500.0, 10000.0, 18000.0];
    const T: [usize; BANDS] = [3, 1, 0, 0, 0, 0, 2, 4];
    let mut o = [p("out", "Output", -24.0, 24.0, 0.0, Lin, Unit::Db, "Level after the equalizer. Turn it down by as much as you boosted, to compare fairly."); BANDS * EACH + 1];
    let mut i = 0;
    while i < BANDS {
        let d = ID[i]; let k = i * EACH;
        o[k] = switch(d[0], "Band on", i > 0 && i < BANDS - 1, "Switches this band.");
        o[k + 1] = pick(d[1], "Band type", TYPES, T[i], "Bell: around one spot. Shelf: everything below or above. Cut: takes away everything beyond. Notch: a very narrow hole.");
        o[k + 2] = p(d[2], "Frequency", 20.0, 20000.0, HZ[i], Exp, Unit::Hz, "Where the band works. Under 100 Hz is weight, 200 to 500 is mud or body, 2 to 5 kHz is presence, above 10 kHz is air.");
        o[k + 3] = p(d[3], "Gain", -24.0, 24.0, 0.0, Lin, Unit::Db, "How much louder or quieter. 2 or 3 dB is often enough.");
        o[k + 4] = p(d[4], "Width", 0.1, 18.0, 0.9, Exp, Unit::None, "High numbers are narrow, low numbers are wide. Cut narrow, boost wide.");
        o[k + 5] = pick(d[5], "Slope", SLOPES, 1, "How steeply a cut falls.");
        i += 1;
    }
    o
}
pub const PARAMS: &[P] = &table();

#[derive(Clone, Copy, PartialEq)]
pub struct Band { pub on: bool, pub kind: usize, pub hz: f32, pub gain: f32, pub q: f32, pub slope: usize }
impl Band {
    pub fn of(v: &[f32], i: usize) -> Band { let k = i * EACH; Band { on: v[k] > 0.5, kind: v[k + 1] as usize, hz: v[k + 2], gain: v[k + 3], q: v[k + 4], slope: v[k + 5] as usize } }
    /// The two-pole pieces it is made of.
    pub fn parts(&self, sr: f32) -> ([Bq; 4], usize) {
        let mut o = [Bq::FLAT; 4];
        if !self.on { return (o, 0); }
        let cut = |s| { let qs: &[f32] = [&[0.7071][..], &[0.5412, 1.3066], &[0.5098, 0.6013, 0.9, 2.5629]][self.slope.min(2)]; let mut o = [Bq::FLAT; 4]; for (i, q) in qs.iter().enumerate() { let q = if i + 1 == qs.len() { q * (self.q / 0.9).max(0.5) } else { *q }; o[i] = Bq::new(s, self.hz, q, 0.0, sr); } (o, qs.len()) };
        o[0] = match self.kind { 0 => Bq::new(Shape::Bell, self.hz, self.q, self.gain, sr), 1 => Bq::new(Shape::LowShelf, self.hz, self.q.clamp(0.3, 1.2) * 0.78, self.gain, sr), 2 => Bq::new(Shape::HighShelf, self.hz, self.q.clamp(0.3, 1.2) * 0.78, self.gain, sr), 3 => return cut(Shape::LowCut), 4 => return cut(Shape::HighCut), _ => Bq::new(Shape::Notch, self.hz, self.q * 4.0, 0.0, sr) };
        (o, 1)
    }
}
/// The whole curve at `hz`, in dB.
pub fn curve(v: &[f32], hz: f32, sr: f32) -> f32 { (0..BANDS).map(|i| { let (c, n) = Band::of(v, i).parts(sr); c[..n].iter().map(|c| c.at(hz, sr)).sum::<f32>() }).sum() }

pub struct Eq { sr: f32, v: [f32; PARAMS.len()], goal: [f32; PARAMS.len()], c: [([Bq; 4], usize); BANDS], s: [[[BqS; 4]; 2]; BANDS], out: Smooth, moving: bool, view: Arc<View> }
impl Eq { pub fn new(sr: f32) -> Self { let mut v = [0.0; PARAMS.len()]; for (i, p) in PARAMS.iter().enumerate() { v[i] = p.def; } let mut e = Eq { sr, v, goal: v, c: [([Bq::FLAT; 4], 0); BANDS], s: Default::default(), out: Smooth::new(1.0), moving: false, view: Arc::new(View { tap: Some(Tap::new()), tap2: Some(Tap::new()), ..Default::default() }) }; e.work(); e }
    fn work(&mut self) { for i in 0..BANDS { self.c[i] = Band::of(&self.v, i).parts(self.sr); } } }
impl Device for Eq {
    fn set(&mut self, i: usize, v: f32) { if i == PARAMS.len() - 1 { self.out.to(gain(v), 480); return; } self.goal[i] = v; self.moving = true; }
    fn run(&mut self, _: &Ctx, l: &mut [f32], r: &mut [f32]) {
        self.view.tap.as_ref().unwrap().put(l, r);
        let mut at = 0;
        while at < l.len() {
            let n = (l.len() - at).min(32);
            if self.moving {
                self.moving = false;
                for i in 0..BANDS * EACH {
                    if self.v[i] == self.goal[i] { continue; }
                    let glide = matches!(i % EACH, 2..=4);
                    if glide { let log = i % EACH != 3; let (a, b) = if log { (self.v[i].ln(), self.goal[i].ln()) } else { (self.v[i], self.goal[i]) }; let m = a + (b - a) * 0.12; if (b - m).abs() < 1e-3 { self.v[i] = self.goal[i]; } else { self.v[i] = if log { m.exp() } else { m }; self.moving = true; } }
                    else { self.v[i] = self.goal[i]; if self.goal[i / EACH * EACH] < 0.5 { self.s[i / EACH] = Default::default(); } }
                }
                self.work();
            }
            for (b, (c, k)) in self.c.iter().enumerate() { for j in 0..*k { if c[j] == Bq::FLAT { continue; } let [sl, sr] = &mut self.s[b]; for x in &mut l[at..at + n] { *x = sl[j].run(&c[j], *x); } for x in &mut r[at..at + n] { *x = sr[j].run(&c[j], *x); } } }
            at += n;
        }
        for i in 0..l.len() { let g = self.out.next(); l[i] *= g; r[i] *= g; }
        self.view.tap2.as_ref().unwrap().put(l, r);
    }
    fn reset(&mut self) { self.v = self.goal; self.moving = false; self.s = Default::default(); self.out.jump(self.out.goal); self.work(); }
    fn view(&self) -> Option<Arc<View>> { Some(self.view.clone()) }
}
