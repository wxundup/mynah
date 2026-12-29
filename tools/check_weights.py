"""Do the weights written by the app equal PyTorch's?"""
import json, sys, numpy as np, torch, nets
v = nets.make_voice(int(sys.argv[3]), 64, torch.load(sys.argv[2], map_location="cpu", weights_only=True)["weight"]); p = dict(v.named_parameters()); bad = 0
for part, lay in (("front", "front"), ("back", "back%d" % (int(sys.argv[3]) // 1000))):
    b = open(sys.argv[1] + "/" + part + "/weights.bin", "rb").read()
    for t in json.load(open("../models/%s.json" % lay))["tensors"]:
        a = np.frombuffer(b, "<f2", t["bytes"] // 2, t["offset"]).astype("f4"); q = p[t["name"]].detach().float().numpy().ravel(); e = np.abs(a - q).max() / (np.abs(q).max() + 1e-9)
        if e > .002: bad += 1; print(part, t["name"], e)
print("weights that differ:", bad)
