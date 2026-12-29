"""Fits a voice to one person. The voice model has only ever heard itself; this teaches it what YOU sound like.

    train.py --voice V.pth --target FOLDER_OF_ITS_RECORDINGS --you YOUR_RECORDING.wav... --out NEW.pth [--minutes 2]

A voice speaks its own recordings well, because those are what it learned. So the untouched voice is the teacher:
it listens to a recording of itself and writes down how it would say it. The pupil is a copy that hears the same words
in your sounds and has to write down the same thing. Only the part that listens learns (enc_p). The part that draws the
wave stays as it was, so the voice cannot get worse at being itself.

"Your sounds" are made in three ways, because nobody recorded you saying the same sentences:
  you    every sound is swapped for the nearest one in your recording, as kNN-VC does
  shift  the sentence comes from a smaller or bigger person, through another microphone
  own    the recording itself, so nothing is forgotten
Every example ends in the middle of speech, because the live engine never hears the future.

Prints one JSON line at a time for the app: {"stage", "done", "of", ...}.
"""
import argparse, copy, glob, hashlib, json, math, os, random, sys, time, warnings; warnings.filterwarnings("ignore")
import numpy as np, librosa, soxr, torch, torch.nn.functional as F
import nets
from rvc.lib.algorithm.synthesizers import Synthesizer
from rvc.lib.predictors.RMVPE import RMVPE0Predictor
MODELS = nets.APPLIO + r"\rvc\models"; dev = "cuda"
CTX, LAST = 100, 64  # content frames of 20 ms the engine hears, and pitch frames of 10 ms at the end that count
torch.set_float32_matmul_precision("high")
def tell(stage, done, of, **k): print(json.dumps(dict(stage=stage, done=done, of=of, **k)), flush=True)

p = argparse.ArgumentParser(); a = p.add_argument
a("--voice", required=True); a("--target", required=True); a("--you", nargs="+", required=True); a("--out", required=True)
a("--minutes", type=float, default=2); a("--batch", type=int, default=16); a("--lr", type=float, default=1e-4); a("--seed", type=int, default=1)
o = p.parse_args(); random.seed(o.seed); torch.manual_seed(o.seed)

# ---- the voice
small = torch.load(o.voice, map_location="cpu", weights_only=True); sr = int(list(small["config"])[-1])
if small["weight"]["enc_p.emb_phone.weight"].shape[1] != 768: sys.exit("This is a first generation RVC voice. Only version 2 can be fitted.")
g = Synthesizer(*nets.CONFIGS[sr], use_f0=True, text_enc_hidden_dim=768)
teacher = g.enc_p; teacher.load_state_dict({k[6:]: v.float() for k, v in small["weight"].items() if k.startswith("enc_p.")}); teacher.to(dev).eval().requires_grad_(False)
pupil = copy.deepcopy(teacher).train().requires_grad_(True); del g
embed = torch.no_grad()(nets.Embedder(MODELS + r"\embedders\contentvec", True).to(dev)); rm = RMVPE0Predictor(MODELS + r"\predictors\rmvpe.pt", dev)
@torch.no_grad()
def pitch(x): return rm.decode(rm.mel2hidden(rm.mel_extractor(torch.tensor(x, device=dev, dtype=torch.float32)[None]))[0].cpu().numpy(), .03)

# ---- its recordings, as one long timeline
files = sorted(f for f in glob.glob(os.path.join(o.target, "**", "*"), recursive=True) if f.lower().endswith((".wav", ".flac", ".mp3")))
key = hashlib.sha1(json.dumps([[f, os.path.getsize(f), os.path.getmtime(f)] for f in files] + [4]).encode()).hexdigest()[:16]; cache = os.path.join(os.path.dirname(os.path.abspath(o.out)), f"studied-{key}.npz")
if os.path.exists(cache): z = np.load(cache); wave, tune = z["wave"], z["tune"]
else:
    wave, tune, rest = [], [], random.Random(1)
    for i, f in enumerate(files):
        x = librosa.load(f, sr=16000)[0]; top = np.abs(x).max(initial=0)
        if len(x) < 16000 or top < 1e-3: continue
        x = x * min(1, .8 / top); n = math.ceil((len(x) + 16000 * rest.uniform(.15, .5)) / 320) * 2; x = np.pad(x, (0, n * 160 - len(x))); f0 = pitch(x); wave.append(x); tune.append(np.pad(f0, (0, max(0, n - len(f0))))[:n])
        if i % 10 == 0: tell("Studying the voice", i, len(files))
    if sum(map(len, wave)) < 16000 * 60: sys.exit("This folder holds less than a minute of recordings. Choose the folder the voice was made from.")
    wave, tune = (np.concatenate(v).astype("f4") for v in (wave, tune))
    for old in glob.glob(os.path.join(os.path.dirname(cache), "studied-*.npz")): os.remove(old)
    np.savez(cache, wave=wave, tune=tune)
N = len(tune); LO, TUNE = torch.tensor(wave, device=dev), torch.tensor(tune, device=dev)
RATES = [.74, .82, .9, 1.1, 1.22]; WARP = {r: torch.tensor(soxr.resample(wave, 16000 * r, 16000), device=dev) for r in RATES}  # below 1: smaller and higher

# ---- your sounds
you, tones = [], []; L = 320 * CTX + 80
for i, f in enumerate(o.you):
    tell("Studying you", i, len(o.you)); x = librosa.load(f, sr=16000)[0].astype("f4"); e = np.sqrt(np.convolve(x ** 2, np.ones(320) / 320, "same")); loud = np.percentile(e, 95) * .03; f0 = pitch(x); tones.append(f0[f0 > 0])
    at = list(range(0, len(x) - L + 1, 24000))
    for k in range(0, len(at), 16):
        for s, q in zip(at[k:], embed(torch.tensor(np.stack([x[s:s + L] for s in at[k:k + 16]]), device=dev))): you.append(q[10:90][torch.tensor(e[s + 160 + 320 * np.arange(10, 90)] > loud, device=dev)])
tones = np.concatenate(tones)
if not you or sum(map(len, you)) < 500 or len(tones) < 200: sys.exit("There is too little speech in your recordings. Read some more sentences.")
you = torch.cat(you); near = F.normalize(you, dim=1)
tell("Studying you", 1, 1, target_pitch=float(np.median(tune[tune > 0])), your_pitch=float(np.median(tones)))

def cut(x, end, n): w = x[max(0, end + 80 - n):end + 80]; return F.pad(w, (n - len(w), 0))
def lesson(b):
    """The recording as it is, the same words in other sounds, and the pitch."""
    e = torch.randint(CTX, N // 2 - 8, (b,)) * 2; ws, how, heard = [], [], [None] * b
    for q in e.tolist():
        u = random.random(); kind = "own" if u < .25 else "shift" if u < .5 else "you"; how.append(kind); r = random.choice(RATES) if kind == "shift" else 1.0
        w = cut(LO if r == 1.0 else WARP[r], int(q * 160 / r), 320 * round(CTX / r) + 80)
        if random.random() < .5: w = w + torch.randn_like(w) * w.std() * 10 ** (-random.uniform(25, 50) / 20)
        if kind != "own" or random.random() < .3:  # another microphone: a random gentle tone curve
            S = torch.fft.rfft(w.float()); c = F.interpolate(torch.randn(1, 1, 7, device=dev) * 3.0, size=S.shape[0], mode="linear", align_corners=True)[0, 0]; w = torch.fft.irfft(S * 10 ** (c / 20), n=len(w))
        ws.append(w * 10 ** (random.uniform(-10, 4) / 20))
    for n in {len(w) for w in ws}:
        at = [i for i, w in enumerate(ws) if len(w) == n]
        for i, z in zip(at, embed(torch.stack([ws[i] for i in at]))): heard[i] = z if len(z) == CTX else F.interpolate(z.T[None], size=CTX, mode="linear", align_corners=False)[0].T
    for i in (i for i, k in enumerate(how) if k == "you"):
        z = heard[i]; swap = you[(F.normalize(z, dim=1) @ near.T).topk(random.choice((1, 2, 4)), 1)[1]].mean(1); mix = random.choice((1.0, 1.0, .7)); heard[i] = swap * mix + z * (1 - mix)
    f0 = TUNE[e[:, None].to(dev) + torch.arange(-2 * CTX, 0, device=dev)]; m = 1127 * torch.log(1 + f0 / 700); lo, hi = (1127 * math.log(1 + v / 700) for v in (50, 1100))
    return embed(torch.stack([cut(LO, q * 160, L) for q in e.tolist()])), torch.stack(heard), torch.where(f0 > 0, ((m - lo) * 254 / (hi - lo) + 1).round().clamp(1, 255), torch.ones_like(m)).long()

opt = torch.optim.AdamW(pupil.parameters(), o.lr, betas=(.8, .99), eps=1e-9); size = torch.full((o.batch,), 2 * CTX, device=dev); begin = time.time(); step = 0; log = []
while (part := (time.time() - begin) / 60 / o.minutes) < 1:
    opt.param_groups[0]["lr"] = o.lr * min(1, (step + 1) / 100) * (.15 + .425 * (1 + math.cos(math.pi * part)))
    own, heard, tones = lesson(o.batch)
    with torch.autocast("cuda", torch.bfloat16):
        with torch.no_grad(): mt, lt, _ = teacher(own.repeat_interleave(2, 1), tones, size)
        m, l, _ = pupil(heard.repeat_interleave(2, 1), tones, size)
    mt, lt, m, l = (v[:, :, -LAST:].float() for v in (mt, lt, m, l)); loss = (l - lt - .5 + .5 * (torch.exp(2 * lt) + (mt - m) ** 2) * torch.exp(-2 * l)).mean()
    opt.zero_grad(); loss.backward(); torch.nn.utils.clip_grad_norm_(pupil.parameters(), 1000); opt.step(); step += 1; log.append(loss.detach())
    if step == 10 or step % 50 == 0: tell("Training", round(part, 4), 1, step=step, kl=round(float(torch.stack(log[-50:]).mean()), 5))

for k, v in pupil.state_dict().items():
    if not torch.isfinite(v).all(): sys.exit("The training went wrong. Please try again.")
    small["weight"]["enc_p." + k] = v.half().cpu().contiguous()
small["info"] = f"fitted, {step} steps"; torch.save(small, o.out + ".part"); os.replace(o.out + ".part", o.out); tell("Done", 1, 1, steps=step)
