//! Keeps the pitch in one piece where a sound begins and ends. The pitch network needs a moment to be sure, so the first
//! and last hundredths of a second are where it lands an octave off or gives up early. The sound right next to them is
//! known by then, and vocal cords cannot jump.

/// Pitch values are 10 ms apart, sound is 16 kHz.
const HOP: usize = 160;
/// Farther than this between two neighbours (octaves) is not a throat moving.
const JUMP: f32 = 0.28;
/// A quick bend the network is this certain of is really there, as long as it is not an octave off.
const CERTAIN: f32 = 0.6;
/// A stray piece is at most this long. Anything longer is believed.
const STRAY: usize = 5;

/// Corrects `f[from..]`. `usual` is your everyday pitch.
/// `x` holds the sound, with value `j` at sample `160 j`; `sure` is how certain the network was.
pub fn tidy(f: &mut [f32], sure: &[f32], x: &[f32], from: usize, usual: f32) {
    // Twice, because two stray pieces can follow each other.
    octaves(f, from, usual);
    for _ in 0..2 { strays(f, sure, from); }
    let n = f.len();
    // The cords often keep going a little longer than the network says, on both sides. Follow their beat.
    let loud = |j: usize| -> f32 { let c = j * HOP; let (a, b) = (c.saturating_sub(HOP), (c + HOP).min(x.len())); x[a..b].iter().map(|v| v * v).sum::<f32>() / (b - a).max(1) as f32 };
    let mut j = from.max(1);
    while j < n {
        if f[j] == 0.0 && f[j - 1] > 0.0 {
            let top = (j.saturating_sub(12)..j).map(loud).fold(0.0, f32::max); let mut k = j;
            while k < n && k < j + 8 && f[k] == 0.0 && loud(k) > top * 0.002 { match beat(x, k, f[k - 1]) { Some(v) => f[k] = v, None => break } k += 1; }
            j = k.max(j + 1);
        } else { j += 1; }
    }
    for j in (from.max(1)..n).rev() { if f[j] > 0.0 && f[j - 1] == 0.0 && j > from {
        let top = (j..(j + 10).min(n)).map(loud).fold(0.0, f32::max); let mut k = j - 1; let stop = from.max(j.saturating_sub(4));
        loop { if k < stop || f[k] > 0.0 || loud(k) < top * 0.003 { break; } match beat(x, k, f[k + 1]) { Some(v) => f[k] = v, None => break } if k == 0 { break; } k -= 1; }
    } }
}

/// A leap of a whole octave between two neighbours is a mistake in one of them. The one closer to your everyday pitch is right.
fn octaves(f: &mut [f32], from: usize, usual: f32) {
    let far = |v: f32| (v / usual).log2().abs();
    for back in [false, true] { for i in 1..f.len() {
        let (j, k) = if back { (f.len() - 1 - i, f.len() - i) } else { (i, i - 1) }; let (v, near) = (f[j], f[k]);
        if j < from || v <= 0.0 || near <= 0.0 { continue; }
        let leap = (near / v).log2(); if (leap.abs() - 1.0).abs() < 0.17 && far(v * leap.round().exp2()) < far(v) { f[j] = v * leap.round().exp2(); }
    } }
}

fn strays(f: &mut [f32], sure: &[f32], from: usize) {
    let n = f.len(); let mut i = 0;
    // Pieces: neighbouring values without a jump between them.
    let mut parts: Vec<(usize, usize)> = vec![];
    while i < n { if f[i] <= 0.0 { i += 1; continue; } let a = i; i += 1; while i < n && f[i] > 0.0 && (f[i] / f[i - 1]).log2().abs() < JUMP { i += 1; } parts.push((a, i)); }
    for p in 0..parts.len() {
        let (a, b) = parts[p]; if b <= from || b - a > STRAY { continue; }
        let long = |q: &(usize, usize)| q.1 - q.0 > STRAY || (q.1 == n && q.1 - q.0 >= 3) || (q.1 - q.0) > 2 * (b - a);
        // Which sound is it part of? The one after it, or else the one before it.
        let next = parts.get(p + 1).filter(|q| q.0 <= b + 1 && long(q)).map(|q| f[q.0]); let last = if p > 0 { Some(parts[p - 1]).filter(|q| q.1 + 1 >= a && long(q)).map(|q| f[q.1 - 1]) } else { None };
        let Some(near) = next.or(last) else { // On its own and doubtful: a click or a breath.
            if b < n && b - a <= 2 && (a..b).all(|j| sure[j] < 0.3) { f[a.max(from)..b].fill(0.0); } continue };
        if (a..b).all(|j| sure[j] > CERTAIN && (near / f[j]).log2().abs() < 0.7) { continue; }
        for v in &mut f[a.max(from)..b] { let k = (near / *v).log2().round(); let w = *v * k.exp2(); *v = if (w / near).log2().abs() < 0.2 { w } else { near }; }
    }
}

/// The pitch at value `j` if the sound there still repeats at about `near` Hz.
fn beat(x: &[f32], j: usize, near: f32) -> Option<f32> {
    let lag = 16_000.0 / near; let (lo, hi) = ((lag * 0.92) as usize, (lag * 1.09) as usize + 1); let half = (lag * 0.75) as usize; let c = j * HOP;
    // Two stretches one beat apart, with `j` in the middle.
    let score = |l: usize| -> f32 { let a = c as isize - (l / 2 + half) as isize; if a < 0 || c + l - l / 2 + half >= x.len() { return -1.0; } let a = a as usize; let (mut ab, mut aa, mut bb) = (0f32, 1e-9f32, 1e-9f32); for i in a..a + 2 * half { let (u, v) = (x[i], x[i + l]); ab += u * v; aa += u * u; bb += v * v; } ab / (aa * bb).sqrt() };
    let (l, s) = (lo..=hi).map(|l| (l, score(l))).max_by(|a, b| a.1.total_cmp(&b.1))?;
    if s < 0.6 || l == lo || l == hi { return None; }
    let (p, q) = (score(l - 1), score(l + 1)); let d = p - 2.0 * s + q; let o = if d < -1e-6 { (0.5 * (p - q) / d).clamp(-0.5, 0.5) } else { 0.0 };
    Some(16_000.0 / (l as f32 + o))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A hum of 120 Hz from 0.2 s to 0.6 s.
    fn hum() -> Vec<f32> { (0..12_880).map(|i| { let t = i as f32 / 16_000.0; if (0.2..0.6).contains(&t) { (1..6).map(|h| (std::f32::consts::TAU * 120.0 * h as f32 * t).sin() * 0.05 / h as f32).sum() } else { 0.0 } }).collect() }
    #[test]
    fn an_octave_at_the_start_and_end_is_put_right() {
        let mut f = vec![0.0; 80]; f[20..60].fill(120.0); f[20] = 60.0; f[21] = 61.0; f[58] = 240.0; f[59] = 58.0;
        tidy(&mut f, &[0.5; 80], &hum(), 0, 130.0); for j in 20..60 { assert!((f[j] / 120.0 - 1.0).abs() < 0.04, "{:?}", &f[18..63]); }
    }
    #[test]
    fn a_sound_keeps_its_pitch_to_the_end() {
        let mut f = vec![0.0; 80]; f[24..54].fill(120.0); tidy(&mut f, &[0.5; 80], &hum(), 0, 130.0);
        assert!(f[22] > 0.0 && f[57] > 0.0 && f[12] == 0.0 && f[66] == 0.0, "{f:?}");
    }
    #[test]
    fn a_real_glide_is_left_alone() {
        let mut f: Vec<f32> = (0..80).map(|i| if (10..70).contains(&i) { 110.0 * 2f32.powf(i as f32 / 50.0) } else { 0.0 }).collect(); let was = f.clone();
        tidy(&mut f, &[0.5; 80], &[0.0; 12_880], 0, 130.0); assert_eq!(f, was);
    }
    #[test]
    fn a_certain_bump_stays() { let mut f = vec![120.0; 80]; f[30..33].copy_from_slice(&[150.0, 160.0, 150.0]); let was = f.clone(); tidy(&mut f, &[0.9; 80], &[0.0; 12_880], 0, 130.0); assert_eq!(f, was); }
    #[test]
    fn what_was_played_stays() { let mut f = vec![0.0; 80]; f[20..60].fill(120.0); f[20] = 60.0; tidy(&mut f, &[0.5; 80], &hum(), 21, 130.0); assert_eq!(f[20], 60.0); }
}
