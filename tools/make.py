"""Makes a voice from a few recordings of one person.

    make.py --clips FILE_OR_FOLDER... --people VOLUNTEERS.tar.gz --out NEW.pth [--you YOUR_RECORDING.wav...] [--minutes 20]

It starts from RVC's open base model, which learned to speak from many volunteers, and teaches it this one person. The
usual way to do that leaves two gaps between training and use, and both are heard as an artificial voice:

  The listener only ever hears the person themselves. In use it hears a stranger. So here most examples come in the
  sounds of somebody else: real volunteers (LibriVox readers), the user, a smaller or bigger throat, another microphone.
  The answer is always the real recording, so whoever talks, the voice comes out as the person in the clips.

  The part that draws the wave only ever gets perfect instructions, taken from the real recording. In use it gets the
  listener's guess. So here half of the examples go the way they will go in use, and a critic that knows the real
  recordings compares the result with them.

Writes NEW.pth and NEW.index. Prints one JSON line at a time for the app: {"stage", "done", "of", ...}.
"""
import argparse, glob, io, json, math, os, random, struct, sys, tarfile, time, warnings; warnings.filterwarnings("ignore")
import numpy as np, librosa, soundfile as sf, soxr, torch, torch.nn.functional as F
from scipy.signal import butter, sosfiltfilt
dev = "cuda"; KINDS = (".wav", ".flac", ".mp3", ".ogg", ".m4a")
CTX, T, SEG = 100, 200, 36  # content frames of 20 ms that are heard, the same in pitch frames of 10 ms, and frames that become sound
def tell(stage, done, of, **k): print(json.dumps(dict(stage=stage, done=done, of=of, **k)), flush=True)

# ---- the clips
def find(paths):
    out = []
    for p in paths: out += sorted(f for f in glob.glob(os.path.join(glob.escape(p), "**", "*"), recursive=True) if f.lower().endswith(KINDS)) if os.path.isdir(p) else [p]
    return out
def db(x): return 20 * np.log10(np.maximum(x, 1e-6))
def study(f):
    """One recording: the parts with speech at 48 kHz, all equally loud, and what is wrong with it if it cannot be used."""
    try: x, sr = sf.read(f, dtype="float32", always_2d=True); x = x.mean(1)
    except Exception:
        try: x, sr = librosa.load(f, sr=None)
        except Exception: return [], dict(seconds=0, note="could not be opened")
    if len(x) < sr // 2: return [], dict(seconds=0, note="is shorter than half a second")
    clipped = float(np.mean(np.abs(x) > .985 * max(np.abs(x).max(), 1e-6))) if np.abs(x).max() > .9 else 0.0
    S = np.abs(librosa.stft(x, n_fft=2048)) ** 2; hz = np.fft.rfftfreq(2048, 1 / sr); loud = S.sum(0); P = S[:, loud > np.percentile(loud, 60)].mean(1); base = P[(hz > 200) & (hz < 4000)].mean()
    above = hz[P > base * 1e-6]; top = float(above.max()) if len(above) else 0.0  # the highest tone there is
    x = soxr.resample(x, sr, 48000) if sr != 48000 else x; x = sosfiltfilt(butter(4, 50, "high", fs=48000, output="sos"), x).astype("f4")
    e = db(np.sqrt(np.convolve(x ** 2, np.ones(1440) / 1440, "same"))[::480]); voice = np.percentile(e, 90); still = np.percentile(e, 5)
    if voice < -60: return [], dict(seconds=0, note="is almost silent")
    on = e > max(voice - 32, still + 6 if voice - still > 15 else -99); on = np.convolve(on, np.ones(25), "same") > 0  # a quarter of a second around speech
    edge = np.flatnonzero(np.diff(np.r_[0, on.astype(int), 0])); parts = [(a, b) for a, b in zip(edge[::2], edge[1::2]) if b - a > 40]; seconds = sum(b - a for a, b in parts) / 100
    talk = np.concatenate([e[a:b] for a, b in parts]) if parts else e; level = 10 * np.log10(np.mean(10 ** (talk[talk > voice - 20] / 10))); o = dict(seconds=round(seconds, 1), noise=round(float(voice - still), 1), top=round(top), clipped=round(100 * clipped, 3))
    if seconds < 1: o["note"] = "has no speech in it"
    elif voice - still < 18 and len(e) > 300: o["note"] = "has music or noise behind the voice"; parts = []
    elif clipped > .004: o["note"] = "is distorted, it was recorded too loud"; parts = []
    elif top < 5500: o["note"] = "sounds like a phone call"
    gain = 10 ** ((-22 - level) / 20); out = []
    for a, b in parts:
        y = x[a * 480:b * 480] * gain; n = min(480, len(y) // 4); y[:n] *= np.linspace(0, 1, n); y[-n:] *= np.linspace(1, 0, n); out.append(y * min(1, .95 / max(np.abs(y).max(), 1e-6)))
    return out, o

if __name__ == "__main__":
    p = argparse.ArgumentParser(); a = p.add_argument
    a("--clips", nargs="*", default=[]); a("--list", help="a JSON file with the clips, for when there are many"); a("--finish", help="stop early and keep the voice once this file exists"); a("--people"); a("--you", nargs="*", default=[]); a("--out"); a("--check", action="store_true"); a("--minutes", type=float, default=20); a("--batch", type=int, default=0, help="examples at a time, chosen by the free memory when left out"); a("--lr", type=float, default=1e-4); a("--seed", type=int, default=1); a("--steps", type=int, default=0)
    a("--plain", action="store_true", help="the usual RVC training, to compare with"); a("--through", type=float, default=.5, help="share of the examples that go the way they go in use"); a("--other", type=float, default=.75, help="share of the examples in somebody else's sounds")
    o = p.parse_args(); random.seed(o.seed); torch.manual_seed(o.seed)
    if o.plain: o.through = o.other = 0.0
    if o.list: o.clips += json.load(open(o.list, encoding="utf8"))
    files = find(o.clips); parts, report = [], []
    for i, f in enumerate(files):
        y, r = study(f); parts.append(y); report.append(dict(file=os.path.basename(f), used=bool(y), **r)); tell("Checking the clips", i + 1, len(files))
    # Muffled recordings would teach it a muffled voice, so they are only used when there is little else.
    long = lambda y: sum(map(len, y)) / 48000; dull = [i for i, r in enumerate(report) if r["used"] and r["top"] < 5500]
    if sum(map(long, parts)) - sum(long(parts[i]) for i in dull) >= 60:
        for i in dull: parts[i] = []; report[i].update(used=False, note="sounds like a phone call, so it is left out")
    parts = [x for y in parts for x in y]
    total = sum(map(len, parts)) / 48000; tell("Checked", 1, 1, seconds=round(total, 1), clips=report)
    if o.check: sys.exit()
    if total < 20: sys.exit("There are less than 20 seconds of usable speech in these clips.")
    free = torch.cuda.mem_get_info()[0] / 1e9; o.batch = o.batch or (8 if free > 7.5 else 4 if free > 5 else 2)  # these take about 7, 4.5 and 3.7 GB
    def full(kind, e, trace):
        sys.__excepthook__(kind, e, trace)  # the last line is what people see
        if issubclass(kind, torch.OutOfMemoryError): print("Your graphics card ran out of memory. Close games and other programs that use it, then try again.", file=sys.stderr)
    sys.excepthook = full

    import nets
    from rvc.lib.algorithm.synthesizers import Synthesizer
    from rvc.lib.algorithm.discriminators import MultiPeriodDiscriminator
    from rvc.lib.predictors.RMVPE import RMVPE0Predictor
    torch.set_float32_matmul_precision("high")
    MODELS = nets.APPLIO + r"\rvc\models"; SR, HOP, FFT = 48000, 480, 2048
    embed = torch.no_grad()(nets.Embedder(MODELS + r"\embedders\contentvec", True).to(dev)); rm = RMVPE0Predictor(MODELS + r"\predictors\rmvpe.pt", dev)
    @torch.no_grad()
    def pitch(x): return rm.decode(rm.mel2hidden(rm.mel_extractor(torch.tensor(x, device=dev, dtype=torch.float32)[None]))[0].cpu().numpy(), .03)

    # ---- the person, as one long timeline with pauses between the parts
    rest = random.Random(1); rest.shuffle(parts); wave, tune, rows = [], [], []; L = 320 * CTX + 80
    for i, x in enumerate(parts[:4000]):
        n = math.ceil((len(x) + SR * rest.uniform(.15, .5)) / 960) * 2; lo = np.pad(soxr.resample(x, SR, 16000), (0, 800))[:n * 160]; lo = np.pad(lo, (0, n * 160 - len(lo))).astype("f4"); f0 = pitch(lo)
        wave.append(np.pad(x, (0, n * HOP - len(x))).astype("f4")); tune.append(np.pad(f0, (0, max(0, n - len(f0))))[:n])
        if i % 10 == 0: tell("Listening to the voice", i, len(parts))
    wave, tune = np.concatenate(wave), np.concatenate(tune).astype("f4"); N = len(tune); low = soxr.resample(wave, SR, 16000).astype("f4")
    HI, LO, TUNE = (torch.tensor(v, device=dev) for v in (wave, low, tune)); speech = float(np.median(tune[tune > 0])) if (tune > 0).any() else 0.0
    if not speech: sys.exit("There is no voice with a pitch in these clips.")
    for s in range(0, len(low) - 80, 320 * 400):  # what the finished voice is compared with while it runs: the .index file
        z = embed(torch.tensor(low[s:s + 320 * 400 + 80], device=dev)[None])[0]; e = F.avg_pool1d(LO[s:s + 320 * len(z)][None, None].abs(), 320)[0, 0][:len(z)]; rows.append(z[:len(e)][e > .004].float().cpu().numpy())
    rows = np.concatenate(rows).astype("<f4")
    RATES = [] if o.other == 0 else [.74, .82, .9, 1.1, 1.22]; WARP = {r: torch.tensor(soxr.resample(low, 16000 * r, 16000), device=dev) for r in RATES}  # below 1: smaller and higher

    # ---- other people
    people, mine, yours = [], [], []
    def sounds(x):
        x = x.astype("f4"); e = np.sqrt(np.convolve(x ** 2, np.ones(320) / 320, "same")); loud = np.percentile(e, 95) * .03; at = list(range(0, len(x) - L + 1, 24000)); out = []
        for k in range(0, len(at), 16):
            for s, q in zip(at[k:], embed(torch.tensor(np.stack([x[s:s + L] for s in at[k:k + 16]]), device=dev))): out.append(q[10:90][torch.tensor(e[s + 160 + 320 * np.arange(10, 90)] > loud, device=dev)])
        return torch.cat(out) if out else None
    def bank(z): return z.half(), F.normalize(z, dim=1).half()
    if o.other and o.people:
        who = {}
        with tarfile.open(o.people) as t:
            for m in t:
                if not m.name.endswith(".flac"): continue
                w = who.setdefault(m.name.split("/")[-3], [])
                if sum(map(len, w)) < 16000 * 75: w.append(sf.read(io.BytesIO(t.extractfile(m).read()), dtype="float32")[0])
        for i, w in enumerate(who.values()): people.append(bank(sounds(np.concatenate(w)))); tell("Listening to volunteers", i + 1, len(who))
    for i, f in enumerate(o.you):
        tell("Listening to you", i, len(o.you)); x = librosa.load(f, sr=16000)[0]; f0 = pitch(x); yours.append(f0[f0 > 0]); z = sounds(x)
        if z is not None: mine.append(z)
    mine = bank(torch.cat(mine)) if mine and sum(map(len, mine)) > 500 else None; yours = np.concatenate(yours) if yours else np.zeros(0)
    tell("Listening to you", 1, 1, target_pitch=speech, target_lively=round(float(np.diff(np.percentile(12 * np.log2(tune[tune > 0]), (16, 84)))[0]), 2), your_pitch=float(np.median(yours)) if len(yours) > 200 else 0.0)

    # ---- the networks, starting from the open base model
    def take(m, p):
        W = torch.load(p, map_location="cpu", weights_only=True)["model"]
        if "emb_g.weight" in W: W["emb_g.weight"] = W["emb_g.weight"][:1]  # room for one person
        m.load_state_dict({k.replace("weight_g", "parametrizations.weight.original0").replace("weight_v", "parametrizations.weight.original1"): v.float() for k, v in W.items()}); return m.to(dev).train()
    sys.stdout, keep = io.StringIO(), sys.stdout; G = take(Synthesizer(*nets.CONFIGS[SR], use_f0=True, text_enc_hidden_dim=768), MODELS + r"\pretraineds\hifi-gan\f0G48k.pth"); sys.stdout = keep
    D = take(MultiPeriodDiscriminator(), MODELS + r"\pretraineds\hifi-gan\f0D48k.pth")
    og, od = (torch.optim.AdamW(m.parameters(), o.lr, betas=(.8, .99), eps=1e-9, fused=True) for m in (G, D)); calm = None if o.plain else {k: v.detach().clone() for k, v in G.state_dict().items()}
    def save(step):
        """The average of the last thousand steps, which is steadier than any single one."""
        W = {k.replace("parametrizations.weight.original1", "weight_v").replace("parametrizations.weight.original0", "weight_g"): v.half().cpu().contiguous() for k, v in (calm or G.state_dict()).items() if "enc_q" not in k}
        if not all(torch.isfinite(v).all() for v in W.values()): sys.exit("The training went wrong. Please try again.")
        torch.save(dict(weight=W, config=nets.CONFIGS[SR], f0=1, version="v2", sr=SR, vocoder="HiFi-GAN", embedder_model="contentvec", info=f"made, {step} steps", epoch=0, step=step), o.out + ".part"); os.replace(o.out + ".part", o.out)
    with open(os.path.splitext(o.out)[0] + ".index", "wb") as f: f.write(b"IxF2" + struct.pack("<iqqqBi", 768, len(rows), 1 << 20, 1 << 20, 1, 1) + struct.pack("<Q", rows.size)); rows.tofile(f)

    # ---- the lessons
    torch.backends.cudnn.benchmark = True  # only now, because it tests every new length first
    window = torch.hann_window(FFT, device=dev); tones = torch.tensor(librosa.filters.mel(sr=SR, n_fft=FFT, n_mels=128), device=dev)
    def spec(x): S = torch.stft(F.pad(x[:, None], ((FFT - HOP) // 2,) * 2, mode="reflect")[:, 0], FFT, HOP, FFT, window, center=False, return_complex=True); return (S.real ** 2 + S.imag ** 2 + 1e-6).sqrt()
    def mel(x): return torch.log((tones @ spec(x)).clamp_min(1e-5))
    def cut(x, end, n): w = x[max(0, end - n):end]; return F.pad(w, (n - len(w), 0))
    def heard(ends):
        """What the listener hears: the words of the recording, mostly in the sounds of somebody else."""
        ws, how = [], []
        for q in ends:
            kind = random.choice(("people", "people", "size")) if random.random() < o.other else "own"; r = random.choice(RATES) if kind == "size" else 1.0; how.append(kind)
            w = cut(LO if r == 1 else WARP[r], int(q * 160 / r) + 80, 320 * round(CTX / r) + 80)
            if o.other:
                if random.random() < .4: w = w + torch.randn_like(w) * w.std() * 10 ** (-random.uniform(25, 50) / 20)
                if kind != "own" or random.random() < .3: S = torch.fft.rfft(w.float()); c = F.interpolate(torch.randn(1, 1, 7, device=dev) * 3, size=len(S), mode="linear", align_corners=True)[0, 0]; w = torch.fft.irfft(S * 10 ** (c / 20), n=len(w))
                w = w * 10 ** (random.uniform(-10, 4) / 20)
            ws.append(w)
        out = [None] * len(ws)
        for n in {len(w) for w in ws}:
            at = [i for i, w in enumerate(ws) if len(w) == n]
            for i, z in zip(at, embed(torch.stack([ws[i] for i in at]))): out[i] = z if len(z) == CTX else F.interpolate(z.T[None], size=CTX, mode="linear", align_corners=False)[0].T
        for i, k in enumerate(how):
            if k != "people" or not (people or mine): continue
            z, near = mine if mine and (not people or random.random() < .5) else random.choice(people); s = z[(F.normalize(out[i], dim=1).half() @ near.T).topk(random.choice((1, 2, 4)), 1)[1]].float().mean(1); m = random.choice((1.0, 1.0, .7)); out[i] = s * m + out[i] * (1 - m)
        return torch.stack(out)
    size = torch.full((o.batch,), T, device=dev); who = torch.zeros(o.batch, dtype=torch.long, device=dev); mask = torch.ones(1, 1, T, device=dev); B = o.batch
    step, log, begin = 0, [], time.time(); thru = torch.arange(B, device=dev) < round(B * o.through)
    while (part := step / o.steps if o.steps else (time.time() - begin) / 60 / o.minutes) < 1:
        for q in (og, od): q.param_groups[0]["lr"] = o.lr * min(1, (step + 1) / 100) * (1 if o.plain else .2 + .4 * (1 + math.cos(math.pi * part)))
        ends = []
        while len(ends) < B:
            e = random.randrange(T // 2, (N - 20) // 2) * 2
            if (tune[e - SEG:e] > 0).any() or random.random() < .15: ends.append(e)
        # The engine never hears the future, so half of the examples end right where the sound is needed.
        cutat = [T - SEG - (random.randint(0, 8) if random.random() < .5 else random.randint(0, T - SEG - 40)) for _ in ends]; phone = heard(ends)
        pick = torch.tensor(ends, device=dev)[:, None] + torch.arange(-T, 0, device=dev); f0 = TUNE[pick]; m = 1127 * torch.log(1 + f0 / 700); lo, hi = (1127 * math.log(1 + v / 700) for v in (50, 1100)); note = torch.where(f0 > 0, ((m - lo) * 254 / (hi - lo) + 1).round().clamp(1, 255), torch.ones_like(m)).long()
        sound = torch.stack([HI[(e - T) * HOP:(e + 16) * HOP] for e in ends]); S = spec(sound); seg = lambda v: torch.stack([v[i, ..., c:c + SEG] for i, c in enumerate(cutat)]); real = torch.stack([sound[i, c * HOP:(c + SEG) * HOP] for i, c in enumerate(cutat)])[:, None]
        with torch.autocast("cuda", torch.bfloat16):
            g = G.emb_g(who).unsqueeze(-1); mp, lp, _ = G.enc_p(phone.repeat_interleave(2, 1), note, size); z, _, lq, ym = G.enc_q(S, size + 16, g=g); z, lq = z[:, :, :T], lq[:, :, :T]; zp = G.flow(z, mask, g=g)
            use = torch.where(thru[:, None, None], G.flow(mp + torch.exp(lp) * torch.randn_like(mp) * .66666, mask, g=g, reverse=True), z) if thru.any() else z
            fake = G.dec(seg(use), seg(f0), g=g); r, f, _, _ = D(real, fake.detach())
        ld = sum(((1 - a.float()) ** 2).mean() + (b.float() ** 2).mean() for a, b in zip(r, f)); od.zero_grad(); ld.backward(); torch.nn.utils.clip_grad_norm_(D.parameters(), 1000); od.step(); D.requires_grad_(False)
        with torch.autocast("cuda", torch.bfloat16): _, f, fr, ff = D(real, fake)
        zp, lq, mp, lp = (v.float() for v in (zp, lq, mp, lp)); kl = (lp - lq - .5 + .5 * (zp - mp) ** 2 * torch.exp(-2 * lp)).sum(1).mean(); lm = (mel(real[:, 0]) - mel(fake[:, 0].float())).abs().mean((1, 2))
        loss = 45 * lm.mean() + kl + sum(((1 - b.float()) ** 2).mean() for b in f) + 2 * sum((a.float().detach() - b.float()).abs().mean() for x, y in zip(fr, ff) for a, b in zip(x, y))
        og.zero_grad(); loss.backward(); torch.nn.utils.clip_grad_norm_(G.parameters(), 1000); og.step(); D.requires_grad_(True); step += 1; log.append(torch.stack([lm.mean(), kl, lm[thru].mean() if thru.any() else lm.mean(), ld]).detach())
        if calm:
            with torch.no_grad(): d = min(.999, (1 + step) / (10 + step)); torch._foreach_lerp_([v for v in calm.values() if v.is_floating_point()], [v.detach() for v in G.state_dict().values() if v.is_floating_point()], 1 - d)
        if step == 10 or step % 50 == 0: q = torch.stack(log[-50:]).mean(0).tolist(); tell("Training", round(part, 4), 1, step=step, gap=round(q[2], 4), mel=round(q[0], 4), kl=round(q[1], 4), critic=round(q[3], 3), pace=round((time.time() - begin) / step, 3))
        if o.finish and os.path.exists(o.finish): break
    save(step); tell("Done", 1, 1, steps=step, minutes=round((time.time() - begin) / 60, 1), target_pitch=speech)
