//! Downloads, through the curl that comes with Windows. An interrupted download goes on where it stopped.
use crate::setup::end_with_us;
use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::{fs::{File, OpenOptions}, io::{Read, Seek, SeekFrom, Write}, os::windows::process::CommandExt, path::{Path, PathBuf}, process::{Command, Stdio}, time::Duration};

fn curl() -> Result<Command> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut c = Command::new(PathBuf::from(std::env::var_os("SystemRoot").context("no Windows folder")?).join("System32").join("curl.exe"));
    // Development only: a server on this PC stands in for GitHub.
    let kinds = if cfg!(any(test, feature = "inspect")) { "=https,http" } else { "=https" };
    c.args(["--disable", "--silent", "--fail", "--location", "--proto", kinds, "--proto-redir", kinds, "--connect-timeout", "15"]).creation_flags(NO_WINDOW).stdin(Stdio::null()).stderr(Stdio::null());
    Ok(c)
}

/// A small file, straight into memory.
pub fn small(url: &str) -> Result<Vec<u8>> {
    let o = curl()?.args(["--max-time", "30", "--max-filesize", "1000000"]).arg(url).output()?;
    if !o.status.success() { bail!("GitHub did not answer. Check your internet connection and try again."); }
    Ok(o.stdout)
}

/// Fetches `len` bytes of `url` from byte `at` on. `seen` hears how many there are, and stops everything by returning false.
pub fn get(url: &str, at: u64, len: u64, to: &Path, seen: &dyn Fn(u64) -> bool) -> Result<()> {
    let mut f = OpenOptions::new().create(true).write(true).truncate(false).open(to).with_context(|| format!("Mynah cannot write to {}", to.display()))?;
    let mut have = f.metadata()?.len(); if have > len { f.set_len(0)?; have = 0; }
    f.seek(SeekFrom::Start(have))?;
    let (mut tries, mut b) = (0, vec![0; 1 << 16]);
    while have < len {
        let before = have;
        let mut c = curl()?.args(["--speed-limit", "1000", "--speed-time", "20", "--range", &format!("{}-{}", at + have, at + len - 1)]).arg(url).stdout(Stdio::piped()).spawn()?;
        end_with_us(&c);
        let mut out = c.stdout.take().context("no output")?.take(len - have); let mut go = true; let mut disk = Ok(());
        while go && let Ok(n) = out.read(&mut b) && n > 0 { disk = f.write_all(&b[..n]); if disk.is_err() { break; } have += n as u64; go = seen(have); }
        drop(out); let _ = c.kill(); let _ = c.wait();
        disk.context("The download could not be saved. Is the disk full?")?;
        if !go { bail!("Stopped."); }
        if have == before { tries += 1; if tries == 4 { bail!("The download stopped. Check your internet connection and try again."); } std::thread::sleep(Duration::from_secs(tries)); } else { tries = 0; }
    }
    Ok(())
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
    use std::{io::{BufRead, BufReader}, net::TcpListener};
    /// Serves one file, and hangs up after `most` bytes each time.
    pub(crate) fn serve(data: Vec<u8>, most: usize) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let url = format!("http://{}/file", l.local_addr().unwrap());
        std::thread::spawn(move || for s in l.incoming() {
            let mut s = s.unwrap(); let mut range = None;
            for l in BufReader::new(s.try_clone().unwrap()).lines() { let l = l.unwrap(); if let Some(r) = l.strip_prefix("Range: bytes=") { let (a, b) = r.split_once('-').unwrap(); range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap() + 1)); } if l.is_empty() { break; } }
            let (a, b) = range.unwrap_or((0, data.len()));
            let _ = write!(s, "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", if range.is_some() { "206 Partial Content" } else { "200 OK" }, b - a);
            let _ = s.write_all(&data[a..b.min(a + most)]);
        });
        url
    }
    #[test]
    fn goes_on_where_it_stopped() {
        let data: Vec<u8> = (0..400_000u32).map(|i| (i * 7 / 3) as u8).collect(); let to = std::env::temp_dir().join(format!("mynah-get-{}", std::process::id())); let _ = std::fs::remove_file(&to);
        let url = serve(data.clone(), 90_000);
        assert!(get(&url, 1_000, 300_000, &to, &|n| n < 50_000).is_err());
        let part = std::fs::metadata(&to).unwrap().len(); assert!(part > 0 && part < 300_000);
        get(&url, 1_000, 300_000, &to, &|_| true).unwrap();
        assert!(std::fs::read(&to).unwrap() == data[1_000..301_000]); std::fs::remove_file(&to).unwrap();
    }
}
