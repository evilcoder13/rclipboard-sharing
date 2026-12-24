//! Everything that talks to the operating system's clipboard, tray and hotkeys.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(any(windows, target_os = "macos"))]
mod native;
#[cfg(any(windows, target_os = "macos"))]
pub use native::*;

/// Opens the popup as its own process, so its memory is freed when it closes.
pub fn open_popup(devices: bool) {
    #[cfg(windows)]
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX) };
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = std::process::Command::new(exe);
    c.arg("popup");
    if devices { c.arg("--devices"); }
    if let Ok(mut child) = c.spawn() { std::thread::spawn(move || child.wait()); }
}

/// A plain clipboard drawing, as RGBA.
pub fn icon(size: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size { for x in 0..size {
        let (u, w) = (x * 32 / size, y * 32 / size);
        let px = if (11..21).contains(&u) && (2..8).contains(&w) { [255, 255, 255, 255] }
            else if (9..23).contains(&u) && matches!(w, 13 | 14 | 18 | 19 | 23 | 24) { [255, 255, 255, 255] }
            else if (5..27).contains(&u) && (4..30).contains(&w) { [38, 120, 220, 255] }
            else { [0, 0, 0, 0] };
        v.extend(px);
    } }
    v
}
