"""Compares a made voice with the real person, whoever talks into it.

    real.py compare HELD_OUT_DIR MODEL.pth... [--rate 0.3]   strangers say test sentences through each model
    real.py inputs                                          prepares the strangers

The strangers are volunteers who are in no training data here: three CMU Arctic speakers, and two from Expresso for the
way people really talk. Real recordings of the target that the model never saw are the yardstick, and go through the
same measures in the top row.
"""
import sys, os, glob, json, warnings; warnings.filterwarnings("ignore")
import numpy as np, librosa, soundfile as sf
R = "D:/Repos/mynah/tools/out/real/"; L = "D:/Repos/mynah/tools/out/lab/"
WHO = tuple(os.environ.get("TALKERS", "bdl slt ksp awb ex01 ex04").split())  # the target itself as a talker shows the best a model can do
def inputs():
    import re
    os.makedirs(R + "in", exist_ok=True)
    for w in WHO:
        cut = []
        if w.startswith("ex"): cut = [(librosa.load(f, sr=16000)[0], "") for f in sorted(glob.glob(R + f"held_{w}/*.wav"))[:14]]
        else:
            d = glob.glob(f"{L}human/cmu_us_{w}_arctic" if w in ("bdl", "slt") else f"{R}{w}/cmu_us_{w}_arctic")[0]; t = dict(re.findall(r'\(\s*(\S+)\s+"(.*?)"', open(d + "/etc/txt.done.data").read())); cut = [(librosa.load(f"{d}/wav/{n}.wav", sr=16000)[0], t[n]) for n in sorted(t)[-46:-32]]
        x, m, at = [], [], 0
        for y, s in cut: y = y / np.abs(y).max() * .5; m.append((at / 16000, (at + len(y)) / 16000, s)); x += [y, np.zeros(4800)]; at += len(y) + 4800
        sf.write(f"{R}in/{w}.wav", np.concatenate(x), 16000); json.dump(m, open(f"{R}in/{w}.json", "w")); print(w, round(at / 16000), "s")
def show(n, o): print(f"{n:<20}", " ".join(f"{k} {v:6.3f}" for k, v in o.items()), flush=True)
def pieces(x, sr, cut): return [x[int(a * sr):int(b * sr)] for a, b, _ in cut]
def frames(x):
    """Spectra of the loud moments, each at the same loudness: what a voice is made of, moment by moment."""
    S = librosa.power_to_db(librosa.feature.melspectrogram(y=x, sr=48000, n_fft=2048, hop_length=480, n_mels=80, fmax=16000), top_db=None); e = S.mean(0); return (S - e)[:, e > np.percentile(e, 95) - 30].T
def apart(a, b):
    """Frechet distance between two clouds of spectra, per band: 0 when they are alike in the middle and in their variety."""
    from scipy.linalg import sqrtm
    A, B = np.cov(a.T), np.cov(b.T); return float((((a.mean(0) - b.mean(0)) ** 2).sum() + np.trace(A + B - 2 * sqrtm(A @ B).real)) / a.shape[1])
def details(p):
    import voicelab as V
    return V.describe(p.astype("f4"), 48000)
def compare(held, models, rate):
    """Every model speaks through the live engine, in blocks and without knowing the future, as in a call."""
    import subprocess, voicelab as V, words as W, parselmouth as pm
    from concurrent.futures import ProcessPoolExecutor
    env = dict(os.environ, MYNAH_DATA=R + "data"); cli = "D:/Repos/mynah/target/quick/mynah-cli.exe"; down = lambda x: librosa.resample(x, orig_sr=48000, target_sr=16000)
    real = [librosa.load(f, sr=48000)[0] for f in sorted(glob.glob(held + "/*.wav"))]; taught = [librosa.load(f, sr=48000)[0] for f in sorted(glob.glob(held.replace("held_", "clips_") + "/*.wav"))]
    unit = lambda v: v / np.linalg.norm(v); tgt = unit(np.mean([V.speaker(down(x)) for x in taught], 0)); cloud = np.concatenate([frames(x) for x in real])
    hz = lambda x, sr: np.median((lambda f: f[f > 0])(pm.Sound(x.astype("f8"), sr).to_pitch_ac(.01, 65, pitch_ceiling=600).selected_array["frequency"])); goal = np.median([hz(x, 48000) for x in real])
    def spread(x, sr): f = pm.Sound(x.astype("f8"), sr).to_pitch_ac(.01, 65, pitch_ceiling=600).selected_array["frequency"]; f = 12 * np.log2(f[f > 0]); return np.percentile(f, 84) - np.percentile(f, 16)
    lively = spread(np.concatenate(taught), 48000); melody = float(os.environ.get("MELODY", 0))  # 1: as much melody as the target has, 0: the talker's own
    def heard(z): return W.norm(" ".join(t["text"] for t in W.p([{"raw": q, "sampling_rate": 16000} for q in z], batch_size=8)))
    src = {w: (librosa.load(f"{R}in/{w}.wav", sr=16000)[0], json.load(open(f"{R}in/{w}.json"))) for w in WHO}; base = {w: heard(pieces(x, 16000, c)) for w, (x, c) in src.items()}; self_ = {w: unit(np.mean([V.speaker(q) for q in pieces(x, 16000, c)], 0)) for w, (x, c) in src.items()}
    with ProcessPoolExecutor(6) as ex:
        def row(parts, whole, me=None):
            D = [d for d in ex.map(details, parts[:6]) if d]; z = [down(p) for p in parts]; w = down(whole)
            o = dict(like=float(V.speaker(w) @ tgt), each=float(np.mean([V.speaker(q) @ tgt for q in z])), leak=float(V.speaker(w) @ me) if me is not None else float("nan"), apart=apart(frames(whole), cloud), mos=np.mean([V.mos(q[:80000]) for q in z]))
            o.update({k: np.nanmean([d[k] for d in D]) for k in ("hnr", "jitter", "shimmer", "ap2k", "ap4k", "ap7k", "wob")}); return o, z
        half = np.concatenate([frames(x) for x in real[::2]]), np.concatenate([frames(x) for x in real[1::2]]); o, _ = row(real[:12], np.concatenate(real)); o["apart"] = apart(*half); show("the real person", o)
        for m in models:
            name = os.path.basename(m)[:-4]; subprocess.run([cli, "import", m, "--name", name], env=env, check=True, capture_output=True); rows = []; made = sorted(glob.glob(R + "data/voices/*/"), key=os.path.getmtime)[-1].replace(chr(92), "/").rstrip("/").split("/")[-1]
            for w, (x, cut) in src.items():
                f = f"{R}out/{name}_{w}.wav"; r = subprocess.run([cli, "render", made, f"{R}in/{w}.wav", f, "--block", "20", "--look", "20", "--fade", "10", "--similarity", str(rate), "--center", f"{hz(x, 16000):.1f}", "--range", f"{np.clip(lively / spread(x, 16000), .6, 2) ** melody:.2f}", "--pitch", f"{12 * np.log2(goal / hz(x, 16000)):.2f}"], env=env, capture_output=True, text=True)
                if r.returncode: sys.exit(r.stderr)
                y = librosa.load(f, sr=48000)[0]; o, z = row(pieces(y, 48000, cut), y, self_[w]); o["lost"] = 100 * W.dist(base[w], heard(z)) / len(base[w]); rows.append(o)
                if "--each" in sys.argv: show(f"  {name} {w}", o)
            show(name, {k: np.mean([q[k] for q in rows]) for k in rows[0]})
if __name__ == "__main__":
    a = sys.argv[1:]; os.makedirs(R + "out", exist_ok=True); rate = float(a[a.index("--rate") + 1]) if "--rate" in a else 0.3; a = [v for i, v in enumerate(a) if not v.startswith("--") and (i == 0 or a[i - 1] != "--rate")]
    inputs() if a[0] == "inputs" else compare(a[1], a[2:], rate)
