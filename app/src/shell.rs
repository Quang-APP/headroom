//! The window.
use crate::{studio::{Act, Studio}, ui};
use std::{path::PathBuf, time::Duration};

pub fn run(open: Option<PathBuf>) -> Result<(), String> {
    let st = Studio::new(); let [w, h] = st.prefs.size; let max = st.prefs.max;
    let v = egui::ViewportBuilder::default().with_app_id("headroom").with_title(crate::NAME).with_inner_size([w.max(980.0), h.max(620.0)]).with_min_inner_size([980.0, 620.0]).with_decorations(false).with_transparent(!cfg!(windows)).with_maximized(max).with_drag_and_drop(true).with_icon(std::sync::Arc::new(icon()));
    // The screen's own rhythm paces the drawing; waiting for it as well would freeze the window while it is hidden.
    let o = eframe::NativeOptions { viewport: v, renderer: eframe::Renderer::Glow, glow_options: eframe::egui_glow::GlowConfiguration { vsync: cfg!(windows), ..Default::default() }, multisampling: 0, persist_window: false, centered: true, ..Default::default() };
    eframe::run_native(crate::NAME, o, Box::new(move |cc| Ok(Box::new(App::new(cc, st, open))))).map_err(|e| e.to_string())
}
/// Three bars of sound under a line that they never touch.
pub fn icon() -> egui::IconData { let n = 128u32; let b = picture(n); egui::IconData { rgba: b, width: n, height: n } }
/// The icon as a plain RGBA picture file (PAM), for packaging.
pub fn ppm(n: u32) -> Vec<u8> { let mut o = format!("P7\nWIDTH {n}\nHEIGHT {n}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes(); o.extend(picture(n)); o }
pub fn picture(n: u32) -> Vec<u8> {
    use tiny_skia::*; let mut m = Pixmap::new(n, n).unwrap(); let k = n as f32 / 128.0; let t = Transform::from_scale(k, k); let mut p = Paint { anti_alias: true, ..Default::default() };
    let round = |x: f32, y: f32, w: f32, h: f32, r: f32| { let mut b = PathBuilder::new(); let c = r * 0.5523; b.move_to(x + r, y); b.line_to(x + w - r, y); b.cubic_to(x + w - r + c, y, x + w, y + r - c, x + w, y + r); b.line_to(x + w, y + h - r); b.cubic_to(x + w, y + h - r + c, x + w - r + c, y + h, x + w - r, y + h); b.line_to(x + r, y + h); b.cubic_to(x + r - c, y + h, x, y + h - r + c, x, y + h - r); b.line_to(x, y + r); b.cubic_to(x, y + r - c, x + r - c, y, x + r, y); b.close(); b.finish().unwrap() };
    p.set_color_rgba8(30, 30, 30, 255); m.fill_path(&round(4.0, 4.0, 120.0, 120.0, 30.0), &p, FillRule::Winding, t, None); p.set_color_rgba8(243, 240, 233, 255); m.fill_path(&round(28.0, 30.0, 72.0, 7.0, 3.5), &p, FillRule::Winding, t, None);
    for (x, y, c) in [(28.0, 72.0, [250, 147, 140]), (56.0, 52.0, [230, 186, 90]), (84.0, 62.0, [81, 200, 212])] { p.set_color_rgba8(c[0], c[1], c[2], 255); m.fill_path(&round(x, y, 16.0, 98.0 - y, 8.0), &p, FillRule::Winding, t, None); }
    m.pixels().iter().flat_map(|c| { let c = c.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect()
}

pub struct App { pub st: Studio, win: ui::Win, first: bool, open: Option<PathBuf>, shots: Option<Shots> }
impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, mut st: Studio, open: Option<PathBuf>) -> App {
        ui::theme::setup(&cc.egui_ctx, st.prefs.dark); ui::motion::set_calm(st.prefs.calm); st.ctx = Some(cc.egui_ctx.clone()); cc.egui_ctx.options_mut(|o| { o.zoom_with_keyboard = false; });
        App { st, win: Default::default(), first: true, open, shots: Shots::new() }
    }
}
impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { [0.0; 4] }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone(); let st = &mut self.st;
        if self.first { self.first = false; if let Some(p) = self.open.take() { st.act_now(Act::OpenAt(p)); } else if let Some((p, name)) = crate::files::lost() { st.asked = Some(crate::studio::Asked::Recover(p, name)); } else if st.prefs.seen.insert("tour".into()) { st.asked = Some(crate::studio::Asked::Tour); } st.act_now(Act::Scan(false)); if let Some(e) = st.trouble.clone() { st.tell_bad(crate::i18n::find(&e).to_owned()); } }
        if (ctx.zoom_factor() - st.prefs.scale).abs() > 0.01 { ctx.set_zoom_factor(st.prefs.scale); }
        let (max, full, minimized, size, focus, close) = ctx.input(|i| { let v = i.viewport(); (v.maximized.unwrap_or(st.prefs.max), v.fullscreen.unwrap_or(false), v.minimized.unwrap_or(false), i.content_rect().size(), v.focused.unwrap_or(true), v.close_requested()) });
        self.win.maximized = max; self.win.full = full; self.win.focused = focus; if !max && !full && !minimized { let z = ctx.zoom_factor(); let size = [(size.x * z).round(), (size.y * z).round()]; if size[0] >= 980.0 && size[1] >= 620.0 { st.prefs.size = size; } } if !full && !minimized { st.prefs.max = max; }
        if close && !st.quit { ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose); st.act(Act::Quit); }
        let moving = st.tick();
        ui::show(ui, st, &mut self.win); st.commit();
        if ctx.input(|i| i.pointer.any_released()) { st.undo.end(); }
        let w = std::mem::replace(&mut self.win, ui::Win { maximized: max, full, focused: focus, ..Default::default() });
        use egui::ViewportCommand as V; if w.min { ctx.send_viewport_cmd(V::Minimized(true)); } if w.max { ctx.send_viewport_cmd(V::Maximized(!max)); } if w.drag { ctx.send_viewport_cmd(V::StartDrag); } if let Some(d) = w.resize { ctx.send_viewport_cmd(V::BeginResize(d)); } if w.close { st.act(Act::Quit); } if w.full_toggle { ctx.send_viewport_cmd(V::Fullscreen(!full)); }
        let title = format!("{}{} – {}", if st.song.name.is_empty() { crate::i18n::tr("New song") } else { &st.song.name }, if st.dirty() { " •" } else { "" }, crate::NAME); if title != self.win.title { ctx.send_viewport_cmd(V::Title(title.clone())); } self.win.title = title;
        if st.quit { ctx.send_viewport_cmd(V::Close); }
        ctx.request_repaint_after(Duration::from_millis(if moving { if focus { 8 } else { 33 } } else { 200 }));
        if let Some(s) = &mut self.shots { s.step(&ctx, st); }
        st.flush_prefs(st.quit);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { self.st.leave(); }
}

/// For pictures and tests: HEADROOM_SCRIPT holds lines such as `wait 1`, `act Play`, `shot /tmp/a.png`.
struct Shots { lines: Vec<String>, at: usize, until: std::time::Instant, save: Option<String>, done: std::sync::Arc<std::sync::atomic::AtomicBool> }
/// The plainest kind of picture file.
fn write_ppm(p: &str, i: &egui::ColorImage) { let mut o = format!("P6 {} {} 255\n", i.size()[0], i.size()[1]).into_bytes(); for c in i.pixels() { o.extend([c.r(), c.g(), c.b()]); } let _ = std::fs::write(p, o); }
impl Shots {
    fn new() -> Option<Shots> { let p = std::env::var_os("HEADROOM_SCRIPT")?; Some(Shots { lines: std::fs::read_to_string(p).ok()?.lines().map(Into::into).filter(|l: &String| !l.trim().is_empty()).collect(), at: 0, until: std::time::Instant::now() + Duration::from_millis(600), save: None, done: Default::default() }) }
    fn step(&mut self, ctx: &egui::Context, st: &mut Studio) {
        ctx.request_repaint_after(Duration::from_millis(10));
        if self.save.is_some() { if self.done.load(std::sync::atomic::Ordering::Relaxed) { self.save = None; } return; }
        if std::time::Instant::now() < self.until || self.at >= self.lines.len() { return; } let l = self.lines[self.at].clone(); self.at += 1; let (a, b) = l.split_once(' ').unwrap_or((&l, ""));
        match a { "wait" => self.until = std::time::Instant::now() + Duration::from_secs_f32(b.parse().unwrap_or(1.0)), "shot" => { self.save = Some(b.into()); self.done.store(false, std::sync::atomic::Ordering::Relaxed); let (p, d) = (b.to_string(), self.done.clone()); ctx.request_screenshot(move |i| { write_ppm(&p, &i); d.store(true, std::sync::atomic::Ordering::Relaxed); }); }
            "quit" => { st.quit = true; } "size" => { let v: Vec<f32> = b.split_whitespace().filter_map(|x| x.parse().ok()).collect(); ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(v[0], v[1]))); } "print" => println!("{} play {} now {:.0} late {} load {:.2} undo {:?}", b, st.playing, st.now(), st.engine.shared.late.load(std::sync::atomic::Ordering::Relaxed), st.engine.shared.load.get(), st.undo.can()), _ => ui::script(st, ctx, a, b) }
    }
}
