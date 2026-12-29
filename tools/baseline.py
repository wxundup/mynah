"""The usual Python real-time RVC pipeline (Applio's), for comparison. baseline.py BLOCK_S EXTRA_S FADE_S OUT_TAG"""
import os, sys, types; A = r"D:\VoiceTraining\bratty-warm\applio"; os.chdir(A); sys.path.insert(0, A)
import numpy as np, librosa, soundfile as sf, torch
from rvc.realtime.core import VoiceChanger
b, extra, fade, tag = float(sys.argv[1]), float(sys.argv[2]), float(sys.argv[3]), sys.argv[4]; B = r"D:\Repos\Voices\BrattyWarm\BrattyWarm"; n = int(b * 48000)
vc = VoiceChanger(n, fade, extra, B + ".pth", B + ".index", "rmvpe", "contentvec", silent_threshold=-90)
kw = dict(index_rate=.5, protect=.33); vc.warmup(**kw); ms = []
for f in ("male_calm", "female_lively"):
    x, _ = librosa.load(r"D:\VoiceTraining\bratty-warm\test_in\%s.wav" % f, sr=48000); L = len(x); x = np.pad(x, (0, 3 * n)); out = []
    for i in range(0, len(x) - n + 1, n):
        y, _, t = vc.on_request(x[i:i + n].astype("f4"), **kw); out.append(y); ms.append(t[1])
    y = np.concatenate(out); w = min(len(y), L); c = np.correlate(np.abs(librosa.resample(y[:w], orig_sr=48000, target_sr=1000)), np.abs(librosa.resample(x[:w], orig_sr=48000, target_sr=1000)), "full"); m = w * 1000 // 48000
    lag = int(np.argmax(c)) - (len(c) // 2); lag = max(lag, 0) * 48; sf.write(r"D:\Repos\mynah\tools\out\q\base_%s_%s.wav" % (f, tag), y[lag:], 48000); print(f, "held back %d ms" % (lag // 48))
print("%s: p50 %.1f ms  p99 %.1f ms per block of %d ms" % (tag, *np.percentile(ms[5:], [50, 99]), b * 1000))
