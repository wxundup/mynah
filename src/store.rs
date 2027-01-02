//! What the app remembers: the general settings, the sound of each voice, and saved effect presets.
use crate::{convert::Tune, fx::{Band, Fx, MicKind}, likeness::Profile, live::Settings, setup::Paths, voice::{self, Voice}};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};

/// Everything that belongs to one voice.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound { pub tune: Tune, pub fx: Fx, pub target: Option<Profile>, pub target_name: String, pub fitted: bool, /// How high the voice speaks by itself, in Hz, where that is known.
    pub natural: f32, /// How far its pitch goes up and down in its recordings, in semitones, where that is known.
    pub lively: f32, /// Which bird stands for it, once you picked one.
    pub bird: Option<u8> }
impl Default for Sound { fn default() -> Self { Self { tune: Tune { center: 0.0, similarity: 0.6, ..Tune::default() }, fx: Fx::default(), target: None, target_name: String::new(), fitted: false, natural: 0.0, lively: 0.0, bird: None } } }
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config { pub settings: Settings, pub key_mute: u16, pub key_bypass: u16, pub presets: Vec<(String, Fx)>, /// Your usual pitch in Hz, once Mynah has heard you.
    pub pitch: f32, /// How far your pitch goes up and down when you talk, in semitones.
    pub lively: f32, /// Where the recordings of each voice are, by voice.
    pub recordings: Vec<(String, PathBuf)>, /// Whether Mynah asks for a newer version by itself.
    pub updates: bool, /// The version that ran last, to say so after an update.
    pub version: String, /// Whether Mynah asks about voices that were just downloaded, and when it last looked.
    pub notice: bool, pub looked: u64, /// The first step you are at, or `DONE`. Unknown on a new PC and after an update from before there were any, and both begin with them.
    pub first: Option<usize> }
pub const DONE: usize = 9;
impl Default for Config { fn default() -> Self { Self { settings: Settings::default(), key_mute: 0, key_bypass: 0, presets: vec![], pitch: 0.0, lively: 0.0, recordings: vec![], updates: true, version: String::new(), notice: true, looked: 0, first: None } } }

fn read<T: DeserializeOwned>(p: &Path) -> Option<T> { serde_json::from_slice(&std::fs::read(p).ok()?).ok() }
fn write<T: Serialize>(p: &Path, v: &T) { if let Ok(b) = serde_json::to_vec_pretty(v) { let _ = voice::write(p, &b); } }
impl Config {
    pub fn load(p: &Paths) -> Self { read(&p.data.join("config.json")).unwrap_or_default() }
    pub fn save(&self, p: &Paths) { write(&p.data.join("config.json"), self); }
}
impl Sound {
    pub fn load(v: &Voice) -> Self { read(&v.dir.join("sound.json")).unwrap_or_default() }
    pub fn save(&self, v: &Voice) { if v.dir.exists() { write(&v.dir.join("sound.json"), self); } }
}

/// Ready-made sounds. They leave the matched tone alone, since that belongs to the voice.
pub fn presets() -> Vec<(&'static str, Fx)> {
    let d = Fx::default(); let b = |hz, gain, q| Band { hz, gain, q };
    vec![
        ("Natural", d.clone()),
        ("Untouched", Fx { dynamics_on: false, smooth_on: false, comp_on: false, matched_on: false, low_cut_on: false, room_on: false, ..d.clone() }),
        ("Close and warm", Fx { warmth_on: true, warmth: 0.3, eq_on: true, eq: [b(160.0, 2.5, 0.7), b(420.0, -2.0, 0.9), b(3_200.0, 1.0, 0.8), b(9_000.0, 2.0, 0.6)], threshold: -24.0, ratio: 3.0, air_on: true, air: 0.3, breath_on: true, breath: 0.25, ..d.clone() }),
        ("Real room", Fx { mic_on: true, mic: MicKind::Dynamic, mic_amount: 0.4, room_on: true, room: 0.16, room_size: 0.18, noise_on: true, noise: 0.3, breath_on: true, breath: 0.35, ..d.clone() }),
        ("Everyday call", Fx { mic_on: true, mic: MicKind::Headset, mic_amount: 0.35, room: 0.12, room_size: 0.12, noise_on: true, noise: 0.2, breath_on: true, breath: 0.35, ..d.clone() }),
        ("Gaming headset", Fx { mic_on: true, mic: MicKind::Headset, mic_amount: 0.8, noise_on: true, noise: 0.45, warmth_on: true, warmth: 0.2, breath_on: true, breath: 0.4, ..d.clone() }),
        ("Cheap laptop", Fx { mic_on: true, mic: MicKind::Laptop, mic_amount: 0.85, room_on: true, room: 0.3, room_size: 0.35, noise_on: true, noise: 0.6, ..d.clone() }),
        ("Phone call", Fx { mic_on: true, mic: MicKind::Phone, mic_amount: 1.0, warmth_on: true, warmth: 0.35, ..d.clone() }),
        ("Loud and clear", Fx { dynamics: 0.2, threshold: -30.0, ratio: 5.0, attack: 4.0, release: 90.0, makeup: 5.0, eq_on: true, eq: [b(150.0, 0.0, 0.8), b(350.0, -2.5, 0.9), b(2_800.0, 3.0, 0.8), b(7_000.0, 1.0, 0.8)], ..d }),
    ]
}

/// Reads keys without taking them away from games.
pub mod keys {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyNameTextW, MAPVK_VK_TO_VSC_EX, MapVirtualKeyW};
    pub fn down(vk: u16) -> bool { vk != 0 && unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0 }
    /// Any key or side mouse button that is held right now, leaving out the ones needed to use the window.
    pub fn pressed() -> Option<u16> { (4..0xFFu16).filter(|k| !matches!(*k, 0x07 | 0x10..=0x12 | 0x1B)).find(|k| down(*k)) }
    pub fn name(vk: u16) -> String {
        match vk { 0 => return "No key".into(), 4 => return "Middle mouse".into(), 5 => return "Mouse 4".into(), 6 => return "Mouse 5".into(), 0x70..=0x87 => return format!("F{}", vk - 0x6F), 0xA0 => return "Left Shift".into(), 0xA1 => return "Right Shift".into(), 0xA2 => return "Left Ctrl".into(), 0xA3 => return "Right Ctrl".into(), 0xA4 => return "Left Alt".into(), 0xA5 => return "Right Alt".into(), _ => {} }
        unsafe {
            let sc = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX); let far = sc & 0xE000 != 0 || matches!(vk, 0x21..=0x28 | 0x2D | 0x2E);
            let mut b = [0u16; 32]; let n = GetKeyNameTextW((((sc & 0xFF) << 16) | ((far as u32) << 24)) as i32, &mut b);
            if n > 0 { String::from_utf16_lossy(&b[..n as usize]) } else { format!("Key {vk}") }
        }
    }
}
