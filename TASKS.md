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

Decided: no code from Vonovox. It is closed source, so only the open projects under it are used.

Left out or open:

- [ ] Try it with the real microphone and by ear (needs YJ)
- [ ] AP-BWE upscaling. It wants to hear far ahead, which costs delay. "Air" fills the top octave without any.
- [ ] ASIO devices. Windows' own low-latency and exclusive modes are used instead.
- [ ] Run the VB-CABLE installer for real on a PC without it. Everything up to starting it is tested.
- [ ] Before sharing: VB-Audio's agreement to the install button, compiler files for other NVIDIA generations, and NVIDIA's redistribution terms
