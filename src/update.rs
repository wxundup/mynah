//! Newer versions of Mynah. GitHub keeps them; only what was signed with the project's own key gets installed.
use crate::{fetch, setup::{MODELS, Paths}};
use anyhow::{Context, Result, anyhow, bail};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::{fs, path::{Path, PathBuf}, process::Command};

pub const NOW: &str = env!("CARGO_PKG_VERSION");
pub const PAGE: &str = "https://github.com/wxundup/mynah/releases/latest";
const NEWEST: &str = "https://github.com/wxundup/mynah/releases/latest/download/update.json";
/// The other half is on the developer's PC. `mynah-cli key` made both.
const KEY: [u8; 32] = *include_bytes!("../assets/update.pub");

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Setup { pub url: String, pub size: u64, pub sha256: String }
/// What a release says about itself. `small` lacks the networks, which rarely change and are nearly all of the size.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Offer { pub version: String, pub notes: Vec<String>, pub models: String, pub small: Setup, pub full: Setup }
#[derive(Serialize, Deserialize)]
struct Letter { offer: String, signature: String }

/// Asks GitHub. `None` means this is the newest.
pub fn check() -> Result<Option<Offer>> {
    let test = if cfg!(feature = "inspect") { std::env::var("MYNAH_NEWEST").ok() } else { None };
    let o = open(&fetch::small(test.as_deref().unwrap_or(NEWEST))?, &KEY)?;
    Ok(newer(&o.version, NOW).then_some(o))
}
fn open(b: &[u8], key: &[u8; 32]) -> Result<Offer> {
    let l: Letter = serde_json::from_slice(b).context("GitHub sent something Mynah cannot read")?;
    let s: Vec<u8> = (0..l.signature.len() / 2).filter_map(|i| u8::from_str_radix(l.signature.get(2 * i..2 * i + 2)?, 16).ok()).collect();
    let good = Signature::from_slice(&s).is_ok_and(|s| VerifyingKey::from_bytes(key).is_ok_and(|k| k.verify_strict(l.offer.as_bytes(), &s).is_ok()));
    if !good { bail!("The update was not made by Mynah's developer, so it was left alone."); }
    Ok(serde_json::from_str(&l.offer)?)
}
fn newer(a: &str, b: &str) -> bool { let n = |v: &str| -> Option<Vec<u32>> { let v: Vec<u32> = v.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?; (v.len() == 3).then_some(v) }; matches!((n(a), n(b)), (Some(a), Some(b)) if a > b) }

/// The setup put this copy here, so a newer one can replace it. Copies built from the source are replaced by building again.
pub fn installed() -> bool { std::env::current_exe().is_ok_and(|e| e.with_file_name("unins000.exe").exists()) }
impl Offer { pub fn setup(&self) -> &Setup { if self.models == MODELS { &self.small } else { &self.full } } }

/// Downloads the setup and makes sure it is the one that was announced.
pub fn fetch(paths: &Paths, o: &Offer, seen: &dyn Fn(u64) -> bool) -> Result<PathBuf> {
    let (d, s) = (paths.data.join("update"), o.setup()); fs::create_dir_all(&d)?;
    // The hash in the name keeps a half finished download of another version from being continued.
    let (part, exe) = (d.join(format!("{}.part", s.sha256.get(..16).context("odd update")?)), d.join("Mynah-Update.exe"));
    fetch::get(&s.url, 0, s.size, &part, seen)?;
    if fetch::sha256(&part)? != s.sha256 { let _ = fs::remove_file(&part); bail!("The update was damaged on the way. Try again."); }
    fs::rename(&part, &exe)?; Ok(exe)
}
/// Starts the setup, which waits for Mynah to close, replaces it and opens it again.
pub fn start(setup: &Path) -> Result<()> { Command::new(setup).args(["/SILENT", "/SP-", "/NORESTART", "/UPDATE"]).spawn().map_err(|e| anyhow!("Windows did not let the update start: {e}"))?; Ok(()) }
/// After an update its setup is of no more use.
pub fn tidy(paths: &Paths) { let _ = fs::remove_dir_all(paths.data.join("update")); }

/// For the developer: a new pair of keys, and a signed offer. See `tools/release.sh`.
pub fn make_key(private: &Path, public: &Path) -> Result<()> {
    if private.exists() { bail!("{} is already there. Installed copies only accept updates signed with it.", private.display()); }
    let mut b = [0; 32]; unsafe { windows::Win32::Security::Cryptography::BCryptGenRandom(None, &mut b, windows::Win32::Security::Cryptography::BCRYPT_USE_SYSTEM_PREFERRED_RNG).ok()?; }
    if let Some(d) = private.parent() { fs::create_dir_all(d)?; } fs::write(private, b)?; fs::write(public, SigningKey::from_bytes(&b).verifying_key().to_bytes())?; Ok(())
}
pub fn sign(private: &Path, offer: &Offer) -> Result<Vec<u8>> {
    let k: [u8; 32] = fs::read(private).context("the signing key is missing")?.try_into().map_err(|_| anyhow!("this is not a signing key"))?;
    let k = SigningKey::from_bytes(&k); let offer = serde_json::to_string(offer)?; let b = serde_json::to_vec_pretty(&Letter { signature: fetch::hex(&k.sign(offer.as_bytes()).to_bytes()), offer })?;
    open(&b, &KEY).context("installed copies would not accept this key")?; Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn offer(url: String, size: u64, sha256: String) -> Offer { let s = Setup { url, size, sha256 }; Offer { version: "9.0.0".into(), notes: vec!["One".into()], models: MODELS.into(), small: s.clone(), full: s } }
    #[test]
    fn only_newer_ones() { assert!(newer("0.10.0", "0.9.9")); assert!(!newer("0.2.0", "0.2.0")); assert!(!newer("0.1.9", "0.2.0")); assert!(!newer("1.0", "0.2.0")); assert!(!newer("1.0.x", "0.2.0")); }
    #[test]
    fn only_with_the_right_signature() {
        let k = SigningKey::from_bytes(&[7; 32]); let public = k.verifying_key().to_bytes(); let text = serde_json::to_string(&offer("https://x".into(), 1, "00".into())).unwrap();
        let letter = |offer: &str| serde_json::to_vec(&Letter { offer: offer.into(), signature: fetch::hex(&k.sign(text.as_bytes()).to_bytes()) }).unwrap();
        assert_eq!(open(&letter(&text), &public).unwrap().version, "9.0.0");
        assert!(open(&letter(&text.replace("9.0.0", "9.0.1")), &public).is_err()); assert!(open(&letter(&text), &KEY).is_err()); assert!(open(b"<html>", &public).is_err());
        assert!(open(&serde_json::to_vec(&Letter { offer: text, signature: "é".into() }).unwrap(), &public).is_err());
    }
    #[test]
    fn a_swapped_setup_is_thrown_away() {
        let d = std::env::temp_dir().join(format!("mynah-update-{}", std::process::id())); let paths = Paths { models: d.clone(), runtime: d.clone(), data: d.clone() };
        let data = vec![5u8; 70_000]; let url = fetch::tests::serve(data.clone(), usize::MAX); let sum = fetch::copy(&mut &data[..], &mut std::io::sink()).unwrap();
        assert!(fetch(&paths, &offer(url.clone(), 70_000, "ab".repeat(32)), &|_| true).is_err());
        let exe = fetch(&paths, &offer(url, 70_000, sum), &|_| true).unwrap(); assert!(fs::read(&exe).unwrap() == data);
        tidy(&paths); assert!(!exe.exists()); fs::remove_dir_all(&d).unwrap();
    }
}
