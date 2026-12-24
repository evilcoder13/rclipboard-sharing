//! Optional system changes: start at login and the history shortcut. Always reversible.
use crate::{chan::Res, config::{write_private, Paths}};
use serde::{Deserialize, Serialize};
use std::{fs, process::Command};

#[derive(Default, Serialize, Deserialize)]
struct Saved { #[serde(default)] tray_keys: Option<String>, #[serde(default)] custom_keys: bool, #[serde(default)] disabled_hotkeys: Option<String> }
fn file(p: &Paths) -> std::path::PathBuf { p.data.join("setup.toml") }
fn saved(p: &Paths) -> Option<Saved> { toml::from_str(&fs::read_to_string(file(p)).ok()?).ok() }
pub fn applied(p: &Paths) -> bool { file(p).exists() }

#[cfg(not(target_os = "macos"))]
fn run(cmd: &str, args: &[&str]) -> Res<String> {
    let mut c = Command::new(cmd);
    c.args(args);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    let o = c.output().map_err(|e| format!("{cmd}: {e}"))?;
    if !o.status.success() { return Err(format!("{cmd} failed: {}", String::from_utf8_lossy(&o.stderr).trim()).into()); }
    Ok(String::from_utf8_lossy(&o.stdout).trim().into())
}
fn exe() -> Res<String> { Ok(std::env::current_exe()?.to_str().ok_or("the executable path is not valid text")?.into()) }

#[cfg(target_os = "linux")]
mod os {
    use super::*;
    const TRAY: [&str; 2] = ["org.gnome.shell.keybindings", "toggle-message-tray"];
    const MEDIA: &str = "org.gnome.settings-daemon.plugins.media-keys";
    const PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/rclipboard/";
    fn gnome() -> bool { std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("GNOME")) }
    fn autostart() -> Res<std::path::PathBuf> {
        let c = std::env::var_os("XDG_CONFIG_HOME").map(Into::into).unwrap_or(std::path::PathBuf::from(std::env::var("HOME")?).join(".config"));
        Ok(c.join("autostart/rclipboard.desktop"))
    }
    /// gsettings prints string lists as ['a', 'b'] or @as [].
    pub fn parse(s: &str) -> Vec<String> { s.split('\'').skip(1).step_by(2).map(Into::into).collect() }
    pub fn show(v: &[String]) -> String { if v.is_empty() { "@as []".into() } else { format!("[{}]", v.iter().map(|x| format!("'{x}'")).collect::<Vec<_>>().join(", ")) } }

    pub fn plan() -> Vec<String> {
        let mut v = vec!["Start rclipboard when you log in".into()];
        if gnome() { v.push("Use Super+V for clipboard history; the GNOME message tray keeps Super+M".into()); }
        v
    }
    pub fn apply(s: &mut Saved, key: &str) -> Res<String> {
        let exe = exe()?;
        if exe.contains(['"', '\\', '`', '$', '\'', '%']) { return Err("move the executable to a path without quotes or special characters first".into()); }
        let a = autostart()?;
        fs::create_dir_all(a.parent().unwrap())?;
        fs::write(&a, format!("[Desktop Entry]\nType=Application\nName=rclipboard\nComment=Clipboard sharing and history\nExec=\"{exe}\"\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"))?;
        if !gnome() { return Ok(format!("Done. Add a desktop shortcut that runs: \"{exe}\" popup")); }
        let old = run("gsettings", &["get", TRAY[0], TRAY[1]])?;
        if key == "<Super>v" && parse(&old).iter().any(|k| k == key) {
            let keep: Vec<_> = parse(&old).into_iter().filter(|k| k != key).collect();
            run("gsettings", &["set", TRAY[0], TRAY[1], &show(&keep)])?;
            s.tray_keys.get_or_insert(old);
        }
        let at = format!("{MEDIA}.custom-keybinding:{PATH}");
        run("gsettings", &["set", &at, "name", "'rclipboard history'"])?;
        run("gsettings", &["set", &at, "command", &format!("'\"{exe}\" popup'")])?;
        run("gsettings", &["set", &at, "binding", &format!("'{key}'")])?;
        let mut l = parse(&run("gsettings", &["get", MEDIA, "custom-keybindings"])?);
        if !l.iter().any(|x| x == PATH) { l.push(PATH.into()); run("gsettings", &["set", MEDIA, "custom-keybindings", &show(&l)])?; }
        s.custom_keys = true;
        Ok(format!("Done. Press {key} to open history."))
    }
    pub fn undo(s: &Saved) -> Res<()> {
        if let Ok(a) = autostart() { let _ = fs::remove_file(a); }
        if s.custom_keys {
            let l: Vec<_> = parse(&run("gsettings", &["get", MEDIA, "custom-keybindings"])?).into_iter().filter(|x| x != PATH).collect();
            run("gsettings", &["set", MEDIA, "custom-keybindings", &show(&l)])?;
            run("gsettings", &["reset-recursively", &format!("{MEDIA}.custom-keybinding:{PATH}")])?;
        }
        if let Some(t) = &s.tray_keys { run("gsettings", &["set", TRAY[0], TRAY[1], t])?; }
        Ok(())
    }
    pub fn key(cfg: &str) -> String {
        if cfg == "auto" { return "<Super>v".into(); }
        let mut p: Vec<&str> = cfg.split('+').map(str::trim).collect();
        let k = p.pop().unwrap_or("v").to_lowercase();
        p.iter().map(|m| match m.to_lowercase().as_str() { "ctrl" | "control" => "<Control>", "alt" => "<Alt>", "shift" => "<Shift>", _ => "<Super>" }).collect::<String>() + &k
    }
}

#[cfg(windows)]
mod os {
    use super::*;
    const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const ADV: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    /// The shortcut needs no system change: Win+V stays with Windows clipboard history.
    pub fn plan() -> Vec<String> { vec!["Start rclipboard when you sign in".into()] }
    pub fn apply(_: &mut Saved, _: &str) -> Res<String> {
        run("reg", &["add", RUN, "/v", "rclipboard", "/t", "REG_SZ", "/d", &format!("\"{}\"", exe()?), "/f"])?;
        Ok("Done. rclipboard will start when you sign in.".into())
    }
    pub fn undo(s: &Saved) -> Res<()> {
        let _ = run("reg", &["delete", RUN, "/v", "rclipboard", "/f"]);
        // Written by the first 0.1 build, which took over Win+V.
        match s.disabled_hotkeys.as_deref() {
            Some("") => { let _ = run("reg", &["delete", ADV, "/v", "DisabledHotkeys", "/f"]); }
            Some(o) => { run("reg", &["add", ADV, "/v", "DisabledHotkeys", "/t", "REG_SZ", "/d", o, "/f"])?; }
            None => {}
        }
        Ok(())
    }
    pub fn key(cfg: &str) -> String { cfg.into() }
}

#[cfg(target_os = "macos")]
mod os {
    use super::*;
    fn plist() -> Res<std::path::PathBuf> { Ok(std::path::PathBuf::from(std::env::var("HOME")?).join("Library/LaunchAgents/com.rclipboard.agent.plist")) }
    pub fn plan() -> Vec<String> { vec!["Start rclipboard when you log in".into()] }
    pub fn apply(_: &mut Saved, _: &str) -> Res<String> {
        let e = exe()?.replace('&', "&amp;").replace('<', "&lt;");
        let f = plist()?;
        fs::create_dir_all(f.parent().unwrap())?;
        fs::write(f, format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>Label</key><string>com.rclipboard.agent</string><key>ProgramArguments</key><array><string>{e}</string></array><key>RunAtLoad</key><true/><key>ProcessType</key><string>Interactive</string><key>LimitLoadToSessionType</key><string>Aqua</string></dict></plist>\n"))?;
        Ok("Done. rclipboard will start at your next login.".into())
    }
    pub fn undo(_: &Saved) -> Res<()> { let _ = fs::remove_file(plist()?); Ok(()) }
    pub fn key(cfg: &str) -> String { cfg.into() }
}

pub fn plan() -> Vec<String> { os::plan() }
pub fn apply(p: &Paths, hotkey: &str) -> Res<String> {
    let mut s = saved(p).unwrap_or_default();
    let r = os::apply(&mut s, &os::key(hotkey));
    // Saved even after a partial failure, so undo can restore what did change.
    write_private(&file(p), toml::to_string(&s)?.as_bytes())?;
    r
}
pub fn undo(p: &Paths) -> Res<String> {
    let Some(s) = saved(p) else { return Ok("Nothing to undo.".into()) };
    os::undo(&s)?;
    fs::remove_file(file(p))?;
    Ok("Done. Your previous settings are back.".into())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::os::*;
    #[test]
    fn gsettings_lists_round_trip() {
        assert_eq!(parse("['<Super>v', '<Super>m']"), ["<Super>v", "<Super>m"]);
        assert!(parse("@as []").is_empty());
        assert_eq!(show(&parse("['a', 'b']")), "['a', 'b']");
        assert_eq!(show(&[]), "@as []");
        assert_eq!(key("Ctrl+Alt+V"), "<Control><Alt>v");
        assert_eq!(key("auto"), "<Super>v");
    }
}
