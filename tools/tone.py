"""Compares each effect preset with the untouched voice: level, peaks and the balance of tones."""
import sys, numpy as np, soundfile as sf
from scipy.signal import welch
base = None
for f in sys.argv[1:]:
    x, sr = sf.read(f); act = np.abs(x) > 1e-3
    fr, p = welch(x, sr, nperseg=4096); e = [80, 160, 320, 640, 1280, 2560, 5120, 10240, 20000]
    b = np.array([10 * np.log10(p[(fr >= a) & (fr < c)].mean() + 1e-14) for a, c in zip(e, e[1:])]); rms = 20 * np.log10(np.sqrt((x[act] ** 2).mean())); b = b - 10 * np.log10(np.mean(x ** 2))
    if base is None: base = b
    q = np.sort(np.abs(x)); print(f"{f.split('/')[-1]:<28} level {rms:6.1f} dB  peak {np.abs(x).max():.2f}  tone change {np.round(b - base, 1)}")
