//! What plays when: a song's notes and clips, laid out for quick reading.
use song::*;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy, Debug)] pub struct SeqNote { pub t: f64, pub len: f64, pub key: u8, pub vel: f32, pub pan: f32, pub fine: f32, pub slide: bool }
/// The notes of one channel in one pattern, sorted by time.
pub type Notes = Arc<Vec<SeqNote>>;
#[derive(Clone)] pub struct Stay { pub t: f64, pub end: f64, pub off: f64, /// Length of the pattern, for going round inside a long clip.
    pub round: f64, pub notes: Notes }
#[derive(Clone)] pub struct Wave { pub clip: Id, pub t: f64, pub end: f64, pub off: f64, pub fade: (f64, f64), pub gain: f32 }
#[derive(Clone, Default)] pub struct ChanSeq { /// Notes for looping one pattern.
    pub solo: Option<Notes>, pub stays: Vec<Stay>, pub waves: Vec<Wave> }
#[derive(Clone)] pub struct Bend { pub t: f64, pub end: f64, pub off: i64, pub curve: Arc<Curve> }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)] pub enum Mode { Pattern(Id), #[default] Song }

#[derive(Default)] pub struct Cache { m: HashMap<(usize, u32, u8), (Arc<Vec<Note>>, Notes)> }
impl Cache {
    fn get(&mut self, n: &Arc<Vec<Note>>, swing: f32, human: f32) -> Notes {
        let k = (Arc::as_ptr(n) as usize, (swing * 1000.0) as u32, (human * 100.0) as u8);
        self.m.entry(k).or_insert_with(|| (n.clone(), Arc::new(lay(n, swing, human)))).1.clone()
    }
    /// Forgets what no song uses any more.
    pub fn tidy(&mut self) { self.m.retain(|_, v| Arc::strong_count(&v.0) > 1 || Arc::strong_count(&v.1) > 1); }
}
fn lay(n: &[Note], swing: f32, human: f32) -> Vec<SeqNote> {
    let mut r = dsp::util::Rng::new(n.len() as u32 + 17);
    let mut o: Vec<SeqNote> = n.iter().map(|n| { let step = n.t.div_euclid(STEP); let on = n.t.rem_euclid(STEP) as f64; let late = if step & 1 == 1 { swing as f64 * STEP as f64 * 0.5 * (1.0 - on / STEP as f64) } else { 0.0 }; let j = if human > 0.0 { r.unit() as f64 * human as f64 * 26.0 } else { 0.0 }; let v = if human > 0.0 { (n.vel * (1.0 + r.both() * human * 0.35)).clamp(0.02, 1.0) } else { n.vel }; SeqNote { t: n.t as f64 + late + j, len: n.len as f64, key: n.key, vel: v, pan: n.pan, fine: n.fine * 0.01, slide: n.slide } }).collect();
    o.sort_by(|a, b| a.t.total_cmp(&b.t)); o
}

pub struct Seq { pub chans: HashMap<Id, ChanSeq>, pub bends: Vec<(Aim, Vec<Bend>)>, /// Where it goes back to the start, in ticks.
    pub pat_len: f64, pub song_len: f64 }
pub fn build(s: &Song, mode: Mode, cache: &mut Cache) -> Seq {
    let bar = s.bar(); let solo_lane = s.lanes.iter().any(|l| l.solo); let heard = |l: u16| s.lanes.get(l as usize).is_none_or(|l| !l.mute && (!solo_lane || l.solo));
    let mut chans = HashMap::new(); let mut pat_len = bar as f64;
    let pat = if let Mode::Pattern(p) = mode { s.pattern(p) } else { None }; if let Some(p) = pat { pat_len = p.len(bar) as f64; }
    let lens: HashMap<Id, f64> = s.patterns.iter().map(|p| (p.id, p.len(bar) as f64)).collect();
    let mut clips: Vec<&Clip> = s.clips.iter().filter(|c| !c.mute && heard(c.lane)).collect(); clips.sort_by_key(|c| c.t);
    for c in &s.channels {
        let sw = (s.swing * c.swing).clamp(0.0, 1.0); let mut q = ChanSeq::default();
        if let Some(n) = pat.and_then(|p| p.notes.get(&c.id)) { q.solo = Some(cache.get(n, sw, c.human)); }
        if c.audio.is_none() { for k in &clips { if let What::Pattern(p) = k.what && let Some(n) = s.pattern(p).and_then(|p| p.notes.get(&c.id)) { q.stays.push(Stay { t: k.t as f64, end: k.end() as f64, off: k.off as f64, round: lens[&p], notes: cache.get(n, sw, c.human) }); } } }
        else { for k in &clips { if k.what == What::Audio(c.id) { q.waves.push(Wave { clip: k.id, t: k.t as f64, end: k.end() as f64, off: k.off as f64, fade: (k.fade.0 as f64, k.fade.1 as f64), gain: k.gain }); } } }
        chans.insert(c.id, q);
    }
    let mut bends: Vec<(Aim, Vec<Bend>)> = vec![];
    for k in &clips { if let What::Curve(c) = k.what && let Some(c) = s.curve(c) { let b = Bend { t: k.t as f64, end: k.end() as f64, off: k.off, curve: c.clone() }; match bends.iter_mut().find(|b| b.0 == c.aim) { Some(x) => x.1.push(b), None => bends.push((c.aim, vec![b])) } } }
    Seq { chans, bends, pat_len, song_len: (s.len() as f64 / bar as f64).ceil().max(1.0) * bar as f64 }
}
/// The value a set of curves gives at `t`: from the one that began last. Nothing before the first.
pub fn bend_at(b: &[Bend], t: f64) -> Option<f32> { let i = b.partition_point(|b| b.t <= t); if i == 0 { return None; } let b = &b[i - 1]; let at = (t.min(b.end) - b.t) as i64 + b.off; Some(curve(&b.curve.points, at)) }
/// The knob place of a tempo and back.
pub const TEMPO: (f32, f32) = (40.0, 240.0);
/// 0 to 1 on a level fader: finer near the top, silence at the bottom, 1.0 at 0.8.
pub fn fader(k: f32) -> f32 { let k = k.clamp(0.0, 1.0); (k / 0.8).powf(2.6) }
pub fn unfader(v: f32) -> f32 { (v.max(0.0).powf(1.0 / 2.6) * 0.8).min(1.0) }
