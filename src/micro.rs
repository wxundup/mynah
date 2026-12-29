//! Follows every single opening and closing of the vocal cords. The pitch networks report one value per 10 ms, which is
//! smoother than any throat. This finds the small wobbles in between, once per millisecond, so they can be passed on.
//!
//! The three lowest harmonics are shifted down to 0 Hz with the coarse pitch. What still turns afterwards is the wobble.
//! `tools/micro.py` does the same during training.
use std::f32::consts::TAU;

const HOP: usize = 16; // samples per millisecond at 16 kHz
/// Real throats stay within a few percent. More than this is a mistake.
const LIMIT: f32 = 0.08;

#[derive(Default)]
pub struct Micro { sin: Vec<f32>, cos: Vec<f32>, base: Vec<f32>, z: Vec<[f32; 2]>, num: Vec<f32>, den: Vec<f32>, raw: Vec<f32> }

/// Pitch per millisecond from one value per 10 ms: a straight line between voiced neighbours, 0 where there is no voice.
pub fn glide(f0: &[f32], ms: usize) -> f32 {
    let (j, a) = (ms / 10, (ms % 10) as f32 / 10.0); let Some(&f) = f0.get(j) else { return 0.0 };
    match f0.get(j + 1) { Some(&g) if f > 0.0 && g > 0.0 => f + (g - f) * a, _ => f }
}

impl Micro {
    /// Writes the wobble of `x` (16 kHz, millisecond `m` lies at sample 16 m) as a fraction of the pitch into `out[from..]`.
    pub fn run(&mut self, x: &[f32], f0: &[f32], from: usize, out: &mut [f32]) {
        let to = out.len(); let lo = from.saturating_sub(4); // neighbours needed for the slope and the smoothing
        out[from..].fill(0.0);
        let n = to - lo; if n < 5 { return; }
        self.base.clear(); self.base.extend((lo..to).map(|m| glide(f0, m)));
        if self.base.iter().all(|f| *f <= 0.0) { return; }
        // One turning phase for the whole stretch, at the coarse pitch.
        let first = (lo * HOP).saturating_sub(300); let last = x.len();
        self.sin.clear(); self.cos.clear(); let mut ph = 0f32;
        for s in first..last {
            let f = match glide(f0, (s / HOP).min(to - 1)) { f if f > 0.0 => f, _ => 150.0 };
            let (a, b) = (ph * TAU).sin_cos(); self.sin.push(a); self.cos.push(b);
            ph += f / 16_000.0; if ph >= 1.0 { ph -= 1.0; }
        }
        for v in [&mut self.num, &mut self.den, &mut self.raw] { v.clear(); v.resize(n, 0.0); }
        for h in 1..=3 {
            self.z.clear();
            for i in 0..n {
                // Two periods wide. Close to the newest sample there is not enough sound yet to say anything.
                let half = (16_000.0 / self.base[i].max(55.0)) as usize; let c = (lo + i) * HOP;
                if self.base[i] <= 0.0 || c + half >= last || c < first + half { self.z.push([0.0; 2]); continue; }
                let (step_s, step_c) = (std::f32::consts::PI / (half + 1) as f32).sin_cos(); let (mut ws, mut wc) = (0f32, 1f32);
                let (mut re, mut im, mut sum) = (0f32, 0f32, 0f32);
                let mut add = |s: usize, w: f32| {
                    let (a, b) = (self.sin[s - first], self.cos[s - first]);
                    let (a, b) = match h { 1 => (a, b), 2 => (2.0 * a * b, b * b - a * a), _ => (a * (3.0 - 4.0 * a * a), b * (4.0 * b * b - 3.0)) };
                    let v = x[s] * w; re += v * b; im -= v * a; sum += w;
                };
                add(c, 1.0);
                for k in 1..=half { (ws, wc) = (ws * step_c + wc * step_s, wc * step_c - ws * step_s); let w = 0.5 + 0.5 * wc; add(c + k, w); add(c - k, w); }
                self.z.push([re / sum, im / sum]);
            }
            for i in 1..n - 1 {
                let (a, b) = (self.z[i - 1], self.z[i + 1]); let (re, im) = (b[0] * a[0] + b[1] * a[1], b[1] * a[0] - b[0] * a[1]);
                let size = re.hypot(im); self.num[i] += im.atan2(re) / (h as f32 * TAU * 0.002) * size; self.den[i] += size;
            }
        }
        // Where a sound begins or ends the measurement mixes with noise.
        let voiced = |i: usize| (0..=10).all(|k| { let m = lo + i + k; m < 5 || m - 5 >= to || glide(f0, m - 5) > 0.0 });
        for i in 0..n { if self.den[i] > 1e-12 && voiced(i) { self.raw[i] = (self.num[i] / self.den[i] / self.base[i]).clamp(-LIMIT, LIMIT); } }
        for i in from - lo..n { let g = |k: usize| self.raw.get(k).copied().unwrap_or(0.0); out[lo + i] = 0.5 * g(i) + 0.25 * (if i > 0 { g(i - 1) } else { 0.0 } + g(i + 1)); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A voice that wobbles in a known way must give that wobble back, also when it is heard in small pieces.
    #[test]
    fn finds_the_wobble() {
        for (hz, rate) in [(110.0f32, 20.0f32), (220.0, 30.0), (330.0, 45.0)] {
            let true_ = |t: f32| 0.02 * (TAU * rate * t).sin(); let mut p = 0f32;
            let x: Vec<f32> = (0..16_080).map(|i| { p = (p + hz * (1.0 + true_(i as f32 / 16_000.0)) / 16_000.0).fract(); (1..8).map(|h| (TAU * p * h as f32).sin() / h as f32).sum::<f32>() * 0.1 }).collect();
            let f0 = [hz; 100]; let mut m = Micro::default(); let mut whole = vec![0.0; 1000]; m.run(&x, &f0, 0, &mut whole);
            let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
            for (i, a) in whole.iter().enumerate().take(900).skip(100) { let b = true_(i as f32 / 1000.0); ab += a * b; aa += a * a; bb += b * b; }
            assert!(ab / (aa * bb).sqrt() > 0.9, "{hz}: match {}", ab / (aa * bb).sqrt()); assert!((0.85..1.1).contains(&(aa / bb).sqrt()), "{hz}: size {}", (aa / bb).sqrt());
            let mut part = vec![0.0; 1000]; m.run(&x, &f0, 900, &mut part);
            for i in 900..980 { assert!((part[i] - whole[i]).abs() < 1e-3, "{i}: {} {}", part[i], whole[i]); }
        }
    }
    #[test]
    fn silence_and_edges_are_calm() {
        let mut m = Micro::default(); let mut out = vec![1.0; 200]; m.run(&vec![0.0; 3_280], &[200.0; 20], 0, &mut out); assert!(out.iter().all(|v| *v == 0.0));
        out.fill(1.0); m.run(&vec![0.1; 3_280], &[0.0; 20], 190, &mut out); assert!(out[190..].iter().all(|v| *v == 0.0) && out[0] == 1.0);
    }
}
