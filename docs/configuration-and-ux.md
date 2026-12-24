# Configuration and user experience

## First run

1. Start `rclipboard` on both computers. A tray icon appears, and local history works immediately.
2. Run `rclipboard setup`, or choose **Setup** in the tray. It offers the hotkey and start-at-login changes, and shows each one before applying it.
3. On the first computer, choose **Pair a computer**. It shows a 6-digit code.
4. Enter the code on the second computer. Copy and paste now works between them.

## Popup

```text
┌──────────────────────────────────────────────┐
│ Search...                                    │
├──────────────────────────────────────────────┤
│ 1  git push origin main          laptop   1m │
│ 2  [image] 1280 × 720            this PC  5m │
│ 3  [file] report.pdf, 2.4 MB     macbook  9m │
│ *  Company address               this PC  2d │
├──────────────────────────────────────────────┤
│ Enter use   Ctrl+P pin   Del delete   Esc    │
└──────────────────────────────────────────────┘
```

| Key | Action |
|---|---|
| Type | Search |
| `Up` / `Down` | Move |
| `Enter` or click | Use the item, or download it if it is a remote file |
| `Alt+1` to `Alt+9` | Use that item |
| `Ctrl+P` | Pin or unpin (marked `*`) |
| `Del` | Delete the item |
| `Esc` or click elsewhere | Close |

On macOS, `Cmd` replaces `Ctrl` and `Alt`. Deleting an item affects only this computer. The popup follows the system's light or dark theme.

## Tray menu

Open history · Pause sharing · Connected computers · Pair a computer · Clear history · Setup · Open configuration · Quit

The icon shows whether sharing is connected, paused or in error. Routine copies never show notifications.

## Commands

| Command | Purpose |
|---|---|
| `rclipboard` | Start the agent |
| `rclipboard popup` | Open history |
| `rclipboard pair [CODE]` | Show a code, or enter one |
| `rclipboard pair CODE --address HOST` | Pair without discovery |
| `rclipboard devices` | List paired computers |
| `rclipboard devices remove NAME` | Revoke a computer |
| `rclipboard pause` / `resume` | Control sharing |
| `rclipboard status` | Show connections, clipboard backend and problems |
| `rclipboard setup` / `setup --undo` | Apply or restore system settings |

## Configuration file

Every setting is optional. These are the defaults. Version 0.1 ignores `save_to_disk` and the `[files]` section, and needs a restart to apply changes. Later, the agent will reload the file when it changes.

```toml
[general]
# Shown to paired computers. Empty means the system's computer name.
device_name = ""

[history]
max_items = 50          # 1 to 1000
max_total_mb = 64
save_to_disk = false    # encrypted when enabled

[sync]
enabled = true
max_item_mb = 10
images = true
html = true

[hotkey]
# "auto" uses the platform default. Example: "Ctrl+Alt+V"
open_history = "auto"

[popup]
# "auto" pastes where the OS allows it; "off" only sets the clipboard.
auto_paste = "auto"

[network]
port = 47821
discovery = true
# For VPNs or networks that block discovery. Example: ["192.168.1.20:47821"]
addresses = []

[files]
enabled = false
max_transfer_mb = 1024
cache_max_mb = 2048
cache_hours = 24
```

On GNOME and other Wayland desktops, the desktop owns the shortcut. Run `rclipboard setup` again after changing `open_history`.

## Where files live

If `config.toml` is beside the executable, the app runs in **portable mode**: device key, paired list and saved history go into `rclipboard-data` next to it. Otherwise it uses standard folders:

| OS | Configuration | Data and device key |
|---|---|---|
| Linux | `~/.config/rclipboard/` | `~/.local/share/rclipboard/` |
| macOS | `~/Library/Application Support/rclipboard/` | Same |
| Windows | `%APPDATA%\rclipboard\` | `%LOCALAPPDATA%\rclipboard\` |

Downloaded files always go to the OS cache folder.

**Do not copy `rclipboard-data` between computers.** It contains the device's private key. Copy the executable and `config.toml` only. In portable mode, saved history still needs the original computer's keychain to open.

To remove the app, run `rclipboard setup --undo`, quit, then delete the executable and these folders.
