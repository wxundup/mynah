//! Sample-rate conversion for the microphone, and WAV files.
use crate::convert::Sinc;
use anyhow::Result;
use std::path::Path;

const LEN: usize = 96;
/// 48 kHz to 16 kHz for the networks, plus the 48 kHz signal delayed to match.
pub struct Down3 { taps: [f32; LEN], hist: Vec<f32> }
impl Default for Down3 {
    fn default() -> Self {
        let mut taps = [0f32; LEN];
        for (i, t) in taps.iter_mut().enumerate() {
            let x = i as f32 - (LEN - 1) as f32 / 2.0; let a = std::f32::consts::PI * x * 15_200.0 / 48_000.0;
            let w = std::f32::consts::TAU * (i as f32 + 0.5) / LEN as f32;
            *t = a.sin() / a * (0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos());
        }
        let s: f32 = taps.iter().sum(); for t in &mut taps { *t /= s; }
        Self { taps, hist: vec![0.0; LEN] }
    }
}
impl Down3 {
    pub fn taps(&self) -> &[f32] { &self.taps }
    pub fn run(&mut self, x: &[f32], low: &mut Vec<f32>, dry: &mut Vec<f32>) {
        debug_assert!(x.len().is_multiple_of(3));
        self.hist.extend_from_slice(x);
        low.clear(); dry.clear();
        for i in (0..x.len()).step_by(3) { low.push(self.hist[i + 1..i + 1 + LEN].iter().zip(&self.taps).map(|(a, b)| a * b).sum()); }
        dry.extend_from_slice(&self.hist[LEN / 2..LEN / 2 + x.len()]);
        self.hist.drain(..x.len());
    }
}

/// Any WAV file as mono 48 kHz.
pub fn read(p: &Path) -> Result<Vec<f32>> {
    let mut r = hound::WavReader::open(p)?;
    let s = r.spec(); let ch = s.channels.max(1) as usize;
    let all: Vec<f32> = match s.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => { let k = 1.0 / (1i64 << (s.bits_per_sample - 1)) as f32; r.samples::<i32>().map(|v| v.map(|v| v as f32 * k)).collect::<Result<_, _>>()? }
    };
    let mono: Vec<f32> = all.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32).collect();
    Ok(to_48k(mono, s.sample_rate))
}
pub fn to_48k(mono: Vec<f32>, rate: u32) -> Vec<f32> {
    if rate == 48_000 { return mono; }
    let speed = rate as f64 / 48_000.0;
    let mut out = vec![0.0; (mono.len() as f64 / speed) as usize];
    Sinc::new((1.0 / speed).min(1.0)).read(&mono, 0.0, speed, &mut out);
    out
}
pub fn write(p: &Path, x: &[f32]) -> Result<()> {
    let mut w = hound::WavWriter::create(p, hound::WavSpec { channels: 1, sample_rate: 48_000, bits_per_sample: 24, sample_format: hound::SampleFormat::Int })?;
    for s in x { w.write_sample((s.clamp(-1.0, 1.0) * 8_388_607.0) as i32)?; }
    w.finalize()?; Ok(())
}
