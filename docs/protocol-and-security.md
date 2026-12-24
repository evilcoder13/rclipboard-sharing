# Protocol and security

## Finding other computers

- Agents announce `_rclipboard._tcp` over mDNS on the local network.
- The announcement holds a device ID derived from its key, the port and protocol version. It does not include the computer name or username.
- The default TCP port is 47821 and can be changed.
- If a network blocks mDNS, or the computers are on a VPN, add addresses by hand.

## Pairing

Each pair of computers is paired once. Three computers need three pairings; there is no automatic trust between them.

```mermaid
sequenceDiagram
    actor U as User
    participant A as Computer A
    participant B as Computer B
    U->>A: rclipboard pair
    A-->>U: Shows 6-digit code
    U->>B: rclipboard pair CODE
    B->>A: SPAKE2 exchange
    A->>B: SPAKE2 exchange
    Note over A,B: Both derive the same strong key
    A->>B: Noise XXpsk3 handshake, exchange device keys
    Note over A,B: Both save the other's key and name
```

- **SPAKE2** turns the short code into a strong key. Someone recording the traffic cannot test codes offline; each guess needs a live attempt.
- The code expires after 2 minutes, one successful use or 3 failed attempts. That gives an attacker at most a 3 in 1,000,000 chance per code.
- Computer names are exchanged only inside the encrypted channel.

## Connections after pairing

- Agents use the **Noise IK** handshake (`Noise_IK_25519_ChaChaPoly_BLAKE2s`) with the keys saved during pairing.
- A key that is not on the paired list is rejected before any clipboard data is sent.
- There is no unencrypted mode.
- `rclipboard devices remove NAME` revokes a computer and closes its connection. Remove it on every computer it was paired with.

## Messages

Messages use `postcard` encoding. Noise limits each encrypted message to 65,535 bytes, so larger content is split into chunks.

| Message | Purpose |
|---|---|
| `Hello` | Protocol version, enabled features, size limits |
| `Clip` | Version, hash, format list and total size |
| `ClipData` | One chunk of content |
| `FileOffer` | Offer ID, file names and sizes |
| `FileRequest` | Ask for an offered item |
| `FileData` | One chunk of a file, with its hash after the last chunk |
| `Cancel`, `Error` | Stop a transfer or explain a failure |
| `Ping` | Detect a dead connection |

- The sender skips clips larger than the receiver's limit. The receiver enforces its own limits again and never allocates memory based only on a claimed size.
- File downloads use a separate connection so they never delay text.
- Computers must share a major protocol version. Otherwise they stay disconnected and the tray suggests an update.

## File transfer

**Not built yet.** Files will be off by default, and both computers must enable them.

1. You copy files on A. A sends B only names, sizes and a random offer ID. Local paths stay on A.
2. B adds the offer to its history. B's clipboard does not change.
3. You choose the entry on B. B downloads into its cache and shows progress.
4. B checks each file's hash, then puts the local copies on its clipboard.
5. You paste normally in the file manager.

| Situation | Behavior |
|---|---|
| Source file changed or deleted | Download stops with a clear message |
| Source goes offline | Partial files are removed; try again later |
| Over the size limit (1 GB per transfer) | Offer is shown but cannot be downloaded |
| Not enough disk space | Refused before starting |
| Cache | Removed after 24 hours or above 2 GB, but never while on the clipboard |

The receiver treats every name as hostile. It rejects absolute paths, `..`, reserved Windows names and names that collide after changing case. Symlinks and special files are not sent. Downloaded files are never opened or marked executable. Windows and macOS "downloaded file" markers are applied where supported (to verify).

## Sensitive content

Items carrying these markers are not synced or stored:

| Platform | Marker |
|---|---|
| Windows | [`ExcludeClipboardContentFromMonitorProcessing`](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats) |
| Windows | `CanIncludeInClipboardHistory` = 0: not stored; `CanUploadToCloudClipboard` = 0: not synced |
| macOS | [`org.nspasteboard.ConcealedType` and `TransientType`](https://nspasteboard.org/) |
| Linux | `x-kde-passwordManagerHint` = `secret` (to verify across apps) |

This depends on the source app adding a marker. A password copied from an ordinary text field looks like any other text.

## Threat model

| Threat | Protection |
|---|---|
| Someone listening on the network | All clipboard data is encrypted |
| Unknown computer connecting | Must have a paired key |
| Attacker intercepting pairing | SPAKE2, code expiry, attempt limit |
| Oversized or malformed messages | Hard limits, memory-safe parsing, fuzz tests |
| Malicious file names | Strict checks and a dedicated cache folder |
| Another user on the same computer | Private token for local commands, and key file permissions |
| Stolen disk | Nothing saved by default; saved history is encrypted |

## Known limits

- A program already running as your user can read the clipboard. rclipboard cannot prevent that.
- A paired computer sees everything you share. Pair only computers you trust.
- Observers on the network can see that rclipboard is in use, and the size and timing of traffic.
- The [`snow`](https://docs.rs/crate/snow/latest) and [`spake2`](https://docs.rs/crate/spake2/latest) libraries state that they have had no formal or independent audit. Get a security review before promoting the app beyond personal use.
- The device key is a file readable only by you. Copying it to another computer clones that identity.
