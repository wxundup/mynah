"""Builds a do re mi fa sol la ti do from spoken syllables, for testing. solfege.py OUT.wav HZ_OF_THE_FIRST_DO SYLLABLE.wav x7

The notes move the way Saitou, Unoki and Akagi (2005) describe singing: a slight dip before a step, a slight overshoot
after it, a little vibrato late in the note, and small random movement throughout.
"""
import sys, numpy as np, librosa, pyworld as pw, soundfile as sf
from scipy.signal import butter, filtfilt
out, do, words = sys.argv[1], float(sys.argv[2]), sys.argv[3:]; words = words + words[:1]; rng = np.random.default_rng(1); parts, notes = [], []
for w, st in zip(words, (0, 2, 4, 5, 7, 9, 11, 12)):
    x = librosa.load(w, sr=48000)[0].astype("f8"); x = librosa.effects.trim(x, top_db=35)[0]; f, t = pw.harvest(x, 48000, 60, 300); sp, ap = pw.cheaptrick(x, f, t, 48000), pw.d4c(x, f, t, 48000)
    v = np.flatnonzero(f > 0); a = v[0] + (v[-1] - v[0]) * 35 // 100; b = v[0] + (v[-1] - v[0]) * 65 // 100  # the vowel is held in its middle
    i = np.concatenate([np.arange(a), np.linspace(a, b, 110).astype(int), np.arange(b, len(f))]); sp, ap, on = sp[i].copy(order="C"), ap[i].copy(order="C"), f[i] > 0; s = np.arange(len(i)) * .005; n0 = np.flatnonzero(on)[0] * .005; u = np.maximum(0, s - n0)
    parts.append((sp, ap, on, u)); notes.append(do * 2 ** (st / 12))
f0, prev = [], notes[0]
for (sp, ap, on, u), hz in zip(parts, notes):
    k = 1 - np.exp(-u / .045) * np.cos(2 * np.pi * u * 4.5) * 1.0; f0.append((np.log2(prev) + (np.log2(hz) - np.log2(prev)) * k + np.sin(2 * np.pi * 5.5 * u) * np.clip((u - .35) * 4, 0, 1) * 15 / 1200, on)); prev = hz
c = np.concatenate([f[0] for f in f0]); on = np.concatenate([f[1] for f in f0]); b, a = butter(2, .12); c = c + filtfilt(b, a, rng.normal(size=len(c))) * 25 / 1200
y = pw.synthesize(np.where(on, 2 ** c, 0).astype("f8"), np.concatenate([p[0] for p in parts]), np.concatenate([p[1] for p in parts]), 48000); sf.write(out, np.pad(y / np.abs(y).max() * .5, (24000, 24000)), 48000)
