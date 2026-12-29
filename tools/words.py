"""How many words get lost: listens to converted test sentences and compares with what was really said. words.py FILE_bdl.wav..."""
import json, sys, re, librosa, torch, warnings; warnings.filterwarnings("ignore")
from transformers import pipeline
import logging; logging.disable(logging.WARNING)
p = pipeline("automatic-speech-recognition", model="nvidia/parakeet-tdt-0.6b-v3", device=0)
def norm(t): return re.sub(r"[^a-z' ]", " ", t.lower()).split()
def dist(a, b):
    d = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        q, d[0] = d[0], i
        for j, y in enumerate(b, 1): q, d[j] = d[j], min(d[j] + 1, d[j - 1] + 1, q + (x != y))
    return d[-1]
for f in sys.argv[1:] if __name__ == "__main__" else []:
    x = librosa.load(f, sr=16000)[0]; cut = json.load(open(f"D:/Repos/mynah/tools/out/lab/in/{f[-7:-4]}.json")); parts = [x[max(0, int((a - .1) * 16000)):int((b + .15) * 16000)] for a, b, _ in cut]
    out = p([{"raw": q, "sampling_rate": 16000} for q in parts], batch_size=16); e = n = 0
    for (_, _, t), o in zip(cut, out): a, b = norm(t), norm(o["text"]); e += dist(a, b); n += len(a)
    print(f"{f.split('/')[-1]:<34} words wrong {100 * e / n:.1f}% of {n}", flush=True)
