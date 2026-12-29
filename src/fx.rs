//! Post-processing. Runs on the CPU because it costs microseconds per block; a trip to the GPU would take longer.
//! Nothing here looks ahead, so effects add no delay. Every control glides, so moving a slider never clicks.
use crate::convert::Rng;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

const SR: f32 = 48_000.0;
/// Settings are applied this often, in samples.
const STEP: usize = 48;
pub fn lin(db: f32) -> f32 { 10f32.powf(db / 20.0) }
pub fn db(x: f32) -> f32 { 20.0 * x.max(1e-7).log10() }
fn coef(ms: f32) -> f32 { 1.0 - (-1.0 / (ms * 0.001 * SR)).exp() }

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Band { pub hz: f32, pub gain: f32, pub q: f32 }
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum MicKind { Studio, Dynamic, Headset, Laptop, Phone }

/// Amounts run 0..1. An effect whose switch is off is skipped.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Fx {
    pub dynamics_on: bool, pub dynamics: f32,
    pub breath_on: bool, pub breath: f32,
    pub smooth_on: bool, pub smooth: f32,
    pub air_on: bool, pub air: f32,
    pub low_cut_on: bool, pub low_cut: f32,
    pub high_cut_on: bool, pub high_cut: f32,
    pub eq_on: bool, pub eq: [Band; 4],
    pub matched_on: bool, pub matched: [f32; MATCH_BANDS],
    pub comp_on: bool, pub threshold: f32, pub ratio: f32, pub attack: f32, pub release: f32, pub makeup: f32,
    pub warmth_on: bool, pub warmth: f32,
    pub chorus_on: bool, pub chorus: f32, pub chorus_rate: f32,
    pub room_on: bool, pub room: f32, pub room_size: f32,
    pub mic_on: bool, pub mic: MicKind, pub mic_amount: f32,
    pub noise_on: bool, pub noise: f32,
    pub volume: f32,
}
impl Default for Fx {
    fn default() -> Self {
        let b = |hz, q| Band { hz, gain: 0.0, q };
        Self {
            dynamics_on: true, dynamics: 0.5, breath_on: false, breath: 0.35, smooth_on: true, smooth: 0.4, air_on: false, air: 0.4,
            low_cut_on: true, low_cut: 70.0, high_cut_on: false, high_cut: 14_000.0, eq_on: false, eq: [b(150.0, 0.8), b(500.0, 0.8), b(2_500.0, 0.8), b(7_000.0, 0.8)],
            matched_on: true, matched: [0.0; MATCH_BANDS], comp_on: true, threshold: -20.0, ratio: 2.5, attack: 8.0, release: 120.0, makeup: 0.0,
            warmth_on: false, warmth: 0.3, chorus_on: false, chorus: 0.3, chorus_rate: 0.8, room_on: true, room: 0.08, room_size: 0.1,
            mic_on: false, mic: MicKind::Dynamic, mic_amount: 0.6, noise_on: false, noise: 0.3, volume: 0.0,
        }
    }
}

/// Centres of the bands that matching a voice sets, in Hz.
pub const MATCH_BANDS: usize = 10;
pub const MATCH_HZ: [f32; MATCH_BANDS] = [100.0, 180.0, 320.0, 560.0, 1_000.0, 1_800.0, 3_200.0, 5_600.0, 9_000.0, 13_000.0];

pub fn match_filter(i: usize, gain: f32) -> (Shape, f32, f32) {
    (if i == 0 { Shape::LowShelf(gain) } else if i == MATCH_BANDS - 1 { Shape::HighShelf(gain) } else { Shape::Peak(gain) }, MATCH_HZ[i], 1.0)
}

#[derive(Clone, Copy, Default)]
struct Coef { b0: f32, b1: f32, b2: f32, a1: f32, a2: f32 }
#[derive(Clone, Copy, Default)]
pub struct Biquad { c: Coef, z1: f32, z2: f32 }
#[derive(Clone, Copy)]
pub enum Shape { Low, High, Peak(f32), LowShelf(f32), HighShelf(f32), Band }
impl Biquad {
    pub fn new(s: Shape, hz: f32, q: f32) -> Self { let mut b = Self::default(); b.set(s, hz, q); b }
    pub fn set(&mut self, s: Shape, hz: f32, q: f32) {
        let w = TAU * (hz / SR).clamp(1e-4, 0.49); let (sn, cs) = w.sin_cos(); let al = sn / (2.0 * q.max(0.05));
        let (b0, b1, b2, a0, a1, a2) = match s {
            Shape::Low => ((1.0 - cs) / 2.0, 1.0 - cs, (1.0 - cs) / 2.0, 1.0 + al, -2.0 * cs, 1.0 - al),
            Shape::High => ((1.0 + cs) / 2.0, -1.0 - cs, (1.0 + cs) / 2.0, 1.0 + al, -2.0 * cs, 1.0 - al),
            Shape::Band => (al, 0.0, -al, 1.0 + al, -2.0 * cs, 1.0 - al),
            Shape::Peak(g) => { let a = 10f32.powf(g / 40.0); (1.0 + al * a, -2.0 * cs, 1.0 - al * a, 1.0 + al / a, -2.0 * cs, 1.0 - al / a) }
            Shape::LowShelf(g) => { let a = 10f32.powf(g / 40.0); let r = 2.0 * a.sqrt() * al; (a * (a + 1.0 - (a - 1.0) * cs + r), 2.0 * a * (a - 1.0 - (a + 1.0) * cs), a * (a + 1.0 - (a - 1.0) * cs - r), a + 1.0 + (a - 1.0) * cs + r, -2.0 * (a - 1.0 + (a + 1.0) * cs), a + 1.0 + (a - 1.0) * cs - r) }
            Shape::HighShelf(g) => { let a = 10f32.powf(g / 40.0); let r = 2.0 * a.sqrt() * al; (a * (a + 1.0 + (a - 1.0) * cs + r), -2.0 * a * (a - 1.0 + (a + 1.0) * cs), a * (a + 1.0 + (a - 1.0) * cs - r), a + 1.0 - (a - 1.0) * cs + r, 2.0 * (a - 1.0 - (a + 1.0) * cs), a + 1.0 - (a - 1.0) * cs - r) }
        };
        self.c = Coef { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 };
    }
    #[inline(always)]
    pub fn run(&mut self, x: f32) -> f32 {
        let y = self.c.b0 * x + self.z1;
        self.z1 = self.c.b1 * x - self.c.a1 * y + self.z2;
        self.z2 = self.c.b2 * x - self.c.a2 * y;
        y
    }
    /// Gain at one frequency, in dB.
    pub fn response(&self, hz: f32) -> f32 {
        let w = TAU * hz / SR; let (s1, c1) = w.sin_cos(); let (s2, c2) = (2.0 * w).sin_cos(); let c = &self.c;
        let n = (c.b0 + c.b1 * c1 + c.b2 * c2).powi(2) + (c.b1 * s1 + c.b2 * s2).powi(2);
        let d = (1.0 + c.a1 * c1 + c.a2 * c2).powi(2) + (c.a1 * s1 + c.a2 * s2).powi(2);
        10.0 * (n / d.max(1e-20)).max(1e-20).log10()
    }
    fn settle(&mut self) { if self.z1.abs() < 1e-20 { self.z1 = 0.0; } if self.z2.abs() < 1e-20 { self.z2 = 0.0; } }
}

#[inline(always)] fn pair(b: &mut [Biquad; 2], x: f32) -> f32 { let y = b[0].run(x); b[1].run(y) }

struct Delay { b: Vec<f32>, at: usize }
impl Delay {
    fn new(n: usize) -> Self { Self { b: vec![0.0; n.next_power_of_two()], at: 0 } }
    #[inline(always)] fn push(&mut self, x: f32) { self.at = (self.at + 1) & (self.b.len() - 1); self.b[self.at] = x; }
    #[inline(always)] fn get(&self, d: usize) -> f32 { self.b[(self.at + self.b.len() - d) & (self.b.len() - 1)] }
    #[inline(always)] fn read(&self, d: f32) -> f32 { let i = d as usize; let f = d - i as f32; self.get(i) * (1.0 - f) + self.get(i + 1) * f }
}

const SMOOTH_HZ: [f32; 6] = [2_200.0, 3_100.0, 4_300.0, 5_900.0, 7_900.0, 10_500.0];
const ROOM_LINES: [usize; 4] = [1_117, 1_433, 1_709, 2_003];
const ECHOES: [(usize, f32); 6] = [(211, 0.62), (353, -0.5), (521, 0.42), (739, -0.33), (997, 0.27), (1_301, -0.2)];

pub struct Rack {
    now: Fx, on: [f32; 14], rng: Rng,
    env_wet: f32, env_dry: f32, follow: f32, unvoiced: f32, breath_hp: [Biquad; 2],
    low: [Biquad; 2], high: [Biquad; 2], eq: [Biquad; 4], matched: [Biquad; MATCH_BANDS],
    smooth_det: [Biquad; 6], smooth_cut: [Biquad; 6], smooth_env: [f32; 6], smooth_avg: [f32; 6], smooth_gain: [f32; 6],
    air_in: [Biquad; 2], air_out: [Biquad; 2], air_phase: f32,
    comp_env: f32, comp_gain: f32, dc: f32, dc_x: f32,
    chorus: Delay, lfo: f32, room_in: Delay, room: [Delay; 4], room_lp: [f32; 4], room_hp: Biquad,
    mic: [Biquad; 5], desk: Delay, wear: (usize, f32, f32, f32), worn: f32, noise: [Biquad; 2], grit: [Biquad; 2], limit: f32, tick: usize, pub reduction: f32,
}

impl Default for Rack { fn default() -> Self { Self::new() } }
impl Rack {
    pub fn new() -> Self {
        let z = Biquad::default();
        let mut r = Self {
            now: Fx::default(), on: [0.0; 14], rng: Rng(0x1234_5678_9abc_def1), env_wet: 0.0, env_dry: 0.0, follow: 1.0, unvoiced: 0.0, breath_hp: [Biquad::new(Shape::High, 4_200.0, 0.54), Biquad::new(Shape::High, 4_200.0, 1.31)],
            low: [z; 2], high: [z; 2], eq: [z; 4], matched: [z; MATCH_BANDS], smooth_det: [z; 6], smooth_cut: [z; 6], smooth_env: [0.0; 6], smooth_avg: [0.0; 6], smooth_gain: [0.0; 6],
            air_in: [Biquad::new(Shape::High, 6_500.0, 0.7), Biquad::new(Shape::Low, 11_500.0, 0.7)], air_out: [Biquad::new(Shape::High, 11_500.0, 0.7), Biquad::new(Shape::Low, 18_500.0, 0.7)], air_phase: 0.0,
            comp_env: 0.0, comp_gain: 1.0, dc: 0.0, dc_x: 0.0, chorus: Delay::new(4_096), lfo: 0.0, room_in: Delay::new(4_096), room: ROOM_LINES.map(|n| Delay::new(n * 2)), room_lp: [0.0; 4], room_hp: Biquad::new(Shape::High, 180.0, 0.7),
            mic: [z; 5], desk: Delay::new(256), wear: (1, 0.0, 0.0, 0.0), worn: 0.0, noise: [Biquad::new(Shape::Low, 5_000.0, 0.5), Biquad::new(Shape::High, 90.0, 0.7)], grit: [Biquad::new(Shape::Low, 6_500.0, 0.6), Biquad::new(Shape::High, 500.0, 0.7)], limit: 1.0, tick: 0, reduction: 0.0,
        };
        for (i, hz) in SMOOTH_HZ.iter().enumerate() { r.smooth_det[i].set(Shape::Band, *hz, 2.6); }
        r.update(&Fx::default(), 1.0);
        r
    }

    /// Glide a little towards the wanted settings.
    fn update(&mut self, to: &Fx, k: f32) {
        let n = &mut self.now;
        let go = |a: &mut f32, b: f32| { *a += (b - *a) * k; if (b - *a).abs() < 1e-4 { *a = b; } };
        let hz = |a: &mut f32, b: f32| *a = (a.ln() + (b.max(10.0).ln() - a.ln()) * k).exp();
        for (o, t) in self.on.iter_mut().zip([to.dynamics_on, to.breath_on, to.smooth_on, to.air_on, to.low_cut_on, to.high_cut_on, to.eq_on, to.matched_on, to.comp_on, to.warmth_on, to.chorus_on, to.room_on, to.mic_on, to.noise_on]) { go(o, t as u8 as f32); }
        for (a, b) in [(&mut n.dynamics, to.dynamics), (&mut n.breath, to.breath), (&mut n.smooth, to.smooth), (&mut n.air, to.air), (&mut n.threshold, to.threshold), (&mut n.ratio, to.ratio), (&mut n.makeup, to.makeup), (&mut n.warmth, to.warmth), (&mut n.chorus, to.chorus), (&mut n.chorus_rate, to.chorus_rate), (&mut n.room, to.room), (&mut n.room_size, to.room_size), (&mut n.mic_amount, to.mic_amount), (&mut n.noise, to.noise), (&mut n.volume, to.volume)] { go(a, b); }
        n.attack = to.attack; n.release = to.release;
        hz(&mut n.low_cut, to.low_cut.min(1_000.0)); hz(&mut n.high_cut, to.high_cut.clamp(1_000.0, 20_000.0));
        for (q, f) in self.low.iter_mut().zip([0.54, 1.31]) { q.set(Shape::High, n.low_cut, f); }
        for (q, f) in self.high.iter_mut().zip([0.54, 1.31]) { q.set(Shape::Low, n.high_cut, f); }
        for i in 0..4 { hz(&mut n.eq[i].hz, to.eq[i].hz); go(&mut n.eq[i].gain, to.eq[i].gain); go(&mut n.eq[i].q, to.eq[i].q); self.eq[i].set(Shape::Peak(n.eq[i].gain * self.on[6]), n.eq[i].hz, n.eq[i].q); }
        for i in 0..MATCH_BANDS { go(&mut n.matched[i], to.matched[i]); let (sh, hz, q) = match_filter(i, n.matched[i] * self.on[7]); self.matched[i].set(sh, hz, q); }
        let a = n.mic_amount * self.on[12];
        n.mic = to.mic;
        // Curves in the character of each kind of microphone: low end, body, presence, top, and where the top ends.
        let (lo, lo_hz, body, body_hz, pres, pres_hz, top, end) = match n.mic {
            MicKind::Studio => (1.5, 120.0, -1.0, 400.0, 2.0, 5_000.0, 2.5, 20_000.0),
            MicKind::Dynamic => (-3.0, 160.0, -1.5, 450.0, 5.0, 4_200.0, -4.0, 15_000.0),
            MicKind::Headset => (-9.0, 220.0, 2.0, 900.0, 5.5, 3_300.0, -5.0, 11_000.0),
            MicKind::Laptop => (-15.0, 320.0, 4.0, 1_200.0, 4.0, 2_600.0, -7.0, 9_000.0),
            MicKind::Phone => (-24.0, 420.0, 5.0, 1_400.0, 5.0, 2_400.0, -16.0, 4_200.0),
        };
        let end: f32 = end;
        // What a microphone does to the voice itself. A tone curve and a hiss next to it leave the voice as spotless as it was. Here:
        // the bounce off the desk or the shell (samples later, how strong), how soon the capsule overloads, and the noise that rises with the voice.
        self.wear = match n.mic { MicKind::Studio => (1, 0.0, 0.0, 0.0), MicKind::Dynamic => (31, 0.06, 0.4, 0.004), MicKind::Headset => (19, 0.18, 1.2, 0.014), MicKind::Laptop => (97, 0.36, 2.0, 0.022), MicKind::Phone => (41, 0.2, 2.4, 0.03) };
        self.mic[0].set(Shape::LowShelf(lo * a), lo_hz, 0.7); self.mic[1].set(Shape::Peak(body * a), body_hz, 0.9); self.mic[2].set(Shape::Peak(pres * a), pres_hz, 0.8); self.mic[3].set(Shape::HighShelf(top * a), end * 0.6, 0.7);
        self.mic[4].set(Shape::Low, (20_000f32.ln() + (end.ln() - 20_000f32.ln()) * n.mic_amount).exp(), 0.7);
        for i in 0..6 { self.smooth_cut[i].set(Shape::Peak(self.smooth_gain[i]), SMOOTH_HZ[i], 2.6); }
        for b in self.low.iter_mut().chain(&mut self.high).chain(&mut self.eq).chain(&mut self.matched).chain(&mut self.mic).chain(&mut self.smooth_cut) { b.settle(); }
    }

    /// `x` is the converted voice, `dry` your own voice at the same moments, `voiced` one value per 10 ms.
    pub fn run(&mut self, x: &mut [f32], dry: &[f32], voiced: &[f32], to: &Fx) {
        let (fast, slow) = (coef(12.0), coef(60.0)); let glide = 1.0 - (-(STEP as f32) / (0.02 * SR)).exp();
        let (se, sa) = (coef(6.0), coef(400.0));
        for (i, v) in x.iter_mut().enumerate() {
            if self.tick == 0 { self.update(to, glide); }
            self.tick = (self.tick + 1) % STEP;
            let n = &self.now; let on = &self.on;
            let mut s = if v.is_finite() { *v } else { 0.0 };
            let d = dry.get(i).copied().unwrap_or(0.0);

            // Your own loudness from moment to moment, so whispering stays quiet and shouting stays loud.
            self.env_wet += (s * s - self.env_wet) * fast; self.env_dry += (d * d - self.env_dry) * fast;
            let amount = n.dynamics * on[0];
            let want = if amount > 0.0 { ((self.env_dry + 1e-7) / (self.env_wet + 1e-7)).powf(0.5 * amount).clamp(0.1, 8.0) } else { 1.0 };
            self.follow += (want - self.follow) * slow;
            s *= self.follow;

            // Real breath and consonants: your own S, T and F sounds carry almost no identity but a lot of realism.
            let uv = 1.0 - voiced.get(i / 480).copied().unwrap_or(1.0);
            self.unvoiced += (uv - self.unvoiced) * fast;
            let hf = pair(&mut self.breath_hp, d);
            if on[1] > 0.0 { let g = self.unvoiced * n.breath * on[1]; s = s * (1.0 - 0.5 * g) + hf * g * 1.4; }

            let c = pair(&mut self.low, s); s += (c - s) * on[4];

            // Tames whistling and metallic ringing: a narrow band that jumps out above its own usual share gets turned down.
            if on[2] > 0.0 {
                for k in 0..6 {
                    let e = self.smooth_det[k].run(s); let e = e * e;
                    self.smooth_env[k] += (e - self.smooth_env[k]) * se;
                    if self.env_wet > 1e-6 { self.smooth_avg[k] += (self.smooth_env[k] - self.smooth_avg[k]) * sa; }
                }
                for k in 0..6 {
                    if self.tick == k { let over = 10.0 * ((self.smooth_env[k] + 1e-9) / (self.smooth_avg[k] * 2.5 + 1e-9)).log10(); let cut = (-over.max(0.0) * 1.1 * n.smooth * on[2]).max(-12.0); let g = &mut self.smooth_gain[k]; *g += (cut - *g) * if cut < *g { 0.5 } else { 0.08 }; }
                    s = self.smooth_cut[k].run(s);
                }
            }
            for b in &mut self.matched { s = b.run(s); }
            for b in &mut self.eq { s = b.run(s); }

            // Rebuilds the top octave that 32 kHz voices do not have, from the octave below it.
            if on[3] > 0.0 {
                let mut h = pair(&mut self.air_in, s);
                self.air_phase += 7_000.0 / SR; if self.air_phase >= 1.0 { self.air_phase -= 1.0; }
                h *= 2.0 * (TAU * self.air_phase).cos();
                s += pair(&mut self.air_out, h) * n.air * on[3] * 1.2;
            }

            if on[8] > 0.0 {
                let p = s * s; let k = if p > self.comp_env { coef(n.attack) } else { coef(n.release) };
                self.comp_env += (p - self.comp_env) * k;
                if self.tick % 8 == 0 {
                    let over = 10.0 * (self.comp_env + 1e-10).log10() - n.threshold; let knee = 6.0;
                    let o = if over <= -knee { 0.0 } else if over < knee { (over + knee).powi(2) / (4.0 * knee) } else { over };
                    let cut = o * (1.0 / n.ratio.max(1.0) - 1.0);
                    self.reduction = cut * on[8]; 
                    // Brings speech of ordinary loudness back to where it was, so lowering the threshold does not lower the voice.
                    let back = (-14.0 - n.threshold).max(0.0) * (1.0 - 1.0 / n.ratio.max(1.0));
                    self.comp_gain = lin((cut + back + n.makeup) * on[8]);
                }
                s *= self.comp_gain;
            } else { self.reduction = 0.0; }

            // Soft overdrive like a preamp. The slight offset adds the even harmonics that read as warm.
            if on[9] > 0.0 {
                let a = n.warmth * on[9]; let dr = 1.0 + 5.0 * a; let off = 0.12 * a;
                let y = ((s * dr + off).tanh() - off.tanh()) / dr.powf(0.75);
                s += (y - s) * a.sqrt();
            }
            if on[10] > 0.0 {
                self.chorus.push(s); self.lfo += n.chorus_rate / SR; if self.lfo >= 1.0 { self.lfo -= 1.0; }
                let t = |o: f32, base: f32| base + 110.0 * (TAU * (self.lfo + o)).sin();
                let w = self.chorus.read(t(0.0, 560.0)) + self.chorus.read(t(0.37, 790.0));
                s += w * 0.5 * n.chorus * on[10];
            }
            if on[11] > 0.0 {
                let inp = self.room_hp.run(s); self.room_in.push(inp);
                let mut er = 0.0; for (t, g) in ECHOES { er += self.room_in.get((t as f32 * (0.4 + n.room_size)) as usize) * g; }
                let fb = 0.45 + 0.42 * n.room_size; let mut o = [0.0; 4];
                for k in 0..4 { let y = self.room[k].get((ROOM_LINES[k] as f32 * (0.45 + 0.9 * n.room_size)) as usize); self.room_lp[k] += (y - self.room_lp[k]) * 0.42; o[k] = self.room_lp[k]; }
                let sum = o.iter().sum::<f32>() * 0.5;
                for k in 0..4 { self.room[k].push(er * 0.3 + (o[k] - sum) * fb); }
                s += (er * 0.35 + (o[0] - o[1] + o[2] - o[3]) * 0.4) * n.room * on[11];
            }
            // Voice models answer silence with perfect silence, which is what gives them away between words.
            let hiss = self.rng.unit() * 2.0 - 1.0;
            let hiss = pair(&mut self.noise, hiss);
            if on[13] > 0.0 { s += hiss * lin(-72.0 + 34.0 * n.noise) * on[13]; }
            let (at, bounce, drive, grit) = self.wear; let a = n.mic_amount * on[12]; self.desk.push(s); self.worn += (s.abs() - self.worn) * fast;
            if a > 0.0 {
                s += self.desk.get(at) * bounce * a;
                let (dr, off) = (1.0 + drive * a, 0.1 * drive * a); let bend = off.tanh(); s = ((s * dr + off).tanh() - bend) / (dr * (1.0 - bend * bend));
                let w = self.rng.unit() * 2.0 - 1.0; s += pair(&mut self.grit, w) * self.worn * grit * 8.0 * a;
            }
            for b in &mut self.mic[..4] { s = b.run(s); }
            let c = self.mic[4].run(s); s += (c - s) * on[12];
            let c = pair(&mut self.high, s); s += (c - s) * on[5];

            let y = s - self.dc_x + 0.9995 * self.dc; self.dc_x = s; self.dc = y;
            s = y * lin(n.volume);
            // Limiter: the gain drops at once and recovers slowly, then a soft corner catches what is left.
            let need = 0.89 / s.abs().max(0.89);
            self.limit = if need < self.limit { need } else { self.limit + (1.0 - self.limit) * coef(80.0) };
            *v = (s * self.limit).clamp(-0.95, 0.95);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(hz: f32, n: usize, g: f32) -> Vec<f32> { (0..n).map(|i| (TAU * hz * i as f32 / SR).sin() * g).collect() }
    fn all_on() -> Fx { let mut f = Fx { breath_on: true, air_on: true, high_cut_on: true, eq_on: true, warmth_on: true, chorus_on: true, room_on: true, mic_on: true, noise_on: true, ..Fx::default() }; f.eq[1].gain = 6.0; f }

    /// Switching everything on and off in the middle of a tone must not click.
    #[test]
    fn switches_do_not_click() {
        let x = tone(220.0, 96_000, 0.25);
        let quiet = Fx { dynamics_on: false, smooth_on: false, comp_on: false, low_cut_on: false, room_on: false, ..Fx::default() };
        let mut loud = all_on(); loud.noise_on = false; loud.air_on = false;
        let mut r = Rack::new(); let mut y = x.clone();
        for (i, b) in y.chunks_mut(960).enumerate() { r.run(b, &x[i * 960..(i + 1) * 960], &[1.0, 1.0], if (i / 20) % 2 == 0 { &quiet } else { &loud }); }
        let jump = y[48_000..].windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0, f32::max);
        assert!(jump < 0.02, "jump {jump}");
    }
    /// Whatever goes in, what comes out is finite and never clips.
    #[test]
    fn output_is_always_safe() {
        let mut r = Rack::new(); let f = Fx { volume: 24.0, ..all_on() };
        let mut x: Vec<f32> = (0..48_000).map(|i| if i % 5_000 == 0 { f32::NAN } else { ((i * 7919) % 200) as f32 / 10.0 - 10.0 }).collect();
        let d = vec![0.0; 960];
        for b in x.chunks_mut(960) { r.run(b, &d, &[0.0, 1.0], &f); }
        assert!(x.iter().all(|v| v.is_finite() && v.abs() <= 0.95));
    }
    /// With everything off the voice passes through untouched, apart from inaudible edge filters.
    #[test]
    fn off_means_off() {
        let x = tone(1_000.0, 96_000, 0.25);
        let off = Fx { dynamics_on: false, smooth_on: false, comp_on: false, low_cut_on: false, matched_on: false, room_on: false, ..Fx::default() };
        let mut r = Rack::new(); let mut y = x.clone(); let one = [1.0, 1.0];
        for b in y.chunks_mut(960) { r.run(b, &[0.0; 960], &one, &off); }
        let p = |v: &[f32]| (v.iter().map(|a| a * a).sum::<f32>() / v.len() as f32).sqrt();
        assert!((db(p(&y[72_000..])) - db(p(&x[72_000..]))).abs() < 0.2);
    }
}
