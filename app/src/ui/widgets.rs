//! The few controls the app is made of.
pub use super::motion::Icon;
use super::{motion::ease, theme::*};
use egui::{Align2, Color32, CornerRadius, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};


/// A round-cornered square with a sign in it. White when chosen.
pub fn tool(ui: &mut Ui, icon: Icon, on: bool, size: f32, tip: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let t = theme();
    let h = ease(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let k = ease(ui.ctx(), resp.id.with("on"), on, 0.16);
    let enabled = ui.is_enabled();
    let bg = mix(mix(t.panel.gamma_multiply(0.0), t.hover, h), t.on, k);
    let s = if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 };
    ui.painter().rect_filled(r.shrink(s), size * 0.27, bg);
    icon.live(ui.painter(), &resp, r.center(), size * 0.55, on, mix(if enabled { t.text } else { t.dim.gamma_multiply(0.5) }, t.on_text, k));
    named(resp, tip)
}
/// A small sign without a frame.
pub fn small(ui: &mut Ui, icon: Icon, on: bool, tip: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let t = theme();
    let h = ease(ui.ctx(), resp.id.with("h"), resp.hovered() && ui.is_enabled(), 0.12);
    ui.painter().rect_filled(r, 7.0, t.hover.gamma_multiply(h));
    let c = if !ui.is_enabled() { t.dim.gamma_multiply(0.45) } else if on { t.text } else { mix(t.dim, t.text, h) };
    icon.live(ui.painter(), &resp, r.center(), 16.0, on, c);
    named(resp, tip)
}
fn named(r: Response, tip: &str) -> Response {
    if tip.is_empty() { return r; }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip.split('\n').next().unwrap_or(tip)));
    hint(&r, tip);
    r.on_hover_ui(|ui| { ui.set_max_width(260.0); match tip.split_once('\n') { Some((a, b)) => { ui.label(egui::RichText::new(a).font(bold(13.0))); ui.label(egui::RichText::new(b).color(theme().dim)); } None => { ui.label(tip); } } })
}

pub fn button(ui: &mut Ui, icon: Option<Icon>, text: &str, main: bool) -> Response { button_w(ui, icon, text, main, None) }
pub fn button_w(ui: &mut Ui, icon: Option<Icon>, text: &str, main: bool, width: Option<f32>) -> Response {
    let t = theme();
    let g = ui.painter().layout_no_wrap(text.into(), bold(13.0), Color32::PLACEHOLDER);
    let iw = if icon.is_some() { 22.0 } else { 0.0 };
    let w = width.unwrap_or(g.size().x + iw + 26.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    let h = ease(ui.ctx(), resp.id.with("h"), resp.hovered() && ui.is_enabled(), 0.12);
    let (bg, fg) = if main { (mix(t.on, if t.dark { Color32::WHITE } else { Color32::BLACK }, h), t.on_text) } else { (mix(t.raised, t.hover, h), t.text) };
    let (bg, fg) = if ui.is_enabled() { (bg, fg) } else { (bg.gamma_multiply(0.45), fg.gamma_multiply(0.45)) };
    ui.painter().rect_filled(if resp.is_pointer_button_down_on() { r.shrink(0.7) } else { r }, 9.0, bg);
    let x = r.center().x - (g.size().x + iw) * 0.5;
    if let Some(i) = icon { i.live(ui.painter(), &resp, pos2(x + 7.0, r.center().y), 16.0, main, fg); }
    ui.painter().galley(pos2(x + iw, r.center().y - g.size().y * 0.5), g, fg);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    resp
}

/// A row in a menu.
pub fn item(ui: &mut Ui, icon: Option<Icon>, text: &str, keys: &str) -> Response { item_on(ui, icon, text, keys, false) }
pub fn item_on(ui: &mut Ui, icon: Option<Icon>, text: &str, keys: &str, on: bool) -> Response {
    let t = theme();
    let g = ui.painter().layout_no_wrap(text.into(), font(13.0), Color32::PLACEHOLDER);
    let k = (!keys.is_empty()).then(|| ui.painter().layout_no_wrap(keys.into(), font(11.5), t.dim));
    let need = g.size().x + if icon.is_some() { 30.0 } else { 12.0 } + k.as_ref().map_or(0.0, |k| k.size().x + 24.0) + 12.0;
    let (r, resp) = ui.allocate_exact_size(vec2(need.max(ui.available_width().min(400.0)), 30.0), Sense::click());
    let hot = resp.hovered() && ui.is_enabled();
    if hot || on { ui.painter().rect_filled(r, 7.0, if hot { t.hover } else { t.raised }); }
    let c = if ui.is_enabled() { t.text } else { t.dim.gamma_multiply(0.6) };
    let mut x = r.left() + 10.0;
    if let Some(i) = icon { i.live(ui.painter(), &resp, pos2(x + 7.0, r.center().y), 16.0, on, c); x += 24.0; }
    ui.painter().galley(pos2(x, r.center().y - g.size().y * 0.5), g, c);
    if let Some(k) = k { ui.painter().galley(pos2(r.right() - 10.0 - k.size().x, r.center().y - k.size().y * 0.5), k, t.dim); }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    resp
}

/// One of a few choices, side by side.
pub fn pick<T: PartialEq + Copy>(ui: &mut Ui, now: &mut T, all: &[(T, &str)], width: f32) -> bool {
    let t = theme();
    let (r, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    ui.painter().rect_filled(r, 8.0, t.raised);
    let w = (r.width() - 4.0) / all.len() as f32;
    let mut hit = false;
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let at = all.iter().position(|a| a.0 == *now);
    if let Some(i) = at {
        let x = ui.ctx().animate_value_with_time(id.with("x"), i as f32, 0.13);
        ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(2.0 + x * w, 2.0), vec2(w, r.height() - 4.0)), 6.5, t.on);
    }
    for (i, (v, name)) in all.iter().enumerate() {
        let c = Rect::from_min_size(r.min + vec2(2.0 + i as f32 * w, 0.0), vec2(w, r.height()));
        let resp = ui.interact(c, id.with(i), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, Some(i) == at, *name));
        let col = if Some(i) == at { t.on_text } else if resp.hovered() { t.text } else { t.dim };
        ui.painter().with_clip_rect(c).text(c.center(), Align2::CENTER_CENTER, name, if Some(i) == at { bold(12.0) } else { font(12.0) }, col);
        if resp.clicked() && *now != *v { *now = *v; hit = true; }
    }
    hit
}

/// Puts something in a place of its own, without moving what comes after it.
pub fn put(ui: &mut Ui, r: Rect, w: impl egui::Widget) -> Response { let mut u = ui.new_child(egui::UiBuilder::new().id_salt(("put", r.left() as i32)).max_rect(r).layout(egui::Layout::centered_and_justified(egui::Direction::TopDown))); u.add(w) }
pub fn percent(v: f32) -> String { format!("{:.0}%", v * 100.0) }

pub fn toggle(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let t = theme();
    let (r, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    if resp.clicked() { *on = !*on; resp.mark_changed(); }
    let k = ease(ui.ctx(), resp.id, *on, 0.18);
    let s = Rect::from_center_size(pos2(r.right() - 16.0, r.center().y), vec2(30.0, 18.0));
    ui.painter().rect_filled(s, 9.0, mix(t.hover, t.on, k));
    ui.painter().circle_filled(pos2(s.left() + 9.0 + k * 12.0, s.center().y), 6.5, mix(t.dim, t.on_text, k));
    ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, name, font(13.0), if ui.is_enabled() { t.text } else { t.dim });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, name));
    resp
}

pub fn title(ui: &mut Ui, text: &str) { ui.label(egui::RichText::new(text).font(bold(13.0)).color(theme().text)); }
pub fn note(ui: &mut Ui, text: &str) { ui.label(egui::RichText::new(text).font(font(12.0)).color(theme().dim)); }
pub fn rule(ui: &mut Ui) { let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover()); ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, theme().line)); }

/// A floating part of the window.
pub fn card() -> egui::Frame { let t = theme(); egui::Frame::new().fill(t.panel).corner_radius(CornerRadius::same(14)).stroke(Stroke::new(1.0, t.line)).inner_margin(6).shadow(shadow()) }

pub fn popup<R>(from: &Response, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> { popup_at(from, width, egui::RectAlign::BOTTOM_START, add) }
pub fn popup_at<R>(from: &Response, width: f32, align: egui::RectAlign, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    egui::Popup::from_toggle_button_response(from).align(align).gap(8.0).width(width).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).frame(card().inner_margin(10)).show(|ui| { ui.set_width(width); add(ui) }).map(|r| r.inner)
}


thread_local!(static HINT: std::cell::RefCell<(String, u64)> = const { std::cell::RefCell::new((String::new(), 0)) });
/// What the line at the bottom of the window says about the thing under the pointer. The first line is its name.
pub fn hint(r: &Response, text: &str) { if (r.hovered() || r.dragged()) && !text.is_empty() { say(&r.ctx, text); } }
pub fn say(ctx: &egui::Context, text: &str) { let f = ctx.cumulative_frame_nr(); HINT.with_borrow_mut(|h| { if h.0 != text { h.0 = text.into(); } h.1 = f; }); }
pub fn hinted(ctx: &egui::Context) -> Option<String> { let f = ctx.cumulative_frame_nr(); HINT.with_borrow(|h| (h.1 + 1 >= f && !h.0.is_empty()).then(|| h.0.clone())) }

pub struct Dial<'a> { pub name: &'a str, pub help: &'a str, /// Where a double click puts it.
    pub def: f32, pub show: &'a str, /// Where a curve holds it right now.
    pub live: Option<f32>, pub size: f32, pub color: Color32, /// The ring starts in the middle.
    pub both: bool, /// Steps between the ends, 0 when it glides.
    pub steps: u32, pub label: bool }
impl Default for Dial<'_> { fn default() -> Self { Dial { name: "", help: "", def: 0.0, show: "", live: None, size: 34.0, color: theme().text, both: false, steps: 0, label: true } } }
/// How wide a knob or switch with this name under it has to be.
pub fn label_w(ui: &Ui, name: &str) -> f32 { ui.painter().layout_no_wrap(name.into(), font(11.0), Color32::WHITE).size().x.clamp(46.0, 110.0) + 6.0 }
/// A knob. `k` runs from 0 to 1. Pull up and down, Shift for fine steps, a double click puts it back.
pub fn dial(ui: &mut Ui, k: &mut f32, o: Dial<'_>) -> Response {
    let t = theme(); let w = if o.label { o.size.max(label_w(ui, o.name)) } else { o.size }; let h = o.size + if o.label { 27.0 } else { 0.0 };
    let (r, mut resp) = ui.allocate_exact_size(vec2(w, h), Sense::click_and_drag());
    let c = pos2(r.center().x, r.top() + o.size * 0.5); let raw = resp.id.with("raw");
    if resp.drag_started() { ui.data_mut(|d| d.insert_temp(raw, *k)); }
    let set = |k: &mut f32, v: f32, resp: &mut Response| { let v = v.clamp(0.0, 1.0); let v = if o.steps > 0 { (v * o.steps as f32).round() / o.steps as f32 } else { v }; if (v - *k).abs() > 1e-7 { *k = v; resp.mark_changed(); } };
    if resp.dragged_by(egui::PointerButton::Primary) {
        let d = ui.input(|i| { let d = i.pointer.delta(); (d.x * 0.35 - d.y) * if i.modifiers.shift { 0.0007 } else { 0.0055 } });
        let v = ui.data(|d| d.get_temp::<f32>(raw)).unwrap_or(*k) + d; let v = v.clamp(-0.05, 1.05); ui.data_mut(|d| d.insert_temp(raw, v)); set(k, v, &mut resp);
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    if resp.double_clicked() { set(k, o.def, &mut resp); }
    if resp.hovered() { let d = ui.input(|i| if i.modifiers.command { 0.0 } else { i.smooth_scroll_delta().y }); if d != 0.0 { if o.steps > 0 { let id = resp.id.with("wheel"); let a = ui.data(|x| x.get_temp::<f32>(id)).unwrap_or(0.0) + d; let n = (a / 24.0).trunc(); ui.data_mut(|x| x.insert_temp(id, a - n * 24.0)); set(k, *k + n / o.steps as f32, &mut resp); } else { let f = if ui.input(|i| i.modifiers.shift) { 0.00015 } else { 0.0009 }; set(k, *k + d * f, &mut resp); } ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO); } }
    let hot = ease(ui.ctx(), resp.id.with("h"), (resp.hovered() || resp.dragged()) && ui.is_enabled(), 0.12);
    let p = ui.painter(); let on = ui.is_enabled(); let dim = |c: Color32| if on { c } else { c.gamma_multiply(0.4) };
    let rad = o.size * 0.5 - 2.0; let (a0, a1) = (std::f32::consts::PI * 0.75, std::f32::consts::PI * 2.25); let ang = |k: f32| a0 + (a1 - a0) * k;
    let arc = |from: f32, to: f32, rad: f32, s: Stroke| { let n = ((to - from).abs() * 32.0).ceil().max(1.0) as usize; let pts: Vec<_> = (0..=n).map(|i| { let a = ang(from + (to - from) * i as f32 / n as f32); c + vec2(a.cos(), a.sin()) * rad }).collect(); p.add(egui::Shape::line(pts, s)); };
    let wide = (o.size * 0.085).max(2.2);
    arc(0.0, 1.0, rad, Stroke::new(wide, dim(if t.dark { mix(t.raised, t.hover, 0.6) } else { mix(t.line, t.dim, 0.22) })));
    let from = if o.both { 0.5 } else { 0.0 }; if (*k - from).abs() > 0.002 { arc(from, *k, rad, Stroke::new(wide, dim(o.color))); }
    p.circle_filled(c, rad - wide * 1.6, dim(if t.dark { mix(t.raised, t.hover, 0.35 + hot * 0.65) } else { mix(t.hover, t.line, 0.3 + hot * 0.7) }));
    let a = ang(*k); let v = vec2(a.cos(), a.sin()); p.line_segment([c + v * (rad * 0.28), c + v * (rad - wide * 1.6 - 2.0)], Stroke::new((o.size * 0.06).max(1.8), dim(mix(o.color, t.text, 0.55))));
    if let Some(l) = o.live { let a = ang(l.clamp(0.0, 1.0)); p.circle_filled(c + vec2(a.cos(), a.sin()) * rad, wide * 1.05, t.text); }
    if o.label { let y = r.top() + o.size + 1.0; let clip = p.with_clip_rect(r.expand2(vec2(3.0, 2.0)).intersect(ui.clip_rect())); clip.text(pos2(r.center().x, y), Align2::CENTER_TOP, o.name, font(11.0), dim(mix(t.dim, t.text, hot))); clip.text(pos2(r.center().x, y + 13.0), Align2::CENTER_TOP, o.show, font(10.5), dim(mix(t.dim.gamma_multiply(0.8), t.text, hot))); }
    if resp.dragged() || resp.hovered() { say(ui.ctx(), &format!("{}: {}\n{}", o.name, o.show, o.help)); }
    resp.widget_info(|| egui::WidgetInfo::slider(on, *k as f64, o.name)); resp
}

/// A level that is pulled up and down along a line, with what sounds beside it.
pub struct Fader<'a> { pub name: &'a str, pub show: &'a str, pub def: f32, pub live: Option<f32>, pub color: Color32, pub level: Option<(f32, f32)>, pub hot: bool }
pub fn fader(ui: &mut Ui, k: &mut f32, size: Vec2, o: Fader<'_>) -> Response {
    let t = theme(); let (r, mut resp) = ui.allocate_exact_size(size, Sense::click_and_drag()); let raw = resp.id.with("raw"); let cap = 22.0; let span = r.height() - cap;
    if resp.drag_started() { ui.data_mut(|d| d.insert_temp(raw, *k)); }
    if resp.dragged_by(egui::PointerButton::Primary) { let d = ui.input(|i| -i.pointer.delta().y / span * if i.modifiers.shift { 0.15 } else { 1.0 }); let v = ui.data(|x| x.get_temp::<f32>(raw)).unwrap_or(*k) + d; ui.data_mut(|x| x.insert_temp(raw, v)); let v = v.clamp(0.0, 1.0); if v != *k { *k = v; resp.mark_changed(); } }
    if resp.double_clicked() { *k = o.def; resp.mark_changed(); }
    if resp.hovered() { let d = ui.input(|i| if i.modifiers.command || i.modifiers.shift { 0.0 } else { i.smooth_scroll_delta().y }); if d != 0.0 { *k = (*k + d * 0.0007).clamp(0.0, 1.0); resp.mark_changed(); ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO); } }
    let p = ui.painter(); let x = r.left() + 11.0; let y = |k: f32| r.bottom() - cap * 0.5 - k * span; let hot = ease(ui.ctx(), resp.id.with("h"), resp.hovered() || resp.dragged(), 0.12);
    p.rect_filled(Rect::from_min_max(pos2(x - 2.0, r.top() + cap * 0.5), pos2(x + 2.0, r.bottom() - cap * 0.5)), 2.0, t.raised);
    p.rect_filled(Rect::from_min_max(pos2(x - 2.0, y(*k)), pos2(x + 2.0, r.bottom() - cap * 0.5)), 2.0, o.color.gamma_multiply(0.75));
    p.hline(x - 7.0..=x + 7.0, y(o.def), Stroke::new(1.0, t.dim.gamma_multiply(0.5)));
    if let Some(l) = o.level { let m = Rect::from_min_max(pos2(r.left() + 25.0, r.top() + 3.0), pos2(r.right(), r.bottom() - 3.0)); meter(p, m, l, o.hot); }
    if let Some(l) = o.live { p.circle_filled(pos2(x, y(l)), 3.5, t.text); }
    let c = Rect::from_center_size(pos2(x, y(*k)), vec2(20.0, cap)); p.rect_filled(c.translate(vec2(0.0, 1.5)), 5.0, Color32::from_black_alpha(60)); p.rect_filled(c, 5.0, mix(if t.dark { t.hover } else { t.panel }, if t.dark { Color32::from_gray(92) } else { Color32::WHITE }, 0.25 + hot * 0.75)); p.hline(c.left() + 4.0..=c.right() - 4.0, c.center().y, Stroke::new(1.6, t.text));
    if resp.hovered() || resp.dragged() { say(ui.ctx(), &format!("{}: {}", o.name, o.show)); }
    resp.widget_info(|| egui::WidgetInfo::slider(true, *k as f64, o.name)); resp
}
/// Decibels on the same line as the fader: 0 dB is where the fader rests.
pub fn meter(p: &egui::Painter, r: Rect, l: (f32, f32), hot: bool) {
    let t = theme(); let w = (r.width() - 2.0) * 0.5; let k = |v: f32| ((20.0 * v.max(1e-5).log10() + 60.0) / 66.0).clamp(0.0, 1.0);
    for (i, v) in [l.0, l.1].into_iter().enumerate() { let b = Rect::from_min_size(pos2(r.left() + i as f32 * (w + 2.0), r.top()), vec2(w, r.height())); p.rect_filled(b, 2.0, t.raised); let h = k(v) * r.height(); if h > 0.5 { let part = |a: f32, z: f32, c: Color32| { let (a, z) = (a * r.height(), (z * r.height()).min(h)); if z > a { p.rect_filled(Rect::from_min_max(pos2(b.left(), b.bottom() - z), pos2(b.right(), b.bottom() - a)), 1.5, c); } }; part(0.0, 0.727, t.good); part(0.727, 0.909, Color32::from_rgb(226, 190, 92)); part(0.909, 1.0, t.bad); } }
    if hot { p.rect_filled(Rect::from_min_size(r.min, vec2(r.width(), 3.0)), 1.0, t.bad); }
}

/// A number to pull up and down, or to type after a double click.
pub fn num(ui: &mut Ui, v: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64, digits: usize, size: Vec2, text: f32, tip: &str) -> Response {
    let t = theme(); let (r, mut resp) = ui.allocate_exact_size(size, Sense::click_and_drag()); let edit = resp.id.with("text"); let raw = resp.id.with("raw");
    if let Some(mut s) = ui.data(|d| d.get_temp::<String>(edit)) {
        ui.painter().rect_filled(r, 7.0, t.raised); let e = put(ui, r.shrink2(vec2(5.0, 2.0)), egui::TextEdit::singleline(&mut s).frame(egui::Frame::NONE).font(bold(text)).align(egui::Align2::CENTER_CENTER)); if !e.has_focus() && !e.lost_focus() { e.request_focus(); }
        if e.lost_focus() { if let Ok(x) = s.trim().replace(',', ".").parse::<f64>() && x.is_finite() && !ui.input(|i| i.key_pressed(egui::Key::Escape)) { *v = x.clamp(*range.start(), *range.end()); resp.mark_changed(); } ui.data_mut(|d| d.remove::<String>(edit)); } else { ui.data_mut(|d| d.insert_temp(edit, s)); } return resp;
    }
    if resp.double_clicked() { ui.data_mut(|d| d.insert_temp(edit, format!("{:.*}", digits, *v))); }
    if resp.drag_started() { ui.data_mut(|d| d.insert_temp(raw, *v)); }
    if resp.dragged() { let d = ui.input(|i| -i.pointer.delta().y as f64 * step * if i.modifiers.shift { 0.02 } else { 0.2 }); let x = (ui.data(|x| x.get_temp::<f64>(raw)).unwrap_or(*v) + d).clamp(*range.start(), *range.end()); ui.data_mut(|q| q.insert_temp(raw, x)); let q = if ui.input(|i| i.modifiers.shift) { 10f64.powi(-(digits as i32)) } else { step }; let x = ((x / q).round() * q).clamp(*range.start(), *range.end()); if (x - *v).abs() > 1e-9 { *v = x; resp.mark_changed(); } ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical); }
    if resp.hovered() { let d = ui.input(|i| i.smooth_scroll_delta().y); if d != 0.0 { let id = resp.id.with("wheel"); let a = ui.data(|x| x.get_temp::<f32>(id)).unwrap_or(0.0) + d; let n = (a / 24.0).trunc(); ui.data_mut(|x| x.insert_temp(id, a - n * 24.0)); if n != 0.0 { *v = (*v + n as f64 * step).clamp(*range.start(), *range.end()); resp.mark_changed(); } ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO); } }
    let h = ease(ui.ctx(), resp.id.with("h"), resp.hovered() || resp.dragged(), 0.12); ui.painter().rect_filled(r, 7.0, mix(t.raised, t.hover, h)); ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("{:.*}", digits, *v), bold(text), t.text); hint(&resp, tip);
    resp.widget_info(|| egui::WidgetInfo::slider(true, *v, tip.split('\n').next().unwrap_or(tip))); resp
}
/// A single visual line that elides long names instead of wrapping or slicing glyphs.
pub fn one_line(p: &egui::Painter, text: String, f: egui::FontId, c: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let text = if text.contains(['\n', '\r']) { text.replace(['\n', '\r'], " ") } else { text };
    let mut job = egui::text::LayoutJob::simple_singleline(text, f, c);
    job.wrap.max_width = width.max(0.0); job.wrap.max_rows = 1; job.wrap.break_anywhere = true;
    p.layout_job(job)
}
/// A name that turns into a field after a double click. True when it was changed.
pub fn rename(ui: &mut Ui, r: Rect, name: &mut String, f: egui::FontId, c: Color32, id: egui::Id) -> bool {
    let Some(mut s) = ui.data(|d| d.get_temp::<String>(id)) else { let g = one_line(ui.painter(), name.clone(), f, c, r.width()); let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect())); p.galley(pos2(r.left(), r.center().y - g.size().y * 0.5), g, c); return false };
    ui.painter().rect_filled(r.expand2(vec2(4.0, 1.0)), 5.0, theme().raised); let e = ui.put(r, egui::TextEdit::singleline(&mut s).frame(egui::Frame::NONE).font(f).margin(egui::Margin::ZERO).id(id.with("field")).desired_width(r.width())); if !e.has_focus() && !e.lost_focus() { e.request_focus(); }
    if e.lost_focus() { ui.data_mut(|d| d.remove::<String>(id)); let s = s.trim().to_string(); if !s.is_empty() && s != *name && !ui.input(|i| i.key_pressed(egui::Key::Escape)) { *name = s; return true; } } else { ui.data_mut(|d| d.insert_temp(id, s)); } false
}
pub fn rename_start(ctx: &egui::Context, id: egui::Id, name: &str) { ctx.data_mut(|d| d.insert_temp(id, name.to_string())); }
/// A place for typing.
pub fn field(ui: &mut Ui, s: &mut String, ghost: &str, width: f32, icon: Option<Icon>) -> Response {
    let t = theme(); let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover()); let id = ui.next_auto_id(); ui.painter().rect_filled(r, 9.0, t.raised); let mut x = r; x.min.x += 10.0; x.max.x -= 8.0; if let Some(i) = icon { i.paint(ui.painter(), pos2(r.left() + 16.0, r.center().y), 14.0, false, t.dim); x.min.x += 18.0; }
    let mut u = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(x).layout(egui::Layout::left_to_right(egui::Align::Center))); u.add(egui::TextEdit::singleline(s).frame(egui::Frame::NONE).vertical_align(egui::Align::Center).min_size(vec2(0.0, 30.0)).hint_text(egui::RichText::new(ghost).color(t.dim.gamma_multiply(0.8))).font(font(13.0)).desired_width(x.width()))
}
/// A round switch with a letter or a sign, for mute, solo and the like.
pub fn lamp(ui: &mut Ui, on: bool, text: &str, color: Color32, size: Vec2, tip: &str) -> Response {
    let t = theme(); let (r, resp) = ui.allocate_exact_size(size, Sense::click()); let k = ease(ui.ctx(), resp.id.with("on"), on, 0.14); let h = ease(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    ui.painter().rect_filled(r, 5.0, mix(mix(t.raised, t.hover, h), color, k)); ui.painter().text(r.center(), Align2::CENTER_CENTER, text, bold(size.y * 0.58), mix(t.dim, ink(), k)); named(resp, tip)
}
/// A button that opens a list.
pub fn drop_button(ui: &mut Ui, icon: Option<Icon>, text: &str, tip: &str) -> Response { drop_button_limit(ui, icon, text, tip, f32::INFINITY) }
/// Constrain a dropdown's total width; an elided label remains available in its tooltip.
pub fn drop_button_limit(ui: &mut Ui, icon: Option<Icon>, text: &str, tip: &str, width: f32) -> Response {
    drop_button_width(ui, icon, text, tip, width, false)
}
pub fn drop_button_fixed(ui: &mut Ui, icon: Option<Icon>, text: &str, tip: &str, width: f32) -> Response {
    drop_button_width(ui, icon, text, tip, width, true)
}
fn drop_button_width(ui: &mut Ui, icon: Option<Icon>, text: &str, tip: &str, width: f32, fixed: bool) -> Response {
    let t = theme(); let iw = if icon.is_some() { 20.0 } else { 0.0 }; let max_text = (width - iw - 34.0).max(12.0);
    let g = one_line(ui.painter(), text.into(), font(12.5), t.text, max_text);
    let (r, resp) = ui.allocate_exact_size(vec2(if fixed { width } else { g.size().x + iw + 34.0 }, 28.0), Sense::click()); let h = ease(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    ui.painter().rect_filled(r, 8.0, mix(t.raised, t.hover, h)); if let Some(i) = icon { i.live(ui.painter(), &resp, pos2(r.left() + 16.0, r.center().y), 14.0, false, t.dim); }
    let elided = g.elided; ui.painter().with_clip_rect(r).galley(pos2(r.left() + 9.0 + iw, r.center().y - g.size().y * 0.5), g, t.text); super::icons::DOWN.paint(ui.painter(), pos2(r.right() - 13.0, r.center().y), 12.0, false, t.dim);
    if elided { named(resp, &format!("{tip}\n{text}")) } else { named(resp, tip) }
}

/// A fixed-width choice list in a separate foreground layer. Never contributes
/// to the layout of its anchor, even when there is not enough space below it.
pub fn choice_popup<T: Copy + PartialEq>(from: &Response, selected: T, choices: &[(T, &str)]) -> Option<T> {
    let ctx = &from.ctx;
    let id = egui::Popup::default_response_id(from);
    if !from.enabled() || !from.interact_rect.is_positive() {
        egui::Popup::close_id(ctx, id);
        return None;
    }
    let was_open = egui::Popup::is_id_open(ctx, id);
    let arrow_open = !was_open && from.has_focus() && ctx.input_mut(|i| {
        i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
    });
    if !was_open && !from.clicked() && !arrow_open { return None; }
    if (from.clicked() && !was_open) || arrow_open {
        ctx.data_mut(|d| d.insert_temp(id.with("focus"), true));
    }
    let (align, width, height) = choice_geometry(ctx.content_rect(), from.rect, choices.len());
    let mut popup = egui::Popup::from_toggle_button_response(from)
        .kind(egui::PopupKind::Menu).align(align).align_alternatives(&[]).gap(4.0)
        .width(width).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).frame(card());
    if arrow_open { popup = popup.open_memory(Some(egui::SetOpenCommand::Bool(true))); }
    let escape = was_open && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let response = popup.show(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 1.0;
        let focus = !ui.is_sizing_pass() && ui.data_mut(|d| d.remove_temp::<bool>(id.with("focus"))).unwrap_or(false);
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            let mut picked = None;
            let t = theme();
            for &(value, text) in choices {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                let on = value == selected;
                if focus && on { resp.request_focus(); }
                if resp.gained_focus() { resp.scroll_to_me(None); }
                if resp.hovered() || resp.has_focus() || on {
                    ui.painter().rect_filled(r, 7.0, if resp.hovered() || resp.has_focus() { t.hover } else { t.raised });
                }
                let g = one_line(ui.painter(), text.into(), font(13.0), t.text, (r.width() - 20.0).max(0.0));
                ui.painter().with_clip_rect(r.intersect(ui.clip_rect())).galley(pos2(r.left() + 10.0, r.center().y - g.size().y * 0.5), g, t.text);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, text));
                if resp.clicked() { picked = Some(value); ui.close(); }
            }
            picked
        }).inner
    });
    if let Some(r) = &response {
        if from.layer_id.order == r.response.layer_id.order { ctx.set_sublayer(from.layer_id, r.response.layer_id); }
    }
    let picked = response.and_then(|r| r.inner);
    if escape || picked.is_some() { from.request_focus(); }
    picked
}

fn choice_geometry(view: Rect, anchor: Rect, count: usize) -> (egui::RectAlign, f32, f32) {
    // Frame: six-point margins plus one-point stroke each side.
    let width = (anchor.width().min(view.width() - 8.0) - 14.0).max(1.0);
    let content = (count as f32 * 31.0 - 1.0).max(0.0);
    let below = (view.bottom() - anchor.bottom() - 20.0).max(0.0);
    let above = (anchor.top() - view.top() - 20.0).max(0.0);
    let down = below >= content || below >= above;
    (if down { egui::RectAlign::BOTTOM_START } else { egui::RectAlign::TOP_START }, width,
        content.min(if down { below } else { above }).max(1.0))
}

#[cfg(test)]
mod choice_tests {
    use super::*;
    #[test]
    fn chooser_open_close_preserves_parent_geometry() {
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx, true);
        let surface = Rect::from_min_size(pos2(0.0, 0.0), vec2(850.0, 500.0));
        let frame = |open: Option<bool>| {
            let mut bounds = [Rect::NOTHING; 3];
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(surface), ..Default::default() }, |root| {
                let ctx = root.ctx();
                let area = egui::Area::new(egui::Id::unique("chooser-regression-dialog"))
                    .order(egui::Order::Foreground).fixed_pos(pos2(100.0, 110.0)).fade_in(false)
                    .show(ctx, |ui| {
                        ui.set_width(340.0);
                        let (_, trigger) = ui.allocate_exact_size(vec2(300.0, 28.0), Sense::click());
                        bounds[0] = trigger.rect;
                        let id = egui::Popup::default_response_id(&trigger);
                        match open {
                            Some(true) => egui::Popup::open_id(ctx, id),
                            Some(false) => egui::Popup::close_id(ctx, id),
                            None => {}
                        }
                        choice_popup(&trigger, 0, &[(0, "Codex"), (1, "Claude"), (2, "Cursor"), (3, "Copilot"), (4, "Other")]);
                        let (footer, _) = ui.allocate_exact_size(vec2(300.0, 34.0), Sense::hover());
                        bounds[1] = footer;
                    });
                bounds[2] = area.response.rect;
            });
            out.textures_delta.clear(); // This geometry-only test has no renderer.
            bounds
        };
        frame(None); // native area sizing pass
        let closed = frame(None);
        frame(Some(true)); // native popup sizing pass
        let opened = frame(None);
        assert!(egui::Popup::is_any_open(&ctx));
        assert_eq!(closed, opened, "opening the chooser reflowed its parent");
        let closed_again = frame(Some(false));
        assert_eq!(closed, closed_again, "closing the chooser reflowed its parent");
    }
    #[test]
    fn chooser_flips_and_scrolls_within_viewport() {
        let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 500.0));
        let top = Rect::from_min_size(pos2(200.0, 50.0), vec2(300.0, 28.0));
        let bottom = top.translate(vec2(0.0, 380.0));
        assert_eq!(choice_geometry(view, top, 5), (egui::RectAlign::BOTTOM_START, 286.0, 154.0));
        assert_eq!(choice_geometry(view, bottom, 5), (egui::RectAlign::TOP_START, 286.0, 154.0));
        let short = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 200.0));
        let (_, w, h) = choice_geometry(short, top, 20);
        assert!(w + 14.0 <= short.width() && h + 20.0 <= short.height());
    }
}
