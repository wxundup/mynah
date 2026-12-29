"""Writes the ONNX files the app ships with. Run once by a developer; the app itself needs no Python.

    export.py embed-contentvec | embed-spin | rmvpe | fcpe | lookup | front | back32 | back40 | back48 | mel
"""
import json, os, sys
import numpy as np, onnx, torch
from onnx.external_data_helper import set_external_data
import nets

CTX, FLOW, MATCH, LOOK, MEL = 100, 64, 40, 12, 32
OUT = os.environ.get("OUT", os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "models"))
A = nets.APPLIO + r"\rvc\models"
SPIN = os.environ.get("SPIN_DIR", r"D:\Downloads\Vonovox-1.6.9\Vonovox-1.6.9\assets\spin")

def export(m, args, name, inputs, outputs, axes=None, fold=True):
    path = os.path.join(OUT, name + ".onnx")
    with torch.no_grad():
        torch.onnx.export(m, args, path, dynamo=False, opset_version=17, do_constant_folding=fold, input_names=inputs, output_names=outputs, dynamic_axes=axes or {})
    print(name, len(onnx.load(path).graph.node), "nodes", os.path.getsize(path) >> 20, "MB"); return path

def detach_weights(path, module):
    """Move the voice's weights into a flat side file, so a new voice is just a new side file."""
    m = onnx.load(path); params = dict(module.named_parameters()); layout, blob = [], bytearray()
    for t in m.graph.initializer:
        if t.name in params:
            a = onnx.numpy_helper.to_array(t); assert a.dtype == np.float16, (t.name, a.dtype)
            raw = a.tobytes(); off = len(blob); blob += raw + b"\0" * (-len(raw) % 64)
            t.raw_data = raw; set_external_data(t, "weights.bin", off, len(raw)); t.ClearField("raw_data"); t.data_location = onnx.TensorProto.EXTERNAL
            layout.append(dict(name=t.name, shape=list(a.shape), offset=off, bytes=len(raw)))
    left = [k for k in params if k not in {x["name"] for x in layout}]
    assert not left, ("not in the exported graph", left)
    print("  weights moved:", len(layout))
    onnx.save(m, path)
    json.dump(dict(bytes=len(blob), tensors=layout), open(path.replace(".onnx", ".json"), "w"))
    return bytes(blob)

what = sys.argv[1]; os.makedirs(OUT, exist_ok=True)
if what.startswith("embed-"):
    d = A + r"\embedders\contentvec" if what.endswith("contentvec") else SPIN
    export(nets.Embedder(d), (torch.randn(1, 320 * CTX + 80),), what, ["audio"], ["feats"])
elif what == "rmvpe": export(nets.Rmvpe(A + r"\predictors\rmvpe.pt", True, MEL), (torch.randn(1, 128, MEL),), what, ["mel"], ["salience"])
elif what == "fcpe": export(nets.Fcpe(A + r"\predictors\fcpe.pt"), (torch.randn(1, MEL, 128),), what, ["mel"], ["salience"])
elif what == "lookup":
    export(nets.Lookup(LOOK), (torch.randn(1, CTX, 768), torch.randn(6400, 768), torch.randn(6400)), what, ["feats", "data", "norms"], ["found"], {"data": {0: "n"}, "norms": {0: "n"}})
elif what == "front":
    v = nets.make_voice(48000, FLOW, None, True, CTX); P = 2 * CTX; v.dec = None
    v.forward = lambda *a: v.latent(*a).float()
    p = export(v, (torch.randn(1, CTX, 768), torch.randn(1, MATCH, 768), torch.ones(1, P, 1), torch.randint(1, 255, (1, P)).int(), torch.randn(1, 192, P)), what, ["feats", "matched", "mix", "pitch", "noise"], ["latent"], fold=False)
    detach_weights(p, v)
elif what.startswith("back"):
    v = nets.make_voice(int(what[4:]) * 1000, FLOW, None, True, CTX); v.enc_p = v.flow = None; K = 24
    v.forward = lambda latent, warp, source: v.decode(torch.matmul(latent, warp).to(v.speaker.dtype), source)
    p = export(v, (torch.randn(1, 192, FLOW), torch.eye(FLOW)[:, -K:], torch.randn(1, 1, K * v.up)), what, ["latent", "warp", "source"], ["audio"], {"warp": {1: "k"}, "source": {2: "samples"}, "audio": {2: "samples"}}, fold=False)
    detach_weights(p, v)
elif what == "mel":
    from librosa.filters import mel
    np.concatenate([mel(sr=16000, n_fft=1024, n_mels=128, fmin=30, fmax=8000, htk=True).ravel(), mel(sr=16000, n_fft=1024, n_mels=128, fmin=0, fmax=8000).ravel()]).astype("<f4").tofile(os.path.join(OUT, "mel.bin"))
