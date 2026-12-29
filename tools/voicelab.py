"""Measures what separates a living voice from a converted one. voicelab.py FILE_OR_FOLDER... (add --mos for a naturalness score, --target DIR for likeness)

jitter, shimmer  how much one vocal cord cycle differs from the next, in length and in strength (%)
hnr              tone against breath noise (dB). Too high sounds buzzy and synthetic
ap*              share of noise in a band, 0 dB is all noise
wob              how much loudness flickers 10 to 50 times a second (dB)
"""
import sys, os, glob, json, warnings; warnings.filterwarnings("ignore")
import numpy as np, librosa, parselmouth as pm, pyworld as pw
from parselmouth.praat import call
from scipy.signal import butter, sosfiltfilt

def describe(x, sr):
    s = pm.Sound(x.astype("f8"), sr); p = call(s, "To Pitch", 0, 60, 600); f = p.selected_array["frequency"]; f = f[f > 0]
    if len(f) < 30: return {}
    lo, hi = max(60, np.percentile(f, 2) * .8), min(600, np.percentile(f, 98) * 1.25)
    pp = call(s, "To PointProcess (periodic, cc)", lo, hi); h = call(s, "To Harmonicity (cc)", .01, 60, .1, 1.0)
    o = dict(f0=np.median(f), jitter=100 * call(pp, "Get jitter (local)", 0, 0, 1e-4, .02, 1.3), shimmer=100 * call([s, pp], "Get shimmer (local)", 0, 0, 1e-4, .02, 1.3, 1.6), hnr=call(h, "Get mean", 0, 0))
    y = librosa.resample(x, orig_sr=sr, target_sr=48000).astype("f8"); f0, t = pw.harvest(y, 48000, f0_floor=60, f0_ceil=600); ap = pw.d4c(y, f0, t, 48000); v = f0 > 0; v &= np.roll(v, 3) & np.roll(v, -3); hz = np.linspace(0, 24000, ap.shape[1])
    for n, a, b in (("ap2k", 1500, 3000), ("ap4k", 3000, 6000), ("ap7k", 6000, 9000)): o[n] = 20 * np.log10(ap[v][:, (hz >= a) & (hz < b)] + 1e-9).mean()
    e = librosa.feature.rms(y=y, frame_length=480, hop_length=240, center=True)[0]; L = 20 * np.log10(e + 1e-5); w = sosfiltfilt(butter(2, [10, 50], "band", fs=200, output="sos"), L); vv = np.interp(np.arange(len(L)) * .005, t, v.astype(float)) > .99
    o["wob"] = w[vv].std(); S = np.abs(librosa.stft(y, n_fft=2048)) ** 2; hz = librosa.fft_frequencies(sr=48000); o["top"] = 10 * np.log10(S[hz > 12000].sum() / S.sum() + 1e-12)
    return o

def files(a): return sorted(glob.glob(os.path.join(a, "*.wav"))) if os.path.isdir(a) else [a]
_mos = _spk = None
def mos(x16):
    global _mos; import torch
    if _mos is None: _mos = torch.hub.load("tarepan/SpeechMOS:v1.2.0", "utmos22_strong", trust_repo=True).cuda().eval()
    with torch.no_grad(): return float(_mos(torch.tensor(x16, dtype=torch.float32)[None].cuda(), 16000))
def speaker(x16):
    global _spk; import torch
    if _spk is None:
        from speechbrain.inference.speaker import EncoderClassifier; from speechbrain.utils.fetching import LocalStrategy
        _spk = EncoderClassifier.from_hparams(r"D:/VoiceTraining/bratty-warm/ecapa", savedir=r"D:/Repos/mynah/tools/out/lab/ecapa", run_opts={"device": "cuda"}, local_strategy=LocalStrategy.COPY)
    v = _spk.encode_batch(torch.tensor(x16, dtype=torch.float32)[None])[0, 0]; return (v / v.norm()).cpu().numpy()
def centroid(d, n=60):
    f = files(d); c = np.mean([speaker(librosa.load(p, sr=16000)[0]) for p in f[::max(1, len(f) // n)]], 0); return c / np.linalg.norm(c)

if __name__ == "__main__":
    a = sys.argv[1:]; want = "--mos" in a; a = [v for v in a if v != "--mos"]; tgt = None; limit = 16
    if "--target" in a: i = a.index("--target"); tgt = centroid(a[i + 1]); del a[i:i + 2]
    src = None
    if "--from" in a: i = a.index("--from"); src, up = a[i + 1], 2 ** (float(a[i + 2]) / 12); del a[i:i + 3]; q = librosa.load(src, sr=16000)[0].astype("f8"); want_f = pw.harvest(q, 16000, f0_floor=60, f0_ceil=400)[0] * up
    for p in a:
        cut = f"D:/Repos/mynah/tools/out/lab/in/{p[-7:-4]}.json"
        if os.path.isfile(p) and os.path.exists(cut): x, sr = librosa.load(p, sr=None); parts = [(x[int(a * sr):int(b * sr)], sr) for a, b, _ in json.load(open(cut))][::2]
        else: fs = files(p); parts = [librosa.load(f, sr=None) for f in fs[::max(1, len(fs) // limit)][:limit]]
        R = []
        for x, sr in parts:
            r = describe(x, sr)
            if not r: continue
            z = librosa.resample(x, orig_sr=sr, target_sr=16000)
            if want: r["mos"] = np.mean([mos(z[i:i + 80000]) for i in range(0, max(1, len(z) - 40000), 80000)])
            if tgt is not None: r["like"] = float(speaker(z) @ tgt)
            R.append(r)
        if not R: print(p, "has no speech"); continue
        if src:  # how far the pitch that comes out is from the one that was asked for
            q = librosa.load(p, sr=16000)[0].astype("f8"); f = pw.harvest(q, 16000, f0_floor=80, f0_ceil=600)[0]; n = min(len(f), len(want_f)); v = (f[:n] > 0) & (want_f[:n] > 0); c = np.abs(1200 * np.log2(f[:n][v] / want_f[:n][v])); R[0]["cents"] = np.median(c); R[0]["jumps"] = 100 * np.mean(c > 300)
        print(f"{'/'.join(p.replace(chr(92), '/').rstrip('/').split('/')[-2:])[-34:]:<34}", "  ".join(f"{k} {np.nanmean([r[k] for r in R if k in r]):.2f}" for k in R[0]), flush=True)
