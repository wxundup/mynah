//! Installs VB-CABLE for people who do not have it. Its licence does not let other programs carry it inside their own
//! setup, so it comes straight from VB-Audio when someone asks for it, and VB-Audio's own installer does the work.
use crate::audio;
use anyhow::{Context, Result, anyhow, bail};
use std::{ffi::c_void, fs::{self, File, OpenOptions}, io::Read, os::windows::{fs::OpenOptionsExt, process::CommandExt}, path::{Path, PathBuf}, process::Command, time::Duration};
use windows::{Win32::{
    Foundation::{CloseHandle, ERROR_CANCELLED, ERROR_SUCCESS, HWND},
    Security::{Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW}, WinTrust::*},
    System::{Registry::{HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW}, Threading::{INFINITE, WaitForSingleObject}},
    UI::{Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW}, WindowsAndMessaging::{GetForegroundWindow, SW_SHOWNORMAL}},
}, core::{HSTRING, PCWSTR, w}};

const PACK: &str = "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip";
const SETUP: &str = "VBCABLE_Setup_x64.exe";
/// Vincent Burel is VB-Audio, and signs its programs under his own name.
const AUTHOR: &str = "BUREL VINCENT";
const LIMIT: u64 = 40 << 20;

#[derive(Debug, PartialEq)]
pub enum Outcome { Ready { took_over: bool }, Restart, Nothing }

/// The driver is on this PC, even if Windows does not offer the device yet.
pub fn driver() -> bool {
    if let Some(v) = pretend() { return v == "driver"; }
    let mut k = HKEY::default();
    unsafe { let there = RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!("SYSTEM\\CurrentControlSet\\Services\\VBAudioVACMME"), None, KEY_READ, &mut k) == ERROR_SUCCESS; if there { let _ = RegCloseKey(k); } there }
}
/// What to tell someone whose voice has nowhere to go.
pub fn missing() -> &'static str {
    if driver() { "VB-CABLE is installed but not available. Restart your PC, or turn on CABLE Input in Windows sound settings." } else { "VB-CABLE is not installed. Other apps hear Mynah through it." }
}
/// Development only: acts as if this PC had no cable, and never starts the installer.
pub(crate) fn pretend() -> Option<String> { if cfg!(feature = "inspect") { std::env::var("MYNAH_NO_CABLE").ok() } else { None } }

/// Downloads the installer, checks it, and stays until the person has finished with it.
pub fn install() -> Result<Outcome> {
    let dir = std::env::temp_dir().join(format!("mynah-cable-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir); fs::create_dir(&dir).context("No room to download VB-CABLE")?;
    let r = fetch(&dir).and_then(|setup| {
        // Held open so nothing can swap the file between the check and the start.
        let _hold = hold(&setup)?; check(&setup)?; run(&setup)
    });
    let _ = fs::remove_dir_all(&dir);
    r?;
    // Windows needs a moment to show a new device.
    for _ in 0..16 {
        if let Some(c) = audio::list()?.cable() { return Ok(Outcome::Ready { took_over: c.default }); }
        std::thread::sleep(Duration::from_millis(500));
    }
    Ok(if driver() { Outcome::Restart } else { Outcome::Nothing })
}

fn fetch(dir: &Path) -> Result<PathBuf> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let zip = dir.join("cable.zip"); let curl = PathBuf::from(std::env::var_os("SystemRoot").context("no Windows folder")?).join("System32").join("curl.exe");
    let done = Command::new(curl).args(["--disable", "--silent", "--fail", "--location", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "15", "--max-time", "120", "--retry", "2", "--max-filesize", &LIMIT.to_string(), "--output"]).arg(&zip).arg(PACK).creation_flags(NO_WINDOW).status()?;
    if !done.success() { bail!("VB-CABLE could not be downloaded. Check your internet connection and try again."); }
    unpack(&zip, dir).map_err(|e| anyhow!("The VB-CABLE download is damaged ({e}). Try again."))?;
    let setup = dir.join(SETUP); if !setup.exists() { bail!("The VB-CABLE download has no installer in it."); }
    Ok(setup)
}
fn unpack(zip: &Path, dir: &Path) -> Result<()> {
    let mut z = zip::ZipArchive::new(File::open(zip)?)?; let mut room = LIMIT;
    for i in 0..z.len() {
        let f = z.by_index(i)?; if f.is_dir() { continue; }
        let name = f.enclosed_name().context("odd file name")?; let to = dir.join(name.file_name().context("odd file name")?);
        let mut out = OpenOptions::new().write(true).create_new(true).open(to)?;
        let n = std::io::copy(&mut f.take(room + 1), &mut out)?; if n > room { bail!("too big"); } room -= n;
    }
    Ok(())
}

fn hold(p: &Path) -> Result<File> { const SHARE_READ: u32 = 1; Ok(OpenOptions::new().read(true).share_mode(SHARE_READ).open(p)?) }
fn check(setup: &Path) -> Result<()> {
    match signer(setup) { Some(n) if n.starts_with(AUTHOR) => Ok(()), _ => bail!("The downloaded installer is not signed by VB-Audio, so Mynah did not open it.") }
}
/// Who signed this program, if Windows trusts the signature and the file is unchanged since.
fn signer(p: &Path) -> Option<String> { unsafe {
    let path = HSTRING::from(p);
    let mut file = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(path.as_ptr()), ..Default::default() };
    let mut d = WINTRUST_DATA { cbStruct: size_of::<WINTRUST_DATA>() as u32, dwUIChoice: WTD_UI_NONE, fdwRevocationChecks: WTD_REVOKE_NONE, dwUnionChoice: WTD_CHOICE_FILE, Anonymous: WINTRUST_DATA_0 { pFile: &mut file }, dwStateAction: WTD_STATEACTION_VERIFY, ..Default::default() };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2; let none = HWND(-1isize as *mut c_void);
    let good = WinVerifyTrust(none, &mut action, &mut d as *mut _ as *mut c_void) == 0;
    let name = (|| {
        if !good { return None; }
        let s = WTHelperGetProvSignerFromChain(WTHelperProvDataFromStateData(d.hWVTStateData), 0, false, 0); if s.is_null() { return None; }
        let c = WTHelperGetProvCertFromChain(s, 0); if c.is_null() { return None; }
        let mut b = [0u16; 256]; let n = CertGetNameStringW((*c).pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut b)) as usize;
        Some(String::from_utf16_lossy(&b[..n.saturating_sub(1)]))
    })();
    d.dwStateAction = WTD_STATEACTION_CLOSE; WinVerifyTrust(none, &mut action, &mut d as *mut _ as *mut c_void);
    name
} }

/// Drivers need an administrator, so Windows asks for permission first.
fn run(setup: &Path) -> Result<()> {
    if let Some(v) = pretend() { std::thread::sleep(Duration::from_secs(3)); if v == "declined" { bail!(DECLINED); } return Ok(()); }
    audio::com();
    let (file, dir) = (HSTRING::from(setup), HSTRING::from(setup.parent().unwrap_or(setup)));
    unsafe {
        let mut e = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC, hwnd: GetForegroundWindow(), lpVerb: w!("runas"), lpFile: PCWSTR(file.as_ptr()), lpDirectory: PCWSTR(dir.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        if let Err(x) = ShellExecuteExW(&mut e) { if x.code() == ERROR_CANCELLED.to_hresult() { bail!(DECLINED); } bail!("The VB-CABLE installer did not start: {}", x.message()); }
        if !e.hProcess.is_invalid() { WaitForSingleObject(e.hProcess, INFINITE); let _ = CloseHandle(e.hProcess); }
    }
    Ok(())
}
const DECLINED: &str = "VB-CABLE was not installed, because Windows did not get your permission.";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_vb_audio_gets_through() {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        assert!(signer(&windows.join("explorer.exe")).unwrap().contains("Microsoft"));
        assert!(check(&windows.join("explorer.exe")).is_err());
        assert_eq!(signer(&std::env::current_exe().unwrap()), None);
    }
    /// Needs the internet: `cargo test -- --ignored`. Downloads and checks the installer, but never starts it.
    #[test] #[ignore]
    fn real_download() {
        let dir = std::env::temp_dir().join(format!("mynah-cable-test-{}", std::process::id())); fs::create_dir(&dir).unwrap();
        let setup = fetch(&dir).unwrap(); check(&setup).unwrap();
        let held = hold(&setup).unwrap(); assert!(OpenOptions::new().write(true).open(&setup).is_err()); check(&setup).unwrap(); drop(held);
        let mut b = vec![]; File::open(&setup).unwrap().read_to_end(&mut b).unwrap(); let n = b.len() / 2; b[n] ^= 1; fs::write(&setup, b).unwrap();
        assert!(check(&setup).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
