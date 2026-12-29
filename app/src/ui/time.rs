//! The line of time that the playlist and the piano roll share.
use super::{theme::*, widgets::*};
use crate::{i18n::tr, studio::Studio};
use egui::{Align2, Id, Painter, Rect, Sense, Stroke, Ui, pos2, vec2};
use engine::seq::Mode;
use song::*;

/// Which part is on the screen. `t` is the tick at the left edge, `px` how wide a quarter note is, `y` what is at the top.
#[derive(Clone, Copy, Debug)] pub struct Look { pub t: f64, pub px: f64, pub y: f32, pub high: f32, /// Where it glides to.
    pub to: (f64, f64), pub follow: bool }
impl Look {
    pub fn new(px: f64, y: f32, high: f32) -> Look { Look { t: 0.0, px, y, high, to: (0.0, px), follow: true } }
    pub fn x(&self, r: Rect, t: f64) -> f32 { r.left() + ((t - self.t) / PPQ as f64 * self.px) as f32 }
    pub fn tick(&self, r: Rect, x: f32) -> f64 { self.t + (x - r.left()) as f64 / self.px * PPQ as f64 }
    /// The wheel moves, with Ctrl it zooms about the pointer, with Shift it goes sideways.
    pub fn wheel(&mut self, ui: &Ui, r: Rect, hot: bool, most_y: f32) {
        let (d, z, m, p, mid) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.modifiers, i.pointer.latest_pos(), if i.pointer.middle_down() { i.pointer.delta() } else { egui::Vec2::ZERO }));
        if hot { if z != 1.0 && let Some(p) = p { let at = self.t + (p.x - r.left()) as f64 / self.px * PPQ as f64; let px = (self.to.1 * z as f64).clamp(3.0, 900.0); self.to.1 = px; self.to.0 = at - (p.x - r.left()) as f64 / px * PPQ as f64; } else if m.shift || m.alt && !m.command { let s = d.x + d.y; self.to.0 -= s as f64 / self.px * PPQ as f64; } else { self.to.0 -= d.x as f64 / self.px * PPQ as f64; self.y -= d.y; if d != egui::Vec2::ZERO && d.x != 0.0 { self.follow = false; } }
            if mid != egui::Vec2::ZERO { self.to.0 -= mid.x as f64 / self.px * PPQ as f64; self.t -= mid.x as f64 / self.px * PPQ as f64; self.y -= mid.y; self.follow = false; } }
        self.to.0 = self.to.0.max(0.0); self.y = self.y.clamp(0.0, most_y.max(0.0)); self.glide(ui);
    }
    pub fn glide(&mut self, ui: &Ui) { let k = if super::motion::calm() { 1.0 } else { 1.0 - (-ui.input(|i| i.stable_dt).min(0.05) as f64 * 24.0).exp() }; let (a, b) = (self.to.0 - self.t, self.to.1 - self.px); if a.abs() * self.px / (PPQ as f64) > 0.3 || b.abs() > 0.02 { self.t += a * k; self.px += b * k; ui.ctx().request_repaint(); } else { (self.t, self.px) = self.to; } }
    /// Keeps the playing line on the screen.
    pub fn chase(&mut self, r: Rect, now: f64, playing: bool) { if !playing { self.follow = true; return; } if !self.follow { return; } let x = self.x(r, now); if x > r.right() - 40.0 || x < r.left() - 2.0 { self.to.0 = (now - 20.0 / self.px * PPQ as f64).max(0.0); } }
}
pub fn get(ui: &Ui, id: &str, make: impl FnOnce() -> Look) -> Look { ui.data(|d| d.get_temp(Id::unique(("look", id)))).unwrap_or_else(make) }
pub fn set(ui: &Ui, id: &str, l: Look) { ui.data_mut(|d| d.insert_temp(Id::unique(("look", id)), l)); }
/// The finest step that can still be told apart, for a grid that follows the zoom.
pub fn auto(px: f64, song: &Song) -> i64 { for g in [STEP / 4, STEP / 2, STEP, STEP * 2, song.beat()] { if g as f64 / PPQ as f64 * px >= 11.0 { return g; } } song.bar() }
pub fn snap(t: f64, g: i64) -> i64 { if g <= 1 { return t.round() as i64; } (t / g as f64).round() as i64 * g }
pub fn floor(t: f64, g: i64) -> i64 { if g <= 1 { return t.round() as i64; } (t / g as f64).floor() as i64 * g }

/// Lines at bars, beats and steps, as many as there is room for.
pub fn grid(p: &Painter, r: Rect, l: &Look, song: &Song, g: i64) {
    let t = theme(); let (bar, beat) = (song.bar(), song.beat()); let w = |n: i64| n as f64 / PPQ as f64 * l.px; let base = if t.dark { 255 } else { 0 }; let c = |a: u8| egui::Color32::from_rgba_unmultiplied(base, base, base, a);
    // Every other bar a little lighter, so that the eye can count.
    if w(bar) > 24.0 { let mut i = (l.t / bar as f64).floor() as i64; loop { let x = l.x(r, (i * bar) as f64); if x > r.right() { break; } if i % 2 == 1 { p.rect_filled(Rect::from_min_max(pos2(x.max(r.left()), r.top()), pos2((x + w(bar) as f32).min(r.right()), r.bottom())), 0.0, c(if t.dark { 5 } else { 8 })); } i += 1; } }
    let step = if w(g.max(STEP / 4)) >= 7.0 { g.max(STEP / 4) } else if w(beat) >= 7.0 { beat } else if w(bar) >= 7.0 { bar } else { bar * 4 }; let mut i = (l.t / step as f64).floor() as i64; let k = p.pixels_per_point();
    loop { let at = i * step; let x = l.x(r, at as f64); if x > r.right() { break; } if x >= r.left() - 1.0 { let a = if at % (bar * 4) == 0 { 52 } else if at % bar == 0 { 38 } else if at % beat == 0 { 20 } else { 9 }; let x = ((x * k).round() + 0.5) / k; p.vline(x, r.y_range(), Stroke::new(1.0 / k.max(1.0), c(if t.dark { a } else { a + a / 2 }))); } i += 1; }
}
/// The ruler: numbers of the bars, the part that repeats, marks. Click to go there, pull with the right button to repeat a part.
pub fn ruler(ui: &mut Ui, r: Rect, l: &mut Look, st: &mut Studio, whole: bool, len: i64) {
    let t = theme(); let p = ui.painter().with_clip_rect(r); let resp = ui.interact(r, Id::unique(("ruler", whole)), Sense::click_and_drag()); let bar = st.song.bar(); let w = bar as f64 / PPQ as f64 * l.px; p.rect_filled(r, 0.0, t.panel);
    let every = [1, 2, 4, 8, 16, 32, 64, 128].into_iter().find(|n| w * *n as f64 >= 34.0).unwrap_or(256); let mut i = (l.t / bar as f64).floor() as i64;
    loop { let x = l.x(r, (i * bar) as f64); if x > r.right() { break; } if i % every == 0 { p.vline(x, r.bottom() - 6.0..=r.bottom(), Stroke::new(1.0, t.line)); p.text(pos2(x + 4.0, r.center().y), Align2::LEFT_CENTER, format!("{}", i + 1), font(11.0), if i % (every * 4) == 0 { t.text } else { t.dim }); } i += 1; }
    if !whole { let x = l.x(r, len as f64); p.rect_filled(Rect::from_min_max(pos2(x, r.top()), r.max), 0.0, t.table.gamma_multiply(0.6)); }
    if whole && let Some((a, b)) = st.song.round { let q = Rect::from_min_max(pos2(l.x(r, a as f64), r.top() + 2.0), pos2(l.x(r, b as f64), r.top() + 6.0)); p.rect_filled(q, 2.0, t.on); }
    for m in &st.song.marks { if whole { let x = l.x(r, m.t as f64); let g = p.layout_no_wrap(m.name.clone(), bold(11.0), t.on_text); let q = Rect::from_min_size(pos2(x, r.top() + 3.0), g.size() + vec2(10.0, 4.0)); p.rect_filled(q, 4.0, t.on); p.galley(q.min + vec2(5.0, 2.0), g, t.on_text); } }
    hint(&resp, if whole { tr("Time\nClick to go there. Pull with the right button to repeat a part, double click with it to stop repeating.") } else { tr("Time\nClick to go there.") });
    let g = if ui.input(|i| i.modifiers.alt) { 1 } else { auto(l.px, &st.song).max(STEP) };
    if (resp.clicked() || resp.dragged_by(egui::PointerButton::Primary)) && let Some(q) = resp.interact_pointer_pos() { let mut at = snap(l.tick(r, q.x), g).max(0); if !whole { at = at.min(len - 1); } let go = whole == (st.mode() == Mode::Song); if !go { st.set_mode(if whole { Mode::Song } else { Mode::Pattern(st.pat) }); } st.seek(at); }
    if whole { let id = resp.id.with("loop"); if resp.drag_started_by(egui::PointerButton::Secondary) && let Some(q) = resp.interact_pointer_pos() { let a = floor(l.tick(r, q.x), st.song.beat()); ui.data_mut(|d| d.insert_temp(id, a)); } if resp.dragged_by(egui::PointerButton::Secondary) && let (Some(q), Some(a)) = (resp.interact_pointer_pos(), ui.data(|d| d.get_temp::<i64>(id))) { let b = snap(l.tick(r, q.x), st.song.beat()).max(0); if a != b { st.song.round = Some((a.min(b), a.max(b))); st.touch("Loop", Some(77)); } } if resp.secondary_clicked() && ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Secondary)) { st.song.round = None; st.touch("Loop", None); } }
    p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, t.line));
}
/// Where the song is now.
pub fn head(p: &Painter, r: Rect, l: &Look, now: f64) { let t = theme(); let x = l.x(r, now); if x < r.left() - 4.0 || x > r.right() + 4.0 { return; } p.vline(x, r.y_range(), Stroke::new(1.5, t.text)); p.add(egui::Shape::convex_polygon(vec![pos2(x - 5.5, r.top()), pos2(x + 5.5, r.top()), pos2(x, r.top() + 7.0)], t.text, Stroke::NONE)); }
pub const GRIDS: &[(i64, &str)] = &[(0, "Auto"), (PPQ * 4, "Bar"), (PPQ, "1/4"), (PPQ / 2, "1/8"), (STEP, "1/16"), (STEP / 2, "1/32"), (STEP / 4, "1/64"), (PPQ / 3, "1/8 triplet"), (STEP * 2 / 3, "1/16 triplet"), (1, "Free")];
pub fn grid_menu(ui: &mut Ui, g: &mut i64) { let now = GRIDS.iter().find(|x| x.0 == *g).map_or("1/16", |x| x.1); let b = drop_button_limit(ui, Some(super::icons::MAGNET), tr_grid(now), tr("Snap\nWhere things land when you move them. Hold Alt to move freely."), 106.0); popup(&b, 150.0, |ui| { ui.spacing_mut().item_spacing.y = 1.0; for (v, n) in GRIDS { if item_on(ui, None, tr_grid(n), "", *v == *g).clicked() { *g = *v; ui.close(); } } }); }
fn tr_grid(s: &'static str) -> &'static str { crate::i18n::tr(s) }
#[cfg(test)] mod words { #[allow(dead_code)] fn w() { let tr = |_: &str| (); tr("Auto"); tr("Bar"); tr("1/4"); tr("1/8"); tr("1/16"); tr("1/32"); tr("1/64"); tr("1/8 triplet"); tr("1/16 triplet"); tr("Free"); } }
