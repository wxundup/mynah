"""Cuts the fonts down to what the app uses. Run: uv run --with fonttools python tools/fonts.py SRC_DIR"""
import sys, pathlib
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from fontTools import subset
src, out = pathlib.Path(sys.argv[1]), pathlib.Path(__file__).parent.parent / "assets"
for name, w in [("text", 430), ("strong", 620)] if (src / "FamiljenGrotesk.ttf").exists() else []:
    f = instantiateVariableFont(TTFont(src / "FamiljenGrotesk.ttf"), {"wght": w}); f.save(out / f"{name}.ttf")
ICONS = [0xe326, 0xe328, 0xe44a, 0xe45a, 0xe2a6, 0xe3ee, 0xe46c, 0xe3d0, 0xe39e, 0xe3d4, 0xe4a6, 0xe272, 0xe4f6, 0xe136, 0xe13a, 0xe038, 0xe256, 0xe6b6, 0xe2de, 0xe248, 0xe3b4, 0xe4e0, 0xe1fe, 0xe2d8, 0xe802, 0xe4c2, 0xe72c, 0xe182, 0xe3f6, 0xe46e, 0xe434, 0xe0e6, 0xeca8, 0xe16c, 0xe70c, 0xe138, 0xe06c, 0xe5a6, 0xe75c]
for a, b in [("ph.ttf", "icons.ttf"), ("phf.ttf", "icons-fill.ttf")]:
    f = TTFont(src / a); s = subset.Subsetter(); s.populate(unicodes=ICONS); s.subset(f); f.save(out / b)
