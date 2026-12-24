"""Popup test: APP=path/to/rclipboard DRIVER=popup.py ./run.sh
Runs inside the isolated GNOME session. A focused GTK Wayland window plays the
'other app'; the Rust spike is the hidden X11 clipboard client."""
import hashlib, os, subprocess, sys, threading, queue, time, tempfile
import gi
gi.require_version("Gtk", "4.0"); gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gio, GLib, Gtk

APP, SHOT, TMP = os.environ["APP"], os.environ["SHOT"], tempfile.mkdtemp()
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


os.environ["RCLIPBOARD_HOME"] = TMP
os.makedirs(TMP, exist_ok=True); open(TMP + "/config.toml", "w").write("[network]\nport=47841\ndiscovery=false\n")
cli = lambda *a: subprocess.run([APP, *a], capture_output=True, text=True, timeout=10)
agent = subprocess.Popen([APP])
wait(lambda: cli("status").returncode == 0, 8)
for t in ("git push origin main", "Xin chào! Tiếng Việt: Đặng Thị Hữu, ưỡn ẹo", "address: 12 Trần Phú"):
    pending[0] = Gdk.ContentProvider.new_for_bytes(TEXT, GLib.Bytes.new(t.encode())); key(); wait(lambda: False, 0.4)
print(cli("status").stdout, flush=True)
Gio.bus_own_name_on_connection(bus, "org.gnome.SettingsDaemon.MediaKeys", 0, None, None)  # may take screenshots
def shot(name):
    if SHOT:
        wait(lambda: False, 0.5)
        bus.call_sync("org.gnome.Shell.Screenshot", "/org/gnome/Shell/Screenshot", "org.gnome.Shell.Screenshot", "Screenshot", GLib.Variant("(bbs)", (False, False, f"{SHOT}/{name}.png")), None, 0, 5000)
rss = lambda p: int(next(l for l in open(f"/proc/{p.pid}/status") if l.startswith("VmRSS")).split()[1]) // 1024

t = time.time(); p = subprocess.Popen([APP, "popup"])
report(bool(wait(lambda: not win.is_active(), 6)), f"popup takes keyboard focus after {1000*(time.time()-t):.0f}ms")
wait(lambda: False, 0.8); print("popup memory MB:", rss(p), "agent memory MB:", rss(agent)); shot("history")
for k in (34, 23, 20): key(k); wait(lambda: False, 0.1)
shot("search"); key(28)
report(wait(lambda: p.poll() is not None, 4) is not None, "Enter closes the popup")
wait(lambda: win.is_active() and not clip.is_local(), 4)
got = []
clip.read_text_async(None, lambda c, r: got.append(c.read_text_finish(r))); wait(lambda: got, 4)
report(got == ["git push origin main"], "typed search + Enter, then paste gives the old item:", got)
p = subprocess.Popen([APP, "popup"]); wait(lambda: not win.is_active(), 6); wait(lambda: False, 0.5); key(1)
report(bool(wait(lambda: p.poll() == 0, 4)), "Escape closes")
p = subprocess.Popen([APP, "popup", "--devices"]); wait(lambda: not win.is_active(), 6); cli("pair"); wait(lambda: False, 1.2); shot("devices"); p.kill(); p.wait()

os.environ["GSETTINGS_BACKEND"] = "keyfile"
g = lambda: [subprocess.run(["gsettings", "get", *a], capture_output=True, text=True).stdout.strip() for a in (("org.gnome.shell.keybindings", "toggle-message-tray"), ("org.gnome.settings-daemon.plugins.media-keys", "custom-keybindings"))]
before = g(); r = cli("setup", "--yes"); print(r.stdout + r.stderr, g()); cli("setup", "--yes")
P = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/rclipboard/"
saved = [subprocess.run(["gsettings", "get", P, k], capture_output=True, text=True).stdout.strip() for k in ("command", "binding")]
report(saved == [f"'\"{APP}\" popup'", "'<Super>v'"], "shortcut command and key are stored correctly", saved)
report("<Super>v" not in g()[0] and "rclipboard" in g()[1], "setup changes the shortcut (also when run twice)")
r = cli("setup", "--undo"); report(g() == before, "undo restores settings", r.stdout.strip(), g())
report(not os.path.exists(os.path.expanduser("~/.config/autostart/rclipboard.desktop")), "undo removes autostart")
cli("quit"); report(wait(lambda: agent.poll() is not None, 3) is not None, "quit works"); print("failures:", fails)
