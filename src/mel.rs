//! Turns audio into the spectrogram the pitch networks read, and their answer into Hz.
use crate::convert::PitchModel;
use anyhow::{Context, Result};
use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex32};
use std::{path::Path, sync::Arc};

const N: usize = 1024;
pub struct Mel { fft: Arc<dyn RealToComplex<f32>>, window: Vec<f32>, bands: Vec<(usize, Vec<f32>)>, floor: f32, x: Vec<f32>, y: Vec<Complex32>, tmp: Vec<Complex32>, mag: Vec<f32> }
impl Mel {
    pub fn new(file: &Path, model: PitchModel) -> Result<Self> {
        let raw = std::fs::read(file).context("mel.bin is missing from the models folder")?;
        let all: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        anyhow::ensure!(all.len() == 2 * 128 * 513, "mel.bin is damaged");
        let half = 128 * 513; let part = if model == PitchModel::Rmvpe { &all[..half] } else { &all[half..] };
        // Each band only covers a few bins.
        let bands = part.chunks_exact(513).map(|r| { let a = r.iter().position(|v| *v != 0.0).unwrap_or(0); let b = r.iter().rposition(|v| *v != 0.0).unwrap_or(0); (a, r[a..=b].to_vec()) }).collect();
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(N);
        let window = (0..N).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()).collect();
        Ok(Self { x: fft.make_input_vec(), y: fft.make_output_vec(), tmp: fft.make_scratch_vec(), mag: vec![0.0; 513], fft, window, bands, floor: if model == PitchModel::Fcpe { 1e-9 } else { 0.0 } })
    }
    /// One frame centred on `at`. Past the newest sample the signal is mirrored, as in training.
    pub fn frame(&mut self, audio: &[f32], at: usize, out: &mut [f32]) {
        let last = audio.len() as isize - 1;
        for (i, v) in self.x.iter_mut().enumerate() {
            let p = at as isize + i as isize - N as isize / 2;
            let p = if p > last { 2 * last - p } else if p < 0 { -p } else { p };
            *v = audio[p as usize] * self.window[i];
        }
        let _ = self.fft.process_with_scratch(&mut self.x, &mut self.y, &mut self.tmp);
        for (m, c) in self.mag.iter_mut().zip(&self.y) { *m = (c.norm_sqr() + self.floor).sqrt(); }
        for (o, (a, w)) in out.iter_mut().zip(&self.bands) { *o = w.iter().zip(&self.mag[*a..]).map(|(x, y)| x * y).sum::<f32>().max(1e-5).ln(); }
    }
}

/// Weighted average around the strongest of 360 pitch bins. 0 means no pitch, such as breath or an S.
pub fn decode_pitch(s: &[f32], model: PitchModel) -> f32 {
    let (mut top, mut at) = (0.0, 0);
    for (i, v) in s.iter().enumerate() { if *v > top { top = *v; at = i; } }
    let (limit, first, step) = match model { PitchModel::Rmvpe => (0.03, 1_997.379_4, 20.0), PitchModel::Fcpe => (0.006, 2_051.148_7, 19.777_6) };
    if top <= limit { return 0.0; }
    let (mut a, mut b) = (0.0, 0.0);
    for i in at.saturating_sub(4)..(at + 5).min(s.len()) { a += s[i] * (first + step * i as f32); b += s[i]; }
    let hz = 10.0 * 2f32.powf(a / b / 1200.0);
    if (45.0..=1100.0).contains(&hz) { hz } else { 0.0 }
}
