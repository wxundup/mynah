//! Private, per-user Fit to me environment. Only a successful GPU check marks it ready.
use crate::{fetch, fit::Tools, setup::end_with_us};
use anyhow::{Context, Result, bail};
use std::{
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const UV: &str = "https://files.pythonhosted.org/packages/d4/43/f374fad7ad94e4a8c47cf09f00d803c76c6cc7f225668c41f4e2fb5de000/uv-0.11.19-py3-none-win_amd64.whl";
const APPLIO: &str =
    "https://codeload.github.com/IAHispano/Applio/zip/a8e5ad43c4c47f6251b696740bb4c1e64410a65d";
/// uv starts big files over when a connection breaks, so Mynah fetches this one itself.
const TORCH: (&str, u64, &str) = (
    "torch-2.11.0%2Bcu128-cp312-cp312-win_amd64.whl",
    2753189216,
    "7c78215c3af4f62e63f2b2e360f1722fc719b0853c7ac22666483d9810613a4c",
);
const TORCH_FROM: &str = "https://download.pytorch.org/whl/cu128/";
const MODELS: [(&str, u64, &str); 3] = [
    (
        "embedders/contentvec/config.json",
        1388,
        "2ddde063b795d38d9051a7215a092fecf4cfe148b54251e38de51d88d356898b",
    ),
    (
        "embedders/contentvec/pytorch_model.bin",
        378342945,
        "d8dd400e054ddf4e6be75dab5a2549db748cc99e756a097c496c099f65a4854e",
    ),
    (
        "predictors/rmvpe.pt",
        181184272,
        "6d62215f4306e3ca278246188607209f09af3dc77ed4232efdd069798c4ec193",
    ),
];

fn root(data: &Path) -> PathBuf {
    data.join("training/v1")
}
pub fn find(data: &Path) -> Option<Tools> {
    let d = root(data);
    let tools = Tools {
        python: d.join(".venv/Scripts/python.exe"),
        script: d.join("train.py"),
    };
    (d.join("ready").is_file()
        && tools.python.is_file()
        && tools.script.is_file()
        && d.join("nets.py").is_file()
        && d.join("rvc/lib/algorithm/synthesizers.py").is_file()
        && MODELS.iter().all(|(p, n, _)| {
            d.join("rvc/models")
                .join(p)
                .metadata()
                .is_ok_and(|m| m.len() == *n)
        }))
    .then_some(tools)
}
fn get(url: &str, file: &Path, size: u64, hash: &str, progress: &dyn Fn(f32)) -> Result<()> {
    fs::create_dir_all(file.parent().unwrap())?;
    fetch::get(url, 0, size, file, &|n| {
        progress(n as f32 / size as f32);
        true
    })?;
    if fetch::sha256(file)? != hash {
        fs::remove_file(file)?;
        bail!("Download verification failed. Try again.");
    }
    Ok(())
}
fn unpack(file: &Path, d: &Path, uv: bool) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(file)?)?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let Some(p) = f.enclosed_name() else { continue };
        let out = if uv {
            if !p.ends_with("uv.exe") {
                continue;
            }
            d.join("uv.exe")
        } else {
            let rel = p.iter().skip(1).collect::<PathBuf>();
            if rel != Path::new("LICENSE")
                && (!rel.starts_with("rvc/lib") || rel.extension().is_none_or(|x| x != "py"))
            {
                continue;
            }
            d.join(rel)
        };
        fs::create_dir_all(out.parent().unwrap())?;
        io::copy(&mut f, &mut fs::File::create(out)?)?;
    }
    Ok(())
}
fn run(d: &Path, exe: &str, args: &[&str]) -> Result<()> {
    let log = d.join("install.log");
    let mut child = Command::new(d.join(exe))
        .current_dir(d)
        .args(args)
        .env("UV_PYTHON_INSTALL_DIR", d.join("python"))
        .env("UV_PYTHON_BIN_DIR", d.join("bin"))
        .env("UV_CACHE_DIR", d.join("cache"))
        .env("UV_HTTP_TIMEOUT", "120")
        .env("APPLIO_DIR", d)
        .env_remove("PYTHONHOME")
        .env_remove("PYTHONPATH")
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&log)?)
        .spawn()?;
    end_with_us(&child);
    if !child.wait()?.success() {
        let msg = fs::read_to_string(&log).unwrap_or_default();
        bail!(
            "{} See {}",
            msg.lines()
                .rev()
                .find(|s| !s.is_empty())
                .unwrap_or("Setup stopped.")
                .chars()
                .take(180)
                .collect::<String>(),
            log.display()
        );
    }
    Ok(())
}
pub fn install(data: &Path, show: &dyn Fn(&str, f32)) -> Result<Tools> {
    let d = root(data);
    fs::create_dir_all(&d)?;
    let _lock = fs::File::create(d.join("install.lock"))?;
    _lock
        .try_lock()
        .context("Another installation is running.")?;
    if let Some(t) = find(data) {
        return Ok(t);
    }
    if d.join("ready").exists() {
        fs::remove_file(d.join("ready"))?;
    }
    let uv = d.join("uv.whl");
    get(
        UV,
        &uv,
        25143888,
        "480fc34a8d0967af6a90b3f99a6e5687cd5c6e29528de96bec04d6e305a59363",
        &|n| show("Downloading the installer", n),
    )?;
    unpack(&uv, &d, true)?;
    let a = d.join("applio.zip");
    get(
        APPLIO,
        &a,
        18687143,
        "89d5edbc68425b76ce119136ce588ada720d72ace2859264279859f8099499f6",
        &|n| show("Downloading Applio", n),
    )?;
    unpack(&a, &d, false)?;
    fs::write(d.join("train.py"), include_bytes!("../tools/train.py"))?;
    fs::write(d.join("nets.py"), include_bytes!("../tools/nets.py"))?;
    let torch = TORCH.0.replace("%2B", "+");
    let (from, here) = (format!("{TORCH_FROM}{}", TORCH.0), format!("./{torch}"));
    fs::write(
        d.join("requirements.txt"),
        include_str!("../tools/fit-requirements.txt").replace(&from, &here),
    )?;
    show("Installing Python 3.12", -1.);
    run(
        &d,
        "uv.exe",
        &[
            "--no-config",
            "venv",
            "--managed-python",
            "--python",
            "3.12.12",
            "--allow-existing",
            ".venv",
        ],
    )?;
    get(&from, &d.join(&torch), TORCH.1, TORCH.2, &|n| {
        show("Downloading PyTorch, 2.8 GB", n)
    })?;
    show(
        "Installing PyTorch and audio tools. This can take several minutes.",
        -1.,
    );
    run(
        &d,
        "uv.exe",
        &[
            "--no-config",
            "pip",
            "install",
            "--python",
            ".venv/Scripts/python.exe",
            "--only-binary",
            ":all:",
            "--require-hashes",
            "-r",
            "requirements.txt",
        ],
    )?;
    // The pinned scikit-learn wheel includes the Microsoft C++ runtime. Make it
    // available to torch on PCs without the system redistributable.
    let site = d.join(".venv/Lib/site-packages");
    if site.join("sklearn/.libs/msvcp140.dll").is_file() {
        fs::write(
            site.join("mynah_runtime.pth"),
            r#"import os, sys; sys._mynah_runtime = os.add_dll_directory(os.path.join(sys.prefix, "Lib", "site-packages", "sklearn", ".libs"))
"#,
        )?;
    }
    for (name, size, hash) in MODELS {
        let url = format!("https://huggingface.co/IAHispano/Applio/resolve/main/Resources/{name}");
        get(&url, &d.join("rvc/models").join(name), size, hash, &|n| {
            show(
                if name.starts_with("predictors") {
                    "Downloading RMVPE"
                } else {
                    "Downloading ContentVec"
                },
                n,
            )
        })?;
    }
    show("Checking CUDA and loading both models", -1.);
    run(
        &d,
        ".venv/Scripts/python.exe",
        &[
            "-c",
            r#"import torch, nets, librosa, soxr
from rvc.lib.algorithm.synthesizers import Synthesizer
from rvc.lib.predictors.RMVPE import RMVPE0Predictor
if not torch.cuda.is_available(): raise RuntimeError("CUDA is unavailable. Check your NVIDIA driver.")
nets.Embedder("rvc/models/embedders/contentvec", True).to("cuda")
RMVPE0Predictor("rvc/models/predictors/rmvpe.pt", "cuda")"#,
        ],
    )?;
    let _ = fs::remove_file(d.join(&torch));
    fs::write(d.join("ready"), b"1")?;
    find(data).context("Training files are incomplete.")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_download_is_discarded_on_hash_mismatch() {
        let file = std::env::temp_dir().join(format!("mynah-fit-{}.part", std::process::id()));
        fs::write(&file, b"bad").unwrap();
        assert!(get("", &file, 3, "wrong", &|_| {}).is_err());
        assert!(!file.exists());
    }

    #[test]
    fn torch_comes_from_our_own_download() {
        let r = include_str!("../tools/fit-requirements.txt");
        assert!(r.contains(&format!("{TORCH_FROM}{}", TORCH.0)) && r.contains(TORCH.2));
    }

    #[test]
    #[ignore = "Downloads several GB and requires NVIDIA CUDA"]
    fn fresh_install() {
        let data = std::env::current_dir().unwrap().join("target/fit smoke");
        let t = install(&data, &|s, n| {
            if n < 0. || n == 1. {
                println!("{s}")
            }
        })
        .unwrap();
        assert_eq!(find(&data).unwrap().python, t.python);
    }
}
