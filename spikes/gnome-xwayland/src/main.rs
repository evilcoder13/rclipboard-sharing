//! Throwaway M0 test: a never-mapped X11 client that watches or owns CLIPBOARD.
//!   watch                      print "GOT <mime> <len> <sha256>" for every change
//!   own <mime> <file> <chunk>  own the clipboard, sending items above <chunk> bytes via INCR
use sha2::{Digest, Sha256};
use std::{collections::HashMap, error::Error};
use x11rb::{
    connection::Connection,
    protocol::{xfixes::{self, ConnectionExt as _}, xproto::*, Event},
    wrapper::ConnectionExt as _,
    CURRENT_TIME,
};
type Res<T> = Result<T, Box<dyn Error>>;

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().collect();
    let (c, screen) = x11rb::connect(None)?;
    let s = &c.setup().roots[screen];
    let win = c.generate_id()?;
    c.create_window(0, win, s.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
    match args.get(1).map(String::as_str) {
        Some("watch") => watch(&c, win),
        Some("own") => own(&c, win, &args[2], std::fs::read(&args[3])?, args[4].parse()?),
        _ => Err("usage: watch | own <mime> <file> <chunk>".into()),
    }
}

fn atom(c: &impl Connection, n: &str) -> Res<Atom> {
    Ok(c.intern_atom(false, n.as_bytes())?.reply()?.atom)
}

/// Request one target and return its bytes, following INCR if used.
fn fetch(c: &impl Connection, win: Window, target: Atom) -> Res<Option<Vec<u8>>> {
    let (clip, prop, incr) = (atom(c, "CLIPBOARD")?, atom(c, "SPIKE")?, atom(c, "INCR")?);
    c.convert_selection(win, clip, target, prop, CURRENT_TIME)?;
    c.flush()?;
    loop {
        if let Event::SelectionNotify(e) = c.wait_for_event()? {
            if e.property == x11rb::NONE { return Ok(None); }
            break;
        }
    }
    let r = c.get_property(true, win, prop, AtomEnum::ANY, 0, u32::MAX / 4)?.reply()?;
    if r.type_ != incr { return Ok(Some(r.value)); }
    let mut out = Vec::new();
    loop {
        match c.wait_for_event()? {
            Event::PropertyNotify(e) if e.atom == prop && e.state == Property::NEW_VALUE => {
                let r = c.get_property(true, win, prop, AtomEnum::ANY, 0, u32::MAX / 4)?.reply()?;
                if r.value.is_empty() { return Ok(Some(out)); }
                out.extend(r.value);
            }
            _ => {}
        }
    }
}

fn watch(c: &impl Connection, win: Window) -> Res<()> {
    c.xfixes_query_version(5, 0)?.reply()?;
    let clip = atom(c, "CLIPBOARD")?;
    c.xfixes_select_selection_input(win, clip, xfixes::SelectionEventMask::SET_SELECTION_OWNER)?;
    c.flush()?;
    println!("READY");
    loop {
        if let Event::XfixesSelectionNotify(e) = c.wait_for_event()? {
            if e.owner == x11rb::NONE { println!("EMPTY"); continue; }
            let raw = fetch(c, win, atom(c, "TARGETS")?)?.unwrap_or_default();
            let have: Vec<u32> = raw.chunks_exact(4).map(|b| u32::from_ne_bytes(b.try_into().unwrap())).collect();
            for m in ["image/png", "text/html", "text/uri-list", "UTF8_STRING"] {
                let a = atom(c, m)?;
                if have.contains(&a) {
                    match fetch(c, win, a)? {
                        Some(d) => println!("GOT {m} {} {:x}", d.len(), Sha256::digest(&d)),
                        None => println!("REFUSED {m}"),
                    }
                    break;
                }
            }
        }
    }
}

fn own(c: &impl Connection, win: Window, mime: &str, data: Vec<u8>, chunk: usize) -> Res<()> {
    let (clip, targets, incr) = (atom(c, "CLIPBOARD")?, atom(c, "TARGETS")?, atom(c, "INCR")?);
    let mut offer = vec![atom(c, mime)?];
    if mime.starts_with("text/plain") { offer.push(atom(c, "UTF8_STRING")?); }
    if chunk + 64 > c.maximum_request_bytes() { return Err("chunk exceeds X request limit".into()); }
    c.set_selection_owner(win, clip, CURRENT_TIME)?;
    c.flush()?;
    println!("OWNED");
    let mut active: HashMap<(Window, Atom), (Atom, usize)> = HashMap::new();
    loop {
        match c.wait_for_event()? {
            Event::SelectionRequest(e) => {
                let mut prop = e.property;
                if e.target == targets {
                    let mut l = vec![targets];
                    l.extend(&offer);
                    c.change_property32(PropMode::REPLACE, e.requestor, prop, AtomEnum::ATOM, &l)?;
                } else if offer.contains(&e.target) {
                    if data.len() > chunk {
                        c.change_window_attributes(e.requestor,
                            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
                        c.change_property32(PropMode::REPLACE, e.requestor, prop, incr, &[data.len() as u32])?;
                        active.insert((e.requestor, prop), (e.target, 0));
                    } else {
                        c.change_property8(PropMode::REPLACE, e.requestor, prop, e.target, &data)?;
                    }
                } else { prop = x11rb::NONE; }
                c.send_event(false, e.requestor, EventMask::NO_EVENT, SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: e.time,
                    requestor: e.requestor, selection: e.selection, target: e.target, property: prop })?;
            }
            Event::PropertyNotify(e) if e.state == Property::DELETE => {
                if let Some((ty, pos)) = active.get_mut(&(e.window, e.atom)) {
                    let end = (*pos + chunk).min(data.len());
                    c.change_property8(PropMode::REPLACE, e.window, e.atom, *ty, &data[*pos..end])?;
                    if *pos == end { active.remove(&(e.window, e.atom)); } else { *pos = end; }
                }
            }
            _ => {}
        }
        c.flush()?;
    }
}
