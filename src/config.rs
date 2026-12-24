//! Settings, file locations, device key and the list of paired computers.
use crate::{chan::{self, Res}, core::{hex, unhex, Id}};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::{Path, PathBuf}};

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config { pub general: General, pub history: HistoryCfg, pub sync: SyncCfg, pub hotkey: Hotkey, pub popup: Popup, pub network: Network }
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct General { pub device_name: String }
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryCfg { pub max_items: usize, pub max_total_mb: usize }
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncCfg { pub enabled: bool, pub max_item_mb: usize, pub images: bool, pub html: bool }
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkey { pub open_history: String }
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Popup { pub auto_paste: String }
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Network { pub port: u16, pub discovery: bool, pub addresses: Vec<String> }
impl Default for HistoryCfg { fn default() -> Self { Self { max_items: 50, max_total_mb: 64 } } }
impl Default for SyncCfg { fn default() -> Self { Self { enabled: true, max_item_mb: 10, images: true, html: true } } }
impl Default for Hotkey { fn default() -> Self { Self { open_history: "auto".into() } } }
impl Default for Popup { fn default() -> Self { Self { auto_paste: "auto".into() } } }
impl Default for Network { fn default() -> Self { Self { port: 47821, discovery: true, addresses: vec![] } } }

impl Config {
    pub fn max_item(&self) -> usize { self.sync.max_item_mb.clamp(1, 100) << 20 }
    pub fn name(&self) -> String {
        let n = if self.general.device_name.is_empty() { hostname::get().map(|h| h.to_string_lossy().into_owned()).unwrap_or_default() } else { self.general.device_name.clone() };
        let n: String = n.trim_end_matches(".local").chars().filter(|c| !c.is_control()).take(40).collect();
        if n.is_empty() { "computer".into() } else { n }
    }
}

#[derive(Clone)]
pub struct Paths { pub config: PathBuf, pub data: PathBuf }

impl Paths {
    /// Order: RCLIPBOARD_HOME (testing), config.toml beside the executable (portable), OS folders.
    pub fn find() -> Res<Paths> {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        if let Some(d) = var("RCLIPBOARD_HOME") { return Ok(Paths { config: d.join("config.toml"), data: d.join("data") }); }
        let exe = std::env::current_exe()?;
        let beside = exe.parent().ok_or("no executable folder")?;
        if beside.join("config.toml").exists() { return Ok(Paths { config: beside.join("config.toml"), data: beside.join("rclipboard-data") }); }
        let (c, d) = if cfg!(windows) {
            (var("APPDATA").ok_or("APPDATA not set")?, var("LOCALAPPDATA").ok_or("LOCALAPPDATA not set")?)
        } else {
            let home = var("HOME").ok_or("HOME not set")?;
            if cfg!(target_os = "macos") { let s = home.join("Library/Application Support"); (s.clone(), s) }
            else { (var("XDG_CONFIG_HOME").unwrap_or(home.join(".config")), var("XDG_DATA_HOME").unwrap_or(home.join(".local/share"))) }
        };
        Ok(Paths { config: c.join("rclipboard").join("config.toml"), data: d.join("rclipboard") })
    }
    pub fn load(&self) -> Res<Config> {
        match fs::read_to_string(&self.config) {
            Ok(s) => toml::from_str(s.trim_start_matches('\u{feff}')).map_err(|e| format!("{}: {e}", self.config.display()).into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.into()),
        }
    }
}

/// Replaces a file atomically; only the current user can read it on Unix.
/// On Windows it inherits the protection of the user's profile folder.
pub fn write_private(path: &Path, data: &[u8]) -> Res<()> {
    let dir = path.parent().ok_or("no folder")?;
    fs::create_dir_all(dir)?;
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(fs::rename(tmp, path)?)
}

#[derive(Clone)]
pub struct Identity { pub private: Vec<u8>, pub id: Id }
pub fn id_of(public: &[u8]) -> Id { blake3::hash(public).as_bytes()[..16].try_into().unwrap() }

impl Identity {
    pub fn load(p: &Paths) -> Res<Identity> {
        let f = p.data.join("device.key");
        let (private, public) = match fs::read_to_string(&f) {
            Ok(s) => {
                let mut l = s.lines().map(unhex);
                match (l.next().flatten(), l.next().flatten()) {
                    (Some(a), Some(b)) if a.len() == 32 && b.len() == 32 => (a, b),
                    _ => return Err(format!("{} is damaged; delete it and pair again", f.display()).into()),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let k = chan::keypair()?;
                write_private(&f, format!("{}\n{}\n", hex(&k.0), hex(&k.1)).as_bytes())?;
                k
            }
            Err(e) => return Err(e.into()),
        };
        Ok(Identity { id: id_of(&public), private })
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Device { pub name: String, pub key: String, #[serde(default)] pub address: String }
impl Device {
    pub fn public(&self) -> Vec<u8> { unhex(&self.key).unwrap_or_default() }
    pub fn id(&self) -> Id { id_of(&self.public()) }
}
#[derive(Default, Serialize, Deserialize)]
struct DeviceFile { #[serde(default)] device: Vec<Device> }
pub fn load_devices(p: &Paths) -> Res<Vec<Device>> {
    match fs::read_to_string(p.data.join("devices.toml")) {
        Ok(s) => Ok(toml::from_str::<DeviceFile>(&s)?.device),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}
pub fn save_devices(p: &Paths, d: &[Device]) -> Res<()> {
    write_private(&p.data.join("devices.toml"), toml::to_string(&DeviceFile { device: d.to_vec() })?.as_bytes())
}
