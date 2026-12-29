//! Everything that can be pressed.
pub mod bar;
pub mod browser;
pub mod device;
pub mod dialogs;
pub mod icons;
pub mod keys;
pub mod mixer;
pub mod mcp;
pub mod motion;
pub mod playlist;
pub mod rackview;
pub mod roll;
pub mod theme;
pub mod time;
pub mod widgets;
use crate::{i18n::{find, tr}, studio::*};
use egui::{Align2, Color32, Id, Order, Rect, Sense, Stroke, Ui, pos2, vec2};
use theme::*;
use widgets::*;

/// What the window should do, and what it looks like now.
#[derive(Default)] pub struct Win { pub maximized: bool, pub full: bool, pub focused: bool, pub min: bool, pub max: bool, pub close: bool, pub drag: bool, pub full_toggle: bool, pub resize: Option<egui::ResizeDirection>, pub title: String }
const DOCK_WIDE: f32 = 910.0;
fn dock_header_height(width: f32) -> f32 { if width < DOCK_WIDE { 70.0 } else { 38.0 } }
const FOOT: f32 = 25.0;

pub fn show(ui: &mut Ui, st: &mut Studio, win: &mut Win) {
    let ctx = ui.ctx().clone(); let full = ui.max_rect(); let t = theme(); let round = if win.maximized || win.full { 0 } else { 12 }; if st.prefs.dark != t.dark { theme::apply(&ctx, st.prefs.dark); }
    keys::hear(&ctx, st);
    ui.painter().rect_filled(full, egui::CornerRadius::same(round), t.panel);
    let child = |ui: &mut Ui, id: &str, r: Rect| { let mut u = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(r)); u.set_clip_rect(r.intersect(ui.clip_rect())); u };
    let bar_height = bar::height(full.width()); { let mut u = child(ui, "bar", Rect::from_min_size(full.min, vec2(full.width(), bar_height))); bar::show(&mut u, st, win); }
    let foot = Rect::from_min_max(pos2(full.left(), full.bottom() - FOOT), full.max); let mut mid = Rect::from_min_max(pos2(full.left(), full.top() + bar_height), pos2(full.right(), foot.top()));
    // The browser at the left, as wide as it was left.
    let k = motion::ease(&ctx, Id::unique("browser-k"), st.prefs.browser, 0.2); if k > 0.0 { let w = st.prefs.browser_w; let r = Rect::from_min_size(pos2(mid.left() - w * (1.0 - k), mid.top()), vec2(w, mid.height())); { let mut u = child(ui, "browser", r); browser::show(&mut u, st); } let s = ui.interact(Rect::from_min_max(pos2(r.right() - 3.0, r.top()), pos2(r.right() + 3.0, r.bottom())), Id::unique("browser-edge"), Sense::drag()); if s.dragged() { st.prefs.browser_w = (st.prefs.browser_w + s.drag_delta().x).clamp(190.0, 420.0); } if s.hovered() || s.dragged() { ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal); } mid.min.x = r.right(); }
    ui.painter().rect_filled(mid, 0.0, t.table);
    let (list, dock) = (st.prefs.show_list, st.prefs.show_dock); let share = ctx.animate_value_with_time(Id::unique("dock-k"), if !dock { 0.0 } else if !list { 1.0 } else { st.prefs.dock_h }, if ctx.input(|i| i.pointer.any_down()) || motion::calm() { 0.0 } else { 0.18 });
    let dock_head_h = dock_header_height(mid.width());
    let split = mid.bottom() - mid.height() * share;
    // Keep a usable piano grid even when the dock is dragged toward its minimum.
    let split = if list && dock && mid.height() >= 110.0 + dock_head_h + 128.0 {
        split.clamp(mid.top() + 110.0, mid.bottom() - dock_head_h - 128.0)
    } else { split };
    let top = Rect::from_min_max(mid.min, pos2(mid.right(), split)); let low = Rect::from_min_max(pos2(mid.left(), split), mid.max);
    if top.height() > 40.0 { let mut u = child(ui, "list", top); playlist::show(&mut u, st); }
    if low.height() > 40.0 { let mut u = child(ui, "dock", low); u.painter().rect_filled(low, 0.0, t.table); let head = Rect::from_min_size(low.min, vec2(low.width(), dock_head_h.min(low.height()))); let body = Rect::from_min_max(pos2(low.left(), head.bottom()), low.max); u.painter().rect_filled(head, 0.0, t.panel); u.painter().hline(low.x_range(), low.top(), Stroke::new(1.0, t.line)); { let mut h = child(&mut u, "dock-head", head.shrink2(vec2(8.0, 0.0))); dock_head(&mut h, st); } if body.height() >= if st.prefs.dock == Dock::Roll { 90.0 } else { 16.0 } { let mut b = child(&mut u, "dock-body", body); match st.prefs.dock { Dock::Rack => rackview::show(&mut b, st), Dock::Roll => roll::show(&mut b, st), Dock::Mixer => mixer::show(&mut b, st) } } }
    if list && dock { let s = ui.interact(Rect::from_min_max(pos2(mid.left(), split - 4.0), pos2(mid.right(), split + 4.0)), Id::unique("split"), Sense::click_and_drag()); if s.dragged() && let Some(p) = s.interact_pointer_pos() { st.prefs.dock_h = ((mid.bottom() - p.y) / mid.height()).clamp(0.18, 0.82); } if s.double_clicked() { st.prefs.dock_h = 0.5; } if s.hovered() || s.dragged() { ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical); ui.painter().hline(mid.x_range(), split, Stroke::new(2.0, t.dim)); } }
    { let mut u = child(ui, "foot", foot); foot_line(&mut u, st, round); }
    device::panels(&ctx, st, mid); toasts(&ctx, st, mid); dialogs::show(&ctx, st, win, full); carry(&ctx, st, full); drops(&ctx, st, full);
    if !win.maximized && !win.full { ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("edge"))).rect_stroke(full, 12.0, Stroke::new(1.0, t.line), egui::StrokeKind::Inside); edges(&ctx, full, win); }
}
/// Takes hold of the window's edge, since the app draws its own frame.
fn edges(ctx: &egui::Context, full: Rect, win: &mut Win) {
    use egui::{CursorIcon as C, ResizeDirection as D}; let Some(p) = ctx.input(|i| i.pointer.latest_pos()) else { return }; if ctx.input(|i| i.pointer.any_down() && !i.pointer.any_pressed()) { return; } let e = 5.0; let c = 14.0; if !full.contains(p) { return; }
    let (l, r, t, b) = (p.x < full.left() + e, p.x > full.right() - e, p.y < full.top() + e, p.y > full.bottom() - e); if !(l || r || t || b) { return; } let (nl, nr, nt, nb) = (p.x < full.left() + c, p.x > full.right() - c, p.y < full.top() + c, p.y > full.bottom() - c);
    let (d, cur) = if nl && nt { (D::NorthWest, C::ResizeNwSe) } else if nr && nb { (D::SouthEast, C::ResizeNwSe) } else if nr && nt { (D::NorthEast, C::ResizeNeSw) } else if nl && nb { (D::SouthWest, C::ResizeNeSw) } else if l { (D::West, C::ResizeHorizontal) } else if r { (D::East, C::ResizeHorizontal) } else if t { (D::North, C::ResizeVertical) } else { (D::South, C::ResizeVertical) };
    ctx.set_cursor_icon(cur); if ctx.input(|i| i.pointer.primary_pressed()) { win.resize = Some(d); }
}
fn dock_head(ui: &mut Ui, st: &mut Studio) {
    let r = ui.max_rect(); let compact = r.width() < DOCK_WIDE - 16.0;
    let first = if compact { Rect::from_min_max(r.min, pos2(r.right(), r.top() + 34.0)) } else { r };
    let tabs = |ui: &mut Ui, st: &mut Studio| {
        let mut d = st.prefs.dock; if pick(ui, &mut d, &[(Dock::Rack, tr("Rack")), (Dock::Roll, tr("Piano roll")), (Dock::Mixer, tr("Mixer"))], 270.0) { st.prefs.dock = d; }
    };
    let tools = |ui: &mut Ui, st: &mut Studio| match st.prefs.dock { Dock::Rack => rackview::head(ui, st), Dock::Roll => roll::head(ui, st), Dock::Mixer => mixer::head(ui, st) };
    let build = |ui: &mut Ui, id: &str, rect: Rect, rtl: bool| {
        let align = egui::Align::Center; let layout = if rtl { egui::Layout::right_to_left(align) } else { egui::Layout::left_to_right(align) };
        let mut u = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect).layout(layout)); u.set_clip_rect(rect.intersect(ui.clip_rect())); u.spacing_mut().item_spacing.x = if rtl { 2.0 } else { 4.0 }; u
    };
    {
        let mut u = build(ui, "dock-tabs", Rect::from_min_max(first.min, pos2(first.right() - 58.0, first.bottom())), false);
        tabs(&mut u, st); if !compact { u.add_space(6.0); tools(&mut u, st); }
    }
    {
        let mut u = build(ui, "dock-window", Rect::from_min_max(pos2(first.right() - 54.0, first.top()), first.max), true);
        if small(&mut u, icons::DOWN, false, tr("Close this part")).clicked() { st.prefs.show_dock = false; st.prefs.show_list = true; }
        let big = !st.prefs.show_list; if small(&mut u, icons::EXPAND, big, tr("Fill the window with it")).clicked() { st.prefs.show_list = big; }
    }
    if compact {
        let second = Rect::from_min_max(pos2(r.left(), first.bottom()), r.max);
        ui.painter().hline(r.x_range(), first.bottom(), Stroke::new(1.0, theme().line));
        let mut u = build(ui, "dock-tools", second, false); tools(&mut u, st);
    }
}
/// What the pointer is over, in words.
fn foot_line(ui: &mut Ui, st: &mut Studio, round: u8) {
    let t = theme(); let r = ui.max_rect(); let p = ui.painter(); p.rect_filled(r, egui::CornerRadius { sw: round, se: round, ..Default::default() }, t.panel); p.hline(r.x_range(), r.top(), Stroke::new(1.0, t.line));
    let right = { let s = st.status(); let mut v = vec![]; if let Some((i, n, name)) = &st.scanning { v.push(format!("{} {i}/{n} {name}", tr("Looking for plugins"))); } if !s.system.is_empty() { v.push(format!("{} {} · {:.1} ms", s.system, if s.frames > 0 { s.frames } else { st.prefs.frames }, st.delay_ms())); } else { v.push(tr("No sound output").into()); } v.join("   ") };
    let g = p.layout_no_wrap(right, font(11.5), t.dim); let x = r.right() - 12.0 - g.size().x; p.galley(pos2(x, r.center().y - g.size().y * 0.5), g, t.dim);
    let h = hinted(ui.ctx()); let k = motion::ease(ui.ctx(), Id::unique("hint-k"), h.is_some(), 0.15); if let Some(h) = h { ui.data_mut(|d| d.insert_temp(Id::unique("hint-last"), h)); } let Some(h) = ui.data(|d| d.get_temp::<String>(Id::unique("hint-last"))) else { return }; if k <= 0.0 { return; }
    let clip = Rect::from_min_max(r.min, pos2(x - 16.0, r.bottom())); let p = p.with_clip_rect(clip); let (a, b) = h.split_once('\n').unwrap_or((&h, "")); let g = p.layout_no_wrap(a.into(), bold(12.0), t.text.gamma_multiply(k)); let w = g.size().x; p.galley(pos2(r.left() + 12.0, r.center().y - g.size().y * 0.5), g, t.text); if !b.is_empty() { p.text(pos2(r.left() + 24.0 + w, r.center().y), Align2::LEFT_CENTER, b.replace('\n', "  "), font(12.0), t.dim.gamma_multiply(k)); }
}
fn toasts(ctx: &egui::Context, st: &mut Studio, area: Rect) {
    let t = theme(); let mut act: Option<Act> = None; let mut y = area.bottom() - 18.0; let mid = area.center().x; let long = |b: &Toast| if b.bad || b.act.is_some() { 7.0 } else { 3.4 };
    for (i, j) in st.jobs.iter().enumerate() { let done = j.done.load(std::sync::atomic::Ordering::Relaxed) as f32 / 100.0; egui::Area::new(Id::unique(("job", i))).order(Order::Tooltip).pivot(Align2::CENTER_BOTTOM).fixed_pos(pos2(mid, y)).show(ctx, |ui| { card().inner_margin(12).show(ui, |ui| { ui.set_width(260.0); ui.horizontal(|ui| { ui.label(format!("{} {:.0}%", find(j.what), done * 100.0)); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if small(ui, icons::X, false, tr("Stop")).clicked() { j.stop.store(true, std::sync::atomic::Ordering::Relaxed); }); }); let (r, _) = ui.allocate_exact_size(vec2(260.0, 4.0), Sense::hover()); ui.painter().rect_filled(r, 2.0, t.raised); let k = ctx.animate_value_with_time(Id::unique("job-k"), done.max(0.03), 0.2); ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * k, 4.0)), 2.0, t.on); }); }); y -= 72.0; }
    for (i, b) in st.toasts.iter().enumerate().rev() { let age = b.born.elapsed().as_secs_f32(); let a = (age / 0.22).min(1.0); let a = 1.0 - (1.0 - a).powi(3); let o = ((long(b) - age) / 0.25).clamp(0.0, 1.0); if a < 1.0 || o < 1.0 { ctx.request_repaint(); }
        let r = egui::Area::new(Id::unique(("toast", i))).order(Order::Tooltip).pivot(Align2::CENTER_BOTTOM).fixed_pos(pos2(mid, y + 14.0 * (1.0 - a))).show(ctx, |ui| { ui.set_opacity(a * o); egui::Frame::new().fill(t.on).corner_radius(18).inner_margin(egui::Margin { left: 14, right: if b.act.is_some() { 6 } else { 16 }, top: 0, bottom: 0 }).shadow(shadow()).show(ui, |ui| { ui.set_height(36.0); ui.horizontal_centered(|ui| { let (r, _) = ui.allocate_exact_size(vec2(16.0, 36.0), Sense::hover()); if b.bad { icons::WARNING } else { icons::CHECK }.paint(ui.painter(), r.center(), 15.0, true, t.on_text); ui.add(egui::Label::new(egui::RichText::new(&b.text).font(font(13.0)).color(t.on_text)).wrap_mode(egui::TextWrapMode::Extend)); if let Some((name, a)) = &b.act { let g = ui.painter().layout_no_wrap(tr(name).into(), bold(12.5), t.on_text); let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 22.0, 26.0), Sense::click()); ui.painter().rect_filled(r, 13.0, t.on_text.gamma_multiply(if resp.hovered() { 0.2 } else { 0.1 })); ui.painter().galley(r.center() - g.size() * 0.5, g, t.on_text); if resp.clicked() { act = Some(a.clone()); } } }); }); }).response.rect; y -= (r.height() + 8.0) * a; }
    st.toasts.retain(|b| b.born.elapsed().as_secs_f32() < long(b)); if let Some(a) = act { st.act(a); }
}
/// What is being carried follows the pointer.
fn carry(ctx: &egui::Context, st: &mut Studio, _: Rect) {
    let Some(c) = &st.cargo else { return }; let t = theme(); let name = match c { Cargo::File(p) => crate::files::nice(p), Cargo::Kind(k, p) => p.and_then(|p| crate::presets::all().get(p)).map(|p| find(p.name).to_string()).unwrap_or_else(|| dsp::kind(k).map_or(String::new(), |k| find(k.name).into())), Cargo::Plugin(f) => f.name.clone(), Cargo::Pattern(p) => st.song.pattern(*p).map_or(String::new(), |p| p.name.clone()), Cargo::Curve(p) => st.song.curve(*p).map_or(String::new(), |p| p.name.clone()), Cargo::Audio(p) => st.song.channel(*p).map_or(String::new(), |p| p.name.clone()) };
    if let Some(p) = ctx.input(|i| i.pointer.latest_pos()) { let q = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("cargo"))); let g = q.layout_no_wrap(name, bold(12.5), t.on_text); let r = Rect::from_min_size(p + vec2(14.0, 10.0), g.size() + vec2(20.0, 12.0)); q.add(shadow().as_shape(r, 9.0)); q.rect_filled(r, 9.0, t.on); q.galley(r.min + vec2(10.0, 6.0), g, t.on_text); }
    if ctx.input(|i| !i.pointer.any_down() && !i.pointer.any_released()) { st.cargo = None; }
}
/// The place under the pointer takes what is carried. Gives it over when the hand opens.
pub fn drop_on(ui: &Ui, st: &mut Studio, r: Rect, ok: impl Fn(&Cargo) -> bool) -> Option<Cargo> { let c = st.cargo.as_ref()?; if !ok(c) || !ui.clip_rect().contains(ui.input(|i| i.pointer.latest_pos())?) || !r.contains(ui.input(|i| i.pointer.latest_pos())?) || ui.ctx().layer_id_at(ui.input(|i| i.pointer.latest_pos())?).is_some_and(|l| l.order > ui.layer_id().order) { return None; } ui.painter().rect_stroke(r.shrink(1.0), 6.0, Stroke::new(2.0, theme().text), egui::StrokeKind::Inside); if ui.input(|i| i.pointer.any_released()) { st.cargo.take() } else { None } }
/// Files from the desktop.
fn drops(ctx: &egui::Context, st: &mut Studio, full: Rect) {
    let (over, files) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| p.is_file()).collect::<Vec<_>>()));
    if over { let t = theme(); let p = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("drop"))); p.rect_filled(full, 12.0, t.table.gamma_multiply(0.75)); p.text(full.center(), Align2::CENTER_CENTER, tr("Drop sounds or a song"), bold(20.0), t.text); }
    let mut t = 0; for f in files { if f.extension().is_some_and(|e| e == crate::EXT) { st.act(Act::OpenAt(f)); return; } if crate::library::is_sound(&f) || crate::library::is_set(&f) { if engine::files::read(&f).is_ok_and(|s| s.secs() > 2.5) { let lane = st.song.clips.iter().map(|c| c.lane + 1).max().unwrap_or(0); if let Some(c) = st.add_clip_file(&f, lane, t) { t = st.song.clips.iter().find(|x| x.id == c).map_or(0, |c| c.end()); } } else { st.add(&Cargo::File(f)); } st.commit(); } }
}
pub fn color_of(c: u8) -> Color32 { hue(c) }
pub fn script(st: &mut Studio, ctx: &egui::Context, a: &str, b: &str) { dialogs::script(st, ctx, a, b); }
