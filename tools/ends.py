"""How far the pitch strays at the start, middle and end of every sound. ends.py IN OUT [SECONDS_THE_OUTPUT_STARTS_LATER_IN_THE_INPUT]
Fits the usual relation between the two pitches first, so any pitch setting works. Prints cents off, and how often it is over a semitone."""
import sys, numpy as np, librosa, parselmouth as pm
H = .005
def f0(x):
    p = pm.Sound(x.astype("f8"), 16000).to_pitch_ac(H, 60, very_accurate=True, silence_threshold=.01, voicing_threshold=.35, octave_jump_cost=.5, pitch_ceiling=600); return np.interp(np.arange(0, len(x) / 16000, H), p.xs(), p.selected_array["frequency"], 0, 0) * (np.interp(np.arange(0, len(x) / 16000, H), p.xs(), (p.selected_array["frequency"] > 0) * 1.) > .99)
def loud(x): return 20 * np.log10(librosa.feature.rms(y=x, frame_length=320, hop_length=80, center=True)[0] + 1e-5)
def compare(a, b, off=0.0, show=False):
    x, y = librosa.load(a, sr=16000)[0][int(off * 16000):], librosa.load(b, sr=16000)[0]; n = min(len(x), len(y)); x, y = x[:n], y[:n]
    ex, ey = loud(x), loud(y); c = [np.corrcoef(np.maximum(ex, -60)[60:-60], np.maximum(np.roll(ey, k), -60)[60:-60])[0, 1] for k in range(-60, 61)]; k = int(np.argmax(c)) - 60; y = np.roll(y, k * 80); ey = np.roll(ey, k)
    f, g = f0(x), f0(y); m = min(len(f), len(g)); f, g, ex, ey = f[:m], g[:m], ex[:m], ey[:m]; v = (f > 0) & (g > 0); s = np.polyfit(np.log2(f[v]), np.log2(g[v]), 1)
    d = np.log2(g[v]) - np.polyval(s, np.log2(f[v])); ok = np.abs(d) < .15; s = np.polyfit(np.log2(f[v][ok]), np.log2(g[v][ok]), 1); d = np.full(m, np.nan); d[v] = 1200 * (np.log2(g[v]) - np.polyval(s, np.log2(f[v])))
    on = ex > -48; e = np.flatnonzero(np.diff(np.r_[0, on.astype(int), 0])); runs = [(p, q) for p, q in zip(e[::2], e[1::2]) if q - p > 50]; J = np.r_[0, np.abs(np.diff(np.where(g > 0, 1200 * np.log2(np.maximum(g, 1)), np.nan)))]
    o = {}; N = int(.12 / H)
    for name, cut in (("start", lambda p, q: slice(p, p + N)), ("middle", lambda p, q: slice(p + N, q - N)), ("end", lambda p, q: slice(q - N, q))):
        D = np.concatenate([d[cut(*r)] for r in runs]); I = np.concatenate([f[cut(*r)] > 0 for r in runs]); G = np.concatenate([g[cut(*r)] > 0 for r in runs]); D = D[~np.isnan(D)]; o[name] = (np.median(np.abs(D)), 100 * np.mean(np.abs(D) > 100), 100 * np.mean(~G[I]))
    late = np.median([next((i for i in range(p - 10, q) if i >= 0 and ey[i] > ey[p:q].max() - 25), q) - next(i for i in range(p - 10, q) if i >= 0 and ex[i] > ex[p:q].max() - 25) for p, q in runs]) * H * 1000
    print(f"{b.split('/')[-1][:26]:<26} {len(runs):3} sounds, slope {s[0]:.2f}  " + "  ".join(f"{k}: {a:4.0f} c off, {b:4.1f}% wrong, {c:4.1f}% missing" for k, (a, b, c) in o.items()) + f"  begins {late:+.0f} ms", flush=True)
if __name__ == "__main__": compare(sys.argv[1], sys.argv[2], float(sys.argv[3]) if len(sys.argv) > 3 else 0)
