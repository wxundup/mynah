"""The rewritten layers must match the originals."""
import torch, nets
from rvc.lib.algorithm.synthesizers import Synthesizer
P = r"D:\Downloads\Vonovox-1.6.9\Vonovox-1.6.9\assets\models\presets\5\model.pth"
w = torch.load(P, map_location="cpu", weights_only=True)["weight"]
with torch.no_grad():
    v = nets.Voice(48000, 200, w); cfg = list(nets.CONFIGS[48000]); cfg[-3] = w["emb_g.weight"].shape[0]
    o = Synthesizer(*cfg, use_f0=True); o.load_state_dict(w, strict=False); o.eval()
    f = torch.randn(1, 100, 768) * .2; pitch = torch.randint(1, 255, (1, 200)); n = torch.zeros(1, 192, 200)
    a = v.latent(f, f, torch.ones(1, 200, 1), pitch, n)
    m, logs, mask = o.enc_p(f.repeat_interleave(2, 1), pitch, torch.tensor([200])); g = o.emb_g(torch.tensor([0])).unsqueeze(-1)
    b = o.flow(m, mask, g=g, reverse=True); print("latent max diff", (a - b).abs().max().item(), "of", b.abs().max().item())
    from rvc.lib.predictors.RMVPE import E2E
    p = nets.APPLIO + r"\rvc\models\predictors\rmvpe.pt"; e = E2E(4, 1, (2, 2)); e.load_state_dict(torch.load(p, weights_only=True)); e.eval()
    mel = torch.randn(1, 128, 32) - 4; print("rmvpe max diff", (nets.Rmvpe(p, False)(mel) - e(mel)).abs().max().item())
