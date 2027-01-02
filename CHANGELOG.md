# Changes

`python tools/release.py` takes the notes for a release, and for the update window inside Mynah, from the first section. Keep one line per point.

## 0.3.0

- Double-click a `.pth` in File Explorer and Mynah adds the voice, also when it is already open.
- Mynah notices a voice you just downloaded and asks whether to add it. You can switch that off in Settings.
- New: Make a voice. A few minutes of one person's recordings become a voice, inside Mynah.
- New: First steps. Everyone gets them once after this update: your microphone, your voice, its pitch, and Discord. Your voices and settings stay, and you can skip them.
- Voices made in Mynah also match how much the melody of the person moves, not only how high they talk.

## 0.2.2

- Downloads are much faster where one connection to the server is slow. Mynah uses eight, and replaces any that crawl.
- The first start shows how fast NVIDIA's files arrive and how long they still take.
- PyTorch, the big download in Fit to me, goes on where it stopped instead of starting over.

## 0.2.1

- Open Fit to me and choose Install training tools. Mynah downloads about 3.5 GB and checks your NVIDIA GPU. You can keep using Mynah during setup.
- You still need an RVC v2 voice and the recordings it was trained on.

## 0.2.0

- The first version with a setup. Mynah gets the files your graphics card needs from NVIDIA by itself, for RTX 20 to 50 and GTX 16.
- Mynah updates itself. It tells you when a new version is ready, and installs it when you say so.
- Only your voice is changed. Music and noise around you pass through as they are.
- The start and end of a sentence no longer jump to a wrong pitch, and hums stay hums.
- A new sound, Everyday call, and microphones that wear your voice the way real ones do.
