#!/usr/bin/env python3
"""Runs an app in a real window, in a Wayland desktop of its own with no screen, and works it as a person would.

  tools/wayland.py [app] [WxH][@scale] COMMAND...     `help` lists the commands
  tools/wayland.py check [FOLDER]                     tests what only a real window can, leaving pictures

Needs: sway grim wtype wl-clipboard at-spi2-core gir1.2-atspi-2.0 python3-gi python3-pil libwayland-dev, `pip install
pywayland`, a Vulkan driver, and the Python those packages are for.
"""
import os, sys, re, time, subprocess, tempfile, pathlib, shutil, http.server, threading, json

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent
HELP = """\
click|double|hover NAME · type TEXT · key KEY (ctrl+a, Return, BackSpace) · compose TEXT · commit TEXT
move X Y · down · up · middle · wheel NOTCHES · pad DY [STEPS] · padup · copy TEXT · paste
size WxH · scale N · dark|still on|off · text N · wait MS
shot FILE.png · see
NAME is a label, or role:label. Everything goes through the desktop: the app can't tell.
"""

if "OI_DESKTOP" not in os.environ:
    # A session bus and a home of our own.
    home = tempfile.mkdtemp(prefix="oi-")
    os.chmod(home, 0o700)
    env = dict(os.environ, OI_DESKTOP=home, XDG_RUNTIME_DIR=home, XDG_DATA_HOME=home + "/data", XDG_CONFIG_HOME=home + "/config", XDG_CACHE_HOME=home + "/cache", NO_AT_BRIDGE="0")
    for k in ("WAYLAND_DISPLAY", "DISPLAY", "WAYLAND_SOCKET", "AT_SPI_BUS_ADDRESS"): env.pop(k, None)
    code = subprocess.run(["dbus-run-session", "--", sys.executable, __file__, *sys.argv[1:]], env=env).returncode
    shutil.rmtree(home, ignore_errors=True)
    sys.exit(code)

import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Gio, GLib

HOME = pathlib.Path(os.environ["OI_DESKTOP"])


def portal():
    """Stands in for the desktop's settings. Reads `name value` lines."""
    values = {("org.freedesktop.appearance", "color-scheme"): GLib.Variant("u", 2)}
    xml = """<node><interface name="org.freedesktop.portal.Settings">
      <method name="Read"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method>
      <signal name="SettingChanged"><arg type="s"/><arg type="s"/><arg type="v"/></signal></interface></node>"""
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)

    def call(_c, _s, _p, _i, _m, args, reply):
        v = values.get(tuple(args.unpack()))
        if v is None: return reply.return_dbus_error("org.freedesktop.portal.Error.NotFound", "no such setting")
        reply.return_value(GLib.Variant("(v)", (GLib.Variant("v", v),)))
    where = "/org/freedesktop/portal/desktop"
    bus.register_object(where, Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0], call, None, None)
    Gio.bus_own_name_on_connection(bus, "org.freedesktop.portal.Desktop", 0, lambda *_: print("ready", flush=True), None)
    names = {"dark": ("org.freedesktop.appearance", "color-scheme", lambda v: GLib.Variant("u", 1 if v == "on" else 2)),
             "still": ("org.gnome.desktop.interface", "enable-animations", lambda v: GLib.Variant("b", v != "on")),
             "text": ("org.gnome.desktop.interface", "text-scaling-factor", lambda v: GLib.Variant("d", float(v)))}

    def line(*_):
        l = sys.stdin.readline().split()
        if not l: loop.quit(); return False
        space, key, make = names[l[0]]
        values[space, key] = make(l[1])
        bus.emit_signal(None, where, "org.freedesktop.portal.Settings", "SettingChanged", GLib.Variant("(ssv)", (space, key, make(l[1]))))
        return True
    loop = GLib.MainLoop()
    GLib.io_add_watch(sys.stdin, GLib.IO_IN | GLib.IO_HUP, line)
    loop.run()


def protocols():
    """Python bindings for the two protocols that let a program be a mouse and an input method."""
    out = HOME / "wl"
    subprocess.run([sys.executable, "-m", "pywayland.scanner", "-i", "/usr/share/wayland/wayland.xml", *map(str, sorted((HERE / "protocols").glob("*.xml"))), "-o", str(out / "wl")], check=True, stderr=subprocess.DEVNULL)
    (out / "wl/__init__.py").touch()
    sys.path.insert(0, str(out))


class Desktop:
    def __init__(self, scale=1.0, size=(800, 700)):
        self.running, self.scale, self.size = [], scale, size
        config = HOME / "sway"
        config.write_text("default_border none\nfocus_follows_mouse no\nseat * hide_cursor 1\nfont pango:sans 1\n")
        env = dict(os.environ, WLR_BACKENDS="headless", WLR_LIBINPUT_NO_DEVICES="1", WLR_RENDERER="pixman", WLR_HEADLESS_OUTPUTS="1", SWAYSOCK=str(HOME / "sway.sock"))
        self.start(["sway", "-c", str(config)], env=env, stderr=open(HOME / "sway.log", "w"))
        os.environ["SWAYSOCK"] = str(HOME / "sway.sock")
        self.until(lambda: (HOME / "wayland-1").exists() and (HOME / "sway.sock").exists(), "sway starts")
        os.environ["WAYLAND_DISPLAY"] = "wayland-1"
        self.output()
        self.settings = self.start([sys.executable, __file__, "--portal"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        assert self.settings.stdout.readline() == "ready\n"
        # Without someone who needs it, apps don't describe themselves.
        from gi.repository import Atspi
        self.atspi = Atspi
        bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        for p in ("IsEnabled", "ScreenReaderEnabled"):
            bus.call_sync("org.a11y.Bus", "/org/a11y/bus", "org.freedesktop.DBus.Properties", "Set", GLib.Variant("(ssv)", ("org.a11y.Status", p, GLib.Variant("b", True))), None, 0, 5000, None)
        Atspi.init()
        protocols()
        self.devices()
        # Typing brings a keyboard and takes it away again. With one plugged in throughout, no key comes before it's noticed.
        self.start(["wtype", "-s", "3600000", ""])

    def start(self, args, **k):
        p = subprocess.Popen(args, **k)
        self.running.append(p)
        return p

    def close(self):
        # Let go of the desktop before it goes, as pywayland otherwise trips over what's left.
        self.pointer.destroy(); self.input.destroy()
        self.wl.roundtrip(); self.wl.disconnect()
        for p in reversed(self.running):
            if p.poll() is None: p.terminate()
        for p in self.running:
            try: p.wait(3)
            except subprocess.TimeoutExpired: p.kill()

    @staticmethod
    def until(f, what, seconds=8):
        end = time.time() + seconds
        while time.time() < end:
            if v := f(): return v
            time.sleep(0.02)
        raise AssertionError(f"timed out: {what}")

    def sway(self, *c): return subprocess.run(["swaymsg", *c], check=True, capture_output=True, text=True).stdout

    def output(self):
        # In device pixels, so that the window is `size` at any scale.
        (w, h), k = self.size, self.scale
        self.sway(f"output HEADLESS-1 mode --custom {round(w * k)}x{round(h * k)}@60Hz scale {k}")

    def devices(self):
        from pywayland.client import Display
        from wl.wayland import WlSeat
        from wl.wlr_virtual_pointer_unstable_v1 import ZwlrVirtualPointerManagerV1
        from wl.input_method_unstable_v2 import ZwpInputMethodManagerV2
        self.wl = Display(); self.wl.connect()
        got = {}

        def found(reg, name, kind, version):
            for k in (WlSeat, ZwlrVirtualPointerManagerV1, ZwpInputMethodManagerV2):
                if k.name == kind: got[kind] = reg.bind(name, k, min(version, k.version))
        reg = self.wl.get_registry()
        reg.dispatcher["global"] = found
        self.wl.roundtrip()
        self.pointer = got["zwlr_virtual_pointer_manager_v1"].create_virtual_pointer(got["wl_seat"])
        self.input = got["zwp_input_method_manager_v2"].get_input_method(got["wl_seat"])
        self.writing, self.serial = False, 0

        def done(_): self.serial += 1
        self.input.dispatcher["activate"] = lambda _: setattr(self, "writing", True)
        self.input.dispatcher["deactivate"] = lambda _: setattr(self, "writing", False)
        self.input.dispatcher["done"] = done
        self.wl.roundtrip()

    def now(self): return int(time.monotonic() * 1000) & 0xffffffff

    def frame(self): self.pointer.frame(); self.wl.roundtrip(); time.sleep(0.016)

    # --- what a person does
    def move(self, x, y): self.pointer.motion_absolute(self.now(), int(x * 16), int(y * 16), self.size[0] * 16, self.size[1] * 16); self.frame()
    def button(self, on, which=0x110): self.pointer.button(self.now(), which, int(on)); self.frame()
    def press(self, which=0x110): self.button(True, which); self.button(False, which)
    def wheel(self, notches): self.pointer.axis_source(0); self.pointer.axis_discrete(self.now(), 0, 15.0 * notches, notches); self.frame()
    def pad(self, dy, steps=1):
        for _ in range(steps): self.pointer.axis_source(1); self.pointer.axis(self.now(), 0, dy); self.frame()
    def padup(self): self.pointer.axis_source(1); self.pointer.axis_stop(self.now(), 0); self.frame()
    def type(self, text): subprocess.run(["wtype", text], check=True)
    def key(self, combo):
        *mods, k = combo.split("+")
        subprocess.run(["wtype", *[a for m in mods for a in ("-M", m)], "-k", k, *[a for m in mods for a in ("-m", m)]], check=True)
    def compose(self, text, commit=False):
        def ready(): self.wl.roundtrip(); return self.writing
        self.until(ready, "a text field asks for an input method")
        if commit: self.input.commit_string(text)
        else: self.input.set_preedit_string(text, len(text.encode()), len(text.encode()))
        self.input.commit(self.serial)
        self.wl.roundtrip()
    def copy(self, text, primary=False): self.start(["wl-copy", *(["-p"] if primary else []), "--foreground", text], stderr=subprocess.DEVNULL); time.sleep(0.15)
    def paste(self, primary=False): return subprocess.run(["wl-paste", "-n", *(["-p"] if primary else [])], capture_output=True, text=True, timeout=5).stdout
    def set(self, name, value): self.settings.stdin.write(f"{name} {value}\n"); self.settings.stdin.flush()

    # --- what a person sees
    def shot(self, path=None):
        path = path or HOME / "shot.png"
        subprocess.run(["grim", "-s", str(self.scale), str(path)], check=True)
        return path
    def image(self):
        from PIL import Image
        return Image.open(self.shot()).convert("RGB")
    def still(self):
        """A picture, once nothing moves. The caret's blinking doesn't count."""
        from PIL import ImageChops
        def same():
            a = self.image(); time.sleep(0.1); b = self.image()
            box = ImageChops.difference(a, b).getbbox()
            return b if box is None or box[2] - box[0] <= 4 * self.scale else None
        return self.until(same, "it comes to rest")

    def open(self, app):
        self.app = self.start([str(ROOT / "target" / os.environ.get("PROFILE", "debug") / app)])
        self.until(lambda: self.app.poll() is None and self.see(), f"{app} describes itself", 20)

    def see(self):
        """Everything the app says is there: (role, name, x, y, w, h, states)."""
        A, out = self.atspi, []
        def go(n):
            for i in range(n.get_child_count()):
                c = n.get_child_at_index(i)
                if c is None: continue
                r = c.get_extents(A.CoordType.WINDOW)
                st = c.get_state_set()
                states = [s for s, k in (("checked", A.StateType.CHECKED), ("focused", A.StateType.FOCUSED)) if st.contains(k)]
                role = c.get_role_name()
                name = c.get_name() or ""
                if role in ("entry", "text", "label"):
                    t = c.get_text_iface()
                    if t: value = A.Text.get_text(t, 0, -1); name = value if role == "label" else name; states += [f"={value}"] if role != "label" else []
                k = self.scale
                out.append((role, name, r.x / k, r.y / k, r.width / k, r.height / k, states))
                go(c)
        d = A.get_desktop(0)
        d.clear_cache()
        for i in range(d.get_child_count()):
            a = d.get_child_at_index(i)
            if a is None: continue
            a.clear_cache()
            for j in range(a.get_child_count()): go(a.get_child_at_index(j))
        return out
    def find(self, query):
        role, _, name = query.rpartition(":")
        role = {"button": "push button", "checkbox": "check box"}.get(role, role)
        try: all = [n for n in self.see() if not role or n[0] in (role, role.replace("push ", ""))]
        except GLib.Error: return None
        return next((n for n in all if n[1] == name), None) or next((n for n in all if name.lower() in n[1].lower()), None)
    def get(self, query): return self.until(lambda: self.find(query), f"{query!r} appears")
    def gone(self, query): self.until(lambda: not self.find(query), f"{query!r} goes")
    def hover(self, query): n = self.get(query); self.move(n[2] + n[4] / 2, n[3] + n[5] / 2)
    def click(self, query): self.hover(query); self.press()

    def command(self, line):
        verb, _, rest = line.partition(" ")
        n = [float(v) for v in re.findall(r"-?\d+(?:\.\d+)?", rest)]
        match verb:
            case "click": self.click(rest)
            case "double": self.hover(rest); self.press(); self.press()
            case "hover": self.hover(rest)
            case "type": self.type(rest)
            case "key": self.key(rest)
            case "compose" | "commit": self.compose(rest, verb == "commit")
            case "move": self.move(*n)
            case "down" | "up": self.button(verb == "down")
            case "middle": self.press(0x112)
            case "wheel": self.wheel(int(n[0]))
            case "pad": self.pad(n[0], int(n[1]) if len(n) > 1 else 1)
            case "padup": self.padup()
            case "copy": self.copy(rest)
            case "paste": print(self.paste())
            case "size": self.size = (int(n[0]), int(n[1])); self.output()
            case "scale": self.scale = n[0]; self.output()
            case "dark" | "still" | "text": self.set(verb, rest)
            case "wait": time.sleep(n[0] / 1000)
            case "shot": self.still(); self.shot(rest); print("wrote", rest)
            case "see":
                for r, name, x, y, w, h, st in self.see(): print(f"{r} {name!r} at {x:.0f},{y:.0f} {w:.0f}x{h:.0f}", *st)
            case _: sys.exit(f"no command `{verb}`.\n{HELP}")


def main():
    args = sys.argv[1:]
    if args == ["--portal"]: return portal()
    if not args or args[0] == "help": return print(__doc__, HELP, sep="\n")
    if args[0] == "check":
        sys.path.insert(0, str(HERE))
        import wayland_check
        return wayland_check.run(Desktop, pathlib.Path(args[1] if len(args) > 1 else "shots"))
    app = args.pop(0)
    size, scale = (800, 700), 1.0
    if args and (m := re.fullmatch(r"(?:(\d+)x(\d+))?(?:@([\d.]+))?", args[0])):
        args.pop(0)
        if m[1]: size = (int(m[1]), int(m[2]))
        if m[3]: scale = float(m[3])
    d = Desktop(scale, size)
    try:
        d.open(app)
        for a in args: d.command(a)
    finally: d.close()


if __name__ == "__main__":
    main()
    # Python tears the bindings down in any order, which can crash long after everything's done.
    sys.stdout.flush()
    os._exit(0)
