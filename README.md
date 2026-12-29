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

**Match me to a recording** takes a clip of the voice you want to sound like, listens to you for ten seconds, and sets
pitch, melody, throat and tone. Right-click **Mute** or **My real voice** to give them a key that works inside games.
Hold Shift while dragging for fine steps, double-click a slider to reset it.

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
`soak in.wav out.wav` (changes every setting at random). `tools/check_engine.py` compares the engine with PyTorch, and
`tools/shot.sh` takes pictures of the window. `mynah-cli devices` lists the audio devices and which apps use them.
`cargo test -- --ignored` also downloads the VB-CABLE installer and checks its signature, without starting it. Set `MYNAH_DATA` to keep tests away from your own voices.
