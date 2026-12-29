//! Tells you apart from everything else the microphone hears, so that only you change and the rest stays as it was.
//!
//! A small network (Hush, made to drop noise and other people) says what of the sound is you. That part goes on to the
//! voice. The rest is the original recording with you taken out of it, at full quality: where you are not, not a single
//! sample changes. Taking you out needs a little more time, which costs nothing, because the background has to wait for
//! the converted voice anyway.
use crate::{fx::{db, lin}, input::FRAME, wav::Down3};
use anyhow::{Result, anyhow};
use hush_vani::{Hush, HushStream};
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex};
use std::sync::Arc;

const HOPS: usize = 4;
const N: usize = HOPS * FRAME;     // window, 40 ms: long enough to tell a tone from your harmonics
const BINS: usize = N / 2 + 1;     // 25 Hz apart
const TOP: usize = 7_400 * N / 48_000; // the network hears up to 8 kHz, and this is a bit below
const NEAR: usize = 4_400 * N / 48_000; // from here to TOP decides about everything above
/// Samples from the microphone to the voice that comes out: both filters and the frame the network needs.
pub const VOICE_LAG: usize = 576;
/// The background is ready this much later.
pub const REST_LAG: usize = VOICE_LAG + N - FRAME;
const KEEP: usize = 48_000;
/// The network takes loud hums for noise and does not hear quiet speech at all. At this loudness (dB) it is right about both.
const LIKES: f32 = -34.0;
/// How fast it forgets that you were louder, in dB per 10 ms.
const FORGET: f32 = 0.04;
/// Your voice is taken out this much more thoroughly than it was measured. Less leaves an echo of the real you.
const OVER: f32 = 4.0;
/// Below this share of a sound, nothing of it is yours.
const NONE: f32 = 0.01;
/// You are talking when at least this share of everything is you.
const HERE: f32 = 0.15;

pub struct Split {
    net: HushStream, beat: Beat, fill: f32, loud: f32, level: f32, before: f32, down: Down3, low: Vec<f32>, spare: Vec<f32>, small: [f32; FRAME / 3], up_taps: Vec<f32>, up_hist: Vec<f32>,
    raw: Vec<f32>, voice: Vec<f32>, rest: Vec<f32>, sum: Vec<f32>, win: Vec<f32>,
    fft: Arc<dyn RealToComplex<f32>>, back: Arc<dyn ComplexToReal<f32>>, a: Vec<Complex<f32>>, b: Vec<Complex<f32>>, buf: Vec<f32>,
    gain: Vec<f32>, was: Vec<f32>, touched: [bool; HOPS], here: usize,
}
impl Split {
    pub fn new() -> Result<Self> {
        let net = HushStream::new(Arc::new(Hush::new().map_err(|e| anyhow!("the voice separation did not load: {e}"))?));
        let mut p = RealFftPlanner::new(); let (fft, back) = (p.plan_fft_forward(N), p.plan_fft_inverse(N));
        let (a, b, buf) = (fft.make_output_vec(), fft.make_output_vec(), vec![0.0; N]);
        Ok(Self {
            net, beat: Beat::new(), fill: 0.0, loud: -40.0, level: 1.0, before: 1.0, down: Down3::default(), low: vec![], spare: vec![], small: [0.0; FRAME / 3], up_taps: Down3::default().taps().iter().map(|t| t * 3.0).collect(), up_hist: vec![0.0; 32],
            raw: vec![0.0; KEEP], voice: vec![0.0; N], rest: vec![0.0; KEEP], sum: vec![0.0; N],
            // Root of Hann, used twice: overlapping windows then always add up to half their number.
            win: (0..N).map(|i| (std::f32::consts::PI * i as f32 / N as f32).sin()).collect(),
            fft, back, a, b, buf, gain: vec![1.0; BINS], was: vec![0.0; BINS], touched: [false; HOPS], here: 0,
        })
    }
    /// One frame of 10 ms. What goes in is the microphone, what is left in `x` is only you, `VOICE_LAG` samples later.
    pub fn run(&mut self, x: &mut [f32]) {
        slide(&mut self.raw, x);
        self.down.run(x, &mut self.low, &mut self.spare);
        self.beat.hear(&self.low);
        let now = db((self.low.iter().map(|v| v * v).sum::<f32>() / self.low.len() as f32).sqrt());
        self.loud = now.max(self.loud - FORGET).max(-55.0);
        // One step of 10 ms is spread over the next frame, so the change itself cannot be heard as a click.
        let (from, to) = (self.level, lin(LIKES - self.loud)); self.level = to; let n = self.low.len() as f32;
        for (i, v) in self.low.iter_mut().enumerate() { *v *= from + (to - from) * i as f32 / n; }
        self.net.process_frame(&self.low, &mut self.small);
        // What comes out is the frame before this one, and halfway into it the levels of both count.
        for (i, v) in self.small.iter_mut().enumerate() { *v /= self.before + (from - self.before) * i as f32 / n; } self.before = from;
        // The network gets used to steady sounds: after half a second it calls a hum or a long word background. But a
        // sound your vocal cords started is yours until they stop, so what it drops from there on is put back.
        let mut past = [0f32; STEP]; past.copy_from_slice(&self.beat.ring[LONG - 2 * STEP..LONG - STEP]);
        let (pv, px) = (self.small.iter().map(|v| v * v).sum::<f32>(), past.iter().map(|v| v * v).sum::<f32>() + 1e-9);
        self.beat.follow(pv / px, px / STEP as f32);
        let (from, to) = (self.fill, if self.beat.alone { 1.0 } else if self.beat.lag > 0 && pv < 0.8 * px { ((self.beat.sure - 0.8) / 0.12).clamp(0.0, 1.0) } else { 0.0 }); self.fill = to;
        for (i, (v, x)) in self.small.iter_mut().zip(&past).enumerate() { *v += (x - *v) * (from + (to - from) * i as f32 / n); }
        // Back to 48 kHz.
        self.up_hist.extend_from_slice(&self.small);
        for (i, o) in x.iter_mut().enumerate() { let (at, ph) = (i / 3, i % 3); *o = (0..32).map(|k| self.up_hist[at + 32 - k] * self.up_taps[k * 3 + ph]).sum(); }
        self.up_hist.drain(..FRAME / 3);
        slide(&mut self.voice, x);

        // The original at the same moments, and how much of every frequency is you.
        let end = KEEP - VOICE_LAG; let raw = &self.raw[end - N..end];
        for i in 0..N { self.buf[i] = self.voice[i] * self.win[i]; } let _ = self.fft.process(&mut self.buf, &mut self.b);
        for i in 0..N { self.buf[i] = raw[i] * self.win[i]; } let _ = self.fft.process(&mut self.buf, &mut self.a);
        let share = |i: usize| { let (x, v) = (self.a[i].norm_sqr() + 1e-9, self.b[i].norm_sqr()); let s = v / x; if s < NONE || v < 1e-7 { 0.0 } else { s.min(1.0) } };
        // Are you talking at all? What the network lets through of a loud room is not you.
        let of = |v: &[Complex<f32>]| v[3..TOP].iter().map(|c| c.norm_sqr()).sum::<f32>(); let (px, pv) = (of(&self.a), of(&self.b)); let k = (N * N) as f32;
        if self.beat.alone || (pv > px * HERE && pv / k > 1e-8) { self.here = 12; } else { self.here = self.here.saturating_sub(1); }
        let mut any = false; let (mut hi, mut hi_n) = (0.0, 1e-9);
        for i in 0..TOP { let s = if self.here > 0 { share(i) } else { 0.0 }; if i >= NEAR { hi += s * self.a[i].norm_sqr(); hi_n += self.a[i].norm_sqr(); } self.gain[i] = s; }
        let hi = if hi / hi_n < 0.05 { 0.0 } else { hi / hi_n }; self.gain[TOP..].fill(hi);
        if self.beat.alone { self.gain.fill(1.0); }
        for i in 0..BINS {
            // Your harmonics are a little wider than one step, and they do not end at once.
            let s = self.gain[i].max(0.5 * self.gain[i.saturating_sub(1)]).max(0.5 * self.gain[(i + 1).min(BINS - 1)]).max(self.was[i] * 0.5);
            let g = (1.0 - OVER * s).max(0.0).sqrt(); any |= g < 0.999;
            self.buf[i] = g;
        }
        for i in 0..BINS { let g = self.buf[i]; self.was[i] = if self.gain[i] > 0.0 { self.gain[i] } else { self.was[i] * 0.3 }; if self.was[i] < NONE { self.was[i] = 0.0; } self.a[i] *= g; }
        self.touched.rotate_left(1); self.touched[HOPS - 1] = any;
        self.a[0].im = 0.0; self.a[BINS - 1].im = 0.0;
        let _ = self.back.process(&mut self.a, &mut self.buf);
        let k = 2.0 / (HOPS * N) as f32;
        for i in 0..N { self.sum[i] += self.buf[i] * self.win[i] * k; }
        let f: [f32; FRAME] = std::array::from_fn(|i| self.sum[i]);
        self.sum.copy_within(FRAME.., 0); self.sum[N - FRAME..].fill(0.0);
        // None of the windows over this moment changed anything: use the recording itself, bit for bit.
        if self.touched.iter().any(|t| *t) { slide(&mut self.rest, &f); } else { let o: [f32; FRAME] = std::array::from_fn(|i| self.raw[end - N + i]); slide(&mut self.rest, &o); }
    }
    /// Everything but you, as it was `lag` samples ago. No sooner than `REST_LAG`.
    pub fn rest(&self, lag: usize, out: &mut [f32]) { let e = KEEP - lag.saturating_sub(REST_LAG).min(KEEP - out.len()); out.copy_from_slice(&self.rest[e - out.len()..e]); }
    /// The microphone as it was, `lag` samples ago.
    pub fn raw(&self, lag: usize, out: &mut [f32]) { let e = KEEP - lag.min(KEEP - out.len()); out.copy_from_slice(&self.raw[e - out.len()..e]); }
}
const STEP: usize = FRAME / 3;
const LONG: usize = 6 * STEP;
/// Follows the beat of your vocal cords through one unbroken sound, at 16 kHz.
struct Beat { ring: Vec<f32>, lag: usize, sure: f32, peak: f32, /// Loudness of everything around you, and frames since something was certainly you.
    room: f32, since: usize, top: f32, /// It was quiet when you began, so this sound is you down to its very end.
    alone: bool }
impl Beat {
    fn new() -> Self { Self { ring: vec![0.0; LONG], lag: 0, sure: 0.0, peak: 0.0, room: 1e-6, since: 99, top: 0.0, alone: false } }
    fn hear(&mut self, x: &[f32]) { slide(&mut self.ring, x); }
    /// How well the newest 30 ms repeat after `lag` samples, up to 1.
    fn alike(&self, lag: usize) -> f32 {
        let (a, b) = (&self.ring[LONG - 3 * STEP..], &self.ring[LONG - 3 * STEP - lag..LONG - lag]);
        let (mut ab, mut aa, mut bb) = (0f32, 1e-9f32, 1e-9f32); for (x, y) in a.iter().zip(b) { ab += x * y; aa += x * x; bb += y * y; }
        ab / (aa * bb).sqrt()
    }
    /// A whistle or a test tone repeats perfectly too, but unlike a voice it is a single wave: two samples foretell the next.
    fn tone(&self) -> bool {
        let x = &self.ring[LONG - 3 * STEP..]; let (mut a, mut b, mut c, mut p, mut q) = (1e-9f64, 0f64, 1e-9f64, 0f64, 0f64); let mut e = 1e-12f64;
        for w in x.windows(3) { let (u, v, y) = (w[1] as f64, w[0] as f64, w[2] as f64); a += u * u; b += u * v; c += v * v; p += u * y; q += v * y; e += y * y; }
        let d = a * c - b * b; let (k, l) = if d.abs() < 1e-18 { (0.0, 0.0) } else { ((p * c - q * b) / d, (q * a - p * b) / d) };
        (e - k * p - l * q) / e < 2e-4
    }
    /// `yours` is the share of the sound the network takes for you.
    fn follow(&mut self, yours: f32, power: f32) {
        self.track(yours, power);
        self.since = if self.lag > 0 || (yours > 0.35 && power > 4.0 * self.room) { 0 } else { (self.since + 1).min(99) };
        if self.since == 0 { self.top = self.top.max(power); } else if self.since > 25 { self.top = 0.0; self.room += (power - self.room) * if power < self.room { 0.3 } else { 0.05 }; }
        self.alone = self.since < 25 && self.top > 300.0 * self.room && power > 2.0 * self.room;
        if !self.alone && self.since > 0 && power <= 2.0 * self.room { self.since = 99; self.top = 0.0; }
    }
    fn track(&mut self, yours: f32, power: f32) {
        // 70 to 400 Hz to begin with, and then only as far as a voice can slide within 10 ms.
        let (a, b) = if self.lag > 0 { (self.lag * 88 / 100, (self.lag * 112 / 100 + 1).min(230)) } else if yours > 0.35 { (40, 230) } else { return };
        let (lag, sure) = (a.max(30)..=b).map(|l| (l, self.alike(l))).max_by(|x, y| x.1.total_cmp(&y.1)).unwrap();
        let lost = sure < 0.7 || self.tone() || power < self.peak * 0.002 || power < 1e-7;
        if lost { (self.lag, self.sure, self.peak) = (0, 0.0, 0.0); } else { (self.lag, self.sure, self.peak) = (lag, sure, self.peak.max(power)); }
    }
}
fn slide(ring: &mut [f32], new: &[f32]) { let n = ring.len(); ring.copy_within(new.len().., 0); ring[n - new.len()..].copy_from_slice(new); }

#[cfg(test)]
mod tests {
    use super::*;
    fn power(x: &[f32]) -> f32 { db((x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()) }
    /// A tone, or any other sound that is not a voice, has to come out exactly as it went in.
    #[test]
    fn a_tone_passes_untouched() {
        let x: Vec<f32> = (0..96_000).map(|i| 0.1 * (i as f32 * 0.13).sin()).collect();
        let (mut s, mut rest) = (Split::new().unwrap(), vec![]);
        for f in x.chunks_exact(FRAME) { let mut v = f.to_vec(); s.run(&mut v); let mut r = vec![0.0; FRAME]; s.rest(0, &mut r); rest.extend(r); }
        let diff: Vec<f32> = x[24_000..90_000].iter().zip(&rest[24_000 + REST_LAG..]).map(|(a, b)| a - b).collect();
        assert!(power(&diff) < power(&x) - 40.0, "off by {:.1} dB", power(&diff) - power(&x));
    }
}
