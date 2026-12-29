"""Collects the licence texts of everything inside Mynah into THIRD-PARTY-LICENSES.txt. Needs gh. Run it when a dependency changes.

    python tools/licenses.py
"""
import collections, concurrent.futures, json, pathlib, re, subprocess
def run(*a): return subprocess.run(a, capture_output=True, text=True, encoding="utf8")
T = "x86_64-pc-windows-msvc"
packages = json.loads(run("cargo", "metadata", "--format-version", "1", "--filter-platform", T).stdout)["packages"]
want = {tuple(l.split()[:2]) for l in run("cargo", "tree", "-e", "normal", "--target", T, "--prefix", "none", "-f", "{p}").stdout.splitlines() if l.strip()}
texts, none = collections.OrderedDict(), []
def add(who, t):
    t = t.replace("\r\n", "\n").strip(); texts.setdefault(re.sub(r"\s+", " ", t), [t, []])[1].append(who)
name = re.compile(r"^(licen[sc]e|copying|notice|copyright|unlicense|ofl)", re.I)
for p in sorted(packages, key=lambda p: p["name"]):
    if (p["name"], "v" + p["version"]) not in want or p["name"] == "mynah": continue
    d = pathlib.Path(p["manifest_path"]).parent; who = f"{p['name']} {p['version']} ({p['license']}) {p['repository'] or 'https://crates.io/crates/' + p['name']}"
    f = [x for x in d.rglob("*") if x.is_file() and name.match(x.name) and x.suffix.lower() not in (".rs", ".py", ".c", ".h") and len(x.relative_to(d).parts) <= 3]
    if not f: none.append(who + (" by " + ", ".join(p["authors"]) if p["authors"] else ""))
    for x in f: add(who, x.read_text("utf8", "replace"))
REPOS = [("RVC, voice network design", "RVC-Project/Retrieval-based-Voice-Conversion-WebUI"), ("Applio, network code and weights", "IAHispano/Applio"), ("ContentVec, weights", "auspicious3000/contentvec"),
         ("Spin, weights", "vectominist/spin"), ("RMVPE, weights", "Dream-High/RMVPE"), ("FCPE, weights", "CNChTu/FCPE"), ("RNNoise, weights", "xiph/rnnoise"), ("egui", "emilk/egui"), ("AccessKit", "AccessKit/accesskit"), ("Symphonia", "pdeljanov/Symphonia"), ("profiling", "aclysma/profiling")]
def fetch(r):
    x = run("gh", "api", f"repos/{r[1]}/license"); return json.loads(x.stdout) if x.returncode == 0 else None
with concurrent.futures.ThreadPoolExecutor(6) as e:
    import base64
    for (what, repo), l in zip(REPOS, e.map(fetch, REPOS)):
        who = f"{what} https://github.com/{repo}"
        if l: add(f"{who} ({l['license']['spdx_id']})", base64.b64decode(l["content"]).decode())
        else: none.append(who)
for f, who in [("FamiljenGrotesk-OFL.txt", "Familjen Grotesk (OFL-1.1)"), ("Phosphor-MIT.txt", "Phosphor Icons (MIT)")]: add(who, pathlib.Path("assets", f).read_text("utf8"))
o = ["Licences of the software inside Mynah. THIRD-PARTY.md has the short overview.", "The unmodified source of every Rust package, including those under the MPL 2.0, is at https://crates.io/crates/<name>/<version>.", ""]
if none: o += ["These state their licence but carry no text of their own. The standard texts are further down."] + ["  " + n for n in none] + [""]
for t, w in texts.values(): o += ["=" * 78] + list(dict.fromkeys(w)) + ["-" * 78, t, ""]
pathlib.Path("THIRD-PARTY-LICENSES.txt").write_text("\n".join(o), "utf8", newline="\n")
print(len(texts), "texts,", len(want), "packages. Without a text:", *none, sep="\n  ")
