//! Reads the FAISS `.index` files that come with RVC voices: a table of content features from the training audio.
use anyhow::{Context, Result, bail};
use std::{fs::File, path::Path};

pub const WIDTH: usize = 768;
/// More rows than this cost GPU time on every block and stop improving the match.
pub const MAX_ROWS: usize = 262_144;

struct Cur<'a>(&'a [u8]);
impl<'a> Cur<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> { if n > self.0.len() { bail!("The index file ends too early.") } let (a, b) = self.0.split_at(n); self.0 = b; Ok(a) }
    fn u32(&mut self) -> Result<u32> { Ok(u32::from_le_bytes(self.take(4)?.try_into()?)) }
    fn u64(&mut self) -> Result<usize> { Ok(u64::from_le_bytes(self.take(8)?.try_into()?) as usize) }
    fn floats(&mut self, n: usize) -> Result<&'a [u8]> { self.take(n.checked_mul(4).context("The index file is damaged.")?) }
    /// Width and row count from the header every index starts with.
    fn header(&mut self) -> Result<(usize, usize)> { let d = self.u32()? as usize; let n = self.u64()?; self.take(16)?; self.take(1)?; let metric = self.u32()?; if metric > 1 { self.take(4)?; } Ok((d, n)) }
}

pub fn read(path: &Path) -> Result<Vec<f32>> {
    let map = unsafe { memmap2::Mmap::map(&File::open(path)?)? };
    let mut c = Cur(&map);
    let mut out: Vec<f32> = vec![];
    let mut push = |b: &[u8]| out.extend(b.chunks_exact(4).map(|x| f32::from_le_bytes(x.try_into().unwrap())));
    match c.take(4)? {
        b"IxF2" | b"IxFI" | b"IxFl" => { let (d, n) = c.header()?; width(d)?; let k = c.u64()?; if k != n * d { bail!("The index file is damaged."); } push(c.floats(k)?); }
        b"IwFl" => {
            let (d, _) = c.header()?; width(d)?;
            let lists = c.u64()?; c.take(8)?;
            // The coarse table that groups rows. Every row is searched anyway, so it can be skipped.
            match c.take(4)? { b"IxF2" | b"IxFI" | b"IxFl" => { c.header()?; let k = c.u64()?; c.floats(k)?; } _ => bail!("This kind of index is not supported.") }
            let kind = c.take(1)?[0]; let k = c.u64()?; c.take(k.checked_mul(8).context("damaged")?)?;
            if kind == 2 { let k = c.u64()?; c.take(k.checked_mul(16).context("damaged")?)?; }
            if c.take(4)? != b"ilar" { bail!("This kind of index is not supported."); }
            if c.u64()? != lists || c.u64()? != d * 4 { bail!("The index file is damaged."); }
            let mut sizes = vec![0usize; lists.min(1 << 24)];
            match c.take(4)? {
                b"full" => { if c.u64()? != lists { bail!("The index file is damaged."); } for s in &mut sizes { *s = c.u64()?; } }
                b"sprs" => { let k = c.u64()?; for _ in 0..k / 2 { let i = c.u64()?; let s = c.u64()?; *sizes.get_mut(i).context("The index file is damaged.")? = s; } }
                _ => bail!("This kind of index is not supported."),
            }
            for s in sizes { push(c.floats(s.checked_mul(d).context("damaged")?)?); c.take(s.checked_mul(8).context("damaged")?)?; }
        }
        _ => bail!("This kind of index is not supported."),
    }
    if out.iter().any(|v| !v.is_finite()) { bail!("The index file is damaged."); }
    let rows = out.len() / WIDTH;
    if rows > MAX_ROWS { out = (0..MAX_ROWS).flat_map(|i| { let r = i * rows / MAX_ROWS; out[r * WIDTH..(r + 1) * WIDTH].iter().copied() }).collect(); }
    Ok(out)
}
fn width(d: usize) -> Result<()> { if d == 256 { bail!("This index belongs to an RVC v1 voice. Mynah needs v2.") } if d != WIDTH { bail!("This index does not match RVC v2 voices.") } Ok(()) }
