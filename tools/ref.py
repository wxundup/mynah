"""Offline conversion in PyTorch, used as the quality reference."""
import numpy as np, torch, torch.nn.functional as F, nets
A = nets.APPLIO + r"\rvc\models"; dev = "cuda"
F0MIN, F0MAX = 1127 * np.log(1 + 50 / 700), 1127 * np.log(1 + 1100 / 700)

def read_index(p):
    import struct
    b = open(p, "rb").read()
    if b[:4] == b"IxF2": return np.frombuffer(b, "<f4", offset=45).reshape(-1, 768).copy()
    assert b[:4] == b"IwFl"; d, nt = struct.unpack_from("<iq", b, 4)
    o = 4 + 4 + 8 * 3 + 1 + 4 + 8 + 8; assert b[o:o + 4] == b"IxF2"
    n2 = struct.unpack_from("<q", b, o + 8)[0]; o += 4 + 4 + 8 * 3 + 1 + 4; sz = struct.unpack_from("<Q", b, o)[0]; o += 8 + 4 * sz
    o += 1; dm = struct.unpack_from("<Q", b, o)[0]; o += 8 + 8 * dm
    assert b[o:o + 4] == b"ilar"; nl, cs = struct.unpack_from("<QQ", b, o + 4); o += 20; assert b[o:o + 4] == b"full"; o += 4
    k = struct.unpack_from("<Q", b, o)[0]; o += 8; sizes = np.frombuffer(b, "<u8", k, o); o += 8 * k
    out = []
    for s in sizes.astype(int):
        out.append(np.frombuffer(b, "<f4", s * d, o).reshape(s, d)); o += s * d * 4 + s * 8
    x = np.concatenate(out); assert len(x) == nt and o == len(b), (len(x), nt, o, len(b)); return x

class Ref:
    def __init__(s, pth, index=None):
        s.w = torch.load(pth, map_location="cpu", weights_only=True); s.sr = s.w["config"][-1]
        s.emb = nets.Embedder(A + r"\embedders\contentvec", False).to(dev)
        from rvc.lib.predictors.RMVPE import RMVPE0Predictor
        s.rm = RMVPE0Predictor(A + r"\predictors\rmvpe.pt", dev)
        s.ix = torch.tensor(read_index(index), device=dev) if index else None
        s.v = {}
    def voice(s, T):
        if T not in s.v: s.v = {T: nets.Voice(s.sr, 2 * T, s.w["weight"], T).to(dev)}
        return s.v[T]
    @torch.no_grad()
    def feats(s, x):
        T = (len(x) - 80) // 320; return s.emb(torch.tensor(x[:320 * T + 80], device=dev, dtype=torch.float32)[None])
    @torch.no_grad()
    def match(s, f):
        d = torch.cdist(f[0], s.ix) ** 2; v, i = d.topk(8, largest=False); w = 1 / v.clamp_min(1e-9) ** 2; w = w / w.sum(1, keepdim=True)
        return (s.ix[i] * w[..., None]).sum(1)[None], v[:, 0]
    @torch.no_grad()
    def f0(s, x):
        mel = s.rm.mel_extractor(torch.tensor(x, device=dev, dtype=torch.float32)[None]); h = s.rm.mel2hidden(mel)[0].cpu().numpy(); return s.rm.decode(h, 0.03)
    @torch.no_grad()
    def convert(s, x, semi=0, rate=0.0, protect=0.33, seed=0, f=None, f0=None):
        f = s.feats(x) if f is None else f; T = f.shape[1]; v = s.voice(T); f0 = (s.f0(x) if f0 is None else f0)[:2 * T] * 2 ** (semi / 12)
        m = s.match(f)[0] if rate else f; up = v.up; g = torch.Generator(dev).manual_seed(seed)
        voiced = torch.tensor(f0 > 0, device=dev).float(); mix = rate * torch.where(voiced > 0, 1.0, protect)
        c = np.clip(np.rint((1127 * np.log(1 + f0 / 700) - F0MIN) * 254 / (F0MAX - F0MIN) + 1), 1, 255).astype(int); c[f0 <= 0] = 1
        ph = np.concatenate([[0], np.cumsum(f0 / 100)[:-1]])[:, None] + f0[:, None] / s.sr * np.arange(1, up + 1); vv = voiced.repeat_interleave(up)
        src = .1 * torch.sin(2 * np.pi * torch.tensor(ph.ravel() % 1, device=dev, dtype=torch.float32)) * vv + torch.randn(2 * T * up, generator=g, device=dev) * (vv * .003 + (1 - vv) * .1 / 3)
        return v(f, m, mix[None, :, None], torch.tensor(c, device=dev)[None], .66666 * torch.randn(1, 192, 2 * T, generator=g, device=dev), torch.eye(2 * T, device=dev), src[None, None])[0, 0].cpu().numpy()
