//! Fits a voice to the person speaking, or makes a new one. The learning itself is `tools/train.py` and `tools/make.py`; this starts them and listens to them.
use crate::{index, setup::Paths, voice::{self, Voice}};
use anyhow::{Context, Result, bail};
use parking_lot::Mutex;
use serde::Deserialize;
use std::{fs, io::{BufRead, BufReader}, os::windows::process::CommandExt, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}}};

/// Where the training program and its Python live. They are far bigger than Mynah, so they are not part of the packaged app.
#[derive(Clone, Debug)]
pub struct Tools { pub python: PathBuf, pub script: PathBuf }
impl Tools {
    pub fn find() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        exe.ancestors().map(|d| d.join("tools")).map(|d| Self { python: d.join(".venv/Scripts/python.exe"), script: d.join("train.py") }).find(|t| t.python.exists() && t.script.exists())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress { pub stage: String, pub part: f32, pub error: f32, pub curve: Vec<f32> }
#[derive(Deserialize, Default)]
#[serde(default)]
struct Line { stage: String, done: f32, of: f32, kl: f32, /// How far the sound is from the real recordings, when a voice is made.
    gap: f32, target_pitch: f32, your_pitch: f32, target_lively: f32, seconds: f32, clips: Vec<Clip> }
/// What was found in one recording. An empty note means nothing is wrong with it.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Clip { pub file: String, pub seconds: f32, pub note: String, pub used: bool }

/// A running training. Dropping it stops the program.
pub struct Job { pub progress: Arc<Mutex<Progress>>, stop: Arc<AtomicBool>, child: Arc<Mutex<Option<Child>>> }
impl Drop for Job { fn drop(&mut self) { self.cancel(); } }
impl Job { pub fn cancel(&self) { self.stop.store(true, Relaxed); if let Some(c) = &mut *self.child.lock() { let _ = c.kill(); } } }

pub struct Fitted { pub voice: Voice, pub target_pitch: f32, pub your_pitch: f32, pub target_lively: f32 }

/// Recordings of you, newest last.
pub fn recordings(paths: &Paths) -> Vec<PathBuf> {
    let mut v: Vec<_> = fs::read_dir(paths.data.join("you")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "wav")).collect(); v.sort(); v
}
pub fn seconds(files: &[PathBuf]) -> f32 { files.iter().filter_map(|f| hound::WavReader::open(f).ok()).map(|r| r.duration() as f32 / r.spec().sample_rate as f32).sum() }
pub fn keep(paths: &Paths, x: &[f32]) -> Result<()> {
    let d = paths.data.join("you"); fs::create_dir_all(&d)?;
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs());
    crate::wav::write(&d.join(format!("{at}.wav")), x)
}
/// How much sound a folder holds: the number of files a person would count, and minutes where that is quick to know.
pub fn survey(dir: &Path) -> (usize, f32) {
    fn walk(d: &Path, depth: usize, n: &mut usize, s: &mut f32) {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path(); if p.is_dir() { if depth < 4 { walk(&p, depth + 1, n, s); } continue; }
            let x = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            if ["wav", "flac", "mp3"].contains(&x.as_str()) { *n += 1; if x == "wav" && let Ok(r) = hound::WavReader::open(&p) { *s += r.duration() as f32 / r.spec().sample_rate as f32; } }
        }
    }
    let (mut n, mut s) = (0, 0.0); walk(dir, 0, &mut n, &mut s); (n, s / 60.0)
}

/// A training program with everything it needs to run unseen and out of the way.
fn program(tools: &Tools, script: &Path, log: &Path) -> Result<Command> {
    let dir = script.parent().context("no folder")?; let mut c = Command::new(&tools.python);
    if dir.join("rvc/lib").is_dir() { c.env("APPLIO_DIR", dir).env_remove("PYTHONHOME").env_remove("PYTHONPATH"); }
    c.env("PYTHONUTF8", "1").arg("-u").arg(script).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(fs::File::create(log)?).creation_flags(0x0800_0000 | 0x0000_4000); // no console, below normal priority
    Ok(c)
}
fn why(log: &Path) -> String { fs::read_to_string(log).unwrap_or_default().lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().into() }

/// Starts it and follows what it prints. `add` puts the finished file into the library, and `done` gets the result.
fn run(mut c: Command, work: PathBuf, out: PathBuf, add: impl FnOnce() -> Result<Voice> + Send + 'static, done: impl FnOnce(Result<Fitted>) + Send + 'static) -> Result<Job> {
    let mut child = c.spawn().context("The training program did not start.")?; crate::setup::end_with_us(&child);
    let read = BufReader::new(child.stdout.take().context("no output")?);
    let job = Job { progress: Default::default(), stop: Default::default(), child: Arc::new(Mutex::new(Some(child))) };
    let (progress, stop, child) = (job.progress.clone(), job.stop.clone(), job.child.clone());
    std::thread::spawn(move || {
        let (mut target_pitch, mut your_pitch, mut target_lively) = (0.0, 0.0, 0.0);
        for l in read.lines().map_while(Result::ok) {
            let Ok(l) = serde_json::from_str::<Line>(&l) else { continue };
            if l.target_pitch > 0.0 { target_pitch = l.target_pitch; } if l.your_pitch > 0.0 { your_pitch = l.your_pitch; } if l.target_lively > 0.0 { target_lively = l.target_lively; }
            let e = if l.gap > 0.0 { l.gap } else { l.kl }; let mut p = progress.lock(); p.stage = l.stage; p.part = l.done / l.of.max(1e-6); if e > 0.0 { p.error = e; p.curve.push(e); }
        }
        let ok = loop { match child.lock().as_mut().map(|c| c.try_wait()) { Some(Ok(None)) => {} Some(Ok(Some(s))) => break s.success(), _ => break false } std::thread::sleep(std::time::Duration::from_millis(30)); };
        let r = (|| -> Result<Fitted> {
            if stop.load(Relaxed) { bail!("Stopped."); }
            if !ok || !out.exists() { bail!("Training stopped: {}", why(&work.join("log.txt"))); }
            progress.lock().stage = "Adding the voice".into(); let voice = add()?; let _ = fs::remove_file(&out); Ok(Fitted { voice, target_pitch, your_pitch, target_lively })
        })();
        // Whoever stopped it has moved on, and may already be running the next one.
        if stop.load(Relaxed) { if let Ok(f) = r { let _ = fs::remove_dir_all(&f.voice.dir); } return; }
        done(r);
    });
    Ok(job)
}

/// Fits a voice to you in the background. `done` gets the finished voice, already in the library.
pub fn start(paths: &Paths, tools: Tools, from: &Voice, name: String, target: &Path, done: impl FnOnce(Result<Fitted>) + Send + 'static) -> Result<Job> {
    let you = recordings(paths); if you.is_empty() { bail!("Read a few sentences first."); }
    if !from.source.exists() { bail!("The original file of this voice is gone. Add the voice again from its .pth file, then fit it."); }
    let work = paths.data.join("fit"); fs::create_dir_all(&work)?; let out = work.join("fitted.pth"); let _ = fs::remove_file(&out);
    let mut c = program(&tools, &tools.script, &work.join("log.txt"))?;
    c.arg("--voice").arg(&from.source).arg("--target").arg(target).arg("--out").arg(&out).arg("--you").args(&you);
    let (paths, from, file) = (paths.clone(), from.clone(), out.clone());
    run(c, work, out, move || {
        let mut v = voice::import(&paths, &file, None, Some(&name))?;
        // The lookup table of the original still fits, because it describes the same recordings.
        let table = from.load_index()?; if !table.is_empty() { fs::write(v.dir.join("index.bin"), bytemuck::cast_slice(&table))?; v.rows = table.len() / index::WIDTH; }
        v.source = from.source.clone(); v.save()?; Ok(v)
    }, done)
}

/// Listens to clips before a voice is made from them: the seconds of speech that can be used, and what each clip is like.
pub fn check(paths: &Paths, tools: &Tools, clips: &[PathBuf]) -> Result<(f32, Vec<Clip>)> {
    let work = paths.data.join("fit"); fs::create_dir_all(&work)?; 
    // Adding clips while the last ones are still being heard starts a second check, so each has files of its own.
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0); let n = N.fetch_add(1, Relaxed);
    let (log, list) = (work.join(format!("check-{n}.txt")), work.join(format!("check-{n}.json"))); fs::write(&list, serde_json::to_vec(clips)?)?;
    let child = program(tools, &tools.script.with_file_name("make.py"), &log)?.arg("--check").arg("--list").arg(&list).spawn().context("The training tools did not start.")?; crate::setup::end_with_us(&child);
    let o = child.wait_with_output()?; let said = why(&log); let _ = (fs::remove_file(&log), fs::remove_file(&list));
    String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| serde_json::from_str::<Line>(l).ok()).find(|l| l.stage == "Checked").map(|l| (l.seconds, l.clips)).with_context(|| format!("The clips could not be checked: {said}"))
}

/// Makes a voice from clips of one person, in the background. Your own recordings help it to understand you, if there are any.
pub fn make(paths: &Paths, tools: &Tools, name: String, clips: &[PathBuf], minutes: f32, done: impl FnOnce(Result<Fitted>) + Send + 'static) -> Result<Job> {
    let dir = tools.script.parent().context("no folder")?; let work = paths.data.join("fit"); fs::create_dir_all(&work)?; let out = work.join("made.pth"); let _ = (fs::remove_file(&out), fs::remove_file(finish(paths)));
    let list = work.join("clips.json"); fs::write(&list, serde_json::to_vec(clips)?)?; let you = recordings(paths);
    let mut c = program(tools, &dir.join("make.py"), &work.join("log.txt"))?;
    c.arg("--list").arg(&list).arg("--people").arg(dir.join(crate::training::PEOPLE)).arg("--out").arg(&out).arg("--minutes").arg(minutes.to_string()).arg("--finish").arg(finish(paths)); if !you.is_empty() { c.arg("--you").args(you); }
    let (paths, file) = (paths.clone(), out.clone());
    run(c, work, out, move || {
        let ix = file.with_extension("index"); let mut v = voice::import(&paths, &file, Some(&ix), Some(&name))?;
        // The files themselves stay with the voice, for fitting it later or using it somewhere else.
        for (from, ext) in [(&ix, "index"), (&file, "pth")] { let to = v.dir.join(format!("voice.{ext}")); fs::rename(from, &to)?; if ext == "pth" { v.source = std::path::absolute(to)?; } }
        v.save()?; Ok(v)
    }, done)
}
/// While this file is there, a voice that is being made ends early and keeps what it has learned.
pub fn finish(paths: &Paths) -> PathBuf { paths.data.join("fit/finish") }
