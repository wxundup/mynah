use super::{scene::{self, Sonogram}, widgets::*};
use anyhow::Result;
use eframe::egui::*;
use mynah::{cable::{self, Outcome}, clip, convert::{PitchModel, Timing}, fx::{Fx, MicKind}, likeness::Profile, live::*, setup::{Embedder, Paths}, store::{self, Config, Sound, keys}, voice::{self, Voice}};
use std::{path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, AtomicU16, Ordering::Relaxed}, mpsc}, time::{Duration, Instant}};

const SPEEDS: [(&str, &str, Timing); 4] = [
    ("Fastest", "Lowest delay. Word starts are a little rougher.", Timing { block_ms: 20, look_ms: 0.0, fade_ms: 10.0 }),
    ("Balanced", "Close to the best sound at a delay you hardly notice.", Timing { block_ms: 20, look_ms: 20.0, fade_ms: 10.0 }),
    ("Best sound", "Hears a little further ahead before it speaks.", Timing { block_ms: 20, look_ms: 60.0, fade_ms: 10.0 }),
    ("While gaming", "Half the trips to the graphics card, so a busy game disturbs it less.", Timing { block_ms: 40, look_ms: 20.0, fade_ms: 10.0 }),
];

enum Done { Voice(Result<Voice>), Target(String, String, Result<Profile>), Tape(Result<Tape>), Cable(Result<Outcome>) }
#[derive(PartialEq)]
enum Ask { Delete(String), Rename(String, String), SavePreset(String) }

pub struct App {
    paths: Paths, live: Live, cfg: Config, sound: Sound, voices: Vec<Voice>, picture: Sonogram, mark: TextureHandle,
    tx: mpsc::Sender<Done>, rx: mpsc::Receiver<Done>, busy: Vec<String>, message: Option<(String, Instant)>, ask: Option<Ask>, listening: bool, binding: u8,
    dirty: Option<Instant>, keys: Arc<(AtomicU16, AtomicU16, AtomicBool)>, recording_since: Instant, shot: Option<(PathBuf, f64)>, script_time: f64,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, paths: Paths, mut cfg: Config) -> Self {
        style(&cc.egui_ctx);
        let voices = voice::list(&paths);
        if !voices.iter().any(|v| v.id == cfg.settings.voice) { cfg.settings.voice = voices.first().map(|v| v.id.clone()).unwrap_or_default(); }
        cfg.settings.muted = false; cfg.settings.bypass = false; cfg.settings.on = true;
        let sound = voices.iter().find(|v| v.id == cfg.settings.voice).map(Sound::load).unwrap_or_default();
        cfg.settings.tune = sound.tune; cfg.settings.fx = sound.fx.clone();
        let live = Live::start(paths.clone(), cfg.settings.clone());
        let keys: Arc<(AtomicU16, AtomicU16, AtomicBool)> = Arc::new((cfg.key_mute.into(), cfg.key_bypass.into(), false.into()));
        let (k, shared, ctx) = (keys.clone(), live.shared.clone(), cc.egui_ctx.clone());
        std::thread::spawn(move || {
            let mut was = [false; 2];
            while !k.2.load(Relaxed) {
                for (i, vk) in [k.0.load(Relaxed), k.1.load(Relaxed)].into_iter().enumerate() {
                    let d = keys::down(vk);
                    if d && !was[i] { shared.settings.rcu(|s| { let mut s = (**s).clone(); if i == 0 { s.muted = !s.muted } else { s.bypass = !s.bypass } s }); ctx.request_repaint(); }
                    was[i] = d;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        });
        let im = image::load_from_memory(include_bytes!("../../assets/mark.png")).unwrap().to_rgba8();
        let mark = cc.egui_ctx.load_texture("mark", ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], &im), TextureOptions::LINEAR);
        let (tx, rx) = mpsc::channel();
        let shot = inspect("MYNAH_SHOT").map(|p| (PathBuf::from(p), inspect("MYNAH_SHOT_AT").and_then(|s| s.parse().ok()).unwrap_or(4.0)));
        let mut app = Self { picture: Sonogram::new(&cc.egui_ctx), mark, paths, live, cfg, sound, voices, tx, rx, busy: vec![], message: None, ask: None, listening: false, binding: 0, dirty: None, keys, recording_since: Instant::now(), shot, script_time: 0.0 };
        if let Some(p) = inspect("MYNAH_PLAY") { app.open(PathBuf::from(p)); }
        app
    }

    fn work(&mut self, name: &str, ctx: &Context, f: impl FnOnce() -> Done + Send + 'static) {
        self.busy.push(name.into()); let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || { let _ = tx.send(f()); ctx.request_repaint(); });
    }
    fn say(&mut self, t: impl Into<String>) { self.message = Some((t.into(), Instant::now())); }
    fn voice(&self) -> Option<&Voice> { self.voices.iter().find(|v| v.id == self.cfg.settings.voice) }

    /// Sends the current settings to the engine and remembers to save them.
    fn push(&mut self) {
        let now = self.live.shared.settings.load();
        self.cfg.settings.muted = now.muted; self.cfg.settings.bypass = now.bypass;
        self.cfg.settings.tune = self.sound.tune; self.cfg.settings.fx = self.sound.fx.clone();
        self.live.set(self.cfg.settings.clone()); self.dirty = Some(Instant::now());
    }
    fn save(&mut self) { if self.dirty.take().is_some() { self.cfg.save(&self.paths); if let Some(v) = self.voice() { self.sound.save(v); } } }
    fn choose(&mut self, id: String) {
        if id == self.cfg.settings.voice { return; }
        self.save(); self.cfg.settings.voice = id; self.listening = false;
        self.sound = self.voice().map(Sound::load).unwrap_or_default(); self.push();
    }
    fn flip(&mut self, mute: bool) { self.live.shared.settings.rcu(|s| { let mut s = (**s).clone(); if mute { s.muted = !s.muted } else { s.bypass = !s.bypass } s }); }

    /// Voices become voices, sound files play in place of the microphone.
    fn open(&mut self, p: PathBuf) {
        let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase(); let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let ctx = self.mark_ctx();
        if ext == "pth" || ext == "zip" { let paths = self.paths.clone(); self.work(&format!("Adding {name}"), &ctx, move || { let ix = voice::find_index(&p); Done::Voice(voice::import(&paths, &p, ix.as_deref(), None)) }); }
        else if ext == "index" { self.say("Drop the .pth file of this voice. The index next to it is picked up with it."); }
        else if clip::KINDS.contains(&ext.as_str()) { self.work(&format!("Opening {name}"), &ctx, move || Done::Tape(clip::load(&p).map(|x| Tape { name, sound: Arc::new(x) }))); }
        else { self.say("Mynah opens RVC voices (.pth or .zip) and sound files."); }
    }
    fn mark_ctx(&self) -> Context { CTX.with(|c| c.borrow().clone()) }

    fn events(&mut self, ctx: &Context) {
        while let Ok(d) = self.rx.try_recv() {
            if !self.busy.is_empty() { self.busy.remove(0); }
            match d {
                Done::Voice(Ok(v)) => { self.voices = voice::list(&self.paths); if v.rows == 0 { self.say(format!("{} has no index file, so the Likeness slider does nothing for it.", v.name)); } self.choose(v.id); }
                Done::Tape(Ok(t)) => { if inspect("MYNAH_PLAY").is_some() { self.live.shared.tape_loop.store(true, Relaxed); } self.live.play(t) },
                Done::Target(id, name, Ok(p)) => if id == self.cfg.settings.voice { self.sound.target = Some(p); self.sound.target_name = name; self.sound.fitted = false; self.listening = true; self.push(); },
                Done::Cable(Ok(o)) => self.say(match o {
                    Outcome::Ready { took_over: false } => "VB-CABLE is ready. Restart your PC when it suits you, to finish its setup.",
                    Outcome::Ready { took_over: true } => "VB-CABLE is ready, but Windows now sends all sound into it. Choose your headphones again in Windows sound settings.",
                    Outcome::Restart => "VB-CABLE is installed. Restart your PC to start using it.",
                    Outcome::Nothing => "VB-CABLE was not installed.",
                }),
                Done::Cable(Err(e)) | Done::Voice(Err(e)) | Done::Tape(Err(e)) | Done::Target(_, _, Err(e)) => self.say(format!("{e:#}")),
            }
        }
        for f in ctx.input(|i| i.raw.dropped_files.clone()) { self.open(f.path().to_path_buf()); }
        let m = self.live.shared.matched.lock().take();
        if let Some((id, m)) = m && id == self.cfg.settings.voice {
            self.sound.tune = m.tune; self.sound.fx.matched = m.tone; self.sound.fx.matched_on = true; self.sound.fitted = true; self.push();
            self.say(format!("Matched. Your pitch moves {:+.1} semitones and the tone is adjusted.", m.tune.pitch));
        }
        if self.listening && self.live.shared.heard_seconds() >= 10.0 && let Some(t) = self.sound.target.clone() { self.listening = false; self.live.matches(&self.cfg.settings.voice, t); }
        if self.binding > 0 {
            if ctx.input(|i| i.key_pressed(Key::Escape)) { self.binding = 0; }
            else if let Some(k) = keys::pressed().filter(|k| *k != 0x0D && *k != 0x20 || ctx.input(|i| i.time) > 0.0) {
                let k = if k == 0x08 || k == 0x2E { 0 } else { k };
                if self.binding == 1 { self.cfg.key_mute = k; self.keys.0.store(k, Relaxed); } else { self.cfg.key_bypass = k; self.keys.1.store(k, Relaxed); }
                // The key that was just chosen should not also act.
                std::thread::sleep(Duration::from_millis(120)); self.binding = 0; self.push();
            }
        }
        if self.dirty.is_some_and(|t| t.elapsed().as_millis() > 800) { self.save(); }
    }

    fn top(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect(); let sh = self.live.shared.clone();
        self.picture.show(ui, rect, &sh);
        let set = sh.settings.load(); let state = sh.state.lock().clone(); let talking = sh.meters.talking.load(Relaxed); let ms = sh.delay_ms();
        if self.voices.is_empty() { let r = Rect::from_center_size(pos2(rect.right() - 110.0, rect.center().y), Vec2::splat(112.0)); ui.painter().image(self.mark.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE); }
        ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_max(rect.min + vec2(24.0, 24.0), pos2(rect.left() + (rect.width() * 0.52).max(420.0), rect.bottom() - 12.0))), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let name = self.voice().map(|v| v.name.clone());
            ui.add(Label::new(RichText::new(name.unwrap_or_else(|| "No voice yet".into())).font(strong(34.0))).truncate());
            let line = |ui: &mut Ui, t: String, c: Color32| { ui.add(Label::new(RichText::new(t).size(17.0).color(c)).wrap()); };
            // While a file plays, the microphone does not matter.
            let trouble = [Some(&sh.output_error), (!sh.tape_on.load(Relaxed)).then_some(&sh.input_error)].into_iter().flatten().find_map(|e| { let e = e.lock().clone(); (!e.is_empty()).then_some(e) });
            match state {
                _ if set.muted => line(ui, "Muted. Nobody hears anything.".into(), ALERT),
                _ if set.bypass => line(ui, "Your own voice is going out, unchanged.".into(), ALERT),
                State::NoVoice => { line(ui, "Drop an RVC voice (.pth or .zip) anywhere in this window.".into(), DIM); self.cable(ui, false); }
                State::Preparing(a, b) => { line(ui, format!("Preparing for your graphics card, {a} of {b} done. This takes about a minute and only happens once."), TEXT); ui.add_space(4.0); let (r, _) = ui.allocate_exact_size(vec2(260.0, 4.0), Sense::hover()); ui.painter().rect_filled(r, 2, TRACK); ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * (a as f32 / b.max(1) as f32).max(0.03)), 2, VOICE); }
                State::Loading => line(ui, "Loading the voice".into(), DIM),
                State::Failed(e) => { line(ui, e, ALERT); if button(ui, icon::RESET, "Try again", false, VOICE).clicked() { self.live.reload(); } }
                State::Ready => if let Some(e) = trouble {
                    line(ui, e, ALERT); self.cable(ui, true);
                } else {
                    ui.horizontal(|ui| { ui.spacing_mut().item_spacing.x = 0.0; let t = |s: &str, c| RichText::new(s).size(17.0).color(c); ui.label(t(if talking { "Speaking " } else { "Ready, " }, TEXT)); ui.label(RichText::new(format!("{ms:.0} ms")).font(strong(17.0)).color(VOICE)); ui.label(t(if talking { " behind you" } else { " delay" }, TEXT)); });
                },
            }
        });
    }

    /// Offers to install VB-CABLE while the voice has nowhere to go.
    fn cable(&mut self, ui: &mut Ui, main: bool) {
        const JOB: &str = "Installing VB-CABLE. Say yes to Windows, then press Install Driver in the window that opens.";
        if !self.live.shared.output_error.lock().contains("VB-CABLE") || self.busy.iter().any(|b| b == JOB) { return; }
        if button(ui, "", if cable::driver() { "Install VB-CABLE again" } else { "Install VB-CABLE" }, main, VOICE).on_hover_text("Downloads it from vb-audio.com and opens its installer. VB-CABLE is made by VB-Audio. It is free to use, and they ask for a donation if you like it.").clicked() { self.work(JOB, ui.ctx(), || Done::Cable(cable::install())); }
    }

    fn list(&mut self, ui: &mut Ui) {
        heading(ui, "Voices"); ui.add_space(2.0);
        let ctx = ui.ctx().clone(); let mut pick = None; let mut act = None;
        let room = ui.available_height() - 48.0;
        ScrollArea::vertical().max_height(room).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for v in &self.voices {
                let on = v.id == self.cfg.settings.voice;
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width() - 6.0, 46.0), Sense::click());
                let menu = Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), vec2(28.0, 28.0));
                let hover = ui.rect_contains_pointer(rect);
                if on || hover || r.has_focus() { ui.painter().rect_filled(rect, 7, if on { RAISED } else { PANEL }); }
                let p = ui.painter().with_clip_rect(rect.with_max_x(rect.right() - 34.0));
                p.text(rect.left_top() + vec2(12.0, 15.0), Align2::LEFT_CENTER, &v.name, if on { strong(15.0) } else { body(15.0) }, if on { VOICE } else { TEXT });
                p.text(rect.left_top() + vec2(12.0, 33.0), Align2::LEFT_CENTER, format!("{} kHz{}", v.rate / 1000, if v.rows == 0 { ", no index" } else { "" }), body(13.0), DIM);
                let m = ui.interact(menu, r.id.with("more"), Sense::click());
                if hover || on || m.has_focus() || Popup::is_id_open(ui.ctx(), Popup::default_response_id(&m)) { if m.hovered() { ui.painter().rect_filled(menu, 6, TRACK); } ui.painter().text(menu.center(), Align2::CENTER_CENTER, icon::MORE, body(17.0), DIM); }
                Popup::menu(&m).show(|ui| {
                    ui.set_min_width(170.0);
                    if menu_row(ui, "Rename", "", false).clicked() { act = Some(Ask::Rename(v.id.clone(), v.name.clone())); ui.close(); }
                    if menu_row(ui, "Remove", "", false).clicked() { act = Some(Ask::Delete(v.id.clone())); ui.close(); }
                });
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &v.name));
                if r.on_hover_cursor(CursorIcon::PointingHand).clicked() { pick = Some(v.id.clone()); }
            }
            if self.voices.is_empty() { note(ui, "Voices you add stay here. A voice is a .pth file, usually with an .index file next to it.", DIM); }
        });
        if let Some(p) = pick { self.choose(p); }
        if let Some(a) = act { self.ask = Some(a); }
        ui.add_space(6.0);
        let w = ui.available_width();
        if button_wide(ui, icon::PLUS, "Add voice", self.voices.is_empty(), VOICE, w - 6.0).clicked() {
            let (tx, c) = (self.tx.clone(), ctx.clone()); let paths = self.paths.clone();
            self.busy.push("Adding voice".into());
            std::thread::spawn(move || { let r = match rfd::FileDialog::new().set_title("Choose an RVC voice").add_filter("RVC voice", &["pth", "zip"]).pick_file() { Some(p) => { let ix = voice::find_index(&p); voice::import(&paths, &p, ix.as_deref(), None) } None => Err(anyhow::anyhow!("")) }; let _ = tx.send(Done::Voice(r)); c.request_repaint(); });
        }
    }

    fn middle(&mut self, ui: &mut Ui) {
        let has_index = self.voice().is_some_and(|v| v.rows > 0); let mut ch = false;
        let home = Sound::default().tune; let gap = 28.0;
        ui.horizontal(|ui| { heading(ui, "Voice"); ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.matching(ui)); });
        let w = (ui.available_width() - gap) / 2.0; let t = &mut self.sound.tune;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| { ui.set_width(w);
                ch |= slider(ui, "Pitch", "In semitones. 12 is one octave up.", &mut t.pitch, -24.0..=24.0, home.pitch, SEMI);
                ch |= slider(ui, "Throat", "Moves the character of the voice without its pitch. Up is smaller and younger, down is bigger.", &mut t.formant, -6.0..=6.0, home.formant, SEMI); });
            ui.vertical(|ui| { ui.set_width(w);
                ch |= slider(ui, "Melody", "How much your intonation moves. 0% is flat, 100% is exactly yours.", &mut t.range, 0.0..=2.0, home.range, PERCENT);
                ui.add_enabled_ui(has_index, |ui| ch |= slider(ui, "Likeness", if has_index { "Pulls the sound towards the recordings the voice was trained on. Very high can blur words." } else { "This voice came without an index file." }, &mut t.similarity, 0.0..=1.0, home.similarity, PERCENT)); });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| { heading(ui, "Sound"); ui.with_layout(Layout::right_to_left(Align::Center), |ui| ch |= self.presets(ui)); });
        let rest = ui.available_height() - 5.0 * 34.0 - 14.0;
        ch |= scene::tone(ui, &mut self.sound.fx, &self.picture.spectrum, rest.clamp(120.0, 260.0));
        ui.add_space(2.0);
        let d = Fx::default(); let f = &mut self.sound.fx;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing.y = 4.0;
                ch |= row(ui, "My loudness", "Whisper and it whispers, shout and it shouts.", &mut f.dynamics_on, &mut f.dynamics, 0.0..=1.0, d.dynamics, PERCENT, None);
                ch |= row(ui, "Soften", "Turns down whistling and metallic ringing the moment it appears.", &mut f.smooth_on, &mut f.smooth, 0.0..=1.0, d.smooth, PERCENT, None);
                let (r, a, l, m) = (&mut f.ratio, &mut f.attack, &mut f.release, &mut f.makeup);
                let mut more = |ui: &mut Ui| slider(ui, "Ratio", "", r, 1.0..=12.0, d.ratio, Unit { scale: 1.0, digits: 1, sign: false, unit: " : 1" }) | slider(ui, "Attack", "", a, 0.5..=60.0, d.attack, MS) | slider(ui, "Release", "", l, 20.0..=600.0, d.release, MS) | slider(ui, "Make-up gain", "", m, 0.0..=18.0, d.makeup, DB);
                ch |= row(ui, "Compressor", "Evens out loud and quiet. Lower starts working earlier.", &mut f.comp_on, &mut f.threshold, -50.0..=0.0, d.threshold, DB, Some(&mut more));
                ch |= row(ui, "Warmth", "Gentle overdrive, like a good preamp.", &mut f.warmth_on, &mut f.warmth, 0.0..=1.0, d.warmth, PERCENT, None);
                ch |= row(ui, "Air", "Adds the highest octave, which 32 kHz voices lack.", &mut f.air_on, &mut f.air, 0.0..=1.0, d.air, PERCENT, None); });
            ui.vertical(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing.y = 4.0;
                ch |= row(ui, "Real breath", "Mixes in your own breath, S and T sounds. They carry realism but hardly any identity.", &mut f.breath_on, &mut f.breath, 0.0..=1.0, d.breath, PERCENT, None);
                let kind = &mut f.mic; let mut more = |ui: &mut Ui| { let mut c = false; ui.label(RichText::new("Kind of microphone").color(DIM)); for (k, n) in MICS { if menu_row(ui, n, "", *kind == k).clicked() { *kind = k; c = true; } } c };
                ch |= row(ui, "Microphone", "Makes it sound recorded through a real microphone.", &mut f.mic_on, &mut f.mic_amount, 0.0..=1.0, d.mic_amount, PERCENT, Some(&mut more));
                let size = &mut f.room_size; let mut more = |ui: &mut Ui| slider(ui, "Size", "", size, 0.0..=1.0, d.room_size, PERCENT);
                ch |= row(ui, "Room", "Reflections of a room, from a closet to a hall.", &mut f.room_on, &mut f.room, 0.0..=1.0, d.room, PERCENT, Some(&mut more));
                let rate = &mut f.chorus_rate; let mut more = |ui: &mut Ui| slider(ui, "Speed", "", rate, 0.1..=5.0, d.chorus_rate, Unit { scale: 1.0, digits: 1, sign: false, unit: " Hz" });
                ch |= row(ui, "Chorus", "Doubles the voice.", &mut f.chorus_on, &mut f.chorus, 0.0..=1.0, d.chorus, PERCENT, Some(&mut more));
                ch |= row(ui, "Room noise", "Voice models go perfectly silent between words, which no real room does.", &mut f.noise_on, &mut f.noise, 0.0..=1.0, d.noise, PERCENT, None); });
        });
        if ch { self.push(); }
    }

    fn matching(&mut self, ui: &mut Ui) {
        if self.voice().is_none() { return; }
        let state = self.live.shared.matching.lock().clone(); let heard = self.live.shared.heard_seconds();
        let pick = |me: &mut Self, ctx: &Context| {
            let (tx, c, id) = (me.tx.clone(), ctx.clone(), me.cfg.settings.voice.clone()); me.busy.push("Listening to the recording".into());
            std::thread::spawn(move || { let r = rfd::FileDialog::new().set_title("Choose a clean recording of the voice you want to sound like").add_filter("Sound", &clip::KINDS).pick_file(); let d = match r { Some(p) => { let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned(); Done::Target(id, n, clip::load(&p).and_then(|x| Profile::of(&x))) } None => Done::Target(id, String::new(), Err(anyhow::anyhow!(""))) }; let _ = tx.send(d); c.request_repaint(); });
        };
        if state == Matching::Working { ui.label(RichText::new("Trying settings on your voice").color(VOICE)); ui.spinner(); }
        else if self.listening {
            if button(ui, "", "Cancel", false, VOICE).clicked() { self.listening = false; }
            ui.label(RichText::new(format!("Talk normally, {:.0} of 10 seconds heard", heard.min(10.0).floor())).color(VOICE));
        } else if self.sound.target.is_some() {
            if button(ui, icon::WAVE, "Other recording", false, VOICE).clicked() { pick(self, ui.ctx()); }
            if button(ui, icon::RESET, "Match again", false, VOICE).clicked() { self.live.shared.heard.lock().clear(); self.listening = true; }
            if let Matching::Failed(e) = state { ui.add(Label::new(RichText::new(e).size(13.5).color(ALERT)).truncate()); }
        } else if button(ui, icon::WAVE, "Match me to a recording", false, VOICE).on_hover_text("Pick a clip of the voice you want to sound like. Mynah listens to you for ten seconds, then sets pitch, melody, throat and tone to land as close to it as it can.").clicked() { pick(self, ui.ctx()); }
    }

    fn presets(&mut self, ui: &mut Ui) -> bool {
        let own = |f: &Fx| Fx { matched: self.sound.fx.matched, matched_on: self.sound.fx.matched_on || f.matched_on, ..f.clone() };
        let ready: Vec<(String, Fx, bool)> = store::presets().into_iter().map(|(n, f)| (n.to_string(), own(&f), false)).chain(self.cfg.presets.iter().map(|(n, f)| (n.clone(), own(f), true))).collect();
        let now = ready.iter().find(|p| Fx { volume: self.sound.fx.volume, ..p.1.clone() } == self.sound.fx).map(|p| p.0.clone());
        let mut picked = None; let mut drop = None;
        if button(ui, icon::SAVE, "Save", false, VOICE).on_hover_text("Keep these effect settings under a name").clicked() { self.ask = Some(Ask::SavePreset(String::new())); }
        ui.allocate_ui(vec2(190.0, 34.0), |ui| {
            ui.spacing_mut().interact_size.y = 34.0;
            ComboBox::from_id_salt("presets").width(190.0).height(460.0).selected_text(now.clone().unwrap_or_else(|| "Your own mix".into())).icon(|ui, r, _, _| { ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::DOWN, body(12.0), DIM); }).show_ui(ui, |ui| {
                ui.set_min_width(210.0);
                for (n, f, mine) in &ready { ui.horizontal(|ui| {
                    let w = ui.available_width() - if *mine { 34.0 } else { 0.0 };
                    if ui.allocate_ui(vec2(w, 30.0), |ui| menu_row(ui, n, "", now.as_ref() == Some(n))).inner.clicked() { picked = Some(f.clone()); }
                    if *mine && ui.add(Button::new(RichText::new(icon::TRASH).color(DIM)).frame(false)).on_hover_text("Forget this one").clicked() { drop = Some(n.clone()); }
                }); }
            });
        });
        if let Some(n) = drop { self.cfg.presets.retain(|p| p.0 != n); return true; }
        if let Some(f) = picked { self.sound.fx = Fx { volume: self.sound.fx.volume, ..f }; return true; }
        false
    }

    fn side(&mut self, ui: &mut Ui) {
        let sh = self.live.shared.clone(); let dev = sh.devices.load_full(); let mut ch = false; let c = &mut self.cfg.settings;
        let choices = |all: &[mynah::audio::Info], auto: Option<&mynah::audio::Info>, now: &str| -> Vec<(String, String, bool)> {
            std::iter::once(("Automatic".to_string(), auto.map_or("Nothing found".into(), |d| format!("Now {}", d.name)), now.is_empty())).chain(all.iter().map(|d| (d.name.clone(), d.detail.clone(), d.id == now))).collect()
        };
        let label = |all: &[mynah::audio::Info], auto: Option<&mynah::audio::Info>, now: &str| if now.is_empty() { auto.map_or("Nothing found".to_string(), |d| d.name.clone()) } else { all.iter().find(|d| d.id == now).map_or("Not connected".into(), |d| d.name.clone()) };
        heading(ui, "Microphone");
        if let Some(i) = picker(ui, "in", &label(&dev.inputs, dev.input(""), &c.input), if sh.input_error.lock().is_empty() { TEXT } else { ALERT }, &choices(&dev.inputs, dev.input(""), &c.input)) { c.input = if i == 0 { String::new() } else { dev.inputs[i - 1].id.clone() }; ch = true; }
        meter(ui, "in", sh.meters.input.get(), YOU, sh.meters.talking.load(Relaxed));
        ch |= line(ui, "Volume", "", &mut c.gain, -24.0..=24.0, 0.0, DB);
        ch |= line(ui, "Sensitivity", "How easily a sound counts as you talking. The bar above lights up when it does.", &mut c.sensitivity, 0.0..=1.0, 0.5, PERCENT);
        ch |= toggle(ui, "Remove background noise", "Adds 10 ms of delay.", &mut c.denoise);
        ch |= toggle(ui, "Exclusive microphone", "About 7 ms faster, but no other app can use the microphone meanwhile.", &mut c.exclusive);
        ui.add_space(4.0);
        heading(ui, "Goes to");
        if let Some(i) = picker(ui, "out", &label(&dev.outputs, dev.output(""), &c.output), if sh.output_error.lock().is_empty() { TEXT } else { ALERT }, &choices(&dev.outputs, dev.output(""), &c.output)) { c.output = if i == 0 { String::new() } else { dev.outputs[i - 1].id.clone() }; ch = true; }
        meter(ui, "out", sh.meters.output.get(), VOICE, true);
        ch |= line(ui, "Volume", "", &mut self.sound.fx.volume, -24.0..=24.0, 0.0, DB);
        if dev.output(&c.output).is_some_and(|d| d.full.contains("CABLE")) { note(ui, "In Discord or your game, choose CABLE Output as the microphone.", DIM); }
        ui.add_space(4.0);
        ui.horizontal(|ui| { heading(ui, "Speed"); ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let m = ui.add(Button::new(RichText::new("Advanced").size(13.5).color(DIM)).frame(false));
            Popup::menu(&m).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                ui.set_width(300.0);
                ui.label(RichText::new("Finds your pitch with").color(DIM));
                for (k, a, b) in [(PitchModel::Rmvpe, "RMVPE", "Most reliable, also with noise around you"), (PitchModel::Fcpe, "FCPE", "Lighter on the graphics card")] { if menu_row(ui, a, b, c.pitch_model == k).clicked() { c.pitch_model = k; ch = true; } }
                ui.label(RichText::new("Understands speech with").color(DIM));
                for (k, a, b) in [(Embedder::ContentVec, "ContentVec", "What nearly every voice was trained with"), (Embedder::Spin, "Spin", "Only for voices trained with it")] { if menu_row(ui, a, b, c.embedder == k).clicked() { c.embedder = k; ch = true; } }
                ui.separator();
                let m = &sh.meters; let mut num = |a: &str, b: String| { ui.horizontal(|ui| { ui.label(RichText::new(a).color(DIM)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(b)); }); };
                num("Microphone hands over after", format!("{:.1} ms", m.mic_ms.get())); num("Graphics card per block", format!("{:.1} ms, worst {:.1}", m.gpu_ms.get(), m.gpu_worst.get())); num("Kept in reserve", format!("{:.1} ms", m.wait_ms.get())); num("Queued in the output", format!("{:.1} ms", m.device_ms.get())); num("Interruptions", format!("{}", m.gaps.load(Relaxed)));
            });
        }); });
        let fixed = sh.delay_ms() - sh.settings.load().timing.delay_ms();
        ui.scope(|ui| { ui.spacing_mut().item_spacing.y = 2.0; for (n, hint, t) in SPEEDS {
            let on = c.timing == t; let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
            if on || r.hovered() || r.has_focus() { ui.painter().rect_filled(rect, 6, if on { RAISED } else { PANEL }); }
            ui.painter().text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, n, if on { strong(15.0) } else { body(15.0) }, if on { VOICE } else { TEXT });
            ui.painter().text(rect.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, format!("{:.0} ms", fixed + t.delay_ms()), body(15.0), if on { TEXT } else { DIM });
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, n));
            if r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint).clicked() { c.timing = t; ch = true; }
        } });
        if ch { self.push(); }
    }

    fn bottom(&mut self, ui: &mut Ui) {
        let sh = self.live.shared.clone(); let set = sh.settings.load_full(); let mut ch = false;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let key = |k: u16| if k == 0 { "\nRight-click to set a key that works in any game".to_string() } else { format!("\nKey: {}. Right-click to change it", keys::name(k)) };
            let r = button_wide(ui, if set.muted { icon::MIC_OFF } else { icon::MIC }, if self.binding == 1 { "Press a key" } else if set.muted { "Unmute" } else { "Mute" }, set.muted, ALERT, 104.0).on_hover_text(format!("Silence what goes out{}", key(self.cfg.key_mute)));
            if r.clicked() { self.flip(true); } if r.secondary_clicked() { self.binding = 1; }
            let r = button(ui, icon::ME, if self.binding == 2 { "Press a key" } else { "My real voice" }, set.bypass, ALERT).on_hover_text(format!("Send your own voice instead{}", key(self.cfg.key_bypass)));
            if r.clicked() { self.flip(false); } if r.secondary_clicked() { self.binding = 2; }
            ui.add_space(6.0);
            let c = &mut self.cfg.settings;
            if button(ui, icon::EAR, "Hear myself", c.monitor_on, VOICE).on_hover_text("Plays the finished voice in your headphones. Speakers would echo.").clicked() { c.monitor_on = !c.monitor_on; ch = true; }
            if c.monitor_on {
                ui.allocate_ui(vec2(90.0, 20.0), |ui| ch |= track(ui, &mut c.monitor_db, -40.0..=6.0, -6.0, true, VOICE, "Headphone volume").on_hover_text("Headphone volume").changed());
                let dev = sh.devices.load(); let m = ui.add(Button::new(RichText::new(icon::DOWN).color(DIM)).frame(false)).on_hover_text("Choose the headphones");
                Popup::menu(&m).show(|ui| { ui.set_width(280.0); if menu_row(ui, "Automatic", dev.speakers("").map_or("", |d| &d.name), c.monitor.is_empty()).clicked() { c.monitor.clear(); ch = true; } for d in &dev.outputs { if menu_row(ui, &d.name, &d.detail, d.id == c.monitor).clicked() { c.monitor = d.id.clone(); ch = true; } } });
                let e = sh.monitor_error.lock().clone(); if !e.is_empty() { ui.label(RichText::new(icon::WARN).color(ALERT)).on_hover_text(e); }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if sh.recording.load(Relaxed) {
                    let s = self.recording_since.elapsed().as_secs();
                    if button(ui, icon::STOP, &format!("Stop {}:{:02}", s / 60, s % 60), true, ALERT).clicked() { self.live.stop_recording(); self.say("Recording saved."); }
                } else if button(ui, icon::RECORD, "Record", false, ALERT).on_hover_text("Save what others hear as a WAV file").clicked() && let Some(p) = rfd::FileDialog::new().set_title("Save the recording").add_filter("WAV", &["wav"]).set_file_name("Mynah recording.wav").save_file() {
                    match self.live.record(p) { Ok(()) => self.recording_since = Instant::now(), Err(e) => self.say(format!("Recording failed: {e}")) }
                }
                self.tape(ui);
            });
        });
        if ch { self.push(); }
    }
    fn tape(&mut self, ui: &mut Ui) {
        let sh = self.live.shared.clone(); let t = sh.tape.load_full();
        if button(ui, icon::OPEN, if t.is_some() { "" } else { "Play a file" }, false, VOICE).on_hover_text("Play a sound file as if you were saying it").clicked() && let Some(p) = rfd::FileDialog::new().set_title("Choose a recording to speak").add_filter("Sound", &clip::KINDS).pick_file() { self.open(p); }
        let Some(t) = &*t else { return };
        let on = sh.tape_on.load(Relaxed); let lp = sh.tape_loop.load(Relaxed);
        if button(ui, icon::LOOP, "", lp, VOICE).on_hover_text("Repeat").clicked() { sh.tape_loop.store(!lp, Relaxed); }
        if button(ui, if on { icon::STOP } else { icon::PLAY }, "", on, VOICE).on_hover_text(if on { "Back to the microphone" } else { "Play" }).clicked() { sh.tape_on.store(!on, Relaxed); }
        let len = t.sound.len().max(1) as f32; let mut at = sh.tape_at.load(Relaxed) as f32 / len;
        let w = (ui.available_width() - 16.0).clamp(60.0, 200.0);
        ui.allocate_ui(vec2(w, 40.0), |ui| ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add(Label::new(RichText::new(&t.name).size(13.5).color(if on { VOICE } else { DIM })).truncate());
            if track(ui, &mut at, 0.0..=1.0, 0.0, on, VOICE, "Position").changed() { sh.tape_at.store((at * len) as usize / 480 * 480, Relaxed); }
        }));
    }

    fn dialogs(&mut self, ctx: &Context) {
        let Some(ask) = &mut self.ask else { return };
        let mut done = false; let mut go = false;
        let m = Modal::new(Id::unique("ask")).frame(Frame::new().fill(PANEL).stroke(Stroke::new(1.0, LINE)).corner_radius(10).inner_margin(20)).show(ctx, |ui| {
            ui.set_width(340.0);
            let field = |ui: &mut Ui, s: &mut String| { let r = ui.add(TextEdit::singleline(s).desired_width(f32::INFINITY).margin(vec2(10.0, 8.0)).char_limit(60)); if ui.memory(|m| m.focused().is_none()) { r.request_focus(); } r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) };
            let (yes, tint) = match ask {
                Ask::Delete(id) => { let n = self.voices.iter().find(|v| v.id == *id).map_or("", |v| &v.name); heading(ui, &format!("Remove {n}?")); note(ui, "Its copy in Mynah and the settings you made for it are deleted. The file you added it from stays where it is.", DIM); ("Remove", ALERT) }
                Ask::Rename(_, n) => { heading(ui, "Rename voice"); go |= field(ui, n); ("Rename", VOICE) }
                Ask::SavePreset(n) => { heading(ui, "Save these effects"); go |= field(ui, n); ("Save", VOICE) }
            };
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| { if button(ui, "", yes, true, tint).clicked() { go = true; } if button(ui, "", "Cancel", false, VOICE).clicked() { done = true; } });
        });
        if m.should_close() { done = true; }
        if go {
            match self.ask.take().unwrap() {
                Ask::Delete(id) => {
                    if let Some(v) = self.voices.iter().find(|v| v.id == id).cloned() {
                        if self.cfg.settings.voice == id { let next = self.voices.iter().find(|v| v.id != id).map(|v| v.id.clone()).unwrap_or_default(); self.dirty = None; self.cfg.settings.voice = next; self.sound = self.voice().map(Sound::load).unwrap_or_default(); self.push(); }
                        if let Err(e) = std::fs::remove_dir_all(&v.dir) { self.say(format!("Could not remove it: {e}")); }
                    }
                    self.voices = voice::list(&self.paths);
                }
                Ask::Rename(id, n) => if !n.trim().is_empty() && let Some(v) = self.voices.iter_mut().find(|v| v.id == id) { v.name = n.trim().into(); let r = v.save(); if let Err(e) = r { self.say(e.to_string()); } self.voices = voice::list(&self.paths); },
                Ask::SavePreset(n) => if !n.trim().is_empty() { let n = n.trim().to_string(); self.cfg.presets.retain(|p| p.0 != n); self.cfg.presets.push((n, self.sound.fx.clone())); self.push(); },
            }
        } else if done { self.ask = None; }
    }
}

/// Development only: pictures and clicks without a person, so the window can be checked. Built with `--features inspect`.
fn inspect(key: &str) -> Option<String> { if cfg!(feature = "inspect") { std::env::var(key).ok() } else { None } }

const MICS: [(MicKind, &str); 5] = [(MicKind::Studio, "Studio condenser"), (MicKind::Dynamic, "Broadcast dynamic"), (MicKind::Headset, "Gaming headset"), (MicKind::Laptop, "Laptop"), (MicKind::Phone, "Phone")];

type More<'a> = Option<&'a mut dyn FnMut(&mut Ui) -> bool>;
/// One effect: switch, name, its main control. Names with an arrow open the rest.
#[allow(clippy::too_many_arguments)]
fn row(ui: &mut Ui, name: &str, hint: &str, on: &mut bool, v: &mut f32, range: std::ops::RangeInclusive<f32>, home: f32, u: Unit, more: More) -> bool {
    let mut ch = false;
    ui.horizontal(|ui| {
        ui.set_height(30.0); ui.spacing_mut().item_spacing.x = 10.0;
        ch |= switch(ui, on, name).changed();
        let c = if *on { TEXT } else { DIM };
        let (rect, r) = ui.allocate_exact_size(vec2(104.0, 28.0), if more.is_some() { Sense::click() } else { Sense::hover() });
        let g = ui.painter().layout_no_wrap(name.into(), body(15.0), if more.is_some() && r.hovered() { VOICE } else { c }); let gx = g.size().x;
        ui.painter().galley(pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, c);
        if let Some(more) = more {
            ui.painter().text(pos2(rect.left() + gx + 11.0, rect.center().y + 1.0), Align2::CENTER_CENTER, icon::DOWN, body(11.0), DIM);
            Popup::menu(&r).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| { ui.set_width(240.0); if more(ui) { ch = true; *on = true; } });
        }
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name)); r.on_hover_text(hint);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if value(ui, v, range.clone(), u, *on, 58.0) { ch = true; *on = true; }
            if track(ui, v, range, home, *on, VOICE, name).changed() { ch = true; *on = true; }
        });
    });
    ch
}
fn toggle(ui: &mut Ui, name: &str, hint: &str, on: &mut bool) -> bool {
    ui.horizontal(|ui| {
        let l = ui.add(Label::new(name).sense(Sense::click())); if l.clicked() { *on = !*on; }
        let hit = l.on_hover_text(hint).clicked();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| switch(ui, on, name).changed()).inner || hit
    }).inner
}

thread_local! { static CTX: std::cell::RefCell<Context> = std::cell::RefCell::new(Context::default()); }

impl eframe::App for App {
    /// MYNAH_DO is a list like "2.0 click 100 200; 3.0 drag 10 10 50 10".
    fn raw_input_hook(&mut self, _: &Context, raw: &mut RawInput) {
        let Some(list) = inspect("MYNAH_DO") else { return };
        let now = raw.time.unwrap_or(0.0); let prev = std::mem::replace(&mut self.script_time, now);
        for step in list.split(';') {
            let w: Vec<&str> = step.split_whitespace().collect(); let n = |i: usize| w.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            let t = n(0) as f64; let hit = |d: f64| prev < t + d && now >= t + d; if w.len() < 4 { continue; }
            let (a, b) = (pos2(n(2), n(3)), if w[1] == "drag" { pos2(n(4), n(5)) } else { pos2(n(2), n(3)) });
            let press = |p: Pos2, pressed: bool| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            if hit(0.0) { raw.events.push(Event::PointerMoved(a)); } if w[1] == "hover" { continue; }
            if hit(0.05) { raw.events.push(press(a, true)); } if hit(0.15) { raw.events.push(Event::PointerMoved(b)); } if hit(0.25) { raw.events.push(press(b, false)); }
        }
    }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone(); CTX.with(|c| *c.borrow_mut() = ctx.clone());
        self.events(&ctx);
        let flat = |x: i8, y: i8| Frame::new().fill(GROUND).inner_margin(Margin::symmetric(x, y));
        Panel::top("top").exact_size((ui.available_height() * 0.215).clamp(140.0, 240.0)).frame(flat(0, 0)).show_separator_line(false).resizable(false).show(ui, |ui| self.top(ui));
        Panel::bottom("bottom").exact_size(58.0).frame(flat(20, 8)).resizable(false).show(ui, |ui| self.bottom(ui));
        Panel::left("voices").exact_size(216.0).frame(flat(16, 16)).resizable(false).show(ui, |ui| self.list(ui));
        Panel::right("side").exact_size(276.0).frame(flat(20, 16)).resizable(false).show(ui, |ui| { ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.side(ui)); });
        CentralPanel::default().frame(flat(24, 16)).show(ui, |ui| { ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.middle(ui)); });
        self.dialogs(&ctx);

        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let busy = self.busy.last().cloned(); let old = self.message.as_ref().is_some_and(|m| m.1.elapsed().as_secs() > 7 || m.0.is_empty()); if old { self.message = None; }
        let toast = if hovering { Some("Drop it to add the voice or play the sound".to_string()) } else { self.message.as_ref().map(|m| m.0.clone()).or(busy) };
        if let Some(t) = toast { Area::new(Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -72.0)).order(Order::Tooltip).interactable(false).show(&ctx, |ui| { Frame::new().fill(TEXT).corner_radius(8).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| { ui.set_max_width(560.0); ui.label(RichText::new(t).color(GROUND)); }); }); }

        // For checking the look without a person: save one picture of the window and leave.
        if self.shot.as_ref().is_some_and(|s| ctx.input(|i| i.time) > s.1) && let Some((p, _)) = self.shot.take() {
            let c = ctx.clone(); ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(move |im| { save_png(&p, &im); c.send_viewport_cmd(ViewportCommand::Close); c.request_repaint(); })));
        }
        // The picture moves all the time while the window is visible. Minimised, nothing is drawn at all.
        let front = ctx.input(|i| i.focused); ctx.request_repaint_after(Duration::from_millis(if front { 8 } else { 33 }));
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { self.keys.2.store(true, Relaxed); if self.live.shared.recording.load(Relaxed) { self.live.stop_recording(); std::thread::sleep(Duration::from_millis(200)); } self.dirty.get_or_insert(Instant::now()); self.save();
        // Everything is saved, and Windows gives back the devices and the graphics card faster than an orderly shutdown would.
        std::process::exit(0);
    }
}
fn save_png(p: &Path, im: &ColorImage) { let b: Vec<u8> = im.pixels().iter().flat_map(|c| c.to_array()).collect(); let _ = image::save_buffer(p, &b, im.resolution()[0] as u32, im.resolution()[1] as u32, image::ColorType::Rgba8); }
