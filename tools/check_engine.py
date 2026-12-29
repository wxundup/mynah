"""Feed one dumped block through PyTorch and compare every stage with what the engine produced."""
import sys, numpy as np, torch, nets
d, pth, sr = sys.argv[1], sys.argv[2], int(sys.argv[3]); g = lambda n: torch.tensor(np.fromfile(d + "/" + n, "<f4")).cuda(); A = nets.APPLIO + r"\rvc\models"
def cmp(n, a, b): a, b = a.flatten(), b.flatten(); print("%-9s error %.4f  match %.5f  (level %.3f vs %.3f)" % (n, ((a - b).norm() / a.norm()).item(), torch.nn.functional.cosine_similarity(a, b, 0).item(), a.std().item(), b.std().item()))
with torch.no_grad():
    cmp("feats", nets.Embedder(A + r"\embedders\contentvec", False).cuda()(g("audio")[None]), g("feats"))
    cmp("salience", nets.Rmvpe(A + r"\predictors\rmvpe.pt", False).cuda()(g("mel").view(1, 128, 32)), g("salience"))
    v = nets.Voice(sr, 64, torch.load(pth, map_location="cpu", weights_only=True)["weight"]).cuda()
    z = v.latent(g("feats").view(1, 100, 768), g("matched").view(1, 40, 768), g("mix").view(1, 200, 1), g("pitch").long()[None], g("noise").view(1, 192, 200)); cmp("latent", z, g("latent"))
    cmp("audio", v.decode(torch.matmul(g("latent").view(1, 192, 64), g("warp").view(64, -1)), g("source")[None, None]), g("out"))
