//! Sounds made from the built-in devices.
use song::Device;
use std::sync::OnceLock;
pub struct Preset { pub kind: &'static str, pub group: &'static str, pub name: &'static str, pub knobs: Vec<(usize, f32)>, pub help: &'static str }
impl Preset { pub fn put(&self, d: &mut Device) { if let Some(k) = dsp::kind(self.kind) { d.v = k.params.iter().map(|p| p.def).collect(); for (i, v) in &self.knobs { d.v[*i] = *v; } d.preset = self.name.into(); } } }
/// From presets.txt. `[kind]` begins a device, `# group` a group, then `Name: knob value, knob value | what it is good for`.
pub fn all() -> &'static [Preset] {
    static P: OnceLock<Vec<Preset>> = OnceLock::new();
    P.get_or_init(|| { let (mut kind, mut group) = ("", ""); let mut out = vec![]; for l in include_str!("presets.txt").lines() { let l = l.trim(); if l.is_empty() || l.starts_with("//") { continue; } if let Some(k) = l.strip_prefix('[') { kind = k.trim_end_matches(']'); group = ""; continue; } if let Some(g) = l.strip_prefix("# ") { group = g; continue; } let (name, rest) = l.split_once(':').unwrap_or_else(|| panic!("presets: {l}")); let (k, help) = rest.split_once('|').unwrap_or((rest, "")); let Some(d) = dsp::kind(kind) else { panic!("presets: no {kind}") };
        let k = k.replace(", 1 bar", "\u{1} 1 bar").replace(", 1 beat", "\u{1} 1 beat"); let knobs = k.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| { let (a, b) = s.split_once(' ').unwrap_or_else(|| panic!("presets: {name}: {s}")); let i = d.params.iter().position(|p| p.id == a).unwrap_or_else(|| panic!("presets: {kind} {name}: no {a}")); let p = &d.params[i]; let b = &b.trim().replace('\u{1}', ","); let v = b.parse::<f32>().ok().or_else(|| match p.unit { dsp::Unit::Pick(n) => n.iter().position(|x| *x == b).map(|x| x as f32), dsp::Unit::Beats => dsp::BEAT_NAMES.iter().position(|x| *x == b).map(|x| x as f32), dsp::Unit::Switch => match b.as_str() { "on" => Some(1.0), "off" => Some(0.0), _ => None }, _ => None }).unwrap_or_else(|| panic!("presets: {kind} {name}: {a} can't be {b}")); assert!(v >= p.min - 1e-4 && v <= p.max + 1e-4, "presets: {kind} {name}: {a} {v} is outside {} to {}", p.min, p.max); (i, v) }).collect();
        out.push(Preset { kind: Box::leak(kind.to_string().into_boxed_str()), group, name, knobs, help: help.trim() }); } out })
}
pub fn named(kind: &str, name: &str) -> Option<&'static Preset> { all().iter().find(|p| p.kind == kind && p.name == name) }
#[cfg(test)] mod test { #[test] fn all_good() { assert!(super::all().len() > 20); let mut n = std::collections::HashSet::new(); for p in super::all() { assert!(n.insert((p.kind, p.name)), "twice: {}", p.name); } } }
