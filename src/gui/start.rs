//! The first steps: from a fresh install to a voice that arrives in Discord. Mynah does the settings, the person only talks and chooses.
use super::{app::*, art::{Art, EAR, HEAD}, pages::*, widgets::*};
use eframe::egui::*;
use mynah::{cable, live::*, store::DONE};
use std::sync::atomic::Ordering::Relaxed;

const STEPS: [&str; 4] = ["Microphone", "Voice", "Pitch", "Discord and games"];
/// Where people find voices. Opened in the browser, and Mynah notices what is downloaded.
const SHELF: &str = "https://huggingface.co/models?search=rvc";
/// Usual speaking pitches in Hz, for voices that do not say how high they are.
const HEIGHTS: [(&str, f32); 3] = [("Deep, like most men", 110.0), ("In between", 155.0), ("High, like most women", 205.0)];

impl App {
    pub(super) fn start_page(&mut self, ui: &mut Ui) {
        let full = ui.max_rect(); let rect = full.shrink2(vec2(56.0, 36.0)); let ctx = ui.ctx().clone(); let sh = self.live.shared.clone(); let m = &sh.meters;
        let state = sh.state.lock().clone(); let talking = m.talking.load(Relaxed); let step = self.step.min(3); let none = self.voice().is_none();

        // Where you are, and the way back to a step.
        let w = (rect.width() - 36.0) / 4.0;
        for (i, n) in STEPS.iter().enumerate() {
            let r = Rect::from_min_size(rect.min + vec2(i as f32 * (w + 12.0), 0.0), vec2(w, 34.0)); let open = i <= step || i == 1 || !none; let resp = ui.interact(r, Id::unique(("step", i)), if open { Sense::click() } else { Sense::hover() });
            ui.painter().rect_filled(r.with_max_y(r.top() + 4.0), 2, if i <= step { VOICE } else { TRACK }); ui.painter().text(r.left_bottom(), Align2::LEFT_BOTTOM, n, if i == step { strong(15.0) } else { body(15.0) }, if i == step { TEXT } else { DIM });
            resp.widget_info(|| WidgetInfo::selected(Role::Tab, open, i == step, *n)); if open && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() { self.go(i); }
        }

        // You, the bird, and the ear: the part that this step is about is lit.
        let pic = Rect::from_min_max(rect.min + vec2(0.0, 64.0), pos2(rect.left() + rect.width() * 0.4, rect.bottom() - 70.0)); let p = ui.painter().clone(); let bird = self.voice().map_or(0, |v| self.bird(&v.id));
        match step {
            0 => { let b = self.art.fit(&ctx, HEAD, pic.with_max_x(pic.right() - 90.0), vec2(0.0, 0.5)); let a = Art::mouth(b); self.picture.ribbon(&p, a + vec2(8.0, 0.0), pos2(pic.right() + 30.0, a.y), 44.0, false, YOU); self.art.draw(&p, HEAD, b, mix(YOU, Color32::WHITE, 0.25)); }
            1 => { let b = self.art.fit(&ctx, bird, pic.shrink(10.0), vec2(0.4, 0.5)); self.art.draw(&p, bird, b, if none { Color32::from_gray(90) } else { Color32::WHITE }); }
            2 => { let b = self.art.fit(&ctx, bird, pic.with_max_x(pic.right() - 90.0).shrink(10.0), vec2(0.0, 0.5)); let a = Art::beak(bird, b); self.picture.ribbon(&p, a + vec2(4.0, 0.0), pos2(pic.right() + 30.0, a.y), 44.0, true, VOICE); self.art.draw(&p, bird, b, Color32::WHITE); }
            _ => { let b = self.art.fit(&ctx, EAR, pic.with_min_x(pic.left() + 110.0).shrink2(vec2(20.0, 40.0)), vec2(0.6, 0.5)); self.picture.ribbon(&p, pos2(pic.left(), b.center().y - b.height() * 0.06), pos2(b.left() + b.width() * 0.13, b.center().y - b.height() * 0.06), 44.0, true, VOICE); self.art.draw(&p, EAR, b, Color32::from_rgb(0xD8, 0xDA, 0xD0)); }
        }

        let words = Rect::from_min_max(pos2(pic.right() + 64.0, rect.top() + 72.0), pos2(rect.right(), rect.bottom() - 70.0));
        at(ui, words, |ui| { ScrollArea::vertical().id_salt(("first", step)).auto_shrink([false, false]).show(ui, |ui| { ui.set_max_width(ui.available_width().min(560.0)); match step {
            0 => {
                title(ui, "Say something"); ui.add_space(4.0); text(ui, "Mynah changes your voice while you talk. First it has to hear you."); ui.add_space(14.0);
                heading(ui, "You talk into"); self.mic_picker(ui); meter(ui, "in", m.input.get(), YOU, talking); let e = sh.input_error.lock().clone(); let heard = sh.heard_seconds() > 0.5;
                if !e.is_empty() { note(ui, &e, ALERT); } else if talking || heard { ui.label(RichText::new("Mynah hears you.").font(strong(15.0)).color(YOU)); } else { note(ui, "The bar should move when you talk. If it does not, choose another microphone.", DIM); }
            }
            1 => self.first_voice(ui, none),
            2 => self.first_pitch(ui, &state, none),
            _ => {
                let bad = sh.output_error.lock().clone(); let cable = sh.devices.load().output(&self.cfg.settings.output).is_some_and(|d| d.full.contains("CABLE"));
                title(ui, "Send it to your friends"); ui.add_space(4.0);
                if bad.contains("VB-CABLE") || !cable && !cable::driver() {
                    text(ui, "Discord and games listen to a microphone. VB-CABLE is a free one made of software: Mynah talks into it, and they listen to it."); ui.add_space(8.0); self.cable(ui, true); note(ui, "Windows asks for permission once. Restart the PC afterwards, then open Mynah again.", DIM);
                } else {
                    if cable { ui.label(RichText::new("VB-CABLE is installed, and Mynah talks into it.").font(strong(15.0)).color(YOU)); } else { note(ui, "Your voice goes somewhere else right now. Choose CABLE Input here.", ALERT); } self.out_picker(ui); ui.add_space(12.0);
                    heading(ui, "In Discord"); text(ui, "Open User Settings, then Voice & Video. Set the input device to CABLE Output. Set noise suppression to None, because it cuts pieces out of a changed voice."); ui.add_space(8.0);
                    heading(ui, "In a game"); text(ui, "Open its voice chat settings and choose CABLE Output as the microphone. Some games only use the default microphone of Windows. For those, choose CABLE Output in the Windows sound settings.");
                }
            }
        } }); });

        // What the computer is busy with meanwhile, and the way on.
        at(ui, Rect::from_min_max(pos2(rect.left(), rect.bottom() - 40.0), rect.max), |ui| { ui.horizontal(|ui| {
            let (t, part) = match &state {
                State::Fetching(a, b, pace) => (format!("Getting NVIDIA's files, {} of {} MB{}", a / 1_000_000, b / 1_000_000, match pace { Some(p) if *p > 1_000.0 => format!(", {}", left((b - a) as f32 / p)), _ => String::new() }), *a as f32 / (*b).max(1) as f32),
                State::Preparing(a, b) => ("Getting ready for your graphics card, about a minute, once".into(), *a as f32 / (*b).max(1) as f32), State::Failed(e) => (e.clone(), -1.0), _ => (String::new(), -1.0) };
            if !t.is_empty() { ui.allocate_ui(vec2(rect.width() - 330.0, 36.0), |ui| ui.vertical(|ui| { ui.set_width(rect.width() - 330.0); ui.spacing_mut().item_spacing.y = 4.0; ui.add(Label::new(RichText::new(t).size(13.5).color(if part < 0.0 { ALERT } else { DIM })).truncate()); if part >= 0.0 { bar(ui, part, VOICE); } })); if part < 0.0 && button(ui, icon::RESET, "Try again", false, VOICE).clicked() { self.live.reload(); } }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ok = match step { 0 => sh.input_error.lock().is_empty(), 1 | 2 => !none, _ => true };
                if ui.add_enabled_ui(ok, |ui| button_wide(ui, "", if step == 3 { "Start talking" } else { "Next" }, ok, VOICE, 128.0)).inner.clicked() { if step == 3 { self.leave(); } else { self.go(step + 1); } }
                if step > 0 && button(ui, "", "Back", false, VOICE).clicked() { self.go(step - 1); }
                if step < 3 && ui.add(Button::new(RichText::new("Skip").color(DIM)).frame(false)).on_hover_text("The first steps stay in Settings, under Help.").clicked() { self.leave(); }
            });
        }); });
    }
    /// Whether the first steps are still going on, also while another page is open.
    pub(super) fn touring(&self) -> bool { self.cfg.first.is_some_and(|i| i < DONE) }
    pub(super) fn go(&mut self, i: usize) { self.step = i; self.cfg.first = Some(i); self.remember(); if i == 2 && !self.sound.fitted { self.live.shared.heard.lock().clear(); } }
    fn leave(&mut self) { self.cfg.first = Some(DONE); self.page = Page::Talk; self.push(); }

    fn first_voice(&mut self, ui: &mut Ui, none: bool) {
        let ctx = ui.ctx().clone(); title(ui, match self.voices.len() { _ if none => "Choose who you sound like", 1 => "Your first voice is here", _ => "Choose your voice" }); ui.add_space(4.0);
        if !none {
            text(ui, "Press Next, and Mynah sets its pitch to yours."); ui.add_space(8.0); let mut pick = None;
            for v in self.voices.iter().take(6) { if menu_row(ui, &v.name, "", v.id == self.cfg.settings.voice).clicked() { pick = Some(v.id.clone()); } } if let Some(p) = pick { self.choose(p); } ui.add_space(10.0);
        } else { text(ui, "Mynah comes without voices. A voice is a .pth file, and there are three ways to get one."); ui.add_space(10.0); }
        let mut add = None;
        if !self.nearby.is_empty() { heading(ui, "In your downloads"); for p in &self.nearby { ui.horizontal(|ui| { if button(ui, icon::PLUS, "Add", none, VOICE).clicked() { add = Some(p.clone()); } ui.add(Label::new(p.file_stem().unwrap_or_default().to_string_lossy()).truncate()); }); } ui.add_space(12.0); }
        if let Some(p) = add { self.nearby.retain(|n| *n != p); self.arrive(p); }
        heading(ui, "You have a voice file"); text(ui, "Drop the .pth or .zip on this window, double-click it in Explorer, or choose it here."); if button(ui, icon::OPEN, "Choose the file", none && self.nearby.is_empty(), VOICE).clicked() { self.add_voice(&ctx); } ui.add_space(12.0);
        heading(ui, "Find one online"); text(ui, "Open a voice you like and download its .pth file, and the .index file if it has one. When it is done, Mynah asks to add it. Use voices of people who agreed to it."); if button(ui, "", "Look on Hugging Face", false, VOICE).clicked() { self.cfg.notice = true; ctx.open_url(OpenUrl::new_tab(SHELF)); } ui.add_space(12.0);
        heading(ui, "Make one yourself"); text(ui, "From three minutes or more of somebody talking. It takes about half an hour, most of it waiting."); if button(ui, icon::WAVE, "Make a voice", false, VOICE).clicked() { self.page = Page::Make; }
    }

    fn first_pitch(&mut self, ui: &mut Ui, state: &State, none: bool) {
        let Some(v) = self.voice().cloned() else { return }; let sh = self.live.shared.clone(); let name = short(&v.name); let set = self.sound.fitted || self.sound.tune.pitch.abs() > 0.05; // also a pitch chosen by hand, which stays as it is
        title(ui, &format!("Set {name} to your voice")); ui.add_space(4.0);
        if *state != State::Ready { sh.heard.lock().clear(); text(ui, if none { "" } else { "Your graphics card is still getting ready. This step goes on by itself when it is done." }); if !matches!(state, State::Failed(_)) { ui.spinner(); } return; }
        if self.sound.natural <= 0.0 && !set {
            text(ui, &format!("How does {name} sound when they talk normally?")); ui.add_space(4.0); for (n, hz) in HEIGHTS { if button_wide(ui, "", n, false, VOICE, 240.0).clicked() { self.sound.natural = hz; sh.heard.lock().clear(); self.push(); } } return;
        }
        if !set {
            let have = sh.heard_seconds(); text(ui, "Now talk the way you normally do, about anything. Mynah measures how high your voice is."); ui.add_space(6.0); bar(ui, have / TALK, YOU); note(ui, &if have > 0.0 { format!("{:.0} of {TALK:.0} seconds", have.min(TALK).floor()) } else { "Waiting for you to talk".into() }, DIM); return;
        }
        let t = self.sound.tune.pitch; text(ui, &if t.abs() < 0.5 { format!("Done. You and {name} speak at about the same height.") } else { format!("Done. {name} speaks {:.0} semitones {} than you, and Mynah moves your voice there.", t.abs(), if t > 0.0 { "higher" } else { "lower" }) });
        let r = self.sound.tune.range; if (r - 1.0).abs() > 0.05 { text(ui, &format!("It also makes the ups and downs of your voice {}, because {name} talks {} than you.", if r > 1.0 { "bigger" } else { "smaller" }, if r > 1.0 { "livelier" } else { "more evenly" })); } ui.add_space(12.0);
        heading(ui, "Hear it"); text(ui, "Put on headphones, turn this on and talk."); let mut ch = false; let on = self.cfg.settings.monitor_on;
        ui.horizontal(|ui| { if button(ui, icon::EAR, if on { "Stop listening" } else { "Hear myself" }, on, VOICE).clicked() { self.cfg.settings.monitor_on = !on; ch = true; } if on { meter(ui, "me", sh.meters.output.get(), VOICE, true); } }); let e = sh.monitor_error.lock().clone(); if on && !e.is_empty() { note(ui, &e, ALERT); } ui.add_space(12.0);
        heading(ui, "Not right yet?"); ui.horizontal(|ui| { for (n, d) in [("A little lower", -1.0), ("A little higher", 1.0)] { if button(ui, "", n, false, VOICE).clicked() { self.sound.tune.pitch = (self.sound.tune.pitch + d).clamp(-24.0, 24.0); ch = true; } } if button(ui, icon::RESET, "Measure again", false, VOICE).clicked() { self.sound.fitted = false; self.sound.tune.pitch = 0.0; self.sound.natural = 0.0; sh.heard.lock().clear(); ch = true; } });
        if ch { self.push(); }
    }
}
