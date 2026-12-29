//! The keyboard: shortcuts, and notes on the letter keys.
use crate::studio::*;
use egui::{Key as K, Modifiers as M};
use song::*;

/// Two rows of letters, as pianos on computers have had them for thirty years.
const LOW: &[K] = &[K::Z, K::S, K::X, K::D, K::C, K::V, K::G, K::B, K::H, K::N, K::J, K::M, K::Comma, K::L, K::Period, K::Semicolon, K::Slash];
const HIGH: &[K] = &[K::Q, K::Num2, K::W, K::Num3, K::E, K::R, K::Num5, K::T, K::Num6, K::Y, K::Num7, K::U, K::I, K::Num9, K::O, K::Num0, K::P];
pub fn hear(ctx: &egui::Context, st: &mut Studio) {
    let typing = ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx); let (ev, focused) = ctx.input(|i| (i.events.clone(), i.focused));
    if !focused || typing { let all: Vec<_> = st.held.drain().collect(); for (_, (c, k)) in all { st.note_off(c, k); } if typing { return; } }
    let hit = |k: K, m: M| ctx.input_mut(|i| i.consume_key(m, k)); let cs = M::COMMAND | M::SHIFT;
    if hit(K::Escape, M::NONE) { if st.asked.is_some() { st.asked = None; } else if !st.picked.is_empty() || !st.clips.is_empty() { st.picked.clear(); st.clips.clear(); } else if let Some(p) = st.panels.pop() { st.act(Act::Close(p.id)); } }
    if st.asked.is_some() { return; }
    for (m, k, a) in [(cs, K::Z, Act::Redo), (M::COMMAND, K::Z, Act::Undo), (M::COMMAND, K::Y, Act::Redo), (cs, K::S, Act::SaveAs), (M::COMMAND, K::S, Act::Save), (M::COMMAND, K::O, Act::Open), (M::COMMAND, K::N, Act::New), (M::COMMAND, K::E, Act::Export), (M::COMMAND, K::Q, Act::Quit), (M::COMMAND, K::R, Act::Record), (M::SHIFT, K::Space, Act::Stop), (M::NONE, K::Space, Act::Play), (M::NONE, K::F5, Act::Show(Shown::List)), (M::NONE, K::F6, Act::Show(Shown::Rack)), (M::NONE, K::F7, Act::Show(Shown::Roll)), (M::NONE, K::F8, Act::Browse), (M::NONE, K::F9, Act::Show(Shown::Mixer)), (M::NONE, K::F10, Act::Settings), (M::NONE, K::F1, Act::Help), (M::NONE, K::F4, Act::NewPattern), (M::NONE, K::F12, Act::Panic)] { if hit(k, m) { st.act(a); } }
    if hit(K::L, M::COMMAND) { let p = st.pat; st.act(Act::Mode(if st.mode() == engine::seq::Mode::Song { engine::seq::Mode::Pattern(p) } else { engine::seq::Mode::Song })); }
    for (k, d) in [(K::Plus, 1i32), (K::Equals, 1), (K::Minus, -1)] { if hit(k, M::NONE) { let i = st.song.patterns.iter().position(|p| p.id == st.pat).unwrap_or(0) as i32 + d; if let Some(p) = st.song.patterns.get(i.max(0) as usize) { let id = p.id; st.pick_pattern(id); } } }
    if hit(K::PageUp, M::NONE) { st.prefs.octave = (st.prefs.octave + 1).min(4); } if hit(K::PageDown, M::NONE) { st.prefs.octave = (st.prefs.octave - 1).max(-4); }
    // Letters by their place on the keyboard, whatever the layout says they are.
    for e in ev { if let egui::Event::Key { key, physical_key, pressed, repeat, modifiers } = e { let k = physical_key.unwrap_or(key); if !pressed { if let Some((c, n)) = st.held.remove(&k) { st.note_off(c, n); } continue; } if repeat || modifiers.command || modifiers.ctrl || modifiers.alt || st.held.contains_key(&k) { continue; }
        let n = LOW.iter().position(|x| *x == k).map(|i| 48 + i as i32).or_else(|| HIGH.iter().position(|x| *x == k).map(|i| 60 + i as i32)); if let Some(n) = n { let n = (n + st.prefs.octave * 12).clamp(0, 127) as u8; let c = st.ch; if st.song.channel(c).is_some() { st.note_on(c, n, 0.8); st.held.insert(k, (c, n)); } } } }
}
pub fn key_of(_: Id) {}
