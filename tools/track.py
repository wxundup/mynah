"""Compares the pitch the engine used with a careful measurement of the recording. track.py IN PITCHES [show]"""
import sys, numpy as np, librosa, ends
x = librosa.load(sys.argv[1], sr=16000)[0]; f = ends.f0(x)[::2]; g = np.loadtxt(sys.argv[2])[:, 0]; e = ends.loud(x)[::2]; n = min(len(f), len(g), len(e))
def shift(k): a = np.roll(g, k)[:n]; v = (f[:n] > 0) & (a > 0); return np.abs(np.log2(a[v] / f[:n][v])).mean() - v.mean()
k = min(range(-4, 5), key=shift); g = np.roll(g, k)[:n]; f, e = f[:n], e[:n]
on = np.r_[0, (f > 0).astype(int), 0]; E = np.flatnonzero(np.diff(on)); R = [(a, b) for a, b in zip(E[::2], E[1::2]) if b - a >= 12]; d = np.where((f > 0) & (g > 0), 1200 * np.log2(np.maximum(g, 1) / np.maximum(f, 1)), np.nan)
for name, cut in (("first 60 ms", lambda a, b: range(a, a + 6)), ("middle", lambda a, b: range(a + 6, b - 6)), ("last 60 ms", lambda a, b: range(b - 6, b))):
    i = np.array([j for r in R for j in cut(*r)]); D = d[i]; print(f"{name:<12} off by more than a semitone {100 * np.mean(np.abs(D[~np.isnan(D)]) > 100):5.1f}%, no pitch {100 * np.mean(g[i] == 0):5.1f}%", end="   ")
print(f"pitch where there is none {np.sum((g > 0) & (np.convolve(f > 0, np.ones(5), 'same') == 0))} frames, shift {k}")
if len(sys.argv) > 3:
    for a, b in R:
        if np.nanmax(np.abs(np.nan_to_num(d[a:b], nan=999))) > 100: s = lambda v, q: " ".join(f"{int(t):3d}" for t in v[q]); print(f"{a / 100:6.2f} true {s(f, slice(a - 2, a + 9))} … {s(f, slice(b - 9, b + 2))}\n      used {s(g, slice(a - 2, a + 9))} … {s(g, slice(b - 9, b + 2))}")
