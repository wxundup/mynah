//! NVIDIA's own files, which run the networks. Each graphics card generation needs a different one, and NVIDIA's licence
//! is between NVIDIA and whoever uses them, so Mynah carries none and fetches the right ones from NVIDIA's server, once.
use crate::{fetch, gpu, setup::Paths};
use anyhow::{Context, Result, bail};
use std::{fs::{self, File}, io::BufReader};

struct Piece { file: &'static str, at: u64, packed: u64, size: u64, sha256: &'static str }
// Written by tools/nvidia.py
const PACKAGE: &str = "https://pypi.nvidia.com/tensorrt-cu12-libs/tensorrt_cu12_libs-11.5.0.63-py3-none-win_amd64.whl";
const PIECES: [Piece; 6] = [
    Piece { file: "nvinfer_11.dll", at: 2_015_034_103, packed: 209_987_424, size: 413_226_096, sha256: "0fbbbff1a826c12ca94d948173a7695e57c0699d833cabd4d9d59a37eeb96956" },
    Piece { file: "nvinfer_builder_resource_sm120_11.dll", at: 850_281_770, packed: 276_216_284, size: 402_080_368, sha256: "0ba6f46216dfbc1e9e100e2035ca3265c2516549abfa3d55a17eb43938476497" },
    Piece { file: "nvinfer_builder_resource_sm75_11.dll", at: 1_307_406_315, packed: 105_504_517, size: 168_745_584, sha256: "184b1e0ba665d1ddfc07d3eed4d9efe4ed51ba12ca3af36211e09ce2505ac036" },
    Piece { file: "nvinfer_builder_resource_sm86_11.dll", at: 193, packed: 168_525_249, size: 255_205_488, sha256: "4f896eaf30c13926348f19a04a3444a2bd1dcfc715078bdb6aca398e394810e1" },
    Piece { file: "nvinfer_builder_resource_sm89_11.dll", at: 672_002_662, packed: 178_279_027, size: 267_864_176, sha256: "9158656fd4a34ac9b065e7766705a216ab6e4554c1a3dc456e18732900d0be2b" },
    Piece { file: "nvonnxparser_11.dll", at: 1_412_910_895, packed: 929_547, size: 2_253_424, sha256: "c5f3e2f480ebaae68b08f8ee202a0b86255f34a62148f11004e3a21787f588de" },
];
/// The driver has to know the CUDA these files were made with, 12.9.
const CUDA: u32 = 12_090;

fn missing(paths: &Paths) -> Result<Vec<&'static Piece>> {
    let (kind, driver) = gpu::card()?; let compiler = format!("nvinfer_builder_resource_sm{kind}_11.dll");
    if !PIECES.iter().any(|p| p.file == compiler) { bail!("Mynah needs an NVIDIA RTX or GTX 16 graphics card. Yours is not one of those."); }
    if driver < CUDA { bail!("Your NVIDIA driver is too old. Get the newest one from nvidia.com/drivers, then open Mynah again."); }
    Ok(PIECES.iter().filter(|p| (!p.file.contains("resource") || p.file == compiler) && fs::metadata(paths.runtime.join(p.file)).map_or(true, |m| m.len() != p.size)).collect())
}

/// Gets whatever this PC lacks. `seen` hears (bytes so far, bytes in all), and stops the download by returning false.
pub fn fetch(paths: &Paths, seen: &dyn Fn(u64, u64) -> bool) -> Result<()> {
    let todo = missing(paths)?; if todo.is_empty() { return Ok(()); }
    fs::create_dir_all(&paths.runtime)?;
    let all = todo.iter().map(|p| p.packed).sum(); let mut done = 0;
    for p in todo { get(paths, p, &|n| seen(done + n, all)).context("NVIDIA's files did not arrive")?; done += p.packed; }
    Ok(())
}
fn get(paths: &Paths, p: &Piece, seen: &dyn Fn(u64) -> bool) -> Result<()> {
    let (packed, fresh) = (paths.runtime.join(format!("{}.part", p.file)), paths.runtime.join(format!("{}.new", p.file)));
    fetch::get(PACKAGE, p.at, p.packed, &packed, seen)?;
    let sum = fetch::copy(&mut flate2::bufread::DeflateDecoder::new(BufReader::with_capacity(1 << 20, File::open(&packed)?)), &mut File::create(&fresh)?);
    // Damaged or full disk: start over the next time.
    if sum.as_ref().ok().is_none_or(|s| s != p.sha256) { let _ = fs::remove_file(&packed); let _ = fs::remove_file(&fresh); sum.context("They could not be unpacked")?; bail!("They were damaged on the way. Try again."); }
    fs::rename(&fresh, paths.runtime.join(p.file))?; let _ = fs::remove_file(&packed);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Needs the internet: `cargo test -- --ignored`. The smallest piece stands for all of them.
    #[test] #[ignore]
    fn real_download() {
        let d = std::env::temp_dir().join(format!("mynah-nvidia-{}", std::process::id())); fs::create_dir(&d).unwrap();
        let paths = Paths { models: d.clone(), runtime: d.clone(), data: d.clone() }; let p = PIECES.iter().min_by_key(|p| p.packed).unwrap();
        fs::write(d.join(format!("{}.part", p.file)), vec![0; 1_000]).unwrap();
        assert!(get(&paths, p, &|_| true).is_err(), "a damaged start must not get through");
        get(&paths, p, &|_| true).unwrap(); assert_eq!(fs::metadata(d.join(p.file)).unwrap().len(), p.size);
        fs::remove_dir_all(&d).unwrap();
    }
}
