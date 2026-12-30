//! The line at the top: files, the tape machine, tempo and pattern.
use super::{Win, icons, theme::*, widgets::*};
use crate::{i18n::tr, studio::*};
use egui::{Align, Align2, Color32, Layout, Rect, Sense, Stroke, Ui, pos2, vec2};
use engine::seq::Mode;
use song::*;

const COMPACT_WIDTH: f32 = 1500.0;
/// Keep the transport and all window controls visible on small screens.
pub fn height(width: f32) -> f32 { if width < COMPACT_WIDTH { 88.0 } else { 50.0 } }

fn row(ui: &mut Ui, id: &str, r: Rect, rtl: bool) -> Ui {
    let layout = if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
    let mut u = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(r).layout(layout));
    u.set_clip_rect(r.intersect(ui.clip_rect())); u.spacing_mut().item_spacing.x = if rtl { 2.0 } else { 3.0 }; u
}
pub fn show(ui: &mut Ui, st: &mut Studio, win: &mut Win) {
    let t = theme(); let r = ui.max_rect(); let back = ui.interact(r, ui.scope_id().with("move"), Sense::click_and_drag()); if back.drag_started_by(egui::PointerButton::Primary) { win.drag = true; } if back.double_clicked() { win.max = true; }
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, t.line));
    let inner = r.shrink2(vec2(8.0, 0.0)); let compact = r.width() < COMPACT_WIDTH;
    if compact {
        let a = Rect::from_min_max(inner.min, pos2(inner.right(), inner.top() + 44.0));
        let b = Rect::from_min_max(pos2(inner.left(), a.bottom()), inner.max);
        { let mut u = row(ui, "top-transport", Rect::from_min_max(a.min, pos2(a.right() - 110.0, a.bottom())), false);
          project(&mut u, st, 145.0); u.add_space(6.0); tape(&mut u, st); }
        { let mut u = row(ui, "top-window", Rect::from_min_max(pos2(a.right() - 104.0, a.top()), a.max), true); window(&mut u, win); }
        ui.painter().hline(inner.x_range(), a.bottom(), Stroke::new(1.0, t.line));
        let left_end = {
            let mut u = row(ui, "top-clock", Rect::from_min_max(b.min, pos2(b.right() - 190.0, b.bottom())), false);
            clock(&mut u, st, false); u.add_space(6.0); patterns(&mut u, st, 132.0); u.min_rect().right()
        };
        let mut u = row(ui, "top-views", Rect::from_min_max(pos2((left_end + 8.0).min(b.right() - 176.0), b.top()), b.max), true);
        views(&mut u, st); u.add_space(8.0); let w = (u.available_width() - 6.0).clamp(0.0, 190.0); scope(&mut u, st, w);
    } else {
        let left_end = {
            let mut u = row(ui, "top-transport", Rect::from_min_max(inner.min, pos2(inner.right() - 292.0, inner.bottom())), false);
            project(&mut u, st, 120.0); u.add_space(6.0); tape(&mut u, st); u.add_space(6.0); clock(&mut u, st, true); u.add_space(6.0); patterns(&mut u, st, 124.0); u.min_rect().right()
        };
        let mut u = row(ui, "top-views", Rect::from_min_max(pos2((left_end + 6.0).min(inner.right() - 286.0), inner.top()), inner.max), true);
        window(&mut u, win); u.add_space(8.0); views(&mut u, st); u.add_space(8.0); let w = (u.available_width() - 6.0).clamp(0.0, 190.0); scope(&mut u, st, w);
    }
}
fn project(ui: &mut Ui, st: &mut Studio, name_width: f32) {
    let t = theme(); menu(ui, st);
    if tool(ui, icons::BROWSER, st.prefs.browser, 34.0, tr("Browser\nSounds, instruments, effects and plugins. F8")).clicked() { st.act(Act::Browse); }
    let name = if st.song.name.is_empty() { tr("New song").to_string() } else { st.song.name.clone() };
    let g = one_line(ui.painter(), name.clone(), bold(13.0), t.text, name_width);
    let (q, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 34.0), Sense::hover());
    ui.painter().with_clip_rect(q).galley(pos2(q.left() + 6.0, q.center().y - g.size().y * 0.5), g, t.text);
    if st.dirty() { ui.painter().circle_filled(pos2(q.right() - 7.0, q.center().y), 2.5, t.dim); }
    hint(&resp, &name); resp.on_hover_text(name);
    let (u, d) = st.undo.can(); ui.add_enabled_ui(u.is_some(), |ui| if tool(ui, icons::UNDO, false, 32.0, tr("Undo\nCtrl+Z")).clicked() { st.act(Act::Undo); });
    ui.add_enabled_ui(d.is_some(), |ui| if tool(ui, icons::REDO, false, 32.0, tr("Redo\nCtrl+Shift+Z")).clicked() { st.act(Act::Redo); });
}
fn window(ui: &mut Ui, win: &mut Win) {
    if tool(ui, icons::X, false, 32.0, tr("Close")).clicked() { win.close = true; }
    if tool(ui, icons::MAXIMIZE, false, 32.0, tr("Maximize")).clicked() { win.max = true; }
    if tool(ui, icons::MINUS, false, 32.0, tr("Minimize")).clicked() { win.min = true; }
}
fn views(ui: &mut Ui, st: &mut Studio) {
    if tool(ui, icons::LEARN, st.prefs.learn, 32.0, tr("Learning mode\nExplains what the pointer is over, with a sound before and after.")).clicked() { st.act(Act::Learn); }
    for (d, i, tip) in [(Dock::Mixer, icons::MIXER, tr("Mixer\nLevels and effects. F9")), (Dock::Roll, icons::PIANO, tr("Piano roll\nMelodies and chords. F7")), (Dock::Rack, icons::PADS, tr("Rack\nYour sounds and their steps. F6"))] { let on = st.prefs.show_dock && st.prefs.dock == d; if tool(ui, i, on, 32.0, tip).clicked() { st.act(Act::Show(match d { Dock::Mixer => Shown::Mixer, Dock::Roll => Shown::Roll, Dock::Rack => Shown::Rack })); } }
    if tool(ui, icons::PLAYLIST, st.prefs.show_list, 32.0, tr("Playlist\nThe song from left to right. F5")).clicked() { st.act(Act::Show(Shown::List)); }
}
fn menu(ui: &mut Ui, st: &mut Studio) {
    let b = tool(ui, icons::MENU, false, 34.0, tr("Menu")); let mut act = None;
    popup(&b, 250.0, |ui| { ui.spacing_mut().item_spacing.y = 1.0; let mut go = |ui: &mut Ui, i, n: &str, k: &str, a: Act| if item(ui, Some(i), n, k).clicked() { act = Some(a); ui.close(); };
        go(ui, icons::NEW, tr("New song"), "Ctrl+N", Act::New); go(ui, icons::FOLDER, tr("Open…"), "Ctrl+O", Act::Open); go(ui, icons::SAVE, tr("Save"), "Ctrl+S", Act::Save); go(ui, icons::COPY, tr("Save as…"), "Ctrl+Shift+S", Act::SaveAs); go(ui, icons::EXPORT, tr("Export sound…"), "Ctrl+E", Act::Export);
        let rec: Vec<_> = st.prefs.recent.iter().filter(|p| p.exists()).take(5).cloned().collect(); if !rec.is_empty() { rule(ui); note(ui, tr("Recent")); for p in rec { go(ui, icons::RECENT, &crate::files::nice(&p), "", Act::OpenAt(p.clone())); } }
        let ex = crate::library::examples(); if !ex.is_empty() { rule(ui); note(ui, tr("Example songs")); for (i, (n, _)) in ex.iter().enumerate() { go(ui, icons::DISC, n, "", Act::Example(i)); } }
        rule(ui); go(ui, icons::LINK, tr("Connect to AI"), "", Act::ConnectAi); go(ui, icons::SETTINGS, tr("Settings…"), "F10", Act::Settings); go(ui, icons::KEYBOARD, tr("Keys and mouse"), "F1", Act::Help); go(ui, icons::POWER, tr("Quit"), "Ctrl+Q", Act::Quit);
    }); if let Some(a) = act { st.act(a); }
}
fn tape(ui: &mut Ui, st: &mut Studio) {
    let t = theme(); let mut song = st.mode() == Mode::Song; if pick(ui, &mut song, &[(false, tr("Pattern")), (true, tr("Song"))], 128.0) { let p = st.pat; st.act(Act::Mode(if song { Mode::Song } else { Mode::Pattern(p) })); }
    ui.add_space(4.0);
    let play = tool(ui, if st.playing { icons::PAUSE } else { icons::PLAY }, st.playing, 36.0, tr("Play and pause\nSpace")); if play.clicked() { st.act(Act::Play); }
    if tool(ui, icons::STOP, false, 34.0, tr("Stop\nGoes back to the start and silences everything. Shift+Space")).clicked() { st.act(Act::Stop); }
    let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click()); let h = super::motion::ease(ui.ctx(), resp.id, resp.hovered(), 0.12); let on = st.recording; let k = if on { 0.6 + 0.4 * (ui.input(|i| i.time) * 5.0).sin() as f32 } else { 0.0 }; ui.painter().rect_filled(r, 9.0, mix(t.hover.gamma_multiply(h), t.bad, k)); icons::RECORD.live(ui.painter(), &resp, r.center(), 18.0, on, if on { Color32::WHITE } else { t.bad }); hint(&resp, tr("Record\nWhat you play on the keys goes into the pattern. With an input chosen in the settings, your voice or instrument goes into the playlist. Ctrl+R")); if resp.on_hover_text(tr("Record")).clicked() { st.act(Act::Record); }
    if tool(ui, icons::METRONOME, st.prefs.click, 34.0, tr("Metronome\nClicks on every beat.")).clicked() { st.act(Act::Click); }
    let lo = st.song.round.is_some(); if tool(ui, icons::LOOP, lo, 34.0, tr("Repeat a part\nPull over the numbers above the playlist with the right button to choose which.")).clicked() { st.act(Act::Loop(!lo)); }
}
fn clock(ui: &mut Ui, st: &mut Studio, wide: bool) {
    let t = theme(); let now = st.now().max(0.0) as i64; let (bar, beat) = (st.song.bar(), st.song.beat()); let (r, resp) = ui.allocate_exact_size(vec2(if wide { 104.0 } else { 86.0 }, 36.0), Sense::click()); ui.painter().rect_filled(r, 9.0, t.raised); let secs = ui.data(|d| d.get_temp::<bool>(resp.id)).unwrap_or(false); if resp.clicked() { ui.data_mut(|d| d.insert_temp(resp.id, !secs)); }
    let s = if secs { let x = now as f64 / PPQ as f64 * 60.0 / st.song.tempo as f64; format!("{}:{:04.1}", (x / 60.0) as i64, x % 60.0) } else if st.count { "…".into() } else { format!("{}:{}:{:02}", now / bar + 1, now % bar / beat + 1, now % beat * 16 / PPQ.max(1) + 1) }; ui.painter().text(r.center(), Align2::CENTER_CENTER, s, bold(17.0), t.text); hint(&resp, tr("Where the song is\nBar, beat and sixteenth. Click for minutes and seconds."));
    let mut v = st.engine.shared.tempo.get() as f64; let auto = (v - st.song.tempo as f64).abs() > 0.01 && st.playing; if !auto { v = st.song.tempo as f64; } let digits = if v.fract().abs() > 0.004 { 2 } else { 0 }; let b = num(ui, &mut v, 10.0..=522.0, 1.0, digits, vec2(62.0, 36.0), 17.0, tr("Tempo\nBeats in a minute. Pull, use the wheel, or double click to type.")); if b.changed() { st.song.tempo = v as f32; st.touch("Tempo", Some(1)); } b.context_menu(|ui| { if item(ui, Some(icons::CURVE), tr("Automate"), "").clicked() { st.automate(Aim::Tempo); ui.close(); } });
    let b = drop_button_limit(ui, None, &format!("{}/{}", st.song.beats, st.song.unit), tr("Beats in a bar\nMost songs have 4/4. A waltz has 3/4."), 72.0); popup(&b, 120.0, |ui| { ui.spacing_mut().item_spacing.y = 1.0; for (a, b) in [(4, 4), (3, 4), (2, 4), (5, 4), (6, 8), (7, 8), (12, 8)] { if item_on(ui, None, &format!("{a}/{b}"), "", st.song.beats == a && st.song.unit == b).clicked() { st.song.beats = a; st.song.unit = b; st.touch("Beats in a bar", None); ui.close(); } } });
    let b = drop_button_limit(ui, None, &format!("{} {}", theory::ROOTS[st.song.key.root as usize], crate::i18n::find(theory::SCALES[st.song.key.scale as usize].0)), tr("Key of the song\nThe notes that belong together. The piano roll shows them brighter."), 138.0); key_menu(&b, st);
}
pub fn key_menu(b: &egui::Response, st: &mut Studio) {
    popup(b, 300.0, |ui| { ui.spacing_mut().item_spacing = vec2(3.0, 3.0); note(ui, tr("Root")); ui.horizontal_wrapped(|ui| { for (i, n) in theory::ROOTS.iter().enumerate() { let on = st.song.key.root as usize == i; let t = theme(); let (r, resp) = ui.allocate_exact_size(vec2(46.0, 28.0), Sense::click()); ui.painter().rect_filled(r, 7.0, if on { t.on } else if resp.hovered() { t.hover } else { t.raised }); ui.painter().text(r.center(), Align2::CENTER_CENTER, *n, bold(12.5), if on { t.on_text } else { t.text }); if resp.clicked() { st.song.key.root = i as u8; st.touch("Key", Some(3)); } } }); ui.add_space(4.0); note(ui, tr("Scale"));
        egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| { ui.spacing_mut().item_spacing.y = 1.0; for (i, (n, _, h)) in theory::SCALES.iter().enumerate() { let r = item_on(ui, None, crate::i18n::find(n), "", st.song.key.scale as usize == i); hint(&r, &format!("{}\n{}", crate::i18n::find(n), crate::i18n::find(h))); if r.clicked() { st.song.key.scale = i as u8; st.touch("Key", Some(3)); } } }); });
}
fn patterns(ui: &mut Ui, st: &mut Studio, width: f32) {
    let t = theme(); let Some(p) = st.song.pattern(st.pat).cloned() else { return }; let g = one_line(ui.painter(), p.name.clone(), bold(13.0), t.text, width - 48.0); let (r, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click()); let h = super::motion::ease(ui.ctx(), resp.id, resp.hovered(), 0.12); ui.painter().rect_filled(r, 9.0, mix(t.raised, t.hover, h)); ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(9.0, 10.0), vec2(5.0, 16.0)), 2.5, hue(p.color)); ui.painter().with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 26.0, r.bottom()))).galley(pos2(r.left() + 22.0, r.center().y - g.size().y * 0.5), g, t.text); icons::DOWN.paint(ui.painter(), pos2(r.right() - 15.0, r.center().y), 13.0, false, t.dim); hint(&resp, &format!("{}\n{}", tr("Pattern\nA short piece of music. Patterns become a song in the playlist. + and - go through them."), p.name)); resp.clone().on_hover_text(&p.name);
    if resp.hovered() { let d = ui.input(|i| i.smooth_scroll_delta().y); let id = resp.id.with("w"); let a = ui.data(|x| x.get_temp::<f32>(id)).unwrap_or(0.0) + d; let n = (a / 30.0).trunc(); ui.data_mut(|x| x.insert_temp(id, a - n * 30.0)); if n != 0.0 { let i = st.song.patterns.iter().position(|q| q.id == p.id).unwrap_or(0) as i32; let j = (i - n as i32).clamp(0, st.song.patterns.len() as i32 - 1); let id = st.song.patterns[j as usize].id; st.pick_pattern(id); } }
    popup(&resp, 260.0, |ui| { ui.spacing_mut().item_spacing.y = 1.0; let mut act = None; egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| { for q in st.song.patterns.clone() { let (r, w) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click()); let on = q.id == st.pat; if on || w.hovered() { ui.painter().rect_filled(r, 7.0, if w.hovered() { t.hover } else { t.raised }); } ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(4.0, 14.0)), 2.0, hue(q.color)); let id = ui.scope_id().with(("pn", q.id)); let mut n = q.name.clone(); let tr_ = Rect::from_min_max(pos2(r.left() + 20.0, r.top() + 4.0), pos2(r.right() - 30.0, r.bottom() - 4.0)); if rename(ui, tr_, &mut n, font(13.0), if q.is_empty() { t.dim } else { t.text }, id) { st.song.pattern_mut(q.id).unwrap().name = n; st.touch("Rename", None); } if w.clicked() { st.pick_pattern(q.id); } if w.double_clicked() { rename_start(ui.ctx(), id, &q.name); } w.context_menu(|ui| pattern_menu(ui, st, q.id)); } }); rule(ui); if item(ui, Some(icons::PLUS), tr("New pattern"), "F4").clicked() { act = Some(Act::NewPattern); ui.close(); } if item(ui, Some(icons::COPY), tr("Copy this pattern"), "").clicked() { act = Some(Act::CopyPattern); ui.close(); } if let Some(a) = act { st.act(a); } });
    if tool(ui, icons::PLUS, false, 32.0, tr("New pattern\nF4")).clicked() { st.act(Act::NewPattern); }
}
pub fn pattern_menu(ui: &mut Ui, st: &mut Studio, id: Id) {
    ui.set_width(190.0); ui.spacing_mut().item_spacing.y = 1.0; colors(ui, |c| { if let Some(p) = st.song.pattern_mut(id) { p.color = c; } st.touch("Color", None); });
    if item(ui, Some(icons::COPY), tr("Copy"), "").clicked() { st.pick_pattern(id); st.act(Act::CopyPattern); ui.close(); } if item(ui, Some(icons::TRASH), tr("Delete"), "").clicked() { st.song.remove_pattern(id); st.touch("Delete the pattern", None); ui.close(); }
}
/// Twelve colours to choose from.
pub fn colors(ui: &mut Ui, mut f: impl FnMut(u8)) { ui.horizontal_wrapped(|ui| { ui.spacing_mut().item_spacing = vec2(4.0, 4.0); ui.set_width(180.0); for c in 0..12 { let (r, w) = ui.allocate_exact_size(vec2(25.0, 20.0), Sense::click()); ui.painter().rect_filled(if w.hovered() { r.expand(1.0) } else { r }, 6.0, hue(c)); if w.clicked() { f(c); ui.close(); } } }); ui.add_space(4.0); }
/// What comes out right now, and how hard the computer works.
fn scope(ui: &mut Ui, st: &mut Studio, w: f32) {
    if w < 70.0 { return; } let t = theme(); let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click()); let p = ui.painter().with_clip_rect(r); p.rect_filled(r, 9.0, t.table);
    let mut v = vec![]; if let Some(m) = &st.engine.shared.master { m.last(1600, &mut v); } let load = st.engine.shared.load.get(); let mw = 14.0; let sr = Rect::from_min_max(r.min + vec2(8.0, 4.0), pos2(r.right() - mw - 50.0, r.bottom() - 4.0));
    if sr.width() > 20.0 && !v.is_empty() { let start = (0..v.len() / 2).find(|&i| v[i][0] <= 0.0 && v[i + 1][0] > 0.0).unwrap_or(0); let n = v.len() / 2; let pts: Vec<_> = (0..n).step_by(3).map(|i| { let s = (v[start + i][0] + v[start + i][1]) * 0.5; pos2(sr.left() + i as f32 / n as f32 * sr.width(), sr.center().y - s.clamp(-1.0, 1.0) * sr.height() * 0.5) }).collect(); p.add(egui::Shape::line(pts, Stroke::new(1.4, t.text))); }
    let (now, _) = super::mixer::level(ui, st, MASTER); meter(&p, Rect::from_min_size(pos2(r.right() - mw - 6.0, r.top() + 5.0), vec2(mw, r.height() - 10.0)), now, false);
    let late = st.engine.shared.late.load(std::sync::atomic::Ordering::Relaxed); p.text(pos2(r.right() - mw - 12.0, r.top() + 12.0), Align2::RIGHT_CENTER, format!("{:.0}%", load * 100.0), bold(12.0), if load > 0.8 { t.bad } else { t.text }); p.text(pos2(r.right() - mw - 12.0, r.top() + 26.0), Align2::RIGHT_CENTER, "CPU", font(9.5), t.dim);
    if resp.hovered()||resp.dragged(){let detail=tr("What you hear\nThe wave and level of the whole song, and how much of its time the computer needs for it. Late blocks so far: {n}. Click to change the delay.").replace("{n}", &late.to_string());
    let details=tr("Plugin misses: {p} · Command drops: {c} · MIDI events: {m} · Input frames: {f}").replace("{p}",&st.plugin_late().to_string()).replace("{c}",&st.engine.shared.command_overruns.load(std::sync::atomic::Ordering::Relaxed).to_string()).replace("{m}",&st.engine.shared.event_overruns.load(std::sync::atomic::Ordering::Relaxed).to_string()).replace("{f}",&st.engine.shared.recording_drops.load(std::sync::atomic::Ordering::Relaxed).to_string());
    hint(&resp,&format!("{detail}\n{details}"));} if resp.clicked() { st.act(Act::Settings); }
}
