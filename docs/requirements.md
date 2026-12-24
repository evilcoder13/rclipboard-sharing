# Requirements

## Goals

| ID | Requirement | Design | Milestone |
|---|---|---|---|
| R1 | Runs on Linux, macOS and Windows | [Platforms](platforms.md) | M1–M5 |
| R2 | Portable: one executable, no installer or runtime | [Portability](configuration-and-ux.md#where-files-live) | M5 |
| R3 | Very light on disk, memory and CPU | [Targets](#performance-targets) | M0, M5 |
| R4 | Normal copy on one computer, normal paste on another | [Sync](architecture.md#clipboard-sync) | M1, M3 |
| R5 | Clipboard history with a configurable number of items | [History](architecture.md#history) | M2 |
| R6 | A shortcut (`Ctrl+Alt+V` on Windows, `Super+V` on Linux) shows history and lets you choose an item | [Hotkeys](platforms.md#hotkeys) | M2, M3 |
| R7 | File copy between computers, optional and can be disabled | [Files](protocol-and-security.md#file-transfer) | M4 |
| R8 | Only paired computers can see clipboard data | [Security](protocol-and-security.md) | M1 |

## Out of scope for version 1

- Sharing over the internet, relay servers or accounts. A VPN between your computers works with manual addresses.
- Mobile apps.
- Rich formats beyond HTML and images, such as RTF or app-private formats.
- Mouse and keyboard sharing.
- Files downloading automatically at the moment you press `Ctrl+V`.

## Main scenarios

1. **Copy text across computers.** Copy a command on Windows and paste it into a Linux terminal.
2. **Reuse an older copy.** Press the hotkey, type a few letters, press Enter.
3. **Copy a file (when enabled).** Copy a PDF on macOS. On Windows, choose it in the popup, wait for the download, then paste it into a folder.
4. **Protect a secret.** Copy from a password manager that marks its content as sensitive. It is neither synced nor stored.
5. **Pause.** Pause sharing from the tray before working on something private.

## Performance targets

These are goals to measure, not results.

| Measure | Target |
|---|---|
| Executable size | Under 10 MB per architecture |
| Idle memory, empty history, popup closed | Under 20 MB |
| Idle CPU | Under 0.1% average (macOS must poll) |
| Text under 100 KB, copy to available on another wired computer | Under 200 ms, or under 600 ms from macOS |
| Hotkey to visible popup | Under 300 ms |

History content adds to idle memory, up to its [configured cap](configuration-and-ux.md#configuration-file). A universal macOS executable holds two architectures, so its limit is 20 MB.

## Version 1 acceptance

- Text, HTML and images sync in both directions between every pair of supported OSes.
- Vietnamese text, emoji and mixed line endings arrive intact.
- One copy never bounces between computers, even with three connected.
- Changing the history limit takes effect and trims old items.
- The popup works entirely from the keyboard.
- With files disabled, no file name or content leaves the computer.
- An unpaired computer on the same network receives no clipboard data.
- Every system setting changed by `setup` is restored by `setup --undo`.
