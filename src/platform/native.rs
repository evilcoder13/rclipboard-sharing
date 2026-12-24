//! Windows and macOS: clipboard polling, tray icon and global hotkey.
use crate::{agent::Agent, chan::Res, core::Content};
use clipboard_rs::{common::RustImage, Clipboard, ClipboardContent, ClipboardContext, ContentFormat, RustImageData};
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::{sync::{mpsc, Arc}, thread, time::Duration};
use tray_icon::{menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem}, Icon, TrayIcon, TrayIconBuilder};
use winit::{application::ApplicationHandler, event::{StartCause, WindowEvent}, event_loop::{ActiveEventLoop, EventLoop}, window::WindowId};

type Sink = Box<dyn Fn(Arc<Content>) + Send + Sync>;
pub struct Watcher(mpsc::Receiver<Arc<Content>>);
const POLL: Duration = Duration::from_millis(if cfg!(windows) { 150 } else { 400 });

#[cfg(windows)]
fn change_count() -> u64 { unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() as u64 } }
#[cfg(target_os = "macos")]
fn change_count() -> u64 { objc2_app_kit::NSPasteboard::generalPasteboard().changeCount() as u64 }

#[cfg(windows)]
fn pooled<T>(f: impl FnOnce() -> T) -> T { f() }
#[cfg(target_os = "macos")]
fn pooled<T>(f: impl FnOnce() -> T) -> T { objc2::rc::autoreleasepool(|_| f()) }

pub fn clipboard(_limit: usize) -> Res<(Sink, Watcher)> {
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    Ok((Box::new(move |c| { let _ = crate::agent::lock(&tx).send(c); }), Watcher(rx)))
}

impl Watcher {
    pub fn start(self, agent: Arc<Agent>) {
        thread::spawn(move || {
            let mut seen = change_count();
            loop {
                match self.0.recv_timeout(POLL) {
                    Ok(c) => {
                        let c = self.0.try_iter().last().unwrap_or(c);
                        // Another app may hold the Windows clipboard open for a moment.
                        let ok = (0..10).any(|i| { if i > 0 { thread::sleep(Duration::from_millis(40)); } pooled(|| write(&c)).is_ok() });
                        if !ok { agent.note("The clipboard was busy, so a received copy could not be placed on it."); }
                        // Our own write must not look like a new copy, even if the OS converts it.
                        seen = change_count();
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        let now = pooled(change_count);
                        if now == seen { continue; }
                        seen = now;
                        for i in 0..5 {
                            if i > 0 { thread::sleep(Duration::from_millis(40)); }
                            match pooled(read) { Ok(Some(c)) => { agent.local_copy(c); break; } Ok(None) => break, Err(_) => {} }
                        }
                    }
                    Err(_) => return,
                }
            }
        });
    }
}

fn write(c: &Content) -> Res<()> {
    let mut v = vec![];
    if let Some(t) = &c.text { v.push(ClipboardContent::Text(t.clone())); }
    if let Some(h) = &c.html { v.push(ClipboardContent::Html(h.clone())); }
    if let Some(p) = &c.png { v.push(ClipboardContent::Image(RustImageData::from_bytes(p).map_err(|e| e.to_string())?)); }
    Ok(ClipboardContext::new().and_then(|x| x.set(v)).map_err(|e| e.to_string())?)
}

/// Ok(None): nothing to share. Err: could not read, try again.
fn read() -> Res<Option<Content>> {
    let x = ClipboardContext::new().map_err(|e| e.to_string())?;
    let formats = x.available_formats().map_err(|e| e.to_string())?;
    // Apps clear the clipboard before filling it, so an empty one may be about to change.
    if formats.is_empty() { return Err("empty".into()); }
    let has = |n: &str| formats.iter().any(|f| f == n);
    const SECRET: [&str; 6] = ["ExcludeClipboardContentFromMonitorProcessing", "org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType",
        "com.agilebits.onepassword", "de.petermaurer.TransientPasteboardType", "Clipboard Viewer Ignore"];
    if SECRET.iter().any(|s| has(s)) { return Ok(None); }
    for f in ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"] {
        if has(f) && x.get_buffer(f).is_ok_and(|b| b.len() >= 4 && b[..4] == [0; 4]) { return Ok(None); }
    }
    // Copied files are not supported yet, and their names must not leak as text.
    if x.has(ContentFormat::Files) { return Ok(None); }
    let mut c = Content::default();
    if x.has(ContentFormat::Text) { c.text = Some(x.get_text().map_err(|e| e.to_string())?); }
    if x.has(ContentFormat::Html) { c.html = x.get_html().ok().map(fragment); }
    // Office apps add a picture of copied text; the text is what matters.
    if c.text.as_ref().is_none_or(|t| t.is_empty()) && x.has(ContentFormat::Image) {
        let i = x.get_image().map_err(|e| e.to_string())?;
        c.png = Some(i.to_png().map_err(|e| e.to_string())?.get_bytes().to_vec());
    }
    if c.is_empty() { return Err("no content yet".into()); }
    Ok(Some(c))
}

/// Windows wraps copied HTML in a page and marks the copied part.
fn fragment(h: String) -> String {
    const A: &str = "<!--StartFragment-->";
    match (h.find(A), h.rfind("<!--EndFragment-->")) {
        (Some(a), Some(b)) if a + A.len() <= b => h[a + A.len()..b].into(),
        _ => h,
    }
}

/// Press Ctrl+V in the app that regains focus after the popup closes.
#[cfg(windows)]
pub fn paste_soon() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    thread::spawn(|| {
        thread::sleep(Duration::from_millis(350));
        let key = |vk: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } } };
        let k = [key(VK_CONTROL, false), key(0x56, false), key(0x56, true), key(VK_CONTROL, true)];
        unsafe { SendInput(k.len() as u32, k.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    });
}
/// Not attempted on macOS yet: it needs Accessibility permission.
#[cfg(target_os = "macos")]
pub fn paste_soon() {}

enum Ev { Menu(String), Hotkey }
struct Ui { agent: Arc<Agent>, tray: Option<TrayIcon>, pause: Option<CheckMenuItem>, keys: Option<GlobalHotKeyManager> }

impl Ui {
    fn build(&mut self) -> Res<()> {
        let item = |id: &str, t: &str| MenuItem::with_id(id, t, true, None);
        let pause = CheckMenuItem::with_id("pause", "Pause sharing", true, self.agent.paused(), None);
        let m = Menu::with_items(&[&item("open", "Open history"), &item("devices", "Computers and setup…"), &pause, &item("clear", "Clear history"), &PredefinedMenuItem::separator(), &item("quit", "Quit")])?;
        self.tray = Some(TrayIconBuilder::new().with_tooltip("rclipboard").with_menu(Box::new(m)).with_icon(Icon::from_rgba(super::icon(32), 32, 32)?).build()?);
        self.pause = Some(pause);
        Ok(())
    }
    fn hotkey(&mut self) -> Res<()> {
        let want = self.agent.cfg.hotkey.open_history.clone();
        let tries: Vec<String> = match (want.as_str(), cfg!(windows)) {
            ("auto", true) => vec!["Ctrl+Alt+V".into()],
            ("auto", false) => vec!["Ctrl+Super+V".into()],
            _ => vec![want],
        };
        let m = GlobalHotKeyManager::new()?;
        let ok = tries.iter().find(|t| t.parse::<HotKey>().is_ok_and(|k| m.register(k).is_ok()));
        self.keys = Some(m);
        match ok {
            Some(k) => { self.agent.note(&format!("History shortcut: {}", k.replace("Super", if cfg!(windows) { "Win" } else { "Cmd" }))); Ok(()) }
            None => Err(format!("the shortcut {} is invalid or already in use", tries.join(" or ")).into()),
        }
    }
}

impl ApplicationHandler<Ev> for Ui {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if cause != StartCause::Init { return; }
        if let Err(e) = self.build() { self.agent.note(&format!("No tray icon ({e}).")); }
        if let Err(e) = self.hotkey() { self.agent.note(&format!("No history shortcut: {e}.")); }
    }
    fn resumed(&mut self, _: &ActiveEventLoop) {}
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    fn user_event(&mut self, _: &ActiveEventLoop, e: Ev) {
        match e {
            Ev::Hotkey => super::open_popup(false),
            Ev::Menu(id) => match id.as_str() {
                "open" => super::open_popup(false),
                "devices" => super::open_popup(true),
                "pause" => { self.agent.set_paused(!self.agent.paused()); if let Some(p) = &self.pause { p.set_checked(self.agent.paused()); } }
                "clear" => self.agent.clear(),
                "quit" => { self.tray = None; std::process::exit(0) }
                _ => {}
            },
        }
    }
}

pub fn run_ui(agent: Arc<Agent>) -> Res<()> {
    // App Nap would delay noticing a copy by up to a second.
    #[cfg(target_os = "macos")]
    let _awake = {
        use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
        NSProcessInfo::processInfo().beginActivityWithOptions_reason(NSActivityOptions::UserInitiatedAllowingIdleSystemSleep, &NSString::from_str("Watching the clipboard"))
    };
    let mut b = EventLoop::<Ev>::with_user_event();
    #[cfg(target_os = "macos")]
    winit::platform::macos::EventLoopBuilderExtMacOS::with_activation_policy(&mut b, winit::platform::macos::ActivationPolicy::Accessory);
    let l = b.build()?;
    let p = l.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| { let _ = p.send_event(Ev::Menu(e.id().0.clone())); })));
    let p = l.create_proxy();
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| if e.state() == HotKeyState::Pressed { let _ = p.send_event(Ev::Hotkey); }));
    Ok(l.run_app(&mut Ui { agent, tray: None, pause: None, keys: None })?)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    /// Helper for the end-to-end test: prints what Windows apps would see.
    #[test]
    #[ignore]
    fn show_clipboard() {
        let c = read().unwrap().unwrap();
        println!("SEEN {}", c.png.map(|p| format!("png {}", RustImageData::from_bytes(&p).unwrap().get_size().0)).unwrap_or(format!("{:?}", c.text)));
    }
    #[test]
    fn windows_clipboard_round_trip() {
        let png = std::fs::read(std::env::var("TEST_PNG").unwrap()).unwrap();
        let t = Content { text: Some("Tiếng Việt 👩‍💻\r\nb".into()), html: Some("<b>đậm</b>".into()), png: None };
        write(&t).unwrap();
        assert_eq!(read().unwrap().unwrap(), t);
        let direct = ClipboardContext::new().unwrap().set_image(RustImageData::from_bytes(&png).unwrap());
        println!("direct set_image: {:?} formats {:?}", direct.map_err(|e| e.to_string()), ClipboardContext::new().unwrap().available_formats().unwrap());
        write(&t).unwrap();
        write(&Content { png: Some(png.clone()), ..Default::default() }).unwrap();
        println!("via set: {:?}", ClipboardContext::new().unwrap().available_formats().unwrap());
        let c = read().unwrap().expect("image present");
        assert!(c.text.is_none());
        assert!(c.png.unwrap().starts_with(b"\x89PNG"));
    }
}
