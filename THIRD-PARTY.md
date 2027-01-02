# Third-party parts of Mynah

| Part | Used for | License |
|---|---|---|
| [NVIDIA TensorRT 11.5](https://developer.nvidia.com/tensorrt) (headers in `vendor`) | Running the networks | Headers Apache 2.0. The DLLs are not included, see below |
| [RVC](https://github.com/RVC-Project/Retrieval-based-Voice-Conversion-WebUI) and [Applio](https://github.com/IAHispano/Applio) | Voice network design, checkpoint format, network code used by `tools/train.py` and `tools/make.py`. The base model for Make a voice is downloaded from Applio's collection | MIT |
| [ContentVec](https://github.com/auspicious3000/contentvec) | Understanding speech | MIT |
| [Spin](https://github.com/vectominist/spin) | Understanding speech, for voices trained with it | MIT |
| [RMVPE](https://github.com/Dream-High/RMVPE) | Pitch | Apache 2.0 |
| [FCPE](https://github.com/CNChTu/FCPE) | Pitch | MIT |
| [RNNoise](https://github.com/xiph/rnnoise) through [nnnoiseless](https://github.com/jneem/nnnoiseless) | Speech detection | BSD 3-Clause |
| [hush](https://huggingface.co/weya-ai/hush) through [hush-vani](https://github.com/Allenmylath/Hush-vani) | Telling your voice from other sounds | Apache 2.0 |
| [egui](https://github.com/emilk/egui) | Window | MIT or Apache 2.0 |
| [Symphonia](https://github.com/pdeljanov/Symphonia), unmodified | Reading sound files | MPL 2.0 |
| [RealFFT](https://github.com/HEnquist/realfft), [windows-rs](https://github.com/microsoft/windows-rs), [rtrb](https://github.com/mgeier/rtrb) | Math, Windows, passing audio between threads | MIT or Apache 2.0 |
| [Familjen Grotesk](https://fonts.google.com/specimen/Familjen+Grotesk) | Typeface | SIL Open Font License 1.1 |
| [Phosphor Icons](https://phosphoricons.com) | Icons | MIT |
| John Gould, *The Birds of Asia*, volume V, from [Wikimedia Commons](https://commons.wikimedia.org/wiki/Category:The_Birds_of_Asia) | The nine birds | Public domain |
| Henry Gray, *Anatomy of the Human Body*, plates 907, 956 and 994, from Wikimedia Commons | Head, vocal cords, ear | Public domain |
| Photo "Microphone Neumann U89i" from Wikimedia Commons | The microphone on How it works | Public domain |

Not included: [VB-CABLE](https://vb-audio.com/Cable/) by VB-Audio, which is donationware. Mynah downloads it from VB-Audio
when someone asks for it. Its licence forbids building it into another program's installer without the author's agreement.

Not included either: NVIDIA's TensorRT libraries. Mynah downloads them from NVIDIA's own package server to the PC that uses
them, under [NVIDIA's licence](vendor/tensorrt/NVIDIA-LICENSE.txt), which the setup shows first.

Make a voice also downloads [Mini LibriSpeech](https://www.openslr.org/31/), volunteers reading aloud, based on LibriSpeech by
Vassil Panayotov and others (2015), under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Mynah uses it only for training on that PC.

No Vonovox code is in here. The Spin weights are the ones in [Applio's collection](https://huggingface.co/IAHispano/Applio/tree/main/Resources/embedders/spin),
byte for byte. The full licence texts are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
