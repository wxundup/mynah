//! Downloads, through the curl that comes with Windows. An interrupted download goes on where it stopped.
//!
//! Far from a server one connection can be terribly slow, so big files come over several at once. Each takes a stretch of the
//! file, one that is done helps with the longest stretch left, and one that crawls is replaced.
use crate::setup::end_with_us;
use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use parking_lot::Mutex;
use std::{collections::VecDeque, fs::{self, File, OpenOptions}, io::{BufRead, BufReader, Read, Write}, os::windows::{fs::FileExt, process::CommandExt}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed}, time::{Duration, Instant}};

fn curl() -> Result<Command> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut c = Command::new(PathBuf::from(std::env::var_os("SystemRoot").context("no Windows folder")?).join("System32").join("curl.exe"));
    // Development only: a server on this PC stands in for GitHub.
    let kinds = if cfg!(any(test, feature = "inspect")) { "=https,http" } else { "=https" };
    c.args(["--disable", "--silent", "--location", "--proto", kinds, "--proto-redir", kinds, "--connect-timeout", "15"]).creation_flags(NO_WINDOW).stdin(Stdio::null()).stderr(Stdio::null());
    Ok(c)
}

/// A small file, straight into memory.
pub fn small(url: &str) -> Result<Vec<u8>> {
    let o = curl()?.args(["--fail", "--max-time", "30", "--max-filesize", "1000000"]).arg(url).output()?;
    if !o.status.success() { bail!("GitHub did not answer. Check your internet connection and try again."); }
    Ok(o.stdout)
}

const STEP: u64 = 1 << 20;
const LINES: usize = 8;
/// How long nothing new may arrive before giving up.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 8 } else { 120 });

/// One connection. `turn` counts up with every new one.
#[derive(Default)]
struct Line { curl: Mutex<Option<Child>>, turn: AtomicUsize, bytes: AtomicU64 }
impl Line { fn hang_up(&self) { if let Some(c) = self.curl.lock().as_mut() { let _ = c.kill(); } } }
enum End { Fine, Broken, Refused }

struct Job<'a> { url: &'a str, at: u64, len: u64, file: File, have: Vec<AtomicU64>, taken: Mutex<Vec<bool>>, lines: Vec<Line>, stop: AtomicBool, /// The connection that may go on when the server only sends whole files, counted from 1.
    only: AtomicUsize, /// How far into such a file it got since the last new byte. Going over the same start again is no progress.
    deep: AtomicU64, disk: Mutex<Option<std::io::Error>> }
impl Job<'_> {
    fn size(&self, i: usize) -> u64 { STEP.min(self.len - i as u64 * STEP) }
    fn got(&self, i: usize) -> u64 { self.have[i].load(Relaxed) }
    fn sum(&self) -> u64 { self.have.iter().map(|h| h.load(Relaxed)).sum() }
    /// Where a new connection starts: in the longest stretch nobody works on, or halfway if someone is about to run into it.
    fn claim(&self) -> Option<usize> {
        let mut t = self.taken.lock(); let free = |i: usize| !t[i] && self.got(i) < self.size(i);
        let i = if self.only.load(Relaxed) != 0 { (0..t.len()).find(|&i| free(i))? } else {
            let (mut best, mut i) = ((0, 0), 0);
            while i < t.len() { let from = i; while i < t.len() && free(i) { i += 1; } if i - from > best.1 { best = (from, i - from); } i += 1; }
            if best.1 == 0 { return None; }
            if best.0 > 0 && t[best.0 - 1] { best.0 + best.1 / 2 } else { best.0 }
        };
        t[i] = true; Some(i)
    }
    /// Gives up `i`, and takes the next one if this connection can simply run on into it.
    fn next(&self, i: usize) -> Option<usize> { let mut t = self.taken.lock(); t[i] = false; let n = i + 1; (n < t.len() && !t[n] && self.got(n) == 0).then(|| { t[n] = true; n }) }

    fn work(&self, k: usize) {
        // A bad route is often bad for only one of IPv4 and IPv6, so half start on each.
        let (mut old, mut refused, mut wait) = (k % 2 == 1, 0, 1);
        while !self.stop.load(Relaxed) {
            let only = self.only.load(Relaxed); if only != 0 && only != k + 1 { return; }
            let Some(mut i) = self.claim() else { if self.sum() == self.len { return; } std::thread::sleep(Duration::from_millis(100)); continue; };
            let before = self.lines[k].bytes.load(Relaxed);
            let end = self.connect(k, &mut i, old).unwrap_or(End::Broken); self.taken.lock()[i] = false;
            if self.lines[k].bytes.load(Relaxed) > before { (refused, wait) = (0, 1); }
            match end { End::Fine => continue, End::Broken => {} End::Refused => { refused += 1; if refused == 4 { return; } } }
            old = !old;
            for _ in 0..wait * 10 { if self.stop.load(Relaxed) { return; } std::thread::sleep(Duration::from_millis(100)); }
            wait = (wait * 2).min(8);
        }
    }
    fn connect(&self, k: usize, i: &mut usize, old: bool) -> Result<End> {
        let line = &self.lines[k]; let from = self.at + *i as u64 * STEP + self.got(*i);
        let mut c = curl()?; if old { c.arg("--ipv4"); }
        let mut c = c.args(["--include", "--suppress-connect-headers", "--speed-limit", "1000", "--speed-time", "20", "--range", &format!("{from}-{}", self.at + self.len - 1)]).arg(self.url).stdout(Stdio::piped()).spawn()?;
        end_with_us(&c); let mut out = BufReader::with_capacity(1 << 16, c.stdout.take().context("no output")?);
        line.turn.fetch_add(1, Relaxed); *line.curl.lock() = Some(c); if self.stop.load(Relaxed) { line.hang_up(); }
        let end = self.receive(k, i, from, &mut out); drop(out);
        if let Some(mut c) = line.curl.lock().take() { let _ = c.kill(); let _ = c.wait(); }
        end
    }
    fn receive(&self, k: usize, i: &mut usize, from: u64, out: &mut impl BufRead) -> Result<End> {
        // The headers of the last answer count. Redirects come before it.
        let (status, range) = loop {
            let mut s = String::new(); if out.read_line(&mut s)? == 0 { return Ok(End::Broken); }
            let status: u32 = s.split(' ').nth(1).and_then(|s| s.trim().parse().ok()).unwrap_or(0); let mut range = String::new();
            loop { let mut h = String::new(); if out.read_line(&mut h)? == 0 { return Ok(End::Broken); } if h.trim().is_empty() { break; } if let Some((n, v)) = h.split_once(':') && n.eq_ignore_ascii_case("content-range") { range = v.trim().into(); } }
            if status >= 400 || (200..300).contains(&status) { break (status, range); }
        };
        let line = &self.lines[k]; let mut b = vec![0; 1 << 16];
        match status {
            206 if range.starts_with(&format!("bytes {from}-")) => {}
            // This server ignores ranges. One connection goes on, and lets everything before its part pass by.
            200 => {
                if self.only.compare_exchange(0, k + 1, Relaxed, Relaxed).is_err_and(|o| o != k + 1) { return Ok(End::Fine); }
                let mut skip = from; while skip > 0 { let most = b.len().min(skip as usize); let n = out.read(&mut b[..most])?; if n == 0 { return Ok(End::Broken); } skip -= n as u64; line.bytes.fetch_add(n as u64, Relaxed); self.deep.fetch_max(from - skip, Relaxed); }
            }
            _ => return Ok(End::Refused),
        }
        loop {
            let (have, size) = (self.got(*i), self.size(*i));
            if have == size { match self.next(*i) { Some(n) => { *i = n; continue; } None => return Ok(End::Fine) } }
            let most = b.len().min((size - have) as usize); let n = out.read(&mut b[..most])?; if n == 0 { return Ok(End::Broken); }
            let (mut done, to) = (0, *i as u64 * STEP + have);
            while done < n { match self.file.seek_write(&b[done..n], to + done as u64) { Ok(w) if w > 0 => done += w, r => { *self.disk.lock() = Some(r.err().unwrap_or_else(|| std::io::ErrorKind::WriteZero.into())); self.stop.store(true, Relaxed); return Ok(End::Broken); } } }
            self.have[*i].store(have + n as u64, Relaxed); line.bytes.fetch_add(n as u64, Relaxed);
        }
    }
    /// Replaces the slowest connection if it does far less than the others. `last` is how things stood ten seconds ago.
    fn refresh(&self, last: &mut Vec<(usize, u64)>) {
        let now: Vec<_> = self.lines.iter().map(|l| (l.turn.load(Relaxed), l.bytes.load(Relaxed))).collect();
        let did: Vec<(usize, u64)> = now.iter().zip(last.iter()).enumerate().filter(|(k, (n, l))| n.0 == l.0 && n.0 > 0 && self.lines[*k].curl.lock().is_some()).map(|(k, (n, l))| (k, n.1 - l.1)).collect();
        if let Some(&(k, slow)) = did.iter().min_by_key(|d| d.1) && did.len() > 1 && slow * 4 < did.iter().map(|d| d.1).sum::<u64>() / did.len() as u64 { self.lines[k].hang_up(); }
        *last = now;
    }
}

/// Which parts of an unfinished download are there. Without it, everything in the file is.
fn map(to: &Path) -> PathBuf { let mut p = to.as_os_str().to_owned(); p.push(".map"); p.into() }
fn save(to: &Path, len: u64, have: &[AtomicU64]) -> Result<()> { let (m, new) = (map(to), to.with_extension("map-new")); fs::write(&new, serde_json::to_vec(&(len, have.iter().map(|h| h.load(Relaxed)).collect::<Vec<_>>()))?)?; fs::rename(new, m)?; Ok(()) }

/// Fetches `len` bytes of `url` from byte `at` on. `seen` hears how many there are, and stops everything by returning false.
pub fn get(url: &str, at: u64, len: u64, to: &Path, seen: &dyn Fn(u64) -> bool) -> Result<()> {
    let no = || format!("Mynah cannot write to {}", to.display());
    let file = OpenOptions::new().create(true).write(true).truncate(false).open(to).with_context(no)?;
    let there = file.metadata()?.len(); let steps = len.div_ceil(STEP) as usize; let size = |i: usize| STEP.min(len - i as u64 * STEP);
    let mut have: Vec<u64> = match fs::read(map(to)) {
        Ok(b) => serde_json::from_slice::<(u64, Vec<u64>)>(&b).ok().filter(|(l, h)| *l == len && h.len() == steps && h.iter().enumerate().all(|(i, h)| *h <= size(i) && (*h == 0 || i as u64 * STEP + h <= there))).map(|m| m.1).unwrap_or_default(),
        Err(_) if there <= len => (0..steps).map(|i| there.saturating_sub(i as u64 * STEP).min(size(i))).collect(),
        Err(_) => vec![],
    };
    if have.is_empty() { file.set_len(0)?; have = vec![0; steps]; }
    let j = Job { url, at, len, file, have: have.into_iter().map(AtomicU64::new).collect(), taken: Mutex::new(vec![false; steps]), lines: (0..LINES.min(steps)).map(|_| Line::default()).collect(), stop: false.into(), only: 0.into(), deep: 0.into(), disk: Mutex::new(None) };
    if j.sum() < len {
        save(to, len, &j.have).with_context(no)?;
        let stopped = std::thread::scope(|s| {
            let work: Vec<_> = (0..j.lines.len()).map(|k| { let j = &j; s.spawn(move || j.work(k)) }).collect();
            let (mut moved, mut saved, mut looked, mut all, mut deepest, mut last) = (Instant::now(), Instant::now(), Instant::now(), j.sum(), 0, vec![(0, 0); j.lines.len()]);
            let stopped = loop {
                std::thread::sleep(Duration::from_millis(50));
                let (go, over) = (seen(j.sum()), work.iter().all(|w| w.is_finished()));
                if j.sum() == len || j.disk.lock().is_some() { break false; } if !go { break true; } if over { break false; }
                let (n, deep) = (j.sum(), j.deep.load(Relaxed));
                if n > all { (all, deepest, moved) = (n, 0, Instant::now()); j.deep.store(0, Relaxed); } else if deep > deepest { (deepest, moved) = (deep, Instant::now()); }
                if moved.elapsed() > PATIENCE { break false; }
                if saved.elapsed().as_secs() >= 1 { let _ = save(to, len, &j.have); saved = Instant::now(); }
                if looked.elapsed().as_secs() >= 10 { j.refresh(&mut last); looked = Instant::now(); }
            };
            j.stop.store(true, Relaxed); for l in &j.lines { l.hang_up(); }
            stopped
        });
        if j.sum() < len { let _ = save(to, len, &j.have); }
        if let Some(e) = j.disk.lock().take() { return Err(e).context("The download could not be saved. Is the disk full?"); }
        if stopped { bail!("Stopped."); }
        if j.sum() < len { bail!("The download stopped. Check your internet connection and try again."); }
    }
    let _ = fs::remove_file(map(to));
    Ok(())
}

/// How fast a download has been over the last ten seconds.
#[derive(Default)]
pub struct Pace(Mutex<VecDeque<(Instant, u64)>>);
impl Pace {
    /// Bytes per second, once there is enough to tell.
    pub fn add(&self, n: u64) -> Option<f32> {
        let mut q = self.0.lock(); let now = Instant::now(); if q.back().is_none_or(|b| (now - b.0).as_millis() >= 250) { q.push_back((now, n)); }
        while q.len() > 1 && (now - q[1].0).as_secs() >= 10 { q.pop_front(); }
        let (t, first) = q[0]; let s = (now - t).as_secs_f32(); (s >= 3.0).then(|| n.saturating_sub(first) as f32 / s)
    }
}

pub fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }
/// Copies everything and says which file it was.
pub fn copy(from: &mut dyn Read, to: &mut dyn Write) -> Result<String> {
    let (mut h, mut b) = (Sha256::new(), vec![0; 1 << 20]);
    loop { let n = from.read(&mut b)?; if n == 0 { return Ok(hex(&h.finalize())); } h.update(&b[..n]); to.write_all(&b[..n])?; }
}
pub fn sha256(p: &Path) -> Result<String> { copy(&mut File::open(p)?, &mut std::io::sink()) }

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::TcpListener;
    /// Serves one file to anyone who asks, and hangs up after `most` bytes each time. `pause` slows every 16 KB down, by connection.
    pub(crate) fn server(data: Vec<u8>, most: usize, ranges: bool, pause: fn(usize) -> u64) -> (String, std::sync::Arc<AtomicUsize>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let url = format!("http://{}/file", l.local_addr().unwrap()); let (data, count) = (std::sync::Arc::new(data), std::sync::Arc::new(AtomicUsize::new(0))); let seen = count.clone();
        std::thread::spawn(move || for s in l.incoming() { let (data, n) = (data.clone(), seen.fetch_add(1, Relaxed)); std::thread::spawn(move || {
            let mut s = s.unwrap(); let mut range = None;
            for l in BufReader::new(s.try_clone().unwrap()).lines() { let Ok(l) = l else { return }; if let Some(r) = l.strip_prefix("Range: bytes=") && ranges { let (a, b) = r.split_once('-').unwrap(); range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap() + 1)); } if l.is_empty() { break; } }
            let (a, b) = range.unwrap_or((0, data.len()));
            let head = if range.is_some() { format!("206 Partial Content\r\nContent-Range: bytes {a}-{}/{}", b - 1, data.len()) } else { "200 OK".into() };
            let _ = write!(s, "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b - a);
            for c in data[a..b.min(a.saturating_add(most))].chunks(16_384) { if s.write_all(c).is_err() { return; } std::thread::sleep(Duration::from_millis(pause(n))); }
        }); });
        (url, count)
    }
    pub(crate) fn serve(data: Vec<u8>, most: usize) -> String { server(data, most, true, |_| 0).0 }
    fn bytes(n: u32) -> Vec<u8> { (0..n).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect() }
    struct Temp(PathBuf);
    impl Temp { fn new(n: &str) -> Self { let d = std::env::temp_dir().join(format!("mynah-get-{n}-{}", std::process::id())); let _ = fs::remove_dir_all(&d); fs::create_dir(&d).unwrap(); Self(d) } fn file(&self) -> PathBuf { self.0.join("x.part") } }
    impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn goes_on_where_it_stopped() {
        let (data, d) = (bytes(12_000_000), Temp::new("resume")); let to = d.file(); let (url, _) = server(data.clone(), 2_500_000, true, |_| 5);
        assert!(get(&url, 1_000, 11_000_000, &to, &|n| n < 3_000_000).is_err());
        let first = std::cell::Cell::new(None);
        get(&url, 1_000, 11_000_000, &to, &|n| { if first.get().is_none() { first.set(Some(n)); } true }).unwrap();
        assert!(first.get().unwrap() >= 3_000_000, "started over"); assert!(fs::read(&to).unwrap() == data[1_000..11_001_000]); assert!(!map(&to).exists());
    }
    /// What versions up to 0.2.1 left behind: only the beginning, and no map.
    #[test]
    fn takes_over_an_older_download() {
        let (data, d) = (bytes(5_000_000), Temp::new("older")); let to = d.file(); fs::write(&to, &data[..1_700_000]).unwrap(); let least = AtomicU64::new(u64::MAX);
        get(&serve(data.clone(), usize::MAX), 0, 5_000_000, &to, &|n| { least.fetch_min(n, Relaxed); true }).unwrap();
        assert!(least.load(Relaxed) >= 1_700_000); assert!(fs::read(&to).unwrap() == data);
    }
    #[test]
    fn copes_with_servers_that_ignore_ranges() {
        let (data, d) = (bytes(6_000_000), Temp::new("whole")); let to = d.file(); fs::write(&to, &data[..1_500_000]).unwrap(); let (url, _) = server(data.clone(), usize::MAX, false, |_| 1);
        get(&url, 0, 6_000_000, &to, &|_| true).unwrap(); assert!(fs::read(&to).unwrap() == data);
    }
    #[test]
    fn gives_up_when_only_the_start_comes_again() {
        let (data, d) = (bytes(6_000_000), Temp::new("again")); let to = d.file(); fs::write(&to, &data[..3_000_000]).unwrap(); let t = Instant::now();
        assert!(get(&server(data, 1_000_000, false, |_| 0).0, 0, 6_000_000, &to, &|_| true).is_err()); assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
    }
    /// Every other connection crawls at 80 KB a second, so its first stretch alone would take minutes.
    #[test]
    fn slow_connections_do_not_hold_it_up() {
        let (data, d) = (bytes(60_000_000), Temp::new("slow")); let to = d.file(); let (url, count) = server(data.clone(), usize::MAX, true, |n| if n < 8 && n % 2 == 1 { 200 } else { 20 }); let t = Instant::now();
        get(&url, 0, 60_000_000, &to, &|_| true).unwrap(); assert!(fs::read(&to).unwrap() == data);
        assert!(count.load(Relaxed) > 8, "no slow connection was replaced"); assert!(t.elapsed().as_secs() < 40, "{:?}", t.elapsed());
    }
    #[test]
    fn a_missing_file_fails_soon() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let url = format!("http://{}/file", l.local_addr().unwrap());
        std::thread::spawn(move || for s in l.incoming() { let mut s = s.unwrap(); let _ = s.read(&mut [0; 4096]); let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); });
        let d = Temp::new("404"); let t = Instant::now(); assert!(get(&url, 0, 3_000_000, &d.file(), &|_| true).is_err()); assert!(t.elapsed().as_secs() < 30);
    }
}
