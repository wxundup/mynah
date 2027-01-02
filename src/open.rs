//! Voices that come from outside Mynah: opened in File Explorer, or just downloaded in a browser.
use crate::{pth::Checkpoint, setup::Paths};
use anyhow::Result;
use std::{collections::HashMap, fs, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs()) }

/// The files someone started Mynah with.
pub fn asked() -> Vec<PathBuf> { std::env::args_os().skip(1).map(PathBuf::from).filter(|p| p.is_file()).filter_map(|p| std::path::absolute(p).ok()).collect() }

/// A second copy leaves the files here for the one that is already open. Without a file, it only asks for the window.
pub fn hand_over(paths: &Paths, files: &[PathBuf]) -> Result<()> {
    let d = paths.data.join("open"); fs::create_dir_all(&d)?;
    let name = format!("{}-{}", SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(), std::process::id());
    crate::voice::write(&d.join(name + ".json"), &serde_json::to_vec(files)?)?;
    // Windows only lets the program a person just started come to the front, unless that one passes it on.
    unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows::Win32::UI::WindowsAndMessaging::ASFW_ANY); }
    Ok(())
}
/// What other copies left here. Nothing at all, or a list that can be empty.
pub fn handed(paths: &Paths) -> Option<Vec<PathBuf>> {
    let mut all: Vec<_> = fs::read_dir(paths.data.join("open")).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect(); all.sort(); let mut out = None;
    for p in all { let files: Vec<PathBuf> = fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(); let _ = fs::remove_file(&p); out.get_or_insert_with(Vec::new).extend(files); }
    out
}

pub fn downloads() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("MYNAH_DOWNLOADS") { return Some(p.into()); }
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath}};
    unsafe { let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s.map(PathBuf::from) }
}

/// Whether this file is an RVC voice, or a zip with one in it. Training checkpoints and other PyTorch files are not.
pub fn is_voice(p: &Path) -> bool {
    match kind(p) {
        "pth" => Checkpoint::open(p).is_ok_and(|c| c.root.get("weight").is_some() && c.root.get("config").is_some()),
        "zip" => fs::File::open(p).ok().and_then(|f| zip::ZipArchive::new(f).ok()).is_some_and(|z| z.file_names().filter_map(|n| n.ok()).any(|n| n.to_lowercase().ends_with(".pth"))),
        _ => false,
    }
}
fn kind(p: &Path) -> &'static str { let x = p.extension().unwrap_or_default().to_string_lossy().to_lowercase(); ["pth", "zip", "index"].into_iter().find(|k| *k == x).unwrap_or("") }

/// Keeps an eye on the downloads folder. It reads names, sizes and dates, and only opens files that could be voices.
pub struct Watch { dir: PathBuf, since: u64, seen: HashMap<PathBuf, ((u64, Option<SystemTime>), bool)> }
impl Watch {
    pub fn new(dir: PathBuf, since: u64) -> Self { Self { dir, since, seen: HashMap::new() } }
    /// Voices and index files that arrived since the last look and are complete.
    pub fn look(&mut self) -> Vec<PathBuf> {
        let mut out = vec![];
        for e in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let p = e.path(); if kind(&p).is_empty() { continue; } let Ok(m) = e.metadata() else { continue };
            // Unpacking a zip keeps the old date of a file, but not the day it was created here.
            let at = [m.created(), m.modified()].into_iter().flatten().filter_map(|t| t.duration_since(UNIX_EPOCH).ok()).map(|t| t.as_secs()).max().unwrap_or(0);
            if at < self.since || !m.is_file() { continue; }
            let is = (m.len(), m.modified().ok()); let was = self.seen.insert(p.clone(), (is, false));
            // Some browsers make the file first and fill it later, so it has to stay the same for one round.
            match was { Some((n, true)) if n == is => { self.seen.insert(p, (n, true)); } Some((n, false)) if n == is && m.len() > 1000 => { if kind(&p) == "index" || is_voice(&p) { out.push(p.clone()); } self.seen.insert(p, (n, true)); } _ => {} }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn room(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("mynah-{n}-{}", std::process::id())); let _ = fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap(); d }
    fn zip(p: &Path, inside: &str) { use std::io::Write; let mut z = zip::ZipWriter::new(fs::File::create(p).unwrap()); z.start_file(inside, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap(); z.write_all(&[7; 2000]).unwrap(); z.finish().unwrap(); }

    #[test]
    fn a_download_is_noticed_once_and_only_when_complete() {
        let d = room("down"); let mut w = Watch::new(d.clone(), now() - 5); let p = d.join("Anna.zip");
        fs::write(&p, []).unwrap(); assert!(w.look().is_empty() && w.look().is_empty());
        zip(&p, "Anna/Anna.pth"); assert!(w.look().is_empty()); assert_eq!(w.look(), [p]); assert!(w.look().is_empty());
        // A download that stood still for a moment is looked at again once it goes on.
        let q = d.join("Ben.zip"); fs::write(&q, [1; 3000]).unwrap(); assert!(w.look().is_empty() && w.look().is_empty()); zip(&q, "Ben.pth"); assert!(w.look().is_empty()); assert_eq!(w.look(), [q.clone()]);
        // Another voice under the same name can have the same size.
        std::thread::sleep(std::time::Duration::from_millis(30)); zip(&q, "Bob.pth"); assert!(w.look().is_empty()); assert_eq!(w.look(), [q]);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn other_downloads_are_left_alone() {
        let d = room("other"); zip(&d.join("holiday.zip"), "beach.jpg"); zip(&d.join("network.pth"), "archive/data.pkl"); fs::write(d.join("notes.txt"), [1; 5000]).unwrap();
        let mut w = Watch::new(d.clone(), now() - 5); assert!(w.look().is_empty() && w.look().is_empty());
        zip(&d.join("old.zip"), "old.pth"); let mut w = Watch::new(d.clone(), now() + 60); assert!(w.look().is_empty() && w.look().is_empty());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn files_reach_the_open_window_once() {
        let d = room("hand"); let p = Paths { models: d.clone(), runtime: d.clone(), data: d.clone() };
        assert!(handed(&p).is_none()); hand_over(&p, &[]).unwrap(); assert_eq!(handed(&p), Some(vec![]));
        let f = PathBuf::from("C:/Stimmen/Jürgen ü.pth"); hand_over(&p, std::slice::from_ref(&f)).unwrap(); assert_eq!(handed(&p), Some(vec![f])); assert!(handed(&p).is_none());
        fs::remove_dir_all(d).unwrap();
    }
}
