//! Steps back and forth. A step is a whole copy of the song that shares everything that did not change.
use crate::Song;
pub struct Undo { back: Vec<(Song, &'static str)>, on: Vec<(Song, &'static str)>, kept: Song, tag: Option<u64> }
const MOST: usize = 400;
impl Undo {
    pub fn new(s: &Song) -> Self { Undo { back: vec![], on: vec![], kept: s.clone(), tag: None } }
    /// Looks at the song after a change. Changes with the same tag, such as one pull on a knob, become one step.
    pub fn note(&mut self, s: &Song, what: &'static str, tag: Option<u64>) { if same(s, &self.kept) { return; } if tag.is_none() || tag != self.tag || self.back.is_empty() { self.back.push((std::mem::replace(&mut self.kept, s.clone()), what)); if self.back.len() > MOST { self.back.remove(0); } } else { self.kept = s.clone(); } self.tag = tag; self.on.clear(); }
    /// Takes the song as it is without making a step of it.
    pub fn amend(&mut self, s: &Song) { self.kept = s.clone(); }
    /// Reexpress stored media paths under a new project root without adding
    /// an undo step or losing redo history. Prepare the whole copy before a
    /// Save As is committed so a failing write leaves history untouched.
    pub fn mapped(&self, mut f: impl FnMut(&mut Song) -> Result<(), String>) -> Result<Self, String> {
        let mut kept = self.kept.clone(); f(&mut kept)?;
        let mut map = |entries: &[(Song, &'static str)]| -> Result<Vec<(Song, &'static str)>, String> {
            entries.iter().map(|(s, what)| { let mut s = s.clone(); f(&mut s)?; Ok((s, *what)) }).collect()
        };
        let back = map(&self.back)?; let on = map(&self.on)?;
        Ok(Self { back, on, kept, tag: self.tag })
    }
    /// The next change is a step of its own, whatever its tag.
    pub fn end(&mut self) { self.tag = None; }
    pub fn undo(&mut self) -> Option<(Song, &'static str)> { let (s, w) = self.back.pop()?; let now = std::mem::replace(&mut self.kept, s.clone()); self.on.push((now, w)); self.tag = None; Some((s, w)) }
    pub fn redo(&mut self) -> Option<(Song, &'static str)> { let (s, w) = self.on.pop()?; let now = std::mem::replace(&mut self.kept, s.clone()); self.back.push((now, w)); self.tag = None; Some((s, w)) }
    pub fn can(&self) -> (Option<&'static str>, Option<&'static str>) { (self.back.last().map(|b| b.1), self.on.last().map(|b| b.1)) }
    pub fn steps(&self) -> impl Iterator<Item = &'static str> { self.back.iter().map(|b| b.1) }
}
/// Quick: most parts are the very same piece of memory.
pub fn same(a: &Song, b: &Song) -> bool {
    use std::sync::Arc;
    fn eq<T: PartialEq>(a: &[Arc<T>], b: &[Arc<T>]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b) || a == b) }
    a.tempo == b.tempo && a.beats == b.beats && a.unit == b.unit && a.swing == b.swing && a.key == b.key && a.name == b.name && a.round == b.round && a.marks == b.marks && a.notes == b.notes && (Arc::ptr_eq(&a.clips, &b.clips) || a.clips == b.clips) && eq(&a.channels, &b.channels) && eq(&a.patterns, &b.patterns) && eq(&a.curves, &b.curves) && eq(&a.lanes, &b.lanes) && eq(&a.tracks, &b.tracks)
}
