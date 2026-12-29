//! The pictures. Birds from John Gould's "The Birds of Asia", anatomy from Gray's "Anatomy of the Human Body", both in the public domain.
use super::widgets::*;
use eframe::egui::{self, *};
use std::{cell::OnceCell, f32::consts::{PI, TAU}};

macro_rules! art { ($($n:literal),*) => { [$(include_bytes!(concat!("../../assets/art/", $n, ".png"))),*] } }
const BYTES: [&[u8]; 13] = art!["bird0", "bird1", "bird2", "bird3", "bird4", "bird5", "bird6", "bird7", "bird8", "head", "ear", "folds", "mic"];
pub const BIRDS: usize = 9;
pub const HEAD: usize = 9; pub const EAR: usize = 10; pub const FOLDS: usize = 11; pub const MIC: usize = 12;
/// Where the beak of each bird is, as a share of its picture. All look to the right.
const BEAK: [(f32, f32); BIRDS] = [(0.95, 0.04), (0.98, 0.12), (0.83, 0.14), (0.99, 0.23), (0.96, 0.07), (0.9, 0.2), (0.99, 0.06), (0.98, 0.58), (0.99, 0.08)];

#[derive(Default)]
pub struct Art { tex: [OnceCell<TextureHandle>; BYTES.len()] }
impl Art {
    fn get(&self, ctx: &Context, i: usize) -> &TextureHandle {
        self.tex[i].get_or_init(|| {
            let im = image::load_from_memory(BYTES[i]).expect("picture").to_rgba8();
            ctx.load_texture(format!("art{i}"), ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], &im), TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR })
        })
    }
    /// The largest place inside `room` with the shape of picture `i`. `at` moves it: 0 is left or top, 1 is right or bottom.
    pub fn fit(&self, ctx: &Context, i: usize, room: Rect, at: Vec2) -> Rect {
        let s = self.get(ctx, i).resolution_vec2(); let k = (room.width() / s.x).min(room.height() / s.y); Rect::from_min_size(room.min + (room.size() - s * k) * at, s * k)
    }
    pub fn draw(&self, p: &Painter, i: usize, r: Rect, tint: Color32) { p.image(self.get(p.ctx(), i).id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), tint); }
    pub fn beak(i: usize, r: Rect) -> Pos2 { r.min + r.size() * vec2(BEAK[i].0, BEAK[i].1) }
    pub fn mouth(r: Rect) -> Pos2 { r.min + r.size() * vec2(0.83, 0.44) }
    pub fn larynx(r: Rect) -> Pos2 { r.min + r.size() * vec2(0.42, 0.765) }

    /// The vocal cords from above, closing by `shut` (0 open, 1 closed). Only the two pale bands and the gap between them move.
    pub fn folds(&self, p: &Painter, r: Rect, shut: f32, tint: Color32) {
        const NX: usize = 40; const NY: usize = 30; let mut m = Mesh::with_texture(self.get(p.ctx(), FOLDS).id());
        for y in 0..=NY { for x in 0..=NX {
            let (u, v) = (x as f32 / NX as f32, y as f32 / NY as f32);
            // The gap is a tall triangle from (0.5, 0.3) down to (0.42..0.58, 0.73).
            let deep = ((v - 0.29) / 0.44).clamp(0.0, 1.0); let fade = 1.0 - ((v - 0.72) / 0.1).clamp(0.0, 1.0); let half = 0.082 * deep; let d = u - 0.5; let far = 0.2;
            let push = if d.abs() < far && deep > 0.0 { let w = if d.abs() <= half { d.abs() / half.max(1e-4) } else { 1.0 - (d.abs() - half) / (far - half) }; -d.signum() * half * 0.94 * shut * w * fade } else { 0.0 };
            m.vertices.push(epaint::Vertex { pos: r.min + r.size() * vec2(u + push, v), uv: pos2(u, v), color: tint });
        } }
        for y in 0..NY { for x in 0..NX { let k = (y * (NX + 1) + x) as u32; let n = NX as u32 + 1; m.add_triangle(k, k + 1, k + n); m.add_triangle(k + 1, k + n, k + n + 1); } }
        p.add(m);
    }
}

fn grain(i: usize) -> f32 { let mut h = (i as u32).wrapping_mul(0x9E37_79B1) ^ 0x5bd1_e995; h ^= h >> 15; h = h.wrapping_mul(0x85eb_ca6b); h ^= h >> 13; (h & 0xffff) as f32 / 32_768.0 - 1.0 }

#[derive(Clone, Copy, PartialEq)]
pub enum Pic { Loudness, Soften, Even, Warmth, Sparkle, Wobble, Husk, Breath, Mic(f32, f32), Room(f32), Double, Hiss }
/// A small drawing of what an effect does: grey is the sound before, colour is the sound after. `a` is how strong it is set.
pub fn picture(p: &Painter, r: Rect, k: Pic, a: f32, tint: Color32) {
    let p = p.with_clip_rect(r.expand(1.0)); let (mid, h) = (r.center().y, r.height() * 0.46); let n = r.width() as usize;
    let curve = |f: &dyn Fn(f32, usize) -> f32| -> Vec<Pos2> { (0..=n).map(|i| { let x = i as f32 / n as f32; pos2(r.left() + x * r.width(), mid - f(x, i).clamp(-1.05, 1.05) * h) }).collect() };
    let (old, new) = (Stroke::new(1.5, TRACK), Stroke::new(1.8, tint)); let bump = |x: f32, c: f32, w: f32| (-((x - c) / w).powi(2)).exp();
    let two = |x: f32, big: f32, small: f32| (bump(x, 0.27, 0.15) * big + bump(x, 0.74, 0.15) * small) * (TAU * x * 11.0).sin();
    let bars = |h0: &dyn Fn(usize) -> f32, h1: &dyn Fn(usize) -> f32| { let c = 16; let w = r.width() / c as f32; for i in 0..c { let x = r.left() + (i as f32 + 0.5) * w; let line = |v: f32, s: Color32| { p.line_segment([pos2(x, r.bottom() - 1.0), pos2(x, r.bottom() - 1.0 - v.clamp(0.02, 1.0) * r.height() * 0.94)], Stroke::new(w * 0.55, s)); }; line(h0(i), TRACK); line(h1(i), tint); } };
    match k {
        Pic::Loudness => { p.line(curve(&|x, _| two(x, 0.95, 0.95)), old); p.line(curve(&|x, _| two(x, 0.95, 0.95 - 0.72 * a)), new); }
        Pic::Even => { p.line(curve(&|x, _| two(x, 1.0, 0.3)), old); p.line(curve(&|x, _| two(x, 1.0 - 0.35 * a, 0.3 + 0.35 * a)), new); }
        Pic::Soften => { let s = |i: usize| 0.75 * (-(i as f32) / 9.0).exp() + 0.08; let spike = |i: usize| if i == 7 || i == 11 { 0.55 } else { 0.0 }; bars(&|i| s(i) + spike(i), &|i| s(i) + spike(i) * (1.0 - a)); }
        Pic::Sparkle => { let s = |i: usize| if i < 11 { 0.85 * (-(i as f32) / 8.0).exp() + 0.08 } else { 0.0 }; bars(&s, &|i| if i < 11 { s(i) } else { a * 0.34 * (1.0 - (i - 11) as f32 * 0.13) }); }
        Pic::Warmth => { p.line(curve(&|x, _| 0.9 * (TAU * x * 2.5).sin()), old); let d = 1.0 + 4.0 * a; p.line(curve(&|x, _| 0.9 * ((TAU * x * 2.5).sin() * d).tanh() / d.tanh()), new); }
        Pic::Wobble => { p.line(curve(&|x, _| 0.85 * (TAU * x * 6.0).sin()), old); p.line(curve(&|x, _| (0.85 - 0.25 * a * (x * 23.0).sin().powi(2)) * (TAU * (x * 6.0 + 0.16 * a * (x * 17.0).sin())).sin()), new); }
        Pic::Husk => { p.line(curve(&|x, _| 0.7 * (TAU * x * 4.0).sin()), old); p.line(curve(&|x, i| { let s = (TAU * x * 4.0).sin(); 0.7 * s + grain(i) * 0.5 * a * s.max(0.0).powi(2) }), new); }
        Pic::Breath => { p.line(curve(&|x, _| two(x, 0.8, 0.8)), old); p.line(curve(&|x, i| two(x, 0.8, 0.8) + grain(i) * a * 0.75 * bump(x, 0.5, 0.075)), new); }
        Pic::Mic(lo, hi) => { let f = |x: f32, a: f32| 0.55 - 1.5 * a * (((lo - x) / 0.25).max(0.0).powi(2) + ((x - hi) / 0.2).max(0.0).powi(2)).min(1.2) + 0.35 * a * bump(x, hi - 0.12, 0.1); p.line(curve(&|x, _| f(x, 0.0)), old); p.line(curve(&|x, _| f(x, a)), new); }
        Pic::Room(size) => { let gap = 0.07 + 0.09 * size; for i in (0..10).rev() { let x = r.left() + (0.07 + i as f32 * gap) * r.width(); if x > r.right() - 2.0 { continue; } let v = if i == 0 { 0.95 } else { (0.25 + 0.65 * a) * (0.55 + 0.33 * size).powi(i) }; p.line_segment([pos2(x, mid - v * h), pos2(x, mid + v * h)], Stroke::new(3.0, if i == 0 { TRACK } else { tint })); } }
        Pic::Double => { p.line(curve(&|x, _| 0.6 * (TAU * x * 4.0).sin()), old); p.line(curve(&|x, _| 0.6 * (TAU * (x - 0.06 * a - 0.02) * 4.05).sin() * (0.35 + 0.65 * a)), new); }
        Pic::Hiss => { p.line(curve(&|x, _| two(x, 0.8, 0.8)), old); p.line(curve(&|x, i| two(x, 0.8, 0.8) + grain(i) * a * 0.32), new); }
    }
}

const LOW: f32 = 70.0; const HIGH: f32 = 420.0;
/// The pitch of ordinary voices on one line, with you in green and the voice in yellow. Dragging moves the voice. `you` is 0 until it is known.
pub fn ladder(ui: &mut Ui, you: f32, name: &str, pitch: &mut f32, live: Option<(f32, f32)>) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 128.0), Sense::hover()); let p = ui.painter().clone();
    let x = |hz: f32| rect.left() + 14.0 + (hz / LOW).ln() / (HIGH / LOW).ln() * (rect.width() - 28.0); let hz = |x: f32| LOW * ((x - rect.left() - 14.0) / (rect.width() - 28.0) * (HIGH / LOW).ln()).exp();
    let y = rect.top() + 66.0; let base = if you > 0.0 { you } else { 150.0 };
    // Each group is widest where most of its voices are.
    for (lo, hi, t) in [(82.0f32, 155.0f32, "Most men"), (160.0, 260.0, "Most women"), (262.0, 390.0, "Children")] {
        let mut m = Mesh::default(); const N: u32 = 32;
        for i in 0..=N { let u = i as f32 / N as f32; let px = egui::lerp(x(lo)..=x(hi), u); let w = 13.0 * (PI * u).sin(); let c = mix(PANEL, TRACK, (PI * u).sin()); m.colored_vertex(pos2(px, y - w), c); m.colored_vertex(pos2(px, y + w), c); if i > 0 { let k = 2 * i; m.add_triangle(k - 2, k - 1, k); m.add_triangle(k - 1, k, k + 1); } }
        p.add(m); p.text(pos2((x(lo) + x(hi)) / 2.0, y), Align2::CENTER_CENTER, t, body(13.5), TEXT);
    }
    p.hline(rect.x_range(), y + 20.0, Stroke::new(1.0, LINE));
    if let Some((a, b)) = live { for (v, c, o) in [(a, YOU, -20.0), (b, VOICE, 20.0)] { if v > LOW && v < HIGH { p.circle_filled(pos2(x(v), y + o), 4.0, c); } } }
    let now = base * 2f32.powf(*pitch / 12.0); let vx = x(now.clamp(LOW, HIGH)); let before = *pitch;
    let r = ui.interact(Rect::from_center_size(pos2(vx, y + 8.0), vec2(34.0, 84.0)), ui.scope_id().with("ladder"), Sense::click_and_drag());
    if r.dragged() && let Some(q) = r.interact_pointer_pos() { *pitch = ((12.0 * (hz(q.x).clamp(LOW, HIGH) / base).log2()) * 10.0).round() / 10.0; }
    if r.double_clicked() { *pitch = 0.0; }
    if r.has_focus() { ui.input_mut(|i| { if i.consume_key(Modifiers::NONE, Key::ArrowRight) { *pitch += 0.5; } if i.consume_key(Modifiers::NONE, Key::ArrowLeft) { *pitch -= 0.5; } }); ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { horizontal_arrows: true, ..Default::default() })); }
    *pitch = pitch.clamp(-24.0, 24.0);
    let yx = x(base.clamp(LOW, HIGH)); let green = if you > 0.0 { YOU } else { mix(GROUND, YOU, 0.45) };
    let head = |x: f32, up: bool, c: Color32| { let (a, b) = if up { (y - 17.0, y - 27.0) } else { (y + 17.0, y + 28.0) }; p.add(egui::Shape::convex_polygon(vec![pos2(x, a), pos2(x - 7.0, b), pos2(x + 7.0, b)], c, Stroke::NONE)); };
    head(yx, true, green); head(vx, false, if r.hovered() || r.dragged() || r.has_focus() { mix(VOICE, Color32::WHITE, 0.3) } else { VOICE });
    let text = |x: f32, y: f32, t: String, c: Color32| { let g = p.layout_no_wrap(t, strong(15.0), c); let left = (x - g.size().x / 2.0).min(rect.right() - g.size().x).max(rect.left()); p.galley(pos2(left, y), g, c); };
    text(yx, rect.top() + 14.0, if you > 0.0 { format!("You, {you:.0} Hz") } else { "Talk for a moment and you appear here".into() }, green);
    text(vx, y + 32.0, if you > 0.0 { format!("{name}, {now:.0} Hz") } else { name.to_string() }, VOICE);
    r.widget_info(|| WidgetInfo::slider(true, *pitch as f64, "Pitch")); r.on_hover_cursor(CursorIcon::Grab).on_hover_text("Drag to where the voice should be. Double-click to use your own height.");
    before != *pitch
}
