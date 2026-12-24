//! Linux: a hidden X11 client. On GNOME Wayland it reaches the clipboard through XWayland.
use crate::{agent::Agent, chan::Res, core::Content};
use std::{collections::{HashMap, VecDeque}, sync::{mpsc, Arc}, thread, time::{Duration, Instant}};
use x11rb::{
    connection::Connection,
    protocol::{xfixes::{self, ConnectionExt as _}, xproto::*, Event},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
    CURRENT_TIME,
};

/// Smaller chunks were reported to arrive cut short on Mutter 51.1.
const CHUNK: usize = 1 << 20;
const TEXT: [&str; 3] = ["UTF8_STRING", "text/plain;charset=utf-8", "text/plain"];

type Sink = Box<dyn Fn(Arc<Content>) + Send + Sync>;
pub struct Watcher { x: X, rx: mpsc::Receiver<Arc<Content>> }

struct X {
    c: Arc<RustConnection>,
    win: Window,
    pending: VecDeque<Event>,
    atoms: HashMap<String, Atom>,
    owned: Option<Arc<Content>>,
    sending: HashMap<(Window, Atom), (Atom, Arc<Content>, usize)>,
    limit: usize,
}

pub fn clipboard(limit: usize) -> Res<(Sink, Watcher)> {
    let (c, screen) = x11rb::connect(None).map_err(|e| format!("no X11 or XWayland display: {e}"))?;
    let root = c.setup().roots[screen].root;
    let win = c.generate_id()?;
    c.create_window(0, win, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE))?.check()?;
    let c = Arc::new(c);
    let mut x = X { c: c.clone(), win, pending: VecDeque::new(), atoms: HashMap::new(), owned: None, sending: HashMap::new(), limit };
    c.xfixes_query_version(5, 0)?.reply()?;
    let clip = x.atom("CLIPBOARD")?;
    c.xfixes_select_selection_input(win, clip, xfixes::SelectionEventMask::SET_SELECTION_OWNER)?.check()?;
    let wake = x.atom("RCLIPBOARD_WAKE")?;
    let (tx, rx) = mpsc::channel();
    let sink = Box::new(move |content| {
        if tx.send(content).is_ok() {
            let _ = c.send_event(false, win, EventMask::NO_EVENT, ClientMessageEvent::new(32, win, wake, [0u32; 5]));
            let _ = c.flush();
        }
    });
    Ok((sink, Watcher { x, rx }))
}

impl Watcher {
    pub fn start(mut self, agent: Arc<Agent>) {
        thread::spawn(move || {
            if let Err(e) = self.run(&agent) {
                eprintln!("clipboard connection lost: {e}");
                // Without the display there is nothing left to do; login restarts us.
                std::process::exit(1);
            }
        });
    }
    fn run(&mut self, agent: &Agent) -> Res<()> {
        let clip = self.x.atom("CLIPBOARD")?;
        loop {
            let e = match self.x.pending.pop_front() { Some(e) => e, None => self.x.c.wait_for_event()? };
            match e {
                Event::ClientMessage(_) => {
                    if let Some(c) = self.rx.try_iter().last() {
                        self.x.owned = Some(c);
                        self.x.c.set_selection_owner(self.x.win, clip, CURRENT_TIME)?;
                        self.x.c.flush()?;
                    }
                }
                Event::XfixesSelectionNotify(e) if e.owner != self.x.win => {
                    self.x.owned = None;
                    // No owner means cleared, e.g. by a password manager or the lock screen. Never synced or undone.
                    if e.owner == x11rb::NONE { continue; }
                    if let Some(c) = self.x.read()? { agent.local_copy(c); }
                }
                e => self.x.serve(e)?,
            }
        }
    }
}

impl X {
    fn atom(&mut self, n: &str) -> Res<Atom> {
        if let Some(a) = self.atoms.get(n) { return Ok(*a); }
        let a = self.c.intern_atom(false, n.as_bytes())?.reply()?.atom;
        self.atoms.insert(n.into(), a);
        Ok(a)
    }

    fn next(&mut self, end: Instant) -> Res<Option<Event>> {
        loop {
            if let Some(e) = self.c.poll_for_event()? { return Ok(Some(e)); }
            if Instant::now() > end { return Ok(None); }
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn fetch(&mut self, target: &str) -> Res<Option<Vec<u8>>> {
        let (t, clip, prop, incr) = (self.atom(target)?, self.atom("CLIPBOARD")?, self.atom("RCLIPBOARD_DATA")?, self.atom("INCR")?);
        self.c.delete_property(self.win, prop)?;
        self.c.convert_selection(self.win, clip, t, prop, CURRENT_TIME)?;
        self.c.flush()?;
        let mut end = Instant::now() + Duration::from_secs(3);
        loop {
            match self.next(end)? {
                None => return Ok(None),
                Some(Event::SelectionNotify(e)) if e.target == t => { if e.property == x11rb::NONE { return Ok(None); } break; }
                Some(e) => self.pending.push_back(e),
            }
        }
        let read = |c: &RustConnection, w| -> Res<GetPropertyReply> { Ok(c.get_property(true, w, prop, AtomEnum::ANY, 0, u32::MAX / 4)?.reply()?) };
        let r = read(&self.c, self.win)?;
        if r.type_ != incr { return Ok(Some(r.value)); }
        let mut out = vec![];
        loop {
            match self.next(end)? {
                None => return Ok(None),
                Some(Event::PropertyNotify(e)) if e.window == self.win && e.atom == prop => {
                    if e.state != Property::NEW_VALUE { continue; }
                    let v = read(&self.c, self.win)?.value;
                    if v.is_empty() { return Ok(Some(out)); }
                    if out.len() + v.len() <= self.limit + 1 { out.extend(v); } else { out.resize(self.limit + 1, 0); }
                    end = Instant::now() + Duration::from_secs(3);
                }
                Some(e) => self.pending.push_back(e),
            }
        }
    }

    fn read(&mut self) -> Res<Option<Content>> {
        let raw = self.fetch("TARGETS")?.unwrap_or_default();
        let mut have = vec![];
        for b in raw.chunks_exact(4).take(200) {
            let a = u32::from_ne_bytes(b.try_into()?);
            if let Ok(r) = self.c.get_atom_name(a)?.reply() { have.push(String::from_utf8_lossy(&r.name).into_owned()); }
        }
        let has = |t: &str| have.iter().any(|h| h == t);
        if has("x-kde-passwordManagerHint") && self.fetch("x-kde-passwordManagerHint")?.is_some_and(|v| v.starts_with(b"secret")) { return Ok(None); }
        // Copied files are not supported yet, and their names must not leak as text.
        if has("x-special/gnome-copied-files") || has("application/x-kde-cutselection") || (has("text/uri-list") && !has("text/html")) { return Ok(None); }
        let mut c = Content::default();
        for t in TEXT { if has(t) { if let Some(v) = self.fetch(t)? { c.text = Some(decode(v)); break; } } }
        if has("text/html") { c.html = self.fetch("text/html")?.map(decode); }
        // Office apps add a picture of copied text; the text is what matters.
        if c.text.as_ref().is_none_or(|t| t.is_empty()) && has("image/png") { c.png = self.fetch("image/png")?; }
        Ok(Some(c).filter(|c| !c.is_empty()))
    }

    fn data(c: &Content, name: &str) -> Option<Vec<u8>> {
        match name {
            "text/html" => c.html.clone().map(String::into_bytes),
            "image/png" => c.png.clone(),
            n if TEXT.contains(&n) => c.text.clone().map(String::into_bytes),
            _ => None,
        }
    }

    /// Answer other apps that paste what we put on the clipboard.
    fn serve(&mut self, e: Event) -> Res<()> {
        match e {
            Event::SelectionRequest(e) => {
                let mut prop = if e.property == x11rb::NONE { e.target } else { e.property };
                let targets = self.atom("TARGETS")?;
                let owned = self.owned.clone();
                let mut offers = vec![];
                if let Some(o) = &owned {
                    for n in TEXT.iter().chain(&["text/html", "image/png"]) {
                        let there = match *n { "text/html" => o.html.is_some(), "image/png" => o.png.is_some(), _ => o.text.is_some() };
                        if there { offers.push((self.atom(n)?, *n)); }
                    }
                }
                if e.target == targets && owned.is_some() {
                    let mut l = vec![targets];
                    l.extend(offers.iter().map(|o| o.0));
                    self.c.change_property32(PropMode::REPLACE, e.requestor, prop, AtomEnum::ATOM, &l)?;
                } else if let (Some(o), Some((_, n))) = (owned, offers.iter().find(|o| o.0 == e.target)) {
                    let d = Self::data(&o, n).unwrap_or_default();
                    if d.len() > CHUNK {
                        let incr = self.atom("INCR")?;
                        self.c.change_window_attributes(e.requestor, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY))?;
                        self.c.change_property32(PropMode::REPLACE, e.requestor, prop, incr, &[d.len() as u32])?;
                        self.sending.insert((e.requestor, prop), (e.target, o, 0));
                    } else {
                        self.c.change_property8(PropMode::REPLACE, e.requestor, prop, e.target, &d)?;
                    }
                } else { prop = x11rb::NONE; }
                self.c.send_event(false, e.requestor, EventMask::NO_EVENT, SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: e.time, requestor: e.requestor,
                    selection: e.selection, target: e.target, property: prop })?;
            }
            Event::PropertyNotify(e) if e.state == Property::DELETE => {
                let k = (e.window, e.atom);
                if let Some((ty, o, pos)) = self.sending.get(&k).cloned() {
                    let name = self.atoms.iter().find(|a| *a.1 == ty).map(|a| a.0.clone()).unwrap_or_default();
                    let d: &[u8] = match name.as_str() {
                        "text/html" => o.html.as_deref().unwrap_or("").as_bytes(),
                        "image/png" => o.png.as_deref().unwrap_or(&[]),
                        _ => o.text.as_deref().unwrap_or("").as_bytes(),
                    };
                    let end = (pos + CHUNK).min(d.len());
                    self.c.change_property8(PropMode::REPLACE, e.window, e.atom, ty, &d[pos..end])?;
                    if pos == end { self.sending.remove(&k); } else { self.sending.insert(k, (ty, o, end)); }
                }
            }
            Event::DestroyNotify(e) => self.sending.retain(|k, _| k.0 != e.window),
            _ => return Ok(()),
        }
        Ok(self.c.flush()?)
    }
}

fn decode(mut v: Vec<u8>) -> String {
    if v.starts_with(&[0xff, 0xfe]) {
        return String::from_utf16_lossy(&v[2..].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>());
    }
    while v.last() == Some(&0) { v.pop(); }
    String::from_utf8(v).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Not attempted on Linux yet: Wayland does not let apps press keys in other apps.
pub fn paste_soon() {}

struct Tray(Arc<Agent>);
impl ksni::Tray for Tray {
    fn id(&self) -> String { "rclipboard".into() }
    fn title(&self) -> String { "rclipboard".into() }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let mut data = super::icon(32);
        for p in data.chunks_exact_mut(4) { p.rotate_right(1); }
        vec![ksni::Icon { width: 32, height: 32, data }]
    }
    fn activate(&mut self, _: i32, _: i32) { super::open_popup(false); }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        vec![
            StandardItem { label: "Open history".into(), activate: Box::new(|_| super::open_popup(false)), ..Default::default() }.into(),
            StandardItem { label: "Computers and setup…".into(), activate: Box::new(|_| super::open_popup(true)), ..Default::default() }.into(),
            CheckmarkItem { label: "Pause sharing".into(), checked: self.0.paused(), activate: Box::new(|t: &mut Self| t.0.set_paused(!t.0.paused())), ..Default::default() }.into(),
            StandardItem { label: "Clear history".into(), activate: Box::new(|t: &mut Self| t.0.clear()), ..Default::default() }.into(),
            MenuItem::Separator,
            StandardItem { label: "Quit".into(), activate: Box::new(|_| std::process::exit(0)), ..Default::default() }.into(),
        ]
    }
}

/// Keeps the agent alive and shows the tray. The desktop owns the hotkey (see `setup`).
pub fn run_ui(agent: Arc<Agent>) -> Res<()> {
    use ksni::blocking::TrayMethods;
    let tray = Tray(agent.clone()).assume_sni_available(true).spawn();
    if let Err(e) = &tray { agent.note(&format!("No tray icon on this desktop ({e}).")); }
    loop { thread::park(); }
}
