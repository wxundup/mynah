//! Tells singing from talking. Stretching the ups and downs makes speech livelier, but it would pull a scale out of tune:
//! at 130 % an octave becomes almost 16 semitones instead of 12. So as long as you hold notes, every step keeps its size.

/// A note is held when the pitch stays this steady for this long (10 ms frames, cents). Tested on speech and sung scales.
const HELD: usize = 35;
const SWAY: f32 = 25.0;
const SLIDE: f32 = 60.0;
/// Singing goes on for this long after the last held note, because people breathe and count between notes.
const KEEP: usize = 300;

#[derive(Default)]
pub struct Melody { range: f32, center: f32, frozen: f32, since: Option<usize>, singing: f32 }
impl Melody {
    /// Call once per block with the pitch up to now and the number of new frames.
    pub fn hear(&mut self, f0: &[f32], frames: usize, range: f32, center: f32) {
        if (self.range, self.center) != (range, center) { *self = Self { range, center, ..Default::default() }; }
        self.since = self.since.map(|s| s + frames).filter(|s| *s < KEEP);
        if let Some(note) = held(&f0[f0.len().saturating_sub(HELD)..]) {
            if self.since.is_none() { self.frozen = self.live(note); }
            self.since = Some(0);
        }
        // It begins at once, because the frozen stretch is the one this note already has. It ends gently.
        self.singing = if self.since.is_some() { 1.0 } else { self.singing * (-(frames as f32) / 30.0).exp() };
    }
    fn live(&self, hz: f32) -> f32 { (self.range - 1.0) * (hz / self.center).log2() }
    /// How far this pitch moves away from yours, in octaves, before the voice's own height is added.
    pub fn stretch(&self, hz: f32) -> f32 { self.live(hz) * (1.0 - self.singing) + self.frozen * self.singing }
}

/// The usual pitch of a voice in Hz, and how far it goes up and down in semitones: the span of two thirds of its pitches.
/// Nothing below three seconds of voice.
pub fn habit(f0: impl Iterator<Item = f32>, second: usize) -> Option<(f32, f32)> {
    let mut v: Vec<f32> = f0.filter(|f| *f > 0.0).map(|f| 12.0 * f.log2()).collect(); if v.len() < 3 * second { return None; }
    v.sort_by(f32::total_cmp); let at = |p: f32| v[((v.len() - 1) as f32 * p) as usize]; Some(((at(0.5) / 12.0).exp2(), at(0.84) - at(0.16)))
}
/// How much bigger your melody should be for a voice livelier than you. Half the way: measured on real people, that
/// brings most of the gain, and all of the way makes the voice rough.
pub fn meet(voice: f32, you: f32) -> f32 { if voice <= 0.0 || you <= 0.0 { 1.0 } else { ((voice / you).clamp(0.6, 2.0).sqrt() * 20.0).round() / 20.0 } }

/// The pitch of a held note, if this is one.
fn held(f0: &[f32]) -> Option<f32> {
    if f0.len() < HELD || f0.iter().any(|f| *f <= 0.0) { return None; }
    let n = f0.len() as f32; let mean = f0.iter().map(|f| f.log2()).sum::<f32>() / n; let t = |i: usize| i as f32 - (n - 1.0) / 2.0;
    let slope = f0.iter().enumerate().map(|(i, f)| t(i) * (f.log2() - mean)).sum::<f32>() / (0..f0.len()).map(|i| t(i) * t(i)).sum::<f32>();
    let sway = (f0.iter().enumerate().map(|(i, f)| (f.log2() - mean - slope * t(i)).powi(2)).sum::<f32>() / n).sqrt();
    (1200.0 * sway < SWAY && 1200.0 * (slope * n).abs() < SLIDE).then(|| mean.exp2())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_livelier_voice_makes_your_melody_bigger_but_never_wild() {
        let talk = |semis: f32| (0..1000).map(move |i| 120.0 * (semis / 2.0 * (i as f32 * 0.07).sin() / 12.0).exp2());
        let (calm, wild) = (habit(talk(4.0), 100).unwrap().1, habit(talk(12.0), 100).unwrap().1); assert!((wild / calm - 3.0).abs() < 0.1, "{calm} {wild}");
        assert!((habit(talk(12.0), 100).unwrap().0 - 120.0).abs() < 2.0); assert_eq!(habit(talk(4.0).take(200), 100), None); assert_eq!(meet(0.0, calm), 1.0); assert_eq!(meet(calm, calm), 1.0); assert_eq!(meet(wild, calm), 1.4); assert!(meet(calm, wild) >= 0.75);
    }
    /// Plays pitches through in blocks of two frames and returns what comes out, in octaves above the input.
    fn play(m: &mut Melody, f: &[f32], range: f32) -> Vec<f32> {
        let mut ring = vec![0.0; 200]; f.chunks(2).flat_map(|b| { ring.drain(..b.len()); ring.extend_from_slice(b); m.hear(&ring, b.len(), range, 120.0); b.iter().map(|f| m.stretch(*f)).collect::<Vec<_>>() }).collect()
    }
    #[test]
    fn a_scale_stays_in_tune() {
        let mut m = Melody::default(); let mut f = vec![];
        for s in [0, 2, 4, 5, 7, 9, 11, 12] { for i in 0..60 { f.push(131.0 * 2f32.powf(s as f32 / 12.0 + 0.012 * (i as f32 * 0.35).sin())); } f.extend([0.0; 20]); }
        let out = play(&mut m, &f, 1.3); let first = out[55];
        for n in 0..8 { let d = 1200.0 * (out[n * 80 + 50] - first); assert!(d.abs() < 1.0, "note {n} is {d} cents off"); }
    }
    #[test]
    fn talking_keeps_its_liveliness() {
        let mut m = Melody::default(); let f: Vec<f32> = (0..600).map(|i| 120.0 * 2f32.powf(0.35 * (i as f32 * 0.05).sin())).collect();
        for (f, s) in f.iter().zip(play(&mut m, &f, 1.3)) { assert!((s - 0.3 * (f / 120.0).log2()).abs() < 1e-4); }
    }
    #[test]
    fn it_returns_to_talking() {
        let mut m = Melody::default(); let mut f = vec![165.0; 100]; f.extend((0..900).map(|i| 120.0 * 2f32.powf(0.35 * (i as f32 * 0.05).sin())));
        let out = play(&mut m, &f, 1.3); assert!(m.singing < 0.01); for w in out[60..].windows(2) { assert!((w[1] - w[0]).abs() < 0.02, "a jump of {} cents", 1200.0 * (w[1] - w[0])); }
    }
}
