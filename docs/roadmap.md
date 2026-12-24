# Roadmap

Each milestone ends with something usable or a decision made.

| Milestone | Build | Done when |
|---|---|---|
| **M0: Risk checks** | Small throwaway tests, listed below | Each question has a recorded answer in [Decisions](decisions.md) |
| **M1: Text sync** | Agent, pairing, encryption, discovery, text, command line | Text syncs both ways between Linux, Windows and macOS with no loops |
| **M2: History** | Storage limits, search, pins, popup, basic hotkey | You can find and reuse an old copy using only the keyboard |
| **M3: Everyday use** | HTML, images, tray, `setup`, start at login, auto-paste, encrypted saved history | You can use it daily without a terminal |
| **M4: Files** | Offers, downloads, cache, safety checks | Files and folders copy between all three OSes; disabling the feature stops all file messages |
| **M5: Release** | Signing, packaging, CI, user guide | Every [acceptance item](requirements.md#version-1-acceptance) passes on release builds |

## M0 questions

| Question | If the answer is no |
|---|---|
| **Answered: yes.** On GNOME 50.1, does a hidden XWayland client see every copy and serve items up to 10 MB intact? | Build the GNOME extension in M1 |
| Does the popup receive keyboard focus on GNOME Wayland? | Run the popup through XWayland, then retest |
| **Dropped.** Can `Win+V` be taken over and restored cleanly? | `Ctrl+Alt+V` is the Windows default |
| Can macOS read the clipboard in the background without repeated prompts? | Add guided permission setup; document the limit |
| Does a bare macOS executable support tray and permissions? | Ship an `.app` |
| Does an egui popup meet the size, memory and startup targets? | Try Slint with software rendering, after checking its license |
| Does egui display and accept Vietnamese text, including input methods? | Same fallback as above |

M0 needs access to a Windows PC and a Mac as well as this Linux machine. Results are recorded in [Decisions](decisions.md#m0-results).

## Testing

| Level | Covers |
|---|---|
| Unit | Version ordering, echo prevention, eviction, name checks, configuration |
| Simulation | Three agents with fake clipboards: simultaneous copies, delays, disconnects |
| Fuzzing | Message decoding and Windows HTML headers |
| Integration | Real clipboards in CI on Windows, macOS and Linux X11 |
| Manual, each release | GNOME, KDE, permissions, hotkeys, sleep and wake, screen lock |
| Performance | Size on every build; memory, CPU and delay before release |

The manual pass includes text, Vietnamese and emoji, HTML, images, and files in each direction between each pair of OSes. It also covers a full 10 MB item on GNOME.

## Packaging

| Target | Output |
|---|---|
| Linux x86_64, ARM64 | Executable built against an older glibc using `cargo-zigbuild` |
| Windows x86_64 | Portable `.exe` |
| macOS Intel and Apple silicon | One universal build |

- Fully static Linux builds are avoided because the popup must load the system's graphics drivers.
- Release builds strip symbols and optimize for size, with checksums published.
- macOS builds should be signed and notarized, which needs a paid Apple Developer membership. A Windows certificate is optional but reduces warnings.

## Main risks

| Risk | Likelihood | Impact | Response |
|---|---|---|---|
| GNOME changes its XWayland clipboard bridge | Medium | High | Test new releases early; extension fallback |
| macOS tightens clipboard access | Medium | High | Test betas; guided permission |
| Unaudited security libraries | Low | High | Small protocol surface, fuzzing, outside review |
| Popup misses size or memory targets | Medium | Medium | Measure in M0, before building on it |

## Later ideas

Self-hosted relay, per-computer sync rules, excluded apps, plain-text paste, paste-time file downloads, mobile apps.
