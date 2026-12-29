import sys, librosa, soundfile as sf, ref
pth, ix, semi, rate, out = sys.argv[1], sys.argv[2], float(sys.argv[3]), float(sys.argv[4]), sys.argv[5]; r = ref.Ref(pth, ix)
for w in sys.argv[6:]:
    x, _ = librosa.load(w, sr=16000); n = w.replace("\\", "/").split("/")[-1][:-4]
    for seed in (0, 1): sf.write("%s/ref%d_%s.wav" % (out, seed, n), librosa.resample(r.convert(x, semi, rate, seed=seed), orig_sr=r.sr, target_sr=48000), 48000)
