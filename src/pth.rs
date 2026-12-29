//! Reads PyTorch checkpoints. The pickle inside is only ever turned into plain data: nothing in the file is
//! executed, so a hostile voice file cannot run code the way it can in Python tools.
use anyhow::{Context, Result, anyhow, bail};
use std::{cell::RefCell, collections::HashMap, fs::File, io::Read, path::Path, rc::Rc};

#[derive(Clone, Debug)]
pub enum Val {
    None, Bool(bool), Int(i64), Float(f64), Str(Rc<str>), List(Rc<RefCell<Vec<Val>>>), Tuple(Rc<Vec<Val>>), Dict(Rc<RefCell<Vec<(Val, Val)>>>),
    Global(Rc<str>), Storage { key: Rc<str>, kind: Rc<str> }, Tensor { key: Rc<str>, kind: Rc<str>, offset: usize, shape: Rc<Vec<usize>>, stride: Rc<Vec<usize>> }, Mark, Other,
}
impl Val {
    pub fn get(&self, k: &str) -> Option<Val> { match self { Val::Dict(d) => d.borrow().iter().find(|(a, _)| matches!(a, Val::Str(s) if &**s == k)).map(|x| x.1.clone()), _ => None } }
    pub fn int(&self) -> Option<i64> { match self { Val::Int(i) => Some(*i), Val::Bool(b) => Some(*b as i64), Val::Float(f) => Some(*f as i64), Val::Str(s) => s.parse().ok(), _ => None } }
    pub fn str(&self) -> Option<String> { if let Val::Str(s) = self { Some(s.to_string()) } else { None } }
    pub fn items(&self) -> Vec<Val> { match self { Val::List(l) => l.borrow().clone(), Val::Tuple(t) => t.to_vec(), _ => vec![] } }
    pub fn pairs(&self) -> Vec<(String, Val)> { match self { Val::Dict(d) => d.borrow().iter().filter_map(|(k, v)| Some((k.str()?, v.clone()))).collect(), _ => vec![] } }
}

#[derive(Clone, Debug)]
pub struct Tensor { pub shape: Vec<usize>, pub data: Vec<f32> }

pub struct Checkpoint { zip: zip::ZipArchive<File>, prefix: String, pub root: Val }

impl Checkpoint {
    pub fn open(path: &Path) -> Result<Self> {
        let mut zip = zip::ZipArchive::new(File::open(path)?).map_err(|_| anyhow!("This is not a voice file Mynah can read. It may be damaged, or saved by a very old PyTorch."))?;
        let name = zip.file_names().filter_map(|n| Some(n.ok()?.into_owned())).find(|n| n.ends_with("data.pkl")).context("This file is not a PyTorch voice model.")?;
        let mut pkl = vec![];
        zip.by_name(&name)?.take(256 << 20).read_to_end(&mut pkl)?;
        Ok(Self { prefix: name.trim_end_matches("data.pkl").to_string(), root: unpickle(&pkl)?, zip })
    }
    pub fn tensor(&mut self, v: &Val) -> Result<Tensor> {
        let Val::Tensor { key, kind, offset, shape, stride } = v else { bail!("expected a tensor") };
        let mut raw = vec![];
        let entry = self.zip.by_name(&format!("{}data/{key}", self.prefix))?;
        if entry.size() > 2 << 30 { bail!("a weight in this file is too large"); }
        entry.take(2 << 30).read_to_end(&mut raw)?;
        let all: Vec<f32> = match &**kind {
            "HalfStorage" => raw.chunks_exact(2).map(|b| half::f16::from_le_bytes([b[0], b[1]]).to_f32()).collect(),
            "BFloat16Storage" => raw.chunks_exact(2).map(|b| half::bf16::from_le_bytes([b[0], b[1]]).to_f32()).collect(),
            "FloatStorage" => raw.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect(),
            "DoubleStorage" => raw.chunks_exact(8).map(|b| f64::from_le_bytes(b.try_into().unwrap()) as f32).collect(),
            k => bail!("unsupported number format {k}"),
        };
        let n = shape.iter().try_fold(1usize, |a, b| a.checked_mul(*b)).filter(|n| *n <= 1 << 30).context("a weight in this file is too large")?;
        if stride.len() != shape.len() { bail!("damaged weight"); }
        let mut dense = 1;
        let packed = shape.iter().zip(stride.iter()).rev().all(|(s, t)| { let good = *s == 1 || *t == dense; dense *= s; good });
        let data = if packed { all.get(*offset..offset.saturating_add(n)).context("damaged weight")?.to_vec() } else {
            let mut out = Vec::with_capacity(n);
            for mut i in 0..n {
                let mut at = *offset;
                for (s, t) in shape.iter().zip(stride.iter()).rev() { at = at.saturating_add((i % s).saturating_mul(*t)); i /= s; }
                out.push(*all.get(at).context("damaged weight")?);
            }
            out
        };
        Ok(Tensor { shape: shape.to_vec(), data })
    }
}

fn unpickle(b: &[u8]) -> Result<Val> {
    let mut at = 0usize;
    let mut st: Vec<Val> = vec![];
    let mut memo: HashMap<usize, Val> = HashMap::new();
    macro_rules! take { ($n:expr) => {{ let n: usize = $n; let s = b.get(at..at.saturating_add(n)).context("the file ends too early")?; at += n; s }}; }
    macro_rules! num { ($t:ty) => { <$t>::from_le_bytes(take!(size_of::<$t>()).try_into().unwrap()) }; }
    macro_rules! pop { () => { st.pop().context("damaged file")? }; }
    macro_rules! line { () => {{ let n = b[at..].iter().position(|c| *c == b'\n').context("damaged file")?; let s = std::str::from_utf8(&b[at..at + n])?.to_string(); at += n + 1; s }}; }
    fn marked(st: &mut Vec<Val>) -> Result<Vec<Val>> { let i = st.iter().rposition(|v| matches!(v, Val::Mark)).context("damaged file")?; let v = st.split_off(i + 1); st.pop(); Ok(v) }
    let text = |s: &[u8]| -> Result<Val> { Ok(Val::Str(std::str::from_utf8(s)?.into())) };
    let sizes = |v: &Val| -> Vec<usize> { v.items().iter().filter_map(|x| x.int()).map(|x| x.max(0) as usize).collect() };
    while at < b.len() {
        let op = num!(u8);
        match op {
            0x80 => { take!(1); }
            0x95 => { take!(8); }
            b'}' => st.push(Val::Dict(Default::default())),
            b']' | 0x8f => st.push(Val::List(Default::default())),
            b')' => st.push(Val::Tuple(Default::default())),
            b'(' => st.push(Val::Mark),
            b'N' => st.push(Val::None),
            0x88 => st.push(Val::Bool(true)),
            0x89 => st.push(Val::Bool(false)),
            b'K' => st.push(Val::Int(num!(u8) as i64)),
            b'M' => st.push(Val::Int(num!(u16) as i64)),
            b'J' => st.push(Val::Int(num!(i32) as i64)),
            0x8a => { let n = num!(u8) as usize; let s = take!(n); let mut v = [if s.last().is_some_and(|x| x & 0x80 != 0) { 0xff } else { 0 }; 8]; for (i, x) in s.iter().take(8).enumerate() { v[i] = *x; } st.push(Val::Int(i64::from_le_bytes(v))); }
            b'G' => { let s = take!(8); st.push(Val::Float(f64::from_be_bytes(s.try_into().unwrap()))); }
            b'X' => { let n = num!(u32) as usize; st.push(text(take!(n))?); }
            0x8c => { let n = num!(u8) as usize; st.push(text(take!(n))?); }
            b'T' | b'B' => { let n = num!(u32) as usize; take!(n); st.push(Val::Other); }
            b'U' | b'C' => { let n = num!(u8) as usize; take!(n); st.push(Val::Other); }
            b'c' => { let _m = line!(); let n = line!(); st.push(Val::Global(n.into())); }
            0x93 => { let n = pop!(); pop!(); st.push(Val::Global(n.str().unwrap_or_default().into())); }
            b'q' => { let i = num!(u8) as usize; memo.insert(i, st.last().context("damaged file")?.clone()); }
            b'r' => { let i = num!(u32) as usize; memo.insert(i, st.last().context("damaged file")?.clone()); }
            0x94 => { memo.insert(memo.len(), st.last().context("damaged file")?.clone()); }
            b'h' => { let i = num!(u8) as usize; st.push(memo.get(&i).context("damaged file")?.clone()); }
            b'j' => { let i = num!(u32) as usize; st.push(memo.get(&i).context("damaged file")?.clone()); }
            b't' => { let v = marked(&mut st)?; st.push(Val::Tuple(Rc::new(v))); }
            0x85..=0x87 => { let n = (op - 0x84) as usize; let i = st.len().checked_sub(n).context("damaged file")?; let v = st.split_off(i); st.push(Val::Tuple(Rc::new(v))); }
            b'a' => { let v = pop!(); if let Some(Val::List(l)) = st.last() { l.borrow_mut().push(v); } }
            b'e' | 0x90 => { let v = marked(&mut st)?; if let Some(Val::List(l)) = st.last() { l.borrow_mut().extend(v); } }
            b's' => { let v = pop!(); let k = pop!(); if let Some(Val::Dict(d)) = st.last() { d.borrow_mut().push((k, v)); } }
            b'u' => { let v = marked(&mut st)?; if let Some(Val::Dict(d)) = st.last() { let mut d = d.borrow_mut(); for p in v.chunks_exact(2) { d.push((p[0].clone(), p[1].clone())); } } }
            b'0' => { pop!(); }
            b'Q' => { // a reference to a weight stored elsewhere in the zip: ("storage", type, key, device, length)
                let v = pop!().items();
                match (v.get(1), v.get(2)) { (Some(Val::Global(kind)), Some(Val::Str(key))) => st.push(Val::Storage { key: key.clone(), kind: kind.clone() }), _ => bail!("unsupported weight reference") }
            }
            b'R' | 0x81 => {
                let args = pop!().items(); let f = pop!();
                st.push(match f {
                    Val::Global(n) if &*n == "_rebuild_tensor_v2" => match args.first() {
                        Some(Val::Storage { key, kind }) if args.len() >= 4 => Val::Tensor { key: key.clone(), kind: kind.clone(), offset: args[1].int().unwrap_or(0).max(0) as usize, shape: Rc::new(sizes(&args[2])), stride: Rc::new(sizes(&args[3])) },
                        _ => Val::Other,
                    },
                    Val::Global(n) if &*n == "_rebuild_parameter" => args.first().cloned().unwrap_or(Val::Other),
                    Val::Global(n) if &*n == "OrderedDict" => { let d: Rc<RefCell<Vec<(Val, Val)>>> = Default::default(); if let Some(l) = args.first() { for p in l.items() { let p = p.items(); if p.len() == 2 { d.borrow_mut().push((p[0].clone(), p[1].clone())); } } } Val::Dict(d) }
                    _ => Val::Other,
                });
            }
            b'b' => { pop!(); }
            b'.' => return st.pop().context("damaged file"),
            x => bail!("unsupported data in the file (code {x:#x})"),
        }
    }
    bail!("the file ends too early")
}
