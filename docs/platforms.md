# Platforms

## Clipboard access

| Platform | How changes are detected | Status |
|---|---|---|
| Windows | Check the clipboard sequence number every 150 ms | Standard API |
| macOS | Check the clipboard's change counter every 400 ms | No system notification exists |
| Linux X11 | XFixes selection events | Standard extension |
| KDE Plasma 6.4+, Sway 1.11+, similar | `ext-data-control-v1` | Documented protocol |
| GNOME Wayland | X11 client through XWayland | Works in our test on GNOME 50.1, undocumented |

On Linux the agent picks a backend at startup: `ext-data-control-v1` if the desktop offers it, otherwise X11 or XWayland, otherwise a clear error.

## Hotkeys

| Platform | Default | How it is registered |
|---|---|---|
| Windows | `Ctrl+Alt+V` | System hotkey API |
| macOS | `Ctrl+Cmd+V` (`Cmd+V` is normal paste) | System hotkey API |
| Linux X11 | `Super+V` | X11 key grab |
| GNOME | `Super+V` after setup | GNOME custom shortcut |
| Other Wayland | `Super+V` | A desktop shortcut that runs `rclipboard popup` |

On Wayland, a desktop shortcut running a command is simpler than the GlobalShortcuts portal. Since [xdg-desktop-portal 1.21](https://github.com/flatpak/xdg-desktop-portal/blob/main/NEWS.md), that portal requires a registered app ID, which suits installed apps better than a portable executable.

## Pasting after you choose an item

| Platform | Behavior |
|---|---|
| Windows | Pastes automatically, except into apps running as administrator |
| macOS | Pastes automatically if you grant Accessibility permission |
| Linux X11 | Pastes automatically |
| Linux Wayland | Item is placed on the clipboard; press `Ctrl+V` yourself |

## Windows

- `Win+V` belongs to Windows clipboard history, and Microsoft [reserves Windows-key shortcuts](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey) for the OS.  rclipboard leaves it alone and uses `Ctrl+Alt+V`.
- Unsigned executables may trigger a SmartScreen warning. The firewall asks for access on first run; allow private networks only.

## macOS

- Apple introduced clipboard privacy alerts as a preview in macOS 15.4. [Reports differ](https://mjtsai.com/blog/2025/05/12/pasteboard-privacy-preview-in-macos-15-4) on whether they are active in macOS 26. Test on a real Mac in M0, and guide the user to allow access if asked.
- macOS may also ask for Local Network permission. Without it, other computers cannot be found.
- Permissions are tied to the app's signature. Unsigned builds may lose them after each update.
- A bare executable may not present permissions or a tray icon correctly. If so, macOS ships as a single `.app`, which is one item in Finder.

## GNOME Wayland

This is the development machine's desktop: GNOME 50.1 with XWayland running.

**Why it is special.** GNOME does not offer the clipboard-manager protocol that KDE and Sway do. XWayland mirrors the clipboard to X11 apps, so the agent joins as an invisible X11 client.

**Evidence.** [Published tests](https://github.com/nicholas-lonsinger/kernova/pull/2249) on Ubuntu 26.04.1 and Fedora 45 found that a hidden X11 client saw every Wayland copy without focus, and handled text, HTML, images, file lists and 48 MB items. [Our own test](decisions.md#m0-results) on GNOME 50.1 confirmed this for items up to 10 MB.

| Known problem | What we do |
|---|---|
| The bridge is undocumented and could change | Test on every GNOME release; keep the extension as a fallback |
| Large items sent in chunks of 256 KB or less were cut short on Mutter 51.1 | Use chunks of 1 MB or more and test the exact received size |
| Locking the screen empties the clipboard | Never sync an empty clipboard; reuse the item from history |
| GNOME reads content as soon as we offer it | Offer only content we already hold |

**Shortcut.** `Super+V` currently opens GNOME's message tray, which also responds to `Super+M`. With your consent, `setup`:

1. Removes only `<Super>v` from `org.gnome.shell.keybindings toggle-message-tray`.
2. Adds a custom shortcut that runs `rclipboard popup`.
3. Records the old values so `setup --undo` can restore them.

**Popup.** Wayland does not let apps place their own windows, so the popup opens where GNOME puts it. Whether it always receives keyboard focus is to verify in M0.

**Tray.** GNOME needs the AppIndicator extension, which Ubuntu includes. Without it, everything is still available from the command line.

**Optional extension.** If XWayland proves unreliable, a small GNOME Shell extension will watch and set the clipboard and pass it to the agent. It must be updated for new GNOME versions, so it is built only if needed.

## Other Linux notes

- File managers use different formats for copied files. Provide both `text/uri-list` and `x-special/gnome-copied-files`.
- X11 also has a "primary" selection, filled by highlighting text. It is ignored.
- Desktops with neither supported protocol nor XWayland are unsupported.
