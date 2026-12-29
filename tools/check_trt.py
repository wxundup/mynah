"""Run the voice engines from Python on a dumped block."""
import sys, numpy as np, torch, tensorrt as trt
d, S = sys.argv[1], sys.argv[2]; g = lambda n: torch.tensor(np.fromfile(d + "/" + n, "<f4")).cuda().contiguous(); log = trt.Logger(trt.Logger.ERROR)
def run(path, ins, outn, shape):
    e = trt.Runtime(log).deserialize_cuda_engine(open(path, "rb").read()); c = e.create_execution_context(); s = torch.cuda.Stream(); o = torch.zeros(shape, device="cuda")
    for k, v in ins.items(): c.set_input_shape(k, tuple(v.shape)); c.set_tensor_address(k, v.data_ptr())
    c.set_tensor_address(outn, o.data_ptr()); assert c.execute_async_v3(s.cuda_stream); s.synchronize(); return o
import nets
v = nets.Voice(int(sys.argv[4]), 64, torch.load(sys.argv[3], map_location="cpu", weights_only=True)["weight"]).cuda()
fi = dict(feats=g("feats").view(1, 100, 768), matched=g("matched").view(1, 40, 768), mix=g("mix").view(1, 200, 1), pitch=g("pitch").int()[None], noise=g("noise").view(1, 192, 200))
with torch.no_grad():
    z = v.latent(fi["feats"], fi["matched"], fi["mix"], fi["pitch"].long(), fi["noise"]); w = g("warp").view(64, -1); src = g("source")[None, None]; y = v.decode(z @ w, src)
    err = lambda a, b: ((a - b).norm() / a.norm()).item()
    for n in ("front", "frontR"): print(n, "error %.4f" % err(z, run("%s/%s.trt" % (S, n), fi, "latent", (1, 192, 64))))
    for n in ("back", "backR"): print(n, "error %.4f" % err(y, run("%s/%s.trt" % (S, n), dict(latent=z.contiguous(), warp=w, source=src), "audio", (1, 1, src.shape[2]))))
