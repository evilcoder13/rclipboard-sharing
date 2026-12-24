//! Discovery, pairing and connections between computers.
use crate::{agent::{encode_clip, lock, Agent}, chan::{self, Auth, Reader, Res, Writer}, config::*, core::*};
use serde::{Deserialize, Serialize};
use spake2::{Ed25519Group, Identity as SpakeId, Password, Spake2};
use std::{collections::{HashMap, HashSet}, io::{Read, Write}, net::*, sync::{atomic::{AtomicU64, AtomicUsize, Ordering}, mpsc, Arc, Mutex}, thread, time::{Duration, Instant}};

const VERSION: u32 = 1;
const SERVICE: &str = "_rclipboard._tcp.local.";
const CODE_SECS: u64 = 120;

#[derive(Serialize, Deserialize)]
pub enum PeerMsg { Hello(Hello), Clip(Version, Content), Ping(u64) }
#[derive(Serialize, Deserialize, Clone)]
pub struct Hello { version: u32, name: String, port: u16, max_item: u64, clock: u64 }

struct Conn { serial: u64, preferred: bool, tx: mpsc::Sender<Arc<Vec<u8>>>, sock: TcpStream, max_item: usize }
struct Pairing { code: String, until: Instant, tries: u8 }

pub struct Net {
    pub port: u16,
    me: Identity,
    hello: Hello,
    agent: Arc<Agent>,
    devices: Mutex<Vec<Device>>,
    conns: Mutex<HashMap<Id, Conn>>,
    found: Mutex<HashMap<Id, Vec<SocketAddr>>>,
    pairing: Mutex<Option<Pairing>>,
    serial: AtomicU64,
    guests: AtomicUsize,
}

fn dial(a: &SocketAddr) -> Res<TcpStream> { Ok(TcpStream::connect_timeout(a, Duration::from_millis(1500))?) }

fn resolve(a: &str, default_port: u16) -> Vec<SocketAddr> {
    let a = a.trim();
    if a.is_empty() { return vec![]; }
    a.to_socket_addrs().or_else(|_| (a, default_port).to_socket_addrs()).map(|i| i.collect()).unwrap_or_default()
}

impl Net {
    pub fn start(agent: &Arc<Agent>, me: Identity) -> Res<Arc<Net>> {
        let cfg = &agent.cfg;
        let l = TcpListener::bind(("0.0.0.0", cfg.network.port)).map_err(|e| format!("cannot listen on port {}: {e}", cfg.network.port))?;
        let port = l.local_addr()?.port();
        let net = Arc::new(Net {
            port, me, agent: agent.clone(),
            hello: Hello { version: VERSION, name: cfg.name(), port, max_item: cfg.max_item() as u64, clock: 0 },
            devices: Mutex::new(load_devices(&agent.paths)?),
            conns: Mutex::default(), found: Mutex::default(), pairing: Mutex::default(),
            serial: AtomicU64::new(1), guests: AtomicUsize::new(0),
        });
        let _ = agent.net.set(net.clone());
        let n = net.clone();
        thread::spawn(move || for s in l.incoming().flatten() {
            // Bound how many strangers can hold a connection open at once.
            if n.guests.fetch_add(1, Ordering::SeqCst) >= 32 { n.guests.fetch_sub(1, Ordering::SeqCst); continue; }
            let n = n.clone();
            thread::spawn(move || { let _ = n.accept(s); });
        });
        let n = net.clone();
        thread::spawn(move || loop { n.dial_all(); thread::sleep(Duration::from_secs(3)); });
        if cfg.network.discovery {
            if let Err(e) = net.discover() { agent.note(&format!("Automatic discovery is unavailable ({e}). Use an address instead.")); }
        }
        Ok(net)
    }

    fn discover(self: &Arc<Self>) -> Res<()> {
        let d = mdns_sd::ServiceDaemon::new()?;
        let id = hex(&self.me.id);
        let info = mdns_sd::ServiceInfo::new(SERVICE, &id, &format!("{id}.local."), "", self.port, &[("v", "1")][..])?.enable_addr_auto();
        d.register(info)?;
        let rx = d.browse(SERVICE)?;
        let n = self.clone();
        thread::spawn(move || {
            let _keep = d;
            while let Ok(e) = rx.recv() {
                if let mdns_sd::ServiceEvent::ServiceResolved(s) = e {
                    let id: Option<Id> = s.get_fullname().split('.').next().and_then(unhex).and_then(|v| v.try_into().ok());
                    if let Some(id) = id.filter(|i| *i != n.me.id) {
                        let mut f = lock(&n.found);
                        if f.len() < 256 || f.contains_key(&id) {
                            f.insert(id, s.get_addresses_v4().into_iter().take(8).map(|a| SocketAddr::from((a, s.get_port()))).collect());
                        }
                    }
                }
            }
        });
        Ok(())
    }

    // ---- connections between paired computers ----

    fn accept(self: Arc<Self>, mut s: TcpStream) -> Res<()> {
        let r = (|| {
            s.set_read_timeout(Some(Duration::from_secs(6)))?;
            s.set_write_timeout(Some(Duration::from_secs(6)))?;
            let mut kind = [0];
            s.read_exact(&mut kind)?;
            match &kind {
                b"S" => {
                    let sock = s.try_clone()?;
                    let (r, w, key) = chan::open(s, Auth::IkResp { key: &self.me.private })?;
                    let id = id_of(&key.ok_or("no key")?);
                    if !lock(&self.devices).iter().any(|d| d.id() == id) { return Err("not paired".into()); }
                    Ok(Some((sock, r, w, id)))
                }
                b"P" => self.answer_pairing(s).map(|_| None),
                _ => Err("unknown request".into()),
            }
        })();
        self.guests.fetch_sub(1, Ordering::SeqCst);
        let r: Res<Option<(TcpStream, Reader, Writer, Id)>> = r;
        if let Some((sock, r, w, id)) = r? { self.session(sock, r, w, id, false)?; }
        Ok(())
    }

    fn dial_all(self: &Arc<Self>) {
        let devices = lock(&self.devices).clone();
        thread::scope(|sc| for d in devices {
            let id = d.id();
            if lock(&self.conns).contains_key(&id) { continue; }
            sc.spawn(move || {
                let mut c = lock(&self.found).get(&id).cloned().unwrap_or_default();
                c.extend(resolve(&d.address, self.port));
                for a in &self.agent.cfg.network.addresses { c.extend(resolve(a, 47821)); }
                let mut seen = HashSet::new();
                for a in c.into_iter().filter(|a| seen.insert(*a)) {
                    let r: Res<_> = (|| {
                        let mut s = dial(&a)?;
                        s.write_all(b"S")?;
                        let sock = s.try_clone()?;
                        let (r, w, _) = chan::open(s, Auth::IkInit { key: &self.me.private, peer: &d.public() })?;
                        Ok((sock, r, w))
                    })();
                    if let Ok((sock, r, w)) = r {
                        let n = self.clone();
                        thread::spawn(move || { let _ = n.session(sock, r, w, id, true); });
                        return;
                    }
                }
            });
        });
    }

    fn greeting(&self) -> PeerMsg { PeerMsg::Hello(Hello { clock: self.agent.clock(), ..self.hello.clone() }) }

    fn session(self: &Arc<Self>, sock: TcpStream, mut r: Reader, mut w: Writer, id: Id, dialed: bool) -> Res<()> {
        w.send(&self.greeting())?;
        let PeerMsg::Hello(h) = r.recv(4096)? else { return Err("expected hello".into()) };
        if h.version != VERSION {
            self.agent.note("A paired computer runs an incompatible rclipboard version. Update both.");
            return Err("version".into());
        }
        self.agent.observe(h.clock);
        let ip = sock.peer_addr()?.ip();
        // Both sides may dial at once. Keep the one started by the smaller id, so both agree.
        let preferred = dialed == (self.me.id < id);
        let serial = self.serial.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel::<Arc<Vec<u8>>>();
        let name = {
            let mut ds = lock(&self.devices);
            let Some(d) = ds.iter_mut().find(|d| d.id() == id) else { return Err("removed".into()) };
            let addr = SocketAddr::new(ip, h.port).to_string();
            if d.address != addr { d.address = addr; let _ = save_devices(&self.agent.paths, &ds); }
            let mut c = lock(&self.conns);
            if c.get(&id).is_some_and(|o| o.preferred && !preferred) { return Err("duplicate".into()); }
            if let Some(o) = c.insert(id, Conn { serial, preferred, tx, sock: sock.try_clone()?, max_item: h.max_item as usize }) { let _ = o.sock.shutdown(Shutdown::Both); }
            ds.iter().find(|d| d.id() == id).map(|d| d.name.clone()).unwrap_or_default()
        };
        let ws = sock.try_clone()?;
        let agent = self.agent.clone();
        thread::spawn(move || {
            loop {
                let ok = match rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(m) => w.send_raw(&m),
                    Err(mpsc::RecvTimeoutError::Timeout) => w.send(&PeerMsg::Ping(agent.clock())),
                    Err(_) => break,
                };
                if ok.is_err() { break; }
            }
            let _ = ws.shutdown(Shutdown::Both);
        });
        let out: Res<()> = (|| {
            r.set_timeout(Duration::from_secs(20))?;
            loop {
                match r.recv(self.agent.cfg.max_item() + 4096)? {
                    // A device may only speak for itself; clips are never forwarded.
                    PeerMsg::Clip(v, c) if v.device == id => self.agent.remote_copy(v, c, &name),
                    PeerMsg::Ping(clock) => self.agent.observe(clock),
                    _ => {}
                }
            }
        })();
        let mut c = lock(&self.conns);
        if c.get(&id).is_some_and(|x| x.serial == serial) { c.remove(&id); }
        let _ = sock.shutdown(Shutdown::Both);
        out
    }

    pub fn broadcast(&self, v: Version, c: &Content) {
        let conns = lock(&self.conns);
        if conns.is_empty() { return; }
        let m = Arc::new(encode_clip(v, c));
        for x in conns.values().filter(|x| c.size() <= x.max_item) { let _ = x.tx.send(m.clone()); }
    }

    // ---- pairing ----

    pub fn show_code(&self) -> String {
        let mut n = [0u8; 8];
        getrandom::fill(&mut n).expect("system random numbers");
        let code = format!("{:06}", u64::from_le_bytes(n) % 1_000_000);
        *lock(&self.pairing) = Some(Pairing { code: code.clone(), until: Instant::now() + Duration::from_secs(CODE_SECS), tries: 3 });
        code
    }
    pub fn code(&self) -> Option<(String, u64)> {
        lock(&self.pairing).as_ref().filter(|p| p.until > Instant::now()).map(|p| (p.code.clone(), (p.until - Instant::now()).as_secs()))
    }

    fn answer_pairing(self: &Arc<Self>, mut s: TcpStream) -> Res<()> {
        // Count the attempt before replying, so parallel guesses cannot exceed the limit.
        let code = {
            let mut p = lock(&self.pairing);
            match p.as_mut() {
                Some(x) if x.until > Instant::now() && x.tries > 0 => { x.tries -= 1; x.code.clone() }
                _ => { *p = None; drop(p); s.write_all(&[0])?; return Ok(()); }
            }
        };
        s.write_all(&[1])?;
        let theirs = chan::read_frame(&mut s)?;
        let (st, mine) = Spake2::<Ed25519Group>::start_b(&Password::new(code.as_bytes()), &SpakeId::new(b"rclipboard enter"), &SpakeId::new(b"rclipboard show"));
        chan::write_frame(&mut s, &mine)?;
        self.finish_pairing(s, st, &theirs, Some(&code)).map(|_| ())
    }

    pub fn enter_code(self: &Arc<Self>, code: &str, address: &str) -> Res<String> {
        let code: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
        if code.len() != 6 { return Err("the code has 6 digits".into()); }
        let targets: Vec<SocketAddr> = if address.trim().is_empty() {
            lock(&self.found).values().flatten().copied().collect()
        } else {
            resolve(address, 47821)
        };
        if targets.is_empty() { return Err("no other computer found; enter its address (for example 192.168.1.20)".into()); }
        let (mut reached, mut wrong) = (false, false);
        let mut seen = HashSet::new();
        for a in targets.into_iter().filter(|a| seen.insert(*a)) {
            let Ok(mut s) = dial(&a) else { continue };
            let r: Res<Option<String>> = (|| {
                s.set_read_timeout(Some(Duration::from_secs(6)))?;
                s.write_all(b"P")?;
                let mut ready = [0];
                s.read_exact(&mut ready)?;
                reached = true;
                if ready[0] != 1 { return Ok(None); }
                wrong = true;
                let (st, mine) = Spake2::<Ed25519Group>::start_a(&Password::new(code.as_bytes()), &SpakeId::new(b"rclipboard enter"), &SpakeId::new(b"rclipboard show"));
                chan::write_frame(&mut s, &mine)?;
                let theirs = chan::read_frame(&mut s)?;
                self.finish_pairing(s, st, &theirs, None).map(Some)
            })();
            if let Ok(Some(n)) = r { return Ok(n); }
        }
        Err(if wrong { "that code was not accepted; show a new one and try again" }
            else if reached && !address.trim().is_empty() { "the other computer is not showing a code, or it expired" }
            else if reached { "none of the computers found is showing a code; show a new one, or enter that computer's address" }
            else { "could not reach the other computer; check the address and its firewall" }.into())
    }

    /// `shown` is the code this computer displayed, or None on the side that typed it.
    fn finish_pairing(self: &Arc<Self>, s: TcpStream, st: Spake2<Ed25519Group>, theirs: &[u8], shown: Option<&str>) -> Res<String> {
        let ip = s.peer_addr()?.ip();
        let secret = st.finish(theirs).map_err(|e| format!("pairing failed: {e:?}"))?;
        let psk = blake3::derive_key("rclipboard 2026 pairing v1", &secret);
        let (mut r, mut w, key) = chan::open(s, Auth::Pair { key: &self.me.private, psk: &psk, init: shown.is_none() })?;
        if let Some(code) = shown {
            // The handshake proved the other side knew the code. Use it up before replying,
            // so that two computers cannot both pair with the same code.
            lock(&self.pairing).take_if(|p| p.code == code).ok_or("this code was already used")?;
        }
        // Each side saves the other only after decrypting its message, which proves it knew the code.
        w.send(&self.greeting())?;
        let PeerMsg::Hello(h) = r.recv(4096)? else { return Err("expected hello".into()) };
        let key = key.ok_or("no key")?;
        if id_of(&key) == self.me.id { return Err("this is the same computer".into()); }
        let mut ds = lock(&self.devices);
        ds.retain(|d| d.public() != key);
        let base: String = h.name.chars().filter(|c| !c.is_control()).take(40).collect();
        let mut name = base.clone();
        for i in 2.. { if ds.iter().any(|d| d.name == name) { name = format!("{base}-{i}"); } else { break; } }
        ds.push(Device { name: name.clone(), key: hex(&key), address: SocketAddr::new(ip, h.port).to_string() });
        save_devices(&self.agent.paths, &ds)?;
        Ok(name)
    }

    pub fn remove(&self, name: &str) -> Res<()> {
        let mut ds = lock(&self.devices);
        let i = ds.iter().position(|d| d.name == name).ok_or("no paired computer has that name")?;
        let id = ds.remove(i).id();
        save_devices(&self.agent.paths, &ds)?;
        if let Some(c) = lock(&self.conns).remove(&id) { let _ = c.sock.shutdown(Shutdown::Both); }
        Ok(())
    }
    pub fn device_status(&self) -> Vec<(String, bool)> {
        let ds = lock(&self.devices);
        let c = lock(&self.conns);
        ds.iter().map(|d| (d.name.clone(), c.contains_key(&d.id()))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{call, Req, Resp};

    struct Pc { a: Arc<Agent>, n: Arc<Net>, clip: Arc<Mutex<Vec<Arc<Content>>>>, dir: std::path::PathBuf }
    impl Drop for Pc { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
    fn pc(tag: &str) -> Pc {
        let mut r = [0; 4];
        getrandom::fill(&mut r).unwrap();
        let dir = std::env::temp_dir().join(format!("rclip-test-{tag}-{}", hex(&r)));
        let paths = Paths { config: dir.join("c.toml"), data: dir.clone() };
        let mut cfg = Config::default();
        cfg.general.device_name = tag.into();
        cfg.network = Network { port: 0, discovery: false, addresses: vec![] };
        let me = Identity::load(&paths).unwrap();
        let clip: Arc<Mutex<Vec<Arc<Content>>>> = Arc::default();
        let c2 = clip.clone();
        let a = Agent::new(cfg, paths, me.id, Box::new(move |c| lock(&c2).push(c)));
        let n = Net::start(&a, me).unwrap();
        Pc { a, n, clip, dir }
    }
    fn until(f: impl Fn() -> bool) -> bool { for _ in 0..500 { if f() { return true; } thread::sleep(Duration::from_millis(20)); } false }
    fn pair(x: &Pc, y: &Pc) { y.n.enter_code(&x.n.show_code(), &format!("127.0.0.1:{}", x.n.port)).unwrap(); }
    fn online(x: &Pc, n: usize) -> bool { until(|| x.n.device_status().iter().filter(|d| d.1).count() == n) }
    fn text(s: &str) -> Content { Content { text: Some(s.into()), ..Default::default() } }
    fn last(p: &Pc) -> Option<String> { lock(&p.clip).last().and_then(|c| c.text.clone()) }

    #[test]
    fn three_computers_sync_without_loops() {
        let (a, b, c) = (pc("a"), pc("b"), pc("c"));
        pair(&a, &b); pair(&b, &c); pair(&a, &c);
        assert!(online(&a, 2) && online(&b, 2) && online(&c, 2));
        a.a.local_copy(text("Tiếng Việt 👩‍💻\r\n"));
        assert!(until(|| last(&b).is_some() && last(&c).is_some()));
        assert_eq!(last(&b).unwrap(), "Tiếng Việt 👩‍💻\r\n");
        // The OS reports our own write as a change; it must not travel back.
        b.a.local_copy(text("Tiếng Việt 👩‍💻\r\n")); c.a.local_copy(text("Tiếng Việt 👩‍💻\r\n"));
        thread::sleep(Duration::from_millis(400));
        assert_eq!((lock(&a.clip).len(), lock(&b.clip).len(), lock(&c.clip).len()), (0, 1, 1));
        let big = Content { png: Some((0..9_000_000u32).map(|i| i as u8).collect()), ..Default::default() };
        c.a.local_copy(big.clone());
        assert!(until(|| lock(&a.clip).last().is_some_and(|x| **x == big) && lock(&b.clip).last().is_some_and(|x| **x == big)));
        a.a.set_paused(true);
        a.a.local_copy(text("private")); b.a.local_copy(text("public"));
        assert!(until(|| last(&c).as_deref() == Some("public")));
        assert!(lock(&b.clip).iter().all(|x| x.text.as_deref() != Some("private")));
        assert_eq!(lock(&a.clip).len(), 1, "a paused computer receives nothing");
        b.n.remove("a").unwrap();
        a.a.set_paused(false);
        a.a.local_copy(text("after removal"));
        assert!(until(|| last(&c).as_deref() == Some("after removal")));
        thread::sleep(Duration::from_millis(3500));
        assert_ne!(last(&b).as_deref(), Some("after removal"));
        assert!(b.n.device_status().iter().all(|d| d.0 != "a"));
    }
    #[test]
    fn wrong_codes_are_limited() {
        let (a, b) = (pc("a"), pc("b"));
        let addr = format!("127.0.0.1:{}", a.n.port);
        assert!(b.n.enter_code("123456", &addr).is_err(), "no code shown");
        let good = a.n.show_code();
        let bad = if good == "000000" { "000001" } else { "000000" };
        for _ in 0..3 { assert!(b.n.enter_code(bad, &addr).is_err()); }
        assert!(b.n.enter_code(&good, &addr).is_err(), "locked after three failures");
        assert!(a.n.device_status().is_empty() && b.n.device_status().is_empty());
        let good = a.n.show_code();
        b.n.enter_code(&good, &addr).unwrap();
        assert!(b.n.enter_code(&good, &addr).is_err(), "codes work once");
        // Two computers racing with the same correct code: only one may win.
        let c = pc("c");
        for _ in 0..10 {
            let good = a.n.show_code();
            let wins = thread::scope(|s| {
                let t: Vec<_> = [&b, &c].map(|p| s.spawn(|| p.n.enter_code(&good, &addr).is_ok())).into_iter().collect();
                t.into_iter().map(|t| t.join().unwrap()).filter(|w| *w).count()
            });
            assert_eq!(wins, 1);
        }
    }
    #[test]
    fn strangers_get_nothing() {
        let (a, b) = (pc("a"), pc("b"));
        let addr: SocketAddr = format!("127.0.0.1:{}", a.n.port).parse().unwrap();
        // b knows a's key but a never paired with b.
        let key = std::fs::read_to_string(a.dir.join("device.key")).unwrap().lines().nth(1).unwrap().to_string();
        lock(&b.n.devices).push(Device { name: "a".into(), key, address: addr.to_string() });
        thread::sleep(Duration::from_millis(3500));
        a.a.local_copy(text("secret"));
        thread::sleep(Duration::from_millis(200));
        assert!(lock(&b.clip).is_empty() && a.n.device_status().is_empty());
        let mut s = dial(&addr).unwrap();
        s.write_all(b"S\xff\xffgarbage").unwrap();
        drop(s);
        assert!(until(|| a.n.guests.load(Ordering::SeqCst) == 0));
    }
    #[test]
    fn local_commands_need_the_token() {
        let a = pc("a");
        a.a.serve_local().unwrap();
        a.a.local_copy(text("one")); a.a.local_copy(text("two"));
        let Resp::Rows(r) = call(&a.dir, &Req::List("ONE".into())).unwrap() else { panic!() };
        assert_eq!(r.len(), 1);
        call(&a.dir, &Req::Use { id: r[0].id, paste: false }).unwrap();
        assert_eq!(last(&a).as_deref(), Some("one"));
        let f = std::fs::read_to_string(a.dir.join("ipc")).unwrap();
        std::fs::write(a.dir.join("ipc"), format!("{}\n{}\n", f.lines().next().unwrap(), "00".repeat(32))).unwrap();
        assert!(call(&a.dir, &Req::Status).is_err());
    }
}
