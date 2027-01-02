//! The voice library: imports RVC v2 `.pth` files (or a `.zip` with one inside) and their `.index`.
use crate::{index, pth::{Checkpoint, Tensor, Val}, setup::Paths};
use anyhow::{Context, Result, anyhow, bail};
use half::f16;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::{Path, PathBuf}};

#[derive(Deserialize)] struct Layout { bytes: usize, tensors: Vec<Slot> }
#[derive(Deserialize)] struct Slot { name: String, shape: Vec<usize>, offset: usize, bytes: usize }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Voice { pub id: String, pub name: String, pub rate: u32, pub rows: usize, #[serde(default)] pub epochs: String, /// The file it came from, which training needs.
    #[serde(default)] pub source: PathBuf, #[serde(skip)] pub dir: PathBuf }

impl Voice {
    pub fn load_index(&self) -> Result<Vec<f32>> {
        let p = self.dir.join("index.bin");
        if !p.exists() { return Ok(vec![]); }
        Ok(bytemuck::pod_collect_to_vec(&fs::read(p)?))
    }
    pub fn save(&self) -> Result<()> { write(&self.dir.join("voice.json"), &serde_json::to_vec_pretty(self)?) }
    pub fn front(&self) -> PathBuf { self.dir.join("front").join("net.onnx") }
    pub fn back(&self) -> PathBuf { self.dir.join("back").join("net.onnx") }
}

/// Virus scanners hold on to new files for a moment, and Windows refuses to rename a folder while they do.
fn move_dir(from: &Path, to: &Path) -> Result<()> {
    for _ in 0..60 { match fs::rename(from, to) { Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => std::thread::sleep(std::time::Duration::from_millis(50)), r => return Ok(r?) } }
    fs::rename(from, to).context("Windows did not let Mynah finish adding this voice. Try once more.")
}

/// Write, then rename, so a crash cannot leave half a file.
pub fn write(path: &Path, data: &[u8]) -> Result<()> { let t = path.with_extension("part"); fs::write(&t, data)?; fs::rename(&t, path)?; Ok(()) }

pub fn list(paths: &Paths) -> Vec<Voice> {
    let mut v: Vec<Voice> = fs::read_dir(paths.voices()).into_iter().flatten().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).filter_map(|e| {
        let mut v: Voice = serde_json::from_slice(&fs::read(e.path().join("voice.json")).ok()?).ok()?;
        v.dir = e.path();
        Some(v)
    }).collect();
    v.sort_by_key(|v| v.name.to_lowercase());
    v
}

/// The index file that most likely belongs to a model: the same folder, preferring a similar name.
pub fn find_index(pth: &Path) -> Option<PathBuf> {
    let stem = pth.file_stem()?.to_string_lossy().to_lowercase();
    let all: Vec<PathBuf> = fs::read_dir(pth.parent()?).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("index")) && !p.file_name().unwrap().to_string_lossy().starts_with("trained_")).collect();
    let named = all.iter().find(|p| { let n = p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase(); n.contains(&stem) || stem.contains(&n) });
    named.or(if all.len() == 1 { all.first() } else { None }).cloned()
}

/// Gives a voice the index that came without it.
pub fn attach(v: &mut Voice, index_file: &Path) -> Result<()> { let x = index::read(index_file)?; write(&v.dir.join("index.bin"), bytemuck::cast_slice(&x))?; v.rows = x.len() / index::WIDTH; v.save() }

pub fn import(paths: &Paths, file: &Path, index_file: Option<&Path>, name: Option<&str>) -> Result<Voice> {
    if file.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")) { return import_zip(paths, file, name); }
    let mut c = Checkpoint::open(file)?;
    let root = c.root.clone();
    let Some(weight) = root.get("weight") else {
        if root.get("model").is_some() { bail!("This is a training checkpoint. Use the smaller model file that training exports, usually around 55 MB."); }
        bail!("This file is not an RVC voice.");
    };
    let config: Vec<Val> = root.get("config").map(|c| c.items()).unwrap_or_default();
    let rate = config.last().and_then(|v| v.int()).unwrap_or(0) as u32;
    if root.get("version").and_then(|v| v.str()).as_deref() != Some("v2") { bail!("This is an RVC v1 voice. Mynah works with v2 voices."); }
    if root.get("f0").and_then(|v| v.int()) == Some(0) { bail!("This voice was trained without pitch, so it cannot follow yours."); }
    if let Some(v) = root.get("vocoder").and_then(|v| v.str()) && v != "HiFi-GAN" { bail!("This voice uses the {v} vocoder. Mynah supports the standard one, HiFi-GAN."); }
    let ups: Vec<i64> = config.get(12).map(|v| v.items().iter().filter_map(|x| x.int()).collect()).unwrap_or_default();
    let want: &[i64] = match rate { 32_000 => &[10, 8, 2, 2], 40_000 => &[10, 10, 2, 2], 48_000 => &[12, 10, 2, 2], r => bail!("This voice runs at {r} Hz. Mynah supports 32, 40 and 48 kHz voices.") };
    if ups != want { bail!("This voice was trained with an unusual network layout that Mynah does not support."); }

    let mut weights: HashMap<String, Val> = weight.pairs().into_iter().filter(|(k, _)| !k.starts_with("enc_q.")).collect();
    let table = weights.remove("emb_g.weight").context("This voice file is incomplete.")?;
    let speakers = c.tensor(&table)?;
    let width = *speakers.shape.get(1).unwrap_or(&0);
    if width != 256 { bail!("This voice file is damaged."); }
    let speaker = Tensor { shape: vec![1, 256, 1], data: speakers.data[..256].to_vec() };

    let name = name.map(str::to_string).unwrap_or_else(|| file.file_stem().unwrap_or_default().to_string_lossy().into_owned());
    let id = fresh_id(paths, &name);
    let tmp = paths.voices().join(format!(".{id}.part"));
    let _ = fs::remove_dir_all(&tmp);
    let made = (|| -> Result<Voice> {
        for (part, model) in [("front", "front".to_string()), ("back", format!("back{}", rate / 1000))] {
            let layout: Layout = serde_json::from_slice(&fs::read(paths.models.join(format!("{model}.json"))).context("The models folder is incomplete.")?)?;
            let mut blob = vec![0u8; layout.bytes];
            for s in &layout.tensors {
                let t = if s.name == "speaker" { speaker.clone() } else { gather(&mut c, &weights, &s.name)? };
                if t.shape != s.shape { bail!("This voice does not match the standard RVC v2 layout ({}).", s.name); }
                let half: Vec<f16> = t.data.iter().map(|v| f16::from_f32(*v)).collect();
                if half.iter().any(|v| !v.is_finite()) { bail!("This voice file contains invalid numbers, so its training probably failed."); }
                blob[s.offset..s.offset + s.bytes].copy_from_slice(bytemuck::cast_slice(&half));
            }
            let d = tmp.join(part);
            fs::create_dir_all(&d)?;
            fs::write(d.join("weights.bin"), blob)?;
            fs::copy(paths.models.join(format!("{model}.onnx")), d.join("net.onnx"))?;
        }
        let rows = match index_file {
            Some(p) => { let x = index::read(p)?; fs::write(tmp.join("index.bin"), bytemuck::cast_slice(&x))?; x.len() / index::WIDTH }
            None => 0,
        };
        let v = Voice { id: id.clone(), name, rate, rows, epochs: root.get("info").and_then(|v| v.str()).unwrap_or_default(), source: std::path::absolute(file)?, dir: tmp.clone() };
        v.save()?;
        Ok(v)
    })();
    match made {
        Ok(mut v) => { let dir = paths.voices().join(&id); move_dir(&tmp, &dir).inspect_err(|_| { let _ = fs::remove_dir_all(&tmp); })?; v.dir = dir; Ok(v) }
        Err(e) => { let _ = fs::remove_dir_all(&tmp); Err(e) }
    }
}

/// A weight by name, undoing weight normalisation (w = g * v / |v|) where training used it.
fn gather(c: &mut Checkpoint, w: &HashMap<String, Val>, name: &str) -> Result<Tensor> {
    if let Some(v) = w.get(name) { return c.tensor(v); }
    let stem = name.strip_suffix("weight").ok_or_else(|| anyhow!("This voice file is missing {name}."))?;
    let pair = [("weight_g", "weight_v"), ("parametrizations.weight.original0", "parametrizations.weight.original1")].iter().find_map(|(g, v)| Some((w.get(&format!("{stem}{g}"))?, w.get(&format!("{stem}{v}"))?)));
    let (g, v) = pair.ok_or_else(|| anyhow!("This voice file is missing {name}."))?;
    let (g, mut v) = (c.tensor(g)?, c.tensor(v)?);
    let rows = *v.shape.first().context("damaged weight")?;
    if g.data.len() != rows || rows == 0 { bail!("This voice file is damaged."); }
    let n = v.data.len() / rows;
    for (row, g) in v.data.chunks_exact_mut(n).zip(&g.data) {
        let len = row.iter().map(|x| (*x as f64).powi(2)).sum::<f64>().sqrt().max(1e-12) as f32;
        for x in row { *x *= g / len; }
    }
    Ok(v)
}

fn fresh_id(paths: &Paths, name: &str) -> String {
    let base: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).take(40).collect();
    let base = if base.trim_matches('-').is_empty() { "voice".into() } else { base.trim_matches('-').to_string() };
    (1..).map(|i| if i == 1 { base.clone() } else { format!("{base}-{i}") }).find(|i| !paths.voices().join(i).exists()).unwrap()
}

fn import_zip(paths: &Paths, file: &Path, name: Option<&str>) -> Result<Voice> {
    let mut z = zip::ZipArchive::new(fs::File::open(file)?).context("This zip file could not be opened.")?;
    let pick = |z: &zip::ZipArchive<fs::File>, ext: &str| z.file_names().filter_map(|n| Some(n.ok()?.into_owned())).filter(|n| n.to_lowercase().ends_with(ext)).filter(|n| { let b = n.rsplit(['/', '\\']).next().unwrap_or(n); !b.starts_with("D_") && !b.starts_with("G_") && !b.starts_with("trained_") && !b.starts_with("._") }).next();
    let model = pick(&z, ".pth").context("There is no .pth voice in this zip.")?;
    let index = pick(&z, ".index");
    let tmp = paths.data.join(format!("unzip-{}", std::process::id()));
    fs::create_dir_all(&tmp)?;
    let r = (|| {
        let mut out = |inner: &str, to: &str| -> Result<PathBuf> { let p = tmp.join(to); let e = z.by_name(inner)?; if e.size() > 4 << 30 { bail!("A file in this zip is too large."); } std::io::copy(&mut std::io::Read::take(e, 4 << 30), &mut fs::File::create(&p)?)?; Ok(p) };
        let m = out(&model, "voice.pth")?;
        let i = index.as_deref().map(|i| out(i, "voice.index")).transpose()?;
        let stem = model.rsplit(['/', '\\']).next().unwrap_or(&model).trim_end_matches(".pth").to_string();
        let mut v = import(paths, &m, i.as_deref(), Some(name.unwrap_or(&stem)))?;
        // Fitting starts from the .pth, and the unpacked one would be gone.
        let kept = v.dir.join("voice.pth"); fs::rename(&m, &kept)?; v.source = std::path::absolute(kept)?; v.save()?; Ok(v)
    })();
    let _ = fs::remove_dir_all(&tmp);
    r
}
