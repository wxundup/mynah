//! The running voice changer. Four threads that never wait for each other: the microphone, the voice, and up to two outputs.
//! A fifth loads voices, so the current one keeps talking until the next is ready.
use crate::{audio::{self, Capture, Devices, Playback, SR}, convert::*, drift::Drift, fetch::Pace, fx::{Fx, Rack, db, lin}, gpu, input::{FRAME, Input}, likeness::{self, Matched, Profile}, nvidia, setup::{Embedder, Nets, Paths, is_ready, prepare}, split::{Split, VOICE_LAG}, voice, wav::Down3};
use anyhow::{Result, anyhow};
use arc_swap::ArcSwap;
use parking_lot::Mutex;
use rtrb::{Consumer, Producer, RingBuffer};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, path::PathBuf, sync::{Arc, atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed}, mpsc}, thread::{self, JoinHandle, Thread}, time::{Duration, Instant}};

/// What happens to everything in the microphone that is not you.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Around { /// Passed on as it was.
    #[default] Keep, Remove, /// Not told apart from you, so it is changed along with you.
    Change }

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Device ids. Empty means: pick the obvious one.
    pub input: String, pub output: String, pub monitor: String,
    pub monitor_on: bool, pub monitor_db: f32, pub exclusive: bool,
    pub timing: Timing, pub pitch_model: PitchModel, pub embedder: Embedder,
    pub voice: String, pub gain: f32, pub around: Around, pub sensitivity: f32,
    pub on: bool, pub muted: bool, pub bypass: bool,
    #[serde(skip)] pub tune: Tune, #[serde(skip)] pub fx: Fx,
}
impl Default for Settings {
    fn default() -> Self {
        Self { input: String::new(), output: String::new(), monitor: String::new(), monitor_on: false, monitor_db: -6.0, exclusive: false, timing: Timing { block_ms: 20, look_ms: 20.0, fade_ms: 10.0 }, pitch_model: PitchModel::Rmvpe, embedder: Embedder::ContentVec, voice: String::new(), gain: 0.0, around: Around::Keep, sensitivity: 0.5, on: true, muted: false, bypass: false, tune: Tune::default(), fx: Fx::default() }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub enum State { #[default] NoVoice, /// Downloading NVIDIA's files: bytes so far and in all.
    /// Bytes so far, bytes in all, and bytes per second once that is known.
    Fetching(u64, u64, Option<f32>), Preparing(usize, usize), Loading, Ready, Failed(String) }

/// A number the interface may read at any time.
#[derive(Default)]
pub struct Num(AtomicU32);
impl Num { fn at(v: f32) -> Self { Self(AtomicU32::new(v.to_bits())) } pub fn get(&self) -> f32 { f32::from_bits(self.0.load(Relaxed)) } fn set(&self, v: f32) { self.0.store(v.to_bits(), Relaxed) } fn ease(&self, v: f32, k: f32) { let o = self.get(); self.set(if o == 0.0 { v } else { o + (v - o) * k }) } }

#[derive(Default)]
pub struct Meters {
    pub input: Num, pub output: Num, pub speech: Num, pub reduction: Num, pub pitch_in: Num, pub pitch_out: Num, pub center: Num, pub join: Num,
    pub mic_ms: Num, pub gpu_ms: Num, pub gpu_worst: Num, pub wait_ms: Num, pub device_ms: Num,
    pub talking: AtomicBool, pub gaps: AtomicU32, pub monitor_gaps: AtomicU32, pub late: AtomicU32,
}
/// One moment of the scrolling picture: both levels in dB and both pitches in Hz, 0 where there is none.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Moment { pub level_in: f32, pub level_out: f32, pub pitch_in: f32, pub pitch_out: f32, pub talking: bool }
pub const MOMENTS: usize = 600;
/// Rows of the picture of the finished voice, from low to high.
pub const ROWS: usize = 112;
/// Frequency at a height of the picture, 0 to 1. Even steps low down, wider ones high up, like hearing.
pub fn row_hz(h: f32) -> f32 { 700.0 * ((h * (1.0f32 + 9_000.0 / 700.0).ln()).exp() - 1.0) }
pub fn hz_row(hz: f32) -> f32 { (1.0 + hz / 700.0).ln() / (1.0f32 + 9_000.0 / 700.0).ln() }

/// A sound file that takes the place of the microphone.
#[derive(Clone)]
pub struct Tape { pub name: String, pub sound: Arc<Vec<f32>> }
#[derive(Clone, Default, PartialEq, Debug)]
pub enum Matching { #[default] Off, Working, Failed(String) }

const HEARD: usize = 20 * SR as usize;
pub struct Shared {
    pub settings: ArcSwap<Settings>, pub devices: ArcSwap<Devices>, pub state: Mutex<State>, pub meters: Meters, pub scope: Mutex<VecDeque<(Moment, [u8; ROWS])>>,
    pub input_error: Mutex<String>, pub output_error: Mutex<String>, pub monitor_error: Mutex<String>,
    pub tape: ArcSwap<Option<Tape>>, pub tape_at: AtomicUsize, pub tape_on: AtomicBool, pub tape_loop: AtomicBool,
    pub heard: Mutex<VecDeque<f32>>, /// While you read aloud for training, everything you say is kept here.
    pub reading: Mutex<Option<Vec<f32>>>, pub matching: Mutex<Matching>, pub matched: Mutex<Option<(String, Matched)>>, want_match: Mutex<Option<(String, Profile)>>,
    recorder: Mutex<Option<mpsc::Sender<Vec<f32>>>>, pub recording: AtomicBool, reload: AtomicBool, quit: AtomicBool,
}
impl Shared {
    fn new(settings: Settings, devices: Devices) -> Self {
        Self {
            settings: ArcSwap::from_pointee(settings), devices: ArcSwap::from_pointee(devices), state: Default::default(), meters: Meters { input: Num::at(-120.0), output: Num::at(-120.0), ..Default::default() }, scope: Default::default(),
            input_error: Default::default(), output_error: Default::default(), monitor_error: Default::default(), tape: ArcSwap::from_pointee(None), tape_at: Default::default(), tape_on: Default::default(), tape_loop: Default::default(),
            heard: Default::default(), reading: Default::default(), matching: Default::default(), matched: Default::default(), want_match: Default::default(), recorder: Default::default(), recording: Default::default(), reload: Default::default(), quit: Default::default(),
        }
    }
    /// From your mouth to the other app's microphone, in ms, from the numbers each part reports.
    pub fn delay_ms(&self) -> f32 {
        let s = self.settings.load(); let m = &self.meters;
        let voice = if s.bypass { s.timing.block_ms as f32 } else { s.timing.block_ms as f32 + s.timing.look_ms + s.timing.fade_ms + m.gpu_ms.get() + 1.0 };
        m.mic_ms.get() + voice + m.wait_ms.get() + m.device_ms.get() + if s.around != Around::Change { VOICE_LAG as f32 / 48.0 } else { 0.0 }
    }
    pub fn heard_seconds(&self) -> f32 { self.heard.lock().len() as f32 / SR as f32 }
    fn quitting(&self) -> bool { self.quit.load(Relaxed) }
}

pub struct Live { pub shared: Arc<Shared>, threads: Vec<JoinHandle<()>> }
impl Live {
    pub fn start(paths: Paths, settings: Settings) -> Self {
        boost();
        let shared = Arc::new(Shared::new(settings, audio::list().unwrap_or_default()));
        let (mic_tx, mic_rx) = RingBuffer::new(SR as usize);
        let (out_tx, out_rx) = RingBuffer::new(SR as usize); let (mon_tx, mon_rx) = RingBuffer::new(SR as usize);
        let (next_tx, next_rx) = mpsc::channel(); let (old_tx, old_rx) = mpsc::channel();
        let run = |name: &str, f: Box<dyn FnOnce() + Send>| thread::Builder::new().name(name.into()).spawn(f).expect("thread");
        let s = shared.clone(); let voice = run("voice", Box::new(move || Engine::new(s, mic_rx, out_tx, mon_tx, next_rx, old_tx).run()));
        let wake = voice.thread().clone();
        let mut threads = vec![voice];
        let s = shared.clone(); threads.push(run("microphone", Box::new(move || microphone(&s, mic_tx, wake))));
        let s = shared.clone(); threads.push(run("output", Box::new(move || output(&s, out_rx, false))));
        let s = shared.clone(); threads.push(run("monitor", Box::new(move || output(&s, mon_rx, true))));
        let s = shared.clone(); threads.push(run("loader", Box::new(move || loader(&s, &paths, next_tx, old_rx))));
        let s = shared.clone(); threads.push(run("devices", Box::new(move || { audio::com(); while !s.quitting() { if let Ok(d) = audio::list() && d != **s.devices.load() { s.devices.store(Arc::new(d)); } for _ in 0..15 { if !s.quitting() { thread::sleep(Duration::from_millis(100)); } } } })));
        Self { shared, threads }
    }
    pub fn set(&self, s: Settings) { self.shared.settings.store(Arc::new(s)); }
    /// Tries again after a failure.
    pub fn reload(&self) { self.shared.reload.store(true, Relaxed); }
    pub fn play(&self, t: Tape) { self.shared.tape_at.store(0, Relaxed); self.shared.tape.store(Arc::new(Some(t))); self.shared.tape_on.store(true, Relaxed); }
    pub fn matches(&self, voice: &str, target: Profile) { *self.shared.matching.lock() = Matching::Working; *self.shared.want_match.lock() = Some((voice.into(), target)); }

    /// Saves what the other side hears, until `stop_recording`.
    pub fn record(&self, to: PathBuf) -> Result<()> {
        let mut w = hound::WavWriter::create(&to, hound::WavSpec { channels: 1, sample_rate: SR, bits_per_sample: 24, sample_format: hound::SampleFormat::Int })?;
        let (tx, rx) = mpsc::channel::<Vec<f32>>();
        thread::spawn(move || { for b in rx { for v in b { let _ = w.write_sample((v * 8_388_607.0) as i32); } } let _ = w.finalize(); });
        *self.shared.recorder.lock() = Some(tx); self.shared.recording.store(true, Relaxed);
        Ok(())
    }
    pub fn stop_recording(&self) { self.shared.recording.store(false, Relaxed); *self.shared.recorder.lock() = None; }
}
impl Drop for Live { fn drop(&mut self) { self.shared.quit.store(true, Relaxed); for t in self.threads.drain(..) { let _ = t.join(); } } }

/// Asks Windows not to slow this program down behind a game or while minimised, on the processor and the graphics card.
fn boost() {
    use windows::{Win32::System::Threading::*, Wdk::Graphics::Direct3D::*};
    unsafe {
        let me = GetCurrentProcess();
        let _ = SetPriorityClass(me, HIGH_PRIORITY_CLASS);
        let p = PROCESS_POWER_THROTTLING_STATE { Version: 1, ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, StateMask: 0 };
        let _ = SetProcessInformation(me, ProcessPowerThrottling, &p as *const _ as _, size_of_val(&p) as u32);
        let r = D3DKMTSetProcessSchedulingPriorityClass(me, D3DKMT_SCHEDULINGPRIORITYCLASS_HIGH);
        if r.is_err() { let _ = D3DKMTSetProcessSchedulingPriorityClass(me, D3DKMT_SCHEDULINGPRIORITYCLASS_ABOVE_NORMAL); }
    }
}

fn say(at: &Mutex<String>, e: String) { let mut m = at.lock(); if *m != e { *m = e; } }

fn microphone(s: &Shared, mut tx: Producer<f32>, wake: Thread) {
    audio::audio_thread();
    let mut buf: Vec<f32> = Vec::with_capacity(9_600);
    // Without a microphone this thread still keeps time, so sound files can play.
    let still = |tx: &mut Producer<f32>, ms: u64| { let end = Instant::now() + Duration::from_millis(ms); let mut due = Instant::now(); while Instant::now() < end && !s.quitting() { for _ in 0..FRAME { let _ = tx.push(0.0); } wake.unpark(); due += Duration::from_millis(10); if let Some(d) = due.checked_duration_since(Instant::now()) { thread::sleep(d); } } };
    while !s.quitting() {
        let c = s.settings.load_full();
        if !c.on { say(&s.input_error, String::new()); thread::sleep(Duration::from_millis(20)); continue; }
        let Some(dev) = s.devices.load().input(&c.input).cloned() else { say(&s.input_error, if c.input.is_empty() { "No microphone found." } else { "Your microphone is not connected." }.into()); still(&mut tx, 300); continue };
        let r = (|| -> Result<()> {
            let mut cap = Capture::open(&dev.id, c.exclusive, false)?;
            say(&s.input_error, String::new());
            let mut dead = 0;
            loop {
                let n = s.settings.load();
                if s.quitting() || !n.on || n.input != c.input || n.exclusive != c.exclusive { return Ok(()); }
                if c.input.is_empty() && s.devices.load().input("").is_some_and(|d| d.id != dev.id) { return Ok(()); }
                buf.clear();
                match cap.read(100, &mut buf)? { Some(age) => { dead = 0; s.meters.mic_ms.ease(age, 0.05); } None => { dead += 1; if dead > 10 { return Err(anyhow!("The microphone went quiet. Unplug it and plug it back in.")); } } }
                if tx.slots() < buf.len() { continue; }
                for v in &buf { let _ = tx.push(*v); }
                wake.unpark();
            }
        })();
        if let Err(e) = r { say(&s.input_error, e.to_string()); still(&mut tx, 500); }
    }
}

fn output(s: &Shared, mut rx: Consumer<f32>, monitor: bool) {
    audio::audio_thread();
    let error = if monitor { &s.monitor_error } else { &s.output_error }; let gaps = if monitor { &s.meters.monitor_gaps } else { &s.meters.gaps };
    let empty = |rx: &mut Consumer<f32>| { if let Ok(c) = rx.read_chunk(rx.slots()) { c.commit_all(); } };
    while !s.quitting() {
        let c = s.settings.load_full();
        let on = |c: &Settings| c.on && (!monitor || c.monitor_on);
        let pick = |c: &Settings, d: &Devices| if monitor { d.speakers(&c.monitor).cloned() } else { d.output(&c.output).cloned() };
        if !on(&c) { say(error, String::new()); empty(&mut rx); thread::sleep(Duration::from_millis(20)); continue; }
        let Some(dev) = pick(&c, &s.devices.load()) else {
            say(error, if monitor { "No speakers found." } else if c.output.is_empty() { crate::cable::missing() } else { "This output is not connected." }.into());
            empty(&mut rx); thread::sleep(Duration::from_millis(300)); continue
        };
        let r = (|| -> Result<()> {
            let mut p = Playback::open(&dev.id, false)?; let mut d = Drift::new(p.period()); let mut scratch = vec![]; let mut seen = 0;
            let mut vol = 0.0; empty(&mut rx); say(error, String::new());
            loop {
                let n = s.settings.load();
                if s.quitting() || !on(&n) || pick(&n, &s.devices.load()).is_some_and(|x| x.id != dev.id) { return Ok(()); }
                let to = if monitor { lin(n.monitor_db) } else { 1.0 };
                let queued = p.write(500, &mut scratch, |b| { d.allow(s.meters.gpu_worst.get() - s.meters.gpu_ms.get() - 1.0); d.read(&mut rx, b); for v in b { vol += (to - vol) * 0.002; *v *= vol; } })?;
                if d.gaps != seen { gaps.fetch_add(d.gaps - seen, Relaxed); seen = d.gaps; }
                if !monitor { s.meters.device_ms.ease(queued, 0.02); s.meters.wait_ms.set(d.left_ms.max(0.0)); }
            }
        })();
        if let Err(e) = r { say(error, e.to_string()); empty(&mut rx); thread::sleep(Duration::from_millis(400)); }
    }
}

type Key = (String, PitchModel, Embedder);
fn loader(s: &Shared, paths: &Paths, next: mpsc::Sender<Option<Converter>>, old: mpsc::Receiver<Converter>) {
    let mut have: Option<Key> = None;
    let key = |c: &Settings| (c.voice.clone(), c.pitch_model, c.embedder);
    while !s.quitting() {
        while let Ok(c) = old.try_recv() { let _q = gpu::quiet(); drop(c); }
        let c = s.settings.load_full(); let want = key(&c);
        if s.reload.swap(false, Relaxed) { have = None; }
        if have.as_ref() == Some(&want) {
            let job = s.want_match.lock().take();
            if let Some((id, target)) = job {
                let you: Vec<f32> = s.heard.lock().iter().copied().collect();
                let r = voice::list(paths).into_iter().find(|v| v.id == id).ok_or_else(|| anyhow!("This voice is gone.")).and_then(|v| likeness::settle(paths, &v, c.pitch_model, c.embedder, &you, &target, &c.tune));
                match r { Ok(m) => { *s.matched.lock() = Some((id, m)); *s.matching.lock() = Matching::Off; } Err(e) => *s.matching.lock() = Matching::Failed(e.to_string()) }
            }
            thread::sleep(Duration::from_millis(15)); continue;
        }
        have = Some(want.clone());
        // On a new PC, or after a new graphics card. It starts before there is a voice, because it is the longest wait.
        let pace = Pace::default();
        if let Err(e) = nvidia::fetch(paths, &|a, b| { *s.state.lock() = State::Fetching(a, b, pace.add(a)); !s.quitting() }) { let _ = next.send(None); *s.state.lock() = State::Failed(format!("{e:#}")); continue; }
        let Some(v) = voice::list(paths).into_iter().find(|v| v.id == want.0) else { let _ = next.send(None); *s.state.lock() = State::NoVoice; continue };
        let r = (|| -> Result<Converter> {
            gpu::init(&paths.runtime)?;
            if !is_ready(paths, v.rate, want.1, want.2) { prepare(paths, v.rate, want.1, want.2, &|a, b| *s.state.lock() = State::Preparing(a, b))?; }
            *s.state.lock() = State::Loading;
            let _q = gpu::quiet();
            let mut k = Converter::new(Nets::load(paths, &v, want.1, want.2)?, &v, c.timing)?;
            k.warm(&s.settings.load().tune)?;
            Ok(k)
        })();
        // Someone may have picked another voice in the meantime. Then this one is already out of date.
        if key(&s.settings.load()) != want { have = None; continue; }
        match r { Ok(k) => { let _ = next.send(Some(k)); } Err(e) => { let _ = next.send(None); *s.state.lock() = State::Failed(format!("{e:#}")); } }
    }
}

const RUN_UP: usize = 12; // 20 ms steps of sound before a word that the networks get to hear
struct Eye { fft: Arc<dyn realfft::RealToComplex<f32>>, win: Vec<f32>, past: Vec<f32>, buf: Vec<f32>, spec: Vec<realfft::num_complex::Complex<f32>> }
impl Eye {
    fn new() -> Self { const N: usize = 2_048; let fft = realfft::RealFftPlanner::new().plan_fft_forward(N); Self { win: (0..N).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()).collect(), past: vec![0.0; N], buf: fft.make_input_vec(), spec: fft.make_output_vec(), fft } }
    fn look(&mut self, x: &[f32]) -> [u8; ROWS] {
        let n = self.past.len(); self.past.copy_within(x.len().., 0); self.past[n - x.len()..].copy_from_slice(x);
        for i in 0..n { self.buf[i] = self.past[i] * self.win[i]; }
        let _ = self.fft.process(&mut self.buf, &mut self.spec);
        let bin = |r: f32| row_hz(r / ROWS as f32) * n as f32 / SR as f32;
        std::array::from_fn(|r| {
            let (a, b) = (bin(r as f32), bin(r as f32 + 1.0)); let mid = (a + b) * 0.5; let i = mid as usize; let f = mid - i as f32;
            let mut p = self.spec[i].norm() * (1.0 - f) + self.spec[i + 1].norm() * f;
            for k in a.ceil() as usize..=b as usize { p = p.max(self.spec[k].norm()); }
            // Speech gets quieter towards the top. Evening that out makes the upper harmonics visible.
            ((db(p / n as f32 * 4.0) + 4.0 * (1.0 + r as f32 * 5.0 / ROWS as f32) + 72.0) * 3.9).clamp(0.0, 255.0) as u8
        })
    }
}
pub struct Engine {
    eye: Eye, s: Arc<Shared>, mic: Consumer<f32>, out: Producer<f32>, monitor: Producer<f32>, next: mpsc::Receiver<Option<Converter>>, old: mpsc::Sender<Converter>,
    voice: Option<Converter>, split: Split, around: Around, mine: Vec<f32>, rest: Vec<f32>, input: Input, rack: Rack, down: Down3, x: Vec<f32>, low: Vec<f32>, dry: Vec<f32>, low_past: Vec<f32>, dry_past: Vec<f32>, wet: Vec<f32>, zeros: Vec<f32>,
    speaking: bool, by: f32, quiet: f32, center: f32, worst: f32, awake: usize, tail: Vec<f32>,
}
impl Engine {
    fn new(s: Arc<Shared>, mic: Consumer<f32>, out: Producer<f32>, monitor: Producer<f32>, next: mpsc::Receiver<Option<Converter>>, old: mpsc::Sender<Converter>) -> Self {
        Self { eye: Eye::new(), s, mic, out, monitor, next, old, voice: None, split: Split::new().expect("the separation network is part of the program"), around: Around::Keep, mine: vec![], rest: vec![], input: Input::new(), rack: Rack::new(), down: Down3::default(), x: vec![], low: vec![], dry: vec![], low_past: vec![], dry_past: vec![], wet: vec![], zeros: vec![], speaking: false, by: 0.0, quiet: 0.0, center: 0.0, worst: 0.0, awake: 0, tail: vec![] }
    }
    fn run(mut self) {
        audio::audio_thread();
        while !self.s.quitting() {
            let c = self.s.settings.load_full();
            let n = c.timing.block_ms as usize * 48;
            if let Ok(v) = self.next.try_recv() {
                let ready = v.is_some();
                if ready { let _ = gpu::enter_thread(); }
                if let Some(o) = std::mem::replace(&mut self.voice, v) { let _ = self.old.send(o); }
                self.speaking = false; if ready { *self.s.state.lock() = State::Ready; }
            }
            if self.mic.slots() < n { thread::park_timeout(Duration::from_millis(10)); continue; }
            // After a stall, catch up by dropping what is too old to be useful.
            let behind = self.mic.slots();
            if behind > n * 3 + 7_200 { if let Ok(k) = self.mic.read_chunk(behind - n) { k.commit_all(); } self.s.meters.late.fetch_add(1, Relaxed); }
            self.x.clear(); for _ in 0..n { self.x.push(self.mic.pop().unwrap_or(0.0)); }
            self.block(&c, n);
        }
    }

    /// A whole file through exactly what a microphone goes through, faster than real time and without any device.
    pub fn file(paths: &Paths, c: Settings, sound: &[f32]) -> Result<(Vec<f32>, Vec<(f32, f32)>)> {
        let v = voice::list(paths).into_iter().find(|v| v.id == c.voice || v.name == c.voice).ok_or_else(|| anyhow!("no voice called {}", c.voice))?;
        gpu::init(&paths.runtime)?; prepare(paths, v.rate, c.pitch_model, c.embedder, &|_, _| {})?;
        let mut k = Converter::new(Nets::load(paths, &v, c.pitch_model, c.embedder)?, &v, c.timing)?; k.warm(&c.tune)?;
        let shared = Arc::new(Shared::new(c.clone(), Devices::default())); let ((_, mic), (out, _o), (mon, _m)) = (RingBuffer::new(1), RingBuffer::new(1), RingBuffer::new(1)); let ((_a, next), (old, _b)) = (mpsc::channel(), mpsc::channel());
        let mut e = Engine::new(shared.clone(), mic, out, mon, next, old); e.voice = Some(k); *shared.state.lock() = State::Ready;
        let n = c.timing.block_ms as usize * 48; let lag = Self::lag(&c); let (mut all, mut pitch) = (vec![], vec![]); e.around = c.around;
        for i in (0..sound.len() + lag).step_by(n) { e.x.clear(); e.x.extend((i..i + n).map(|j| sound.get(j).copied().unwrap_or(0.0))); e.block(&c, n); all.extend_from_slice(&e.wet); if e.speaking && let Some(v) = &e.voice { pitch.extend(v.pitches()); } else { pitch.resize(pitch.len() + n / FRAME, (0.0, 0.0)); } if let State::Failed(m) = &*shared.state.lock() { return Err(anyhow!("{m}")); } }
        Ok((all[lag..lag + sound.len()].to_vec(), pitch[(lag / FRAME).min(pitch.len())..].to_vec()))
    }
    /// Samples between the microphone and the finished sound, without waiting for a block to fill.
    fn lag(c: &Settings) -> usize { ((c.timing.look_ms + c.timing.fade_ms + 5.0) * 48.0) as usize + 48 + if c.around == Around::Change { 0 } else { VOICE_LAG } }

    fn block(&mut self, c: &Settings, n: usize) {
        let s = self.s.clone();
        self.zeros.resize(n, 0.0);
        if s.tape_on.load(Relaxed) && let Some(t) = &**s.tape.load() {
            let at = s.tape_at.load(Relaxed);
            for (i, v) in self.x.iter_mut().enumerate() { *v = t.sound.get(at + i).copied().unwrap_or(0.0); }
            if at + n < t.sound.len() { let _ = s.tape_at.compare_exchange(at, at + n, Relaxed, Relaxed); } else { s.tape_at.store(0, Relaxed); if !s.tape_loop.load(Relaxed) { s.tape_on.store(false, Relaxed); } }
        }
        // `x` becomes your voice alone, `mine` stays the microphone as it is, at the same moments.
        let apart = c.around != Around::Change;
        if c.around != self.around { if let Some(v) = &mut self.voice { let t = v.pause(); if self.speaking { self.tail = t; } self.speaking = false; } if !apart || self.around == Around::Change { self.split = Split::new().expect("it loaded before"); } self.around = c.around; }
        self.mine.clear(); self.mine.extend_from_slice(&self.x);
        let mut open = false;
        for (f, m) in self.x.chunks_exact_mut(FRAME).zip(self.mine.chunks_exact_mut(FRAME)) {
            if apart { self.split.run(f); self.split.raw(VOICE_LAG, m); }
            self.input.run(f, c.gain, c.sensitivity); open |= self.input.open;
            if self.input.gain != 1.0 { for v in m { *v = (*v * self.input.gain).clamp(-1.0, 1.0); } }
        }
        s.meters.input.set(db(rms(&self.x))); s.meters.speech.set(self.input.speech); s.meters.talking.store(open, Relaxed);
        self.down.run(&self.x, &mut self.low, &mut self.dry);
        self.low_past.extend_from_slice(&self.low); self.dry_past.extend_from_slice(&self.dry);
        let keep = n + RUN_UP * 960;
        if self.dry_past.len() > keep { let d = self.dry_past.len() - keep; self.dry_past.drain(..d); self.low_past.drain(..d / 3); }
        if open && !c.muted { let mut h = s.heard.lock(); h.extend(&self.mine); let d = h.len().saturating_sub(HEARD); h.drain(..d); }
        if open && !s.tape_on.load(Relaxed) && let Some(r) = &mut *s.reading.lock() && r.len() < 20 * 60 * SR as usize { r.extend(&self.mine); }

        let frames = n / FRAME; let mut marks = [Moment::default(); 32];
        self.wet.clear();
        let mut failed = None;
        if let Some(v) = &mut self.voice {
            if v.timing != c.timing { let t = v.pause(); if self.speaking { self.tail = t; } self.speaking = false; v.timing = c.timing; }
            let mut tune = c.tune;
            if tune.center <= 0.0 { tune.center = if self.center > 0.0 { self.center } else { 160.0 }; }
            if open {
                let (low, dry): (&[f32], &[f32]) = if self.speaking { (&self.low, &self.dry) } else { (&self.low_past, &self.dry_past) };
                match v.step(low, dry, &tune) {
                    Ok(o) => {
                        self.wet.extend_from_slice(o.wet);
                        // A tail left over from before a change of settings ends inside this block.
                        for (w, t) in self.wet.iter_mut().zip(&self.tail) { *w += t; } self.tail.clear();
                        self.rack.run(&mut self.wet, o.dry, o.voiced, &c.fx);
                    }
                    Err(e) => failed = Some(e),
                }
                self.speaking = true;
                let t = v.stats;
                s.meters.gpu_ms.ease(t.total_ms, 0.05); self.worst = (self.worst * 0.998).max(t.total_ms); s.meters.gpu_worst.set(self.worst); s.meters.join.ease(t.join, 0.02);
                s.meters.pitch_in.set(t.pitch_in); s.meters.pitch_out.set(t.pitch_out);
                if t.pitch_in > 0.0 { self.center = if self.center > 0.0 { self.center * (t.pitch_in / self.center).powf(0.004 * frames as f32) } else { t.pitch_in }; s.meters.center.set(self.center); }
                for m in &mut marks[..frames.min(32)] { m.pitch_in = t.pitch_in; m.pitch_out = t.pitch_out; }
            } else {
                if self.speaking { self.tail = v.pause(); self.speaking = false; }
                self.awake += n; if self.awake >= 4_800 { self.awake = 0; if let Err(e) = v.idle() { failed = Some(e); } }
                s.meters.pitch_in.set(0.0); s.meters.pitch_out.set(0.0);
            }
        }
        if let Some(e) = failed { *s.state.lock() = State::Failed(format!("{e:#}")); if let Some(v) = self.voice.take() { let _ = self.old.send(v); } self.speaking = false; self.wet.clear(); }
        if self.wet.is_empty() {
            self.wet.resize(n, 0.0);
            let k = self.tail.len().min(n); self.wet[..k].copy_from_slice(&self.tail[..k]); self.tail.clear();
            if self.voice.is_some() { self.rack.run(&mut self.wet, &self.zeros, &[], &c.fx); }
        }
        s.meters.reduction.set(self.rack.reduction);

        // Your real voice only ever goes out when you ask for it, never because something failed.
        let (by, quiet) = (c.bypass as u8 as f32, c.muted as u8 as f32);
        // Everything around you, held back until your converted voice for the same moment is there. At the fastest setting it is 14 ms late.
        // Without a working voice it stays silent, because a trace of the real you can be left in it.
        self.rest.resize(n, 0.0);
        if c.around == Around::Keep && self.voice.is_some() { self.split.rest(Self::lag(c), &mut self.rest); } else { self.rest.fill(0.0); }
        for ((w, x), r) in self.wet.iter_mut().zip(&self.mine).zip(&self.rest) {
            if *r != 0.0 { *w = (*w + r * self.input.gain).clamp(-1.0, 1.0); }
            self.by += (by - self.by).clamp(-1.0 / 480.0, 1.0 / 480.0); self.quiet += (quiet - self.quiet).clamp(-1.0 / 480.0, 1.0 / 480.0);
            *w = (*w * (1.0 - self.by) + *x * self.by) * (1.0 - self.quiet);
        }
        for v in &self.wet { let _ = self.out.push(*v); let _ = self.monitor.push(*v); }
        if s.recording.load(Relaxed) && let Some(r) = &*s.recorder.lock() { let _ = r.send(self.wet.clone()); }

        let level = db(rms(&self.wet)); s.meters.output.set(level);
        for (i, m) in marks.iter_mut().enumerate().take(frames.min(32)) { m.level_in = db(rms(&self.x[i * FRAME..(i + 1) * FRAME])); m.level_out = db(rms(&self.wet[i * FRAME..(i + 1) * FRAME])); }
        // The picture shows one moment per 20 ms.
        for (i, m) in marks[..frames.min(32)].chunks(2).enumerate() {
            let row = self.eye.look(&self.wet[(i * 960).min(n)..((i + 1) * 960).min(n)]);
            let mut q = s.scope.lock(); q.push_back((Moment { level_in: m[0].level_in.max(m[m.len() - 1].level_in), level_out: m[0].level_out.max(m[m.len() - 1].level_out), talking: open, ..m[0] }, row)); if q.len() > MOMENTS { q.pop_front(); }
        }
    }
}
fn rms(x: &[f32]) -> f32 { (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt() }

#[cfg(test)]
mod tests {
    use super::*;
    /// Without a working voice nothing of the microphone may go out, not even the background, which can hold a trace of you.
    #[test]
    fn no_voice_means_silence() {
        for around in [Around::Keep, Around::Remove, Around::Change] {
            let c = Settings { around, ..Settings::default() }; let n = c.timing.block_ms as usize * 48; let shared = Arc::new(Shared::new(c.clone(), Devices::default()));
            let ((_, mic), (out, _o), (mon, _m)) = (RingBuffer::new(1), RingBuffer::new(1), RingBuffer::new(1)); let ((_a, next), (old, _b)) = (mpsc::channel(), mpsc::channel());
            let mut e = Engine::new(shared, mic, out, mon, next, old); e.around = around;
            for i in 0..100 { e.x.clear(); e.x.extend((i * n..(i + 1) * n).map(|j| (j as f32 * 0.02).sin() * 0.2 + (j as f32 * 0.13).sin() * 0.1)); e.block(&c, n); assert!(e.wet.iter().all(|v| *v == 0.0), "{around:?}, block {i}"); }
        }
    }
}
