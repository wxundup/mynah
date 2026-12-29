"""The best this voice can do: the whole recording at once, with all of the past and future. ceiling.py VOICE.pth INDEX|none SEMITONES RATE IN OUT"""
import sys, librosa, soundfile as sf, ref
p, ix, semi, rate, i, o = sys.argv[1:7]; r = ref.Ref(p, None if ix == "none" else ix); x, _ = librosa.load(i, sr=16000)
sf.write(o, librosa.resample(r.convert(x, float(semi), float(rate)), orig_sr=r.sr, target_sr=48000), 48000)
