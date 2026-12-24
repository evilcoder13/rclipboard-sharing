//! Clipboard content, sync ordering and history. No OS or network code.
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Instant};

pub type Id = [u8; 16];

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() { return None; }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Content {
    pub text: Option<String>,
    pub html: Option<String>,
    pub png: Option<Vec<u8>>,
}

impl Content {
    pub fn size(&self) -> usize {
        self.text.as_ref().map_or(0, |t| t.len()) + self.html.as_ref().map_or(0, |t| t.len()) + self.png.as_ref().map_or(0, |t| t.len())
    }
    pub fn is_empty(&self) -> bool { self.size() == 0 }
    /// Text identifies a copy when present, because apps may rewrite the HTML around it.
    pub fn hash(&self) -> [u8; 32] {
        let (tag, body): (&[u8], &[u8]) = match self {
            Content { text: Some(t), .. } if !t.is_empty() => (b"t", t.as_bytes()),
            Content { html: Some(h), .. } => (b"h", h.as_bytes()),
            Content { png: Some(p), .. } => (b"p", p),
            _ => (b"-", b""),
        };
        *blake3::Hasher::new().update(tag).update(body).finalize().as_bytes()
    }
    pub fn preview(&self) -> String {
        if let Some(t) = self.text.as_ref().or(self.html.as_ref()).filter(|t| !t.is_empty()) {
            let head: String = t.chars().take(600).collect();
            return head.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
        }
        match self.png.as_deref() {
            Some(p) if p.len() > 24 => {
                let n = |i: usize| u32::from_be_bytes(p[i..i + 4].try_into().unwrap());
                format!("[image] {} × {}", n(16), n(20))
            }
            _ => "[empty]".into(),
        }
    }
}

/// Higher wins. The device id breaks ties, so every computer picks the same clip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Version { pub counter: u64, pub device: Id }

#[derive(Debug, PartialEq)]
pub enum Remote { Apply, HistoryOnly, Ignore }

pub struct Sync {
    me: Id,
    /// Highest counter seen anywhere, including clips that were not applied.
    clock: u64,
    current: Version,
    hash: Option<[u8; 32]>,
}

impl Sync {
    pub fn new(me: Id) -> Self { Sync { me, clock: 0, current: Version::default(), hash: None } }
    /// Returns the version to send, or None if this is what the clipboard already held.
    pub fn local(&mut self, hash: [u8; 32], force: bool) -> Option<Version> {
        if !force && self.hash == Some(hash) { return None; }
        self.clock = self.clock.saturating_add(1);
        self.current = Version { counter: self.clock, device: self.me };
        self.hash = Some(hash);
        Some(self.current)
    }
    pub fn clock(&self) -> u64 { self.clock }
    /// Catch up after being offline, paused or restarted; otherwise our next copy would look old.
    /// The bound stops a faulty paired device from exhausting the counter.
    pub fn observe(&mut self, counter: u64) -> bool {
        let sane = counter <= self.clock.saturating_add(1 << 40);
        if sane { self.clock = self.clock.max(counter); }
        sane
    }
    pub fn remote(&mut self, v: Version, hash: [u8; 32]) -> Remote {
        if v == self.current || v.device == self.me || !self.observe(v.counter) { return Remote::Ignore; }
        if v < self.current { return Remote::HistoryOnly; }
        self.current = v;
        self.hash = Some(hash);
        Remote::Apply
    }
}

pub struct Entry {
    pub id: u64,
    pub content: Arc<Content>,
    pub hash: [u8; 32],
    pub device: String,
    pub at: Instant,
    pub pinned: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Row { pub id: u64, pub preview: String, pub device: String, pub age_secs: u64, pub pinned: bool }

/// Newest first.
pub struct History { items: Vec<Entry>, next: u64, max_items: usize, max_bytes: usize }

impl History {
    pub fn new(max_items: usize, max_bytes: usize) -> Self {
        History { items: vec![], next: 1, max_items: max_items.clamp(1, 1000), max_bytes }
    }
    fn bytes(&self) -> usize { self.items.iter().map(|e| e.content.size()).sum() }
    pub fn add(&mut self, content: Arc<Content>, device: &str) {
        let hash = content.hash();
        if let Some(i) = self.items.iter().position(|e| e.hash == hash) {
            let mut e = self.items.remove(i);
            e.at = Instant::now();
            e.device = device.into();
            self.items.insert(0, e);
            return;
        }
        let pinned: usize = self.items.iter().filter(|e| e.pinned).map(|e| e.content.size()).sum();
        if pinned + content.size() > self.max_bytes { return; }
        self.items.insert(0, Entry { id: self.next, content, hash, device: device.into(), at: Instant::now(), pinned: false });
        self.next += 1;
        self.trim();
    }
    fn trim(&mut self) {
        while self.items.iter().filter(|e| !e.pinned).count() > self.max_items || self.bytes() > self.max_bytes {
            match self.items.iter().rposition(|e| !e.pinned) { Some(i) => self.items.remove(i), None => break };
        }
    }
    pub fn get(&self, id: u64) -> Option<Arc<Content>> { self.items.iter().find(|e| e.id == id).map(|e| e.content.clone()) }
    pub fn toggle_pin(&mut self, id: u64) {
        if let Some(e) = self.items.iter_mut().find(|e| e.id == id) { e.pinned = !e.pinned; }
        self.trim();
    }
    pub fn delete(&mut self, id: u64) { self.items.retain(|e| e.id != id); }
    pub fn clear(&mut self) { self.items.clear(); }
    pub fn len(&self) -> usize { self.items.len() }
    pub fn rows(&self, query: &str) -> Vec<Row> {
        let q = query.to_lowercase();
        self.items.iter()
            .filter(|e| q.is_empty() || e.content.text.as_deref().unwrap_or("").to_lowercase().contains(&q) || e.content.preview().to_lowercase().contains(&q))
            .map(|e| Row { id: e.id, preview: e.content.preview(), device: e.device.clone(), age_secs: e.at.elapsed().as_secs(), pinned: e.pinned })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(s: &str) -> Arc<Content> { Arc::new(Content { text: Some(s.into()), ..Default::default() }) }

    #[test]
    fn simultaneous_copies_converge() {
        let (mut a, mut b) = (Sync::new([1; 16]), Sync::new([2; 16]));
        let (ha, hb) = (t("a").hash(), t("b").hash());
        let (va, vb) = (a.local(ha, false).unwrap(), b.local(hb, false).unwrap());
        assert_eq!(a.remote(vb, hb), Remote::Apply);
        assert_eq!(b.remote(va, ha), Remote::HistoryOnly);
        assert_eq!(a.current, b.current);
        assert_eq!(a.local(hb, false), None, "echo must not be sent back");
        assert_eq!(a.remote(vb, hb), Remote::Ignore, "duplicate");
    }
    #[test]
    fn absurd_counter_is_ignored() {
        let mut a = Sync::new([1; 16]);
        assert_eq!(a.remote(Version { counter: u64::MAX, device: [9; 16] }, [0; 32]), Remote::Ignore);
        assert!(a.local([1; 32], false).is_some());
    }
    #[test]
    fn restarted_computer_catches_up() {
        let (mut old, mut fresh) = (Sync::new([9; 16]), Sync::new([1; 16]));
        for i in 0..5 { old.local([i; 32], false); }
        fresh.observe(old.clock());
        let v = fresh.local([7; 32], false).unwrap();
        assert_eq!(old.remote(v, [7; 32]), Remote::Apply);
    }
    #[test]
    fn history_limits_pins_and_dedupe() {
        let mut h = History::new(3, 1000);
        h.add(t("keep"), "x");
        let id = h.rows("")[0].id;
        h.toggle_pin(id);
        for i in 0..6 { h.add(t(&format!("n{i}")), "x"); }
        assert_eq!(h.rows("").iter().map(|r| r.preview.as_str()).collect::<Vec<_>>(), ["n5", "n4", "n3", "keep"]);
        h.add(t("n3"), "x");
        assert_eq!(h.rows("")[0].preview, "n3");
        assert_eq!(h.len(), 4);
        h.add(t(&"z".repeat(995)), "x");
        assert_eq!(h.len(), 2, "byte cap evicts everything unpinned");
        h.add(t(&"y".repeat(999)), "x");
        assert_eq!(h.len(), 2, "an item that cannot fit beside pins is not stored");
        assert_eq!(h.rows("KEEP").len(), 1);
    }
    #[test]
    fn preview_keeps_vietnamese() {
        assert_eq!(t("Tiếng\n  Việt 👩‍💻").preview(), "Tiếng Việt 👩‍💻");
        assert_eq!(unhex(&hex(&[0, 255, 16])).unwrap(), [0, 255, 16]);
        assert!(unhex("ớ1").is_none());
    }
}
