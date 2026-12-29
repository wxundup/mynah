"""Words lost in a file without a script: compares with what is heard in a clean recording. said.py CLEAN.wav FILE..."""
import sys, librosa, difflib; import words as W
def hear(f): x = librosa.load(f, sr=16000)[0]; return W.norm(" ".join(o["text"] for o in W.p([{"raw": x[i:i + 160000], "sampling_rate": 16000} for i in range(0, len(x), 160000)], batch_size=8)))
ref = hear(sys.argv[1])
for f in sys.argv[2:]:
    h = hear(f); extra = sum(j2 - j1 for op, _, _, j1, j2 in difflib.SequenceMatcher(None, ref, h).get_opcodes() if op == "insert"); print(f"{f.split('/')[-1]:<26} words wrong {100 * W.dist(ref, h) / len(ref):5.1f}% of {len(ref)}, added {extra}", flush=True)
