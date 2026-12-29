# Mynah

Talk in another voice, live. Mynah turns your microphone into any RVC v2 voice on an NVIDIA graphics card and hands the
result to Discord, games or OBS through [VB-CABLE](https://vb-audio.com/Cable/).

Written in Rust, with one C++ file (`native/gpu.cpp`) because TensorRT only has a C++ interface.

## Use it

1. Open `dist/Mynah/mynah.exe`.
2. Drop a voice (`.pth` or `.zip`) on the window. An `.index` next to it is picked up too. The first voice of each sample
   rate makes Mynah compile its networks for your graphics card, which takes about a minute, once.
3. If VB-CABLE is missing, press **Install VB-CABLE**. Mynah downloads it from VB-Audio, checks that VB-Audio signed it,
   and opens its installer. Restart the PC afterwards.
4. In the other app, choose **CABLE Output** as the microphone.

The window has six pages:

- **Talk** shows whether it works: you, the voice, and the ear that hears it. Whatever is broken turns orange.
- **Voices** picks who you sound like, how high, and how big the throat is. **Set this up for me** takes a clip of the
  voice, listens to you for ten seconds, and sets all of it.
- **Fit to me** trains the voice on your sounds. See below.
- **Sound** holds the effects, each with a drawing of what it does.
- **How it works** explains voices and microphones with your own voice moving through the pictures.
- **Settings** has devices, delay and the keys that work inside games.

Hold Shift while dragging for fine steps, double-click a slider to reset it.

## Fit a voice to yourself

A voice model has only heard its own recordings, so it guesses at your sounds. **Fit to me** has you read a few minutes of
sentences and teaches the voice what they mean, in about three minutes. It adds a second voice and leaves the first alone.
You also need the folder of recordings the voice was made from.

This runs `tools/train.py`, which is not part of the packaged app. Mynah looks for it in a `tools` folder next to the exe
or in any folder above it, so `dist/Mynah` inside this project finds it. It needs a Python in `tools/.venv` with PyTorch
for CUDA, and an [Applio](https://github.com/IAHispano/Applio) folder with its models, set in `tools/nets.py`.

[docs/voice-research.md](docs/voice-research.md) explains how voices and microphones work, what gives an AI voice away,
what Mynah does about it, and what that measured.

## How the delay stays low

| Part | Balanced setting |
|---|---|
| Microphone, shared Windows mode | about 10 ms, 3 ms in exclusive mode |
| Collecting one block | 20 ms |
| Hearing ahead, which makes word starts cleaner | 20 ms |
| Crossfade between blocks | 10 ms |
| Graphics card | about 4 ms on an RTX 5070 Ti |
| Reserve and output into VB-CABLE | about 9 ms |

Pitch, noise and the phase of the voice live on one fixed timeline (`src/convert.rs`), so neighbouring blocks agree with
each other and need only a short crossfade. The reserve before the output follows the clocks of both devices and how busy
the graphics card is (`src/drift.rs`).

## Build it

Needs Rust, Visual Studio C++ tools, CUDA 12.9 headers, and the `models` and `runtime` folders.

    cargo test
    bash tools/package.sh          # builds and fills dist/Mynah

`models` comes from `tools/export.py`, which rewrites the public PyTorch checkpoints as fixed networks. `runtime` holds
`nvinfer_11.dll`, `nvonnxparser_11.dll` and `nvinfer_builder_resource_sm120_11.dll` from the `tensorrt` Python package.
Cards other than the RTX 50 series need their own `nvinfer_builder_resource_sm*_11.dll`.

Checks: `mynah-cli render VOICE in.wav out.wav`, `bench VOICE`, `live VOICE in.wav` (through real devices),
`soak in.wav out.wav` (changes every setting at random). `tools/check_engine.py` compares the engine with PyTorch, `tools/lab.sh` measures how natural a voice
sounds, `tools/scale.py` checks a sung scale note by note, and
`tools/shot.sh` takes pictures of the window. `mynah-cli devices` lists the audio devices and which apps use them.
`cargo test -- --ignored` also downloads the VB-CABLE installer and checks its signature, without starting it. Set `MYNAH_DATA` to keep tests away from your own voices.
