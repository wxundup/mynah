//! Compares two voices and works out the settings that bring one closest to the other.
use crate::{convert::{Converter, Timing, Tune}, fx::{Biquad, MATCH_BANDS, MATCH_HZ, match_filter}, setup::{Embedder, Nets, Paths}, voice::Voice, wav::Down3};
use anyhow::{Result, bail};
use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};

const BANDS: usize = 28;
/// What a voice sounds like in numbers: how high it is, how much its melody moves, and its balance of tones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile { pub pitch: f32, pub spread: f32, pub seconds: f32, pub shape: Vec<f32> }

fn edge(i: usize) -> f32 { 80.0 * (15_000.0f32 / 80.0).powf(i as f32 / BANDS as f32) }
fn center(i: usize) -> f32 { (edge(i) * edge(i + 1)).sqrt() }

impl Profile {
    /// `x` is mono 48 kHz speech. Fails when there is too little of it to judge.
    pub fn of(x: &[f32]) -> Result<Self> {
        let (mut low, mut dry) = (vec![], vec![]);
        Down3::default().run(&x[..x.len() / 3 * 3], &mut low, &mut dry);
        let f0 = pitches(&low);
        let mut st: Vec<f32> = f0.iter().filter(|f| **f > 0.0).map(|f| 12.0 * (f / 440.0).log2()).collect();
        if st.len() < 200 { bail!("There is too little clear speech in it. A few sentences without music work best."); }
        st.sort_by(f32::total_cmp);
        let q = |p: f32| st[((st.len() - 1) as f32 * p) as usize];

        const N: usize = 2_048;
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(N);
        let (mut buf, mut spec) = (fft.make_input_vec(), fft.make_output_vec());
        let win: Vec<f32> = (0..N).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()).collect();
        let mut sum = [0f64; BANDS]; let mut frames = 0;
        for (i, f) in f0.iter().enumerate() {
            let at = i * 480; if *f <= 0.0 || at + N > x.len() { continue; }
            for k in 0..N { buf[k] = x[at + k] * win[k]; }
            let _ = fft.process(&mut buf, &mut spec);
            let mut e = [0f64; BANDS]; let mut all = 1e-12;
            for (k, v) in spec.iter().enumerate().skip(3) {
                let hz = k as f32 * 48_000.0 / N as f32; if hz >= edge(BANDS) { break; } if hz < edge(0) { continue; }
                let b = ((hz / 80.0).ln() / (15_000.0f32 / 80.0).ln() * BANDS as f32) as usize; let p = v.norm_sqr() as f64; e[b.min(BANDS - 1)] += p; all += p;
            }
            // Every frame counts the same, loud or quiet.
            for b in 0..BANDS { sum[b] += e[b] / all; } frames += 1;
        }
        let mut shape: Vec<f32> = sum.iter().map(|s| 10.0 * (s / frames.max(1) as f64 + 1e-9).log10() as f32).collect();
        // Very low bands narrower than the analysis can see borrow from their neighbour.
        for b in (0..BANDS - 1).rev() { if shape[b] < -80.0 && center(b) < 200.0 { shape[b] = shape[b + 1]; } }
        let mean = shape.iter().sum::<f32>() / BANDS as f32; for s in &mut shape { *s -= mean; }
        Ok(Self { pitch: 440.0 * 2f32.powf(q(0.5) / 12.0), spread: (q(0.85) - q(0.15)).max(0.5), seconds: st.len() as f32 / 100.0, shape })
    }
}

/// How far apart two tone balances are, in dB, ignoring overall loudness and bands that hold nothing.
fn apart(a: &[f32], b: &[f32]) -> f32 {
    let use_: Vec<usize> = (0..BANDS).filter(|i| a[*i] > -45.0 && b[*i] > -45.0 && center(*i) > 150.0).collect();
    let n = use_.len().max(1) as f32; let m = use_.iter().map(|i| a[*i] - b[*i]).sum::<f32>() / n;
    (use_.iter().map(|i| (a[*i] - b[*i] - m).powi(2)).sum::<f32>() / n).sqrt()
}

pub struct Matched { pub tune: Tune, pub tone: [f32; MATCH_BANDS], pub before: f32, pub after: f32 }

/// Tries settings on a recording of you and keeps the ones that land closest to `target`.
pub fn settle(paths: &Paths, voice: &Voice, pitch: crate::convert::PitchModel, embedder: Embedder, you: &[f32], target: &Profile, now: &Tune) -> Result<Matched> {
    let me = Profile::of(you)?;
    let mut tune = Tune { center: me.pitch, pitch: 12.0 * (target.pitch / me.pitch).log2(), range: (target.spread / me.spread).sqrt().clamp(0.87, 1.15), ..*now };
    tune.pitch = tune.pitch.clamp(-24.0, 24.0);
    let _q = crate::gpu::quiet();
    let mut c = Converter::new(Nets::load(paths, voice, pitch, embedder)?, voice, Timing { block_ms: 200, look_ms: 60.0, fade_ms: 10.0 })?;
    let mut say = |t: &Tune| -> Result<Profile> {
        let (mut d, mut low, mut dry, mut out) = (Down3::default(), vec![], vec![], vec![]);
        for b in you.chunks_exact(9_600) { d.run(b, &mut low, &mut dry); out.extend_from_slice(c.step(&low, &dry, t)?.wet); }
        c.pause();
        Profile::of(&out)
    };
    let plain = say(&Tune { formant: 0.0, ..tune })?;
    let start = apart(&plain.shape, &target.shape);
    let (mut best, mut best_p, mut score) = (0.0, plain, start);
    for f in [-1.5f32, -0.75, 0.75, 1.5] {
        let p = say(&Tune { formant: f, ..tune })?; let s = apart(&p.shape, &target.shape) + 0.12 * f.abs();
        if s < score { (best, best_p, score) = (f, p, s); }
    }
    tune.formant = best;
    // The model rarely lands exactly on the pitch it was asked for. Correct what is left.
    let off = 12.0 * (target.pitch / best_p.pitch).log2(); if off.abs() < 3.0 { tune.pitch = (tune.pitch + off).clamp(-24.0, 24.0); }

    let at = |s: &[f32], hz: f32| { let p = ((hz / 80.0).ln() / (15_000.0f32 / 80.0).ln() * BANDS as f32 - 0.5).clamp(0.0, BANDS as f32 - 1.001); let i = p as usize; let f = p - i as f32; s[i] * (1.0 - f) + s[i + 1] * f };
    let mut want = [0f32; MATCH_BANDS];
    for (w, hz) in want.iter_mut().zip(MATCH_HZ) {
            let (t, o) = (at(&target.shape, hz), at(&best_p.shape, hz)); 
            // Below the voice there is only rumble, and a recording can simply lack its top end. Neither says anything about tone.
            *w = if hz < target.pitch * 0.8 || t < -45.0 || o < -45.0 || (hz > 8_000.0 && t < o - 12.0) { 0.0 } else { t - o };
        }
    let mean = want[1..8].iter().sum::<f32>() / 7.0; for w in &mut want { if *w != 0.0 { *w = ((*w - mean) * 0.85).clamp(-6.0, 6.0); } }
    // Neighbouring bands overlap, so solve for the gains whose sum gives the wanted curve.
    let mut tone = [0f32; MATCH_BANDS];
    let curve = |g: &[f32; MATCH_BANDS], hz: f32| (0..MATCH_BANDS).map(|i| { let (s, h, q) = match_filter(i, g[i]); Biquad::new(s, h, q).response(hz) }).sum::<f32>();
    for _ in 0..40 { let have = MATCH_HZ.map(|hz| curve(&tone, hz)); for i in 0..MATCH_BANDS { tone[i] = (tone[i] + (want[i] - have[i]) * 0.4).clamp(-6.0, 6.0); } }
    let after: Vec<f32> = (0..BANDS).map(|i| best_p.shape[i] + curve(&tone, center(i))).collect();
    Ok(Matched { tune, tone, before: start, after: apart(&after, &target.shape) })
}

/// Pitch every 10 ms from 16 kHz audio, 0 where there is none. The YIN method: find the shift at which a sound best repeats.
pub fn pitches(x: &[f32]) -> Vec<f32> {
    const W: usize = 512; const MIN: usize = 18; const MAX: usize = 266; // 890 to 60 Hz
    let peak = x.iter().fold(0f32, |a, v| a.max(v.abs()));
    let mut d = [0f32; MAX + 1];
    (0..x.len().saturating_sub(W + MAX) / 160).map(|i| {
        let s = &x[i * 160..i * 160 + W + MAX];
        let e: f32 = s[..W].iter().map(|v| v * v).sum::<f32>() / W as f32;
        if e.sqrt() < (peak * 0.02).max(1e-4) { return 0.0; }
        for (t, v) in d.iter_mut().enumerate().skip(1) { *v = s[..W].iter().zip(&s[t..t + W]).map(|(a, b)| (a - b) * (a - b)).sum(); }
        let mut sum = 0.0; for t in 1..=MAX { sum += d[t]; d[t] = d[t] * t as f32 / sum.max(1e-12); }
        let Some(mut t) = (MIN..MAX).find(|t| d[*t] < 0.12) else { return 0.0 };
        while t + 1 < MAX && d[t + 1] < d[t] { t += 1; }
        let (a, b, c) = (d[t - 1], d[t], d[t + 1]); let k = a - 2.0 * b + c;
        16_000.0 / (t as f32 + if k.abs() > 1e-9 { 0.5 * (a - c) / k } else { 0.0 })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::Shape;
    #[test]
    fn response_matches_reality() {
        let mut b = Biquad::new(Shape::Peak(6.0), 1_000.0, 1.0); let want = b.response(1_400.0);
        let y: Vec<f32> = (0..48_000).map(|i| b.run((std::f32::consts::TAU * 1_400.0 * i as f32 / 48_000.0).sin())).collect();
        let p = (y[24_000..].iter().map(|v| v * v).sum::<f32>() / 24_000.0).sqrt() * 2f32.sqrt();
        assert!((crate::fx::db(p) - want).abs() < 0.05);
    }
    #[test]
    fn hears_pitch() {
        for hz in [90.0f32, 220.0, 440.0] {
            let x: Vec<f32> = (0..16_000).map(|i| (1..8).map(|h| (std::f32::consts::TAU * hz * h as f32 * i as f32 / 16_000.0).sin() / h as f32).sum::<f32>() * 0.2).collect();
            let p = pitches(&x); assert!(p.iter().all(|f| (f / hz - 1.0).abs() < 0.01), "{hz}: {:?}", &p[..5]);
        }
    }
}
