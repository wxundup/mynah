//! The controls, drawn by hand so they all speak the same language: yellow is the voice, green is you, orange needs attention.
use eframe::egui::{self, *};
use std::ops::RangeInclusive;

pub const GROUND: Color32 = Color32::from_rgb(0x0E, 0x11, 0x12);
pub const PANEL: Color32 = Color32::from_rgb(0x15, 0x19, 0x1A);
pub const RAISED: Color32 = Color32::from_rgb(0x21, 0x27, 0x28);
pub const LINE: Color32 = Color32::from_rgb(0x2A, 0x31, 0x32);
pub const TRACK: Color32 = Color32::from_rgb(0x35, 0x3E, 0x3F);
pub const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEE, 0xE6);
pub const DIM: Color32 = Color32::from_rgb(0x9A, 0xA5, 0xA2);
pub const VOICE: Color32 = Color32::from_rgb(0xF6, 0xC2, 0x29);
pub const YOU: Color32 = Color32::from_rgb(0x5F, 0xB8, 0x9C);
pub const ALERT: Color32 = Color32::from_rgb(0xFF, 0x7A, 0x45);

pub mod icon {
    pub const MIC: &str = "\u{e326}"; pub const MIC_OFF: &str = "\u{e328}"; pub const EAR: &str = "\u{e2a6}"; pub const RECORD: &str = "\u{e3ee}"; pub const STOP: &str = "\u{e46c}";
    pub const PLAY: &str = "\u{e3d0}"; pub const PLUS: &str = "\u{e3d4}"; pub const TRASH: &str = "\u{e4a6}"; pub const DOWN: &str = "\u{e136}"; pub const RESET: &str = "\u{e038}"; pub const OPEN: &str = "\u{e256}";
    pub const SAVE: &str = "\u{e248}"; pub const WARN: &str = "\u{e4e0}"; pub const MORE: &str = "\u{e1fe}"; pub const ME: &str = "\u{e4c2}"; pub const CHECK: &str = "\u{e182}"; pub const LOOP: &str = "\u{e3f6}"; pub const WAVE: &str = "\u{e802}";
}

pub fn body(size: f32) -> FontId { FontId::new(size, FontFamily::Proportional) }
pub fn strong(size: f32) -> FontId { FontId::new(size, FontFamily::Name("strong".into())) }
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 { a.lerp_to_gamma(b, t.clamp(0.0, 1.0)) }

pub fn style(ctx: &Context) {
    let mut f = FontDefinitions::empty();
    for (n, b) in [("text", &include_bytes!("../../assets/text.ttf")[..]), ("strong", &include_bytes!("../../assets/strong.ttf")[..]), ("icons", &include_bytes!("../../assets/icons.ttf")[..]), ("fill", &include_bytes!("../../assets/icons-fill.ttf")[..])] {
        let mut d = FontData::from_static(b); d.tweak = if n == "icons" || n == "fill" { FontTweak { y_offset_factor: 0.03, scale: 1.16, ..Default::default() } } else { FontTweak { y_offset_factor: -0.06, ..Default::default() } };
        f.font_data.insert(n.into(), d.into());
    }
    // Names of voices can be in any script. Windows has the letters this font lacks.
    let mut rest = vec!["icons".to_string()];
    for (n, p) in [("segoe", "C:/Windows/Fonts/segoeui.ttf"), ("cjk", "C:/Windows/Fonts/msyh.ttc"), ("jp", "C:/Windows/Fonts/YuGothM.ttc")] { if let Ok(b) = std::fs::read(p) { f.font_data.insert(n.into(), FontData::from_owned(b).into()); rest.push(n.into()); } }
    let with = |first: &str| -> Vec<String> { std::iter::once(first.to_string()).chain(rest.iter().cloned()).collect() };
    f.families.insert(FontFamily::Proportional, with("text")); f.families.insert(FontFamily::Monospace, with("text")); f.families.insert(FontFamily::Name("strong".into()), with("strong")); f.families.insert(FontFamily::Name("fill".into()), with("fill"));
    ctx.set_fonts(f);
    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.text_styles = [(TextStyle::Body, body(15.0)), (TextStyle::Button, body(15.0)), (TextStyle::Small, body(13.0)), (TextStyle::Heading, strong(17.0)), (TextStyle::Monospace, body(15.0))].into();
        s.spacing.item_spacing = vec2(8.0, 8.0); s.spacing.button_padding = vec2(10.0, 5.0); s.spacing.interact_size.y = 28.0; s.spacing.menu_margin = Margin::same(8); s.spacing.scroll = style::ScrollStyle::thin();
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        v.override_text_color = None; v.panel_fill = GROUND; v.window_fill = PANEL; v.extreme_bg_color = GROUND; v.faint_bg_color = PANEL; v.window_stroke = Stroke::new(1.0, LINE); v.window_corner_radius = 8.into(); v.menu_corner_radius = 8.into();
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(140) }; v.window_shadow = v.popup_shadow;
        v.selection.bg_fill = Color32::from_rgb(0x5A, 0x48, 0x12); v.selection.stroke = Stroke::new(1.5, VOICE); v.hyperlink_color = VOICE;
        for (w, bg, fg) in [(&mut v.widgets.noninteractive, PANEL, TEXT), (&mut v.widgets.inactive, RAISED, TEXT), (&mut v.widgets.hovered, TRACK, TEXT), (&mut v.widgets.active, TRACK, TEXT), (&mut v.widgets.open, RAISED, TEXT)] {
            w.bg_fill = bg; w.weak_bg_fill = bg; w.bg_stroke = Stroke::NONE; w.fg_stroke = Stroke::new(1.0, fg); w.corner_radius = 6.into(); w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    });
}

fn focus(ui: &Ui, r: &Response, rect: Rect) { if r.has_focus() { ui.painter().rect_stroke(rect.expand(2.0), 7, Stroke::new(1.5, VOICE), StrokeKind::Outside); } }

pub fn heading(ui: &mut Ui, t: &str) { ui.label(RichText::new(t).font(strong(17.0)).color(TEXT)); }
pub fn note(ui: &mut Ui, t: &str, c: Color32) { ui.add(Label::new(RichText::new(t).size(13.5).color(c)).wrap()); }

/// A button with an optional icon. `on` paints it in `tint`.
pub fn button(ui: &mut Ui, ico: &str, label: &str, on: bool, tint: Color32) -> Response { button_wide(ui, ico, label, on, tint, 0.0) }
pub fn button_wide(ui: &mut Ui, ico: &str, label: &str, on: bool, tint: Color32, width: f32) -> Response {
    let ink = if on { GROUND } else { TEXT };
    let g = ui.painter().layout_no_wrap(label.into(), if on { strong(15.0) } else { body(15.0) }, ink);
    let i = (!ico.is_empty()).then(|| ui.painter().layout_no_wrap(ico.into(), FontId::new(16.0, FontFamily::Name("fill".into())), if on { GROUND } else { DIM }));
    let iw = i.as_ref().map_or(0.0, |i| i.size().x + if label.is_empty() { 0.0 } else { 7.0 });
    let w = (g.size().x + iw + if label.is_empty() { 14.0 } else { 24.0 }).max(width);
    let (rect, r) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
    let hot = ui.ctx().animate_bool(r.id, r.hovered());
    let fill = if on { mix(tint, Color32::WHITE, hot * 0.15) } else { mix(RAISED, TRACK, hot) };
    ui.painter().rect_filled(if r.is_pointer_button_down_on() { rect.shrink(1.0) } else { rect }, 7, if ui.is_enabled() { fill } else { PANEL });
    let mut x = rect.center().x - (g.size().x + iw) / 2.0;
    let fade = if ui.is_enabled() { 1.0 } else { 0.45 };
    if let Some(i) = i { let y = rect.center().y - i.size().y / 2.0; ui.painter().add(epaint::TextShape::new(pos2(x, y), i, ink).with_opacity_factor(fade)); x += iw; }
    ui.painter().add(epaint::TextShape::new(pos2(x, rect.center().y - g.size().y / 2.0), g, ink).with_opacity_factor(fade));
    focus(ui, &r, rect);
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(32.0, 18.0), Sense::click());
    if r.clicked() { *on = !*on; r.mark_changed(); }
    let t = ui.ctx().animate_bool(r.id, *on);
    ui.painter().rect_filled(rect, 9, mix(TRACK, VOICE, t));
    ui.painter().circle_filled(pos2(egui::lerp(rect.left() + 9.0..=rect.right() - 9.0, t), rect.center().y), 6.5, mix(DIM, GROUND, t));
    focus(ui, &r, rect);
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, name));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// The bare track. Double-click puts `home` back. Arrow keys move it when focused.
pub fn track(ui: &mut Ui, v: &mut f32, range: RangeInclusive<f32>, home: f32, active: bool, tint: Color32, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::click_and_drag());
    let (a, b) = (*range.start(), *range.end()); let l = rect.left() + 6.0; let w = rect.width() - 12.0; let full = rect.x_range(); let before = *v;
    if r.double_clicked() { *v = home; }
    else if let Some(p) = r.interact_pointer_pos() && (r.dragged() || r.clicked()) {
        // Holding Shift moves ten times finer.
        if ui.input(|i| i.modifiers.shift) { *v += r.drag_delta().x / w * (b - a) * 0.1; } else { *v = a + (p.x - l) / w * (b - a); let near = 5.0 / w * (b - a); if (*v - home).abs() < near { *v = home; } }
    }
    if r.has_focus() { let s = (b - a) / 100.0; ui.input_mut(|i| { if i.consume_key(Modifiers::NONE, Key::ArrowRight) { *v += s; } if i.consume_key(Modifiers::NONE, Key::ArrowLeft) { *v -= s; } }); ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { horizontal_arrows: true, ..Default::default() })); }
    *v = v.clamp(a, b); if *v != before { r.mark_changed(); }
    let at = |v: f32| l + ((v - a) / (b - a)).clamp(0.0, 1.0) * w; let y = rect.center().y;
    let from = if a < 0.0 && b > 0.0 { at(0.0) } else { full.min };
    ui.painter().rect_filled(Rect::from_x_y_ranges(full, y - 1.5..=y + 1.5), 2, TRACK);
    if home > a && home < b { ui.painter().vline(at(home), y - 4.0..=y + 4.0, Stroke::new(1.0, TRACK)); }
    let c = if active { tint } else { DIM };
    ui.painter().rect_filled(Rect::from_x_y_ranges(from.min(at(*v))..=from.max(at(*v)), y - 1.5..=y + 1.5), 2, c);
    let big = ui.ctx().animate_bool(r.id, r.hovered() || r.dragged());
    ui.painter().circle_filled(pos2(at(*v), y), 6.0 + big * 1.5, if active { mix(c, Color32::WHITE, big * 0.3) } else { TRACK });
    focus(ui, &r, rect);
    let val = *v as f64; r.widget_info(|| WidgetInfo::slider(true, val, name));
    r
}

/// How a number is shown, and how a typed one is read back.
#[derive(Clone, Copy)]
pub struct Unit { pub scale: f32, pub digits: usize, pub sign: bool, pub unit: &'static str }
pub const PERCENT: Unit = Unit { scale: 100.0, digits: 0, sign: false, unit: "%" };
pub const SEMI: Unit = Unit { scale: 1.0, digits: 1, sign: true, unit: "" };
pub const DB: Unit = Unit { scale: 1.0, digits: 1, sign: true, unit: " dB" };
pub const MS: Unit = Unit { scale: 1.0, digits: 0, sign: false, unit: " ms" };

pub fn value(ui: &mut Ui, v: &mut f32, range: RangeInclusive<f32>, u: Unit, active: bool, width: f32) -> bool {
    let mut x = *v * u.scale; let (a, b) = (*range.start() * u.scale, *range.end() * u.scale);
    ui.scope(|ui| {
        let vis = ui.visuals_mut(); for w in [&mut vis.widgets.inactive, &mut vis.widgets.hovered, &mut vis.widgets.active] { w.weak_bg_fill = Color32::TRANSPARENT; w.bg_fill = Color32::TRANSPARENT; w.fg_stroke.color = if active { TEXT } else { DIM }; }
        vis.widgets.hovered.fg_stroke.color = VOICE; ui.spacing_mut().button_padding = vec2(0.0, 0.0);
        ui.spacing_mut().interact_size = vec2(20.0, 20.0);
        let r = ui.allocate_ui_with_layout(vec2(width, 20.0), Layout::right_to_left(Align::Center), |ui| { ui.set_min_width(width); ui.add(DragValue::new(&mut x).range(a..=b).speed((b - a) / 300.0).custom_formatter(move |n, _| { let z = if n.abs() < 0.5 * 10f64.powi(-(u.digits as i32)) { 0.0 } else { n }; format!("{}{:.*}{}", if u.sign && z > 0.0 { "+" } else { "" }, u.digits, z, u.unit) }).custom_parser(move |s| s.trim().trim_end_matches(|c: char| c.is_alphabetic() || c == '%' || c == ' ' || c == ':').trim_start_matches('+').parse().ok())) }).inner;
        if r.changed() { *v = (x / u.scale).clamp(*range.start(), *range.end()); true } else { false }
    }).inner
}

/// Name on the left, number on the right, track below.
pub fn slider(ui: &mut Ui, name: &str, hint: &str, v: &mut f32, range: RangeInclusive<f32>, home: f32, u: Unit) -> bool {
    let mut ch = false;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.horizontal(|ui| {
            let l = ui.add(Label::new(RichText::new(name).color(TEXT)).sense(Sense::hover())); if !hint.is_empty() { l.on_hover_text(hint); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ch |= value(ui, v, range.clone(), u, true, 62.0));
        });
        ch |= track(ui, v, range, home, true, VOICE, name).changed();
    });
    ch
}

/// The same on a single line, for tight places.
pub fn line(ui: &mut Ui, name: &str, hint: &str, v: &mut f32, range: RangeInclusive<f32>, home: f32, u: Unit) -> bool {
    ui.horizontal(|ui| {
        ui.set_height(24.0); ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, r) = ui.allocate_exact_size(vec2(70.0, 24.0), Sense::hover());
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, name, body(15.0), TEXT);
        if !hint.is_empty() { r.on_hover_text(hint); }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| value(ui, v, range.clone(), u, true, 54.0) | track(ui, v, range, home, true, VOICE, name).changed()).inner
    }).inner
}

/// A drop-down that fills the width. Returns the picked row.
pub fn picker(ui: &mut Ui, id: &str, shown: &str, tint: Color32, rows: &[(String, String, bool)]) -> Option<usize> {
    let mut hit = None; let w = ui.available_width();
    ComboBox::from_id_salt(id).width(w).height(420.0).truncate().selected_text(RichText::new(shown).color(tint)).icon(|ui, r, _, _| { ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::DOWN, body(12.0), DIM); }).show_ui(ui, |ui| {
        ui.set_min_width(w.max(250.0));
        for (i, (a, b, on)) in rows.iter().enumerate() { if menu_row(ui, a, b, *on).clicked() { hit = Some(i); } }
    });
    hit
}
pub fn menu_row(ui: &mut Ui, a: &str, b: &str, on: bool) -> Response {
    let h = if b.is_empty() { 30.0 } else { 44.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    if r.hovered() || r.has_focus() { ui.painter().rect_filled(rect, 6, RAISED); }
    let p = ui.painter().with_clip_rect(rect.with_max_x(rect.right() - 26.0));
    let y = if b.is_empty() { rect.center().y } else { rect.top() + 14.0 };
    p.text(pos2(rect.left() + 10.0, y), Align2::LEFT_CENTER, a, body(15.0), if on { VOICE } else { TEXT });
    if !b.is_empty() { p.text(pos2(rect.left() + 10.0, rect.top() + 31.0), Align2::LEFT_CENTER, b, body(13.0), DIM); }
    if on { ui.painter().text(pos2(rect.right() - 14.0, rect.center().y), Align2::CENTER_CENTER, icon::CHECK, body(14.0), VOICE); }
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, a));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Level from -60 to 0 dB. `mark` draws where speech is detected.
pub fn meter(ui: &mut Ui, id: &str, level: f32, tint: Color32, live: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    let t = ((level + 60.0) / 60.0).clamp(0.0, 1.0);
    // Jumps up at once and falls slowly, so short peaks can be read.
    let key = Id::unique(id); let dt = ui.input(|i| i.stable_dt).min(0.1);
    let old: f32 = ui.data(|d| d.get_temp(key)).unwrap_or(0.0); let now = t.max(old - dt * 1.4); ui.data_mut(|d| d.insert_temp(key, now));
    ui.painter().rect_filled(rect, 3, TRACK);
    let c = if level > -1.0 { ALERT } else if live { tint } else { mix(TRACK, tint, 0.45) };
    ui.painter().rect_filled(rect.with_max_x(rect.left() + rect.width() * now), 3, c);
}
