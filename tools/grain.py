"""Measures grain. grain.py FILE...  (converted speech, or any recording of a person to compare with)

seam   how much louder the sound above 2 kHz flickers at 50 Hz and its multiples (the rate of 20 ms blocks) than at the rates in between (dB, a person is near 0)
rough  loudness flicker of voiced sound at 30 to 150 Hz that does not follow the vocal cords (%): the roughness that is heard as grain
hnr    tone against noise (dB), jitter / shimmer: change from one cycle of the vocal cords to the next (%)
moves  how far the melody moves (semitones, 10th to 90th percentile)
mos    predicted naturalness, 1 to 5, average over pieces of 5 seconds
"""
import sys, warnings; warnings.filterwarnings("ignore")
import numpy as np, librosa, parselmouth as pm
from scipy.signal import butter, sosfiltfilt
from concurrent.futures import ProcessPoolExecutor
import voicelab as V

def grain(p):
    x, sr = librosa.load(p, sr=48000); x = x.astype("f8"); o = {}
    f = pm.Sound(x, sr).to_pitch_ac(.01, 70, very_accurate=False, pitch_ceiling=600).selected_array["frequency"]; v = f[f > 0]; o["f0"] = np.median(v); o["moves"] = 12 * np.log2(np.percentile(v, 90) / np.percentile(v, 10))
    hi = sosfiltfilt(butter(4, 2000, "high", fs=sr, output="sos"), x); e = np.abs(hi).reshape(-1, 48).mean(1) if len(hi) % 48 == 0 else np.abs(hi[:len(hi) // 48 * 48]).reshape(-1, 48).mean(1) # one value per ms
    slow = np.convolve(e, np.hanning(41) / np.hanning(41).sum(), "same"); r = np.where(slow > np.percentile(slow, 40), e / (slow + 1e-6) - 1, 0)
    P = np.zeros(1001); n = 2000
    for i in range(0, len(r) - n, n // 2): P += np.abs(np.fft.rfft(r[i:i + n] * np.hanning(n))) ** 2
    at = lambda h: P[int(h * 2) - 1:int(h * 2) + 2].mean(); o["seam"] = 10 * np.log10(np.mean([at(h) / np.mean([at(h - 7), at(h - 4), at(h + 4), at(h + 7)]) for h in (50, 100, 150)]))
    m = sosfiltfilt(butter(4, [300, 3000], "band", fs=sr, output="sos"), x); from scipy.signal import hilbert
    vv = np.repeat(f > 0, 480); A = np.abs(hilbert(m)); a2 = sosfiltfilt(butter(4, 60, "low", fs=sr, output="sos"), A); b = sosfiltfilt(butter(4, 25, "low", fs=sr, output="sos"), A)
    k = min(len(vv), len(A)); ok = vv[:k] & (b[:k] > np.percentile(b, 50)); o["rough"] = 100 * np.sqrt(np.mean(((a2[:k] - b[:k]) / b[:k])[ok] ** 2)); d = V.describe(x.astype("f4"), sr); o.update({k: d[k] for k in ("hnr", "jitter", "shimmer", "ap4k") if k in d}); return o

if __name__ == "__main__":
    fs = sys.argv[1:]
    with ProcessPoolExecutor(4) as ex: R = list(ex.map(grain, fs))
    for p, o in zip(fs, R):
        z = librosa.load(p, sr=16000)[0]; o["mos"] = np.mean([V.mos(z[i:i + 80000]) for i in range(0, len(z) - 40000, 80000)])
        print(f"{p.replace(chr(92), '/').split('/')[-1][:26]:<26}", "  ".join(f"{k} {v:6.2f}" for k, v in o.items()), flush=True)
