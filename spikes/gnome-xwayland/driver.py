"""Runs inside the isolated GNOME session. A focused GTK Wayland window plays the
'other app'; the Rust spike is the hidden X11 clipboard client."""
import hashlib, os, subprocess, sys, threading, queue, time, tempfile
import gi
gi.require_version("Gtk", "4.0"); gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gio, GLib, Gtk

SPIKE, TMP = sys.argv[1], tempfile.mkdtemp()
MB = 1024 * 1024
TEXT, VIET = "text/plain;charset=utf-8", "Tiếng Việt: Đặng Thị Hữu 👩‍💻🇻🇳\r\nline two\n"
sha = lambda b: hashlib.sha256(b).hexdigest()
big = lambda n: (b"0123456789abcdef" * (n // 16 + 1))[:n - 8] + os.urandom(4).hex().encode()
ctx, fails = GLib.MainContext.default(), 0

def wait(cond, secs):
    end = time.time() + secs
    while time.time() < end:
        while ctx.iteration(False): pass
        if (r := cond()): return r
        time.sleep(0.002)

def report(ok, *a):
    global fails
    fails += not ok
    print("PASS" if ok else "FAIL", *a, flush=True)

bus = Gio.bus_get_sync(Gio.BusType.SESSION)
def rd(path, iface, method, args=None):
    return bus.call_sync("org.gnome.Mutter.RemoteDesktop", path, iface, method, args, None, 0, 5000)
R = "org.gnome.Mutter.RemoteDesktop"
sess = rd("/org/gnome/Mutter/RemoteDesktop", R, "CreateSession").unpack()[0]
rd(sess, R + ".Session", "Start")
def key(code=30):
    for down in (True, False):
        rd(sess, R + ".Session", "NotifyKeyboardKeycode", GLib.Variant("(ub)", (code, down)))

Gtk.init()
win, pending, pressed = Gtk.Window(title="other app"), [None], [0]
ctl = Gtk.EventControllerKey()
clip = win.get_clipboard()
def on_key(*_):
    pressed[0] += 1
    if pending[0]:
        clip.set_content(pending[0]); pending[0] = None
    return True
ctl.connect("key-pressed", on_key); win.add_controller(ctl); win.present()
# A new session starts in the overview (and may show a welcome dialog): Escape closes both.
focused = False
for _ in range(8):
    key(1)
    if (focused := bool(wait(win.is_active, 1))): break
print("display:", type(win.get_display()).__name__, "| window focused:", focused, flush=True)
if not focused: sys.exit("test setup problem: no focus, clipboard not tested")

def lines(p):
    q = queue.Queue()
    threading.Thread(target=lambda: [q.put(l.split()) for l in p.stdout], daemon=True).start()
    return q
def pop(q):
    try: return q.get_nowait()
    except queue.Empty: return None

# Direction 1: Wayland app copies, hidden X11 client must see it.
w = subprocess.Popen([SPIKE, "watch"], stdout=subprocess.PIPE, text=True); q = lines(w)
wait(lambda: pop(q), 5)
cases = [(TEXT, b"hello"), (TEXT, VIET.encode()), ("text/html", b"<b>hi</b>"),
         ("text/uri-list", b"file:///tmp/a%20b.pdf\r\n")] + [("image/png", big(10 * MB)), (TEXT, big(10 * MB))] * 2
for mime, data in cases:
    pending[0] = Gdk.ContentProvider.new_for_bytes(mime, GLib.Bytes.new(data))
    t = time.time(); key(); got = None
    def match():
        global got
        while (l := pop(q)):
            got = l
            if l[0] == "GOT" and l[-1] == sha(data): return True
    ok = wait(match, 6)
    report(bool(ok), f"wayland->x11 {mime} {len(data)}B {1000*(time.time()-t):.0f}ms", "" if ok else f"last={got} keys={pressed[0]}")
w.kill(); w.wait()

# Direction 2: hidden X11 client owns the clipboard, focused Wayland app pastes.
def paste(mime, secs):
    out, done = bytearray(), []
    def chunk(s, r):
        try: b = s.read_bytes_finish(r).get_data()
        except GLib.Error as e: done.append(e.message); return
        if b: out.extend(b); s.read_bytes_async(MB, 0, None, chunk)
        else: done.append("eof")
    def opened(c, r):
        try: s, _ = c.read_finish(r)
        except GLib.Error as e: done.append(e.message); return
        s.read_bytes_async(MB, 0, None, chunk)
    clip.read_async([mime], 0, None, opened)
    wait(lambda: done, secs)
    return bytes(out), (done or ["timeout"])[0]

rev = [(TEXT, VIET.encode(), 65536), ("text/html", b"<i>x</i>", 65536), ("text/uri-list", b"file:///tmp/a\r\n", 65536)]
for ch in (65536, 262144, MB, 4 * MB):
    rev += [(TEXT, big(10 * MB), ch), ("image/png", big(10 * MB), ch)] * 3
for i, (mime, data, ch) in enumerate(rev):
    f = f"{TMP}/{i}"; open(f, "wb").write(data)
    changed = []; h = clip.connect("changed", lambda *_: changed.append(1))
    p = subprocess.Popen([SPIKE, "own", mime, f, str(ch)], stdout=subprocess.PIPE, text=True)
    seen = wait(lambda: changed and not clip.is_local() and clip.get_formats().contain_mime_type(mime), 4)
    t = time.time(); out, why = paste(mime, 5) if seen else (b"", "no offer")
    report(out == data, f"x11->wayland {mime} {len(data)}B chunk={ch} {1000*(time.time()-t):.0f}ms", "" if out == data else f"got {len(out)}B ({why})")
    clip.disconnect(h); p.kill(); p.wait(); os.unlink(f)
print("failures:", fails)
