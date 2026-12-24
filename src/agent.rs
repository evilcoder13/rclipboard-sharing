//! The background agent: joins clipboard, history, network and local commands.
use crate::{chan::{self, Auth, Res}, config::*, core::*, net::{Net, PeerMsg}};
use serde::{Deserialize, Serialize};
use std::{net::{TcpListener, TcpStream}, path::Path, sync::{Arc, Mutex, MutexGuard, OnceLock}, thread, time::Duration};

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

struct State { sync: Sync, history: History, paused: bool }

pub struct Agent {
    pub cfg: Config,
    pub paths: Paths,
    pub net: OnceLock<Arc<Net>>,
    /// What the user should know, e.g. a hotkey that could not be registered.
    pub notes: Mutex<Vec<String>>,
    name: String,
    st: Mutex<State>,
    sink: Box<dyn Fn(Arc<Content>) + Send + std::marker::Sync>,
}

#[derive(Serialize, Deserialize, Debug)]
pub enum Req { List(String), Use { id: u64, paste: bool }, Pin(u64), Delete(u64), Clear, Pause(bool), Status, PairShow, PairEnter { code: String, address: String }, Remove(String), Quit }
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Status { pub name: String, pub paused: bool, pub items: usize, pub port: u16, pub devices: Vec<(String, bool)>, pub code: Option<(String, u64)>, pub notes: Vec<String> }
#[derive(Serialize, Deserialize, Debug)]
pub enum Resp { Ok, Rows(Vec<Row>), Status(Status), Code(String), Paired(String), Err(String) }

impl Agent {
    pub fn new(cfg: Config, paths: Paths, id: Id, sink: Box<dyn Fn(Arc<Content>) + Send + std::marker::Sync>) -> Arc<Agent> {
        let h = History::new(cfg.history.max_items, cfg.history.max_total_mb.clamp(1, 4096) << 20);
        let st = State { sync: Sync::new(id), history: h, paused: !cfg.sync.enabled };
        Arc::new(Agent { name: cfg.name(), cfg, paths, net: OnceLock::new(), notes: Mutex::default(), st: Mutex::new(st), sink })
    }
    fn net(&self) -> &Arc<Net> { self.net.get().expect("network started") }
    fn filter(&self, c: &mut Content) {
        if !self.cfg.sync.html && c.text.is_some() { c.html = None; }
        if !self.cfg.sync.images { c.png = None; }
    }
    /// The user copied something on this computer.
    pub fn local_copy(&self, mut c: Content) {
        if c.is_empty() { return; }
        if c.size() > self.cfg.max_item() { self.note("The last copy was over the size limit, so it was not shared or stored."); return; }
        let mut s = lock(&self.st);
        s.history.add(Arc::new(c.clone()), &self.name);
        if s.paused { return; }
        self.filter(&mut c);
        if c.is_empty() { return; }
        if let Some(v) = s.sync.local(c.hash(), false) { self.net().broadcast(v, &c); }
    }
    pub fn remote_copy(&self, v: Version, mut c: Content, from: &str) {
        self.filter(&mut c);
        if c.is_empty() || c.size() > self.cfg.max_item() { return; }
        let mut s = lock(&self.st);
        if s.paused { s.sync.observe(v.counter); return; }
        let r = s.sync.remote(v, c.hash());
        if r == Remote::Ignore { return; }
        let c = Arc::new(c);
        s.history.add(c.clone(), from);
        if r == Remote::Apply { (self.sink)(c); }
    }
    fn use_item(&self, id: u64) -> Res<()> {
        let mut s = lock(&self.st);
        let c = s.history.get(id).ok_or("that item is no longer in the history")?;
        s.history.add(c.clone(), &self.name);
        if !s.paused {
            let mut out = (*c).clone();
            self.filter(&mut out);
            if !out.is_empty() { if let Some(v) = s.sync.local(out.hash(), true) { self.net().broadcast(v, &out); } }
        }
        (self.sink)(c);
        Ok(())
    }
    pub fn note(&self, n: &str) { let mut v = lock(&self.notes); if !v.iter().any(|x| x == n) { v.push(n.into()); } }
    pub fn clock(&self) -> u64 { lock(&self.st).sync.clock() }
    pub fn observe(&self, c: u64) { lock(&self.st).sync.observe(c); }
    pub fn paused(&self) -> bool { lock(&self.st).paused }
    pub fn set_paused(&self, p: bool) { lock(&self.st).paused = p; }
    pub fn clear(&self) { lock(&self.st).history.clear(); }

    pub fn handle(&self, r: Req) -> Resp {
        let ok = |r: Res<Resp>| r.unwrap_or_else(|e| Resp::Err(e.to_string()));
        match r {
            Req::List(q) => Resp::Rows(lock(&self.st).history.rows(&q)),
            Req::Use { id, paste } => ok(self.use_item(id).map(|_| {
                if paste && self.cfg.popup.auto_paste != "off" { crate::platform::paste_soon(); }
                Resp::Ok
            })),
            Req::Pin(i) => { lock(&self.st).history.toggle_pin(i); Resp::Ok }
            Req::Delete(i) => { lock(&self.st).history.delete(i); Resp::Ok }
            Req::Clear => { self.clear(); Resp::Ok }
            Req::Pause(p) => { self.set_paused(p); Resp::Ok }
            Req::Status => {
                let (paused, items) = { let s = lock(&self.st); (s.paused, s.history.len()) };
                Resp::Status(Status { name: self.name.clone(), paused, items, port: self.net().port, devices: self.net().device_status(), code: self.net().code(), notes: lock(&self.notes).clone() })
            }
            Req::PairShow => Resp::Code(self.net().show_code()),
            Req::PairEnter { code, address } => ok(self.net().enter_code(&code, &address).map(Resp::Paired)),
            Req::Remove(n) => ok(self.net().remove(&n).map(|_| Resp::Ok)),
            Req::Quit => { thread::spawn(|| { thread::sleep(Duration::from_millis(150)); std::process::exit(0) }); Resp::Ok }
        }
    }

    /// Local commands use loopback TCP, encrypted and authenticated with a token only this user can read.
    pub fn serve_local(self: &Arc<Self>) -> Res<()> {
        let l = TcpListener::bind("127.0.0.1:0")?;
        let mut token = [0u8; 32];
        getrandom::fill(&mut token).map_err(|e| e.to_string())?;
        write_private(&self.paths.data.join("ipc"), format!("{}\n{}\n", l.local_addr()?.port(), hex(&token)).as_bytes())?;
        let a = self.clone();
        thread::spawn(move || for s in l.incoming().flatten() {
            let a = a.clone();
            thread::spawn(move || -> Res<()> {
                let (mut r, mut w, _) = chan::open(s, Auth::Local { psk: &token, init: false })?;
                let q = r.recv(1 << 16)?;
                w.send(&a.handle(q))
            });
        });
        Ok(())
    }
}

pub fn call(data: &Path, req: &Req) -> Res<Resp> {
    let s = std::fs::read_to_string(data.join("ipc")).map_err(|_| "rclipboard is not running")?;
    let mut l = s.lines();
    let port: u16 = l.next().unwrap_or("").parse()?;
    let token: [u8; 32] = l.next().and_then(unhex).and_then(|t| t.try_into().ok()).ok_or("damaged ipc file")?;
    let s = TcpStream::connect(("127.0.0.1", port)).map_err(|_| "rclipboard is not running")?;
    let (mut r, mut w, _) = chan::open(s, Auth::Local { psk: &token, init: true }).map_err(|_| "rclipboard is not running")?;
    r.set_timeout(Duration::from_secs(60))?;
    w.send(req)?;
    match r.recv(16 << 20)? { Resp::Err(e) => Err(e.into()), x => Ok(x) }
}

pub fn encode_clip(v: Version, c: &Content) -> Vec<u8> { postcard::to_stdvec(&PeerMsg::Clip(v, c.clone())).expect("clip encodes") }
