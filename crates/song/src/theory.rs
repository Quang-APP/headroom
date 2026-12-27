//! Keys, scales and chords.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Key { pub root: u8, pub scale: u8 }
impl Default for Key { fn default() -> Self { Key { root: 0, scale: 1 } } }
pub const ROOTS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
/// Name, notes, and what it feels like.
pub const SCALES: &[(&str, &[u8], &str)] = &[
    ("Major", &[0, 2, 4, 5, 7, 9, 11], "Bright and settled. Most happy songs."), ("Minor", &[0, 2, 3, 5, 7, 8, 10], "Serious, sad or cool. Most trap, EDM and lofi."),
    ("Minor pentatonic", &[0, 3, 5, 7, 10], "Five notes that can hardly go wrong over a minor beat."), ("Major pentatonic", &[0, 2, 4, 7, 9], "Five friendly notes. Folk, pop, and much of Vietnam's own music."),
    ("Harmonic minor", &[0, 2, 3, 5, 7, 8, 11], "Minor with one sharp, dramatic step."), ("Dorian", &[0, 2, 3, 5, 7, 9, 10], "Minor, but lighter. House and funk."), ("Phrygian", &[0, 1, 3, 5, 7, 8, 10], "Dark, with a step that threatens. Drill and trap."),
    ("Lydian", &[0, 2, 4, 6, 7, 9, 11], "Major that floats. Film and games."), ("Mixolydian", &[0, 2, 4, 5, 7, 9, 10], "Major with a rough edge. Rock and blues."), ("Blues", &[0, 3, 5, 6, 7, 10], "Five notes and a bent one."),
    ("In (Japanese)", &[0, 1, 5, 7, 8], "Quiet and old. Koto music."), ("Whole tone", &[0, 2, 4, 6, 8, 10], "A dream without a floor."), ("Every note", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], "All twelve."),
];
impl Key {
    pub fn notes(&self) -> &'static [u8] { SCALES[(self.scale as usize).min(SCALES.len() - 1)].1 }
    pub fn has(&self, k: u8) -> bool { self.notes().contains(&((k as i32 - self.root as i32).rem_euclid(12) as u8)) }
    pub fn name(&self) -> String { format!("{} {}", ROOTS[self.root as usize % 12], SCALES[(self.scale as usize).min(SCALES.len() - 1)].0) }
    /// The nearest key that belongs to the scale.
    pub fn snap(&self, k: u8) -> u8 { for d in 0..12i32 { for s in [-d, d] { let n = k as i32 + s; if (0..128i32).contains(&n) && self.has(n as u8) { return n as u8; } } } k }
    /// `n` steps of the scale up from `k`, which lies in the scale.
    pub fn step(&self, k: u8, n: i32) -> u8 { let mut k = self.snap(k) as i32; let d = n.signum(); let mut left = n.abs(); while left > 0 { k += d; if !(0..128).contains(&k) { return (k - d) as u8; } if self.has(k as u8) { left -= 1; } } k as u8 }
    /// The chord of so many notes that stands on `k` within the scale.
    pub fn chord(&self, k: u8, n: usize) -> Vec<u8> { (0..n as i32).map(|i| self.step(k, i * 2)).collect() }
}
pub fn key_name(k: u8) -> String { format!("{}{}", ROOTS[k as usize % 12], k as i32 / 12 - 1) }
pub fn is_black(k: u8) -> bool { matches!(k % 12, 1 | 3 | 6 | 8 | 10) }
/// Name and steps above the root.
pub const CHORDS: &[(&str, &[i8])] = &[("Major", &[0, 4, 7]), ("Minor", &[0, 3, 7]), ("Fifth", &[0, 7, 12]), ("Sus 2", &[0, 2, 7]), ("Sus 4", &[0, 5, 7]), ("Major 7", &[0, 4, 7, 11]), ("Minor 7", &[0, 3, 7, 10]), ("Dominant 7", &[0, 4, 7, 10]), ("Minor 9", &[0, 3, 7, 10, 14]), ("Major 9", &[0, 4, 7, 11, 14]), ("Add 9", &[0, 4, 7, 14]), ("Diminished", &[0, 3, 6]), ("Octave", &[0, 12])];
/// What a set of keys is called, if it has a name.
pub fn name_chord(keys: &[u8]) -> Option<String> {
    let mut k: Vec<u8> = keys.to_vec(); k.sort(); k.dedup(); if k.len() < 3 { return None; } let mut cls: Vec<u8> = k.iter().map(|x| x % 12).collect(); cls.sort(); cls.dedup();
    let short = [("", &[0u8, 4, 7][..]), ("m", &[0, 3, 7]), ("7", &[0, 4, 7, 10]), ("maj7", &[0, 4, 7, 11]), ("m7", &[0, 3, 7, 10]), ("dim", &[0, 3, 6]), ("aug", &[0, 4, 8]), ("sus2", &[0, 2, 7]), ("sus4", &[0, 5, 7]), ("m9", &[0, 2, 3, 7, 10]), ("maj9", &[0, 2, 4, 7, 11]), ("add9", &[0, 2, 4, 7]), ("m7b5", &[0, 3, 6, 10]), ("6", &[0, 4, 7, 9]), ("m(add9)", &[0, 2, 3, 7])];
    let low = k[0] % 12; let mut order: Vec<u8> = vec![low]; order.extend(cls.iter().copied().filter(|c| *c != low));
    for r in order { let mut s: Vec<u8> = cls.iter().map(|c| (c + 12 - r) % 12).collect(); s.sort(); for (n, t) in &short { if s == *t { return Some(if r == low { format!("{}{n}", ROOTS[r as usize]) } else { format!("{}{n}/{}", ROOTS[r as usize], ROOTS[low as usize]) }); } } } None
}
#[cfg(test)]
mod test { use super::*;
    #[test] fn keys() { let k = Key { root: 9, scale: 1 }; assert!(k.has(60) && !k.has(61)); assert_eq!(k.chord(57, 3), vec![57, 60, 64]); assert_eq!(k.snap(61), 60); assert_eq!(name_chord(&[57, 60, 64]).unwrap(), "Am"); assert_eq!(name_chord(&[64, 67, 72]).unwrap(), "C/E"); assert_eq!(name_chord(&[60, 63, 67, 70, 74]).unwrap(), "Cm9"); assert_eq!(k.step(57, -1), 55); } }
