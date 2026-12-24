# Decisions

**Chosen** means you picked it. **Proposed** means it is a recommendation you can still change cheaply.

| # | Decision | Status | Rejected | Why |
|---|---|---|---|---|
| 1 | Rust | Chosen | Go | Smaller executable, no garbage collector, direct access to OS APIs |
| 2 | Same network, peer to peer | Chosen | Relay server | No server to run or secure; VPNs still work |
| 3 | XWayland on GNOME, extension as fallback | Chosen | Extension required; XWayland only | Keeps one executable while leaving a way out |
| 4 | Fetch files on request | Chosen | Send at copy time; download at paste time | No wasted traffic, and the same simple behavior on every OS |
| 5 | Watch the clipboard, not `Ctrl+C` | Proposed | Intercept keys | Catches every way of copying and avoids keylogger-like behavior |
| 6 | Popup as a separate process | Proposed | Window inside the agent | Frees graphics memory while closed |
| 7 | egui for the popup | Proposed | Tauri, Slint, native UI per OS | Built in and quick to develop; Tauri depends on a system web view. M0 tests this |
| 8 | Latest copy wins, logical counter | Proposed | Wall-clock time | Computer clocks disagree |
| 9 | SPAKE2 pairing, then Noise | Proposed | Shared password; TLS certificates | A short code is safe to use, and there are no certificates to manage |
| 10 | History in memory by default | Proposed | Always save to disk | Clipboards often contain secrets |
| 11 | Files off by default | Proposed | On by default | You asked for it to be optional; off is the safer start |
| 12 | Each pair of computers paired separately | Proposed | Shared group key | One computer can be revoked without affecting the others |
| 13 | Desktop shortcut on Wayland | Proposed | GlobalShortcuts portal | The portal needs a registered app ID |

| 14 | Exchange counters on connect and keep-alive | Built | Compare only received clips | A restarted or offline computer's new copies looked old and were ignored |
| 15 | Both computers dial each other | Built | One fixed side dials | macOS can block outgoing local connections while still accepting incoming ones |
| 16 | Local commands use loopback TCP with a private token and Noise | Built | Unix socket and named pipe | One implementation for every OS |
| 17 | Poll the change counter on Windows too | Built | Window notifications | Simpler, and it identifies our own writes reliably |
| 18 | Do not restore a cleared clipboard | Built | Restore after screen lock | A password manager may have cleared it on purpose; history still has other items |
| 19 | MIT license | Chosen | Apache-2.0 | Short, and compatible with the dependencies |
| 20 | Keep the 3 newest automatic builds; keep version releases forever | Chosen | Keep everything | Recent builds are easy to find |

## Still open

| Question | Recommendation | Needed by |
|---|---|---|
| Final app name | Keep `rclipboard`; check that it is free first | First public release |
| Paid Apple signing | Yes if you share it with others; not needed for a personal trial | M5 |
| Oldest supported OS versions | Windows 10 22H2, macOS 13, Ubuntu 22.04 | M1 |

## M0 results

Record each answer here with the date, OS version and how it was tested.

### GNOME clipboard through XWayland: works (2026-12-24)

**Decision:** use XWayland on GNOME. The extension is not needed for M1.

**Tested on** GNOME Shell 50.1 with XWayland 24.1.10, in an isolated headless session. A hidden X11 client exchanged data with a focused Wayland app, and content was compared by SHA-256.

| Direction | Result |
|---|---|
| Wayland app copies, hidden client reads | 8 of 8 correct: text, Vietnamese and emoji, HTML, file list, 10 MB text and image |
| Hidden client offers, Wayland app pastes | 27 of 27 correct: the same types, with 10 MB items sent in chunks of 64 KB, 256 KB, 1 MB and 4 MB |

Small items took under 10 ms and 10 MB items under 170 ms. The cut-short transfers reported on Mutter 51.1 did not occur on 50.1. Keep the 1 MB chunk rule for newer versions.

**Not covered:** screen lock, real apps such as browsers and file managers, long sessions, and other GNOME versions.

### Other M0 answers (2026-12-24)

| Question | Answer | How it was tested |
|---|---|---|
| Popup focus on GNOME 50.1 | Works, focused in 128–142 ms | `popup.py` in the isolated session |
| Popup size and memory | 110 MB while open, freed on close | Same, with software graphics |
| Vietnamese | Displays correctly with a system font. Typing with an input method is untested | Same |
| macOS background reading | Allowed without a prompt on macOS 26.1 | On the MacBook |
| Bare macOS executable | Tray and shortcut work, but outgoing local connections were blocked. Ship an `.app` | On the MacBook |
| `Win+V` takeover | Dropped on 2026-12-24. Windows keeps `Win+V`; rclipboard uses `Ctrl+Alt+V` | Your decision |

### Version 0.1 measurements (2026-12-24)

| | Linux x86_64 | Windows x86_64 | macOS arm64 |
|---|---|---|---|
| Executable | 8.0 MB | 5.9 MB | 4.9 MB |
| Idle memory after text | 12 MB | 13 MB | 13 MB |
| Idle memory after syncing an image | 12 MB | not measured | 59–61 MB, over target |

Text synced in all six directions between Linux, the Windows build under Wine and the MacBook. On a GitHub Windows server, copying, history, `Ctrl+Alt+V`, setup and undo passed. The history window could not open there because the server has no OpenGL 2.

Images matched pixel for pixel from Linux to both others, and from Windows to Linux.

### Repeating the GNOME tests

**Repeat it** with `spikes/gnome-xwayland/run.sh`, which does not touch the real clipboard or settings. Run it on each new GNOME release.
