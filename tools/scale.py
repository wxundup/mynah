"""Does a sung scale survive? scale.py SEMITONES IN.wav OUT.wav... : one line per note of IN, and what became of it.

err   how far the note is from where it should be (cents, 100 is one piano key)
sway  how much the pitch moves within the note (cents): in the original and in the result
lost  part of the note without any pitch, which is heard as a crack (%)
hnr   tone against noise (dB). Low is hoarse
lev   loudness against the first note (dB): in the original and in the result
"""
import sys, warnings; warnings.filterwarnings("ignore")
import numpy as np, librosa, parselmouth as pm
from parselmouth.praat import call
a = sys.argv[1:]; short = "--short" in a; a = [v for v in a if v != "--short"]; shift = float(a[0])
NAMES = "C C# D D# E F F# G G# A A# B".split()
def load(p):  # Praat's tracker. WORLD's harvest loses an "ee" on high notes, where only one or two overtones are strong
    x = librosa.load(p, sr=16000)[0].astype("f8"); q = pm.Sound(x, 16000).to_pitch_ac(.005, 75, pitch_ceiling=1100); return x, np.nan_to_num(np.interp(np.arange(len(x) // 80) * .005, q.xs(), q.selected_array["frequency"], 0, 0))
def notes(f):
    m = np.where(f > 0, 69 + 12 * np.log2(np.maximum(f, 1) / 440), 0); r = np.array([np.median(m[max(0, i - 12):i + 13]) for i in range(len(m))]).round(); out = []; i = 0
    while i < len(r):
        j = i
        while j < len(r) and r[j] == r[i]: j += 1
        if r[i] > 0 and j - i >= 36: out.append((int(r[i]), i + 8, j - 8))
        i = j
    return out
def see(x, f, i, j, want):
    c = 1200 * np.log2(np.maximum(f[i:j], 1) / want); on = (f[i:j] > 0) & (np.abs(c) < 300); s = pm.Sound(x[i * 80:j * 80], 16000)
    if on.sum() < 8: return dict(err=np.nan, sway=np.nan, lost=100., hnr=np.nan, lev=np.nan)
    h = call(call(s, "To Harmonicity (cc)", .01, 75, .1, 1.), "Get mean", 0, 0); return dict(err=np.median(c[on]), sway=np.std(c[on]), lost=100 * (1 - on.mean()), hnr=h, lev=20 * np.log10(np.sqrt(np.mean(x[i * 80:j * 80] ** 2)) + 1e-6))
xi, fi = load(a[1]); N = notes(fi); I = [see(xi, fi, i, j, np.median(fi[i:j][fi[i:j] > 0])) for _, i, j in N]
for p in a[2:]:
    x, f = load(p); n = min(len(f), len(fi)); R = [see(x, f, i, min(j, n), np.median(fi[i:j][fi[i:j] > 0]) * 2 ** (shift / 12)) for _, i, j in N]
    if not short:
        print(p); print("note   goes to    err     sway      lost    hnr        level")
        for (m, i, j), u, v in zip(N, I, R): print(f"{NAMES[m % 12]}{m // 12 - 1:<3} {440 * 2 ** ((m + shift - 69) / 12):6.0f} Hz {v['err']:6.0f}  {u['sway']:3.0f} {v['sway']:3.0f}   {v['lost']:4.0f}   {u['hnr']:4.1f} {v['hnr']:4.1f}   {u['lev'] - I[0]['lev']:5.1f} {v['lev'] - R[0]['lev']:5.1f}")
    e = np.array([v["err"] for v in R]); print(f"{p.replace(chr(92), '/').split('/')[-1]:<28} notes {len(N)}  off by {np.nanmedian(np.abs(e)):.0f}, worst {np.nanmax(np.abs(e)):.0f} cents  sway {np.mean([v['sway'] for v in I]):.0f} -> {np.nanmean([v['sway'] for v in R]):.0f}  lost {np.mean([v['lost'] for v in R]):.1f}%  loudness off by {np.nanstd([v["lev"] - u["lev"] for u, v in zip(I, R)]):.1f} dB  hnr {np.mean([v['hnr'] for v in I]):.1f} -> {np.nanmean([v['hnr'] for v in R]):.1f}")
