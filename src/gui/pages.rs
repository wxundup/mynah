//! The pages. Each answers one question: is it working, who do I sound like, how do I make it fit me, how does it sound, how does it work, what is plugged in.
use super::{app::*, art::{self, Art, EAR, FOLDS, HEAD, MIC, Pic, ladder, picture}, scene, widgets::*};
use eframe::egui::*;
use mynah::{convert::{PitchModel, Timing}, fit, fx::{Fx, MicKind}, live::*, setup::Embedder, store::{self, Sound, keys}, update};
use std::{path::PathBuf, sync::atomic::Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq)]
pub enum Page { Talk, Voices, Fit, Sound, How, Setup, /// Opened from Voices, and the first steps.
    Make, Start }
pub const PAGES: [(Page, &str, &str); 6] = [(Page::Talk, icon::CHAT, "Talk"), (Page::Voices, icon::BIRD, "Voices"), (Page::Fit, icon::FITS, "Fit to me"), (Page::Sound, icon::SLIDERS, "Sound"), (Page::How, icon::BOOK, "How it works"), (Page::Setup, icon::GEAR, "Settings")];

const SPEEDS: [(&str, &str, Timing); 4] = [
    ("Fastest", "Lowest delay. The first sound of a word is a little rougher.", Timing { block_ms: 20, look_ms: 0.0, fade_ms: 10.0 }),
    ("Balanced", "Close to the best sound, at a delay you hardly notice.", Timing { block_ms: 20, look_ms: 20.0, fade_ms: 10.0 }),
    ("Best sound", "Hears a little further ahead before it speaks.", Timing { block_ms: 20, look_ms: 60.0, fade_ms: 10.0 }),
    ("While gaming", "Asks the graphics card half as often, so a busy game disturbs it less.", Timing { block_ms: 40, look_ms: 20.0, fade_ms: 10.0 }),
];
const MICS: [(MicKind, &str, f32, f32); 5] = [(MicKind::Studio, "Studio condenser", 0.02, 0.98), (MicKind::Dynamic, "Broadcast dynamic", 0.14, 0.84), (MicKind::Headset, "Gaming headset", 0.24, 0.74), (MicKind::Laptop, "Laptop", 0.34, 0.68), (MicKind::Phone, "Phone", 0.42, 0.58)];

/// Things to read aloud. Every sound of English comes by, in the way people really talk.
pub const LINES: [&str; 40] = [
    "Okay, give me a second, I just have to find my headphones.", "She sells the good oranges at the corner, but only before noon.", "Wait, wait, wait. Did you actually see that?", "I thought the weather would clear up by Thursday, and of course it didn't.",
    "Five quick foxes jumped over the frozen pond without a sound.", "Can you hear me? I think my microphone was on the wrong side.", "Honestly, that was the best sandwich I have had all year.", "Go left, go left! No, the other left!",
    "We could leave at eight and be there long before everybody else.", "My brother bought a huge yellow jacket, and now he never takes it off.", "Shh. Say this one really quietly, as if somebody is asleep next door.", "The judge changed her mind about the bridge at the very last minute.",
    "I'm not angry, I'm just very, very disappointed.", "How much would it cost to fix the roof of the old boathouse?", "Three thin thieves thought about a thousand thick thumbs.", "Hey! Over here! Say this one loudly, across a busy street!",
    "The whole team worked through the night, and nobody complained once.", "Zoe's puzzle has a missing piece, which is driving her crazy.", "If you turn the volume down a bit, I can tell you the rest.", "He laughed so hard that he dropped his coffee on the carpet.",
    "Most of the shops are closed, but the little bakery stays open.", "Why would anyone paint a kitchen dark purple on purpose?", "Alright, one more round, and then I really have to go to bed.", "The measure of a good garage is how easily you can find a hammer.",
    "I usually wake up early, make some tea, and stare out of the window.", "Which witch wished for a wide wooden wheelbarrow?", "That is a lovely song. Who sings it?", "Oh no. Oh no, no, no. Please tell me you saved the file.",
    "They walked along the river until the path simply stopped.", "You owe me ten dollars and a proper apology.", "Bring a warm coat, some good boots, and enough food for two days.", "It rained on the parade, and everyone danced anyway.",
    "Is it just me, or is this elevator going sideways?", "The young engineer drew a tiny engine on the edge of the page.", "Sure, sure. And I'm the queen of England.", "Let me think. No. Let me think a little longer.",
    "Fresh fish, fried onions and fennel, for only four pounds fifty.", "I missed the bus, so I ran the whole way and arrived first.", "Good night, everyone. Thanks for playing, that was a lot of fun.", "Now say something of your own, whatever you like, for as long as you like.",
];
/// How much of your voice is enough, in seconds.
pub(super) const ENOUGH: f32 = 300.0; const LEAST: f32 = 45.0;

/// Fills one place on the page and leaves the rest of the layout alone.
pub(super) fn at(ui: &mut Ui, r: Rect, f: impl FnOnce(&mut Ui)) { let mut c = ui.new_child(UiBuilder::new().max_rect(r).layout(Layout::top_down(Align::Min))); c.set_clip_rect(r.expand(3.0).intersect(ui.clip_rect())); f(&mut c); }
pub(super) fn title(ui: &mut Ui, t: &str) { ui.add(Label::new(RichText::new(t).font(strong(28.0)).color(TEXT)).wrap()); }
pub(super) fn text(ui: &mut Ui, t: &str) { ui.add(Label::new(RichText::new(t).size(15.5).line_height(Some(22.0)).color(mix(DIM, TEXT, 0.45))).wrap()); }
/// Downloaded voices can have names as long as a sentence.
pub(super) fn short(n: &str) -> String { let n = n.trim_end_matches(" for me"); if n.chars().count() > 26 { format!("{}…", n.chars().take(25).collect::<String>().trim_end()) } else { n.into() } }
pub(super) fn left(s: f32) -> String { match (s / 60.0).round() as u32 { 0 => "less than a minute left".into(), 1 => "about a minute left".into(), m @ 2..=90 => format!("about {m} minutes left"), m => format!("about {} hours left", (m + 30) / 60) } }
pub(super) fn clock(s: f32) -> String { format!("{}:{:02}", s as u32 / 60, s as u32 % 60) }
pub(super) fn bar(ui: &mut Ui, part: f32, tint: Color32) { let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover()); ui.painter().rect_filled(r, 3, TRACK); ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * part.clamp(0.0, 1.0)), 3, tint); }

impl App {
    pub(super) fn talk(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect(); let ctx = ui.ctx().clone(); let sh = self.live.shared.clone(); let m = &sh.meters;
        let set = sh.settings.load_full(); let state = sh.state.lock().clone(); let talking = m.talking.load(Relaxed); let tape = sh.tape_on.load(Relaxed);
        let name = self.voice().map(|v| v.name.clone()).unwrap_or_default(); let none = self.voice().is_none();
        let (bad_out, bad_in) = (sh.output_error.lock().clone(), if tape { String::new() } else { sh.input_error.lock().clone() });

        let (mut line, mut c) = (String::new(), DIM); let mut head = format!("Talk, and they hear {name}");
        match &state {
            _ if set.muted => { head = "You are muted".into(); line = "Nobody hears anything until you press Unmute.".into(); c = ALERT; }
            _ if set.bypass => { head = "They hear your real voice".into(); line = "Press My real voice again to switch back.".into(); c = ALERT; }
            State::NoVoice => { head = "First, choose who you want to sound like".into(); line = "Mynah plays RVC voices. Drop a .pth or .zip file into this window, or press Add a voice.".into(); }
            State::Fetching(a, b, pace) => {
                head = "Getting NVIDIA's files".into(); let part = format!("{} of {} MB", a / 1_000_000, b / 1_000_000);
                line = match pace { None => format!("{part}. Your graphics card needs them for the voices. This happens once."), Some(p) if *p < 1_000.0 && a < b => { c = ALERT; format!("{part}. Nothing is arriving right now. Check your internet connection. Mynah keeps trying.") } Some(p) => format!("{part} at {:.1} MB a second, {}. This happens once.", p / 1e6, left((b - a) as f32 / p.max(1.0))) };
            }
            State::Preparing(a, b) => { head = "Getting ready for your graphics card".into(); line = format!("Step {} of {b}. This takes about a minute and only happens once.", a + 1); }
            State::Loading => { head = format!("Waking up {name}"); }
            State::Failed(e) => { head = if none { "Mynah is not ready yet".into() } else { format!("{name} did not start") }; line = e.clone(); c = ALERT; }
            State::Ready if !bad_out.is_empty() => { head = "Your voice has nowhere to go yet".into(); line = "Look at the ear on the right.".into(); c = ALERT; }
            State::Ready if !bad_in.is_empty() => { head = "Mynah cannot hear you yet".into(); line = "Look at the microphone on the left.".into(); c = ALERT; }
            State::Ready => line = format!("Your friends hear you {:.0} ms after you speak.", sh.delay_ms()),
        }
        let foot = 158.0; let col = rect.width() / 3.0;
        at(ui, Rect::from_min_max(rect.min + vec2(32.0, 26.0), pos2(rect.right() - 32.0, rect.top() + 104.0)), |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.add(Label::new(RichText::new(head).font(strong(32.0)).color(TEXT)).truncate());
            ui.horizontal(|ui| { ui.add(Label::new(RichText::new(line).size(16.0).color(c)).truncate()); if matches!(state, State::Failed(_)) && button(ui, icon::RESET, "Try again", false, VOICE).clicked() { self.live.reload(); } });
        });

        // You, the bird that repeats you, and the ear that hears it.
        let p = ui.painter().clone(); let stage = Rect::from_min_max(pos2(rect.left(), rect.top() + 112.0), pos2(rect.right(), rect.bottom() - foot - 6.0));
        let place = |i: usize, k: usize, w: f32, h: f32| { let mid = pos2(rect.left() + col * (k as f32 + 0.5), stage.center().y); self.art.fit(&ctx, i, Rect::from_center_size(mid, vec2(col * w, stage.height() * h)), vec2(0.5, 0.5)) };
        let bird = self.voice().map_or(0, |v| self.bird(&v.id)); let level = |v: f32| ((v + 50.0) / 38.0).clamp(0.0, 1.0);
        let (you, ear) = (place(HEAD, 0, 0.8, 1.0).translate(vec2(-col * 0.08, 0.0)), place(EAR, 2, 0.66, 0.62).translate(vec2(col * 0.1, 0.0)));
        let mut me = place(bird, 1, 0.72, 0.86); if !set.muted { me = me.translate(vec2(0.0, -4.0 * level(m.output.get()))); }
        let going = state == State::Ready && !set.muted; let (from, to) = (Art::mouth(you) + vec2(8.0, 0.0), pos2(ear.left() + ear.width() * 0.13, ear.top() + ear.height() * 0.44));
        let hear = if bad_in.is_empty() { YOU } else { mix(GROUND, ALERT, 0.8) };
        if set.bypass { self.picture.ribbon(&p, from, to, 30.0, true, YOU); }
        else { self.picture.ribbon(&p, from, me.left_center() + vec2(me.width() * 0.4, 0.0), 40.0, false, hear); if going { self.picture.ribbon(&p, Art::beak(bird, me) + vec2(4.0, 0.0), to, 40.0, true, if bad_out.is_empty() { VOICE } else { ALERT }); } }
        self.art.draw(&p, HEAD, you, mix(YOU, Color32::WHITE, 0.25));
        if talking { let g = level(m.input.get()); for k in 1..=2 { p.circle_stroke(Art::larynx(you), 7.0 * k as f32 + 5.0 * g, Stroke::new(2.0, YOU.gamma_multiply(g * (1.1 - 0.4 * k as f32)))); } }
        self.art.draw(&p, bird, me, if none || set.bypass { Color32::from_gray(70) } else if set.muted || state != State::Ready { Color32::from_gray(130) } else { Color32::WHITE });
        self.art.draw(&p, EAR, ear, if set.muted { Color32::from_gray(90) } else { Color32::from_rgb(0xD8, 0xDA, 0xD0) });

        // Under each of them, the one thing there is to choose.
        let cell = |k: usize| Rect::from_min_size(pos2(rect.left() + col * k as f32 + 32.0, rect.bottom() - foot), vec2(col - 64.0, foot - 8.0));
        at(ui, cell(0), |ui| {
            heading(ui, "You talk into"); self.mic_picker(ui); meter(ui, "in", m.input.get(), YOU, talking); ui.add_space(2.0);
            if !bad_in.is_empty() { note(ui, &bad_in, ALERT); } else { note(ui, if tape { "A sound file is playing in place of your microphone." } else if talking { "Mynah hears you." } else { "Say something. The green wave should move." }, DIM); }
        });
        at(ui, cell(1), |ui| {
            if none { heading(ui, "Nobody yet"); } else { ui.add(Label::new(RichText::new(&name).font(strong(17.0))).truncate()); }
            let w = ui.available_width();
            if none { if button_wide(ui, icon::PLUS, "Add a voice", true, VOICE, w).clicked() { self.add_voice(ui.ctx()); } }
            else { if button_wide(ui, icon::BIRD, "Change voice", false, VOICE, w).clicked() { self.page = Page::Voices; } }
            ui.add_space(6.0);
            let (a, pitch) = (self.my_pitch(), self.sound.tune.pitch);
            if none { note(ui, "The bird repeats everything you say in the voice you give it.", DIM); }
            else if a > 0.0 && pitch.abs() < 0.05 && !self.sound.fitted { note(ui, "It speaks at your own height now. Set the height of the voice under Voices.", DIM); }
            else { note(ui, "It repeats what you say, the way you say it.", DIM); }
        });
        at(ui, cell(2), |ui| {
            heading(ui, "They hear you through"); self.out_picker(ui); meter(ui, "out", m.output.get(), VOICE, true); ui.add_space(2.0);
            if !bad_out.is_empty() { note(ui, &bad_out, ALERT); self.cable(ui, true); }
            else if sh.devices.load().output(&self.cfg.settings.output).is_some_and(|d| d.full.contains("CABLE")) { note(ui, "In Discord or your game, open the voice settings and choose CABLE Output as the microphone.", TEXT); }
            else { note(ui, "This plays out loud. For Discord or a game, choose CABLE Input here.", DIM); }
        });
    }

    pub(super) fn voices_page(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect().shrink2(vec2(32.0, 26.0)); let ctx = ui.ctx().clone(); let wall = 344.0;
        if self.voices.is_empty() {
            let r = self.art.fit(&ctx, 0, rect.with_min_x(rect.left() + wall + 80.0).shrink(20.0), vec2(0.5, 0.5)); self.art.draw(ui.painter(), 0, r, Color32::from_gray(110));
            at(ui, rect.with_max_x(rect.left() + wall + 40.0), |ui| {
                title(ui, "Give the bird a voice"); ui.add_space(4.0);
                text(ui, "A voice is a .pth file, usually with an .index file next to it. People share them on sites for RVC voices, or you make your own from recordings.");
                text(ui, "Drop the file or its .zip into this window, or choose it here."); ui.add_space(10.0);
                ui.horizontal(|ui| { if button(ui, icon::PLUS, "Add a voice", true, VOICE).clicked() { self.add_voice(&ctx); } if button(ui, icon::WAVE, "Make a voice", false, VOICE).clicked() { self.page = Page::Make; } });
            });
            return;
        }
        at(ui, rect.with_max_x(rect.left() + wall), |ui| {
            title(ui, "Voices"); ui.add_space(6.0); let mut pick = None; let room = ui.available_height() - 50.0;
            ScrollArea::vertical().max_height(room).auto_shrink([false, false]).show(ui, |ui| { ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 10.0); let w = (wall - 24.0) / 3.0;
                for v in &self.voices {
                    let on = v.id == self.cfg.settings.voice; let (r, resp) = ui.allocate_exact_size(vec2(w, 132.0), Sense::click()); let hot = ctx.animate_bool(resp.id, resp.hovered());
                    if on { ui.painter().rect_filled(r, 10, RAISED); } if resp.has_focus() { ui.painter().rect_stroke(r, 10, Stroke::new(1.5, VOICE), StrokeKind::Inside); }
                    let i = self.bird(&v.id); let b = self.art.fit(&ctx, i, Rect::from_min_size(r.min + vec2(10.0, 10.0 - 3.0 * hot), vec2(w - 20.0, 86.0)), vec2(0.5, 1.0));
                    self.art.draw(ui.painter(), i, b, if on || resp.hovered() { Color32::WHITE } else { Color32::from_gray(165) });
                    let g = WidgetText::from(RichText::new(&v.name).font(if on { strong(14.0) } else { body(14.0) }).color(if on { VOICE } else { TEXT })).into_galley(ui, Some(TextWrapMode::Truncate), w - 12.0, FontSelection::Default);
                    ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - 27.0), g, TEXT);
                    if v.epochs.starts_with("fitted") { let c = r.right_top() + vec2(-15.0, 15.0); ui.painter().circle_filled(c, 10.0, YOU); ui.painter().text(c, Align2::CENTER_CENTER, icon::ME, FontId::new(13.0, FontFamily::Name("fill".into())), GROUND); }
                    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &v.name));
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand); let resp = if v.epochs.starts_with("fitted") { resp.on_hover_text("Fitted to you") } else { resp };
                    if resp.clicked() { pick = Some(v.id.clone()); }
                }
            }); });
            if let Some(p) = pick { self.choose(p); }
            ui.add_space(6.0); ui.horizontal(|ui| { let w = (wall - 20.0) / 2.0; if button_wide(ui, icon::PLUS, "Add a voice", false, VOICE, w).clicked() { self.add_voice(&ctx); } if button_wide(ui, icon::WAVE, "Make a voice", false, VOICE, w).clicked() { self.page = Page::Make; } });
        });

        let right = rect.with_min_x(rect.left() + wall + 36.0); let Some(v) = self.voice().cloned() else {
            at(ui, right, |ui| { title(ui, "Choose who you sound like"); text(ui, "Click a bird on the left."); }); return };
        at(ui, right, |ui| { ScrollArea::vertical().id_salt("tune").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal(|ui| {
                let room = ui.available_width() - 330.0; ui.allocate_ui(vec2(room.max(120.0), 38.0), |ui| { ui.add(Label::new(RichText::new(&v.name).font(strong(28.0)).color(VOICE)).truncate()); });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let m = button(ui, icon::MORE, "", false, VOICE).on_hover_text("Rename, remove, another bird");
                    Popup::menu(&m).show(|ui| {
                        ui.set_min_width(180.0);
                        if menu_row(ui, "Rename", "", false).clicked() { self.ask = Some(Ask::Rename(v.id.clone(), v.name.clone())); ui.close(); }
                        if menu_row(ui, "Another bird", "", false).clicked() { let b = (self.bird(&v.id) + 1) % art::BIRDS; self.sound.bird = Some(b as u8); self.birds.insert(v.id.clone(), b); self.push(); }
                        if menu_row(ui, "Remove", "", false).clicked() { self.ask = Some(Ask::Delete(v.id.clone())); ui.close(); }
                    });
                    self.matching(ui);
                });
            });
            let sh = self.live.shared.clone(); let you = self.my_pitch(); let home = Sound::default().tune; let mut ch = false;
            let live = sh.meters.talking.load(Relaxed).then(|| (sh.meters.pitch_in.get(), sh.meters.pitch_out.get()));
            ui.add_space(6.0);
            ui.horizontal(|ui| { heading(ui, "How high it speaks"); ui.with_layout(Layout::right_to_left(Align::Center), |ui| { ch |= value(ui, &mut self.sound.tune.pitch, -24.0..=24.0, SEMI, true, 44.0); ui.label(RichText::new("Semitones from you").size(13.5).color(DIM)); }); });
            ch |= ladder(ui, you, &short(&v.name), &mut self.sound.tune.pitch, live);
            ui.add_space(10.0);
            let gap = 28.0; let w = (ui.available_width() - 2.0 * gap - 8.0) / 3.0; let tall = (ui.available_height() - 126.0).clamp(130.0, 330.0); let t = &mut self.sound.tune;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let card = |ui: &mut Ui, f: &mut dyn FnMut(&mut Ui, Rect)| { ui.vertical(|ui| { ui.set_width(w); let (r, _) = ui.allocate_exact_size(vec2(w, tall), Sense::hover()); f(ui, r); }); };
                card(ui, &mut |ui, r| {
                    let p = ui.painter().with_clip_rect(r); let b = self.art.fit(&ctx, HEAD, r.shrink(6.0), vec2(0.5, 0.5)); self.art.draw(&p, HEAD, b, YOU.gamma_multiply(0.38));
                    let k = 2f32.powf(-t.formant / 12.0); let m = Art::mouth(b); self.art.draw(&p, HEAD, Rect::from_min_max(m + (b.min - m) * k, m + (b.max - m) * k), VOICE.gamma_multiply(0.8));
                    ch |= slider(ui, "Size of the throat", "", &mut t.formant, -6.0..=6.0, home.formant, SEMI); note(ui, "Right is smaller and younger, left is bigger.", DIM);
                });
                card(ui, &mut |ui, r| {
                    // Your own last sentence, or an example until there is one.
                    let mut real = self.picture.melody(110); let some = real.iter().filter(|v| v.0 > 0.0).count() > 25;
                    if !some { real = (0..110).map(|i| { let x = i as f32 / 110.0; let on = !(0.42..0.5).contains(&x) && x > 0.04 && x < 0.95; (if on { 150.0 * (1.0 + 0.2 * (x * 9.0).sin() * (1.0 - 0.4 * x) + 0.05 * (x * 31.0).sin()) } else { 0.0 }, 0.0) }).collect(); }
                    let mid = { let v: Vec<f32> = real.iter().filter(|v| v.0 > 0.0).map(|v| v.0.ln()).collect(); v.iter().sum::<f32>() / v.len().max(1) as f32 };
                    let p = ui.painter().with_clip_rect(r); p.hline(r.x_range(), r.center().y, Stroke::new(1.0, LINE));
                    for (k, c, wd) in [(1.0, YOU.gamma_multiply(0.7), 2.0), (t.range, VOICE, 3.0)] {
                        let mut l = vec![]; for (i, v) in real.iter().enumerate() { if v.0 > 0.0 { l.push(pos2(lerp(r.x_range(), i as f32 / real.len() as f32), r.center().y - ((v.0.ln() - mid) * k * 1.05).clamp(-0.46, 0.46) * r.height())); } if (v.0 <= 0.0 || i + 1 == real.len()) && !l.is_empty() { p.line(std::mem::take(&mut l), Stroke::new(wd, c)); } }
                    }
                    ch |= slider(ui, "Ups and downs", "", &mut t.range, 0.0..=2.0, home.range, PERCENT); note(ui, "Left is flat, right makes your melody bigger. Notes you sing stay in tune.", DIM);
                });
                card(ui, &mut |ui, r| {
                    let p = ui.painter().with_clip_rect(r); let i = self.birds.get(&v.id).copied().unwrap_or(0); let r = r.shrink(6.0); let s = if v.rows > 0 { t.similarity } else { 0.0 }; let cut = r.left() + r.width() * (1.0 - s);
                    let (h, b) = (self.art.fit(&ctx, HEAD, r, vec2(0.5, 0.5)), self.art.fit(&ctx, i, r, vec2(0.5, 0.5)));
                    self.art.draw(&p.with_clip_rect(r.with_max_x(cut)), HEAD, h, mix(YOU, Color32::WHITE, 0.2)); self.art.draw(&p.with_clip_rect(r.with_min_x(cut)), i, b, Color32::WHITE); p.vline(cut, r.y_range(), Stroke::new(1.5, TEXT));
                    ui.add_enabled_ui(v.rows > 0, |ui| ch |= slider(ui, "Pull to the voice", "", &mut t.similarity, 0.0..=1.0, home.similarity, PERCENT));
                    note(ui, if v.rows > 0 { "Compares with its recordings. Very high can blur words." } else { "This voice came without an .index file, so there is nothing to compare with." }, DIM);
                });
            });
            if ch { self.push(); }
        }); });
    }

    pub(super) fn sound_page(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect().shrink2(vec2(32.0, 26.0)); let side = 208.0; let mut ch = false;
        at(ui, rect.with_max_x(rect.left() + side), |ui| { title(ui, "Sound"); ui.add_space(6.0); ch |= self.presets(ui); });
        let right = rect.with_min_x(rect.left() + side + 36.0);
        at(ui, right, |ui| { ScrollArea::vertical().id_salt("fx").auto_shrink([false, false]).show(ui, |ui| {
            let d = Fx::default(); let gap = 32.0; let w = (ui.available_width() - gap - 8.0) / 2.0; let f = &mut self.sound.fx; let t = &mut self.sound.tune;
            ui.horizontal(|ui| { heading(ui, "Tone"); ui.label(RichText::new("Left is bass, right is treble. Drag a dot up for more of it, down for less.").size(13.5).color(DIM)); });
            let tall = (ui.available_height() - 6.0 * 60.0 - 44.0).clamp(118.0, 230.0); ch |= scene::tone(ui, f, &self.picture.spectrum, tall); ui.add_space(8.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.vertical(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing.y = 6.0;
                    let mut on = t.wobble > 0.0; let mut v = if on { t.wobble } else { 1.0 };
                    if effect(ui, Pic::Wobble, "Throat wobble", "No two beats of your vocal cords are the same. This passes that on. Without it a voice sounds like a machine.", &mut on, &mut v, 0.0..=1.0, 1.0, PERCENT, None) { t.wobble = if on { v } else { 0.0 }; ch = true; }
                    ch |= effect(ui, Pic::Breath, "My own S, T and breaths", "Mixes in these sounds from your microphone. They carry no identity, but they are real.", &mut f.breath_on, &mut f.breath, 0.0..=1.0, d.breath, PERCENT, None);
                    ch |= effect(ui, Pic::Loudness, "My loudness", "Whisper and it whispers, shout and it shouts.", &mut f.dynamics_on, &mut f.dynamics, 0.0..=1.0, d.dynamics, PERCENT, None);
                    ch |= effect(ui, Pic::Soften, "Soften whistles", "Turns down whistling and metallic ringing the moment it appears.", &mut f.smooth_on, &mut f.smooth, 0.0..=1.0, d.smooth, PERCENT, None);
                    ch |= effect(ui, Pic::Sparkle, "Sparkle", "Adds the very highest sounds, which many voices lack.", &mut f.air_on, &mut f.air, 0.0..=1.0, d.air, PERCENT, None); });
                ui.vertical(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing.y = 6.0;
                    let shape = MICS.iter().find(|m| m.0 == f.mic).unwrap_or(&MICS[0]); let kind = &mut f.mic; let mut more = |ui: &mut Ui| { let mut c = false; for (k, n, ..) in MICS { if menu_row(ui, n, "", *kind == k).clicked() { *kind = k; c = true; } } c };
                    ch |= effect(ui, Pic::Mic(shape.2, shape.3), shape.1, "Makes it sound recorded with this kind of microphone. Press the name to choose another.", &mut f.mic_on, &mut f.mic_amount, 0.0..=1.0, d.mic_amount, PERCENT, Some(&mut more));
                    let size = &mut f.room_size; let now = *size; let mut more = |ui: &mut Ui| slider(ui, "Size of the room", "", size, 0.0..=1.0, d.room_size, PERCENT);
                    ch |= effect(ui, Pic::Room(now), "Room", "Echoes of a room, from a closet to a hall. Press the name to set its size.", &mut f.room_on, &mut f.room, 0.0..=1.0, d.room, PERCENT, Some(&mut more));
                    ch |= effect(ui, Pic::Hiss, "Room noise", "Voice models go perfectly silent between words. No real room does.", &mut f.noise_on, &mut f.noise, 0.0..=1.0, d.noise, PERCENT, None);
                    let (r, a, l, m) = (&mut f.ratio, &mut f.attack, &mut f.release, &mut f.makeup);
                    let mut more = |ui: &mut Ui| slider(ui, "Ratio", "", r, 1.0..=12.0, d.ratio, Unit { scale: 1.0, digits: 1, sign: false, unit: " : 1" }) | slider(ui, "Attack", "", a, 0.5..=60.0, d.attack, MS) | slider(ui, "Release", "", l, 20.0..=600.0, d.release, MS) | slider(ui, "Make-up gain", "", m, 0.0..=18.0, d.makeup, DB);
                    // Shown as an amount. Underneath it is the threshold of a compressor.
                    let mut amount = (-f.threshold / 50.0).clamp(0.0, 1.0);
                    if effect(ui, Pic::Even, "Even out", "Brings loud and quiet closer together, like a radio voice. Press the name for the compressor behind it.", &mut f.comp_on, &mut amount, 0.0..=1.0, -d.threshold / 50.0, PERCENT, Some(&mut more)) { f.threshold = -50.0 * amount; ch = true; }
                    ch |= effect(ui, Pic::Warmth, "Warmth", "Gentle overdrive, like a good preamp.", &mut f.warmth_on, &mut f.warmth, 0.0..=1.0, d.warmth, PERCENT, None);
                    let rate = &mut f.chorus_rate; let mut more = |ui: &mut Ui| slider(ui, "Speed", "", rate, 0.1..=5.0, d.chorus_rate, Unit { scale: 1.0, digits: 1, sign: false, unit: " Hz" });
                    ch |= effect(ui, Pic::Double, "Double", "A second voice a moment behind the first.", &mut f.chorus_on, &mut f.chorus, 0.0..=1.0, d.chorus, PERCENT, Some(&mut more)); });
            });
        }); });
        if ch { self.push(); }
    }

    fn presets(&mut self, ui: &mut Ui) -> bool {
        let own = |f: &Fx| Fx { matched: self.sound.fx.matched, matched_on: self.sound.fx.matched_on || f.matched_on, ..f.clone() };
        let ready: Vec<(String, Fx, bool)> = store::presets().into_iter().map(|(n, f)| (n.to_string(), own(&f), false)).chain(self.cfg.presets.iter().map(|(n, f)| (n.clone(), own(f), true))).collect();
        let now = ready.iter().find(|p| Fx { volume: self.sound.fx.volume, ..p.1.clone() } == self.sound.fx).map(|p| p.0.clone()); let mut picked = None; let mut drop = None;
        let room = ui.available_height() - 46.0;
        ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| { ui.spacing_mut().item_spacing.y = 3.0; for (n, f, mine) in &ready { ui.horizontal(|ui| {
            let on = now.as_ref() == Some(n); let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - if *mine { 36.0 } else { 6.0 }, 36.0), Sense::click());
            if on || resp.hovered() || resp.has_focus() { ui.painter().rect_filled(r, 7, if on { RAISED } else { PANEL }); }
            ui.painter().with_clip_rect(r).text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, n, if on { strong(15.0) } else { body(15.0) }, if on { VOICE } else { TEXT });
            resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, n)); if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() { picked = Some(f.clone()); }
            if *mine && ui.add(Button::new(RichText::new(icon::TRASH).color(DIM)).frame(false)).on_hover_text("Forget this one").clicked() { drop = Some(n.clone()); }
        }); } if now.is_none() { ui.horizontal(|ui| { ui.set_height(36.0); ui.add_space(12.0); ui.label(RichText::new("Your own mix").font(strong(15.0)).color(VOICE)); }); } });
        ui.add_space(4.0); let w = ui.available_width() - 6.0; if now.is_none() && button_wide(ui, icon::SAVE, "Save this mix", false, VOICE, w).clicked() { self.ask = Some(Ask::SavePreset(String::new())); }
        if let Some(n) = drop { self.cfg.presets.retain(|p| p.0 != n); return true; }
        if let Some(f) = picked { self.sound.fx = Fx { volume: self.sound.fx.volume, ..f }; return true; }
        false
    }

    /// With `make`, also what is needed to make a voice from nothing.
    pub(super) fn training_setup(&mut self, ui: &mut Ui, make: bool) {
        heading(ui, "Training tools");
        text(ui, match (make, self.tools.is_some()) {
            (true, true) => "One more download, about 350 MB: an open base voice that learns to be somebody else, and volunteers reading aloud, so that it learns to understand everyone.",
            (true, false) => "Mynah needs Python, PyTorch, Applio, an open base voice and recordings of volunteers to make a voice on this PC. The download is about 3.9 GB, once.",
            _ => "Mynah needs Python, PyTorch, Applio and two audio models to fit a voice on this PC. The download is about 3.5 GB.",
        });
        ui.add_space(8.0);
        if let Some(status) = &self.installing {
            let (stage, part) = status.lock().clone();
            text(ui, &stage);
            if part < 0.0 { ui.spinner(); } else { bar(ui, part, VOICE); }
            note(ui, "Keep Mynah open. You can use other pages while it installs.", DIM);
            return;
        }
        if let Some(error) = &self.install_error { text(ui, error); }
        let label = if self.install_error.is_some() { "Try again" } else { "Install training tools" };
        if button(ui, "", label, true, VOICE).clicked() {
            self.install_error = None;
            let status = std::sync::Arc::new(parking_lot::Mutex::new(("Starting download".to_owned(), -1.0)));
            self.installing = Some(status.clone());
            let (data, tx, ctx) = (self.paths.data.clone(), self.tx.clone(), ui.ctx().clone());
            std::thread::spawn(move || {
                let result = mynah::training::install(&data, make, &|stage, part| {
                    let mut last = status.lock();
                    if last.0 != stage || (part - last.1).abs() >= 0.01 || part == 1.0 {
                        *last = (stage.to_owned(), part);
                        ctx.request_repaint();
                    }
                });
                let _ = tx.send(Done::Installed(result));
                ctx.request_repaint();
            });
        }
    }

    pub(super) fn fit_page(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect().shrink2(vec2(32.0, 26.0)); let ctx = ui.ctx().clone();
        let Some(v) = self.voice().cloned() else { at(ui, rect, |ui| { title(ui, "Fit a voice to you"); text(ui, "You will need an RVC v2 voice and the recordings it was trained on."); ui.add_space(8.0); if button(ui, icon::PLUS, "Add a voice", true, VOICE).clicked() { self.add_voice(&ctx); } if self.tools.is_none() { ui.add_space(24.0); self.training_setup(ui, false); } }); return };
        let i = self.bird(&v.id); let left = rect.with_max_x(rect.left() + rect.width() * 0.46); let right = rect.with_min_x(rect.left() + rect.width() * 0.46 + 44.0); let p = ui.painter().clone();
        let job = self.job.as_ref().filter(|_| !self.making).map(|j| j.progress.lock().clone());

        // The picture: two drawings that slide into each other as the training gets better.
        let pic = Rect::from_min_max(left.min + vec2(0.0, 232.0), left.max); let near = match &job { Some(j) => j.curve.last().map_or(0.12, |k| (0.12 + 0.95 * (1.0 - k / j.curve[0])).clamp(0.12, 0.92)), None if v.epochs.starts_with("fitted") => 0.92, None => 0.12 };
        let near = ctx.animate_value_with_time(Id::unique("near"), near, 1.2); let w = pic.width();
        let h = self.art.fit(&ctx, HEAD, Rect::from_center_size(pos2(pic.left() + w * (0.24 + 0.14 * near), pic.center().y), vec2(w * 0.5, pic.height())), vec2(0.5, 0.5)); let b = self.art.fit(&ctx, i, Rect::from_center_size(pos2(pic.right() - w * (0.24 + 0.14 * near), pic.center().y), vec2(w * 0.46, pic.height() * 0.8)), vec2(0.5, 0.5));
        self.art.draw(&p, HEAD, h, mix(YOU, Color32::WHITE, 0.25)); self.art.draw(&p, i, b, Color32::WHITE);

        at(ui, left.with_max_y(pic.top() - 8.0), |ui| {
            let base = short(&v.name); title(ui, &if v.epochs.starts_with("fitted") { format!("{base} fits you") } else { format!("Fit {base} to you") }); ui.add_space(4.0);
            text(ui, "A voice model has only ever heard its own recordings. Your sounds are new to it, and where it has to guess, it turns blurry or robotic.");
            text(ui, "Here it practises on your sounds, so it has to guess less. The fitted voice is added next to this one, so you can compare them. The difference can be small.");
        });
        at(ui, right, |ui| { ScrollArea::vertical().id_salt("fit").auto_shrink([false, false]).show(ui, |ui| {
            if self.making { heading(ui, "Busy"); text(ui, "Mynah is making a voice. You can fit one when that is done."); return; }
            if let Some(j) = job { self.training(ui, &j); return; }
            if let Some((a, b)) = self.pair.clone() && self.voices.iter().any(|v| v.id == a) && self.voices.iter().any(|v| v.id == b) {
                heading(ui, "Hear the difference"); text(ui, "Turn on Hear myself below, talk, and switch between the two."); let now = self.cfg.settings.voice.clone(); let w = (ui.available_width() - 16.0) / 2.0;
                ui.horizontal(|ui| { if button_wide(ui, "", "Before", now == a, VOICE, w).clicked() { self.choose(a); } if button_wide(ui, icon::ME, "Fitted to me", now == b, VOICE, w).clicked() { self.choose(b); } }); ui.add_space(18.0);
            }
            let Some(tools) = self.tools.clone() else { self.training_setup(ui, false); return };
            let have = self.mine; let folder = self.cfg.recordings.iter().find(|r| r.0 == v.id).map(|r| r.1.clone());
            if let Some(d) = &folder && self.survey.as_ref().is_none_or(|s| s.0 != *d) { self.count_folder(&ctx, v.id.clone(), d.clone()); }
            let step = |ui: &mut Ui, ok: bool, t: &str| { ui.horizontal(|ui| { let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover()); if ok { ui.painter().circle_filled(r.center(), 11.0, YOU); ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::CHECK, body(14.0), GROUND); } else { ui.painter().circle_stroke(r.center(), 10.0, Stroke::new(1.5, DIM)); } heading(ui, t); }); };
            step(ui, have >= LEAST, "Your voice"); 
            text(ui, "Read some sentences aloud, the way you normally talk. Nobody hears it. Five minutes is plenty, 45 seconds the minimum.");
            ui.horizontal(|ui| { ui.allocate_ui(vec2((ui.available_width() - 90.0).max(60.0), 14.0), |ui| ui.vertical(|ui| { ui.add_space(6.0); bar(ui, have / ENOUGH, YOU); })); ui.label(RichText::new(format!("{} of {}", clock(have), clock(ENOUGH))).color(if have > 0.0 { TEXT } else { DIM })); });
            ui.horizontal(|ui| { if button(ui, icon::MIC, if have > 0.0 { "Read some more" } else { "Start reading" }, have < LEAST, YOU).clicked() { self.start_reading(); } if have > 0.0 && button(ui, icon::TRASH, "Start over", false, VOICE).clicked() { self.ask = Some(Ask::Forget); } });
            ui.add_space(18.0);
            step(ui, folder.is_some(), "Recordings of the voice"); text(ui, &format!("The folder with the sound files {} was made from. Only use a voice when the person it belongs to agreed.", short(&v.name)));
            ui.horizontal(|ui| {
                if button(ui, icon::OPEN, if folder.is_some() { "Other folder" } else { "Choose the folder" }, have >= LEAST && folder.is_none(), VOICE).clicked() { self.pick_folder(&ctx, v.id.clone()); }
                if let Some(d) = &folder { let n = d.file_name().unwrap_or_default().to_string_lossy().into_owned(); let t = match &self.survey { Some((f, n, m)) if f == d && *n > 0 => if *m > 0.5 { format!("{n} files, {m:.0} minutes") } else { format!("{n} files") }, _ => String::new() }; ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 0.0; ui.add(Label::new(n).truncate()); ui.label(RichText::new(t).size(13.5).color(DIM)); }).response.on_hover_text(d.display().to_string()); }
            });
            if !v.source.exists() { ui.add_space(18.0); step(ui, false, "The file of the voice"); text(ui, "Mynah needs the .pth file this voice came from."); if button(ui, icon::OPEN, "Choose the .pth file", folder.is_some(), VOICE).clicked() { self.pick_source(&ctx, v.id.clone()); } }
            ui.add_space(22.0);
            let ready = have >= LEAST && folder.is_some() && v.source.exists(); let w = ui.available_width() - 8.0;
            let again = v.epochs.starts_with("fitted");
            ui.add_enabled_ui(ready, |ui| if button_wide(ui, icon::FITS, if again { "Fit it again" } else { "Fit it to me" }, ready && !again, VOICE, w).clicked() && let Some(d) = folder { self.start_fit(&ctx, tools, v.clone(), d); });
            note(ui, "Takes about three minutes. You can keep talking meanwhile, but a game will run slower.", DIM);
        }); });
    }
    pub(super) fn training(&mut self, ui: &mut Ui, j: &fit::Progress) {
        heading(ui, if j.stage.is_empty() { "Starting" } else { &j.stage }); let learning = j.stage == "Training";
        text(ui, match j.stage.as_str() { "Training" if self.making => "The line shows how far the voice is from the real recordings. It falls quickly at first. The last half of the time goes into the fine grain of the sound, which the line hardly shows.", "Training" => "The line shows how far your sounds still are from the sounds the voice knows. It falls quickly at first and then flattens out.", "" => "Loading the training tools.", _ if self.making => "Listening to the recordings, and to volunteers, before it starts to learn.", _ => "Listening to every recording once. The next time this voice is fitted, this step is skipped." });
        ui.add_space(6.0); bar(ui, j.part, VOICE); ui.add_space(12.0);
        if learning && j.curve.len() > 1 {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 220.0), Sense::hover()); let p = ui.painter(); let top = j.curve.iter().fold(0f32, |a, v| a.max(*v)); p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, LINE));
            // The left end is the start of the training and the right end its finish, so the empty part is what is still to come.
            let n = j.curve.len(); let pts: Vec<Pos2> = j.curve.iter().enumerate().map(|(i, v)| pos2(r.left() + r.width() * j.part.max(0.02) * i as f32 / (n - 1) as f32, r.bottom() - v / top * (r.height() - 26.0))).collect();
            let end = *pts.last().unwrap(); let first = pts[0]; p.line(pts, Stroke::new(2.5, VOICE)); p.circle_filled(end, 5.0, VOICE);
            p.text(first + vec2(12.0, 0.0), Align2::LEFT_CENTER, "How it began", body(13.5), DIM); if j.part > 0.25 { p.text(end - vec2(0.0, 14.0), Align2::CENTER_BOTTOM, format!("{:.0}% closer", 100.0 * (1.0 - j.error / top)), strong(15.0), TEXT); }
        }
        ui.add_space(12.0);
        if self.making && learning && j.part > 0.1 && button(ui, icon::CHECK, "Finish now and keep it", false, VOICE).on_hover_text("Ends the training early. The voice has learned most of it in the first half.").clicked() { let _ = std::fs::write(fit::finish(&self.paths), b""); self.say("Finishing. This takes a few seconds."); }
        if button(ui, "", "Stop", false, VOICE).clicked() { self.job = None; self.making = false; self.say("Stopped. Nothing was changed."); }
    }
    pub(super) fn read_aloud(&mut self, ui: &mut Ui, rect: Rect) {
        let sh = self.live.shared.clone(); let now = sh.reading.lock().as_ref().map_or(0, |r| r.len()) as f32 / 48_000.0; let talking = sh.meters.talking.load(Relaxed); let all = self.mine + now;
        let Some(r) = &mut self.reading else { return }; let line = LINES[r.line % LINES.len()];
        // The next sentence comes by itself once this one was said.
        let said = now - r.mark; if said > line.len() as f32 / 21.0 && !talking && r.line % LINES.len() != LINES.len() - 1 { r.line += 1; r.mark = now; }
        let next = LINES[(r.line + 1) % LINES.len()]; let line = LINES[r.line % LINES.len()]; let p = ui.painter().clone();
        let art = self.art.fit(ui.ctx(), HEAD, Rect::from_min_max(rect.min + vec2(0.0, 40.0), pos2(rect.left() + rect.width() * 0.3, rect.bottom() - 60.0)), vec2(0.0, 0.5));
        let words = Rect::from_min_max(pos2(art.right() + 60.0, rect.top()), rect.max); let mouth = Art::mouth(art);
        self.picture.ribbon(&p, mouth + vec2(8.0, 0.0), pos2(rect.right(), mouth.y), 44.0, false, YOU); self.art.draw(&p, HEAD, art, mix(YOU, Color32::WHITE, 0.25));
        at(ui, words.with_max_y(mouth.y - 50.0), |ui| { ui.spacing_mut().item_spacing.y = 14.0; ui.add(Label::new(RichText::new(line).font(strong(32.0)).color(TEXT)).wrap()); ui.add(Label::new(RichText::new(next).size(19.0).color(mix(GROUND, DIM, 0.7))).wrap()); });
        let e = sh.input_error.lock().clone();
        at(ui, words.with_min_y(rect.bottom() - 132.0), |ui| {
            note(ui, if !e.is_empty() { &e } else if talking { "Mynah hears you." } else { "Read the big sentence aloud. The next one follows by itself." }, if e.is_empty() { DIM } else { ALERT }); ui.add_space(4.0);
            ui.horizontal(|ui| { ui.allocate_ui(vec2((ui.available_width() - 90.0).max(60.0), 14.0), |ui| ui.vertical(|ui| { ui.add_space(6.0); bar(ui, all / ENOUGH, YOU); })); ui.label(format!("{} of {}", clock(all), clock(ENOUGH))); }); ui.add_space(4.0);
            ui.horizontal(|ui| { if button(ui, icon::CHECK, "Done reading", all >= LEAST, YOU).clicked() { self.stop_reading(true); } if button(ui, icon::SKIP, "Next sentence", false, VOICE).clicked() && let Some(r) = &mut self.reading { r.line += 1; r.mark = now; } if button(ui, "", "Cancel", false, VOICE).clicked() { self.stop_reading(false); } });
        });
    }

    pub(super) fn how_page(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone(); let sh = self.live.shared.clone(); let m = &sh.meters; let talking = m.talking.load(Relaxed); let (f0, out) = (m.pitch_in.get(), m.pitch_out.get());
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(32, 26)).show(ui, |ui| {
                title(ui, "From your throat to their ear"); ui.add_space(8.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover()); self.picture.show(ui, r, &sh); ui.add_space(4.0);
                text(ui, "This is the voice going out right now, drawn the way bird researchers write down songs. Time runs to the right and high sounds are at the top. Each bright stripe is one overtone of the voice, the fuzzy columns are S and T sounds, and the green line is your own pitch.");
                ui.add_space(30.0);
                let row = |ui: &mut Ui, tall: f32, pic: &mut dyn FnMut(&mut Ui, Rect), words: &mut dyn FnMut(&mut Ui)| {
                    let w = ui.available_width(); let (r, _) = ui.allocate_exact_size(vec2(w, tall), Sense::hover()); let cut = r.left() + (w * 0.38).min(420.0);
                    pic(ui, r.with_max_x(cut)); at(ui, r.with_min_x(cut + 44.0).with_max_x((cut + 44.0 + 620.0).min(r.right())), |ui| { ui.spacing_mut().item_spacing.y = 10.0; words(ui); }); ui.add_space(34.0);
                };
                row(ui, 300.0, &mut |ui, r| {
                    // Slowed down a hundred times, or it would only be a blur.
                    let k = if talking && f0 > 0.0 { f0 } else { 60.0 }; let dt = ui.input(|i| i.stable_dt).min(0.05); let ph = ui.data_mut(|d| { let p: &mut f32 = d.get_temp_mut_or_default(Id::unique("cords")); *p = (*p + dt * k / 100.0).fract(); *p });
                    let shut = if ph < 0.45 { 1.0 } else { let u = (ph - 0.45) / 0.55; 1.0 - (std::f32::consts::PI * u).sin().powf(0.8) }; let b = self.art.fit(&ctx, FOLDS, r, vec2(0.5, 0.5)); self.art.folds(ui.painter(), b, shut, mix(YOU, Color32::WHITE, 0.35));
                }, &mut |ui| {
                    heading(ui, "Your vocal cords slap together"); text(ui, "These two pale bands sit in your throat, seen from above. Air from your lungs pushes them open, and they snap shut again: about 110 to 120 times a second for most men and 190 to 215 for most women. That speed is the height of your voice.");
                    ui.label(RichText::new(if talking && f0 > 0.0 { format!("Yours: {f0:.0} times a second, shown 100 times slower") } else { "Talk, and they move at your speed, 100 times slower".into() }).font(strong(15.5)).color(YOU));
                    text(ui, "They are flesh, so no two beats are the same. Each comes a hair early or late, a bit stronger or weaker, and a puff of air hisses through with every one. That unevenness is what makes a voice sound alive.");
                });
                row(ui, 380.0, &mut |ui, r| { let b = self.art.fit(&ctx, HEAD, r, vec2(0.35, 0.5)); let p = ui.painter(); let a = Art::mouth(b); self.picture.ribbon(p, a + vec2(8.0, 0.0), pos2(r.right() + 20.0, a.y), 26.0, false, YOU); self.art.draw(p, HEAD, b, mix(YOU, Color32::WHITE, 0.25)); if talking { p.circle_stroke(Art::larynx(b), 14.0, Stroke::new(2.0, YOU)); } }, &mut |ui| {
                    heading(ui, "Your throat and mouth shape the buzz"); text(ui, "On its own, that slapping is only a buzz. The tube above it, from the voice box to the lips, makes some of its overtones louder and others quieter. Move your tongue and the same buzz becomes an A or an E.");
                    text(ui, "The size of that tube is yours alone. A voice changer that only moves the pitch leaves it as it was, which is why a pitched-up voice sounds like a cartoon. Mynah replaces the whole thing: it writes down what you say, at which height and how loudly, and lets another voice say it.");
                    if talking && out > 0.0 && f0 > 0.0 { ui.label(RichText::new(format!("You {f0:.0} Hz, the voice {out:.0} Hz")).font(strong(15.5)).color(VOICE)); }
                });
                row(ui, 300.0, &mut |ui, r| { let b = self.art.fit(&ctx, MIC, r, vec2(0.5, 0.5)); let p = ui.painter(); let y = b.top() + b.height() * 0.16; self.picture.ribbon(p, pos2(r.left(), y), pos2(b.center().x, y), 24.0, false, YOU); self.art.draw(p, MIC, b, Color32::WHITE); }, &mut |ui| {
                    heading(ui, "The microphone adds itself"); text(ui, "A microphone is a thin skin that moves with the air. Most kinds boost the bass when you come close, lose the treble when you talk past them, and thump when your breath hits them. The room adds its echoes on the way.");
                    text(ui, "People know this sound from every call they have had. A voice without any of it sounds like it was made in a computer. The microphone, room and noise on the Sound page put it back.");
                });
                heading(ui, "What gives an AI voice away"); ui.add_space(8.0);
                for (k, a, t, what) in [(Pic::Wobble, 1.0, "Every beat is the same", "Voice models smooth the pitch over many beats. Mynah measures each beat of your own vocal cords and passes the unevenness on."), (Pic::Room(0.25), 0.7, "It comes from nowhere", "Voices are trained on studio recordings, so they sound as if there were no room and no microphone. The microphone and room on the Sound page work on the voice itself, not only around it."), (Pic::Breath, 0.8, "It never breathes in", "Models answer silence with perfect silence. My own S, T and breaths lets the real ones through."), (Pic::Soften, 0.9, "It guesses at your sounds", "A model knows only its own recordings, so it is unsure about yours. Fit to me teaches it. The voice should also come from recordings of a person. If it was made from AI speech, that sound is baked in.")] {
                    ui.horizontal_top(|ui| { let (r, _) = ui.allocate_exact_size(vec2(190.0, 84.0), Sense::hover()); picture(ui.painter(), r.shrink2(vec2(0.0, 8.0)), k, a, VOICE); ui.add_space(22.0); ui.vertical(|ui| { ui.set_max_width(640.0); ui.spacing_mut().item_spacing.y = 4.0; ui.label(RichText::new(t).font(strong(16.0))); text(ui, what); }); }); ui.add_space(14.0);
                }
            });
        });
    }

    pub(super) fn setup_page(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect().shrink2(vec2(32.0, 26.0)); let sh = self.live.shared.clone(); let mut ch = false; let half = (rect.width() - 56.0) / 2.0;
        at(ui, rect.with_max_x(rect.left() + half), |ui| { ScrollArea::vertical().id_salt("l").auto_shrink([false, false]).show(ui, |ui| {
            title(ui, "Settings"); ui.add_space(6.0); heading(ui, "Microphone"); self.mic_picker(ui); meter(ui, "in", sh.meters.input.get(), YOU, sh.meters.talking.load(Relaxed)); let c = &mut self.cfg.settings;
            ch |= slider(ui, "Volume", "", &mut c.gain, -24.0..=24.0, 0.0, DB);
            ch |= slider(ui, "Sensitivity", "", &mut c.sensitivity, 0.0..=1.0, 0.5, PERCENT); note(ui, "How easily a sound counts as you talking. The bar lights up when it does.", DIM);
            ui.add_space(6.0); heading(ui, "Sounds around you");
            for (k, a, b) in [(Around::Keep, "Leave them as they are", "Only your voice changes. Music and noise pass through"), (Around::Remove, "Take them out", "The others hear nothing but your voice"), (Around::Change, "Change them too", "12 ms faster, but noise and music turn into odd voices")] { if menu_row(ui, a, b, c.around == k).clicked() { c.around = k; ch = true; } }
            ui.add_space(6.0);
            ch |= toggle(ui, "Keep the microphone to myself", "About 7 ms faster, but no other app can use the microphone meanwhile.", &mut c.exclusive);
            ui.add_space(14.0); heading(ui, "Where the voice goes"); self.out_picker(ui); meter(ui, "out", sh.meters.output.get(), VOICE, true); self.cable(ui, true);
            ch |= slider(ui, "Volume", "", &mut self.sound.fx.volume, -24.0..=24.0, 0.0, DB);
        }); });
        at(ui, rect.with_min_x(rect.right() - half), |ui| { ScrollArea::vertical().id_salt("r").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(49.0); heading(ui, "Speed or sound"); let c = &mut self.cfg.settings; let fixed = sh.delay_ms() - sh.settings.load().timing.delay_ms();
            ui.scope(|ui| { ui.spacing_mut().item_spacing.y = 3.0; for (n, hint, t) in SPEEDS {
                let on = c.timing == t; let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 6.0, 50.0), Sense::click()); if on || resp.hovered() || resp.has_focus() { ui.painter().rect_filled(r, 7, if on { RAISED } else { PANEL }); }
                let p = ui.painter().with_clip_rect(r); p.text(r.left_top() + vec2(12.0, 16.0), Align2::LEFT_CENTER, n, if on { strong(15.0) } else { body(15.0) }, if on { VOICE } else { TEXT }); p.text(r.left_top() + vec2(12.0, 35.0), Align2::LEFT_CENTER, hint, body(13.5), DIM);
                p.text(r.right_top() + vec2(-12.0, 16.0), Align2::RIGHT_CENTER, format!("{:.0} ms", fixed + t.delay_ms()), strong(15.0), if on { TEXT } else { DIM });
                resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, n)); if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() { c.timing = t; ch = true; }
            } });
            ui.add_space(14.0); heading(ui, "Keys that work inside games");
            for (i, n) in [(1u8, "Mute"), (2, "My real voice")] { ui.horizontal(|ui| { ui.label(n); ui.with_layout(Layout::right_to_left(Align::Center), |ui| { let k = if i == 1 { self.cfg.key_mute } else { self.cfg.key_bypass }; if button_wide(ui, "", &if self.binding == i { "Press a key, or Escape".to_string() } else { keys::name(k) }, self.binding == i, VOICE, 150.0).on_hover_text("Click, then press the key you want. Delete removes it.").clicked() { self.binding = i; } }); }); }
            ui.add_space(14.0); heading(ui, "Updates");
            ui.horizontal(|ui| { ui.label(format!("Mynah {}", update::NOW)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (label, ctx) = (if self.asking { "Looking".to_string() } else { self.update.as_ref().map_or("Look for updates".into(), |u| format!("Get {}", u.offer.version)) }, ui.ctx().clone());
                if button_wide(ui, "", &label, self.update.is_some(), VOICE, 150.0).clicked() { if self.update.is_some() { self.show_update(); } else { self.look(&ctx, true); } }
            }); });
            ch |= toggle(ui, "Look for updates by itself", "Asks GitHub when Mynah opens and every six hours. Nothing is installed until you say so.", &mut self.cfg.updates);
            ui.add_space(14.0); heading(ui, "Help"); ch |= toggle(ui, "Ask about downloaded voices", "Looks at the names of new files in your downloads folder, and asks whether to add a voice.", &mut self.cfg.notice);
            if button(ui, icon::BOOK, "Show me the first steps", false, VOICE).clicked() { let c = ui.ctx().clone(); self.begin(&c, 0); }
            ui.add_space(14.0); let c = &mut self.cfg.settings;
            CollapsingHeader::new(RichText::new("For the curious").font(strong(17.0))).show(ui, |ui| {
                ui.label(RichText::new("Finds your pitch with").color(DIM)); for (k, a, b) in [(PitchModel::Rmvpe, "RMVPE", "Most reliable, also with noise around you"), (PitchModel::Fcpe, "FCPE", "Lighter on the graphics card")] { if menu_row(ui, a, b, c.pitch_model == k).clicked() { c.pitch_model = k; ch = true; } }
                ui.label(RichText::new("Understands speech with").color(DIM)); for (k, a, b) in [(Embedder::ContentVec, "ContentVec", "What nearly every voice was trained with"), (Embedder::Spin, "Spin", "Only for voices trained with it")] { if menu_row(ui, a, b, c.embedder == k).clicked() { c.embedder = k; ch = true; } }
                let m = &sh.meters; let mut num = |a: &str, b: String| { ui.horizontal(|ui| { ui.label(RichText::new(a).color(DIM)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(b)); }); };
                num("Microphone hands over after", format!("{:.1} ms", m.mic_ms.get())); num("Graphics card per block", format!("{:.1} ms, worst {:.1}", m.gpu_ms.get(), m.gpu_worst.get())); num("Kept in reserve", format!("{:.1} ms", m.wait_ms.get())); num("Queued in the output", format!("{:.1} ms", m.device_ms.get())); num("Interruptions", format!("{}", m.gaps.load(Relaxed)));
            });
        }); });
        if ch { self.push(); }
    }

    fn choices(all: &[mynah::audio::Info], auto: Option<&mynah::audio::Info>, now: &str) -> (String, Vec<(String, String, bool)>) {
        let rows = std::iter::once(("Automatic".to_string(), auto.map_or("Nothing found".into(), |d| format!("Now {}", d.name)), now.is_empty())).chain(all.iter().map(|d| (d.name.clone(), d.detail.clone(), d.id == now))).collect();
        (if now.is_empty() { auto.map_or("Nothing found".to_string(), |d| d.name.clone()) } else { all.iter().find(|d| d.id == now).map_or("Not connected".into(), |d| d.name.clone()) }, rows)
    }
    pub(super) fn mic_picker(&mut self, ui: &mut Ui) {
        let sh = self.live.shared.clone(); let d = sh.devices.load_full(); let c = &mut self.cfg.settings; let (now, rows) = Self::choices(&d.inputs, d.input(""), &c.input);
        if let Some(i) = picker(ui, "in", &now, if sh.input_error.lock().is_empty() || sh.tape_on.load(Relaxed) { TEXT } else { ALERT }, &rows) { c.input = if i == 0 { String::new() } else { d.inputs[i - 1].id.clone() }; self.push(); }
    }
    pub(super) fn out_picker(&mut self, ui: &mut Ui) {
        let sh = self.live.shared.clone(); let d = sh.devices.load_full(); let c = &mut self.cfg.settings; let (now, rows) = Self::choices(&d.outputs, d.output(""), &c.output);
        if let Some(i) = picker(ui, "out", &now, if sh.output_error.lock().is_empty() { TEXT } else { ALERT }, &rows) { c.output = if i == 0 { String::new() } else { d.outputs[i - 1].id.clone() }; self.push(); }
    }
    pub(super) fn start_reading(&mut self) {
        self.live.shared.tape_on.store(false, Relaxed); let was = self.live.shared.settings.load().muted; self.mute(true);
        *self.live.shared.reading.lock() = Some(vec![]); self.reading = Some(Reading { line: (self.mine / 7.0) as usize % LINES.len(), mark: 0.0, was_muted: was });
    }
    pub(super) fn stop_reading(&mut self, keep: bool) {
        let x = self.live.shared.reading.lock().take().unwrap_or_default(); if let Some(r) = self.reading.take() { self.mute(r.was_muted); }
        if keep && x.len() > 48_000 && let Err(e) = fit::keep(&self.paths, &x) { self.say(format!("Your recording could not be saved: {e}")); }
        self.mine = fit::seconds(&fit::recordings(&self.paths));
    }
    fn start_fit(&mut self, ctx: &Context, tools: fit::Tools, v: mynah::voice::Voice, folder: PathBuf) {
        let base = v.name.trim_end_matches(" for me").to_string(); let (tx, c, id) = (self.tx.clone(), ctx.clone(), v.id.clone());
        match fit::start(&self.paths, tools, &v, format!("{base} for me"), &folder, move |r| { let _ = tx.send(Done::Fitted(id, r)); c.request_repaint(); }) { Ok(j) => self.job = Some(j), Err(e) => self.say(format!("{e:#}")) }
    }
}

type More<'a> = Option<&'a mut dyn FnMut(&mut Ui) -> bool>;
/// One effect: a drawing of what it does, its name, how strong it is, and a switch. Names with an arrow open the rest.
#[allow(clippy::too_many_arguments)]
fn effect(ui: &mut Ui, pic: Pic, name: &str, hint: &str, on: &mut bool, v: &mut f32, range: std::ops::RangeInclusive<f32>, home: f32, u: Unit, more: More) -> bool {
    let mut ch = false; let (rect, back) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
    let part = ((*v - range.start()) / (range.end() - range.start())).clamp(0.0, 1.0);
    let art = Rect::from_min_size(rect.min + vec2(0.0, 6.0), vec2(76.0, 42.0)); picture(ui.painter(), art, pic, part, if *on { VOICE } else { mix(GROUND, DIM, 0.55) });
    let top = Rect::from_min_max(pos2(art.right() + 16.0, rect.top()), pos2(rect.right(), rect.top() + 28.0));
    at(ui, top, |ui| ui.horizontal_centered(|ui| {
        let c = if *on { TEXT } else { DIM }; let g = ui.painter().layout_no_wrap(name.into(), body(15.0), c); let w = g.size().x + if more.is_some() { 20.0 } else { 0.0 };
        let (r, resp) = ui.allocate_exact_size(vec2(w, 26.0), if more.is_some() { Sense::click() } else { Sense::hover() }); let c = if more.is_some() && (resp.hovered() || resp.has_focus()) { VOICE } else { c };
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, body(15.0), c);
        if let Some(more) = more { ui.painter().text(pos2(r.right() - 7.0, r.center().y + 1.0), Align2::CENTER_CENTER, icon::DOWN, body(11.0), DIM); resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name)); Popup::menu(&resp).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| { ui.set_width(250.0); if more(ui) { ch = true; *on = true; } }); resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint); } else { resp.on_hover_text(hint); }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ch |= switch(ui, on, name).changed());
    }).inner);
    at(ui, Rect::from_min_max(pos2(art.right() + 16.0, rect.top() + 29.0), rect.max), |ui| { ui.with_layout(Layout::right_to_left(Align::Center), |ui| { if value(ui, v, range.clone(), u, *on, 44.0) { ch = true; *on = true; } if track(ui, v, range, home, *on, VOICE, name).changed() { ch = true; *on = true; } }); });
    back.on_hover_text(hint); ch
}
fn toggle(ui: &mut Ui, name: &str, hint: &str, on: &mut bool) -> bool {
    let mut ch = false; ui.horizontal(|ui| { if ui.add(Label::new(name).sense(Sense::click())).clicked() { *on = !*on; ch = true; } ui.with_layout(Layout::right_to_left(Align::Center), |ui| ch |= switch(ui, on, name).changed()); });
    ui.scope(|ui| { ui.add_space(-6.0); note(ui, hint, DIM); }); ch
}
