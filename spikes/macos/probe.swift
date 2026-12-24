// Throwaway M0 test. Reads only types and sizes of the real clipboard; never prints or changes content.
import AppKit
import Carbon.HIToolbox
setvbuf(stdout, nil, _IOLBF, 0)
func ms(_ f: () -> Void) -> Int { let t = Date(); f(); return Int(Date().timeIntervalSince(t) * 1000) }
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let pb = NSPasteboard.general
if #available(macOS 15.4, *) { print("accessBehavior raw:", pb.accessBehavior.rawValue, "(0 default, 1 ask, 2 allow, 3 deny)") }
if CommandLine.arguments.contains("behavior-only") { exit(0) }

print("owner is another app: true, frontmost:", NSWorkspace.shared.frontmostApplication?.processIdentifier != getpid() ? "other" : "self")
for i in 1...3 {
    var types = 0, bytes = 0
    let t = ms { for x in pb.types ?? [] { types += 1; bytes += pb.data(forType: x)?.count ?? 0 } }
    print("background read \(i): types=\(types) bytes=\(bytes) \(t)ms")
}
// Format round trip on a private pasteboard, so the real clipboard is untouched.
let p2 = NSPasteboard.withUniqueName()
let viet = "Tiếng Việt: Đặng Thị Hữu 👩‍💻🇻🇳\r\nline two\n"
let blob = Data((0..<10_485_760).map { UInt8(truncatingIfNeeded: $0 &* 31) })
p2.clearContents()
p2.setString(viet, forType: .string); p2.setData(Data("<b>x</b>".utf8), forType: .html); p2.setData(blob, forType: .png)
print("round trip text/html/10MB png:", p2.string(forType: .string) == viet, p2.data(forType: .html) == Data("<b>x</b>".utf8), p2.data(forType: .png) == blob)
p2.releaseGlobally()

let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
item.button?.title = "rclip test"
var ref: EventHotKeyRef?
let st = RegisterEventHotKey(UInt32(kVK_ANSI_V), UInt32(cmdKey | controlKey), EventHotKeyID(signature: 0x72636c70, id: 1), GetApplicationEventTarget(), 0, &ref)
print("hotkey Ctrl+Cmd+V register status:", st, "(0 = ok)")
print("accessibility granted:", AXIsProcessTrusted())

// Cost of polling the change counter, extrapolated from 100k calls.
let n = 100_000, t = ms { for _ in 0..<n { _ = pb.changeCount } }
print("changeCount: \(Double(t) * 1000 / Double(n)) us per call")

func connect(_ host: String, _ port: UInt16) -> String {
    let fd = socket(AF_INET, SOCK_STREAM, 0); defer { close(fd) }
    var tv = timeval(tv_sec: 4, tv_usec: 0); setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, 16)
    var a = sockaddr_in(); a.sin_family = sa_family_t(AF_INET); a.sin_port = port.bigEndian; inet_pton(AF_INET, host, &a.sin_addr)
    let r = withUnsafePointer(to: &a) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { Darwin.connect(fd, $0, 16) } }
    return r == 0 ? "ok" : String(cString: strerror(errno))
}
DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
    let f = item.button?.window?.frame ?? .zero
    print("tray item on screen:", f.width > 0 && f.origin.y > 0, "size", Int(f.width), "x", Int(f.height))
    if CommandLine.arguments.count > 2 { print("LAN connect:", connect(CommandLine.arguments[1], UInt16(CommandLine.arguments[2])!)) }
    print("DONE"); exit(0)
}
app.run()
