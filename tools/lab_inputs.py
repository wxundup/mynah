"""Makes test input from real people: a few minutes to learn from, and separate sentences to be judged on."""
import re, os, glob, numpy as np, librosa, soundfile as sf, json
R = "D:/Repos/mynah/tools/out/lab"
for s in ("bdl", "slt"):
    d = f"{R}/human/cmu_us_{s}_arctic"; t = dict(re.findall(r'\(\s*(\S+)\s+"(.*?)"', open(d + "/etc/txt.done.data").read())); names = sorted(t)
    get = lambda n: librosa.resample(librosa.load(f"{d}/wav/{n}.wav", sr=None)[0], orig_sr=16000, target_sr=48000)
    os.makedirs(f"{R}/in", exist_ok=True); os.makedirs(f"{R}/human_{s}", exist_ok=True); test = names[-32:]; out, meta, at = [], [], 0
    for n in test:
        x = get(n); x = x / np.abs(x).max() * .5; sf.write(f"{R}/human_{s}/{n}.wav", x, 48000); out += [x, np.zeros(14400)]; meta.append((at / 48000, (at + len(x)) / 48000, t[n])); at += len(x) + 14400
    sf.write(f"{R}/in/{s}.wav", np.concatenate(out), 48000); json.dump(meta, open(f"{R}/in/{s}.json", "w"))
    pool, n = [], 0
    for k in names[:-60]:
        x = get(k); pool.append(x / np.abs(x).max() * .5); n += len(x)
        if n > 300 * 48000: break
    sf.write(f"{R}/in/{s}_pool.wav", np.concatenate(pool), 48000); print(s, len(test), round(at / 48000), "s test,", n // 48000, "s pool")
