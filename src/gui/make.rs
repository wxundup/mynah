//! Making a voice from recordings of one person. Opened from Voices.
use super::{app::*, pages::*, widgets::*};
use eframe::egui::*;
use mynah::{fit, training};

/// How long it may learn, in minutes.
const LENGTHS: [(&str, f32); 3] = [("20 minutes", 20.0), ("45 minutes", 45.0), ("90 minutes", 90.0)];
/// Seconds of speech: too little to start, and plenty.
const LEAST: f32 = 20.0; const PLENTY: f32 = 600.0;

impl App {
    pub(super) fn make_page(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect().shrink2(vec2(32.0, 26.0)); let ctx = ui.ctx().clone(); let cut = rect.left() + rect.width() * 0.42; let (left, right) = (rect.with_max_x(cut), rect.with_min_x(cut + 44.0));
        let job = self.job.as_ref().filter(|_| self.making).map(|j| j.progress.lock().clone());
        // The bird this voice will get. It comes out of the dark while the voice learns.
        let bird = (0..super::art::BIRDS).min_by_key(|b| self.birds.values().filter(|x| *x == b).count()).unwrap_or(0); let pic = Rect::from_min_max(left.min + vec2(0.0, 190.0), left.max);
        let part = job.as_ref().map_or(0.0, |j| if j.stage == "Training" { j.part } else { 0.0 }); let b = self.art.fit(&ctx, bird, pic.shrink(12.0), vec2(0.5, 0.5)); self.art.draw(ui.painter(), bird, b, mix(Color32::from_gray(62), Color32::WHITE, ctx.animate_value_with_time(Id::unique("made"), part, 1.0)));
        at(ui, left.with_max_y(pic.top() - 6.0), |ui| {
            title(ui, &if self.making { format!("Making {}", self.plan.name.trim()) } else { "Make a voice".into() }); ui.add_space(4.0);
            text(ui, "Give Mynah recordings of one person, and it learns to say anything you say in their voice.");
            if !self.making && !self.touring() && button(ui, "", "Back to Voices", false, VOICE).clicked() { self.page = Page::Voices; }
            if self.touring() && !self.making && button(ui, "", "Back to the first steps", false, VOICE).clicked() { self.page = Page::Start; }
        });
        at(ui, right, |ui| { ScrollArea::vertical().id_salt("make").auto_shrink([false, false]).show(ui, |ui| {
            if let Some(j) = job { self.training(ui, &j); ui.add_space(8.0); note(ui, "You can keep talking meanwhile, but a game will run slower. Keep Mynah open.", DIM); return; }
            let Some(tools) = self.tools.clone().filter(training::can_make) else { self.training_setup(ui, true); return };
            if self.job.is_some() { heading(ui, "Busy"); text(ui, "Mynah is fitting a voice to you. You can make one when that is done."); return; }

            heading(ui, "Recordings"); text(ui, "One person, close to the microphone, with no music and nobody else. Three minutes are enough to start and ten are better. Let them talk, laugh and hum, not only read.");
            let good = match &self.plan.heard { Some(Ok((s, _))) => *s, _ => 0.0 };
            ui.horizontal(|ui| {
                if button(ui, icon::OPEN, if self.plan.clips.is_empty() { "Choose files" } else { "Add files" }, self.plan.clips.is_empty(), VOICE).clicked() { self.pick_clips(&ctx, false); } if button(ui, "", "Choose a folder", false, VOICE).clicked() { self.pick_clips(&ctx, true); }
                if !self.plan.clips.is_empty() && button(ui, icon::TRASH, "", false, VOICE).on_hover_text("Start over with other recordings. The files stay where they are.").clicked() { self.plan.clips.clear(); self.plan.heard = None; }
                if self.plan.clips.is_empty() { ui.label(RichText::new("or drop them here").color(DIM)); }
            });
            if !self.plan.clips.is_empty() { match &self.plan.heard {
                None => { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new("Listening to them").color(DIM)); }); }
                Some(Err(e)) => note(ui, e, ALERT),
                Some(Ok((s, clips))) => {
                    ui.horizontal(|ui| { ui.allocate_ui(vec2((ui.available_width() - 190.0).max(60.0), 14.0), |ui| ui.vertical(|ui| { ui.add_space(6.0); bar(ui, s / PLENTY, VOICE); })); ui.label(format!("{} of speech", clock(*s))); });
                    if *s < LEAST { note(ui, "That is too little to learn from. Add some more.", ALERT); } else if *s < 120.0 { note(ui, "This will work, but more speech makes the voice closer and steadier.", DIM); }
                    let mut odd: Vec<_> = clips.iter().filter(|c| !c.note.is_empty()).collect(); odd.sort_by_key(|c| c.used); let out = odd.iter().filter(|c| !c.used).count();
                    if out > 0 { note(ui, &format!("{out} of {} recordings cannot be used:", clips.len()), DIM); } for c in odd.iter().take(4) { ui.add(Label::new(RichText::new(format!("{} {}", c.file, c.note)).size(13.5).color(if c.used { DIM } else { ALERT })).truncate()).on_hover_text(&c.file); } if odd.len() > 4 { note(ui, &format!("and {} more", odd.len() - 4), DIM); }
                }
            } }
            ui.add_space(16.0);
            heading(ui, "Name"); ui.add(TextEdit::singleline(&mut self.plan.name).hint_text("What you want to call the voice").background_color(RAISED).desired_width(ui.available_width().min(340.0)).margin(vec2(10.0, 8.0)).char_limit(40));
            ui.add_space(16.0);
            heading(ui, "How long it learns"); let now = self.plan.length; ui.horizontal(|ui| for (i, (n, _)) in LENGTHS.iter().enumerate() { if button(ui, "", n, now == i, VOICE).clicked() { self.plan.length = i; } });
            note(ui, "Longer brings out more of the fine grain of the voice. You can finish early and keep it.", DIM);
            ui.add_space(16.0);
            heading(ui, "Your own voice"); let have = self.mine;
            text(ui, if have >= 30.0 { "It also learns what you sound like, from the sentences you read aloud." } else { "If you read a few sentences aloud first, it learns to understand you in particular. You can leave this out." });
            if button(ui, icon::MIC, if have >= 30.0 { "Read some more" } else { "Start reading" }, false, YOU).clicked() { self.start_reading(); }
            ui.add_space(16.0);
            ui.horizontal(|ui| { switch(ui, &mut self.plan.agreed, "Permission"); if ui.add(Label::new("This is my own voice, or the person agreed to this.").sense(Sense::click())).clicked() { self.plan.agreed = !self.plan.agreed; } });
            ui.add_space(12.0);
            let ready = good >= LEAST && self.plan.agreed && !self.plan.name.trim().is_empty(); let w = ui.available_width() - 8.0;
            ui.add_enabled_ui(ready, |ui| if button_wide(ui, icon::WAVE, "Make the voice", ready, VOICE, w).clicked() {
                let (tx, c) = (self.tx.clone(), ctx.clone());
                match fit::make(&self.paths, &tools, self.plan.name.trim().into(), &self.plan.clips, LENGTHS[self.plan.length].1, move |r| { let _ = tx.send(Done::Made(r)); c.request_repaint(); }) { Ok(j) => { self.job = Some(j); self.making = true; } Err(e) => self.say(format!("{e:#}")) }
            });
            if !ready { note(ui, if good < LEAST { "Add recordings first." } else if self.plan.name.trim().is_empty() { "Give it a name first." } else { "Confirm above that the person agreed." }, DIM); }
        }); });
    }
}
