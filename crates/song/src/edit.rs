//! Changes to a song that take more than setting a value.
use crate::*;

/// Colours for new things go round this many places of the app's palette.
pub const COLORS: u8 = 12;

impl Song {
    pub fn add_pattern(&mut self, name: &str) -> Id { let id = self.id(); let color = ((self.patterns.len() * 5 + 1) % COLORS as usize) as u8; self.patterns.push(Arc::new(Pattern { id, name: name.into(), color, fixed: 0, notes: BTreeMap::new() })); id }
    /// The first free "Pattern n".
    pub fn new_pattern(&mut self) -> Id { let mut n = self.patterns.len() + 1; while self.patterns.iter().any(|p| p.name == format!("Pattern {n}")) { n += 1; } self.add_pattern(&format!("Pattern {n}")) }
    pub fn copy_pattern(&mut self, id: Id) -> Option<Id> { let p = self.pattern(id)?.clone(); let new = self.id(); let at = self.patterns.iter().position(|p| p.id == id)? + 1; let mut q = (*p).clone(); q.id = new; q.name = self.fresh(&p.name, |s| s.patterns.iter().map(|p| p.name.as_str()).collect()); q.color = (q.color + 3) % COLORS; self.patterns.insert(at, Arc::new(q)); Some(new) }
    /// "Lead" becomes "Lead 2", "Lead 2" becomes "Lead 3".
    pub fn fresh(&self, name: &str, all: impl Fn(&Song) -> Vec<&str>) -> String { let base = name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end(); let base = if base.is_empty() { name } else { base }; let have = all(self); if !have.contains(&name) { return name.into(); } let mut n = 2; while have.iter().any(|h| *h == format!("{base} {n}")) { n += 1; } format!("{base} {n}") }
    pub fn remove_pattern(&mut self, id: Id) { self.patterns.retain(|p| p.id != id); if self.clips.iter().any(|c| c.what == What::Pattern(id)) { Arc::make_mut(&mut self.clips).retain(|c| c.what != What::Pattern(id)); } if self.patterns.is_empty() { self.new_pattern(); } }
    /// A new sound in the rack, with a mixer track of its own.
    pub fn add_channel(&mut self, name: &str, inst: Device) -> Id {
        let id = self.id(); let color = ((self.channels.len() * 5) % COLORS as usize) as u8; let name = self.fresh(name, |s| s.channels.iter().map(|c| c.name.as_str()).collect());
        let track = self.id(); self.tracks.push(Arc::new(Track::new(track, &name, color)));
        self.channels.push(Arc::new(Channel { id, name, color, inst, vol: 0.8, pan: 0.0, tune: 0, mute: false, solo: false, track, key: 60, swing: 1.0, arp: Arp::default(), chord: vec![], human: 0.0, audio: None })); id
    }
    pub fn add_audio(&mut self, name: &str, file: &str, secs: f32, tempo: Option<f32>) -> Id { let id = self.add_channel(name, Device::new("sampler")); let c = self.channel_mut(id).unwrap(); c.audio = Some(Audio { file: file.into(), tempo, pitch: 0.0, gain: 1.0, rev: false, secs }); c.vol = 1.0; id }
    pub fn copy_channel(&mut self, id: Id) -> Option<Id> { let c = self.channel(id)?.clone(); let new = self.id(); let at = self.channels.iter().position(|c| c.id == id)? + 1; let mut d = (*c).clone(); d.id = new; d.name = self.fresh(&c.name, |s| s.channels.iter().map(|c| c.name.as_str()).collect()); self.channels.insert(at, Arc::new(d)); Some(new) }
    pub fn remove_channel(&mut self, id: Id) {
        let Some(c) = self.channel(id).cloned() else { return }; self.channels.retain(|c| c.id != id);
        for p in &mut self.patterns { if p.notes.contains_key(&id) { Arc::make_mut(p).notes.remove(&id); } }
        if self.clips.iter().any(|c| c.what == What::Audio(id)) { Arc::make_mut(&mut self.clips).retain(|c| c.what != What::Audio(id)); }
        // Its mixer track goes too if nothing else uses it and nothing was done to it.
        if c.track != MASTER && !self.channels.iter().any(|x| x.track == c.track) && self.track(c.track).is_some_and(|t| t.slots.is_empty()) { self.remove_track(c.track); }
        self.drop_curves(|a| matches!(a, Aim::Knob(x, _) | Aim::ChannelVol(x) | Aim::ChannelPan(x) if x == id));
    }
    pub fn drop_curves(&mut self, gone: impl Fn(Aim) -> bool) { let ids: Vec<Id> = self.curves.iter().filter(|c| gone(c.aim)).map(|c| c.id).collect(); if ids.is_empty() { return; } self.curves.retain(|c| !ids.contains(&c.id)); if self.clips.iter().any(|c| matches!(c.what, What::Curve(x) if ids.contains(&x))) { Arc::make_mut(&mut self.clips).retain(|c| !matches!(c.what, What::Curve(x) if ids.contains(&x))); } }
    pub fn add_track(&mut self, name: &str) -> Id { let id = self.id(); let name = self.fresh(name, |s| s.tracks.iter().map(|c| c.name.as_str()).collect()); let color = ((self.tracks.len() * 5 + 2) % COLORS as usize) as u8; self.tracks.push(Arc::new(Track::new(id, &name, color))); id }
    pub fn remove_track(&mut self, id: Id) {
        if id == MASTER { return; } let Some(t) = self.track(id).cloned() else { return }; self.tracks.retain(|t| t.id != id);
        for c in &mut self.channels { if c.track == id { Arc::make_mut(c).track = t.out.unwrap_or(MASTER); } }
        for k in &mut self.tracks { if k.out == Some(id) || k.sends.iter().any(|s| s.0 == id) || k.slots.iter().any(|s| s.side == Some(id)) { let k = Arc::make_mut(k); if k.out == Some(id) { k.out = Some(MASTER); } k.sends.retain(|s| s.0 != id); for s in &mut k.slots { if s.side == Some(id) { s.side = None; } } } }
        let slots: Vec<Id> = t.slots.iter().map(|s| s.id).collect(); self.drop_curves(|a| match a { Aim::TrackVol(x) | Aim::TrackPan(x) => x == id, Aim::Knob(x, _) | Aim::Wet(x) => slots.contains(&x), _ => false });
    }
    pub fn add_effect(&mut self, track: Id, dev: Device) -> Option<Id> { let id = self.id(); self.track_mut(track)?.slots.push(Slot { id, dev, on: true, wet: 1.0, side: None }); Some(id) }
    pub fn remove_effect(&mut self, id: Id) { if let Some(t) = self.slot(id).map(|s| s.0.id) { self.track_mut(t).unwrap().slots.retain(|s| s.id != id); self.drop_curves(|a| matches!(a, Aim::Knob(x, _) | Aim::Wet(x) if x == id)); } }
    /// Would sound from `a` come back to itself if it also went to `b`?
    pub fn would_loop(&self, a: Id, b: Id) -> bool { let mut seen = vec![]; let mut todo = vec![b]; while let Some(t) = todo.pop() { if t == a { return true; } if seen.contains(&t) { continue; } seen.push(t); if let Some(t) = self.track(t) { todo.extend(t.out); todo.extend(t.sends.iter().map(|s| s.0)); } for u in &self.tracks { if u.slots.iter().any(|s| s.side == Some(t)) { todo.push(u.id); } } } false }
    /// A sidechain is an edge from the source to the effect owner's track.
    pub fn can_sidechain(&self, owner: Id, source: Id) -> bool {
        source != MASTER && source != owner && self.track(owner).is_some()
            && self.track(source).is_some() && !self.would_loop(source, owner)
    }
    pub fn set_sidechain(&mut self, id: Id, source: Option<Id>) -> bool {
        let Some(owner) = self.slot(id).map(|(t, _)| t.id) else { return false };
        if source.is_some_and(|s| !self.can_sidechain(owner, s)) { return false; }
        self.slot_mut(id).unwrap().side = source;
        true
    }
    pub fn route(&mut self, a: Id, b: Id) -> bool { if a == MASTER || self.would_loop(a, b) { return false; } if let Some(t) = self.track_mut(a) { t.out = Some(b); t.sends.retain(|s| s.0 != b); } true }
    pub fn send(&mut self, a: Id, b: Id, level: f32) -> bool { if a == MASTER || self.would_loop(a, b) { return false; } let Some(t) = self.track_mut(a) else { return false }; if t.out == Some(b) { return false; } if let Some(s) = t.sends.iter_mut().find(|s| s.0 == b) { s.1 = level; } else { t.sends.push((b, level)); } true }
    pub fn notes_mut(&mut self, pat: Id, ch: Id) -> Option<&mut Vec<Note>> { Some(Arc::make_mut(self.pattern_mut(pat)?.notes.entry(ch).or_default())) }
    pub fn sort_notes(&mut self, pat: Id, ch: Id) { if let Some(n) = self.notes_mut(pat, ch) { n.sort_by(|a, b| a.t.cmp(&b.t).then(a.key.cmp(&b.key))); } }
    /// Puts a step in or takes it out. Gives back whether it is there now.
    pub fn toggle_step(&mut self, pat: Id, ch: Id, step: usize) -> bool { let key = self.channel(ch).map_or(60, |c| c.key); let t = step as i64 * STEP; let Some(n) = self.notes_mut(pat, ch) else { return false }; let was = n.len(); n.retain(|n| !(n.t >= t && n.t < t + STEP)); if n.len() != was { if n.is_empty() { self.pattern_mut(pat).unwrap().notes.remove(&ch); } return false; } n.push(Note::new(t, STEP, key, 0.8)); self.sort_notes(pat, ch); true }
    pub fn add_clip(&mut self, what: What, lane: u16, t: i64) -> Id { let id = self.id(); let len = self.what_len(what); while self.lanes.len() <= lane as usize { self.lanes.push(Arc::new(Lane { high: 1.0, ..Default::default() })); } Arc::make_mut(&mut self.clips).push(Clip { id, what, lane, t: t.max(0), len, off: 0, mute: false, fade: (0, 0), gain: 1.0 }); id }
    pub fn clip_mut(&mut self, id: Id) -> Option<&mut Clip> { if !self.clips.iter().any(|c| c.id == id) { return None; } Arc::make_mut(&mut self.clips).iter_mut().find(|c| c.id == id) }
    /// A clip of its own: other places that play the same pattern stay as they are.
    pub fn make_unique(&mut self, clip: Id) -> Option<Id> { let c = *self.clips.iter().find(|c| c.id == clip)?; let what = match c.what { What::Pattern(p) => What::Pattern(self.copy_pattern(p)?), What::Curve(x) => { let mut k = (**self.curve(x)?).clone(); k.id = self.id(); let id = k.id; self.curves.push(Arc::new(k)); What::Curve(id) } What::Audio(a) => What::Audio(self.copy_channel(a)?) }; self.clip_mut(clip)?.what = what; match what { What::Pattern(p) | What::Curve(p) | What::Audio(p) => Some(p) } }
    /// Cuts a clip in two.
    pub fn slice(&mut self, clip: Id, t: i64) -> Option<Id> { let c = *self.clips.iter().find(|c| c.id == clip)?; if t <= c.t || t >= c.end() { return None; } let id = self.id(); let k = t - c.t; let new = Clip { id, t, len: c.len - k, off: c.off + k, fade: (0, c.fade.1), ..c }; let a = self.clip_mut(clip)?; a.len = k; a.fade.1 = 0; Arc::make_mut(&mut self.clips).push(new); Some(id) }
    pub fn add_curve(&mut self, name: &str, aim: Aim, now: f32, len: i64) -> Id { let id = self.id(); let color = ((self.curves.len() * 5 + 3) % COLORS as usize) as u8; self.curves.push(Arc::new(Curve { id, name: name.into(), color, aim, points: vec![Point { t: 0, v: now, bend: 0.0 }, Point { t: len, v: now, bend: 0.0 }] })); id }
    /// What an aim is called, for people.
    pub fn aim_name(&self, a: Aim) -> String { match a { Aim::Tempo => "Tempo".into(), Aim::ChannelVol(c) => format!("{} volume", self.channel(c).map_or("?", |c| &c.name)), Aim::ChannelPan(c) => format!("{} pan", self.channel(c).map_or("?", |c| &c.name)), Aim::TrackVol(c) => format!("{} level", self.track(c).map_or("?", |c| &c.name)), Aim::TrackPan(c) => format!("{} balance", self.track(c).map_or("?", |c| &c.name)), Aim::Wet(s) => self.slot(s).map_or("?".into(), |(t, s)| format!("{} {} mix", t.name, s.dev.name())), Aim::Knob(d, k) => { let owner = self.channel(d).map(|c| c.name.clone()).or_else(|| self.slot(d).map(|(t, s)| format!("{} {}", t.name, s.dev.name()))).unwrap_or("?".into()); let knob = self.device(d).and_then(|d| d.info()).and_then(|i| i.params.get(k as usize)).map_or(format!("#{k}"), |p| p.name.into()); format!("{owner} {knob}") } } }
    /// Puts right what a damaged or hand-written file may hold, so that nothing later has to doubt it.
    pub fn mend(&mut self) {
        self.tempo = if self.tempo.is_finite() { self.tempo.clamp(10.0, 522.0) } else { 120.0 }; self.beats = self.beats.clamp(1, 32); if !matches!(self.unit, 1 | 2 | 4 | 8 | 16) { self.unit = 4; } self.swing = fin(self.swing, 0.0).clamp(0.0, 1.0); self.key.root %= 12; if self.key.scale as usize >= theory::SCALES.len() { self.key.scale = 1; }
        if !self.tracks.iter().any(|t| t.id == MASTER) { let mut m = Track::new(MASTER, "Master", 0); m.out = None; self.tracks.insert(0, Arc::new(m)); } let i = self.tracks.iter().position(|t| t.id == MASTER).unwrap(); if i != 0 { let m = self.tracks.remove(i); self.tracks.insert(0, m); }
        let mut top = self.next.max(2); let mut see = |i: Id| top = top.max(i.saturating_add(1)); for c in &self.channels { see(c.id); } for p in &self.patterns { see(p.id); } for p in &self.curves { see(p.id); } for t in &self.tracks { see(t.id); for s in &t.slots { see(s.id); } } for c in self.clips.iter() { see(c.id); } self.next = top;
        let ids: Vec<Id> = self.tracks.iter().map(|t| t.id).collect();
        for t in &mut self.tracks { let t = Arc::make_mut(t); t.vol = fin(t.vol, 1.0).clamp(0.0, 4.0); t.pan = fin(t.pan, 0.0).clamp(-1.0, 1.0); t.width = fin(t.width, 1.0).clamp(0.0, 2.0); if t.id == MASTER { t.out = None; t.sends.clear(); } else if t.out.is_none_or(|o| !ids.contains(&o)) { t.out = Some(MASTER); } t.sends.retain(|s| ids.contains(&s.0)); for s in &mut t.slots { s.wet = fin(s.wet, 1.0).clamp(0.0, 1.0); if s.side.is_some_and(|x| !ids.contains(&x)) { s.side = None; } } }
        // Remove unsafe sidechains first, including mutual/self loops in older
        // hand-written or GUI-created files; keep the ordinary audio routing.
        let sides: Vec<(Id, Id, Id)> = self.tracks.iter().flat_map(|t|
            t.slots.iter().filter_map(|s| s.side.map(|from| (t.id, s.id, from)))).collect();
        for (owner, slot, from) in sides {
            if !self.can_sidechain(owner, from) { if let Some(s) = self.slot_mut(slot) { s.side = None; } }
        }
        // Rings in the routing are opened.
        for id in ids.iter().skip(1) { let t = self.track(*id).unwrap().clone(); if t.out.is_some_and(|o| o != MASTER && self.would_loop(*id, o)) { self.track_mut(*id).unwrap().out = Some(MASTER); } for s in &t.sends { if self.would_loop(*id, s.0) { self.track_mut(*id).unwrap().sends.retain(|x| x.0 != s.0); } } }
        for c in &mut self.channels { let c = Arc::make_mut(c); if !ids.contains(&c.track) { c.track = MASTER; } c.vol = fin(c.vol, 0.8).clamp(0.0, 4.0); c.pan = fin(c.pan, 0.0).clamp(-1.0, 1.0); c.key = c.key.min(127); c.arp.step = c.arp.step.clamp(STEP / 8, PPQ * 4); c.arp.octaves = c.arp.octaves.clamp(1, 6); if let Some(a) = &mut c.audio { a.secs = fin(a.secs, 1.0).max(0.001); a.gain = fin(a.gain, 1.0).clamp(0.0, 8.0); a.pitch = fin(a.pitch, 0.0).clamp(-48.0, 48.0); if a.tempo.is_some_and(|t| !(t.is_finite() && (10.0..=600.0).contains(&t))) { a.tempo = None; } } }
        let chans: Vec<Id> = self.channels.iter().map(|c| c.id).collect();
        for p in &mut self.patterns { let p = Arc::make_mut(p); p.notes.retain(|c, n| chans.contains(c) && !n.is_empty()); p.fixed = p.fixed.clamp(0, LONGEST); for n in p.notes.values_mut() { let n = Arc::make_mut(n); n.retain(|n| n.t >= 0 && n.t < LONGEST && n.key < 128); for x in n.iter_mut() { x.len = x.len.clamp(1, LONGEST); x.vel = fin(x.vel, 0.8).clamp(0.01, 1.0); x.pan = fin(x.pan, 0.0).clamp(-1.0, 1.0); x.fine = fin(x.fine, 0.0).clamp(-1200.0, 1200.0); } n.sort_by(|a, b| a.t.cmp(&b.t).then(a.key.cmp(&b.key))); } }
        for c in &mut self.curves { let c = Arc::make_mut(c); c.points.retain(|p| p.v.is_finite() && p.bend.is_finite() && p.t >= 0); c.points.sort_by_key(|p| p.t); for p in &mut c.points { p.v = p.v.clamp(0.0, 1.0); } }
        let (pats, curves): (Vec<Id>, Vec<Id>) = (self.patterns.iter().map(|p| p.id).collect(), self.curves.iter().map(|p| p.id).collect()); let audio: Vec<Id> = self.channels.iter().filter(|c| c.audio.is_some()).map(|c| c.id).collect();
        let clips = Arc::make_mut(&mut self.clips); clips.retain(|c| match c.what { What::Pattern(p) => pats.contains(&p), What::Curve(p) => curves.contains(&p), What::Audio(p) => audio.contains(&p) } && c.t >= 0 && c.t < LONGEST); for c in clips.iter_mut() { c.len = c.len.clamp(1, LONGEST); c.off = c.off.max(0); c.gain = fin(c.gain, 1.0).clamp(0.0, 8.0); c.lane = c.lane.min(499); }
        let most = self.clips.iter().map(|c| c.lane as usize + 1).max().unwrap_or(0).max(40); while self.lanes.len() < most { self.lanes.push(Arc::new(Lane { high: 1.0, ..Default::default() })); } for l in &mut self.lanes { if !(0.2..=8.0).contains(&l.high) { Arc::make_mut(l).high = 1.0; } }
        if self.patterns.is_empty() { self.new_pattern(); } if self.round.is_some_and(|(a, b)| a < 0 || b <= a) { self.round = None; }
    }
}
fn fin(v: f32, or: f32) -> f32 { if v.is_finite() { v } else { or } }

/// Moves notes to the grid, all the way or a part of it.
pub fn quantize(n: &mut [Note], grid: i64, much: f32) { for x in n { let to = (x.t + grid / 2).div_euclid(grid) * grid; x.t += ((to - x.t) as f32 * much).round() as i64; } }
/// Lets notes begin one after another, as a hand moves over strings.
pub fn strum(n: &mut [Note], gap: i64) { let mut i = 0; n.sort_by(|a, b| a.t.cmp(&b.t).then(a.key.cmp(&b.key))); while i < n.len() { let t = n[i].t; let mut j = i; while j < n.len() && n[j].t == t { let d = (j - i) as i64 * gap; n[j].t += d; n[j].len = (n[j].len - d).max(1); j += 1; } i = j; } }

#[cfg(test)]
mod test {
    use super::*;
    #[test] fn there_and_back() {
        let mut s = Song::new(); let c = s.add_channel("Lead", Device::new("wave").with(&[("f_cut", 900.0)])); let p = s.patterns[0].id; for i in [0, 4, 8, 12] { assert!(s.toggle_step(p, c, i)); } assert!(!s.toggle_step(p, c, 4)); s.add_clip(What::Pattern(p), 0, 0); s.add_effect(MASTER, Device::new("limiter")); s.add_curve("Cut", Aim::Knob(c, 3), 0.4, 3840);
        s.device_mut(c).unwrap().outside = Some(Box::new(Outside { state: Arc::new((0..=255).collect()), ..Default::default() }));
        let t = s.write(); let u = Song::read(&t).unwrap(); assert_eq!(s, u); assert_eq!(u.pattern(p).unwrap().of(c).len(), 3); assert!(undo::same(&s, &u));
    }
    #[test] fn sidechain_does_not_allow_back_edge_or_mutual_cycle() {
        let mut s = Song::new();
        let a=s.add_track("A"); let b=s.add_track("B");
        let x=s.add_effect(a,Device::new("comp")).unwrap();
        let y=s.add_effect(b,Device::new("comp")).unwrap();
        assert!(s.route(a,b));
        assert!(!s.set_sidechain(x,Some(b)));
        assert!(s.set_sidechain(y,Some(a)));
        assert!(s.route(a,MASTER));
        assert!(!s.set_sidechain(x,Some(b)));
        s.slot_mut(x).unwrap().side=Some(b); // corrupt legacy file
        s.mend();
        assert!(s.slot(x).unwrap().1.side.is_none() || s.slot(y).unwrap().1.side.is_none());
        assert!(s.set_sidechain(x,None));
    }
    #[test] fn rings() { let mut s = Song::new(); let (a, b, c) = (s.add_track("A"), s.add_track("B"), s.add_track("C")); assert!(s.route(a, b)); assert!(s.send(b, c, 0.5)); assert!(!s.route(c, a)); assert!(!s.send(c, b, 1.0)); s.remove_track(b); assert_eq!(s.track(a).unwrap().out, Some(MASTER)); }
    #[test] fn broken_files() { for bad in ["", "{}", "[1,2]", "{\"version\":99}"] { assert!(Song::read(bad).is_err()); }
        let mut s = Song::new(); let c = s.add_channel("x", Device::new("fm")); s.channel_mut(c).unwrap().track = 999; s.tempo = 9e9; Arc::make_mut(&mut s.clips).push(Clip { id: 5, what: What::Pattern(777), lane: 60000, t: 0, len: 1, off: 0, mute: false, fade: (0, 0), gain: 1.0 }); let u = Song::read(&s.write()).unwrap(); assert_eq!(u.channels[0].track, MASTER); assert!(u.clips.is_empty() && u.tempo < 600.0); }
    #[test] fn steps_back() { let mut s = Song::new(); let mut u = undo::Undo::new(&s); s.tempo = 90.0; u.note(&s, "a", Some(1)); s.tempo = 91.0; u.note(&s, "a", Some(1)); s.tempo = 140.0; u.note(&s, "b", None); assert_eq!(u.undo().unwrap().0.tempo, 91.0); assert_eq!(u.undo().unwrap().0.tempo, 120.0); assert!(u.undo().is_none()); assert_eq!(u.redo().unwrap().0.tempo, 91.0); }
    #[test] fn curves() { let p = [Point { t: 0, v: 0.0, bend: 0.0 }, Point { t: 100, v: 1.0, bend: 0.0 }, Point { t: 200, v: 0.0, bend: 2.0 }]; assert_eq!(curve(&p, 50), 0.5); assert_eq!(curve(&p, 150), 1.0); assert_eq!(curve(&p, 250), 0.0); }
}
