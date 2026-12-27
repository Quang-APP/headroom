//! Lets the ear compare: the same few beats with a knob low and high, or without and with an effect.
use crate::{i18n::{find, tr}, studio::{Studio, library_dir}};
use dsp::{Unit, sample::Sample};
use engine::{core::Cmd, files::Roots, render::{Want, render}, seq::Mode};
use song::*;
use std::{sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}, mpsc}, time::{Duration, Instant}};

/// What is being heard: a device, one of its knobs, and which of the choices.
pub struct Hearing { pub id: Id, pub knob: Option<usize>, pub which: usize, rx: mpsc::Receiver<Option<Sample>>, stop: Arc<AtomicBool>, pub until: Option<Instant> }
/// One choice: its name, the value of the knob, whether the effect is on.
#[derive(Clone, PartialEq, Debug)] pub struct Way { pub name: String, pub v: Option<f32>, pub on: bool }

/// Does the sound of `a` reach `b`?
pub fn feeds(s: &Song, a: Id, b: Id) -> bool { let mut todo = vec![a]; let mut seen = vec![]; while let Some(x) = todo.pop() { if x == b { return true; } if seen.contains(&x) { continue; } seen.push(x); if let Some(t) = s.track(x) { todo.extend(t.out); todo.extend(t.sends.iter().map(|s| s.0)); } for t in &s.tracks { if t.slots.iter().any(|s| s.side == Some(x)) { todo.push(t.id); } } } false }

pub fn ways(d: &Device, effect: bool, knob: Option<usize>) -> Vec<Way> {
    let w = |name: &str, v, on| Way { name: name.into(), v, on };
    let Some((p, now)) = knob.and_then(|i| Some((d.info()?.params.get(i)?, *d.v.get(i)?))) else { return if effect { vec![w(tr("Without"), None, false), w(tr("With"), None, true)] } else { vec![w(tr("Hear it"), None, true)] } };
    match p.unit {
        Unit::Switch => vec![w(tr("Off"), Some(0.0), true), w(tr("On"), Some(1.0), true)],
        Unit::Pick(all) => { let n = all.len(); let c = (now.round() as usize).min(n - 1); (0..n.min(4)).map(|k| (c + k) % n).map(|k| w(find(all[k]), Some(k as f32), true)).collect() }
        _ => { let k = p.to_knob(now); let at = |k: f32| { let v = p.from_knob(k); w(&p.show(v), Some(v), true) }; let lo = if matches!(p.unit, Unit::Hz) { 0.3 } else { 0.08 }; let (a, b) = (at(lo), at(0.92)); let mut v = vec![a]; if (k - lo).abs() > 0.1 && (k - 0.92).abs() > 0.1 { v.push(Way { name: p.show(now), v: Some(now), on: true }); } v.push(b); v.dedup_by(|a, b| a.v == b.v); v }
    }
}
/// A few notes for a sound that has none yet: four hits, or a small tune and a chord in the song's key.
fn demo(s: &Song, c: &Channel) -> Vec<Note> {
    let n = |t: i64, len: i64, key: u8, vel: f32| Note { t, len, key, vel, pan: 0.0, fine: 0.0, slide: false };
    if matches!(c.inst.kind.as_str(), "drums" | "sampler") { return (0..4).map(|i| n(i * PPQ, STEP, c.key, if i % 2 == 0 { 0.9 } else { 0.7 })).collect(); } if c.inst.kind == "slicer" { return (0..8).map(|i| n(i * PPQ / 2, PPQ / 2 - 20, 60 + i as u8, 0.9)).collect(); }
    let low = c.inst.kind == "808"; let base = if low { 36 } else { 60 } + s.key.root; let sc = [0u8, 2, 4]; let up = |i: usize| s.key.step(base, i as i32);
    let mut v: Vec<Note> = [0usize, 2, 4, 7].iter().enumerate().map(|(i, k)| n(i as i64 * PPQ / 2, PPQ / 2 - 40, up(*k), 0.8)).collect(); if low { v.push(n(PPQ * 2, PPQ * 2 - 40, base, 0.9)); } else { v.extend(sc.iter().map(|k| n(PPQ * 2, PPQ * 2 - 40, up(*k as usize), 0.75))); } v
}
/// The song cut down to what is needed to hear one device, and the beats to play.
pub fn cut(s: &Song, id: Id, now: Id) -> Option<(Song, Id, (i64, i64))> {
    let mut s = s.clone(); let slot = s.slot(id).map(|(t, x)| (t.id, x.side)); let whole = slot.is_some_and(|x| x.1.is_some());
    let mut ch: Vec<Id> = match slot { None => vec![s.channel(id)?.id], Some((t, _)) => s.channels.iter().filter(|c| c.audio.is_none() && feeds(&s, c.track, t)).map(|c| c.id).collect() };
    let track = match slot { Some((t, _)) => t, None => s.channel(id)?.track };
    if ch.is_empty() { let c = s.add_channel("Demo", Device::new("wave")); s.channel_mut(c)?.track = track; ch.push(c); }
    let count = |p: &Pattern| ch.iter().map(|c| p.of(*c).len()).sum::<usize>();
    let pat = if s.pattern(now).is_some_and(|p| count(p) > 0) { now } else { match s.patterns.iter().max_by_key(|p| count(p)).filter(|p| count(p) > 0) { Some(p) => p.id, None => { let p = s.add_pattern("Demo"); for c in &ch { let c = s.channel(*c)?.clone(); let v = demo(&s, &c); *s.notes_mut(p, c.id)? = v; } p } } };
    let bar = s.bar(); let p = s.pattern(pat)?.clone(); let first = ch.iter().filter_map(|c| p.of(*c).first()).map(|n| n.t).min().unwrap_or(0) / bar * bar; let secs = bar as f64 / PPQ as f64 * 60.0 / s.tempo as f64; let bars = if secs > 2.3 { 1 } else { 2 }; let end = (first + bars * bar).min(p.len(bar).max(first + bar));
    if !whole { s.channels.retain(|c| ch.contains(&c.id)); let keep: Vec<Id> = s.tracks.iter().map(|t| t.id).filter(|t| feeds(&s, *t, track) || feeds(&s, track, *t)).collect(); for t in &mut s.tracks { if !keep.contains(&t.id) { Arc::make_mut(t).slots.clear(); } } }
    for c in &mut s.channels { if c.solo || c.mute && ch.contains(&c.id) { let c = Arc::make_mut(c); c.solo = false; c.mute = false; } }
    Some((s, pat, (first, end)))
}

pub fn job(s: &Song, id: Id, now: Id, knob: Option<usize>, way: &Way) -> Option<(Song, Want)> {
    let (mut s, pat, part) = cut(s, id, now)?; if let (Some(i), Some(v)) = (knob, way.v) && let Some(d) = s.device_mut(id) && let Some(x) = d.v.get_mut(i) { *x = v; } if let Some(x) = s.slot_mut(id) { x.on = way.on; }
    let only = s.slot(id).filter(|x| x.1.side.is_none() && x.0.id != MASTER).map(|x| x.0.id); Some((s, Want { sr: 48000, mode: Mode::Pattern(pat), part: Some(part), tail: 1.2, only }))
}
impl Studio {
    pub fn hear(&mut self, id: Id, knob: Option<usize>, which: usize) {
        let same = self.hearing.as_ref().is_some_and(|h| h.id == id && h.knob == knob && h.which == which); self.hear_stop(); if same { return; } if self.playing { self.play(false); } self.keep_states();
        let Some(d) = self.song.device(id).cloned() else { return }; let effect = self.song.slot(id).is_some(); let Some(way) = ways(&d, effect, knob).into_iter().nth(which) else { return }; let Some((s, want)) = job(&self.song, id, self.pat, knob, &way) else { return };
        let roots = Roots { library: library_dir(), song: self.path.as_ref().and_then(|p| p.parent().map(Into::into)) }; let exe = std::env::current_exe().unwrap_or_default(); let (tx, rx) = mpsc::channel(); let stop = Arc::new(AtomicBool::new(false)); let (end, ctx) = (stop.clone(), self.ctx.clone());
        std::thread::spawn(move || { let host = rack::Rack::new(exe); host.patient.store(true, Relaxed); *host.roots.lock().unwrap() = vec![("".into(), roots.library.clone())]; let o = render(&s, &want, roots, host, &mut |_| !end.load(Relaxed));
            let _ = tx.send(o.map(|mut o| { let pk = o.l.iter().chain(&o.r).fold(0.0f32, |a, b| a.max(b.abs())); if pk > 0.95 { for x in o.l.iter_mut().chain(&mut o.r) { *x *= 0.95 / pk; } } Sample { sr: 48000.0, l: o.l, r: o.r, ..Default::default() } })); if let Some(c) = ctx { c.request_repaint(); } });
        self.hearing = Some(Hearing { id, knob, which, rx, stop, until: None });
    }
    pub fn hear_stop(&mut self) { if let Some(h) = self.hearing.take() { h.stop.store(true, Relaxed); if h.until.is_some() { self.engine.send(Cmd::Try(None, 0.0)); } } }
    /// Once a frame.
    pub fn hearing(&mut self) {
        let Some(h) = &mut self.hearing else { return }; if let Some(u) = h.until { if Instant::now() >= u { self.hearing = None; } return; }
        match h.rx.try_recv() { Ok(Some(s)) => { h.until = Some(Instant::now() + Duration::from_secs_f32(s.secs())); self.engine.send(Cmd::Try(Some(Arc::new(s)), 1.0)); } Ok(None) | Err(mpsc::TryRecvError::Disconnected) => self.hearing = None, _ => {} }
    }
}
