"""Cuts the pictures in assets/art out of their public-domain plates. Sources are listed in THIRD-PARTY.md.
uv run --with "rembg[cpu]" --with scipy --with opencv-python-headless python art.py   (expects the plates in tools/out/art/hi)"""
import numpy as np; from PIL import Image, ImageDraw; from rembg import remove, new_session; from scipy import ndimage as nd; from pathlib import Path
here = Path(__file__).parent; src = here / "out/art/hi"; out = here.parent / "assets/art"; out.mkdir(parents=True, exist_ok=True)
# plate, box on a page 250 wide, faces left, height
BIRDS = [("0180", (78, 70, 215, 225), 1), ("0160", (98, 168, 235, 250), 1), ("0192", (40, 22, 185, 225), 1), ("0204", (45, 20, 190, 166), 1), ("0184", (105, 72, 196, 205), 1), ("0212", (62, 20, 170, 205), 0), ("0188", (50, 120, 215, 245), 1), ("0152", (105, 150, 215, 222), 1), ("0216", (60, 152, 240, 280), 1)]
s = new_session("isnet-general-use")
def trim(im):
    a = np.array(im); b = a[..., 3] > 24; y, x = np.where(b); return Image.fromarray(a[y.min():y.max() + 1, x.min():x.max() + 1])
def biggest(m): l, n = nd.label(m); return l == 1 + np.argmax(nd.sum(m, l, range(1, n + 1)))
for i, (k, b, left) in enumerate(BIRDS):
    im = Image.open(src / f"BirdsAsiaJohnGoVGoul_{k}.jpg").convert("RGB"); S = im.width / 250; o = np.array(remove(im.crop([int(v * S) for v in b]), session=s)).astype("f4")
    a = o[..., 3] / 255; a = np.clip((a - .35) / .5, 0, 1); a *= nd.binary_dilation(biggest(nd.binary_opening(a > .5, iterations=4)), iterations=6)
    # The dark birds were painted for white paper. Lift their shadows a little so they stand out on a dark window.
    c = o[..., :3] / 255; l = c.mean(-1, keepdims=True); c = np.clip(c * (1 + .55 * (1 - l) ** 2) + .02, 0, 1)
    im = trim(Image.fromarray((np.dstack([c, a]) * 255).astype("u1"))); im = im.transpose(Image.FLIP_LEFT_RIGHT) if left else im
    im.thumbnail((620, 620), Image.LANCZOS); im.save(out / f"bird{i}.png", optimize=True)
def plate(name, to, cut=None, grow=0, solid=None):
    """An engraving without its captions: ink stays dark, paper turns clear outside the drawing."""
    im = Image.open(src / name).convert("L"); im = im.crop(cut) if cut else im; im = im.resize((im.width * 2, im.height * 2), Image.LANCZOS); g = np.array(im).astype("f4") / 255; paper = g > .8
    l, n = nd.label(paper); edge = set(np.unique(np.concatenate([l[0], l[-1], l[:, 0], l[:, -1]]))) - {0}; m = ~np.isin(l, list(edge)); m = nd.binary_closing(m, iterations=grow) if grow else m
    m = biggest(nd.binary_opening(m, iterations=5)); m = nd.binary_fill_holes(nd.binary_dilation(m, iterations=3)); a = nd.gaussian_filter(m.astype("f4"), 1.2)
    if solid: h = Image.new("L", im.size); ImageDraw.Draw(h).polygon(solid, fill=255); a = np.maximum(a, nd.gaussian_filter(np.array(h) / 255., 1.2))
    if name == "Gray907.png": a = a * np.clip((a.shape[1] - 40 - np.arange(a.shape[1])) / 230, 0, 1)[None]  # the page ends here, the ear canal does not
    v = (np.clip((g - .12) / .8, 0, 1) * 255).astype("u1"); im = trim(Image.fromarray(np.dstack([v, v, v, (a * 255).astype("u1")]))); im.thumbnail((900, 1000), Image.LANCZOS); im.save(out / to, optimize=True)
import shutil; shutil.copy(here / "out/art/raw/head.png", src / "Gray994.png")
# The forehead and the bridge of the nose run off the page, so their outline is given by hand.
NOSE = [(x / 1.5 + 580, y / 1.5) for x, y in [(385, 55), (432, 18), (480, 10), (558, 10), (590, 130), (590, 290), (642, 388), (742, 518), (830, 598), (841, 660), (822, 700), (798, 714), (752, 700), (640, 752), (100, 700), (20, 424), (240, 392), (330, 318), (368, 200)]]
plate("Gray994.png", "head.png", solid=NOSE); plate("Gray907.png", "ear.png", cut=(0, 0, 512, 530), grow=2)
# The vocal folds fade out at the edge like the drawing does. Its pointer lines are painted over.
import cv2
im = Image.open(src / "Gray956.png").convert("L"); im = im.resize((im.width * 2, im.height * 2), Image.LANCZOS); g = np.array(im); m = np.zeros_like(g)
for a, b in [((175, 88), (236, 206)), ((341, 48), (305, 184)), ((430, 95), (323, 221)), ((484, 125), (322, 257)), ((558, 184), (343, 345)), ((608, 244), (385, 394)), ((608, 404), (468, 426)), ((610, 493), (402, 490)), ((490, 622), (355, 533)), ((302, 432), (302, 668))]: cv2.line(m, a, b, 255, 8)
g = cv2.inpaint(g, m, 6, cv2.INPAINT_TELEA)[110:640, 10:600].astype("f4") / 255; y, x = np.mgrid[0:530, 0:590]; r = np.hypot((x - 294) / 285, (y - 262) / 255); a = np.clip((1 - r) / .16, 0, 1)
v = (np.clip((g - .2) / .72, 0, 1) * 255).astype("u1"); Image.fromarray(np.dstack([v, v, v, (a * 255).astype("u1")])).save(out / "folds.png", optimize=True)
o = remove(Image.open(src / "MicrophoneNeumannU89iA_clean.jpg").convert("RGB"), session=s); o = trim(o); o.save(out / "mic.png", optimize=True)
W = Image.new("RGB", (2000, 1500), (14, 17, 18))
for i, f in enumerate(sorted(out.glob("*.png"))): t = Image.open(f).convert("RGBA"); print(f.name, t.size, f.stat().st_size // 1024, "KB"); t.thumbnail((390, 490)); W.paste(t, (400 * (i % 5) + 5, 500 * (i // 5) + 5), t)
W.save(here / "out/art/sheet.png")
