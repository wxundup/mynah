"""Does a hum stay a hum? hums.py IN OUT [IN OUT ...]. Looks at the moments where IN is a closed-mouth sound (almost nothing above 800 Hz)
and tells how many of them still are in OUT. With --same, OUT should also be the same recording: prints how far the spectra are apart."""
import sys, numpy as np, librosa, parselmouth as pm
from concurrent.futures import ThreadPoolExecutor
same = "--same" in sys.argv; a = [f for f in sys.argv[1:] if f != "--same"]
def look(p):
    x = librosa.load(p, sr=16000)[0].astype("f8"); f = pm.Sound(x, 16000).to_pitch_ac(.01, 75, pitch_ceiling=700).selected_array["frequency"]; S = np.abs(librosa.stft(x, n_fft=512, hop_length=160)) ** 2
    n = min(len(f), S.shape[1]); return x, f[:n], S[:, :n]
def pair(t):
    (x, f, S), (_, g, T) = look(t[0]), look(t[1]); n = min(len(f), len(g)); f, g, S, T = f[:n], g[:n], S[:, :n], T[:, :n]; loud = S.sum(0) > np.percentile(S.sum(0), 95) * 1e-3
    r = lambda S: 10 * np.log10((S[26:].sum(0) + 1e-9) / (S[2:16].sum(0) + 1e-9)); hum = (f > 0) & loud & (r(S) < -16); vow = (f > 0) & loud & (r(S) > -8); e = np.flatnonzero(np.diff(np.r_[0, hum.astype(int), 0]))
    keep = np.zeros(n, bool); [keep.__setitem__(slice(i, j), True) for i, j in zip(e[::2], e[1::2]) if j - i >= 12]; out = r(T)
    s = f"{t[1].split('/')[-1]:<30} hums {keep.sum() / 100:5.1f} s: still hums {100 * (out[keep] < -14).mean():3.0f}%, opened up {100 * (out[keep] > -8).mean():3.0f}%, brightness {np.median(r(S)[keep]):.0f} -> {np.median(out[keep]):.0f} dB, unvoiced {100 * (g[keep] == 0).mean():.0f}%;  vowels {np.median(r(S)[vow]):.0f} -> {np.median(out[vow]):.0f}"
    if same:
        M = librosa.filters.mel(sr=16000, n_fft=512, n_mels=60, fmax=7600); A, B = (10 * np.log10(M @ s + 1e-6) for s in (S, T)); A, B = (np.maximum(q, q.max() - 65) for q in (A, B)); d = np.abs((A - A[:, loud].mean()) - (B - B[:, loud].mean())).mean(0); s += f";  apart {d[loud].mean():.2f} dB, in hums {d[keep].mean():.2f}"
    return s
with ThreadPoolExecutor(6) as ex:
    for l in ex.map(pair, zip(a[::2], a[1::2])): print(l)
