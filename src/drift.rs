//! Hands finished audio to a device that runs on its own clock, with as little waiting as is safe.
use crate::convert::Sinc;
use rtrb::Consumer;

const HALF: f64 = 16.0;
/// Two devices never agree exactly on how long a second is. This reads a tiny bit faster or slower so that the amount
/// in reserve just before each new block stays at `reserve`: enough to never run dry, and not a millisecond more.
pub struct Drift {
    buf: Vec<f32>, pos: f64, sinc: Sinc, speed: f64, learned: f64, low: f64, seen: usize,
    primed: bool, ramp: f32, last: f32, base: f64, pub reserve: f64, slack: f64, calm: usize, patience: usize, pub gaps: u32, pub left_ms: f32,
}
impl Drift {
    /// `period` is how much the device takes at a time, in samples.
    pub fn new(period: usize) -> Self {
        let base = period as f64 + 144.0;
        Self { buf: vec![0.0; HALF as usize], pos: HALF, sinc: Sinc::new(1.0), speed: 1.0, learned: 0.0, low: f64::MAX, seen: 0, primed: false, ramp: 0.0, last: 0.0, base, reserve: base, slack: 0.0, calm: 0, patience: 20, gaps: 0, left_ms: 0.0 }
    }
    /// How much longer than usual the voice sometimes takes, in ms. A busy graphics card needs more in reserve.
    pub fn allow(&mut self, late_ms: f32) { self.slack = (late_ms as f64 * 48.0).clamp(0.0, 960.0); }
    fn want(&self) -> f64 { self.reserve + self.slack }
    fn left(&self) -> f64 { self.buf.len() as f64 - self.pos - HALF - 1.0 }

    pub fn read(&mut self, src: &mut Consumer<f32>, out: &mut [f32]) {
        if let Ok(c) = src.read_chunk(src.slots()) {
            let (a, b) = c.as_slices();
            if !self.primed && !(a.is_empty() && b.is_empty()) {
                self.primed = true; self.ramp = 0.0; self.low = f64::MAX; self.seen = 0;
                self.buf.clear(); self.buf.resize((2.0 * HALF + self.want()) as usize + out.len(), 0.0); self.pos = HALF;
            }
            self.buf.extend_from_slice(a); self.buf.extend_from_slice(b); c.commit_all();
        }
        if !self.primed { self.fade(out); return; }
        if self.left() < out.len() as f64 * self.speed {
            self.gaps += 1; self.primed = false; self.calm = 0; if self.reserve > self.base { self.patience = (self.patience * 2).min(600); }
            self.reserve = (self.reserve + 144.0).min(self.base + 960.0);
            self.fade(out); return;
        }
        self.sinc.read(&self.buf, self.pos, self.speed, out);
        self.pos += out.len() as f64 * self.speed;
        for v in out.iter_mut() { if self.ramp < 1.0 { self.ramp += 1.0 / 240.0; *v *= self.ramp.min(1.0); } }
        self.last = *out.last().unwrap_or(&0.0);

        self.low = self.low.min(self.left()); self.seen += out.len(); self.calm += out.len();
        if self.seen >= 24_000 {
            let err = self.low - self.want(); self.left_ms = self.low as f32 / 48.0;
            if err > 1_200.0 {
                // Far too much is waiting, after a stall for example. Jump ahead and blend over the seam.
                let n = out.len().min(240); let mut a = vec![0.0; n]; let mut b = vec![0.0; n];
                self.sinc.read(&self.buf, self.pos - n as f64, 1.0, &mut a); self.sinc.read(&self.buf, self.pos - n as f64 + err, 1.0, &mut b);
                let at = out.len() - n; let r = self.ramp.min(1.0);
                for i in 0..n { let g = (i as f32 + 0.5) / n as f32; out[at + i] = (a[i] * (1.0 - g) + b[i] * g) * r; }
                self.pos += err; self.speed = 1.0 + self.learned;
            } else {
                self.learned = (self.learned + err * 0.03 / 48_000.0).clamp(-0.002, 0.002);
                self.speed = 1.0 + self.learned + (err * 0.6 / 48_000.0).clamp(-0.003, 0.003);
            }
            self.low = f64::MAX; self.seen = 0;
            // Extra reserve added after a gap goes away again when all is fine, more slowly each time it turns out to be needed.
            if self.calm > self.patience * 48_000 { self.calm = 0; self.reserve = (self.reserve - 144.0).max(self.base); }
        }
        let drop = (self.pos - HALF) as usize;
        if drop > 4_800 { self.buf.drain(..drop); self.pos -= drop as f64; }
    }
    fn fade(&mut self, out: &mut [f32]) { for v in out { self.last *= 0.97; *v = self.last; } }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Blocks of 40 ms from a clock that is 200 parts per million fast, read 2.7 ms at a time, for a minute.
    #[test]
    fn keeps_two_clocks_together() {
        for ppm in [200.0, -200.0] {
            let (mut tx, mut rx) = rtrb::RingBuffer::new(48_000);
            let mut d = Drift::new(128); let (mut t, mut out, mut all) = (0u64, [0f32; 128], vec![]);
            for i in 0..22_500u64 {
                let real = (i * 128) as f64 * (1.0 + ppm * 1e-6);
                while real >= (t + 1_920) as f64 { for _ in 0..1_920 { let _ = tx.push((t as f64 * 997.0 / 48_000.0 * std::f64::consts::TAU).sin() as f32 * 0.5); t += 1; } }
                d.read(&mut rx, &mut out);
                if i > 6_000 { all.extend_from_slice(&out); }
            }
            assert_eq!(d.gaps, 0); assert!(d.left_ms < 9.0, "{} ms in reserve", d.left_ms);
            let w = 997.0 * std::f32::consts::TAU / 48_000.0; let bound = 0.5 * w * w * 1.1;
            let worst = all.windows(3).map(|v| (v[0] - 2.0 * v[1] + v[2]).abs()).fold(0.0, f32::max);
            assert!(worst < bound, "worst {worst}, clean is {bound}");
        }
    }
    /// After a stall leaves far too much waiting, the delay comes back down instead of staying.
    #[test]
    fn recovers_after_a_stall() {
        let (mut tx, mut rx) = rtrb::RingBuffer::new(96_000); let mut d = Drift::new(128); let mut out = [0f32; 128];
        for _ in 0..14_400 { let _ = tx.push(0.1); }
        for i in 0..3_000u64 { if i % 15 == 0 { for _ in 0..1_920 { let _ = tx.push(0.1); } } d.read(&mut rx, &mut out); }
        assert!(d.left_ms < 12.0, "{} ms left waiting", d.left_ms);
    }
}
