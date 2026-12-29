# What makes a voice sound real, and what Mynah does about it

This note answers four questions: how a throat makes a voice, what a microphone does to it, what gives an AI voice away, and which of those causes Mynah fixes. Statements about the world have a source. Statements about Mynah are measurements, and the table near the end lists them.

## How a throat makes a voice

Air pressure from the lungs pushes the two vocal cords apart, and they close again by themselves, over and over. Each closing sends a small shock into the throat. Folds that shut abruptly give a bright sound, folds that never quite shut give a breathy one, and the escaping air adds a hiss that sits mostly above 2 kHz ([Zhang 2016](https://pmc.ncbi.nlm.nih.gov/articles/PMC5412481/)). Among 50 American speakers the cords closed about 192 to 215 times a second for women and 110 to 121 for men, depending on the vowel ([Lulich 2012](https://pmc.ncbi.nlm.nih.gov/articles/PMC3477192)). That rate is the pitch.

The tube from the voice box to the lips then makes some overtones louder and others quieter. Those louder regions are called formants. Moving the tongue moves them, which is how one buzz becomes an A or an E.

What makes one person differ from another is less obvious. In a study of 100 speakers, the balance between high overtones and noise explained the most (20 percent of the variation for women, 22 for men), and formants another 12 percent ([Lee, Keating and Kreiman 2019](https://pmc.ncbi.nlm.nih.gov/articles/PMC6909978/)). So the breath and the texture matter as much as the pitch, and a changer that only shifts pitch and formants misses them.

Two kinds of unevenness are always there:

- **No two beats are the same.** The length of each cycle varies (jitter) and so does its strength (shimmer). For healthy men holding a vowel, [one 2025 study](https://pubs.asha.org/doi/10.1044/2025_JSLHR-25-00427) reports around 0.49 percent and 0.22 dB. The full text was not open to me, so take those two numbers from a search summary, not from the paper. Listeners judged artificial vowels most natural when both were present ([University of São Paulo](https://observatorio.fm.usp.br/entities/publication/41448492-a962-4b0b-bc71-245c3d3173dd)).
- **The breath comes in puffs.** The hiss swells and fades with every cycle. Noise that pulses together with the cords melts into the voice, while steady noise is heard as a separate hiss next to it ([Hermes 1991](https://research.tue.nl/nl/publications/f8136044-8160-4fed-ae1d-4a08cdd83f94), [Mehta's thesis](https://dspace.mit.edu/bitstream/1721.1/47819/2/429466806-MIT.pdf)).

## What the microphone adds

- **Distance.** Directional microphones boost the bass when the mouth is close, starting at roughly 30 cm ([Shure](https://www.shure.com/en-GB/insights/microphone-basics-transducers-polar-patterns-frequency-response)) and by as much as 16 dB very close. Omnidirectional ones do not ([Sweetwater](https://www.sweetwater.com/insync/proximity-effect/)).
- **Angle.** The treble leaves the mouth straight ahead, so it drops when the microphone is off to the side ([DPA](https://www.dpamicrophones.com/mic-university/background-knowledge/facts-about-speech-intelligibility/)).
- **Loudness.** Normal speech is about 58 dBA at one metre, raised 64, loud 70 and shouting 76, from the same source. A shout is also brighter, so turning a calm voice up does not make it a shout.
- **The room and the call.** Echo, a noise floor that never reaches zero, and in Discord a compressed connection ([Opus](https://gamesbeat.com/discord-launches-noise-suppression-for-mobile-audio-calls)) with optional [Krisp](https://support.discord.com/hc/en-us/articles/360040843952) noise removal.

None of this is part of the voice, but people have heard it in every call they ever had.

## What gives an AI voice away

1. **Beats that are too regular.** RVC measures pitch 100 times a second and draws a smooth line through it, while a throat changes 100 to 300 times a second. The part that turns this into sound, a HiFi-GAN decoder, adds errors of its own: 51 cents, half a semitone, in [one comparison](https://arxiv.org/pdf/2110.10139).
2. **Missing or steady breath.** Mynah's test voice had 2.3 dB less noise between 3 and 6 kHz than a recorded person.
3. **Metallic ringing.** Decoders of this family fold high overtones back down when they upsample ([Avocodo](https://arxiv.org/pdf/2206.13404)). Later designs reduce it ([FA-GAN](https://arxiv.org/pdf/2407.04575), [SiFi-GAN](https://arxiv.org/pdf/2210.15533)).
4. **It has never heard you.** This is the big one. During training a voice model only rebuilds its own recordings. In use it hears a stranger, and the features it listens to still carry traces of who is speaking ([ContentVec](https://arxiv.org/pdf/2204.09224)). It meets combinations it never learned and blurs between guesses. Research systems close the gap by training on sounds that were changed to be somebody else's ([NANSY](https://arxiv.org/pdf/2110.14513), [SelfVC](https://arxiv.org/pdf/2310.09653), [Seed-VC](https://arxiv.org/pdf/2411.09943)). [kNN-VC](https://arxiv.org/pdf/2305.18975) shows that swapping every sound for the nearest one from another person keeps the words intact.
5. **AI speech in the training data.** If a voice was made from generated speech, that sound is baked in, and nothing after it can take it out.
6. **Perfect silence** between words, and no breathing.

## What Mynah does

| Cause | Answer | Where |
| --- | --- | --- |
| Regular beats | Measures your pitch every millisecond, removes the slow melody, and puts what is left on the new voice. On the Sound page: Throat wobble | `src/micro.rs` |
| Missing breath | Adds noise above 2 kHz that swells with each cycle of the new voice: Breath in the voice | `src/fx.rs` |
| Never heard you | Fits the voice to you, described below: Fit to me | `tools/train.py` |
| Metallic ringing | Turns ringing down as it appears: Soften whistles | `src/fx.rs` |
| No breathing, no room | Your own S, T and breaths, plus microphone, room and noise | `src/fx.rs` |

### How the fitting works

@@FIT@@

## Measurements

@@TABLE@@

## What this does not solve

@@LIMITS@@
