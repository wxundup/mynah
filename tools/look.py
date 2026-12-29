"""Pictures of recordings above each other: spectrum up to 4 kHz with the pitch drawn in. look.py OUT.png FROM TO FILE..."""
import sys, numpy as np, librosa, parselmouth as pm, matplotlib; matplotlib.use("Agg"); import matplotlib.pyplot as plt
o, a, b, fs = sys.argv[1], float(sys.argv[2]), float(sys.argv[3]), sys.argv[4:]; fig, ax = plt.subplots(len(fs), 1, figsize=(20, 4.6 * len(fs)), sharex=True, squeeze=False)
for q, f in zip(ax[:, 0], fs):
    x = librosa.load(f, sr=16000, offset=a, duration=b - a)[0]; S = 20 * np.log10(np.abs(librosa.stft(x, n_fft=1024, hop_length=80, win_length=640)) + 1e-5); q.imshow(S[:200], origin="lower", aspect="auto", extent=[a, a + len(x) / 16000, 0, 200 * 15.625], cmap="magma", vmin=S.max() - 75, vmax=S.max())
    p = pm.Sound(x.astype("f8"), 16000).to_pitch_ac(.005, 60, pitch_ceiling=600); h = p.selected_array["frequency"]; h[h == 0] = np.nan; t = q.twinx(); t.plot(a + p.xs(), h, "c.", ms=3); t.set_ylim(50, 600); t.set_ylabel("pitch Hz"); q.set_title(f.split("/")[-1], loc="left", fontsize=9)
plt.tight_layout(); plt.savefig(o, dpi=60)
