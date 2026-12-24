# rclipboard

[![Build](https://github.com/evilcoder13/rclipboard-sharing/actions/workflows/build.yml/badge.svg)](https://github.com/evilcoder13/rclipboard-sharing/actions/workflows/build.yml) [![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

A lightweight, portable clipboard for all your computers. Copy on one machine, paste on another, and pick from recent copies with a hotkey.

> **Status: version 0.1, first working build.** Text, HTML and images sync between Linux, Windows and macOS, with searchable history. File copy is not built yet. On Windows, copying, history, the shortcut and setup are checked automatically on a Windows server; the history window itself has only been seen under Wine.

## What it does

- **Shared clipboard:** copy on Linux, macOS or Windows, then paste normally on any paired computer.
- **Clipboard history:** press a shortcut (`Ctrl+Alt+V` on Windows) to search and reuse recent copies. Keeps 50 items by default.
- **File copy (planned, off by default):** copy files on one computer and fetch them on another.
- **One executable per OS:** no installer, runtime or server.
- **Private by design:** direct, encrypted connections between computers you have paired, on your own network.

## Install

Download the file for your computer from [Releases](https://github.com/evilcoder13/rclipboard-sharing/releases). Entries named "Build N" are automatic pre-releases of the latest code; only the newest 3 are kept.

| Computer | File | How |
|---|---|---|
| Windows 10/11 | `rclipboard.exe` | Put it in a permanent folder and double-click it |
| Linux x86_64 | `rclipboard-linux-x86_64` | Put it in a permanent folder, run `chmod +x` on it, then start it |
| Mac, Apple silicon or Intel | `rclipboard-macos-universal.tar.gz` | Extract, move `rclipboard.app` to Applications and open it |

Then, in the **Computers and setup** window:

1. Choose **Show a code** on one computer.
2. Enter it on the other and choose **Pair**. If the computer is not found, also enter its IP address.
3. Choose **Apply these changes** to start at login and set the history shortcut. **Undo** reverses it.

Pair every two computers that should share directly. Three computers need three pairings.

Windows may warn that the app is unsigned; choose **More info**, then **Run anyway**. Allow it through the firewall on private networks. On a Mac, allow **Local Network** access when asked.

## Platform goals

| Platform | Shared clipboard | History hotkey |
|---|---|---|
| Windows 10/11 | Yes | `Ctrl+Alt+V` |
| macOS | Yes | `Ctrl+Cmd+V` |
| Linux, X11 | Yes | `Super+V` |
| Linux, KDE Plasma 6.4+ / Sway 1.11+ | Yes | `Super+V` |
| Linux, GNOME Wayland | Yes, through XWayland ([limits](docs/platforms.md#gnome-wayland)) | `Super+V` after setup |

## Not in 0.1 yet

- File copy, history saved to disk, and live reload of `config.toml` (restart to apply changes).
- Automatic paste on macOS and Linux. Choose an item, then paste it yourself.
- Clipboard access through `ext-data-control-v1`. Linux uses X11 or XWayland, so KDE and Sway on Wayland may not work.
- The history shortcut is set up automatically only on GNOME, Windows and macOS. Elsewhere, bind a key to `rclipboard popup`.
- A history window on computers without OpenGL 2, such as some virtual machines and remote desktops. Sharing still works there.
- Linux ARM64 builds. The Intel Mac build is made automatically but has not been tried on an Intel Mac.

## Build

You need [Rust](https://rustup.rs) 1.95 or newer.

| For | Run | Result |
|---|---|---|
| Linux or Windows, on that computer | `cargo build --release` | `target/release/rclipboard` (`.exe` on Windows) |
| Mac, on a Mac | `packaging/macos-app.sh` | `dist/rclipboard.app` |

`cargo test` runs the tests. Every code change on `main` is tested and built for all three systems by [GitHub Actions](.github/workflows/build.yml). To publish a permanent release, push a version tag such as `v0.1.0`.

## Documents

| Read this | To learn |
|---|---|
| [Requirements](docs/requirements.md) | What is in and out of scope, and how we know it works |
| [Architecture](docs/architecture.md) | How the app is built and how syncing works |
| [Protocol and security](docs/protocol-and-security.md) | Pairing, encryption, file transfer, threats |
| [Platforms](docs/platforms.md) | What each OS allows, and the workarounds |
| [Configuration and UX](docs/configuration-and-ux.md) | Settings, commands, popup and tray |
| [Roadmap](docs/roadmap.md) | Build order, tests, packaging, risks |
| [Decisions](docs/decisions.md) | What was chosen, what was rejected, and why |

Claims marked **to verify** have not been tested yet.

## License

[MIT](LICENSE)

---

## ☕ Mời Mình Ly Cà Phê Nhé! (Buy Me a Coffee)

Nếu **rclipboard** giúp bạn copy – paste giữa các máy tính nhanh gọn hơn, hoặc đơn giản là giúp bạn khỏi phải tự gửi tin nhắn cho chính mình, bạn có thể tiếp thêm chút cafein cho tác giả thức đêm fix bug và viết thêm tính năng hay ho tại:

*If rclipboard saves you time, you can support its development here:*

* 🌍 **PayPal**: [paypal.me/evilcoder13](https://paypal.me/evilcoder13) (`evilcoder13`)
* 🇻🇳 **MoMo / Chuyển khoản nhanh**: `0989993597`

<p align="center">
  <img src="docs/images/momo-qr.png" alt="MoMo QR Code" width="220" />
  <br>
  <em>Cảm ơn sự ủng hộ và đồng hành của bạn! 🎉</em>
</p>
