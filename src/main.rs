#![windows_subsystem = "windows"]
mod gui { pub mod app; pub mod art; pub mod make; pub mod start; pub mod pages; pub mod scene; pub mod widgets; }
use eframe::egui;
use mynah::{open, setup::{Paths, compile_mode}, store::Config};

fn main() {
    if compile_mode() { return; }
    if let Err(e) = start() { rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Mynah could not start").set_description(format!("{e:#}")).show(); }
}
fn start() -> anyhow::Result<()> {
    let paths = Paths::find()?;
    // Two copies would fight over the same microphone and cable, so the second one passes its files on and leaves.
    let _one = match single() { Some(l) => l, None => return open::hand_over(&paths, &open::asked()) };
    let cfg = Config::load(&paths);
    let mark = image::load_from_memory(include_bytes!("../assets/mark.png"))?.to_rgba8();
    let icon = egui::IconData { width: mark.width(), height: mark.height(), rgba: mark.into_raw() };
    let size = std::env::var("MYNAH_SIZE").ok().and_then(|s| { let (a, b) = s.split_once('x')?; Some([a.parse().ok()?, b.parse().ok()?]) }).unwrap_or([1240.0, 820.0]);
    let view = egui::ViewportBuilder::default().with_title("Mynah").with_inner_size(size).with_min_inner_size([1080.0, 680.0]).with_icon(icon).with_drag_and_drop(true);
    eframe::run_native("Mynah", eframe::NativeOptions { viewport: view, ..Default::default() }, Box::new(|cc| Ok(Box::new(gui::app::App::new(cc, paths, cfg))))).map_err(|e| anyhow::anyhow!("{e}"))
}
fn single() -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::{Win32::{Foundation::{ERROR_ALREADY_EXISTS, GetLastError}, System::Threading::CreateMutexW}, core::HSTRING};
    // The setup waits for this too, see tools/setup.iss. Tests have a folder of their own and may run next to an open Mynah.
    let name = match std::env::var("MYNAH_DATA") { Ok(d) => format!("Local\\Mynah {}", d.replace(['\\', '/'], "|")), Err(_) => "Local\\Mynah".into() };
    unsafe { let h = CreateMutexW(None, false, &HSTRING::from(name)).ok()?; (GetLastError() != ERROR_ALREADY_EXISTS).then_some(h) }
}
