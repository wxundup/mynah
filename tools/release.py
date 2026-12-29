"""Builds the setup, the small update and the signed note that tells every installed Mynah about them.

    python tools/release.py              build only, into dist/release
    python tools/release.py --publish    build, push, and put it out on GitHub

The version comes from Cargo.toml and the notes from the first section of CHANGELOG.md. The signing key is ~/.mynah/update.key.
Without it no installed Mynah accepts an update, so keep a copy somewhere safe.
"""
import hashlib, json, os, pathlib, re, shutil, subprocess, sys
os.chdir(pathlib.Path(__file__).resolve().parent.parent)
REPO, OUT, publish = "wxundup/mynah", pathlib.Path("dist/release"), "--publish" in sys.argv
KEY = pathlib.Path(os.environ.get("MYNAH_KEY") or pathlib.Path.home() / ".mynah" / "update.key")
ISCC = next(p for p in [pathlib.Path(os.environ["LOCALAPPDATA"], "Programs", "Inno Setup 6", "ISCC.exe"), pathlib.Path(os.environ["ProgramFiles(x86)"], "Inno Setup 6", "ISCC.exe")] if p.exists())
def ask(*a): return subprocess.run(a, check=True, capture_output=True, text=True, encoding="utf8").stdout.strip()
def run(*a): subprocess.run(a, check=True)

version = re.search(r'^version = "(.+)"', pathlib.Path("Cargo.toml").read_text("utf8"), re.M)[1]; tag = f"v{version}"
top, notes = re.search(r"^## (\S+)\n(.*?)(?=^## |\Z)", pathlib.Path("CHANGELOG.md").read_text("utf8"), re.M | re.S).groups()
if top != version: sys.exit(f"CHANGELOG.md starts with {top}, but Cargo.toml says {version}.")
if not KEY.exists(): sys.exit(f"The signing key {KEY} is missing. No installed Mynah would accept this update.")
def ready():
    if ask("git", "status", "--porcelain"): sys.exit("There are uncommitted changes.")
    if ask("git", "branch", "--show-current") != "main": sys.exit("This is not the main branch.")
    if ask("git", "ls-remote", "--tags", "origin", tag): sys.exit(f"{tag} is already out. Raise the version first.")
if publish: ready()

run(str(pathlib.Path(os.environ["ProgramFiles"], "Git", "bin", "bash.exe")), "tools/package.sh")
shutil.rmtree(OUT, ignore_errors=True); OUT.mkdir(parents=True)
(OUT / "terms.txt").write_text(pathlib.Path("assets/setup/terms.txt").read_text("utf8") + pathlib.Path("vendor/tensorrt/NVIDIA-LICENSE.txt").read_text("utf8"), "utf-8-sig")
made = [subprocess.Popen([str(ISCC), "/Q", f"/DVersion={version}", f"/DOut={OUT.resolve()}", *extra, "tools\\setup.iss"]) for extra in ([], ["/DSmall"])]
if any([p.wait() for p in made]): sys.exit("The setup could not be built.")

def about(name): b = (OUT / name).read_bytes(); return dict(url=f"https://github.com/{REPO}/releases/download/{tag}/{name}", size=len(b), sha256=hashlib.sha256(b).hexdigest())
models = re.search(r'pub const MODELS: &str = "(.+?)"', pathlib.Path("src/setup.rs").read_text("utf8"))[1]
offer = dict(version=version, notes=[l[2:] for l in notes.splitlines() if l.startswith("- ")], models=models, small=about("Mynah-Update.exe"), full=about("Mynah-Setup.exe"))
(OUT / "offer.json").write_text(json.dumps(offer), "utf8")
run(os.path.abspath("target/release/mynah-cli.exe"), "sign", str(KEY), str(OUT / "offer.json"), str(OUT / "update.json"))
(OUT / "notes.md").write_text(f"""{notes.strip()}

## Install

Download `Mynah-Setup.exe` below and run it. You need 64-bit Windows 10 or 11 and an NVIDIA card, RTX 20 series, GTX 16 series or newer. The setup is not code signed, so Windows SmartScreen warns about it: choose **More info**, then **Run anyway**. The first time it opens, Mynah downloads another 320 to 490 MB from NVIDIA. No voice is included.

`Mynah-Update.exe` is only for the updater inside Mynah.

SHA-256 of the setup: `{offer["full"]["sha256"]}`
""", "utf8")
for f in ("full", "small"): print(offer[f]["url"].rsplit("/")[-1], offer[f]["size"] >> 20, "MB")
if publish:
    ready(); run("git", "push", "origin", "main")
    run("gh", "release", "create", tag, *(str(OUT / f) for f in ("Mynah-Setup.exe", "Mynah-Update.exe", "update.json")), "-R", REPO, "--target", ask("git", "rev-parse", "HEAD"), "--title", f"Mynah {version}", "--notes-file", str(OUT / "notes.md"))
