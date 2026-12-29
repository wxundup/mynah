//! Where files live, and the one-time step that compiles the networks for this PC's graphics card.
use crate::{convert::{PitchModel, Rng}, gpu::{self, Net}, voice::Voice};
use anyhow::{Context, Result, anyhow};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{fs, path::{Path, PathBuf}};

/// Raise this whenever the files in `models` change, so compiled copies are rebuilt.
pub const MODELS: &str = "2";

#[derive(Clone, Debug)]
pub struct Paths { pub models: PathBuf, pub runtime: PathBuf, pub data: PathBuf }
impl Paths {
    pub fn find() -> Result<Self> {
        let exe = std::env::current_exe()?;
        // Next to the app when installed, or up in the project folder while developing.
        let home = exe.ancestors().skip(1).find(|d| d.join("models").join("mel.bin").exists()).context("The models folder is missing. Reinstall Mynah.")?;
        let data = std::env::var_os("MYNAH_DATA").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Mynah"))).context("no user folder")?;
        // NVIDIA's files sit next to the app in the project folder. An installed Mynah fetched them itself (`src/nvidia.rs`).
        let near = home.join("runtime"); let runtime = if near.join("nvinfer_11.dll").exists() { near } else { data.join("runtime") };
        let p = Self { models: home.join("models"), runtime, data };
        fs::create_dir_all(p.voices())?;
        Ok(p)
    }
    pub fn voices(&self) -> PathBuf { self.data.join("voices") }
    fn compiled(&self) -> PathBuf {
        let key = format!("{}|{MODELS}", gpu::device()).bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        self.data.join("gpu").join(format!("{key:016x}"))
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Embedder { ContentVec, Spin }

/// The networks one voice needs, loaded on the GPU.
pub struct Nets { pub embed: Net, pub pitch: Net, pub lookup: Net, pub front: Net, pub back: Net, pub rate: u32, pub pitch_model: PitchModel, pub embedder: Embedder, pub mel_file: PathBuf }

struct Part { file: &'static str, refit: bool, ranges: &'static str }
const fn part(file: &'static str, refit: bool, ranges: &'static str) -> Part { Part { file, refit, ranges } }

fn parts(rate: u32, pitch: PitchModel, embedder: Embedder) -> [Part; 5] {
    [
        part(if embedder == Embedder::Spin { "embed-spin" } else { "embed-contentvec" }, false, ""),
        part(if pitch == PitchModel::Fcpe { "fcpe" } else { "rmvpe" }, false, ""),
        part("lookup", false, "data:0:512:64000:262144;norms:0:512:64000:262144"),
        part("front", true, ""),
        match rate {
            32_000 => part("back32", true, "warp:1:12:24:96;source:2:3840:7680:30720"),
            40_000 => part("back40", true, "warp:1:12:24:96;source:2:4800:9600:38400"),
            _ => part("back48", true, "warp:1:12:24:96;source:2:5760:11520:46080"),
        },
    ]
}

/// True when this voice can load without the one-time compile step.
pub fn is_ready(paths: &Paths, rate: u32, pitch: PitchModel, embedder: Embedder) -> bool {
    let dir = paths.compiled();
    parts(rate, pitch, embedder).iter().all(|p| dir.join(format!("{}.trt", p.file)).exists())
}

/// Compiles whatever is missing. `progress` gets (finished, total).
pub fn prepare(paths: &Paths, rate: u32, pitch: PitchModel, embedder: Embedder, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<()> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let dir = paths.compiled();
    fs::create_dir_all(&dir)?;
    let todo: Vec<Part> = parts(rate, pitch, embedder).into_iter().filter(|p| !dir.join(format!("{}.trt", p.file)).exists()).collect();
    if todo.is_empty() { return Ok(()); }
    let (total, done) = (todo.len(), Mutex::new(0));
    progress(0, total);
    std::thread::scope(|s| {
        let jobs: Vec<_> = todo.iter().map(|p| s.spawn(|| -> Result<()> {
            let out = dir.join(format!("{}.trt", p.file));
            let (net, stage) = if p.refit { let d = staged(paths, &dir, p.file)?; (d.join("net.onnx"), Some(d)) } else { (paths.models.join(format!("{}.onnx", p.file)), None) };
            let r = compile_apart(&net, &out, p);
            if let Some(d) = stage { let _ = fs::remove_dir_all(d); }
            r.with_context(|| format!("Preparing {} for your graphics card failed", p.file))?;
            let mut d = done.lock(); *d += 1; progress(*d, total);
            Ok(())
        })).collect();
        jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err(anyhow!("compiling stopped unexpectedly")))).collect::<Result<Vec<()>>>()
    })?;
    Ok(())
}

/// The compiler only handles one network at a time per process, so each one gets its own copy of this program.
fn compile_apart(net: &Path, out: &Path, p: &Part) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000; const BELOW_NORMAL: u32 = 0x0000_4000;
    let r = std::process::Command::new(std::env::current_exe()?).arg("compile").arg(net).arg(out).arg(if p.refit { "1" } else { "0" }).arg(p.ranges).creation_flags(NO_WINDOW | BELOW_NORMAL).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).spawn()?;
    end_with_us(&r);
    let r = r.wait_with_output()?;
    if !r.status.success() || !out.exists() { return Err(anyhow!("{}", String::from_utf8_lossy(&r.stderr).trim().to_string())); }
    Ok(())
}
/// Closing Mynah also ends the compilers and downloads it started.
pub(crate) fn end_with_us(child: &std::process::Child) {
    use std::{os::windows::io::AsRawHandle, sync::OnceLock}; use windows::Win32::{Foundation::HANDLE, System::JobObjects::*};
    static JOB: OnceLock<usize> = OnceLock::new();
    unsafe {
        let job = *JOB.get_or_init(|| { let Ok(j) = CreateJobObjectW(None, None) else { return 0 }; let mut i = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default(); i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE; let _ = SetInformationJobObject(j, JobObjectExtendedLimitInformation, &i as *const _ as _, size_of_val(&i) as u32); j.0 as usize });
        if job != 0 { let _ = AssignProcessToJobObject(HANDLE(job as _), HANDLE(child.as_raw_handle())); }
    }
}
/// Every executable calls this first: true means it was started as a compiler and is done.
pub fn compile_mode() -> bool {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(|s| s.as_str()) != Some("compile") || a.len() < 6 { return false; }
    let r = Paths::find().and_then(|p| gpu::init(&p.runtime)).and_then(|_| gpu::build(Path::new(&a[2]), Path::new(&a[3]), 1, a[4] == "1", &a[5]));
    if let Err(e) = r { eprintln!("{e:#}"); std::process::exit(1); }
    true
}

/// Voice networks are compiled once with placeholder weights and then filled in per voice. The placeholders only have
/// to differ from each other, or the compiler would merge them.
fn staged(paths: &Paths, dir: &Path, file: &str) -> Result<PathBuf> {
    #[derive(Deserialize)] struct Layout { bytes: usize }
    let layout: Layout = serde_json::from_slice(&fs::read(paths.models.join(format!("{file}.json")))?)?;
    let d = dir.join(format!("build-{file}"));
    fs::create_dir_all(&d)?;
    let mut rng = Rng(0x5eed_1234_9876_4321);
    let w: Vec<half::f16> = (0..layout.bytes / 2).map(|_| half::f16::from_f32(rng.gauss() * 0.02)).collect();
    fs::write(d.join("weights.bin"), bytemuck::cast_slice(&w))?;
    fs::copy(paths.models.join(format!("{file}.onnx")), d.join("net.onnx"))?;
    Ok(d)
}

impl Nets {
    pub fn load(paths: &Paths, voice: &Voice, pitch: PitchModel, embedder: Embedder) -> Result<Self> {
        let dir = paths.compiled();
        let t = |p: &Part| dir.join(format!("{}.trt", p.file));
        let [e, f, l, a, b] = parts(voice.rate, pitch, embedder);
        let get = |p: &Part, w: Option<&Path>| Net::load(&t(p), w).with_context(|| format!("loading {}", p.file));
        Ok(Self { embed: get(&e, None)?, pitch: get(&f, None)?, lookup: get(&l, None)?, front: get(&a, Some(&voice.front()))?, back: get(&b, Some(&voice.back()))?, rate: voice.rate, pitch_model: pitch, embedder, mel_file: paths.models.join("mel.bin") })
    }
}
