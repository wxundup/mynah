# Tasks

Asked for, and where it stands.

- [x] Pick the language by what the job needs: Rust, with a small C++ layer because TensorRT only has a C++ API
- [x] RVC v2 conversion on the GPU, real time (TensorRT, CUDA graphs)
- [x] RMVPE and FCPE pitch, ContentVec and Spin content models, training index lookup
- [x] Voices at 32, 40 and 48 kHz, imported without Python
- [x] Post-processing that sounds natural, with everything Vonovox sells as premium
- [x] Tune my voice to match the target voice
- [x] Live microphone to virtual cable, as low delay as possible
- [x] Noise removal and speech detection
- [x] Monitor, passthrough, mute key, sound files as microphone, recording (Vonovox has or the user added these)
- [x] A proper interface
- [x] Install VB-CABLE for people who do not have it
- [x] Packaged app that starts without a console or batch file
- [x] Private GitHub repository
- [x] An interface a casual person understands: six pages, pictures that show what each thing does
- [x] Research: how a throat makes a voice, what a microphone adds, what gives an AI voice away (docs/voice-research.md)
- [x] Put the liveliness back: pitch wobble beat by beat, breath that pulses with the voice
- [x] Train the voice on the user's own sounds (Fit to me)

Decided: no code from Vonovox. It is closed source, so only the open projects under it are used.

Left out or open:

- [ ] Try it with the real microphone and by ear
- [ ] Hear whether Fit to me helps a real person. The scores cannot tell it apart from the voice at its normal settings.
- [ ] A voice trained on a real person's recordings. BrattyWarm learned from generated speech, and that caps it.
- [ ] A better decoder than HiFi-GAN, the largest remaining source of an artificial sound. Every voice would need training again.
- [ ] AP-BWE upscaling. It wants to hear far ahead, which costs delay. "Air" fills the top octave without any.
- [ ] ASIO devices. Windows' own low-latency and exclusive modes are used instead.
- [ ] Run the VB-CABLE installer for real on a PC without it. Everything up to starting it is tested.
- [ ] Try RTX 20, 30 and 40 cards. Only an RTX 5070 Ti was tested.

Asked 2026-12-29: the do re mi exercise

- [x] Research how a voice goes up and down in pitch, and add it to docs/voice-research.md
- [x] Sing a rising do re mi fa sol la ti do through Mynah and have every note come out in tune and steady (measured, not heard)
- [x] Build what was missing: held notes are noticed, and the melody setting leaves them alone

Asked 2026-12-29: an update system, a setup and a release, to give Mynah to somebody else

- [x] A setup that needs no administrator, and fetches the right NVIDIA files on the first start
- [x] Updates from inside Mynah, signed with the project's own key
- [x] One command that builds and publishes a release (`tools/release.py`)

Asked 2027-01-01: voices from Explorer, making a voice from a few clips, and first steps for newcomers

- [x] A `.pth` opened in File Explorer is added, also when Mynah is already running
- [x] Mynah notices a voice that was just downloaded and asks whether to add it
- [x] Make a voice from a few clips, inside the app
- [x] Training compared with real recordings of volunteers, never with generated speech. Close to the person, not one to one: accent and rhythm stay with whoever talks. Numbers in docs/voice-research.md, `tools/real.py` repeats them
- [ ] Somebody listens to a made voice. So far only measured
- [ ] Try Make a voice on a real card with 6 or 8 GB. It learns in smaller steps there, tested only with a limit on a 16 GB card
- [x] First steps: microphone, first voice, pitch, Discord. Mynah does the settings
- [ ] Buttons on a Stream Deck (asked 2026-12-29, not started)
