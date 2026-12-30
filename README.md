# Mynah

Talk in another voice, live. Mynah turns your microphone into any RVC v2 voice on an NVIDIA graphics card and hands the
result to Discord, games or OBS through [VB-CABLE](https://vb-audio.com/Cable/).

![The Talk page: you, the voice, and the ear that hears it](docs/window.png)

## Install

**[Download Mynah](https://github.com/wxundup/mynah/releases/latest/download/Mynah-Setup.exe)** (510 MB) and run it. The link always gives the newest version. You need:

- 64-bit Windows 10 (2004 or newer) or Windows 11
- An NVIDIA card: RTX 20 series, GTX 16 series or newer, with a driver from May 2025 or later
- A voice, which is a `.pth` file. None is included.

The setup is not code signed, so Windows SmartScreen warns about it. Choose **More info**, then **Run anyway**. Each
[release](https://github.com/wxundup/mynah/releases) lists the SHA-256 of its setup, so you can check your download.

## Use it

1. Open Mynah. The first time, it downloads 320 to 490 MB of software for your graphics card from NVIDIA.
2. Drop a voice (`.pth` or `.zip`) on the window. An `.index` next to it is picked up too. The first voice of each sample
   rate makes Mynah compile its networks for your graphics card, which takes about a minute, once.
3. If VB-CABLE is missing, press **Install VB-CABLE**. Mynah downloads it from VB-Audio, checks that VB-Audio signed it,
   and opens its installer. Restart the PC afterwards.
4. In the other app, choose **CABLE Output** as the microphone.

Your voice never leaves your PC. Use voices of people who agreed to it.

The window has six pages:

- **Talk** shows whether it works: you, the voice, and the ear that hears it. Whatever is broken turns orange.
- **Voices** picks who you sound like, how high, and how big the throat is. **Set this up for me** takes a clip of the
  voice, listens to you for ten seconds, and sets all of it.
- **Fit to me** trains the voice on your sounds. See below.
- **Sound** holds the effects, each with a drawing of what it does.
- **How it works** explains voices and microphones with your own voice moving through the pictures.
- **Settings** has devices, delay, what happens to the sounds around you, and the keys that work inside games.

Hold Shift while dragging for fine steps, double-click a slider to reset it.

## Updates

Mynah asks GitHub for a newer version when it opens and every six hours. When there is one, an **Update** button appears
above Settings. Press it, read what is new, and choose **Update and restart**. Your voices and settings stay. Mynah only
installs updates signed with its own key. To stop it from looking, switch off **Look for updates by itself** in Settings.

## Fit a voice to yourself

A voice model has only heard its own recordings, so it guesses at your sounds. **Fit to me** has you read a few minutes of
sentences and teaches the voice what they mean, in about three minutes. It adds a second voice and leaves the first alone.
You also need the folder of recordings the voice was made from.

On a fresh PC, open **Fit to me** and choose **Install training tools**. Keep Mynah open during the roughly
3.5 GB download. It installs a private Python 3.12 environment, CUDA PyTorch, Applio, ContentVec and RMVPE
under `%LOCALAPPDATA%\Mynah\training`, then checks both models on your NVIDIA GPU. If setup stops, choose
**Try again**. You can install the tools before adding a voice. The voice and its training recordings are separate.

Development builds can still use the project's `tools/.venv` and an Applio checkout set through `APPLIO_DIR`.

[docs/voice-research.md](docs/voice-research.md) explains how voices and microphones work, what gives an AI voice away,
what Mynah does about it, and what that measured.

## How the delay stays low

| Part | Balanced setting |
|---|---|
| Microphone, shared Windows mode | about 10 ms, 3 ms in exclusive mode |
| Telling your voice from the sounds around it | 12 ms, or none if everything may change |
| Collecting one block | 20 ms |
| Hearing ahead, which makes word starts cleaner | 20 ms |
| Crossfade between blocks | 10 ms |
| Graphics card | about 4 ms on an RTX 5070 Ti |
| Reserve and output into VB-CABLE | about 9 ms |

Your voice is cut out of the microphone signal and only that part is converted (`src/split.rs`). Everything else is held back
just as long and put underneath, so music and noise pass through unchanged.

Pitch, noise and the phase of the voice live on one fixed timeline (`src/convert.rs`), so neighbouring blocks agree with
each other and need only a short crossfade. The reserve before the output follows the clocks of both devices and how busy
the graphics card is (`src/drift.rs`).

## Build it

Written in Rust, with one C++ file (`native/gpu.cpp`) because TensorRT only has a C++ interface. Needs Rust, Visual Studio
C++ tools, CUDA 12.9 headers, and the `models` folder. The easiest way to get `models` is to copy it from an installed Mynah.

    cargo test
    bash tools/package.sh                # builds and fills dist/Mynah
    python tools/release.py              # also builds the setup and the update, needs Inno Setup 6.7
    python tools/release.py --publish    # and puts them on GitHub

For a new version, raise it in `Cargo.toml`, describe it at the top of `CHANGELOG.md`, commit, and publish. Raise `MODELS` in
`src/setup.rs` when the networks changed, so that updates bring them along.

`models` comes from `tools/export.py`, which rewrites the public PyTorch checkpoints as fixed networks. NVIDIA's files are
fetched when they are missing (`src/nvidia.rs`), into `%LOCALAPPDATA%\Mynah\runtime`. `tools/nvidia.py` finds them inside NVIDIA's
package.

The scripts in `tools` that measure voices were written for one PC and have its folders in them.

Checks: `mynah-cli render VOICE in.wav out.wav`, `bench VOICE`, `live VOICE in.wav` (through real devices),
`soak in.wav out.wav` (changes every setting at random). `tools/check_engine.py` compares the engine with PyTorch, `tools/lab.sh` measures how natural a voice
sounds, `tools/scale.py` checks a sung scale note by note, and
`tools/shot.sh` takes pictures of the window. `mynah-cli speak VOICE in.wav out.wav` puts a file through the whole live path, `split in.wav voice.wav rest.wav` takes it
apart, `sound NAME in.wav out.wav` runs only the effects, `tools/ends.py` compares the pitch at the start and end of every word, and `tools/nisqa.py` hears grain. `mynah-cli devices` lists the audio devices and which apps use them.
`cargo test -- --ignored` also downloads one of NVIDIA's files and the VB-CABLE installer, and checks both without starting them. Set `MYNAH_DATA` to keep tests away from your own voices.
