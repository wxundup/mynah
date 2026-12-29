"""Prints the table in src/nvidia.rs: where each TensorRT file sits inside NVIDIA's own Windows package, so the app can
fetch only the files one graphics card needs. Run it again after moving to another TensorRT version. The package's own list
of hashes is from before NVIDIA signed the files, so they are taken from an installed copy that has the same checksum.

    python tools/nvidia.py 11.5.0.63 tools/.venv/Lib/site-packages/tensorrt_libs
"""
import concurrent.futures, hashlib, io, os, re, sys, urllib.request, zipfile, zlib

INDEX = "https://pypi.nvidia.com/tensorrt-cu12-libs/"
def get(url, a=None, b=None):
    r = urllib.request.Request(url, headers={"Range": f"bytes={a}-{b}"} if a is not None else {})
    with urllib.request.urlopen(r, timeout=60) as f: return f.read(), f.headers

class Remote(io.RawIOBase):
    """Just enough of a file for zipfile to read the table of contents without downloading two gigabytes."""
    def __init__(self, url):
        self.url, self.at = url, 0
        self.size = int(get(url, 0, 0)[1]["Content-Range"].split("/")[1])
    def seekable(self): return True
    def readable(self): return True
    def tell(self): return self.at
    def seek(self, n, how=0): self.at = n + (0, self.at, self.size)[how]; return self.at
    def read(self, n=-1):
        n = self.size - self.at if n < 0 else min(n, self.size - self.at)
        if n <= 0: return b""
        b = get(self.url, self.at, self.at + n - 1)[0]; self.at += len(b); return b

name = re.search(rf'href="(tensorrt_cu12_libs-{re.escape(sys.argv[1])}-[^"#]*win_amd64\.whl)', get(INDEX)[0].decode()).group(1)
z = zipfile.ZipFile(Remote(INDEX + name))
print(f'const PACKAGE: &str = "{INDEX}{name}";')

def row(i):
    f = i.filename.split("/")[-1]; assert i.compress_type == zipfile.ZIP_DEFLATED
    head = get(INDEX + name, i.header_offset, i.header_offset + 29)[0]; assert head[:4] == b"PK\3\4"
    start = i.header_offset + 30 + int.from_bytes(head[26:28], "little") + int.from_bytes(head[28:30], "little")
    sha, crc = hashlib.sha256(), 0
    with open(os.path.join(sys.argv[2], f), "rb") as h:
        while d := h.read(1 << 23): sha.update(d); crc = zlib.crc32(d, crc)
    assert crc == i.CRC, f"{f} is not the file in the package"
    return f'    Piece {{ file: "{f}", at: {start}, packed: {i.compress_size}, size: {i.file_size}, sha256: "{sha.hexdigest()}" }},'

want = [i for i in sorted(z.infolist(), key=lambda i: i.filename) if re.search(r"/(nvinfer_\d+\.dll|nvonnxparser|nvinfer_builder_resource_sm(75|86|89|120)_)", i.filename)]
with concurrent.futures.ThreadPoolExecutor(5) as e: print(*e.map(row, want), sep="\n")
