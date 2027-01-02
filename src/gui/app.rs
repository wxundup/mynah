use super::{art::{Art, BIRDS}, pages::{PAGES, Page, bar}, scene::Sonogram, widgets::*};
use anyhow::Result;
use eframe::egui::*;
use mynah::{cable::{self, Outcome}, clip, fit::{self, Fitted}, likeness::Profile, live::*, melody, open, setup::Paths, store::{Config, DONE, Sound, keys}, update::{self, Offer}, voice::{self, Voice}};
use std::{collections::HashMap, path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering::Relaxed}, mpsc}, time::{Duration, Instant}};

pub(super) enum Done { Installed(Result<fit::Tools>), /// Files another copy of Mynah was asked to open, and a voice that was just downloaded.
    Opened(Vec<PathBuf>), Found(PathBuf), /// Voices that were in the downloads folder before Mynah was.
    Nearby(Vec<PathBuf>), Clips(Vec<PathBuf>), Checked(Vec<PathBuf>, Result<(f32, Vec<fit::Clip>)>), Made(Result<Fitted>),
    Voice(Result<Voice>), Fitted(String, Result<Fitted>), Folder(String, PathBuf, usize, f32), Source(String, PathBuf), Nothing, Target(String, String, Result<Profile>), Tape(Result<Tape>), Cable(Result<Outcome>), /// What GitHub has, and whether somebody asked or Mynah did by itself.
    Newest(Result<Option<Offer>>, bool), Update(Result<PathBuf>) }
#[derive(PartialEq)]
pub(super) enum Ask { Delete(String), Forget, Rename(String, String), SavePreset(String) }

/// Reading aloud: which sentence, and how much had been recorded when it appeared.
pub(super) struct Reading { pub line: usize, pub mark: f32, pub was_muted: bool }

/// A voice to be made: its recordings, what was heard in them, and the rest of the form.
#[derive(Default)]
pub(super) struct Plan { pub clips: Vec<PathBuf>, pub heard: Option<Result<(f32, Vec<fit::Clip>), String>>, pub name: String, pub agreed: bool, pub length: usize }

/// A newer version, and how far it has come.
pub(super) struct Update { pub offer: Offer, open: bool, getting: Option<Arc<Getting>>, error: String }
#[derive(Default)]
struct Getting { have: AtomicU64, stop: AtomicBool }

/// Seconds of talking it takes to know how high somebody speaks.
pub(super) const TALK: f32 = 8.0;

pub struct App {
    pub(super) update: Option<Update>, asked: Instant, gauged: Instant, pub(super) asking: bool,
    pub(super) paths: Paths, pub(super) live: Live, pub(super) cfg: Config, pub(super) sound: Sound, pub(super) voices: Vec<Voice>, pub(super) picture: Sonogram, mark: TextureHandle, pub(super) art: Art,
    pub(super) page: Page, pub(super) birds: HashMap<String, usize>,
    /// Fitting: the training tools if this PC has them, seconds of you on disk, what the chosen folder holds, the running job, and the voices before and after.
    pub(super) installing: Option<Arc<parking_lot::Mutex<(String, f32)>>>,
    pub(super) install_error: Option<String>,
    pub(super) tools: Option<fit::Tools>, pub(super) mine: f32, pub(super) survey: Option<(PathBuf, usize, f32)>, pub(super) job: Option<fit::Job>, pub(super) pair: Option<(String, String)>, pub(super) reading: Option<Reading>,
    pub(super) tx: mpsc::Sender<Done>, rx: mpsc::Receiver<Done>, busy: Vec<String>, message: Option<(String, Instant)>, pub(super) ask: Option<Ask>, listening: bool, pub(super) binding: u8,
    /// Downloaded voices to ask about, whether to look for them, the voice being made, and the page of the first steps.
    found: Vec<PathBuf>, notice: Arc<AtomicBool>, pub(super) plan: Plan, pub(super) making: bool, pub(super) step: usize, pub(super) nearby: Vec<PathBuf>,
    dirty: Option<Instant>, keys: Arc<(AtomicU16, AtomicU16, AtomicBool)>, recording_since: Instant, shot: Option<(PathBuf, f64)>, script_time: f64,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, paths: Paths, mut cfg: Config) -> Self {
        style(&cc.egui_ctx); CTX.with(|c| *c.borrow_mut() = cc.egui_ctx.clone());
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
        // Files that were opened in Explorer while Mynah runs, and voices that were just downloaded.
        let (tx, rx) = mpsc::channel(); let notice = Arc::new(AtomicBool::new(cfg.notice));
        let (send, k, on, ctx, inbox, since) = (tx.clone(), keys.clone(), notice.clone(), cc.egui_ctx.clone(), paths.clone(), if cfg.looked > 0 { cfg.looked } else { open::now() });
        std::thread::spawn(move || {
            let mut watch = open::downloads().map(|d| open::Watch::new(d, since));
            for round in 0u32.. {
                if k.2.load(Relaxed) { return; } let mut news = vec![];
                if let Some(f) = open::handed(&inbox) { news.push(Done::Opened(f)); }
                if round % 4 == 0 && on.load(Relaxed) && let Some(w) = &mut watch { news.extend(w.look().into_iter().map(Done::Found)); }
                for n in news { let _ = send.send(n); ctx.request_repaint(); } std::thread::sleep(Duration::from_millis(400));
            }
        });
        let im = image::load_from_memory(include_bytes!("../../assets/mark.png")).unwrap().to_rgba8();
        let mark = cc.egui_ctx.load_texture("mark", ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], &im), TextureOptions::LINEAR);
        let shot = inspect("MYNAH_SHOT").map(|p| (PathBuf::from(p), inspect("MYNAH_SHOT_AT").and_then(|s| s.parse().ok()).unwrap_or(4.0)));
        let mut app = Self { update: None, asked: Instant::now(), gauged: Instant::now(), asking: false, picture: Sonogram::new(&cc.egui_ctx), mark, art: Art::default(), page: Page::Talk, birds: HashMap::new(), installing: None, install_error: None,
            tools: mynah::training::find(&paths.data).or_else(|| if inspect("MYNAH_NO_DEV_TOOLS").is_some() { None } else { fit::Tools::find() }), mine: fit::seconds(&fit::recordings(&paths)), survey: None, job: None, pair: None, reading: None, paths, live, cfg, sound, voices, tx, rx, busy: vec![], message: None, ask: None, listening: false, binding: 0, found: vec![], notice, plan: Plan::default(), making: false, step: 0, nearby: vec![], dirty: None, keys, recording_since: Instant::now(), shot, script_time: 0.0 };
        app.flock();
        update::tidy(&app.paths);
        if app.cfg.version != update::NOW { if !app.cfg.version.is_empty() { app.say(format!("Mynah is now version {}.", update::NOW)); } app.cfg.version = update::NOW.into(); app.dirty = Some(Instant::now()); }
        match app.cfg.first { None => app.begin(&cc.egui_ctx, 0), Some(i) if i < DONE => app.begin(&cc.egui_ctx, i), _ => {} }
        for p in open::asked() { app.arrive(p); }
        if app.cfg.updates { app.look(&cc.egui_ctx, false); }
        if let Some(p) = inspect("MYNAH_PLAY").filter(|p| !p.is_empty()) { app.open(PathBuf::from(p)); }
        if let Some(p) = inspect("MYNAH_PAGE").and_then(|p| p.parse::<usize>().ok()) { app.page = match p { 6 => Page::Make, 7 => Page::Start, _ => PAGES[p.min(5)].0 }; }
        if let Some(p) = inspect("MYNAH_CLIPS") { app.plan.name = "Anna".into(); app.plan.agreed = true; app.add_clips(&cc.egui_ctx, p.split('|').map(PathBuf::from).collect()); }
        if let Some(p) = inspect("MYNAH_STEP").and_then(|p| p.parse().ok()) { app.step = p; }
        app
    }

    fn work(&mut self, name: &str, ctx: &Context, f: impl FnOnce() -> Done + Send + 'static) {
        self.busy.push(name.into()); let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || { let _ = tx.send(f()); ctx.request_repaint(); });
    }
    pub(super) fn say(&mut self, t: impl Into<String>) { self.message = Some((t.into(), Instant::now())); }
    pub(super) fn voice(&self) -> Option<&Voice> { self.voices.iter().find(|v| v.id == self.cfg.settings.voice) }

    /// Sends the current settings to the engine and remembers to save them.
    pub(super) fn push(&mut self) {
        let now = self.live.shared.settings.load();
        self.cfg.settings.muted = now.muted; self.cfg.settings.bypass = now.bypass;
        self.cfg.settings.tune = self.sound.tune; self.cfg.settings.fx = self.sound.fx.clone();
        self.live.set(self.cfg.settings.clone()); self.dirty = Some(Instant::now());
    }
    pub(super) fn remember(&mut self) { self.dirty.get_or_insert(Instant::now()); }
    fn save(&mut self) { if self.dirty.take().is_some() { self.cfg.looked = open::now(); self.cfg.save(&self.paths); if let Some(v) = self.voice() { self.sound.save(v); } } }
    pub(super) fn choose(&mut self, id: String) {
        if id == self.cfg.settings.voice { return; }
        self.save(); self.cfg.settings.voice = id; self.listening = false;
        self.sound = self.voice().map(Sound::load).unwrap_or_default(); self.push();
    }
    fn flip(&mut self, mute: bool) { self.live.shared.settings.rcu(|s| { let mut s = (**s).clone(); if mute { s.muted = !s.muted } else { s.bypass = !s.bypass } s }); }

    /// Every voice has a bird of its own, and keeps it.
    fn flock(&mut self) {
        self.birds.clear(); let mut free = vec![];
        for v in &self.voices { match Sound::load(v).bird { Some(b) => { self.birds.insert(v.id.clone(), b as usize % BIRDS); } None => free.push(v.clone()) } }
        for v in free {
            let b = (0..BIRDS).min_by_key(|b| self.birds.values().filter(|x| *x == b).count()).unwrap_or(0); self.birds.insert(v.id.clone(), b);
            let mut s = Sound::load(&v); s.bird = Some(b as u8); s.save(&v); if v.id == self.cfg.settings.voice { self.sound.bird = s.bird; }
        }
    }
    pub(super) fn bird(&self, id: &str) -> usize { self.birds.get(id).copied().unwrap_or(0) }
    /// Your usual pitch in Hz, 0 until you have talked.
    pub(super) fn my_pitch(&self) -> f32 { if self.live.shared.tape_on.load(Relaxed) { self.live.shared.meters.center.get() } else { self.cfg.pitch } }
    pub(super) fn mute(&self, on: bool) { self.live.shared.settings.rcu(|s| { let mut s = (**s).clone(); s.muted = on; s }); }

    /// A file that came from Explorer. Opening the same voice twice picks it instead of adding it again.
    pub(super) fn arrive(&mut self, p: PathBuf) { self.open(p); if self.touring() { self.page = Page::Start; self.go(1); } else { self.page = Page::Voices; } }
    fn known(&self, p: &Path) -> Option<&Voice> { let at = |p: &Path| p.metadata().and_then(|m| m.modified()).ok(); self.voices.iter().find(|v| v.source == p && at(&v.dir.join("voice.json")) >= at(p)) }

    /// Voices become voices, sound files play in place of the microphone.
    fn open(&mut self, p: PathBuf) {
        let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase(); let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let ctx = self.mark_ctx();
        if let Some(v) = self.known(&p).cloned() { self.say(format!("{} is already here.", v.name)); self.choose(v.id); }
        else if ext == "pth" || ext == "zip" { let paths = self.paths.clone(); self.work(&format!("Adding {name}"), &ctx, move || { let ix = voice::find_index(&p); Done::Voice(voice::import(&paths, &p, ix.as_deref(), None)) }); }
        else if ext == "index" { if !self.late(&p) { self.say("Drop the .pth file of this voice. The index next to it is picked up with it."); } }
        else if clip::KINDS.contains(&ext.as_str()) { self.work(&format!("Opening {name}"), &ctx, move || Done::Tape(clip::load(&p).map(|x| Tape { name, sound: Arc::new(x) }))); }
        else { self.say("Mynah opens RVC voices (.pth or .zip) and sound files."); }
    }
    /// An index that came after its voice. Browsers finish the small file first.
    fn late(&mut self, p: &Path) -> bool {
        let Some(v) = self.voices.iter_mut().find(|v| v.rows == 0 && v.source.parent() == p.parent() && voice::find_index(&v.source).as_deref() == Some(p)) else { return false };
        match voice::attach(v, p) { Ok(()) => { let (id, t) = (v.id.clone(), format!("{} got its index file.", v.name)); if id == self.cfg.settings.voice { self.live.reload(); } self.say(t); } Err(e) => { let e = format!("{e:#}"); self.say(e); } } true
    }
    /// Asks about a voice that was just downloaded.
    fn ask_found(&mut self, ctx: &Context) {
        let Some(p) = self.found.first().cloned() else { return }; let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned(); let (mut add, mut no) = (false, false);
        Area::new(Id::unique("found")).anchor(Align2::RIGHT_TOP, vec2(-24.0, 24.0)).order(Order::Foreground).show(ctx, |ui| Frame::new().fill(RAISED).stroke(Stroke::new(1.0, TRACK)).corner_radius(10).inner_margin(18).show(ui, |ui| {
            ui.set_width(320.0); ui.add(Label::new(RichText::new(format!("Add {name}?")).font(strong(17.0))).truncate()); note(ui, "This voice just arrived in your downloads.", DIM); ui.add_space(4.0);
            ui.horizontal(|ui| { add = button(ui, icon::PLUS, "Add this voice", true, VOICE).clicked(); no = button(ui, "", "Not now", false, VOICE).clicked(); });
        }));
        if add || no { self.found.remove(0); } if add { self.arrive(p); }
    }
    fn mark_ctx(&self) -> Context { CTX.with(|c| c.borrow().clone()) }

    /// Asks GitHub for a newer version. Mynah itself only speaks up when there is one.
    pub(super) fn look(&mut self, ctx: &Context, wanted: bool) {
        if self.asking { return; } self.asking = true; self.asked = Instant::now(); let (tx, c) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || { let _ = tx.send(Done::Newest(update::check(), wanted)); c.request_repaint(); });
    }
    pub(super) fn show_update(&mut self) { if let Some(u) = &mut self.update { u.open = true; } }

    /// What is new, and the button that installs it.
    fn offer(&mut self, ctx: &Context) {
        let Some(u) = &mut self.update else { return }; if !u.open { return; }
        let here = update::installed(); let size = u.offer.setup().size; let (mut go, mut close) = (false, false);
        let m = Modal::new(Id::unique("update")).frame(Frame::new().fill(PANEL).stroke(Stroke::new(1.0, LINE)).corner_radius(10).inner_margin(20)).show(ctx, |ui| {
            ui.set_width(420.0); heading(ui, &format!("Mynah {} is ready", u.offer.version)); ui.add_space(2.0);
            ScrollArea::vertical().max_height(260.0).show(ui, |ui| for n in &u.offer.notes { ui.horizontal_top(|ui| { ui.spacing_mut().item_spacing.x = 8.0; ui.label(RichText::new("•").color(VOICE)); ui.add(Label::new(n).wrap()); }); });
            ui.add_space(4.0);
            if let Some(g) = &u.getting {
                let have = g.have.load(Relaxed); bar(ui, have as f32 / size.max(1) as f32, VOICE); note(ui, &format!("{} of {} MB. You can keep talking until it restarts.", have / 1_000_000, size.div_ceil(1_000_000)), DIM);
            } else if !u.error.is_empty() { note(ui, &u.error, ALERT); }
            else { note(ui, if here { "Mynah closes, installs it and opens again. Your voice is gone for about ten seconds. Your voices and settings stay." } else { "This copy was not put here by the setup, so it cannot replace itself. The download page has the setup." }, DIM); }
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if u.getting.is_none() && button(ui, "", if !here { "Open the download page" } else if u.error.is_empty() { "Update and restart" } else { "Try again" }, true, VOICE).clicked() { go = true; }
                if button(ui, "", if u.getting.is_some() { "Cancel" } else { "Later" }, false, VOICE).clicked() { close = true; }
            });
        });
        if m.should_close() { close = true; }
        if go && !here { ctx.open_url(OpenUrl::new_tab(update::PAGE)); close = true; }
        if close { u.open = false; if let Some(g) = u.getting.take() { g.stop.store(true, Relaxed); } }
        else if go {
            let g = Arc::new(Getting::default()); u.getting = Some(g.clone()); u.error.clear(); let (tx, c, paths, o) = (self.tx.clone(), ctx.clone(), self.paths.clone(), u.offer.clone());
            std::thread::spawn(move || { let r = update::fetch(&paths, &o, &|n| { g.have.store(n, Relaxed); !g.stop.load(Relaxed) }); if !g.stop.load(Relaxed) { let _ = tx.send(Done::Update(r)); c.request_repaint(); } });
        }
    }

    fn events(&mut self, ctx: &Context) {
        if self.cfg.updates && self.asked.elapsed() > Duration::from_secs(6 * 3600) { self.look(ctx, false); }
        while let Ok(d) = self.rx.try_recv() {
            if !matches!(d, Done::Installed(..) | Done::Opened(..) | Done::Found(..) | Done::Nearby(..) | Done::Checked(..) | Done::Made(..) | Done::Fitted(..) | Done::Newest(..) | Done::Update(..)) && !self.busy.is_empty() { self.busy.remove(0); }
            match d {
                Done::Voice(Ok(v)) => { self.voices = voice::list(&self.paths); self.flock(); if v.rows == 0 { self.say(format!("{} has no index file, so Pull to the voice does nothing for it.", v.name)); } self.choose(v.id); }
                Done::Tape(Ok(t)) => { if inspect("MYNAH_PLAY").is_some() { self.live.shared.tape_loop.store(true, Relaxed); } self.live.play(t) },
                Done::Target(id, name, Ok(p)) => if id == self.cfg.settings.voice { self.sound.target = Some(p); self.sound.target_name = name; self.sound.fitted = false; self.listening = true; self.push(); },
                Done::Nothing => {}
                Done::Opened(files) => { ctx.send_viewport_cmd(ViewportCommand::Minimized(false)); ctx.send_viewport_cmd(ViewportCommand::Focus); for f in files { self.arrive(f); } }
                Done::Found(p) => if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("index")) { self.late(&p); } else if self.known(&p).is_none() && !self.found.contains(&p) { self.nearby.retain(|n| *n != p); self.found.push(p); ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational)); },
                Done::Nearby(v) => self.nearby = v.into_iter().filter(|p| self.known(p).is_none() && !self.found.contains(p)).collect(),
                Done::Clips(v) => self.add_clips(ctx, v),
                Done::Checked(of, r) => if of == self.plan.clips { self.plan.heard = Some(r.map_err(|e| format!("{e:#}"))); },
                Done::Made(r) => { self.job = None; self.making = false; match r {
                    Ok(f) => {
                        let mut s = Sound { natural: f.target_pitch, lively: f.target_lively, ..Sound::default() }; s.tune.similarity = 0.3; s.save(&f.voice); if f.your_pitch > 0.0 { self.cfg.pitch = f.your_pitch; }
                        if let [d] = &self.plan.clips[..] && d.is_dir() { self.cfg.recordings.push((f.voice.id.clone(), d.clone())); }
                        self.say(format!("{} is ready. Talk, and hear what it does.", f.voice.name)); self.plan = Plan::default(); self.voices = voice::list(&self.paths); self.flock(); self.choose(f.voice.id);
                        if self.touring() { self.page = Page::Start; self.go(2); } else if self.page == Page::Make { self.page = Page::Talk; } ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational));
                    }
                    Err(e) => self.say(format!("{e:#}")),
                } }
                Done::Installed(result) => {
                    self.installing = None;
                    match result {
                        Ok(t) => { self.tools = Some(t); self.say("Training tools are ready."); self.recheck(ctx); }
                        Err(e) => self.install_error = Some(format!("{e:#}")),
                    }
                }
                Done::Newest(r, wanted) => { self.asking = false; match r {
                    Ok(Some(o)) => if self.update.as_ref().is_none_or(|u| u.getting.is_none() && u.offer != o) { self.update = Some(Update { offer: o, open: wanted, getting: None, error: String::new() }); } else if wanted { self.show_update(); },
                    Ok(None) => if wanted { self.say("You have the newest version."); },
                    Err(e) => if wanted { self.say(format!("{e:#}")); },
                } }
                Done::Update(r) => if let Some(u) = &mut self.update { u.getting = None; match r.and_then(|p| update::start(&p)) { Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close), Err(e) => u.error = format!("{e:#}") } },
                Done::Folder(id, d, n, m) => if n == 0 { self.say("There are no WAV, FLAC or MP3 files in that folder."); } else { self.cfg.recordings.retain(|r| r.0 != id); self.cfg.recordings.push((id, d.clone())); self.survey = Some((d, n, m)); self.push(); },
                Done::Source(id, p) => if let Some(v) = self.voices.iter_mut().find(|v| v.id == id) { v.source = p; if let Err(e) = v.save() { self.say(e.to_string()); } },
                Done::Fitted(from, r) => { self.job = None; match r {
                    Ok(f) => {
                        // It starts with the settings of the voice it came from, at the height the two of you really have.
                        let mut s = self.voices.iter().find(|v| v.id == from).map(Sound::load).unwrap_or_default(); s.bird = Some(self.bird(&from) as u8); s.tune.similarity = 0.3;
                        if f.target_pitch > 0.0 && f.your_pitch > 0.0 { s.tune.pitch = (120.0 * (f.target_pitch / f.your_pitch).log2()).round() / 10.0; s.fitted = true; if self.cfg.pitch <= 0.0 { self.cfg.pitch = f.your_pitch; } }
                        s.save(&f.voice); if let Some(d) = self.cfg.recordings.iter().find(|r| r.0 == from).map(|r| r.1.clone()) { self.cfg.recordings.push((f.voice.id.clone(), d)); }
                        self.voices = voice::list(&self.paths); self.flock(); self.pair = Some((from, f.voice.id.clone())); self.choose(f.voice.id); self.say("Done. The voice has learned your sounds.");
                    }
                    Err(e) => self.say(format!("{e:#}")),
                } }
                Done::Cable(Ok(o)) => self.say(match o {
                    Outcome::Ready { took_over: false } => "VB-CABLE is ready. Restart your PC when it suits you, to finish its setup.",
                    Outcome::Ready { took_over: true } => "VB-CABLE is ready, but Windows now sends all sound into it. Choose your headphones again in Windows sound settings.",
                    Outcome::Restart => "VB-CABLE is installed. Restart your PC to start using it.",
                    Outcome::Nothing => "VB-CABLE was not installed.",
                }),
                Done::Cable(Err(e)) | Done::Voice(Err(e)) | Done::Tape(Err(e)) | Done::Target(_, _, Err(e)) => self.say(format!("{e:#}")),
            }
        }
        let mut clips = vec![];
        for f in ctx.input(|i| i.raw.dropped_files.clone()) { let p = f.path().to_path_buf(); if self.page == Page::Make && (p.is_dir() || clip::KINDS.iter().any(|k| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(k)))) { clips.push(p); } else { self.open(p); } }
        if !clips.is_empty() { self.add_clips(ctx, clips); }
        // A voice that knows its own pitch finds its place as soon as Mynah knows yours.
        if self.sound.natural > 0.0 && !self.sound.fitted && self.cfg.pitch > 0.0 && !self.taped() && (self.sound.lively <= 0.0 || self.cfg.lively > 0.0 || self.page == Page::Start && self.live.shared.heard_seconds() > TALK + 4.0) && (self.page != Page::Start || self.live.shared.heard_seconds() >= TALK) { self.level(); }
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
        if self.gauged.elapsed().as_secs() >= 2 && !self.taped() {
            self.gauged = Instant::now();
            if let Some((hz, span)) = melody::habit(self.picture.melody(MOMENTS).iter().map(|m| m.0), 50) {
                let c = &mut self.cfg; let calm = |old: f32, new: f32| if old > 0.0 { old * 0.8 + new * 0.2 } else { new }; c.lively = calm(c.lively, span);
                let hz = calm(c.pitch, hz); if (hz / c.pitch.max(1.0)).log2().abs() > 0.02 { self.dirty.get_or_insert(Instant::now()); } c.pitch = hz;
            }
        }
        if self.dirty.is_some_and(|t| t.elapsed().as_millis() > 800) { self.save(); }
    }

    /// Whether a sound file talks instead of you. Tests can let one stand in for a person.
    fn taped(&self) -> bool { self.live.shared.tape_on.load(Relaxed) && inspect("MYNAH_AS_MIC").is_none() }
    /// Puts the voice at its own height, seen from yours, and meets its melody halfway.
    pub(super) fn level(&mut self) { self.sound.tune.pitch = ((120.0 * (self.sound.natural / self.cfg.pitch).log2()).round() / 10.0).clamp(-24.0, 24.0); self.sound.tune.range = melody::meet(self.sound.lively, self.cfg.lively); self.sound.tune.center = self.cfg.pitch; self.sound.fitted = true; self.push(); }
    pub(super) fn add_clips(&mut self, ctx: &Context, new: Vec<PathBuf>) {
        for p in new { if !self.plan.clips.contains(&p) { self.plan.clips.push(p); } } self.recheck(ctx);
    }
    pub(super) fn recheck(&mut self, ctx: &Context) {
        self.plan.heard = None; let Some(tools) = self.tools.clone() else { return }; if self.plan.clips.is_empty() { return; }
        let (tx, c, paths, clips) = (self.tx.clone(), ctx.clone(), self.paths.clone(), self.plan.clips.clone());
        std::thread::spawn(move || { let r = fit::check(&paths, &tools, &clips); let _ = tx.send(Done::Checked(clips, r)); c.request_repaint(); });
    }
    pub(super) fn pick_clips(&mut self, ctx: &Context, folder: bool) {
        self.work("Choosing recordings", ctx, move || { let d = rfd::FileDialog::new().set_title("Choose recordings of one person"); let v = if folder { d.pick_folder().map(|p| vec![p]) } else { d.add_filter("Sound", &["wav", "flac", "mp3", "ogg", "m4a"]).pick_files() }; v.map_or(Done::Nothing, Done::Clips) });
    }
    /// The first steps. Voices that are in the downloads folder already are offered there.
    pub(super) fn begin(&mut self, ctx: &Context, step: usize) {
        self.page = Page::Start; self.go(step); let (tx, c) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || if let Some(d) = open::downloads() { let mut w = open::Watch::new(d, open::now().saturating_sub(60 * 86_400)); w.look(); let mut v = w.look(); v.retain(|p| !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("index"))); v.truncate(3); let _ = tx.send(Done::Nearby(v)); c.request_repaint(); });
    }

    /// Offers to install VB-CABLE while the voice has nowhere to go.
    pub(super) fn cable(&mut self, ui: &mut Ui, main: bool) {
        const JOB: &str = "Installing VB-CABLE. Say yes to Windows, then press Install Driver in the window that opens.";
        if !self.live.shared.output_error.lock().contains("VB-CABLE") || self.busy.iter().any(|b| b == JOB) { return; }
        if button(ui, "", if cable::driver() { "Install VB-CABLE again" } else { "Install VB-CABLE" }, main, VOICE).on_hover_text("Downloads it from vb-audio.com and opens its installer. VB-CABLE is made by VB-Audio. It is free to use, and they ask for a donation if you like it.").clicked() { self.work(JOB, ui.ctx(), || Done::Cable(cable::install())); }
    }

    pub(super) fn add_voice(&mut self, ctx: &Context) {
        let paths = self.paths.clone();
        self.work("Adding the voice", ctx, move || match rfd::FileDialog::new().set_title("Choose an RVC voice").add_filter("RVC voice", &["pth", "zip"]).pick_file() { Some(p) => { let ix = voice::find_index(&p); Done::Voice(voice::import(&paths, &p, ix.as_deref(), None)) } None => Done::Nothing });
    }
    pub(super) fn pick_folder(&mut self, ctx: &Context, id: String) { self.work("Choosing a folder", ctx, move || match rfd::FileDialog::new().set_title("Choose the folder with recordings of this voice").pick_folder() { Some(d) => { let (n, m) = fit::survey(&d); Done::Folder(id, d, n, m) } None => Done::Nothing }); }
    /// Counts what is in a folder that was chosen another day.
    pub(super) fn count_folder(&mut self, ctx: &Context, id: String, d: PathBuf) { self.survey = Some((d.clone(), 0, 0.0)); self.work("Looking into the folder", ctx, move || { let (n, m) = fit::survey(&d); Done::Folder(id, d, n, m) }); }
    pub(super) fn pick_source(&mut self, ctx: &Context, id: String) { self.work("Choosing a file", ctx, move || match rfd::FileDialog::new().set_title("Choose the .pth file of this voice").add_filter("RVC voice", &["pth"]).pick_file() { Some(p) => Done::Source(id, p), None => Done::Nothing }); }

    pub(super) fn matching(&mut self, ui: &mut Ui) {
        if self.voice().is_none() { return; }
        let state = self.live.shared.matching.lock().clone(); let heard = self.live.shared.heard_seconds();
        let pick = |me: &mut Self, ctx: &Context| {
            let (tx, c, id) = (me.tx.clone(), ctx.clone(), me.cfg.settings.voice.clone()); me.busy.push("Listening to the recording".into());
            std::thread::spawn(move || { let r = rfd::FileDialog::new().set_title("Choose a clean recording of the voice you want to sound like").add_filter("Sound", &clip::KINDS).pick_file(); let d = match r { Some(p) => { let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned(); Done::Target(id, n, clip::load(&p).and_then(|x| Profile::of(&x))) } None => Done::Target(id, String::new(), Err(anyhow::anyhow!(""))) }; let _ = tx.send(d); c.request_repaint(); });
        };
        if state == Matching::Working { ui.label(RichText::new("Trying settings on you").color(VOICE)); ui.spinner(); }
        else if self.listening {
            if button(ui, "", "Cancel", false, VOICE).clicked() { self.listening = false; }
            ui.label(RichText::new(format!("Keep talking, {:.0} of 10 seconds", heard.min(10.0).floor())).color(VOICE));
        } else if self.sound.target.is_some() {
            if button(ui, icon::WAVE, "Match again", false, VOICE).on_hover_text("Talk for ten seconds, and Mynah sets everything on this page").clicked() { self.live.shared.heard.lock().clear(); self.listening = true; }
            if button(ui, icon::OPEN, "", false, VOICE).on_hover_text("Match with another recording").clicked() { pick(self, ui.ctx()); }
            if let Matching::Failed(e) = state { ui.add(Label::new(RichText::new(e).size(13.5).color(ALERT)).truncate()); }
        } else if button(ui, icon::WAVE, "Set this up for me", false, VOICE).on_hover_text("Pick a clip of the voice you want to sound like. Mynah listens to you for ten seconds, then sets everything on this page to land as close to it as it can.").clicked() { pick(self, ui.ctx()); }
    }

    fn rail(&mut self, ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover()); ui.painter().image(self.mark.id(), Rect::from_center_size(r.center() - vec2(0.0, 6.0), Vec2::splat(46.0)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE); ui.spacing_mut().item_spacing.y = 4.0;
        for (page, ico, name) in PAGES {
            // Settings sit at the bottom, away from the everyday pages.
            if page == Page::Setup {
                let new = self.update.is_some(); ui.add_space((ui.available_height() - if new { 116.0 } else { 64.0 }).max(0.0));
                if new && button_wide(ui, "", "Update", true, VOICE, ui.available_width()).on_hover_text("A newer version of Mynah is ready").clicked() { self.show_update(); }
                if new { ui.add_space(8.0); }
            }
            let on = self.page == page || page == Page::Voices && self.page == Page::Make; let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click()); let hot = ui.ctx().animate_bool(resp.id, resp.hovered());
            if on || hot > 0.0 { ui.painter().rect_filled(r, 9, if on { RAISED } else { mix(PANEL, RAISED, hot * 0.7) }); } if resp.has_focus() { ui.painter().rect_stroke(r, 9, Stroke::new(1.5, VOICE), StrokeKind::Inside); }
            ui.painter().text(r.center_top() + vec2(1.0, 23.0), Align2::CENTER_CENTER, ico, FontId::new(24.0, FontFamily::Name("fill".into())), if on { VOICE } else { DIM });
            ui.painter().text(r.center_bottom() - vec2(0.0, 14.0), Align2::CENTER_CENTER, name, if on { strong(13.5) } else { body(13.5) }, if on { TEXT } else { DIM });
            if page == (if self.making { Page::Voices } else { Page::Fit }) && let Some(j) = &self.job { let part = j.progress.lock().part; let b = Rect::from_min_size(r.left_bottom() + vec2(12.0, -5.0), vec2(r.width() - 24.0, 3.0)); ui.painter().rect_filled(b, 2, TRACK); ui.painter().rect_filled(b.with_max_x(b.left() + b.width() * part.clamp(0.0, 1.0)), 2, VOICE); }
            resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, name)); if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() { if self.reading.is_some() { self.stop_reading(true); } self.page = page; }
        }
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
                Ask::Forget => { heading(ui, "Delete your recordings?"); note(ui, "Everything you read aloud for Mynah is deleted from this PC. Voices that were fitted to you stay.", DIM); ("Delete", ALERT) }
                Ask::Rename(_, n) => { heading(ui, "Rename voice"); go |= field(ui, n); ("Rename", VOICE) }
                Ask::SavePreset(n) => { heading(ui, "Save these effects"); go |= field(ui, n); ("Save", VOICE) }
            };
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| { if button(ui, "", yes, true, tint).clicked() { go = true; } if button(ui, "", "Cancel", false, VOICE).clicked() { done = true; } });
        });
        if m.should_close() { done = true; }
        if go {
            match self.ask.take().unwrap() {
                Ask::Forget => { for f in fit::recordings(&self.paths) { let _ = std::fs::remove_file(f); } self.mine = 0.0; }
                Ask::Delete(id) => {
                    if let Some(v) = self.voices.iter().find(|v| v.id == id).cloned() {
                        if self.cfg.settings.voice == id { let next = self.voices.iter().find(|v| v.id != id).map(|v| v.id.clone()).unwrap_or_default(); self.dirty = None; self.cfg.settings.voice = next; self.sound = self.voice().map(Sound::load).unwrap_or_default(); self.push(); }
                        if let Err(e) = std::fs::remove_dir_all(&v.dir) { self.say(format!("Could not remove it: {e}")); }
                    }
                    self.voices = voice::list(&self.paths); self.flock();
                }
                Ask::Rename(id, n) => if !n.trim().is_empty() && let Some(v) = self.voices.iter_mut().find(|v| v.id == id) { v.name = n.trim().into(); let r = v.save(); if let Err(e) = r { self.say(e.to_string()); } self.voices = voice::list(&self.paths); },
                Ask::SavePreset(n) => if !n.trim().is_empty() { let n = n.trim().to_string(); self.cfg.presets.retain(|p| p.0 != n); self.cfg.presets.push((n, self.sound.fx.clone())); self.push(); },
            }
        } else if done { self.ask = None; }
    }
}

/// Development only: pictures and clicks without a person, so the window can be checked. Built with `--features inspect`.
fn inspect(key: &str) -> Option<String> { if cfg!(feature = "inspect") { std::env::var(key).ok() } else { None } }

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
            if w[1] == "wheel" { if hit(0.05) { raw.events.push(Event::MouseWheel { unit: MouseWheelUnit::Point, source: MouseWheelSource::Unknown, delta: vec2(0.0, n(4)), phase: TouchPhase::Move, modifiers: Modifiers::NONE }); } continue; }
            if hit(0.05) { raw.events.push(press(a, true)); } if hit(0.15) { raw.events.push(Event::PointerMoved(b)); } if hit(0.25) { raw.events.push(press(b, false)); }
        }
    }
    /// Also runs while the window is minimised, unlike `ui`: a voice opened in Explorer has to bring it back.
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) { self.events(ctx); }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone(); CTX.with(|c| *c.borrow_mut() = ctx.clone());
        let sh = self.live.shared.clone(); self.picture.tick(ui, &sh);
        if self.page != Page::Start || self.reading.is_some() {
        Panel::left("rail").exact_size(104.0).frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(8, 14))).resizable(false).show_separator_line(false).show(ui, |ui| self.rail(ui));
        Panel::bottom("bottom").exact_size(58.0).frame(Frame::new().fill(GROUND).inner_margin(Margin::symmetric(32, 8))).resizable(false).show(ui, |ui| self.bottom(ui));
        }
        CentralPanel::default().frame(Frame::new().fill(GROUND)).show(ui, |ui| if self.reading.is_some() { let r = ui.max_rect().shrink2(vec2(32.0, 26.0)); self.read_aloud(ui, r) } else { match self.page { Page::Make => self.make_page(ui), Page::Start => self.start_page(ui), Page::Talk => self.talk(ui), Page::Voices => self.voices_page(ui), Page::Fit => self.fit_page(ui), Page::Sound => self.sound_page(ui), Page::How => self.how_page(ui), Page::Setup => self.setup_page(ui) } });
        self.dialogs(&ctx); self.offer(&ctx); self.ask_found(&ctx); self.notice.store(self.cfg.notice, Relaxed);

        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let busy = self.busy.last().cloned(); let old = self.message.as_ref().is_some_and(|m| m.1.elapsed().as_secs() > 7 || m.0.is_empty()); if old { self.message = None; }
        let toast = if hovering { Some(if self.page == Page::Make { "Drop recordings of one person" } else { "Drop it to add the voice or play the sound" }.to_string()) } else { self.message.as_ref().map(|m| m.0.clone()).or(busy) };
        if let Some(t) = toast { Area::new(Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -72.0)).order(Order::Tooltip).interactable(false).show(&ctx, |ui| { Frame::new().fill(TEXT).corner_radius(8).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| { ui.set_max_width(560.0); ui.label(RichText::new(t).color(GROUND)); }); }); }

        // For checking the look without a person: save one picture of the window and leave.
        if self.shot.as_ref().is_some_and(|s| ctx.input(|i| i.time) > s.1) && let Some((p, _)) = self.shot.take() {
            let c = ctx.clone(); ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(move |im| { save_png(&p, &im); c.send_viewport_cmd(ViewportCommand::Close); c.request_repaint(); })));
        }
        // The picture moves all the time while the window is visible. Minimised, nothing is drawn at all.
        let front = ctx.input(|i| i.focused); ctx.request_repaint_after(Duration::from_millis(if front { 8 } else { 33 }));
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { if self.reading.is_some() { self.stop_reading(true); } self.job = None; self.keys.2.store(true, Relaxed); if self.live.shared.recording.load(Relaxed) { self.live.stop_recording(); std::thread::sleep(Duration::from_millis(200)); } self.dirty.get_or_insert(Instant::now()); self.save();
        // Everything is saved, and Windows gives back the devices and the graphics card faster than an orderly shutdown would.
        std::process::exit(0);
    }
}
fn save_png(p: &Path, im: &ColorImage) { let b: Vec<u8> = im.pixels().iter().flat_map(|c| c.to_array()).collect(); let _ = image::save_buffer(p, &b, im.resolution()[0] as u32, im.resolution()[1] as u32, image::ColorType::Rgba8); }
