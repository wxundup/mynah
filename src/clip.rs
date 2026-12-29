//! Reads sound files of the common kinds as mono 48 kHz.
use crate::wav::to_48k;
use anyhow::{Result, bail};
use std::path::Path;
use symphonia::core::{audio::SampleBuffer, codecs::DecoderOptions, errors::Error, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};

pub const KINDS: [&str; 7] = ["wav", "mp3", "flac", "ogg", "m4a", "aac", "mp4"];
const MAX_MINUTES: usize = 20;

pub fn load(path: &Path) -> Result<Vec<f32>> {
    const BAD: &str = "Mynah can open WAV, MP3, FLAC, OGG, M4A and AAC files.";
    let file = std::fs::File::open(path)?;
    let mut hint = Hint::new(); if let Some(e) = path.extension().and_then(|e| e.to_str()) { hint.with_extension(e); }
    let Ok(probe) = symphonia::default::get_probe().format(&hint, MediaSourceStream::new(Box::new(file), Default::default()), &FormatOptions::default(), &MetadataOptions::default()) else { bail!("{BAD}") };
    let mut format = probe.format;
    let Some(track) = format.default_track() else { bail!("There is no sound in this file.") };
    let id = track.id;
    let Ok(mut dec) = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()) else { bail!("{BAD}") };
    let (mut mono, mut rate) = (Vec::<f32>::new(), 0u32);
    loop {
        let packet = match format.next_packet() { Ok(p) => p, Err(Error::IoError(_) | Error::ResetRequired) => break, Err(e) => { if mono.is_empty() { return Err(e.into()); } break } };
        if packet.track_id() != id { continue; }
        // One damaged packet is a tick, not a reason to refuse the file.
        let sound = match dec.decode(&packet) { Ok(s) => s, Err(Error::DecodeError(_)) => continue, Err(_) => break };
        let spec = *sound.spec(); let ch = spec.channels.count().max(1);
        if rate == 0 { rate = spec.rate; }
        let mut b = SampleBuffer::<f32>::new(sound.capacity() as u64, spec); b.copy_interleaved_ref(sound);
        mono.extend(b.samples().chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
        if mono.len() > rate as usize * 60 * MAX_MINUTES { bail!("This file is longer than {MAX_MINUTES} minutes."); }
    }
    if mono.is_empty() || rate == 0 { bail!("There is no sound in this file."); }
    Ok(to_48k(mono, rate))
}
