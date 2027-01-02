# What makes a voice sound real, and what Mynah does about it

This note answers four questions: how a throat makes a voice, what a microphone does to it, what gives an AI voice away, and which of those causes Mynah fixes. Statements about the world have a source. Statements about Mynah are measurements, and the table near the end lists them.

## How a throat makes a voice

Air pressure from the lungs pushes the two vocal cords apart, and they close again by themselves, over and over. Each closing sends a small shock into the throat. Folds that shut abruptly give a bright sound, folds that never quite shut give a breathy one, and the escaping air adds a hiss that sits mostly above 2 kHz ([Zhang 2016](https://pmc.ncbi.nlm.nih.gov/articles/PMC5412481/)). Among 50 American speakers the cords closed about 192 to 215 times a second for women and 110 to 121 for men, depending on the vowel ([Lulich 2012](https://pmc.ncbi.nlm.nih.gov/articles/PMC3477192)). That rate is the pitch.

The tube from the voice box to the lips then makes some overtones louder and others quieter. Those louder regions are called formants. Moving the tongue moves them, which is how one buzz becomes an A or an E.

What makes one person differ from another is less obvious. In a study of 100 speakers, the balance between high overtones and noise explained the most (20 percent of the variation for women, 22 for men), and formants another 12 percent ([Lee, Keating and Kreiman 2019](https://pmc.ncbi.nlm.nih.gov/articles/PMC6909978/)). So the breath and the texture matter as much as the pitch, and a changer that only shifts pitch and formants misses them.

Two kinds of unevenness are always there:

- **No two beats are the same.** The length of each cycle varies (jitter) and so does its strength (shimmer). For healthy men holding a vowel, [one 2025 study](https://pubs.asha.org/doi/10.1044/2025_JSLHR-25-00427) reports around 0.49 percent and 0.22 dB. The full text was not open to me, so take those two numbers from a search summary, not from the paper. Listeners judged artificial vowels most natural when both were present ([University of São Paulo](https://observatorio.fm.usp.br/entities/publication/41448492-a962-4b0b-bc71-245c3d3173dd)).
- **The breath comes in puffs.** The hiss swells and fades with every cycle. Noise that pulses together with the cords melts into the voice, while steady noise is heard as a separate hiss next to it ([Hermes 1991](https://research.tue.nl/nl/publications/f8136044-8160-4fed-ae1d-4a08cdd83f94), [Mehta's thesis](https://dspace.mit.edu/bitstream/1721.1/47819/2/429466806-MIT.pdf)).

## How a throat goes up and down in pitch

Two muscles do most of it. One stretches the vocal cords, which makes them thin and tight and raises the pitch. The other shortens and thickens them. They work against each other over the whole range ([Chhetri and colleagues](https://pmc.ncbi.nlm.nih.gov/articles/PMC4188037), [Chhetri and Park](https://pmc.ncbi.nlm.nih.gov/articles/PMC4842124)). More pressure from the lungs raises the pitch a little as well, which is one reason a scale tends to get louder on its way up. The switch from chest voice to head voice is a change in the balance of the two muscles, and it can happen suddenly ([Titze](https://pmc.ncbi.nlm.nih.gov/articles/PMC4167751)).

A sung note is never a flat line. Four movements make it sound human: it overshoots the new note and settles back, it dips slightly the other way just before a step, it may swing in vibrato, and it trembles a little all the time. Leaving them out is heard, the overshoot most of all ([Saitou, Unoki and Akagi 2002](https://www.jaist.ac.jp/~unoki/private/paper/2002/ICAD02.pdf), [2005](https://dspace02.jaist.ac.jp/dspace/bitstream/10119/18075/1/specom-final_Saitou2005.pdf)).

People are also not exact. Singers without accompaniment missed notes by 19 cents in the median, where 100 cents is one piano key ([Mauch, Frieler and Dixon 2014](https://webspace.eecs.qmul.ac.uk/s.e.dixon/pub/2014/JASA_136_1_401_1.pdf)). Pulling every note onto the perfect pitch would be a giveaway, not an improvement.

For this section I read abstracts and search excerpts, not the full papers.

## What the microphone adds

- **Distance.** Directional microphones boost the bass when the mouth is close, starting at roughly 30 cm ([Shure](https://www.shure.com/en-GB/insights/microphone-basics-transducers-polar-patterns-frequency-response)) and by as much as 16 dB very close. Omnidirectional ones do not ([Sweetwater](https://www.sweetwater.com/insync/proximity-effect/)).
- **Angle.** The treble leaves the mouth straight ahead, so it drops when the microphone is off to the side ([DPA](https://www.dpamicrophones.com/mic-university/background-knowledge/facts-about-speech-intelligibility/)).
- **Loudness.** Normal speech is about 58 dBA at one metre, raised 64, loud 70 and shouting 76, from the same source. A shout is also brighter, so turning a calm voice up does not make it a shout.
- **The room and the call.** Echo, a noise floor that never reaches zero, and in Discord a compressed connection ([Opus](https://gamesbeat.com/discord-launches-noise-suppression-for-mobile-audio-calls)) with optional [Krisp](https://support.discord.com/hc/en-us/articles/360040843952) noise removal.

None of this is part of the voice, but people have heard it in every call they ever had.

## What gives an AI voice away

1. **Beats that are too regular.** RVC measures pitch 100 times a second and draws a smooth line through it, while a throat changes 100 to 300 times a second. The part that turns this into sound, a HiFi-GAN decoder, adds errors of its own: 51 cents, half a semitone, in [one comparison](https://arxiv.org/pdf/2110.10139).
2. **Added noise.** Mynah's test voice had 2.3 dB less noise between 3 and 6 kHz than a recorded person, and an earlier version added noise to make up for it. That was a mistake. People who heard it called the voice grainy, and the measurements further down agree with them.
3. **Metallic ringing.** Decoders of this family fold high overtones back down when they upsample ([Avocodo](https://arxiv.org/pdf/2206.13404)). Later designs reduce it ([FA-GAN](https://arxiv.org/pdf/2407.04575), [SiFi-GAN](https://arxiv.org/pdf/2210.15533)).
4. **It has never heard you.** This is the big one. During training a voice model only rebuilds its own recordings. In use it hears a stranger, and the features it listens to still carry traces of who is speaking ([ContentVec](https://arxiv.org/pdf/2204.09224)). It meets combinations it never learned and blurs between guesses. Research systems close the gap by training on sounds that were changed to be somebody else's ([NANSY](https://arxiv.org/pdf/2110.14513), [SelfVC](https://arxiv.org/pdf/2310.09653), [Seed-VC](https://arxiv.org/pdf/2411.09943)). [kNN-VC](https://arxiv.org/pdf/2305.18975) shows that swapping every sound for the nearest one from another person keeps the words intact.
5. **AI speech in the training data.** If a voice was made from generated speech, that sound is baked in, and nothing after it can take it out.
6. **Perfect silence** between words, and no breathing.
7. **Melody and rhythm.** In a Max Planck study, tone of voice and intonation were what listeners went by ([Wester and Larrouy-Maestri 2026](https://www.mpg.de/26530630/human-or-machine)). In [another test](https://arxiv.org/abs/2512.09221v1) 54 listeners told real from generated speech with 59 percent accuracy, and named intonation, rhythm, fluency, pauses, breathing and laughter as their clues. A voice changer gets all of these from you, as long as it does not flatten them. The Melody setting should stay near 100 percent.
8. **Fillers the voice never learned.** Voices are trained on read sentences, which have hardly any "um", "uh" or "mmm". A voice that has never heard a hum turns it into a vowel.

## What Mynah does

| Cause | Answer | Where |
| --- | --- | --- |
| Regular beats | Measures your pitch every millisecond, removes the slow melody, and puts what is left on the new voice. On the Sound page: Throat wobble | `src/micro.rs` |
| Pitch that starts or ends an octave off | Looks at the whole word and at your usual pitch, and follows the beat to the very edge of the sound. Bends and bumps in your pitch stay | `src/edges.rs` |
| Music, noise and hums turned into voices | Takes your voice out of the microphone, converts only that, and puts the rest back underneath | `src/split.rs` |
| A stretched melody pulls a scale out of tune | Notices held notes and keeps every step its size | `src/melody.rs` |
| Talks more evenly than the voice did | Widens or narrows your melody, half the way to the one in the recordings | `src/melody.rs` |
| No recordings of you at all | Learns from a few clips in the sounds of many people, described below: Make a voice | `tools/make.py` |
| Never heard you | Fits the voice to you, described below: Fit to me | `tools/train.py` |
| Metallic ringing | Turns ringing down as it appears: Soften whistles | `src/fx.rs` |
| No breathing, no room | Your own S, T and breaths, plus microphone, room and noise. The microphones also bounce, overload and rustle with the voice, because a tone curve alone leaves it spotless | `src/fx.rs` |

### How the fitting works

An RVC voice has two halves. One listens: it takes what was said and at which pitch, and writes down how this voice would say it. The other draws the sound wave from that. The second half was trained on the voice's own recordings and is good at its job. The first half is the one that has never heard you.

So the untouched voice becomes the teacher. It listens to one of its own recordings and writes down its answer. A copy hears the same words in your sounds and has to reach the same answer. Your sounds come from your reading: every 20 ms of the recording is swapped for the most similar 20 ms you ever said, which is the kNN-VC idea. A quarter of the examples use a larger or smaller speaker through a random microphone instead, and a quarter stay as they are so nothing is forgotten. All of them stop in the middle of speech, because the live engine never hears the future either.

Two things were tried and dropped. Training the second half as well made the voice clearly less natural (3.90 instead of 4.29). Learning from the real recordings instead of the teacher scored about the same (4.36 against 4.32, too close to call), but it needs the large G checkpoint from the original training, which almost nobody has for a downloaded voice.

### Do re mi fa sol la ti do

People ask for a scale because simple voice changers fall apart on it. All four human movements are already in your own pitch, so Mynah's job is to pass them on without touching them, and to never correct a note.

`tools/scale.py` checks that note by note, on three scales by professional male singers ([VocalSet](https://zenodo.org/records/1442513), CC BY 4.0) and two do re mi scales built from spoken syllables, raised by 10 semitones:

| | Typical error of a step | Worst step |
| --- | --- | --- |
| Melody at 100 %, the default | 1 cent | 11 cents |
| Melody at 130 %, before | 59 cents | the upper half was lost |
| Melody at 130 %, now | 1 cent | 68 cents |
| Melody at 115 %, the most Set this up for me now uses | 1 cent | 36 cents |

The problem was the melody setting. Set this up for me used to stretch your ups and downs by up to 30 percent to match a livelier voice, and that stretched a scale too. Mynah now notices held notes (`src/melody.rs`) and freezes the stretch while you sing. The detector was active during 85 to 93 percent of the scales and 0 to 7 percent of ordinary talking. The remaining worst steps come from a shaky first note, before it has noticed.

The movement inside each note survives: 10 to 16 cents going in, 13 to 16 coming out. The scale reached 523 Hz, although 99 percent of the voice's own recordings lie below 441. Raised by 18 semitones it still held. At 21, near 990 Hz at the top, 10 percent of the pitch was lost.

Loudness only follows you about half way, because the loudness and Even out effects flatten it, as a call would.

## Measurements

All rows convert the same 32 sentences of a male speaker (CMU ARCTIC `bdl`) to the BrattyWarm voice with the live engine at its Balanced setting. Naturalness is a predicted listener score from 1 to 5 (UTMOS), likeness compares speaker fingerprints, breath is the share of noise between 3 and 6 kHz (closer to zero is more), and words is how many a speech recogniser got wrong.

| | Naturalness | Likeness | Breath | Beat-to-beat change | Words wrong |
| --- | --- | --- | --- | --- | --- |
| A real person: `bdl` himself | 4.32 | | -5.7 dB | 2.7 % | 3.0 % |
| A real person: a woman, `slt` | 4.39 | | -5.1 dB | 1.5 % | |
| Two recordings the voice was made from | 4.49 | 0.83 | -9.6 dB | 1.4 % | |
| Mynah before this work | 4.36 | 0.78 | -8.0 dB | 1.8 % | 3.0 % |
| + throat wobble | 4.31 | 0.76 | | 2.1 % | 3.0 % |
| + breath in the voice (taken out since) | 4.29 | 0.76 | -6.0 dB | 2.1 % | 2.6 % |
| Fitted with Fit to me, two minutes | 4.32 | 0.75 | -6.1 dB | 2.1 % | 3.8 % |
| Fitted, four minutes | 4.32 | 0.75 | -6.1 dB | 2.2 % | 4.2 % |

What this does and does not show:

- Beat-to-beat change moved about two fifths of the way to the real person. Breath moved four fifths, but this score did not notice what that cost. See the next section.
- The naturalness score cannot tell any of it apart from a real person, who scores 4.32 himself. It has run out of room, so only ears can judge from here.
- **Fitting made no difference these scores can see**, compared with the unfitted voice at its normal settings. With the index lookup turned off it went from 4.25 to 4.30 and from 0.73 to 0.74, which is within the noise. A version trained without any recording of the speaker did as well as one with. A second speaker showed the same. Whether you can hear it on your own voice is an open question, which is why the page has a Before button.

## What made it grainy

A second listener model, [NISQA](https://github.com/gabrielmittag/NISQA), hears noise that UTMOS ignores. It scored 30 seconds of one person's reading, converted to a voice trained on a real speaker:

| | Overall, 1 to 5 |
| --- | --- |
| The person's own microphone | 4.72 |
| The voice's own recordings | 4.88 |
| Mynah with its old default effects | 3.94 |
| The same without the added breath | 4.69 |
| Without any effect | 4.63 |
| Without any effect, whole file at once, no time limit | 4.67 |

On the BrattyWarm voice, taking the added breath out moved the score from 2.78 to 3.61. No other effect mattered by itself. The effect is gone.

The last row answers whether a faster graphics card would help. It converts everything at once with all the time in the world, and gains 0.04, which is nothing. **More computing does not make this kind of voice better.** What does: hearing 60 ms ahead (4.80 against 4.52 with 20 ms, at another pitch setting), and better recordings to train on.

## Teaching a voice to hum

A voice trained on read sentences had heard one "um" and three "uh" in an hour of speech, and turned most hums into a vowel. It was trained for ten more rounds on 62 minutes of the same speaker's real conversations, cut-out hums, and half of the reading. Then *Fit to me* was run with one person's reading and one recording of their fillers. The other recording of fillers was kept out of it.

| Hums that stay hums | Before | After conversations | After Fit to me |
| --- | --- | --- | --- |
| The speaker's own, never heard in training | 65 % | 96 % | 95 % |
| The user's, recording kept out | 24 % | 47 % | 67 % |
| Distance from the speaker's real sound | 6.1 dB | 4.1 dB | 4.4 dB |
| Words wrong, two test speakers | 6.4 and 2.6 % | 3.8 and 1.9 % | 3.4 and 2.6 % |
| NISQA, the user's reading | 4.72 | 4.62 | 4.59 |
| NISQA, the user's fillers kept out | 4.66 | 4.47 | 4.28 |

It costs a little general sound quality, most of all in recordings made only of fillers. Ten more rounds after that changed nothing for the better, nor did averaging several versions. Putting the old decoder back restored some of the quality but lost the hums, so that is where humming is learned.

## Making a voice from a few clips

`tools/make.py` trains a voice from a few minutes of one person, and `tools/real.py` checks it against the real person. The two targets are volunteers from [Expresso](https://speechbot.github.io/expresso/), with three minutes of happy, sad, confused and plain talk each. Another 90 seconds the training never saw are the yardstick. Six other volunteers talk into the live engine: four who read sentences for [CMU ARCTIC](http://www.festvox.org/cmu_arctic/) and two from Expresso. Nothing generated by a machine is on either side. Expresso may not be used commercially, so it was only used to measure and is not in Mynah.

It starts from RVC's open base model and differs from the usual RVC training in three ways:

- **Other people's sounds.** An RVC voice only ever hears its owner, and then has to work with yours. Here three quarters of the examples say the words of the recording in the sounds of somebody else: 26 volunteers from Mini LibriSpeech, you, or a bigger or smaller throat. The right answer is always the real recording. The swap is the [kNN-VC](https://arxiv.org/abs/2305.18975) idea, and [Seed-VC](https://arxiv.org/html/2411.09943v1) changes the speaker during training for the same reason.
- **The way it goes in use.** RVC trains its decoder on sound that was taken apart by one half of the network, but in use the other half feeds it. Half the examples take the real way. [VISinger](https://www.arxiv.org/pdf/2110.08813) describes this mismatch.
- **A calm finish.** The speed of learning falls towards the end, and the result is the average of the last steps.

Likeness compares speaker fingerprints, up to 1. Distance compares the spectra of thousands of moments, where 0 is the same person saying the same kind of things. Naturalness is UTMOS. Both trainings took the same number of steps.

| | Likeness | Distance | Naturalness | Words lost |
| --- | --- | --- | --- | --- |
| **Target 1**, the real person | 0.924 | 5.1 | 4.29 | |
| Usual training | 0.799 | 15.4 | 4.18 | 4.2 % |
| Mynah's training | 0.810 | 15.0 | 4.06 | 5.0 % |
| Mynah's training, melody met halfway | 0.809 | 11.8 | 4.07 | 5.2 % |
| **Target 2**, the real person | 0.866 | 4.6 | 3.97 | |
| Usual training | 0.771 | 7.4 | 4.10 | 3.5 % |
| Mynah's training | 0.818 | 6.6 | 3.95 | 3.3 % |
| Mynah's training, melody met halfway | 0.828 | 5.7 | 3.93 | |
| **Target 1 from 39 seconds**, usual training | 0.741 | 15.7 | 4.19 | 4.8 % |
| Mynah's training | 0.767 | 16.2 | 3.96 | 5.4 % |

What this shows:

- Mynah's training came out more like the person in all three comparisons, by 0.01, 0.05 and 0.03. It scores a little lower on naturalness each time. On target 2 that is where the real person is too, on target 1 it is not. Each comparison was run with one random seed, and the same recipe ranged from 0.795 to 0.810 with the length of the training, so the first of the three gains could be chance.
- **When the target's own unseen speech goes through the voice, it comes out nearly the same**: 0.90 of 0.92 in likeness for target 1 and 0.92 for target 2, with distances of 6.1 and 4.1. The network has learned the voice. What is missing with other people is what they bring along.
- Much of that is melody. Target 1 moves over 9.9 semitones, the four readers over 3 to 5. Meeting it halfway took a fifth of the distance away for target 1 and a seventh for target 2, and naturalness stayed within 0.03. All of the way reached 9.9, but roughened the voice, so Mynah stops at half.
- Likeness to the person talking stays near 0.2, which is what two strangers have. Hardly anything of the original voice gets through.
- It is not one to one. Accent, rhythm and the choice of words stay with the person who talks, and no setting changes that.

Tried and dropped: guessing the usual pitch of a downloaded voice from its weights, which gave no usable signal. That is why the first steps ask whether a voice is deep or high.

## Your voice and everything else

Mynah uses [hush](https://github.com/Allenmylath/Hush-vani), a small network under the Apache licence, to decide which part of the sound is you. It works at 16 kHz and costs about 0.2 ms of processor time per 10 ms. Mynah uses only its decision. What reaches the others is cut out of the original 48 kHz sound, and while you are quiet the original passes through bit for bit. This adds 12 ms.

It has two habits that had to be worked around. It takes loud sounds for noise, so Mynah feeds it a steady level. And it lets go of a held "mmm" after half a second, so Mynah keeps following the beat of your vocal cords for as long as it lasts. Before that, 28 percent of the moments in one recording full of hums let the real voice through. Now it is 1 percent.

Words a speech recogniser got wrong in a 265 word test, converted:

| In the microphone | Everything converted | Only the voice |
| --- | --- | --- |
| Just the voice | 3.8 % | 2.6 % |
| Music | 12.1 % | 5.7 % |
| Noise | 6.4 % | 7.5 % |
| Another man talking | 51.3 % | 15.1 % |
| Tones | 4.9 % | 2.6 % |

Untouched while you are quiet: all of the music and noise, 82 percent of the tones, but only 19 percent of the other person. While you talk, sounds underneath are only roughly kept, with small holes where your voice was taken out.

## What this does not solve

- **Other people close to your microphone.** Mynah knows a voice from a noise, but not your voice from somebody else's. When you are quiet and they are loud, they get converted.

- **The decoder.** The voice still comes out of a HiFi-GAN decoder with about 22 cents of pitch error. Replacing that decoder would be the next real gain, and would mean training every voice again.
- **The recordings set the ceiling.** The BrattyWarm voice used for these tests was trained on generated speech (Qwen3-TTS), so part of the AI sound is what it learned. A voice trained on a consenting person's real recordings should do better than any setting can.
- **The numbers are not ears.** The naturalness score is a model that predicts what listeners would say. Differences below roughly 0.05 mean nothing. Two test speakers from the public CMU ARCTIC recordings stood in for the user, read sentences rather than chat, and no person has judged the result yet.
- **Speech habits stay yours.** Accent, rhythm and word choice pass straight through. That is the point of a voice changer, but it also means a voice sounds most believable when you talk the way its owner would.
- Mynah aims at sounding natural to people. It is not built or tested to get past voice logins or deepfake detectors, and should not be used to pass as a real person who has not agreed.
