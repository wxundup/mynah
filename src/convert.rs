//! The streaming voice converter: 16 kHz speech in, the chosen voice at 48 kHz out, one block at a time.
//!
//! Every block, the networks look at the last two seconds and make a little more audio than is played. What makes
//! consecutive blocks fit together is that pitch, the phase of the pitch signal and all noise live on one absolute
//! timeline. The overlap of two blocks is then nearly the same waveform twice, so a short crossfade is enough and the
//! voice does not get the hollow, robotic sound of overlaps that cancel each other.
//!
//! Time is counted in 10 ms frames. `A` is the end of the timeline, `P` frames of it are kept.
use crate::{gpu::{Buf, Graph, Shared, Stream}, mel::Mel, micro::{Micro, glide}, setup::Nets, voice::Voice};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::time::Instant;

pub const CTX: usize = 100;          // content frames of 20 ms
pub const P: usize = 2 * CTX;        // the same in 10 ms frames
const MS: usize = 10 * P;            // and in milliseconds, the steps in which pitch reaches the decoder
pub const FLOW: usize = 64;          // latent frames that reach the decoder
pub const MATCH: usize = 40;         // newest content frames that use the training-data lookup
const FIND: usize = 12;              // of those, how many are looked up again per block (the longest block is 10)
pub const MELS: usize = 32;          // pitch frames estimated per block
pub const BINS: usize = 360;
pub const HOP: usize = 160;          // samples per 10 ms at 16 kHz
const RING: usize = P * HOP + 80;    // the content network needs 80 samples past the last full frame
const LEFT: usize = 10;              // decoder frames of run-up before the first one that is played
const RIGHT: usize = 6;              // and after the last one, when they exist
pub const MAX_K: usize = 96;
const TAPS: usize = 32;
const PHASES: usize = 512;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum PitchModel { Rmvpe, Fcpe }

/// What sets the delay. Changing any of these restarts the converter's GPU recording, which takes a few milliseconds.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Timing { pub block_ms: u32, pub look_ms: f32, pub fade_ms: f32 }
impl Timing {
    /// Delay the conversion itself adds on average, without devices: half a block of waiting plus everything held back.
    pub fn delay_ms(&self) -> f32 { self.block_ms as f32 + self.look_ms + self.fade_ms + 5.0 }
}

/// What can change from block to block.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Tune {
    pub pitch: f32,      // semitones
    pub formant: f32,    // semitones
    pub range: f32,      // 1 keeps your melody, 0 is monotone, 2 doubles it
    pub center: f32,     // your usual pitch in Hz, the point `range` stretches around
    pub similarity: f32, // 0..1, pull towards the training data
    pub protect: f32,    // 0..1, share of that pull that also applies to breath and consonants
    pub wobble: f32,     // 0..1, how much of the unevenness of your vocal cords is passed on
}
impl Default for Tune { fn default() -> Self { Self { pitch: 0.0, formant: 0.0, range: 1.0, center: 160.0, similarity: 0.5, protect: 0.33, wobble: 1.0 } } }

#[derive(Clone, Copy, Default, Debug)]
pub struct Stats { pub total_ms: f32, pub first_ms: f32, pub second_ms: f32, pub join: f32, pub pitch_in: f32, pub pitch_out: f32 }

/// `graphs` is the same work recorded, which takes the graphics card less time to start.
struct Plan { k: usize, lookup: bool, graphs: Option<(Graph, Graph)> }

pub struct Converter {
    pub timing: Timing,
    pub stats: Stats,
    nets: Nets, up: usize, rows: usize,
    s1: Stream, s2: Stream,
    audio: Shared<f32>, mels: Shared<f32>, salience: Shared<f32>, mix: Shared<f32>, pitch: Shared<i32>, noise: Shared<f32>, warp: Shared<f32>, source: Shared<f32>, out: Shared<f32>,
    found: Shared<f32>, matched: Shared<f32>, known: [bool; MATCH],
    feats: Buf<f32>, latent: Buf<f32>, data: Option<(Buf<f32>, Buf<f32>)>,
    plan: Option<Plan>,
    mel: Mel, model: PitchModel, mel_ring: Vec<f32>,
    ring: Vec<f32>, dry: Vec<f32>,
    f0: [f32; P], sure: [f32; P], f0_out: [f32; P], micro: Micro, melody: crate::melody::Melody, wobble: [f32; MS], hz: [f32; MS], cycles: [f64; MS + 1],
    a: f64, played: f64, t_ref: f64, d_ref: f64, ratio: f64,
    tail: Vec<f32>, fresh: bool, white: Vec<f32>, rng: Rng, sinc: Sinc,
    wet: Vec<f32>, voiced: Vec<f32>, shown: std::ops::Range<usize>,
}

/// One block of result. `dry` is your own voice at the same moments, for effects that compare the two.
pub struct Out<'a> { pub wet: &'a mut [f32], pub dry: &'a [f32], pub voiced: &'a [f32] }

impl Converter {
    pub fn new(nets: Nets, voice: &Voice, timing: Timing) -> Result<Self> {
        let up = nets.rate as usize / 100;
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let index = voice.load_index()?;
        let rows = index.len() / 768;
        // The search works on groups of 64 rows in random order, padded with rows that can never win.
        let padded = rows.div_ceil(64).max(8) * 64;
        let data = if rows >= 8 {
            let mut order: Vec<usize> = (0..rows).collect();
            for i in (1..rows).rev() { order.swap(i, (rng.next() % (i as u64 + 1)) as usize); }
            let (mut table, mut norms) = (vec![0f32; padded * 768], vec![1e30f32; padded]);
            for (to, from) in order.into_iter().enumerate() {
                let r = &index[from * 768..(from + 1) * 768];
                table[to * 768..(to + 1) * 768].copy_from_slice(r); norms[to] = r.iter().map(|v| v * v).sum();
            }
            Some((Buf::from(&table)?, Buf::from(&norms)?))
        } else { None };
        let mut s = Self {
            timing, stats: Stats::default(), up, rows, s1: Stream::new()?, s2: Stream::new()?,
            audio: Shared::new(RING)?, mels: Shared::new(128 * MELS)?, salience: Shared::new(MELS * BINS)?, mix: Shared::new(P)?, pitch: Shared::new(P)?,
            noise: Shared::new(192 * P)?, warp: Shared::new(FLOW * MAX_K)?, source: Shared::new(MAX_K * up)?, out: Shared::new(MAX_K * up)?,
            feats: Buf::new(CTX * 768)?, found: Shared::new(FIND * 768)?, matched: Shared::new(MATCH * 768)?, known: [false; MATCH], latent: Buf::new(192 * FLOW)?, data, plan: None,
            mel: Mel::new(&nets.mel_file, nets.pitch_model)?, model: nets.pitch_model, mel_ring: vec![0.0; 128 * MELS],
            ring: vec![0.0; RING], dry: vec![0.0; P * 480], f0: [0.0; P], sure: [0.0; P], f0_out: [0.0; P], micro: Micro::default(), melody: Default::default(), wobble: [0.0; MS], hz: [0.0; MS], cycles: [0.0; MS + 1],
            a: 0.0, played: 0.0, t_ref: 0.0, d_ref: 0.0, ratio: 1.0, tail: vec![], fresh: true,
            white: (0..1 << 17).map(|_| rng.gauss()).collect(), rng, sinc: Sinc::new(1.0), wet: vec![], voiced: vec![], shown: 0..0, nets,
        };
        for v in s.noise.iter_mut() { *v = s.rng.gauss() * 0.66666; }
        s.nets.embed.input("audio", &s.audio.gpu, &[1, RING as i64])?;
        s.nets.embed.output("feats", &s.feats)?;
        s.nets.embed.ready()?;
        let shape: [i64; 3] = if s.model == PitchModel::Rmvpe { [1, 128, MELS as i64] } else { [1, MELS as i64, 128] };
        s.nets.pitch.input("mel", &s.mels.gpu, &shape)?;
        s.nets.pitch.output("salience", &s.salience.gpu)?;
        s.nets.pitch.ready()?;
        if let Some((d, n)) = &s.data {
            s.nets.lookup.input("feats", &s.feats, &[1, CTX as i64, 768])?;
            s.nets.lookup.input("data", d, &[padded as i64, 768])?;
            s.nets.lookup.input("norms", n, &[padded as i64])?;
            s.nets.lookup.output("found", &s.found.gpu)?;
            s.nets.lookup.ready()?;
        }
        let p = P as i64;
        let f = &s.nets.front;
        f.input("feats", &s.feats, &[1, CTX as i64, 768])?;
        f.input("matched", &s.matched.gpu, &[1, MATCH as i64, 768])?;
        f.input("mix", &s.mix.gpu, &[1, p, 1])?;
        f.input("pitch", &s.pitch.gpu, &[1, p])?;
        f.input("noise", &s.noise.gpu, &[1, 192, p])?;
        f.output("latent", &s.latent)?;
        f.ready()?;
        // Reserves enough for the longest block now, so nothing has to be reserved while talking.
        s.size(MAX_K)?;
        Ok(s)
    }

    /// Your pitch and the one of the voice, one pair per 10 ms of the block that was just made.
    pub fn pitches(&self) -> impl Iterator<Item = (f32, f32)> + '_ { self.shown.clone().map(|j| (self.f0[j], self.f0_out[j])) }
    pub fn has_index(&self) -> bool { self.data.is_some() }
    pub fn rate(&self) -> u32 { self.nets.rate }
    pub fn rows(&self) -> usize { self.rows }
    /// Hands the networks back so another voice can reuse them.
    pub fn into_nets(self) -> Nets { self.nets }

    fn first(&self, lookup: bool) -> Result<()> {
        let (s1, s2) = (&self.s1, &self.s2);
        s2.after(s1)?;
        self.audio.upload(RING, s1)?;
        self.nets.embed.run(s1)?;
        if lookup { self.nets.lookup.run(s1)?; self.found.download(FIND * 768, s1)?; }
        self.mels.upload(128 * MELS, s2)?;
        self.nets.pitch.run(s2)?;
        self.salience.download(MELS * BINS, s2)?;
        s1.after(s2)
    }
    fn second(&self, k: usize, lookup: bool) -> Result<()> {
        let s = &self.s1;
        if lookup { self.matched.upload(MATCH * 768, s)?; }
        self.mix.upload(P, s)?; self.pitch.upload(P, s)?; self.noise.upload(192 * P, s)?;
        self.warp.upload(FLOW * k, s)?; self.source.upload(k * self.up, s)?;
        self.nets.front.run(s)?; self.nets.back.run(s)?;
        self.out.download(k * self.up, s)
    }
    fn size(&mut self, k: usize) -> Result<()> {
        let b = &self.nets.back;
        b.input("latent", &self.latent, &[1, 192, FLOW as i64])?;
        b.input("warp", &self.warp.gpu, &[FLOW as i64, k as i64])?;
        b.input("source", &self.source.gpu, &[1, 1, (k * self.up) as i64])?;
        b.output("audio", &self.out.gpu)?;
        b.ready()
    }
    /// Gets everything ready for blocks of this size, and records the work unless a voice is being loaded right now.
    fn record(&mut self, k: usize, lookup: bool) -> Result<()> {
        if k > MAX_K { bail!("this block is too long for the current formant setting"); }
        let known = self.plan.as_ref().is_some_and(|p| p.k == k && p.lookup == lookup);
        if known && self.plan.as_ref().is_some_and(|p| p.graphs.is_some()) { return Ok(()); }
        self.s1.wait()?; self.s2.wait()?;
        if !known {
            self.plan = None; self.size(k)?;
            // The first run of a network does one-time setup that must not end up in the recording.
            self.first(lookup)?; self.s1.wait()?; self.s2.wait()?; self.second(k, lookup)?; self.s1.wait()?;
            self.plan = Some(Plan { k, lookup, graphs: None });
        }
        let Some(_quiet) = crate::gpu::try_quiet() else { return Ok(()) };
        let first = self.s1.record(|| self.first(lookup))?;
        let second = self.s1.record(|| self.second(k, lookup))?;
        for _ in 0..3 { self.s1.launch(&first)?; self.s1.launch(&second)?; self.s1.wait()?; }
        self.plan = Some(Plan { k, lookup, graphs: Some((first, second)) });
        Ok(())
    }
    fn start(&self, second: bool) -> Result<()> {
        let p = self.plan.as_ref().context("not ready")?;
        match (&p.graphs, second) { (Some(g), false) => self.s1.launch(&g.0), (Some(g), true) => self.s1.launch(&g.1), (None, false) => self.first(p.lookup), (None, true) => self.second(p.k, p.lookup) }
    }

    fn place(&self, t: f64) -> f64 { self.d_ref + (t - self.t_ref) * self.ratio }

    /// `new16` is one block of 16 kHz input, with extra run-up in front of it after a pause. `new48` covers the same time.
    pub fn step(&mut self, new16: &[f32], new48: &[f32], tune: &Tune) -> Result<Out<'_>> {
        let begin = Instant::now();
        let n = new16.len();
        if !n.is_multiple_of(320) || n == 0 || n > RING - 80 || new48.len() != n * 3 { bail!("bad block size"); }
        let frames = n / HOP;
        let block = self.timing.block_ms as usize / 10;
        let (look, fade) = (self.timing.look_ms as f64 / 10.0, self.timing.fade_ms as f64 / 10.0);

        // Slide everything along the timeline.
        push(&mut self.ring, new16); push(&mut self.dry, new48);
        self.f0.copy_within(frames.., 0); self.sure.copy_within(frames.., 0); self.f0_out.copy_within(frames.., 0); self.wobble.copy_within(frames * 10.., 0); self.hz.copy_within(frames * 10.., 0); self.cycles.copy_within(frames * 10.., 0);
        self.f0[P - frames..].fill(0.0); self.f0_out[P - frames..].fill(0.0);
        for row in self.noise.chunks_exact_mut(P) { row.copy_within(frames.., 0); }
        for r in 0..192 { for i in P - frames..P { self.noise[r * P + i] = self.rng.gauss() * 0.66666; } }
        self.a += frames as f64;
        let start = self.a - P as f64; // timeline position of index 0 in the rings
        let end = self.a - look - fade; // end of what is played after this block

        // Resampling for formant and for the voice's own sample rate, anchored where the last block stopped playing.
        let ratio = 2f64.powf(tune.formant as f64 / 12.0);
        if ratio != self.ratio {
            let d = self.place(self.played);
            self.t_ref = self.played; self.ratio = ratio;
            self.d_ref = if ratio == 1.0 { self.t_ref + (d - self.t_ref).round() } else { d };
            self.sinc = Sinc::new((480.0 / (self.up as f64 * ratio)).min(1.0));
        }
        let k = ((block as f64 + fade) * ratio).ceil() as usize + LEFT + RIGHT + 2;
        let lookup = self.data.is_some() && tune.similarity > 0.0;
        self.record(k, lookup)?;

        // First half: what is being said, and at which pitch.
        self.audio.copy_from_slice(&self.ring);
        let fresh_mels = (frames + 3).min(MELS);
        self.mel_ring.copy_within((frames.min(MELS)) * 128.., 0);
        for j in P - fresh_mels..P { let at = (j + MELS - P) * 128; self.mel.frame(&self.ring, j * HOP, &mut self.mel_ring[at..at + 128]); }
        if self.model == PitchModel::Rmvpe { for j in 0..MELS { for b in 0..128 { self.mels[b * MELS + j] = self.mel_ring[j * 128 + b]; } } } else { self.mels.copy_from_slice(&self.mel_ring); }
        self.start(false)?; self.s1.wait()?;
        self.stats.first_ms = begin.elapsed().as_secs_f32() * 1000.0;

        if lookup {
            let shift = (frames / 2).min(MATCH);
            self.matched.copy_within(shift * 768.., 0); self.known.copy_within(shift.., 0); self.known[MATCH - shift..].fill(false);
            let at = (MATCH - FIND) * 768;
            self.matched[at..].copy_from_slice(&self.found);
            self.known[MATCH - FIND..].fill(true);
        } else { self.known.fill(false); }

        // Pitch that has already been heard stays as it was. Everything after it takes the newest estimate.
        let locked = if self.fresh { 0 } else { ((self.played - start).ceil().max(0.0)) as usize };
        for j in (P - MELS).max(locked.min(P))..P {
            let row = (j + MELS - P) * BINS;
            self.f0[j] = crate::mel::decode_pitch(&self.salience[row..row + BINS], self.model);
            self.sure[j] = self.salience[row..row + BINS].iter().fold(0.0, |a, v| a.max(*v));
        }
        crate::edges::tidy(&mut self.f0, &self.sure, &self.ring[..P * HOP], (P - MELS).max(locked.min(P)), tune.center);
        self.melody.hear(&self.f0, frames, tune.range, tune.center);
        for j in (P - MELS).max(locked.min(P))..P { let f = self.f0[j]; self.f0_out[j] = if f > 0.0 { (f * (self.melody.stretch(f) + tune.pitch / 12.0).exp2()).clamp(40.0, 1400.0) } else { 0.0 }; }
        let from = if self.fresh { 0 } else { (((self.played - start) * 10.0).ceil().max(0.0) as usize).min(MS) };
        if tune.wobble > 0.0 { self.micro.run(&self.ring, &self.f0, from, &mut self.wobble); } else { self.wobble[from..].fill(0.0); }
        for m in from..MS { self.hz[m] = glide(&self.f0_out, m) * (1.0 + self.wobble[m] * tune.wobble); self.cycles[m + 1] = self.cycles[m] + self.hz[m] as f64 * 0.001; }
        if self.cycles[0] > 1e6 { let c = self.cycles[0].floor(); for v in &mut self.cycles { *v -= c; } }

        // Second half: say it in the other voice.
        for j in 0..P {
            let hz = self.f0_out[j] / ratio as f32;
            self.pitch[j] = bucket(hz);
            self.mix[j] = if lookup && j >= P - 2 * MATCH && self.known[j / 2 + MATCH - CTX] { tune.similarity * if hz > 0.0 { 1.0 } else { tune.protect } } else { 0.0 };
        }
        let last = (self.place(self.a)).ceil().min(self.place(end + fade).ceil() + RIGHT as f64);
        let m0 = last - k as f64;
        self.warp[..FLOW * k].fill(0.0);
        for m in 0..k {
            let t = self.t_ref + (m0 + m as f64 + 0.5 - self.d_ref) / ratio - 0.5;
            let u = (t - (self.a - FLOW as f64)).clamp(0.0, (FLOW - 1) as f64);
            let i = (u as usize).min(FLOW - 2); let f = (u - i as f64) as f32;
            self.warp[i * k + m] = 1.0 - f; self.warp[(i + 1) * k + m] = f;
        }
        let step = 1.0 / (self.up as f64 * ratio);
        for m in 0..k {
            let t0 = self.t_ref + (m0 + m as f64 - self.d_ref) / ratio + step * 0.5 - start;
            let w0 = ((m0 as i64 + m as i64) * self.up as i64) & (self.white.len() as i64 - 1);
            for (i, v) in self.source[m * self.up..(m + 1) * self.up].iter_mut().enumerate() {
                let t = (t0 + i as f64 * step).clamp(0.0, P as f64 - 1e-6);
                let ms = t * 10.0; let j = (ms as usize).min(MS - 1); let f = self.hz[j];
                let w = self.white[(w0 as usize + i) & (self.white.len() - 1)];
                *v = if f > 0.0 { 0.1 * sine(self.cycles[j] + f as f64 * 0.001 * (ms - j as f64)) + 0.003 * w } else { 0.033_333 * w };
            }
        }
        self.start(true)?; self.s1.wait()?;

        // Read the result at the output rate, from where the last block stopped to a bit past the new end.
        let (play, extra) = (block * 480, (fade * 480.0).round() as usize);
        self.wet.resize(play + extra, 0.0);
        let from = (self.place(end - block as f64) - m0) * self.up as f64;
        self.sinc.read(&self.out[..k * self.up], from, self.up as f64 * ratio / 480.0, &mut self.wet);
        if self.tail.len() == extra && !self.fresh {
            let (mut ab, mut aa, mut bb) = (0f32, 1e-9f32, 1e-9f32);
            for (i, t) in self.tail.iter().enumerate() {
                let v = &mut self.wet[i];
                ab += t * *v; aa += t * t; bb += *v * *v;
                let g = ((i as f32 + 0.5) / extra as f32 * std::f32::consts::FRAC_PI_2).sin().powi(2);
                *v = t * (1.0 - g) + *v * g;
            }
            if aa.max(bb) > extra as f32 * 1e-5 { self.stats.join = ab / (aa * bb).sqrt(); }
        } else { let r = extra.max(240).min(play); for (i, v) in self.wet[..r].iter_mut().enumerate() { *v *= i as f32 / r as f32; } }
        self.tail.clear(); self.tail.extend_from_slice(&self.wet[play..]);
        self.wet.truncate(play);
        self.fresh = false; self.played = end;

        let (d0, j0) = (((end - block as f64 - start) * 480.0).round() as usize, (end - block as f64 - start) as usize);
        self.shown = j0..j0 + block;
        self.voiced.clear(); self.voiced.extend(self.f0[j0..j0 + block].iter().map(|f| (*f > 0.0) as u8 as f32));
        let now = self.f0[j0..j0 + block].iter().zip(&self.f0_out[j0..]).filter(|x| *x.0 > 0.0).last();
        (self.stats.pitch_in, self.stats.pitch_out) = now.map_or((0.0, 0.0), |x| (*x.0, *x.1));
        self.stats.total_ms = begin.elapsed().as_secs_f32() * 1000.0;
        self.stats.second_ms = self.stats.total_ms - self.stats.first_ms;
        Ok(Out { wet: &mut self.wet, dry: &self.dry[d0..d0 + play], voiced: &self.voiced })
    }

    /// Everything that went into and came out of the networks in the last block, for `tools/check_engine.py`.
    pub fn dump(&self, dir: &std::path::Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let k = self.plan.as_ref().map_or(0, |p| p.k);
        let w = |n: &str, v: &[f32]| std::fs::write(dir.join(n), bytemuck::cast_slice::<f32, u8>(v));
        w("audio", &self.audio)?; w("mel", &self.mels)?; w("salience", &self.salience)?; w("feats", &self.feats.get()?)?; w("matched", &self.matched)?; w("mix", &self.mix)?;
        w("pitch", &self.pitch.iter().map(|v| *v as f32).collect::<Vec<_>>())?; w("noise", &self.noise)?; w("latent", &self.latent.get()?)?;
        w("warp", &self.warp[..FLOW * k])?; w("source", &self.source[..k * self.up])?; w("out", &self.out[..k * self.up])?;
        Ok(())
    }

    /// Ends the current stretch of speech: returns the crossfade tail that was held back, faded out. The context stays,
    /// so the next word is converted with real speech behind it instead of silence.
    pub fn pause(&mut self) -> Vec<f32> {
        let mut t = std::mem::take(&mut self.tail);
        if self.fresh { t.clear(); }
        let n = t.len() as f32;
        for (i, v) in t.iter_mut().enumerate() { *v *= 1.0 - (i as f32 + 0.5) / n; }
        self.fresh = true;
        t
    }
    /// Keeps the graphics card awake during silence. Without this it slows its clocks, and the next word starts late.
    pub fn idle(&mut self) -> Result<()> {
        if self.plan.is_some() { self.start(false)?; self.start(true)?; }
        Ok(())
    }
    /// Compiles everything a setting needs ahead of time, so the first word is not late.
    pub fn warm(&mut self, tune: &Tune) -> Result<()> {
        let ratio = 2f64.powf(tune.formant as f64 / 12.0);
        let k = ((self.timing.block_ms as f64 / 10.0 + self.timing.fade_ms as f64 / 10.0) * ratio).ceil() as usize + LEFT + RIGHT + 2;
        self.record(k, self.data.is_some() && tune.similarity > 0.0)
    }
}

fn push(ring: &mut [f32], new: &[f32]) {
    let new = &new[new.len().saturating_sub(ring.len())..];
    ring.copy_within(new.len().., 0);
    let at = ring.len() - new.len();
    ring[at..].copy_from_slice(new);
}

/// The 255 pitch steps RVC models are trained with.
fn bucket(hz: f32) -> i32 {
    if hz <= 0.0 { return 1; }
    let mel = |f: f32| 1127.0 * (1.0 + f / 700.0).ln();
    ((mel(hz) - mel(50.0)) * 254.0 / (mel(1100.0) - mel(50.0)) + 1.0).round_ties_even().clamp(1.0, 255.0) as i32
}

/// sin(2 pi x), accurate to about 1e-6.
#[inline(always)]
fn sine(cycles: f64) -> f32 {
    let x = (cycles - (cycles + 0.5).floor()) as f32; // -0.5..0.5
    let x = if x > 0.25 { 0.5 - x } else if x < -0.25 { -0.5 - x } else { x };
    let y = x * std::f32::consts::TAU; let z = y * y;
    y * (1.0 + z * (-0.166_666_66 + z * (0.008_333_33 + z * (-0.000_198_409 + z * 0.000_002_752_6))))
}

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 }
    pub fn unit(&mut self) -> f32 { (self.next() >> 40) as f32 / (1u64 << 24) as f32 }
    pub fn gauss(&mut self) -> f32 { (-2.0 * (self.unit() + 1e-7).ln()).sqrt() * (std::f32::consts::TAU * self.unit()).cos() }
}

/// Reads a signal at any position and speed.
pub struct Sinc { table: Vec<[f32; TAPS]> }
impl Sinc {
    pub fn new(cut: f64) -> Self {
        let bessel = |x: f64| { let (mut s, mut t) = (1.0, 1.0); for k in 1..30 { t *= (x / 2.0 / k as f64).powi(2); s += t; } s };
        let (beta, cut) = (8.0, cut * 0.96);
        Self { table: (0..=PHASES).map(|p| {
            let mut row = [0f32; TAPS];
            for (i, r) in row.iter_mut().enumerate() {
                let x = i as f64 - (TAPS / 2 - 1) as f64 - p as f64 / PHASES as f64;
                let w = 1.0 - (x / (TAPS / 2) as f64).powi(2);
                let a = std::f64::consts::PI * x * cut;
                *r = if w <= 0.0 { 0.0 } else { ((if a.abs() < 1e-9 { 1.0 } else { a.sin() / a }) * bessel(beta * w.sqrt())) as f32 };
            }
            let sum: f32 = row.iter().sum(); for r in &mut row { *r /= sum; }
            row
        }).collect() }
    }
    pub fn read(&self, src: &[f32], from: f64, speed: f64, out: &mut [f32]) {
        if speed == 1.0 && (from - from.round()).abs() < 1e-6 && from >= 0.0 && from.round() as usize + out.len() <= src.len() { let i = from.round() as usize; let n = out.len(); out.copy_from_slice(&src[i..i + n]); return; }
        for (n, o) in out.iter_mut().enumerate() {
            let p = from + n as f64 * speed;
            let base = p.floor(); let q = (p - base) * PHASES as f64; let (qi, qf) = (q as usize, q.fract() as f32);
            let (a, b) = (&self.table[qi], &self.table[qi + 1]);
            let first = base as isize - (TAPS as isize / 2 - 1);
            let mut s = 0.0;
            if first >= 0 && first as usize + TAPS <= src.len() {
                let x = &src[first as usize..first as usize + TAPS];
                for t in 0..TAPS { s += x[t] * (a[t] + (b[t] - a[t]) * qf); }
            } else { for t in 0..TAPS { s += src.get((first + t as isize) as usize).copied().unwrap_or(0.0) * (a[t] + (b[t] - a[t]) * qf); } }
            *o = s;
        }
    }
}
