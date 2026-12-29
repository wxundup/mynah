//! Command line tools: import voices, convert files through the exact live path, and measure speed.
use anyhow::{Context, Result, bail};
use mynah::{convert::*, gpu, setup::*, voice, wav};
use std::{collections::HashMap, path::{Path, PathBuf}, time::{Duration, Instant}};

fn main() -> Result<()> {
    if compile_mode() { return Ok(()); }
    let mut pos = vec![]; let mut opt: HashMap<String, String> = HashMap::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() { if let Some(k) = a.strip_prefix("--") { opt.insert(k.into(), it.next().context("missing value")?); } else { pos.push(a); } }
    let num = |k: &str, d: f32| -> f32 { opt.get(k).and_then(|v| v.parse().ok()).unwrap_or(d) };
    let paths = Paths::find()?;
    let find = |n: &str| voice::list(&paths).into_iter().find(|v| v.id == n || v.name == n).with_context(|| format!("no voice called {n}"));
    match pos.first().map(|s| s.as_str()) {
        Some("import") => {
            let f = PathBuf::from(pos.get(1).context("which file?")?);
            let ix = match opt.get("index").map(|s| s.as_str()) { Some("none") => None, Some(p) => Some(PathBuf::from(p)), None => voice::find_index(&f) };
            let t = Instant::now();
            let v = voice::import(&paths, &f, ix.as_deref(), opt.get("name").map(|s| s.as_str()))?;
            println!("{} ({} kHz, {} training frames) in {:.2}s", v.id, v.rate / 1000, v.rows, t.elapsed().as_secs_f32());
        }
        // For releases, see tools/release.sh: `key PRIVATE PUBLIC`, `sign PRIVATE OFFER UPDATE`, `newest`.
        Some("key") => mynah::update::make_key(Path::new(pos.get(1).context("save the key where?")?), Path::new(pos.get(2).context("and its public half?")?))?,
        Some("sign") => { let o = serde_json::from_slice(&std::fs::read(pos.get(2).context("which offer?")?)?)?; std::fs::write(pos.get(3).context("where to?")?, mynah::update::sign(Path::new(pos.get(1).context("which key?")?), &o)?)?; }
        Some("newest") => println!("{:?}", mynah::update::check()?),
        Some("list") => for v in voice::list(&paths) { println!("{:<24} {:<24} {} kHz  {} rows  {}", v.id, v.name, v.rate / 1000, v.rows, v.epochs) },
        Some("devices") => { let d = mynah::audio::list()?; for (k, l) in [("in ", &d.inputs), ("out", &d.outputs)] { for i in l { let who = mynah::audio::users(&i.id).unwrap_or_default(); println!("{k} {} {}{} [{}]: {}{}", i.id, i.name, if i.default { " (default)" } else { "" }, i.detail, mynah::audio::probe(&i.id).unwrap_or_else(|e| e.to_string()), if who.is_empty() { String::new() } else { format!(", used by {}", who.join(", ")) }); } } }
        Some("profile") => for f in &pos[1..] { let p = mynah::likeness::Profile::of(&mynah::clip::load(Path::new(f))?)?; println!("{f}: {:.0} Hz, moves {:.1} semitones, {:.1}s voiced", p.pitch, p.spread, p.seconds); },
        Some("match") => {
            let v = find(pos.get(1).context("which voice?")?)?; gpu::init(&paths.runtime)?;
            let get = |i: usize| -> Result<Vec<f32>> { let mut x = mynah::clip::load(Path::new(pos.get(i).context("which file?")?))?; x.truncate(20 * 48_000); Ok(x) };
            let (you, target) = (get(2)?, mynah::likeness::Profile::of(&get(3)?)?); let me = mynah::likeness::Profile::of(&you)?;
            println!("you {:.0} Hz, moves {:.1} semitones; target {:.0} Hz, {:.1}", me.pitch, me.spread, target.pitch, target.spread);
            let t = Instant::now();
            let m = mynah::likeness::settle(&paths, &v, PitchModel::Rmvpe, Embedder::ContentVec, &you, &target, &Tune::default())?;
            if num("save", 0.0) > 0.0 { let snd = mynah::store::Sound { target: Some(target.clone()), target_name: "test".into(), ..Default::default() }; snd.save(&v); }
            println!("in {:.2}s: pitch {:+.1}, formant {:+.2}, range {:.2}, tone {:.1?}; tone distance {:.2} -> {:.2} dB", t.elapsed().as_secs_f32(), m.tune.pitch, m.tune.formant, m.tune.range, m.tone, m.before, m.after);
        }
        // A file through the complete live path, start and stop detection included: `speak VOICE IN OUT --saved sound.json`.
        Some("speak") => {
            use mynah::live::*;
            let mut snd = match opt.get("saved") { Some(p) => serde_json::from_slice(&std::fs::read(p)?)?, None => mynah::store::Sound::default() };
            if let Some(j) = opt.get("set") { let mut all = serde_json::to_value(&snd)?; for kv in j.split(',') { let (k, v) = kv.split_once('=').context("use --set tune.pitch=5,fx.breath_on=false")?; *all.pointer_mut(&format!("/{}", k.replace('.', "/"))).with_context(|| format!("no setting {k}"))? = serde_json::from_str(v)?; } snd = serde_json::from_value(all)?; }
            let x = mynah::clip::load(Path::new(pos.get(2).context("which file?")?))?; let you = num("center", 0.0);
            if snd.tune.center <= 0.0 { snd.tune.center = if you > 0.0 { you } else { mynah::likeness::Profile::of(&x)?.pitch }; }
            let around = match opt.get("around").map(|s| s.as_str()) { Some("remove") => Around::Remove, Some("change") => Around::Change, _ => Around::Keep };
            let s = Settings { voice: pos.get(1).context("which voice?")?.clone(), around, sensitivity: num("sensitivity", 0.5), timing: Timing { block_ms: num("block", 20.0) as u32, look_ms: num("look", 60.0), fade_ms: num("fade", 10.0) }, tune: snd.tune, fx: snd.fx, ..Settings::default() };
            let t = Instant::now(); let (y, pitch) = Engine::file(&paths, s, &x)?; println!("{:.1} times faster than real time", x.len() as f32 / 48_000.0 / t.elapsed().as_secs_f32());
            if let Some(p) = opt.get("pitches") { std::fs::write(p, pitch.iter().map(|p| format!("{:.2} {:.2}\n", p.0, p.1)).collect::<String>())?; }
            wav::write(Path::new(pos.get(3).context("where to?")?), &y)?;
        }
        // Takes a recording apart: `split IN VOICE REST`, both lined up with the original.
        Some("split") => {
            use mynah::split::*;
            let mut x = wav::read(Path::new(pos.get(1).context("which file?")?))?; let len = x.len(); x.resize((len + REST_LAG).div_ceil(480) * 480, 0.0);
            let (mut s, mut voice, mut rest, mut b) = (Split::new()?, vec![], vec![], [0f32; 480]); let t = Instant::now();
            for f in x.chunks_exact_mut(480) { s.run(f); voice.extend_from_slice(f); s.rest(0, &mut b); rest.extend_from_slice(&b); }
            println!("{:.3} ms of work per 10 ms", t.elapsed().as_secs_f32() * 1000.0 / (x.len() / 480) as f32);
            wav::write(Path::new(pos.get(2).context("save the voice where?")?), &voice[VOICE_LAG..VOICE_LAG + len])?; wav::write(Path::new(pos.get(3).context("save the rest where?")?), &rest[REST_LAG..REST_LAG + len])?;
        }
        // Only the effects, on a file: `sound NAME IN OUT`.
        Some("sound") => {
            let f = mynah::store::presets().into_iter().find(|p| Some(p.0) == pos.get(1).map(|s| s.as_str())).context("no such sound")?.1;
            let mut x = wav::read(Path::new(pos.get(2).context("which file?")?))?; let mut r = mynah::fx::Rack::new();
            for b in x.chunks_mut(960) { let dry = b.to_vec(); r.run(b, &dry, &[1.0, 1.0], &f); }
            wav::write(Path::new(pos.get(3).context("where to?")?), &x)?;
        }
        Some("soak") => soak(&paths, Path::new(pos.get(1).context("which file?")?), num("seconds", 30.0), opt.get("only").map_or("012345678", |s| s), Path::new(pos.get(2).context("save where?")?))?,
        Some("live") => live_check(&paths, find(pos.get(1).context("which voice?")?)?, &pos, &num, &opt)?,
        Some(cmd @ ("render" | "bench")) => {
            let v = find(pos.get(1).context("which voice?")?)?;
            let pitch = if opt.get("pitchmodel").is_some_and(|s| s == "fcpe") { PitchModel::Fcpe } else { PitchModel::Rmvpe };
            let emb = if opt.get("embedder").is_some_and(|s| s == "spin") { Embedder::Spin } else { Embedder::ContentVec };
            gpu::init(&paths.runtime)?;
            let t = Instant::now();
            prepare(&paths, v.rate, pitch, emb, &|a, b| println!("compiled {a}/{b} at {:.0}s", t.elapsed().as_secs_f32()))?;
            let t = Instant::now();
            let nets = Nets::load(&paths, &v, pitch, emb)?;
            let timing = Timing { block_ms: num("block", 40.0) as u32, look_ms: num("look", 20.0), fade_ms: num("fade", 10.0) };
            let mut c = Converter::new(nets, &v, timing)?;
            // `--saved FILE.json` starts from what the app saved for a voice. Every other option still wins over it.
            let saved = opt.get("saved").map(|p| -> Result<mynah::store::Sound> { Ok(serde_json::from_slice(&std::fs::read(p)?)?) }).transpose()?;
            let t0 = saved.as_ref().map_or(Tune { center: 160.0, similarity: 0.0, ..Tune::default() }, |s| s.tune);
            let tune = Tune { pitch: num("pitch", t0.pitch), formant: num("formant", t0.formant), range: num("range", t0.range), center: num("center", t0.center.max(1.0)), similarity: num("similarity", t0.similarity), protect: num("protect", t0.protect), wobble: num("wobble", t0.wobble) };
            c.warm(&tune)?;
            println!("loaded in {:.2}s on {}, {} MB of GPU memory in use", t.elapsed().as_secs_f32(), gpu::device(), gpu::memory_used() >> 20);
            let n = timing.block_ms as usize * 48;
            let mut x = if cmd == "render" { wav::read(Path::new(pos.get(2).context("which file?")?))? } else { (0..48_000 * 4).map(|i| ((i as f32 * 0.02).sin() * 0.2) * (i as f32 * 0.0001).sin()).collect() };
            let len = x.len();
            let hold = ((timing.look_ms + timing.fade_ms + 5.0) * 48.0) as usize + 48;
            x.resize((len + hold).div_ceil(n) * n, 0.0);
            let (mut down, mut low, mut dry, mut out) = (wav::Down3::default(), vec![], vec![], vec![]);
            let (mut ms, mut joins) = (vec![], vec![]);
            let fx = opt.get("sound").map(|n| mynah::store::presets().into_iter().find(|p| p.0 == n).map(|p| p.1).context("no such sound")).transpose()?.or(saved.map(|s| s.fx));
            let fx = fx.map(|f| mynah::fx::Fx { breath_on: num("breath", f.breath_on as u8 as f32 * f.breath) > 0.0, breath: num("breath", f.breath), smooth_on: num("smooth", f.smooth_on as u8 as f32 * f.smooth) > 0.0, ..f });
            let (mut rack, mut fx_ms) = (mynah::fx::Rack::new(), 0f32);
            let pace = num("pace", 0.0) > 0.0; let begin = Instant::now();
            for (i, b) in x.chunks_exact(n).enumerate() {
                if pace { let due = begin + Duration::from_millis(timing.block_ms as u64 * i as u64); if let Some(d) = due.checked_duration_since(Instant::now()) { std::thread::sleep(d); } }
                down.run(b, &mut low, &mut dry);
                let o = c.step(&low, &dry, &tune)?;
                if let Some(f) = &fx { let t = Instant::now(); rack.run(o.wet, o.dry, o.voiced, f); fx_ms += t.elapsed().as_secs_f32() * 1000.0; }
                out.extend_from_slice(o.wet);
                if opt.contains_key("dump") && i == num("at", 40.0) as usize { c.dump(Path::new(&opt["dump"]))?; }
                ms.push(c.stats); joins.push(c.stats.join);
            }
            let q = |f: fn(&Stats) -> f32| { let mut v: Vec<f32> = ms.iter().skip(3).map(f).collect(); v.sort_by(f32::total_cmp); let p = |x: f32| v[((v.len() - 1) as f32 * x) as usize]; format!("p50 {:.2}  p99 {:.2}  max {:.2} ms", p(0.5), p(0.99), p(1.0)) };
            println!("block total   {}\n first half   {}\n second half  {}", q(|s| s.total_ms), q(|s| s.first_ms), q(|s| s.second_ms));
            let j: Vec<f32> = joins.into_iter().filter(|j| *j != 0.0).collect();
            println!("overlap match {:.4} average, conversion delay {:.0} ms", j.iter().sum::<f32>() / j.len().max(1) as f32, timing.delay_ms());
            if fx.is_some() { println!("effects {:.3} ms per block", fx_ms / ms.len() as f32); }
            if cmd == "render" { wav::write(Path::new(pos.get(3).context("where to?")?), &out[hold..(hold + len).min(out.len())])?; }
        }
        _ => bail!("mynah-cli import FILE | list | render VOICE IN.wav OUT.wav | bench VOICE"),
    }
    Ok(())
}

/// Runs the real engine through real Windows devices without touching a microphone: a file is played into VB-CABLE, the
/// engine listens to the other end, and what it plays is recorded again. Then the delay between the two is measured.
fn live_check(paths: &Paths, v: voice::Voice, pos: &[String], num: &dyn Fn(&str, f32) -> f32, opt: &HashMap<String, String>) -> Result<()> {
    use mynah::{audio::*, live::*};
    let d = list()?; let out_name = opt.get("to").map_or("Steam Streaming Speakers", |s| s);
    let feed = d.cable().context("no VB-CABLE")?.id.clone(); let mic = d.inputs.iter().find(|i| i.name.contains("CABLE Output")).context("no cable output")?.id.clone();
    let to = d.outputs.iter().find(|i| i.full.contains(out_name)).context("no test output")?.id.clone();
    if num("tape", 0.0) > 0.0 { let mic = opt.get("mic").and_then(|m| d.inputs.iter().find(|i| i.full.contains(m))).map_or("none".into(), |i| i.id.clone()); return tape_check(paths, v, mic, to, wav::read(Path::new(pos.get(2).context("which file?")?))?, num, pos.get(3)); }
    for (n, id) in [("CABLE Input", &feed), ("CABLE Output", &mic), ("test output", &to)] { let u = users(id)?; if !u.is_empty() { bail!("{n} is in use by {}", u.join(", ")); } }
    let secs = num("seconds", 20.0);
    let x = wav::read(Path::new(pos.get(2).context("which file?")?))?;
    let s = Settings { input: mic.clone(), output: to.clone(), voice: v.id.clone(), exclusive: num("exclusive", 0.0) > 0.0, around: if num("apart", 0.0) > 0.0 { mynah::live::Around::Keep } else { mynah::live::Around::Change }, bypass: num("bypass", 0.0) > 0.0, timing: Timing { block_ms: num("block", 20.0) as u32, look_ms: num("look", 20.0), fade_ms: num("fade", 10.0) }, tune: Tune { pitch: num("pitch", 0.0), formant: num("formant", 0.0), center: 0.0, ..Tune::default() }, fx: mynah::fx::Fx { smooth_on: false, ..Default::default() }, ..Settings::default() };
    let live = Live::start(paths.clone(), s);
    let t = Instant::now();
    loop { let st = live.shared.state.lock().clone(); match st { State::Ready => break, State::Failed(e) => bail!("{e}"), _ if t.elapsed().as_secs() > 180 => bail!("never became ready"), _ => std::thread::sleep(Duration::from_millis(5)) } }
    println!("voice ready after {:.2}s", t.elapsed().as_secs_f32());
    std::thread::sleep(Duration::from_millis(500));
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)); use std::sync::atomic::Ordering::Relaxed;
    // Each recording also keeps the clock time of its first sample.
    let tap = |id: String, loopback: bool| { let stop = stop.clone(); std::thread::spawn(move || -> Result<(f64, Vec<f32>)> {
        audio_thread(); let mut c = Capture::open(&id, false, loopback)?; let mut v = vec![]; let mut starts = vec![];
        while !stop.load(Relaxed) { if let Some(age) = c.read(200, &mut v)? { starts.push(now() as f64 / 1e4 - age as f64 - v.len() as f64 / 48.0); } }
        starts.sort_by(f64::total_cmp); Ok((*starts.get(starts.len() / 2).context("nothing recorded")?, v))
    }) };
    let (a, b) = (tap(to, true), if num("exclusive", 0.0) > 0.0 { tap(feed.clone(), true) } else { tap(mic, false) });
    std::thread::sleep(Duration::from_millis(200));
    let player = { let stop = stop.clone(); let x = x.clone(); std::thread::spawn(move || -> Result<()> { audio_thread(); let mut p = Playback::open(&feed, false)?; let mut at = 0; let mut b = vec![]; while !stop.load(Relaxed) { p.write(500, &mut b, |o| { for v in o { *v = x.get(at).copied().unwrap_or(0.0); at = (at + 1) % (x.len() + 48_000); } })?; } Ok(()) }) };
    let gaps0 = live.shared.meters.gaps.load(Relaxed);
    let begin = Instant::now(); let mut shown = vec![]; let mut worst = 0f32;
    while begin.elapsed().as_secs_f32() < secs { std::thread::sleep(Duration::from_millis(100)); worst = worst.max(live.shared.meters.gpu_worst.get()); shown.push(live.shared.delay_ms()); }
    let m = &live.shared.meters;
    println!("shown delay {:.1} ms = mic {:.1} + voice {:.1} + reserve {:.1} + device {:.1}; gaps {}, dropped {}, worst block {:.1} ms", shown[shown.len() / 2], m.mic_ms.get(), live.shared.settings.load().timing.delay_ms() - 5.0 + m.gpu_ms.get(), m.wait_ms.get(), m.device_ms.get(), m.gaps.load(Relaxed) - gaps0, m.late.load(Relaxed), worst);
    for e in [&live.shared.input_error, &live.shared.output_error] { let e = e.lock(); if !e.is_empty() { println!("error: {e}"); } }
    stop.store(true, Relaxed); player.join().unwrap()?; let (ta, a) = a.join().unwrap()?; let (tb, b) = b.join().unwrap()?;
    drop(live);
    // Both recordings on one clock, as loudness curves in steps of 1 ms; the shift where they agree best is the delay.
    let env = |x: &[f32]| -> Vec<f32> { let mut e = 0.0; x.chunks(48).map(|c| { let p = c.iter().map(|v| v * v).sum::<f32>() / 48.0; e += (p - e) * 0.15; (e + 1e-7).ln() }).collect() };
    let (ea, eb) = (env(&a), env(&b)); let off = (ta - tb).round() as i64;
    let score = |lag: i64| { let p: Vec<(f32, f32)> = (0..eb.len() as i64).filter_map(|i| { let j = i + lag - off; if j >= 0 && (j as usize) < ea.len() { Some((eb[i as usize], ea[j as usize])) } else { None } }).collect(); let n = p.len() as f32; let (mx, my) = (p.iter().map(|v| v.0).sum::<f32>() / n, p.iter().map(|v| v.1).sum::<f32>() / n); let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0); for (x, y) in p { xy += (x - mx) * (y - my); xx += (x - mx).powi(2); yy += (y - my).powi(2); } xy / (xx * yy).sqrt() };
    let best = (0..400).max_by(|x, y| score(*x).total_cmp(&score(*y))).unwrap();
    println!("measured delay {best} ms (agreement {:.3})", score(best));
    if let Some(p) = pos.get(3) { wav::write(Path::new(p), &a)?; }
    Ok(())
}

/// The same without VB-CABLE: the file goes straight into the engine in place of the microphone.
fn tape_check(paths: &Paths, v: voice::Voice, mic: String, to: String, x: Vec<f32>, num: &dyn Fn(&str, f32) -> f32, save: Option<&String>) -> Result<()> {
    use mynah::{audio::*, live::*}; use std::sync::atomic::Ordering::Relaxed;
    if !users(&to)?.is_empty() { bail!("the test output is in use"); }
    let s = Settings { input: mic, output: to.clone(), voice: v.id.clone(), timing: Timing { block_ms: num("block", 20.0) as u32, look_ms: num("look", 20.0), fade_ms: num("fade", 10.0) }, bypass: num("bypass", 0.0) > 0.0, tune: Tune { pitch: num("pitch", 0.0), center: 0.0, ..Tune::default() }, ..Settings::default() };
    let live = Live::start(paths.clone(), s); let sh = &live.shared;
    while *sh.state.lock() != State::Ready { std::thread::sleep(Duration::from_millis(5)); }
    std::thread::sleep(Duration::from_millis(num("idle", 500.0) as u64));
    sh.tape_loop.store(true, Relaxed); live.play(Tape { name: "test".into(), sound: std::sync::Arc::new(x) });
    let far = list()?.inputs.into_iter().find(|i| i.name.contains("CABLE Output")).map(|i| i.id).unwrap_or_default(); let mut cap = if num("far", 0.0) > 0.0 { Capture::open(&far, false, false)? } else { Capture::open(&to, false, true)? }; let mut rec = vec![]; let begin = Instant::now(); let g = sh.meters.gaps.load(Relaxed); let mut first = 0f32; let mut show = vec![];
    while begin.elapsed().as_secs_f32() < num("seconds", 5.0) { cap.read(100, &mut rec)?; if sh.meters.gpu_ms.get() > 0.0 && first == 0.0 { first = sh.meters.gpu_worst.get(); } if begin.elapsed().as_millis() as usize / 500 >= show.len() { show.push(format!("{:.0}", sh.meters.wait_ms.get())); } }
    println!("shown delay {:.1} ms, mic {:.1}, error [{}]", sh.delay_ms(), sh.meters.mic_ms.get(), sh.input_error.lock());
    println!("reserve every half second {}; first block after silence {first:.1} ms, usual {:.1}, worst {:.1}; device {:.0} ms, gaps {}, dropped {}", show.join(" "), sh.meters.gpu_ms.get(), sh.meters.gpu_worst.get(), sh.meters.device_ms.get(), sh.meters.gaps.load(Relaxed) - g, sh.meters.late.load(Relaxed));
    if let Some(p) = save { wav::write(Path::new(p), &rec)?; }
    Ok(())
}

/// Changes everything there is to change, at random, while the voice is running. Nothing may fail or fall silent.
fn soak(paths: &Paths, file: &Path, secs: f32, only: &str, save: &Path) -> Result<()> {
    use mynah::{audio::*, live::*}; use std::sync::atomic::Ordering::Relaxed;
    let to = list()?.outputs.into_iter().find(|i| i.full.contains("Steam Streaming Speakers")).context("no test output")?.id;
    let voices = voice::list(paths); let mut s = Settings { input: "none".into(), output: to, voice: voices[0].id.clone(), ..Settings::default() };
    let live = Live::start(paths.clone(), s.clone()); let sh = &live.shared; let mut rng = Rng(std::process::id() as u64 * 7919 + 1);
    while *sh.state.lock() != State::Ready { std::thread::sleep(Duration::from_millis(5)); }
    sh.tape_loop.store(true, Relaxed); live.play(Tape { name: "test".into(), sound: std::sync::Arc::new(mynah::clip::load(file)?) }); live.record(save.to_path_buf())?;
    let begin = Instant::now(); let (mut n, mut silent, mut longest) = (0, Instant::now(), 0f32); let sounds = mynah::store::presets();
    while begin.elapsed().as_secs_f32() < secs {
        std::thread::sleep(Duration::from_millis(60 + rng.next() % 500)); n += 1; let r = rng.unit();
        match only.as_bytes()[(rng.next() % only.len() as u64) as usize] - b'0' {
            0 => s.timing = Timing { block_ms: [20, 40, 60, 100][(rng.next() % 4) as usize], look_ms: [0.0, 20.0, 60.0][(rng.next() % 3) as usize], fade_ms: 10.0 },
            1 => s.voice = voices[(rng.next() % voices.len() as u64) as usize].id.clone(),
            2 => s.tune.pitch = r * 24.0 - 12.0, 3 => s.tune.formant = r * 12.0 - 6.0, 4 => s.tune.similarity = if r < 0.3 { 0.0 } else { r },
            5 => s.fx = sounds[(rng.next() % sounds.len() as u64) as usize].1.clone(), 6 => s.pitch_model = if r < 0.5 { PitchModel::Rmvpe } else { PitchModel::Fcpe }, 7 => s.around = [mynah::live::Around::Keep, mynah::live::Around::Remove, mynah::live::Around::Change][(r * 2.99) as usize], _ => s.tune.range = r * 2.0,
        }
        live.set(s.clone());
        if let State::Failed(e) = &*sh.state.lock() { bail!("failed after {n} changes, {:?} {:?} {} {:?}: {e}", s.timing, s.tune, s.voice, s.pitch_model); }
        if sh.meters.output.get() > -60.0 || !sh.meters.talking.load(Relaxed) { silent = Instant::now(); } longest = longest.max(silent.elapsed().as_secs_f32());
    }
    live.stop_recording(); std::thread::sleep(Duration::from_millis(300));
    println!("{n} changes, no failures; longest silence while talking {longest:.2}s; GPU memory {} MB; gaps {}", gpu::memory_used() >> 20, sh.meters.gaps.load(Relaxed));
    Ok(())
}
