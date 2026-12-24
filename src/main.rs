#![cfg_attr(windows, windows_subsystem = "windows")]
mod agent;
mod chan;
mod config;
mod core;
mod net;
mod platform;
mod popup;
mod setup;

use agent::{call, Agent, Req, Resp, Status};
use chan::Res;
use std::io::Write;

const HELP: &str = "rclipboard - shared clipboard and history

  rclipboard                              start in the background of this session
  rclipboard popup [--devices]            open history, or computers and setup
  rclipboard pair                         show a pairing code
  rclipboard pair CODE [--address HOST]   enter a code from another computer
  rclipboard devices [remove NAME]        list or remove paired computers
  rclipboard pause | resume | status | quit
  rclipboard setup [--yes | --undo]       start at login and history shortcut
  rclipboard --version";

fn main() {
    // A windowed Windows program has no console; borrow the one it was started from.
    #[cfg(windows)]
    unsafe { windows_sys::Win32::System::Console::AttachConsole(u32::MAX) };
    if let Err(e) = run() { eprintln!("rclipboard: {e}"); std::process::exit(1); }
}

fn run() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let paths = config::Paths::find()?;
    let data = paths.data.clone();
    match a.as_slice() {
        [] => start(paths),
        ["popup"] => popup::run(paths.clone(), paths.load()?.hotkey.open_history, false),
        ["popup", "--devices"] => popup::run(paths.clone(), paths.load()?.hotkey.open_history, true),
        ["pair"] => {
            let Resp::Code(c) = call(&data, &Req::PairShow)? else { return Err("unexpected reply".into()) };
            println!("Code: {c}\nOn the other computer run: rclipboard pair {c}\nIt works once and expires in 2 minutes.");
            Ok(())
        }
        ["pair", code] => pair(&data, code, ""),
        ["pair", code, "--address", host] => pair(&data, code, host),
        ["devices"] => { for (n, on) in status(&data)?.devices { println!("{n}\t{}", if on { "connected" } else { "offline" }); } Ok(()) }
        ["devices", "remove", n] => { call(&data, &Req::Remove(n.to_string()))?; println!("Removed {n}. Remove this computer there too."); Ok(()) }
        ["pause"] => call(&data, &Req::Pause(true)).map(|_| ()),
        ["resume"] => call(&data, &Req::Pause(false)).map(|_| ()),
        ["quit"] => call(&data, &Req::Quit).map(|_| ()),
        ["status"] => {
            let s = status(&data)?;
            println!("{} on port {}, {}, {} items in history", s.name, s.port, if s.paused { "paused" } else { "sharing" }, s.items);
            for (n, on) in s.devices { println!("  {n}: {}", if on { "connected" } else { "offline" }); }
            for n in s.notes { println!("  note: {n}"); }
            Ok(())
        }
        ["setup"] | ["setup", "--yes"] => {
            println!("rclipboard will change:");
            for l in setup::plan() { println!("  - {l}"); }
            if a.len() == 1 {
                print!("Continue? [y/N] ");
                std::io::stdout().flush()?;
                let mut s = String::new();
                std::io::stdin().read_line(&mut s)?;
                if !s.trim().eq_ignore_ascii_case("y") { println!("Nothing changed."); return Ok(()); }
            }
            println!("{}", setup::apply(&paths, &paths.load()?.hotkey.open_history)?);
            Ok(())
        }
        ["setup", "--undo"] => { println!("{}", setup::undo(&paths)?); Ok(()) }
        ["--version"] => { println!("rclipboard {}", env!("CARGO_PKG_VERSION")); Ok(()) }
        ["help" | "--help" | "-h"] => { println!("{HELP}"); Ok(()) }
        _ => Err(format!("unknown command\n\n{HELP}").into()),
    }
}

fn status(d: &std::path::Path) -> Res<Status> { match call(d, &Req::Status)? { Resp::Status(s) => Ok(s), _ => Err("unexpected reply".into()) } }
fn pair(d: &std::path::Path, code: &str, address: &str) -> Res<()> {
    match call(d, &Req::PairEnter { code: code.into(), address: address.into() })? { Resp::Paired(n) => { println!("Paired with {n}."); Ok(()) } _ => Err("unexpected reply".into()) }
}

fn start(paths: config::Paths) -> Res<()> {
    if call(&paths.data, &Req::Status).is_ok() {
        // Started twice, e.g. by double-clicking: show the window instead of a second agent.
        return popup::run(paths.clone(), paths.load()?.hotkey.open_history, true);
    }
    let cfg = paths.load()?;
    let me = config::Identity::load(&paths)?;
    let first_run = !paths.data.join("devices.toml").exists() && !setup::applied(&paths);
    let (sink, watcher) = platform::clipboard(cfg.max_item())?;
    let agent = Agent::new(cfg, paths, me.id, sink);
    net::Net::start(&agent, me)?;
    agent.serve_local()?;
    watcher.start(agent.clone());
    if first_run && std::env::var_os("RCLIPBOARD_HOME").is_none() { platform::open_popup(true); }
    platform::run_ui(agent)
}
