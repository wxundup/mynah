//! The live pictures: the scrolling sonogram, drawn the way bird calls are written down, the waves on the first page, and the tone curve.
use super::widgets::*;
use eframe::egui::{self, *};
use mynah::{fx::{Biquad, Fx, MATCH_BANDS, Shape as Curve, match_filter}, live::*};
use std::sync::atomic::Ordering::Relaxed;

pub struct Sonogram { tex: TextureHandle, moments: Vec<Moment>, turns: Vec<[f32; 2]>, count: usize, shown: f64, pub spectrum: [f32; ROWS], ramp: Vec<Color32> }
impl Sonogram {
    pub fn new(ctx: &Context) -> Self {
        let ramp = (0..256).map(|i| { let t = i as f32 / 255.0; if t < 0.45 { mix(GROUND, Color32::from_rgb(0x52, 0x42, 0x14), t / 0.45) } else if t < 0.8 { mix(Color32::from_rgb(0x52, 0x42, 0x14), VOICE, (t - 0.45) / 0.35) } else { mix(VOICE, Color32::from_rgb(0xFF, 0xF3, 0xC4), (t - 0.8) / 0.2) } }).collect();
        let tex = ctx.load_texture("sonogram", ColorImage::filled([MOMENTS, ROWS], GROUND), TextureOptions { wrap_mode: TextureWrapMode::Repeat, ..TextureOptions::LINEAR });
        Self { tex, moments: vec![Moment { level_in: -100.0, level_out: -100.0, ..Default::default() }; MOMENTS], turns: vec![[0.0; 2]; MOMENTS], count: 0, shown: 0.0, spectrum: [0.0; ROWS], ramp }
    }
    fn pull(&mut self, s: &Shared) {
        let new: Vec<_> = s.scope.lock().drain(..).collect();
        for (m, row) in new {
            let x = self.count % MOMENTS; self.moments[x] = m;
            // How far each wave has turned. A higher voice turns faster, so its wave is drawn tighter. Hiss has no pitch and turns fastest.
            let old = self.turns[(self.count + MOMENTS - 1) % MOMENTS]; let go = |hz: f32| if hz > 0.0 { hz * 0.0011 } else { 0.41 };
            self.turns[x] = [old[0] + go(m.pitch_in), old[1] + go(m.pitch_out)]; self.count += 1;
            for (a, v) in self.spectrum.iter_mut().zip(&row) { let v = *v as f32 / 255.0; *a += (v - *a) * if v > *a { 0.5 } else { 0.08 }; }
            let px = row.iter().rev().map(|v| self.ramp[*v as usize]).collect();
            self.tex.set_partial([x, 0], ColorImage::new([1, ROWS], px), TextureOptions { wrap_mode: TextureWrapMode::Repeat, ..TextureOptions::LINEAR });
        }
    }
    /// Takes in what happened since the last picture. Data arrives in lumps, so a clock of its own keeps everything gliding.
    pub fn tick(&mut self, ui: &Ui, s: &Shared) {
        self.pull(s);
        self.shown += ui.input(|i| i.stable_dt).min(0.1) as f64 * 50.0; let off = self.count as f64 - 2.0 - self.shown; self.shown += if off.abs() > 12.0 { off } else { off * 0.08 };
    }
    /// The pitches of the last few seconds, oldest first: yours and the voice's.
    pub fn melody(&self, n: usize) -> Vec<(f32, f32)> { (self.count.saturating_sub(n.min(MOMENTS))..self.count).map(|i| { let m = &self.moments[i % MOMENTS]; if m.talking { (m.pitch_in, m.pitch_out) } else { (0.0, 0.0) } }).collect() }

    /// Sound on its way from `a` to `b`. The newest moment leaves at `a`.
    pub fn ribbon(&self, p: &Painter, a: Pos2, b: Pos2, height: f32, voice: bool, tint: Color32) {
        const SPAN: f32 = 44.0; let k = voice as usize; let n = ((b.x - a.x).abs() / 1.5) as usize; if n < 8 || self.count < 60 { p.line_segment([a, b], Stroke::new(1.5, mix(GROUND, tint, 0.35))); return; }
        let mut lines = [const { vec![] }; 3];
        for i in 0..=n {
            let u = i as f32 / n as f32; let t = (self.shown - (u * SPAN) as f64).max(0.0); let j = t as usize; let f = (t - j as f64) as f32;
            let (m0, m1, t0, t1) = (&self.moments[j % MOMENTS], &self.moments[(j + 1) % MOMENTS], self.turns[j % MOMENTS][k], self.turns[(j + 1) % MOMENTS][k]);
            let level = |m: &Moment| ((if voice { m.level_out } else { m.level_in } + 50.0) / 38.0).clamp(0.0, 1.0); let turn = if t1 >= t0 { t0 + (t1 - t0) * f } else { t0 };
            let amp = (level(m0) * (1.0 - f) + level(m1) * f) * height * (std::f32::consts::PI * (0.04 + 0.92 * u)).sin().sqrt(); let bend = u * u * (3.0 - 2.0 * u);
            let mid = pos2(egui::lerp(a.x..=b.x, u), egui::lerp(a.y..=b.y, bend)); let s = |o: f32| (std::f32::consts::TAU * (turn + o)).sin();
            for (l, (g, o)) in lines.iter_mut().zip([(1.0, 0.0), (0.62, 0.09), (-0.55, 0.04)]) { l.push(mid + vec2(0.0, s(o) * amp * g)); }
        }
        for (l, (w, c)) in lines.into_iter().zip([(2.4, 1.0), (1.4, 0.55), (1.2, 0.35)]).rev() { p.line(l, Stroke::new(w, mix(GROUND, tint, c))); }
    }
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, s: &Shared) {
        let p = ui.painter().with_clip_rect(rect); p.rect_filled(rect, 0, GROUND);
        let col = (rect.width() / (MOMENTS as f32 - 12.0)).max(2.0); let cols = rect.width() / col;
        let u1 = (self.shown / MOMENTS as f64).fract() as f32 + 1.0; let u0 = u1 - cols / MOMENTS as f32; let half = 0.5 / MOMENTS as f32;
        p.image(self.tex.id(), rect, Rect::from_min_max(pos2(u0 + half, 0.0), pos2(u1 - half, 1.0)), Color32::WHITE);
        let y = |hz: f32| rect.bottom() - hz_row(hz) * rect.height();
        let mut line = vec![]; let first = (self.shown - cols as f64).max(0.0) as usize;
        for i in first..self.count.min(self.shown as usize + 1) {
            let m = &self.moments[i % MOMENTS]; let x = rect.right() - (self.shown - i as f64) as f32 * col;
            if m.pitch_in > 0.0 && m.talking { line.push(pos2(x, y(m.pitch_in))); }
            if (m.pitch_in <= 0.0 || !m.talking || i + 1 == self.count) && !line.is_empty() { p.line(std::mem::take(&mut line), Stroke::new(2.0, YOU)); }
        }
        if !line.is_empty() { p.line(line, Stroke::new(2.0, YOU)); }
        // The past fades into the ground.
        let mut m = Mesh::default(); let mid = rect.left() + rect.width() * 0.25;
        for (x, a) in [(rect.left(), 255), (rect.left() + rect.width() * 0.08, 200), (mid, 0)] { let c = Color32::from_rgba_unmultiplied(0x0E, 0x11, 0x12, a); m.colored_vertex(pos2(x, rect.top()), c); m.colored_vertex(pos2(x, rect.bottom()), c); }
        for i in [0u32, 2] { m.add_triangle(i, i + 1, i + 2); m.add_triangle(i + 1, i + 2, i + 3); }
        p.add(m); p.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, LINE));
        let quiet = self.moments.iter().filter(|m| m.talking).count() < 20;
        if quiet { p.text(rect.center(), Align2::CENTER_CENTER, "Say something, and it is drawn here", body(17.0), DIM); }
        let (a, b) = (s.meters.pitch_in.get(), s.meters.pitch_out.get());
        if a > 0.0 && s.meters.talking.load(Relaxed) {
            let g = p.layout_no_wrap(format!("voice {b:.0} Hz"), strong(14.0), VOICE); let q = p.layout_no_wrap(format!("you {a:.0} Hz"), strong(14.0), YOU);
            let at = pos2(rect.right() - 16.0 - g.size().x.max(98.0), rect.top() + 14.0);
            p.rect_filled(Rect::from_min_size(at - vec2(8.0, 6.0), vec2(g.size().x.max(98.0) + 16.0, 46.0)), 6, GROUND.gamma_multiply(0.75));
            p.galley(at, g, VOICE); p.galley(at + vec2(0.0, 18.0), q, YOU);
        }
    }
}

const LO: f32 = 40.0; const HI: f32 = 18_000.0; const SPAN: f32 = 14.0;
/// Four movable bands, a low cut and a high cut, over the live spectrum of the voice. True when something changed.
pub fn tone(ui: &mut Ui, fx: &mut Fx, spectrum: &[f32; ROWS], height: f32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter().with_clip_rect(rect); p.rect_filled(rect, 8, PANEL);
    let x = |hz: f32| rect.left() + (hz / LO).ln() / (HI / LO).ln() * rect.width(); let hz = |x: f32| LO * ((x - rect.left()) / rect.width() * (HI / LO).ln()).exp();
    let y = |db: f32| rect.center().y - db / SPAN * rect.height() * 0.5; let db = |y: f32| (rect.center().y - y) / (rect.height() * 0.5) * SPAN;
    const MARKS: [(f32, &str); 5] = [(100.0, "100"), (300.0, "300"), (1_000.0, "1k"), (3_000.0, "3k"), (10_000.0, "10k")];
    for (f, _) in MARKS { p.vline(x(f), rect.y_range(), Stroke::new(1.0, RAISED)); }
    p.hline(rect.x_range(), y(0.0), Stroke::new(1.0, LINE));

    let mut m = Mesh::default(); let n = (rect.width() / 3.0) as usize;
    for i in 0..=n {
        let px = rect.left() + rect.width() * i as f32 / n as f32; let r = (hz_row(hz(px)) * ROWS as f32 - 0.5).clamp(0.0, ROWS as f32 - 1.001);
        let v = (spectrum[r as usize] * (1.0 - r.fract()) + spectrum[r as usize + 1] * r.fract()) * ((9_000.0 - hz(px)) / 2_500.0).clamp(0.0, 1.0);
        let top = rect.bottom() - v * rect.height() * 0.85; let k = m.vertices.len() as u32;
        m.colored_vertex(pos2(px, top), Color32::from_rgb(0x3A, 0x37, 0x24)); m.colored_vertex(pos2(px, rect.bottom()), Color32::from_rgb(0x1E, 0x20, 0x1C));
        if i > 0 { m.add_triangle(k - 2, k - 1, k); m.add_triangle(k - 1, k, k + 1); }
    }
    p.add(m);
    for (f, t) in MARKS { p.text(pos2(x(f) + 5.0, rect.bottom() - 4.0), Align2::LEFT_BOTTOM, t, body(12.0), DIM); }

    let mut parts: Vec<Biquad> = vec![];
    if fx.low_cut_on { for q in [0.54, 1.31] { parts.push(Biquad::new(Curve::High, fx.low_cut, q)); } }
    if fx.high_cut_on { for q in [0.54, 1.31] { parts.push(Biquad::new(Curve::Low, fx.high_cut, q)); } }
    if fx.eq_on { for b in fx.eq { parts.push(Biquad::new(Curve::Peak(b.gain), b.hz, b.q)); } }
    let curve = |parts: &[Biquad]| -> Vec<Pos2> { (0..=n).map(|i| { let px = rect.left() + rect.width() * i as f32 / n as f32; pos2(px, y(parts.iter().map(|b| b.response(hz(px))).sum::<f32>()).min(rect.bottom() + 20.0)) }).collect() };
    if fx.matched_on && fx.matched.iter().any(|g| g.abs() > 0.1) {
        let own: Vec<Biquad> = (0..MATCH_BANDS).map(|i| { let (s, h, q) = match_filter(i, fx.matched[i]); Biquad::new(s, h, q) }).collect();
        p.extend(egui::Shape::dashed_line(&curve(&own), Stroke::new(1.5, YOU), 5.0, 4.0));
    }
    p.line(curve(&parts), Stroke::new(2.0, VOICE));

    let before = fx.clone();
    let handle = |ui: &mut Ui, id: &str, at: Pos2, on: bool, name: String| -> Response {
        let r = ui.interact(Rect::from_center_size(at, vec2(26.0, 26.0)), ui.scope_id().with(id), Sense::click_and_drag());
        let big = ui.ctx().animate_bool(r.id, r.hovered() || r.dragged());
        p.circle(at, 6.5 + big * 2.0, if on { VOICE } else { PANEL }, Stroke::new(2.0, if on { GROUND } else { DIM }));
        r.widget_info(|| WidgetInfo::labeled(Role::Slider, true, &name));
        r.on_hover_cursor(CursorIcon::Grab)
    };
    let clip = |v: Pos2| pos2(v.x.clamp(rect.left() + 12.0, rect.right() - 12.0), v.y.clamp(rect.top() + 12.0, rect.bottom() - 12.0));
    for i in 0..4 {
        let b = fx.eq[i];
        let r = handle(ui, ["b0", "b1", "b2", "b3"][i], clip(pos2(x(b.hz), y(if fx.eq_on { b.gain } else { 0.0 }))), fx.eq_on, format!("Band {}", i + 1));
        if r.dragged() && let Some(q) = r.interact_pointer_pos() { if !fx.eq_on { fx.eq_on = true; for b in &mut fx.eq { b.gain = 0.0; } } fx.eq[i].hz = hz(q.x).clamp(60.0, 16_000.0); fx.eq[i].gain = db(q.y).clamp(-12.0, 12.0); if fx.eq[i].gain.abs() < 0.35 { fx.eq[i].gain = 0.0; } }
        if r.double_clicked() { fx.eq[i].gain = 0.0; }
        if r.hovered() { let s = ui.input(|i| i.smooth_scroll_delta.y); if s != 0.0 { fx.eq[i].q = (fx.eq[i].q * (s * 0.004).exp()).clamp(0.3, 6.0); } }
        let b = fx.eq[i]; r.on_hover_text(format!("{:.0} Hz, {:+.1} dB\nDrag to shape, scroll for width, double-click to flatten", b.hz, b.gain));
    }
    let low = clip(pos2(if fx.low_cut_on { x(fx.low_cut) } else { rect.left() }, rect.bottom() - 26.0));
    let r = handle(ui, "low", low, fx.low_cut_on, "Low cut".into());
    if r.dragged() && let Some(q) = r.interact_pointer_pos() { let f = hz(q.x); fx.low_cut_on = q.x > rect.left() + 14.0; fx.low_cut = f.clamp(42.0, 900.0); }
    r.on_hover_text(if fx.low_cut_on { format!("Low cut at {:.0} Hz", fx.low_cut) } else { "Low cut, off. Drag right to use it".into() });
    let high = clip(pos2(if fx.high_cut_on { x(fx.high_cut) } else { rect.right() }, rect.bottom() - 26.0));
    let r = handle(ui, "high", high, fx.high_cut_on, "High cut".into());
    if r.dragged() && let Some(q) = r.interact_pointer_pos() { let f = hz(q.x); fx.high_cut_on = q.x < rect.right() - 14.0; fx.high_cut = f.clamp(1_200.0, 17_500.0); }
    r.on_hover_text(if fx.high_cut_on { format!("High cut at {:.0} Hz", fx.high_cut) } else { "High cut, off. Drag left to use it".into() });
    *fx != before
}
