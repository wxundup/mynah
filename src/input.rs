//! What happens to the microphone before the voice: gain, noise removal, and deciding whether you are talking.
use crate::fx::{Biquad, Shape, db, lin};
use nnnoiseless::DenoiseState;

pub const FRAME: usize = 480;
/// Speech keeps the voice running this long after it seems to stop, so word endings are never cut.
const HOLD: usize = 45;

pub struct Input {
    net: Box<DenoiseState<'static>>, raw: Vec<f32>, clean: Vec<f32>, mix: f32, gain: f32,
    band: [Biquad; 2], floor: f32, hold: usize, run: usize, pub open: bool, pub level: f32, pub speech: f32,
}
impl Default for Input { fn default() -> Self { Self::new() } }
impl Input {
    pub fn new() -> Self {
        Self { net: DenoiseState::new(), raw: vec![0.0; FRAME], clean: vec![0.0; FRAME], mix: 0.0, gain: 1.0, band: [Biquad::new(Shape::High, 120.0, 0.7), Biquad::new(Shape::Low, 7_000.0, 0.7)], floor: -60.0, hold: 0, run: 0, open: false, level: -100.0, speech: 0.0 }
    }
    /// One frame of 10 ms, changed in place. `sensitivity` 0 needs a clear voice, 1 reacts to almost anything.
    pub fn run(&mut self, x: &mut [f32], gain_db: f32, denoise: bool, sensitivity: f32) {
        let to = lin(gain_db);
        for v in x.iter_mut() { self.gain += (to - self.gain) * 0.002; *v = (*v * self.gain).clamp(-1.0, 1.0); }
        for (r, v) in self.raw.iter_mut().zip(x.iter()) { *r = *v * 32_767.0; }
        // Runs even when noise removal is off, because it also says how likely this frame is speech.
        self.speech = self.net.process_frame(&mut self.clean, &self.raw);
        let want = denoise as u8 as f32;
        if want > 0.0 || self.mix > 0.0 {
            for (i, v) in x.iter_mut().enumerate() {
                self.mix = (self.mix + (want - self.mix).signum() / FRAME as f32).clamp(0.0, 1.0);
                *v = *v * (1.0 - self.mix) + self.clean[i] / 32_767.0 * self.mix;
            }
        }

        let mut p = 1e-10; for v in x.iter() { let b = self.band[0].run(*v); let b = self.band[1].run(b); p += b * b; }
        self.level = db((p / x.len() as f32).sqrt());
        // The room's own level: falls quickly to new quiet, rises slowly.
        self.floor += (self.level - self.floor) * if self.level < self.floor { 0.2 } else if self.speech < 0.3 { 0.01 } else { 0.0005 };
        self.floor = self.floor.clamp(-90.0, -30.0);
        let s = sensitivity.clamp(0.0, 1.0);
        let above = self.level - self.floor; let need = 12.0 - 9.0 * s;
        let talking = self.level > -45.0 - 30.0 * s && ((self.speech > 0.85 - 0.7 * s && above > need * 0.5) || above > need + 12.0);
        if talking { self.run += 1; } else { self.run = 0; }
        if talking && (self.run >= 2 || self.speech > 0.9 || s > 0.8 || self.open) { self.hold = HOLD; }
        self.open = self.hold > 0; self.hold = self.hold.saturating_sub(1);
    }
}
