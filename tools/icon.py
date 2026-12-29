"""Draws assets/mark.svg as mark.png and app.ico. Run: uv run --with resvg-py --with pillow python tools/icon.py"""
import io, pathlib, resvg_py
from PIL import Image
a = pathlib.Path(__file__).parent.parent / "assets"
png = resvg_py.svg_to_bytes(svg_string=(a / "mark.svg").read_text(), width=512, height=512)
im = Image.open(io.BytesIO(bytes(png))).convert("RGBA"); im.resize((128, 128), Image.LANCZOS).save(a / "mark.png")
im.save(a / "app.ico", sizes=[(s, s) for s in (16, 20, 24, 32, 48, 64, 128, 256)])
