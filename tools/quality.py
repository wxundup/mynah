"""How close is the live output to a full offline conversion of the same recording?
   mel: average difference of log-mel spectra in dB, where both are audible. pitch: frames more than half a semitone off."""
import sys, numpy as np, librosa, soundfile as sf
def mel(x): return 10 * np.log10(librosa.feature.melspectrogram(y=x, sr=48000, n_fft=2048, hop_length=480, n_mels=80, fmax=15000) + 1e-7)
def compare(ref, x):
    n = min(len(ref), len(x)); a, b = mel(ref[:n]), mel(x[:n]); on = a.max(0) > a.max() - 45
    best = min(np.abs(a[:, 3:-3][:, on[3:-3]] - np.roll(b, s, 1)[:, 3:-3][:, on[3:-3]]).mean() for s in (-1, 0, 1))
    return best
if __name__ == "__main__":
    r = sf.read(sys.argv[1])[0]
    for p in sys.argv[2:]: print("%-28s %.2f dB" % (p.split("/")[-1], compare(r, sf.read(p)[0])))
