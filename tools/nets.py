"""Inference-only wrappers around the open RVC networks.

Every random or phase-dependent signal is an input, not something the network makes up. The app keeps
those signals on one absolute timeline, which is what lets consecutive blocks line up.
"""
import json, math, os, sys
import torch
import torch.nn as nn
import torch.nn.functional as F

APPLIO = os.environ.get("APPLIO_DIR", r"D:\VoiceTraining\bratty-warm\applio")  # MIT licensed
if APPLIO not in sys.path:
    sys.path.insert(0, APPLIO)

CONFIGS = {
    32000: [513, 32, 192, 192, 768, 2, 6, 3, 0, "1", [3, 7, 11], [[1, 3, 5]] * 3, [10, 8, 2, 2], 512, [20, 16, 4, 4], 1, 256, 32000],
    40000: [1025, 32, 192, 192, 768, 2, 6, 3, 0, "1", [3, 7, 11], [[1, 3, 5]] * 3, [10, 10, 2, 2], 512, [16, 16, 4, 4], 1, 256, 40000],
    48000: [1025, 32, 192, 192, 768, 2, 6, 3, 0, "1", [3, 7, 11], [[1, 3, 5]] * 3, [12, 10, 2, 2], 512, [24, 20, 4, 4], 1, 256, 48000],
}


class Fp32Norm(nn.Module):
    """Layer norm squares its input, which overflows in half precision."""
    def __init__(self, inner):
        super().__init__()
        self.inner = inner.float()
    def forward(self, x):
        return self.inner(x.float()).to(x.dtype)


def half_except_norms(m):
    m.half()
    for name, child in list(m.named_modules()):
        for k, c in list(child.named_children()):
            if isinstance(c, (nn.LayerNorm, nn.GroupNorm)):
                setattr(child, k, Fp32Norm(c))
    return m


class ChannelNorm(nn.Module):
    """RVC's layer norm over channels, with a fixed size so it exports as one operator, run in full precision."""
    def __init__(self, inner):
        super().__init__()
        self.gamma, self.beta = inner.gamma, inner.beta
        self.shape = tuple(inner.gamma.shape)
    def forward(self, x):
        y = F.layer_norm(x.transpose(1, -1).float(), self.shape, self.gamma.float(), self.beta.float(), 1e-5)
        return y.to(x.dtype).transpose(1, -1)


class RelAttention(nn.Module):
    """RVC's self attention with learned offsets for neighbours up to 10 frames away. Same result as the
    original pad-and-reshape version, but as two table lookups, so the graph is about ten times smaller."""
    def __init__(self, a, frames):
        super().__init__()
        self.conv_q, self.conv_k, self.conv_v, self.conv_o = a.conv_q, a.conv_k, a.conv_v, a.conv_o
        self.emb_rel_k, self.emb_rel_v = a.emb_rel_k, a.emb_rel_v
        self.h, self.d, w = a.n_heads, a.k_channels, a.window_size
        t = torch.arange(frames)
        rel = t[None] - t[:, None] + w
        self.register_buffer("pick", torch.where((rel < 0) | (rel > 2 * w), 2 * w + 1, rel)[None, None].expand(1, self.h, -1, -1).clone(), persistent=False)
        col = t[:, None] + torch.arange(-w, w + 1)[None]
        self.register_buffer("near", torch.where((col < 0) | (col >= frames), frames, col)[None, None].expand(1, self.h, -1, -1).clone(), persistent=False)
    def forward(self, x, c, attn_mask=None):
        T = self.pick.shape[-1]
        q, k, v = (f(x).view(1, self.h, self.d, T).transpose(2, 3) for f in (self.conv_q, self.conv_k, self.conv_v))
        q = q / math.sqrt(self.d)
        near = F.pad(torch.matmul(q, self.emb_rel_k[0].transpose(0, 1)), (0, 1))
        p = torch.softmax(torch.matmul(q, k.transpose(2, 3)) + torch.gather(near, 3, self.pick), -1)
        out = torch.matmul(p, v) + torch.matmul(torch.gather(F.pad(p, (0, 1)), 3, self.near), self.emb_rel_v[0])
        return self.conv_o(out.transpose(2, 3).reshape(1, self.h * self.d, T))


class UnrolledBiGru(nn.Module):
    """A bidirectional GRU written out step by step, both directions at once. TensorRT otherwise runs it as a
    loop that waits for the CPU on every step."""
    def __init__(self, g, steps):
        super().__init__()
        s = lambda n: torch.stack([getattr(g, n + "_l0").data, getattr(g, n + "_l0_reverse").data])
        self.wx, self.wh = nn.Parameter(s("weight_ih").transpose(1, 2).clone()), nn.Parameter(s("weight_hh").transpose(1, 2).clone())
        self.bx, self.bh = nn.Parameter(s("bias_ih")[:, None].clone()), nn.Parameter(s("bias_hh")[:, None].clone())
        self.steps, self.n = steps, g.hidden_size
        self.register_buffer("back", torch.arange(steps - 1, -1, -1), persistent=False)
        self.register_buffer("h0", torch.zeros(2, 1, self.n), persistent=False)
    def forward(self, x):
        x = torch.matmul(torch.cat([x, x.index_select(1, self.back)]), self.wx) + self.bx
        h, out = self.h0.to(x.dtype), []
        for i in range(self.steps):
            xr, xz, xn = x[:, i:i + 1].split(self.n, 2)
            hr, hz, hn = (torch.matmul(h, self.wh) + self.bh).split(self.n, 2)
            z = torch.sigmoid(xz + hz)
            h = (1 - z) * torch.tanh(xn + torch.sigmoid(xr + hr) * hn) + z * h
            out.append(h)
        y = torch.cat(out, 1)
        return torch.cat([y[:1], y[1:].index_select(1, self.back)], 2)


class Embedder(nn.Module):
    """16 kHz audio [1, 320 k + 80] -> content features [1, k, 768]."""
    def __init__(self, path, fp16=True):
        super().__init__()
        from transformers import HubertConfig, HubertModel
        cfg = HubertConfig(**json.load(open(os.path.join(path, "config.json"))))
        cfg._attn_implementation = "eager"
        m = HubertModel(cfg)
        sd = torch.load(os.path.join(path, "pytorch_model.bin"), map_location="cpu", weights_only=True)
        fix = {}
        for k, v in sd.items():
            k = k.replace("weight_g", "parametrizations.weight.original0").replace("weight_v", "parametrizations.weight.original1")
            fix[k.removeprefix("hubert.")] = v
        missing, _ = m.load_state_dict(fix, strict=False)
        missing = [k for k in missing if "masked_spec_embed" not in k]
        assert not missing, missing
        conv = m.encoder.pos_conv_embed.conv
        if nn.utils.parametrize.is_parametrized(conv):
            nn.utils.parametrize.remove_parametrizations(conv, "weight")
        self.fp16 = fp16
        self.m = half_except_norms(m.eval()) if fp16 else m.eval()

    def forward(self, audio):
        x = audio.half() if self.fp16 else audio
        x = self.m.feature_extractor(x)
        x = self.m.feature_projection(x.transpose(1, 2))
        e = self.m.encoder
        x = x + e.pos_conv_embed(x)
        if not getattr(e, "do_stable_layer_norm", False):
            x = e.layer_norm(x)
        for layer in e.layers:
            y = layer(x)
            x = y[0] if isinstance(y, tuple) else y
        return x.float()


def fused_weights(weight):
    """Collapse weight normalisation: w = g * v / |v|. The app does the same in Rust."""
    out = {}
    for k, v in weight.items():
        if k.startswith("enc_q"):
            continue
        v = v.float()
        for g_name, v_name in (("weight_g", "weight_v"), ("parametrizations.weight.original0", "parametrizations.weight.original1")):
            if k.endswith(g_name):
                w = weight[k[: -len(g_name)] + v_name].float()
                dims = tuple(range(1, w.dim()))
                out[k[: -len(g_name)] + "weight"] = v * w / w.pow(2).sum(dims, keepdim=True).sqrt()
                break
            if k.endswith(v_name):
                break
        else:
            out[k] = v
    return out


class Voice(nn.Module):
    """Content features, pitch and excitation -> audio, for one voice.

    feats:          [1, T, 768]   content features, one per 20 ms
    matched:        [1, M, 768]   the newest M of them after the training-data lookup
    mix:            [1, 2T, 1]    how much of `matched` to use for each 10 ms
    pitch:          [1, 2T]       pitch bucket 1..255
    noise:          [1, 192, 2T]  latent noise, already scaled
    warp:           [F, K]        picks and stretches the last F latent frames into K decoder frames
    source:         [1, 1, K*up]  sine and breath excitation
    """
    def __init__(self, sr, flow_frames, weight=None, ctx=100):
        super().__init__()
        from rvc.lib.algorithm.synthesizers import Synthesizer
        net = Synthesizer(*CONFIGS[sr], use_f0=True, text_enc_hidden_dim=768)
        del net.enc_q
        for m in net.modules():
            if hasattr(m, "parametrizations") and "weight" in m.parametrizations:
                nn.utils.parametrize.remove_parametrizations(m, "weight")
        if weight is not None:
            sd = fused_weights(weight)
            sd["emb_g.weight"] = sd["emb_g.weight"][:1]
            missing, unexpected = net.load_state_dict(sd, strict=False)
            assert not missing and not unexpected, (missing, unexpected)
        for norms in (net.enc_p.encoder.norm_layers_1, net.enc_p.encoder.norm_layers_2):
            for i in range(len(norms)):
                norms[i] = ChannelNorm(norms[i])
        attn = net.enc_p.encoder.attn_layers
        for i in range(len(attn)):
            attn[i] = RelAttention(attn[i], 2 * ctx)
        if weight is None:  # template: the exporter merges weights that hold equal values, so make every one different
            with torch.no_grad():
                for q in net.parameters():
                    q.normal_(0, .02)
        self.enc_p, self.flow, self.dec = net.enc_p, net.flow, net.dec
        self.speaker = nn.Parameter(net.emb_g.weight.data[:1].unsqueeze(-1).clone())
        self.F = flow_frames
        self.up = math.prod(CONFIGS[sr][12])
        self.eval()

    def latent(self, feats, matched, mix, pitch, noise):
        dt = self.speaker.dtype
        up = lambda x: x.to(dt).unsqueeze(2).expand(-1, -1, 2, -1).reshape(1, -1, 768)
        mix = mix.to(dt)
        matched = torch.cat([feats[:, :feats.shape[1] - matched.shape[1]], matched], 1)
        x = up(matched) * mix + up(feats) * (1 - mix)
        e = self.enc_p
        x = (e.emb_phone(x) + e.emb_pitch(pitch)) * math.sqrt(e.hidden_channels)
        x = F.leaky_relu(x, 0.1).transpose(1, 2)
        x = e.encoder(x, torch.ones(1, 1, x.shape[2], dtype=dt, device=x.device))
        m, logs = e.proj(x).split(192, 1)
        z = (m + torch.exp(logs) * noise.to(dt))[:, :, -self.F:]
        return self.flow(z, torch.ones(1, 1, self.F, dtype=dt, device=x.device), g=self.speaker, reverse=True)

    def decode(self, z, source):
        d = self.dec
        s = torch.tanh(source.to(z.dtype) * d.m_source.l_linear.weight[0, 0] + d.m_source.l_linear.bias[0])
        x = d.conv_pre(z) + d.cond(self.speaker)
        n = d.num_kernels
        for i, (u, c) in enumerate(zip(d.ups, d.noise_convs)):
            x = u(F.leaky_relu(x, d.lrelu_slope)) + c(s)
            x = sum(r(x) for r in d.resblocks[i * n:(i + 1) * n]) / n
        return torch.tanh(d.conv_post(F.leaky_relu(x))).float()

    def forward(self, feats, matched, mix, pitch, noise, warp, source):
        z = self.latent(feats, matched, mix, pitch, noise)
        return self.decode(torch.matmul(z, warp.to(z.dtype)), source)


def make_voice(sr, flow_frames, weight=None, fp16=True, ctx=100):
    v = Voice(sr, flow_frames, weight, ctx)
    return v.half() if fp16 else v


class Rmvpe(nn.Module):
    """log-mel [1, 128, 32 n] -> pitch salience [1, 32 n, 360]."""
    def __init__(self, path, fp16=True, steps=32):
        super().__init__()
        from rvc.lib.predictors.RMVPE import E2E
        m = E2E(4, 1, (2, 2))
        m.load_state_dict(torch.load(path, map_location="cpu", weights_only=True))
        class Seq(nn.Module):
            def __init__(self, g):
                super().__init__()
                self.g = g
            def forward(self, x):
                return self.g(x)
        m.fc[0] = Seq(UnrolledBiGru(m.fc[0].gru, steps))
        self.m = m.eval()
        self.fp16 = fp16
        if fp16:
            self.m.half()
    def forward(self, mel):
        return self.m(mel.half() if self.fp16 else mel).float()


class Fcpe(nn.Module):
    """log-mel [1, T, 128] -> pitch salience [1, T, 360]."""
    def __init__(self, path, fp16=True):
        super().__init__()
        from torchfcpe import spawn_infer_model_from_pt
        inf = spawn_infer_model_from_pt(path, "cpu", bundled_model=True)
        self.m = inf.model.eval()
        for m in self.m.modules():
            if hasattr(m, "parametrizations"):
                for n in list(m.parametrizations):
                    nn.utils.parametrize.remove_parametrizations(m, n)
        self.fp16 = fp16
        if fp16:
            half_except_norms(self.m)
    def forward(self, mel):
        return self.m(mel.half() if self.fp16 else mel).float()


class Lookup(nn.Module):
    """Replaces each of the newest M content frames with a blend of its nearest frames from the training data.

    Rows arrive shuffled. The best row of every group of 64 is found first, then the best 8 groups. That is five times
    faster than a full top-8, and only ever misses a weaker neighbour that shares a group with a closer one."""
    GROUP = 64
    def __init__(self, m):
        super().__init__()
        self.M = m
    def forward(self, feats, data, norms):
        q = feats[0, -self.M:]
        d = (norms[:, None] - 2 * torch.matmul(data, q.transpose(0, 1))).reshape(-1, self.GROUP, self.M)
        v, i = d.min(1)
        v, g = torch.topk(v.transpose(0, 1), 8, 1, largest=False)
        i = g * self.GROUP + torch.gather(i.transpose(0, 1), 1, g)
        w = 1 / (v + (q * q).sum(1, keepdim=True)).clamp_min(1e-6).square()
        w = w / w.sum(1, keepdim=True)
        return (data[i.reshape(-1)].reshape(self.M, 8, 768) * w[..., None]).sum(1)[None]
