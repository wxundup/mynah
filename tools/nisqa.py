"""NISQA listener model per file: overall, noisiness, colouration, discontinuity, loudness (1 to 5, higher is better)."""
import sys, warnings; warnings.filterwarnings("ignore")
import librosa, torch, numpy as np
from torchmetrics.functional.audio.nisqa import non_intrusive_speech_quality_assessment as nisqa
for p in sys.argv[1:]:
    x = librosa.load(p, sr=48000)[0]; S = [nisqa(torch.tensor(x[i:i + 480000]), 48000).numpy() for i in range(0, len(x) - 240000, 480000)]
    print(f"{p.replace(chr(92), '/').split('/')[-1][:26]:<26}", "  ".join(f"{n} {v:.2f}" for n, v in zip(("overall", "noise", "colour", "breaks", "loud"), np.mean(S, 0))), flush=True)
