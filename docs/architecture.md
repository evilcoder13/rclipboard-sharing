# Architecture

## Overview

There is one executable. Run normally, it is a background **agent** that owns the clipboard, history and network. The hotkey opens a separate, short-lived **popup** process from the same executable, so window and graphics memory is released when it closes.

```mermaid
flowchart LR
    subgraph A["Computer A"]
        CA["OS clipboard"] <--> GA["Agent"]
        PA["Popup or command line"] <-->|"local channel"| GA
    end
    subgraph B["Computer B"]
        GB["Agent"] <--> CB["OS clipboard"]
        PB["Popup or command line"] <-->|"local channel"| GB
    end
    GA <-->|"encrypted TCP"| GB
```

The local channel is an encrypted loopback connection. It needs a random token stored in a file only the current user can read. Starting the app a second time opens its window instead of a second agent.

## Modules

| Module | Responsibility |
|---|---|
| `clipboard` | Watch, read and write the OS clipboard; one backend per platform |
| `history` | Store, search, pin and evict items |
| `sync` | Decide what to send, apply or ignore |
| `net` | Discovery, pairing, encrypted connections |
| `files` | File offers, downloads and cache |
| `hotkey` | Register the shortcut and trigger the popup |
| `ui` | Popup and tray |
| `config` | Settings, paths and `setup` changes |

`sync`, `history` and the protocol contain no OS code. They reach the outside through small traits, so they can be tested with a fake clipboard and network.

## Clipboard sync

The agent watches the **clipboard**, not the `Ctrl+C` key. Copies from menus, `Cmd+C` and terminal shortcuts therefore all work.

```mermaid
sequenceDiagram
    participant App as App on A
    participant A as Agent A
    participant B as Agent B
    App->>A: Clipboard changed
    A->>A: Check pause, sensitivity, size, hash
    A->>A: Add to history
    A->>B: Clip (version, formats, content)
    B->>B: Check version and hash
    B->>B: Set clipboard, add to history
    Note over B: The resulting change event is ignored
```

### Rules

1. **Version.** Every copy gets `(counter, device_id)`. The counter is one more than the highest seen. Computers exchange counters when they connect and with each keep-alive, so one that was offline catches up. The higher pair wins, so all computers settle on the same item without synchronized clocks.
2. **No loops.** The agent remembers the hash of what it wrote and ignores the matching change event. Agents never forward another computer's clips.
3. **Late arrivals.** A clip older than the current one goes into history but does not replace the clipboard.
4. **Reconnecting.** Copies made while a computer was offline are not replayed. Its clipboard does not change unexpectedly.
5. **Empty clipboard.** Clearing the clipboard is never synced. GNOME empties it when the screen locks.
6. **Reuse.** Choosing a history item counts as a new copy, so it syncs too.
7. **Pause.** Stops sending and receiving. Local history keeps working.

### Formats

| Format | Carried as | Notes |
|---|---|---|
| Text | UTF-8 | Line endings are sent unchanged |
| HTML | UTF-8, with a plain-text version | Windows needs its own HTML header added and removed |
| Image | PNG | Converted from the native bitmap where needed |
| Files | Names, sizes and an offer ID | [Only when enabled](protocol-and-security.md#file-transfer) |

All formats of one copy travel together. Items above the size limit (10 MB by default) are not synced or stored; the tray shows why.

## History

- Holds 50 items by default, configurable from 1 to 1000, with a 64 MB total cap.
- When either limit is reached, the oldest unpinned item goes first. Pinned items count toward the memory cap but not the item limit; if pins alone fill the cap, new items are not stored until space is freed.
- Copying the same content again moves it to the top.
- **Lives in memory by default** and disappears when the agent exits, pins included.
- Saving to disk is opt-in. Content is encrypted with XChaCha20-Poly1305, with the key in the OS keychain. If no keychain is available, history stays in memory and the app says so.

## Candidate libraries

Versions checked on crates.io on 2026-12-24. Milestone 0 confirms them.

| Need | Candidate | Notes |
|---|---|---|
| Clipboard, Windows and macOS | `clipboard-rs` 0.3.6 | Has text, HTML, PNG, files and a change watcher |
| Clipboard, X11 and XWayland | `x11rb` 0.14.0 | Direct control is needed for large transfers |
| Clipboard, other Wayland | `wayland-protocols` 0.32.13 | Provides `ext-data-control-v1` |
| Popup | `eframe` (egui) 0.38.1 | Needs Rust 1.95; Vietnamese font coverage to verify |
| Tray, Linux | `ksni` 0.3.9 | Uses D-Bus, so no GTK dependency |
| Tray, Windows and macOS | `tray-icon` 0.29.0 | |
| Hotkey | `global-hotkey` 0.11.0 | Not used on Wayland |
| Discovery | `mdns-sd` 0.23.1 | |
| Encryption | `snow` 0.10.3, `spake2` 0.4.0 | [Neither is audited](protocol-and-security.md#known-limits) |
| Hash, message encoding | `blake3` 1.8.9, `postcard` 1.2.0 | |
| Keychain, for saved history later | `keyring` 4.2.0 | |

The agent uses ordinary threads instead of an async runtime.

Most are MIT or Apache-2.0. `ksni` is Unlicense, and `interprocess` is 0BSD or Apache-2.0. All allow commercial use; run a license check in CI because dependencies change.
