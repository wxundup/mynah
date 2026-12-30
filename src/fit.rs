//! Fits a voice to the person speaking. The learning itself is `tools/train.py`; this finds it, starts it and listens to it.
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
#[derive(Deserialize)]
struct Line { stage: String, #[serde(default)] done: f32, #[serde(default)] of: f32, #[serde(default)] kl: f32, #[serde(default)] target_pitch: f32, #[serde(default)] your_pitch: f32 }

/// A running training. Dropping it stops the program.
pub struct Job { pub progress: Arc<Mutex<Progress>>, stop: Arc<AtomicBool>, child: Arc<Mutex<Option<Child>>> }
impl Drop for Job { fn drop(&mut self) { self.cancel(); } }
impl Job { pub fn cancel(&self) { self.stop.store(true, Relaxed); if let Some(c) = &mut *self.child.lock() { let _ = c.kill(); } } }

pub struct Fitted { pub voice: Voice, pub target_pitch: f32, pub your_pitch: f32 }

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

/// Starts training in the background. `done` gets the finished voice, already in the library.
pub fn start(paths: &Paths, tools: Tools, from: &Voice, name: String, target: &Path, done: impl FnOnce(Result<Fitted>) + Send + 'static) -> Result<Job> {
    let you = recordings(paths); if you.is_empty() { bail!("Read a few sentences first."); }
    if !from.source.exists() { bail!("The original file of this voice is gone. Add the voice again from its .pth file, then fit it."); }
    let work = paths.data.join("fit"); fs::create_dir_all(&work)?; let out = work.join("fitted.pth"); let _ = fs::remove_file(&out);
    let log = fs::File::create(work.join("log.txt"))?;
    let mut c = Command::new(&tools.python);
    if let Some(dir) = tools.script.parent() && dir.join("rvc/lib").is_dir() {
        c.env("APPLIO_DIR", dir).env_remove("PYTHONHOME").env_remove("PYTHONPATH");
    }
    c.arg("-u").arg(&tools.script).arg("--voice").arg(&from.source).arg("--target").arg(target).arg("--out").arg(&out).arg("--you").args(&you);
    c.current_dir(tools.script.parent().context("no folder")?).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(log).creation_flags(0x0800_0000 | 0x0000_4000); // no console, below normal priority
    let mut child = c.spawn().context("The training program did not start.")?;
    let read = BufReader::new(child.stdout.take().context("no output")?);
    let job = Job { progress: Default::default(), stop: Default::default(), child: Arc::new(Mutex::new(Some(child))) };
    let (progress, stop, child, paths, from) = (job.progress.clone(), job.stop.clone(), job.child.clone(), paths.clone(), from.clone());
    std::thread::spawn(move || {
        let (mut target_pitch, mut your_pitch) = (0.0, 0.0);
        for l in read.lines().map_while(Result::ok) {
            let Ok(l) = serde_json::from_str::<Line>(&l) else { continue };
            if l.target_pitch > 0.0 { target_pitch = l.target_pitch; } if l.your_pitch > 0.0 { your_pitch = l.your_pitch; }
            let mut p = progress.lock(); p.stage = l.stage; p.part = l.done / l.of.max(1e-6); if l.kl > 0.0 { p.error = l.kl; p.curve.push(l.kl); }
        }
        let ok = child.lock().as_mut().and_then(|c| c.wait().ok()).is_some_and(|s| s.success());
        let r = (|| -> Result<Fitted> {
            if stop.load(Relaxed) { bail!("Stopped."); }
            if !ok || !out.exists() { let log = fs::read_to_string(work.join("log.txt")).unwrap_or_default(); let last = log.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim(); bail!("Training stopped: {last}"); }
            progress.lock().stage = "Adding the voice".into();
            let mut v = voice::import(&paths, &out, None, Some(&name))?;
            // The lookup table of the original still fits, because it describes the same recordings.
            let table = from.load_index()?; if !table.is_empty() { fs::write(v.dir.join("index.bin"), bytemuck::cast_slice(&table))?; v.rows = table.len() / index::WIDTH; }
            v.source = from.source.clone(); v.save()?; let _ = fs::remove_file(&out);
            Ok(Fitted { voice: v, target_pitch, your_pitch })
        })();
        // Whoever stopped it has moved on, and may already be running the next one.
        if stop.load(Relaxed) { if let Ok(f) = r { let _ = fs::remove_dir_all(&f.voice.dir); } return; }
        done(r);
    });
    Ok(job)
}
