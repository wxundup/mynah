//! Windows audio devices: listing them, and capture and playback streams at the shortest period each device allows.
use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    Media::{Audio::*, KernelStreaming::WAVE_FORMAT_EXTENSIBLE},
    System::{Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ}, Performance::{QueryPerformanceCounter, QueryPerformanceFrequency}, Threading::*},
};
use windows::core::{GUID, HSTRING, Interface, w};

pub const SR: u32 = 48_000;
const FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Info { pub id: String, pub name: String, pub detail: String, pub full: String, pub default: bool }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Devices { pub inputs: Vec<Info>, pub outputs: Vec<Info> }

pub fn com() { unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); } }
/// Tells Windows this thread does audio work, so games and browsers cannot hold it up.
pub fn audio_thread() {
    com();
    // Numbers near zero are slow to calculate with. Treat them as zero.
    #[allow(deprecated)]
    unsafe { use std::arch::x86_64::*; _mm_setcsr(_mm_getcsr() | 0x8040); }
    let mut task = 0;
    unsafe { if let Ok(h) = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task) { let _ = AvSetMmThreadPriority(h, AVRT_PRIORITY_HIGH); } }
}
/// Time in units of 100 ns, on the same clock audio devices use for their timestamps.
pub fn now() -> u64 {
    static F: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let f = *F.get_or_init(|| { let mut f = 0; unsafe { let _ = QueryPerformanceFrequency(&mut f); } f.max(1) as u64 });
    let mut t = 0; unsafe { let _ = QueryPerformanceCounter(&mut t); }
    (t as u128 * 10_000_000 / f as u128) as u64
}

fn devices() -> Result<IMMDeviceEnumerator> { com(); Ok(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?) }
fn id_of(d: &IMMDevice) -> Result<String> { unsafe { let p = d.GetId()?; let s = p.to_string(); CoTaskMemFree(Some(p.0 as _)); Ok(s?) } }

pub fn list() -> Result<Devices> {
    let e = devices()?;
    let get = |flow: EDataFlow| -> Result<Vec<Info>> { unsafe {
        let default = e.GetDefaultAudioEndpoint(flow, eConsole).ok().and_then(|d| id_of(&d).ok()).unwrap_or_default();
        let all = e.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        let mut v: Vec<Info> = vec![];
        for i in 0..all.GetCount()? {
            // One broken driver must not hide every other device.
            let Ok(d) = all.Item(i) else { continue };
            let Ok(id) = id_of(&d) else { continue };
            let Ok(full) = d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&PKEY_Device_FriendlyName)).map(|v| v.to_string()) else { continue };
            // "Microphone (Yeti Orb)": what is in brackets is the name people know.
            let (name, detail) = match full.split_once(" (") { Some((a, b)) if b.ends_with(')') => (b[..b.len() - 1].to_string(), a.to_string()), _ => (full.clone(), String::new()) };
            let (name, detail) = if full.contains("VB-Audio") { (detail, name) } else { (name, detail) };
            v.push(Info { default: id == default, id, name, detail, full });
        }
        let names: Vec<String> = v.iter().map(|d| d.name.clone()).collect();
        for d in &mut v { if names.iter().filter(|n| **n == d.name).count() > 1 { d.name = d.full.clone(); } }
        Ok(v)
    } };
    let mut d = Devices { inputs: get(eCapture)?, outputs: get(eRender)? };
    if crate::cable::pretend().is_some() { d.inputs.retain(|i| !i.full.contains("CABLE")); d.outputs.retain(|i| !i.full.contains("CABLE")); }
    Ok(d)
}

fn virtual_(d: &Info) -> bool { let n = d.full.to_lowercase(); ["cable", "vb-audio", "voicemod", "voicemeeter", "virtual", "steam streaming", "sonar", "stereo mix"].iter().any(|f| n.contains(f)) }
impl Devices {
    /// The chosen microphone, or the Windows default. Never a cable by accident, since that would feed the voice back into itself.
    pub fn input(&self, id: &str) -> Option<&Info> {
        if !id.is_empty() { return self.inputs.iter().find(|d| d.id == id); }
        self.inputs.iter().find(|d| d.default && !virtual_(d)).or_else(|| self.inputs.iter().find(|d| !virtual_(d)))
    }
    pub fn cable(&self) -> Option<&Info> { self.outputs.iter().find(|d| d.name.contains("CABLE Input")).or_else(|| self.outputs.iter().find(|d| d.full.contains("CABLE") || d.full.to_lowercase().contains("voicemeeter input"))) }
    pub fn output(&self, id: &str) -> Option<&Info> { if id.is_empty() { self.cable() } else { self.outputs.iter().find(|d| d.id == id) } }
    pub fn speakers(&self, id: &str) -> Option<&Info> {
        if !id.is_empty() { return self.outputs.iter().find(|d| d.id == id); }
        self.outputs.iter().find(|d| d.default && !virtual_(d)).or_else(|| self.outputs.iter().find(|d| !virtual_(d)))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind { F32, I32, I24, I16 }
impl Kind { fn bytes(self) -> usize { match self { Kind::F32 | Kind::I32 => 4, Kind::I24 => 3, Kind::I16 => 2 } } }
fn format(kind: Kind, ch: u16, rate: u32) -> WAVEFORMATEXTENSIBLE {
    let bits = kind.bytes() as u16 * 8; let align = ch * bits / 8;
    let mask = match ch { 1 => 4, 2 => 3, n => (1u32 << n.min(18)) - 1 };
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX { wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16, nChannels: ch, nSamplesPerSec: rate, nAvgBytesPerSec: rate * align as u32, nBlockAlign: align, wBitsPerSample: bits, cbSize: 22 },
        Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: bits }, dwChannelMask: mask, SubFormat: if kind == Kind::F32 { FLOAT } else { PCM },
    }
}
const IN_USE: i32 = 0x8889000Au32 as i32; const NOT_ALLOWED: i32 = 0x8889000Eu32 as i32; const DENIED: i32 = 0x80070005u32 as i32; const GONE: i32 = 0x88890004u32 as i32; const MISSING: i32 = 0x80070490u32 as i32;
fn explain(e: windows::core::Error) -> anyhow::Error {
    match e.code().0 {
        IN_USE => anyhow!("Another app is using this device exclusively."),
        NOT_ALLOWED => anyhow!("Windows does not allow exclusive use of this device."),
        DENIED => anyhow!("Windows is blocking microphone access. Allow desktop apps under Settings, Privacy, Microphone."),
        GONE | MISSING => anyhow!("This device was unplugged."),
        _ => anyhow!("Windows audio error: {}", e.message()),
    }
}

/// An open device stream. Always 48 kHz on our side.
struct Stream { client: IAudioClient, event: HANDLE, kind: Kind, ch: usize, period: u32, buffer: u32 }
unsafe impl Send for Stream {}
impl Drop for Stream { fn drop(&mut self) { unsafe { let _ = self.client.Stop(); let _ = CloseHandle(self.event); } } }

fn open(id: &str, exclusive: bool, loopback: bool) -> Result<Stream> { unsafe {
    let dev = devices()?.GetDevice(&HSTRING::from(id)).map_err(explain)?;
    let new = || -> Result<IAudioClient3> { dev.Activate(CLSCTX_ALL, None).map_err(explain) };
    let done = |c: &IAudioClient, kind, ch: u16, period| -> Result<Stream> {
        let event = CreateEventW(None, false, false, None)?;
        let s = Stream { client: c.clone(), event, kind, ch: ch as usize, period, buffer: c.GetBufferSize().map_err(explain)? };
        c.SetEventHandle(event).map_err(explain)?;
        Ok(s)
    };
    if exclusive {
        let c = new()?;
        let (mut usual, mut min) = (0i64, 0i64); c.GetDevicePeriod(Some(&mut usual), Some(&mut min)).map_err(explain)?;
        let mix = c.GetMixFormat().map_err(explain)?; let own = (*mix).nChannels; CoTaskMemFree(Some(mix as _));
        for kind in [Kind::I24, Kind::I32, Kind::I16, Kind::F32] { for ch in [2, 1, own] {
            let f = format(kind, ch, SR); let p = &f as *const _ as *const WAVEFORMATEX;
            if c.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, p, None).is_err() { continue; }
            let mut period = min.max(30_000);
            for _ in 0..2 {
                let c = new()?;
                match c.Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, period, period, p, None) {
                    Ok(()) => { let n = c.GetBufferSize().map_err(explain)?; return done(&c.cast()?, kind, ch, n); }
                    // Some drivers want the length to fit whole packets, and say which length would.
                    Err(e) if e.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED => { let n = c.GetBufferSize().map_err(explain)?; period = (10_000_000.0 * n as f64 / SR as f64 + 0.5) as i64; }
                    Err(e) => return Err(explain(e)),
                }
            }
        } }
        bail!("This device cannot run exclusively at 48 kHz.");
    }
    let c = new()?;
    // Skips effects that Windows or the driver would add. Devices without a raw mode refuse, which is fine.
    if !loopback { let _ = c.SetClientProperties(&AudioClientProperties { cbSize: size_of::<AudioClientProperties>() as u32, bIsOffload: false.into(), eCategory: AudioCategory_Other, Options: AUDCLNT_STREAMOPTIONS_RAW }); }
    let mix = c.GetMixFormat().map_err(explain)?;
    let m = *mix;
    let float = m.wBitsPerSample == 32 && (m.wFormatTag == 3 || (m.wFormatTag == WAVE_FORMAT_EXTENSIBLE as u16 && { (*(mix as *const WAVEFORMATEXTENSIBLE)).SubFormat } == FLOAT));
    if { m.nSamplesPerSec } == SR && float && !loopback {
        let (mut usual, mut unit, mut min, mut max) = (0, 0, 0, 0);
        if c.GetSharedModeEnginePeriod(mix, &mut usual, &mut unit, &mut min, &mut max).is_ok() && c.InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, min, mix, None).is_ok() {
            CoTaskMemFree(Some(mix as _));
            return done(&c.cast()?, Kind::F32, m.nChannels, min);
        }
    }
    CoTaskMemFree(Some(mix as _));
    let c = new()?;
    let ch = m.nChannels.clamp(1, 8); let f = format(Kind::F32, ch, SR);
    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | if loopback { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
    c.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &f as *const _ as *const WAVEFORMATEX, None).map_err(explain)?;
    done(&c.cast()?, Kind::F32, ch, 480)
} }

#[inline(always)]
unsafe fn load(p: *const u8, k: Kind) -> f32 { unsafe { match k {
    Kind::F32 => p.cast::<f32>().read_unaligned(), Kind::I16 => p.cast::<i16>().read_unaligned() as f32 / 32_768.0, Kind::I32 => p.cast::<i32>().read_unaligned() as f32 / 2_147_483_648.0,
    Kind::I24 => i32::from_le_bytes([0, *p, *p.add(1), *p.add(2)]) as f32 / 2_147_483_648.0,
} } }
#[inline(always)]
unsafe fn store(p: *mut u8, k: Kind, v: f32) { unsafe { match k {
    Kind::F32 => p.cast::<f32>().write_unaligned(v), Kind::I16 => p.cast::<i16>().write_unaligned((v * 32_767.0) as i16), Kind::I32 => p.cast::<i32>().write_unaligned((v as f64 * 2_147_483_647.0) as i32),
    Kind::I24 => { let b = ((v * 8_388_607.0) as i32).to_le_bytes(); *p = b[0]; *p.add(1) = b[1]; *p.add(2) = b[2]; }
} } }

pub struct Capture { s: Stream, cap: IAudioCaptureClient }
unsafe impl Send for Capture {}
impl Capture {
    pub fn open(id: &str, exclusive: bool, loopback: bool) -> Result<Self> {
        let s = open(id, exclusive, loopback)?;
        let cap = unsafe { s.client.GetService() }.context("capture")?;
        unsafe { s.client.Start().map_err(explain)?; }
        Ok(Self { s, cap })
    }
    pub fn period_ms(&self) -> f32 { self.s.period as f32 / 48.0 }
    /// Waits for sound and hands it over as mono. Returns how old the newest sample already is, in ms, or None if nothing came.
    pub fn read(&mut self, wait_ms: u32, sink: &mut Vec<f32>) -> Result<Option<f32>> { unsafe {
        if WaitForSingleObject(self.s.event, wait_ms) != WAIT_OBJECT_0 { return Ok(None); }
        let mut age = None; let step = self.s.kind.bytes(); let ch = self.s.ch; let used = ch.min(2);
        while self.cap.GetNextPacketSize().map_err(explain)? > 0 {
            let (mut p, mut n, mut flags, mut at) = (std::ptr::null_mut(), 0, 0, 0u64);
            self.cap.GetBuffer(&mut p, &mut n, &mut flags, None, Some(&mut at)).map_err(explain)?;
            if n == 0 { break; }
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 { sink.resize(sink.len() + n as usize, 0.0); }
            else { for i in 0..n as usize { let f = p.add(i * ch * step); let mut v = 0.0; for c in 0..used { v += load(f.add(c * step), self.s.kind); } sink.push(v / used as f32); } }
            self.cap.ReleaseBuffer(n).map_err(explain)?;
            if flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 == 0 { age = Some((now() as i64 - at as i64) as f32 / 10_000.0 - n as f32 / 48.0); }
        }
        Ok(Some(age.unwrap_or(self.period_ms()).clamp(0.0, 100.0)))
    } }
}

pub struct Playback { s: Stream, out: IAudioRenderClient, exclusive: bool, keep: u32, since: u64, wrote: u32 }
unsafe impl Send for Playback {}
impl Playback {
    pub fn open(id: &str, exclusive: bool) -> Result<Self> {
        let s = open(id, exclusive, false)?;
        let out = unsafe { s.client.GetService() }.context("playback")?;
        // One period on slow devices and two on fast ones, instead of filling the whole buffer.
        let keep = if s.period >= 240 { s.period } else { s.period * 2 };
        let p = Self { s, out, exclusive, keep, since: 0, wrote: 0 };
        unsafe {
            // Start with silence queued so the first sound cannot be cut.
            let n = if exclusive { p.s.buffer } else { p.s.period.min(p.s.buffer) };
            p.out.GetBuffer(n).map_err(explain)?; p.out.ReleaseBuffer(n, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32).map_err(explain)?;
            p.s.client.Start().map_err(explain)?;
        }
        Ok(p)
    }
    pub fn period(&self) -> usize { self.s.period as usize }
    /// Waits until the device wants sound, then asks `fill` for exactly that much. Returns the ms now queued in the device.
    pub fn write(&mut self, wait_ms: u32, scratch: &mut Vec<f32>, fill: impl FnOnce(&mut [f32])) -> Result<f32> { unsafe {
        if WaitForSingleObject(self.s.event, wait_ms) != WAIT_OBJECT_0 { bail!("The device stopped asking for sound."); }
        let queued = if self.exclusive { 0 } else { self.s.client.GetCurrentPadding().map_err(explain)? };
        let want = if self.exclusive { self.s.buffer } else { self.keep.min(self.s.buffer) };
        let n = want.saturating_sub(queued);
        if n > 0 {
            scratch.clear(); scratch.resize(n as usize, 0.0); fill(scratch);
            let p = self.out.GetBuffer(n).map_err(explain)?; let step = self.s.kind.bytes(); let ch = self.s.ch;
            for (i, v) in scratch.iter().enumerate() { let f = p.add(i * ch * step); for c in 0..ch { store(f.add(c * step), self.s.kind, if c < 2 { v.clamp(-1.0, 1.0) } else { 0.0 }); } }
            self.out.ReleaseBuffer(n, 0).map_err(explain)?;
        }
        // Some drivers wake us late or take two periods at once, and then run dry. It shows as sound being used up
        // slower than time passes. Those get one more period.
        self.wrote += n; let t = now();
        if self.since == 0 { self.since = t; self.wrote = 0; }
        else if t - self.since > 3_000_000 {
            let due = (t - self.since) as f32 * 0.0048;
            if (self.wrote as f32) < due * 0.95 && self.keep < self.s.period * 5 { self.keep += self.s.period; }
            self.since = t; self.wrote = 0;
        }
        Ok((queued + n) as f32 / 48.0)
    } }
}

/// What a device allows, without opening a stream on it.
pub fn probe(id: &str) -> Result<String> { unsafe {
    let dev = devices()?.GetDevice(&HSTRING::from(id))?; let c: IAudioClient3 = dev.Activate(CLSCTX_ALL, None)?;
    let mix = c.GetMixFormat()?; let m = *mix; let (mut u, mut f, mut a, mut b) = (0, 0, 0, 0);
    let r = c.GetSharedModeEnginePeriod(mix, &mut u, &mut f, &mut a, &mut b);
    let (mut d, mut e) = (0, 0); c.GetDevicePeriod(Some(&mut d), Some(&mut e))?; CoTaskMemFree(Some(mix as _));
    Ok(format!("{} Hz {} ch, shared {:.2} ms (shortest {:.2}{}), exclusive {:.2} ms", { m.nSamplesPerSec }, { m.nChannels }, u as f32 * 1e3 / m.nSamplesPerSec as f32, a as f32 * 1e3 / m.nSamplesPerSec as f32, if r.is_err() { ", refused" } else { "" }, e as f32 / 1e4))
} }

/// The apps using this device right now, like "python.exe (35188)".
pub fn users(id: &str) -> Result<Vec<String>> { unsafe {
    let dev = devices()?.GetDevice(&HSTRING::from(id))?; let m: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None)?;
    let e = m.GetSessionEnumerator()?; let mut n = vec![];
    for i in 0..e.GetCount()? { let s = e.GetSession(i)?; if s.GetState()? == AudioSessionStateActive { n.push(program(s.cast::<IAudioSessionControl2>()?.GetProcessId()?)); } }
    Ok(n)
} }
fn program(pid: u32) -> String { unsafe {
    let mut b = [0u16; 1_024]; let mut n = b.len() as u32;
    let name = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().and_then(|h| { let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(b.as_mut_ptr()), &mut n); let _ = CloseHandle(h); r.ok() }).map(|_| String::from_utf16_lossy(&b[..n as usize]));
    match name { Some(p) => format!("{} ({pid})", p.rsplit('\\').next().unwrap_or(&p)), None => format!("process {pid}") }
} }
