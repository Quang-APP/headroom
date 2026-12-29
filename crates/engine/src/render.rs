//! Sound without a sound card: for writing files.
use crate::{build::*, files::Roots, seq::Mode};
use song::*;
use std::sync::Arc;
pub struct Out { pub l: Vec<f32>, pub r: Vec<f32>, pub sr: u32 }
#[derive(Clone)] pub struct Want { pub sr: u32, pub mode: Mode, /// Part of the song in ticks.
    pub part: Option<(i64, i64)>, /// Seconds to let echoes ring out.
    pub tail: f32, /// Only this mixer track.
    pub only: Option<Id> }
impl Default for Want { fn default() -> Self { Want { sr: 48000, mode: Mode::Song, part: None, tail: 6.0, only: None } } }
/// Plays the whole song as fast as it can. `tell` hears how far it is and may stop it.
pub fn render(s: &Song, w: &Want, roots: Roots, host: Arc<dyn Host>, tell: &mut dyn FnMut(f32) -> bool) -> Option<Out> {
    render_limited(s, w, roots, host, usize::MAX, None, tell)
}
/// Like render, but aborts before collecting more than max_frames (used by untrusted MCP requests).
pub fn render_limited(s: &Song, w: &Want, roots: Roots, host: Arc<dyn Host>, max_frames: usize, guard: Option<crate::files::MediaGuard>, tell: &mut dyn FnMut(f32) -> bool) -> Option<Out> {
    let mut s = s.clone(); s.round = None; if let Some(t) = w.only { for x in &mut s.tracks { let on = x.id == t; if x.solo != on { Arc::make_mut(x).solo = on; } } }
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).min(7); let threads = std::env::var("HEADROOM_THREADS").ok().and_then(|t| t.parse().ok()).unwrap_or(threads).min(7);
    let (mut e, mut c) = Engine::new_guarded(w.sr as f32, threads, roots, host, true, || {}, guard.clone()); c.offline = true; c.loop_song = false; e.sync(&s, w.mode); let (a, b) = w.part.unwrap_or((0, match w.mode { Mode::Song => s.len(), Mode::Pattern(p) => s.pattern(p).map_or(0, |p| p.len(s.bar())) }));
    e.seek(a as f64); e.play(true); let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]); let mut o = Out { l: vec![], r: vec![], sr: w.sr }; c.render(&mut l[..0], &mut r[..0], None); let mut skip = c.latency(); let mut ended = false; let mut left = (w.tail * w.sr as f32) as usize; let mut n = 0u32;
    loop {
        if o.l.len().saturating_add(128) > max_frames || guard.as_ref().is_some_and(|g| !g.errors.lock().unwrap().is_empty()) { return None; }
        c.render(&mut l, &mut r, None); let k = skip.min(128); skip -= k; o.l.extend_from_slice(&l[k..]); o.r.extend_from_slice(&r[k..]);
        if !ended && c.shared.now() >= b as f64 - 1.0 { ended = true; e.play(false); left += skip; } if ended { if left < 128 { break; } left -= 128; if l.iter().chain(&r).all(|x| x.abs() < 2e-5) && c.latency() == 0 { break; } }
        n += 1; if n % 256 == 0 { e.tick(); if !tell(((c.shared.now() - a as f64) / (b - a).max(1) as f64).clamp(0.0, 1.0) as f32) { return None; } }
    }
    // The very end fades to nothing.
    let m = o.l.len(); let f = (w.sr as usize / 50).min(m); for i in 0..f { let g = i as f32 / f as f32; o.l[m - 1 - i] *= g; o.r[m - 1 - i] *= g; } Some(o)
}
/// Loudness as people hear it (ITU BS.1770), and the highest peak in dB.
pub fn loudness(l: &[f32], r: &[f32], sr: f32) -> (f32, f32) {
    use dsp::filter::*; let hs = Bq::new(Shape::HighShelf, 1681.97, 0.7071, 4.0, sr); let hp = Bq::new(Shape::LowCut, 38.13, 0.5003, 0.0, sr); let hop = (sr * 0.1) as usize; let mut z = vec![]; let mut st = [[BqS::default(); 2]; 2];
    for i in 0..l.len() / hop.max(1) { let mut e = 0.0f64; for k in i * hop..(i + 1) * hop { for (c, x) in [l[k], r[k]].into_iter().enumerate() { let y = st[c][0].run(&hs, x); let y = st[c][1].run(&hp, y); e += (y * y) as f64; } } z.push(e / hop as f64); }
    let b: Vec<f64> = z.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect(); let lk = |e: f64| -0.691 + 10.0 * e.max(1e-12).log10(); let g: Vec<f64> = b.iter().copied().filter(|e| lk(*e) > -70.0).collect(); let pk = l.iter().chain(r).fold(0.0f32, |a, b| a.max(b.abs())); if g.is_empty() { return (-70.0, dsp::util::db(pk)); } let m = lk(g.iter().sum::<f64>() / g.len() as f64) - 10.0; let g: Vec<f64> = g.into_iter().filter(|e| lk(*e) > m).collect(); (lk(g.iter().sum::<f64>() / g.len() as f64) as f32, dsp::util::db(pk))
}
