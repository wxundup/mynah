"""Makes the test mixtures for the separation, and scores it. mixes.py make VOICE.wav OTHER_SPEAKER_DIR | mixes.py score"""
import sys, glob, numpy as np, librosa, soundfile as sf
O = "D:/Repos/mynah/tools/out/mix/"; R = 48000; K = ("tones", "music", "noise", "person", "none"); db = lambda x: 10 * np.log10(np.mean(np.square(x)) + 1e-15)
load = lambda n: sf.read(O + n + ".wav")[0]
if sys.argv[1] == "make":
    v = librosa.load(sys.argv[2], sr=R)[0][:30 * R]; v[12 * R:16 * R] *= 0; n = len(v); t = np.arange(n) / R; rng = np.random.default_rng(1)
    step = (t * 2).astype(int) % 6; tones = np.sin(2 * np.pi * np.cumsum(np.array([300, 1000, 440, 5000, 2500, 12000])[step] / R))
    f = np.fft.rfftfreq(n, 1 / R); pink = np.fft.irfft(np.fft.rfft(rng.standard_normal(n)) / np.sqrt(np.maximum(f, 20)), n)
    other = np.concatenate([librosa.load(p, sr=R)[0] for p in sorted(glob.glob(sys.argv[3] + "/*default*.wav"))[10:25]])[:n]
    music = librosa.load(librosa.ex("brahms"), sr=R)[0][:n]; music = np.pad(music, (0, n - len(music)))
    for k, b in zip(K, (tones, music, pink, other, np.zeros(n))):
        b = b * (10 ** ((db(v) - 8 - db(b)) / 20) if b.any() else 0); sf.write(O + "bg_" + k + ".wav", b, R, subtype="PCM_24"); sf.write(O + "in_" + k + ".wav", v + b, R, subtype="PCM_24")
    sf.write(O + "me.wav", v, R, subtype="PCM_24")
else:
    v = load("me"); n = len(v); e = np.convolve(v * v, np.ones(4800) / 4800, "same"); talk = e > 1e-6; quiet = np.zeros(n, bool); quiet[int(12.5 * R):int(15.8 * R)] = True
    for k in K:
        x, b, r, w = load("in_" + k), load("bg_" + k), load("rest_" + k), load("voice_" + k); n = min(len(x), len(r)); s = np.fft.rfft
        d = r[:n] - x[:n]; same = np.mean(np.abs(d[quiet[:n]]) < 3e-7) * 100; T = talk[:n]
        o = [f"untouched while silent {same:5.1f}%"]
        lo = librosa.resample(v[:n], orig_sr=R, target_sr=16000); wl = librosa.resample(w[:n], orig_sr=R, target_sr=16000); a = (lo @ wl) / (lo @ lo); o.append(f"voice kept {20 * np.log10(abs(a)):5.1f} dB, clean to {10 * np.log10(np.sum((a * lo) ** 2) / np.sum((wl - a * lo) ** 2)):5.1f} dB")
        a = (v[:n][T] @ r[:n][T]) / (v[:n][T] @ v[:n][T]); o.append(f"you left in background {db(r[:n][T]) - db(v[:n][T]) if k == 'none' else 20 * np.log10(abs(a) + 1e-9):6.1f} dB")
        if b.any(): o.append(f"background while you talk {10 * np.log10(np.sum(b[:n][T] ** 2) / np.sum((r[:n] - b[:n])[T] ** 2)):5.1f} dB true, level {db(r[:n][T]) - db(b[:n][T]):5.1f} dB")
        print(f"{k:<7}", "; ".join(o))
