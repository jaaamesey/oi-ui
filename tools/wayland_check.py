"""What `tools/wayland.py check` tests: the parts between an app and the desktop."""
import os, pathlib, subprocess, time, zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent


def run(Desktop, shots):
    from PIL import Image, ImageChops
    shots.mkdir(parents=True, exist_ok=True)
    d = Desktop()
    agent = ROOT / "target" / os.environ.get("PROFILE", "debug") / "agent"
    saved = pathlib.Path(os.environ["XDG_DATA_HOME"]) / "todomvc/todos"
    began = time.time()

    def step(what): print(f"{time.time() - began:5.1f}s  {what}", flush=True)
    def todos(want): d.until(lambda: saved.exists() and saved.read_text().split("\n") == want, f"{want} is saved, not {saved.read_text() if saved.exists() else None!r}")
    def field(want): d.until(lambda: (n := d.find("entry:")) and f"={want}" in n[6] or (want == "" and n and "=" in n[6]), f"the field says {want!r}, not {d.find('entry:')}")

    try:
        t = time.time()
        d.open("todomvc")
        step(f"opened in {time.time() - t:.2f}s")
        for t in ("Buy milk", "Walk the dog", "Water plants"): d.type(t); field(t); d.key("Return")
        todos(["-Buy milk", "-Walk the dog", "-Water plants"])
        d.click("checkbox:Walk the dog"); todos(["-Buy milk", "xWalk the dog", "-Water plants"])
        step("typing and clicking")
        home = d.get("entry:")[2:6]

        # Every pixel ought to be the one the headless renderer has, at any scale, and changing scale while open.
        for scale in (2, 1.5, 1.25, 1, 1.75):
            d.scale = scale; d.output(); d.move(5, 5)
            size, alone = (round(800 * scale), round(700 * scale)), pathlib.Path(os.environ["OI_DESKTOP"]) / "alone.png"
            d.until(lambda: d.image().size == size, "the screen changes")
            args = ["type Buy milk", "key Enter", "type Walk the dog", "key Enter", "type Water plants", "key Enter", "click Checkbox:Walk the dog", "move 1.25 1.25", "wait 1000", f"shot {alone}"]
            subprocess.run([agent, f"200x175@{scale * 4}", *args], check=True, stdout=subprocess.DEVNULL)

            def same():
                off = ImageChops.difference(d.image(), Image.open(alone).convert("RGB")).convert("L").point(lambda v: 255 if v > 3 else 0)
                box = off.getbbox()
                # All but the caret, wherever it is in its blinking.
                return box is None or box[2] - box[0] <= 2 * scale + 2
            try: d.until(same, f"scale {scale} looks as it should")
            except AssertionError: d.shot(shots / "native-wrong.png"); Image.open(alone).save(shots / "native-right.png"); raise
        step("the right pixels at scales 1, 1.25, 1.5, 1.75 and 2")
        d.scale = 1; d.output(); d.until(lambda: d.get("entry:")[2:6] == home, "back at scale 1")

        d.click("entry:What needs"); d.type("one two three")
        d.key("ctrl+Left"); d.key("ctrl+shift+Left"); d.key("ctrl+x"); field("one three")
        assert d.paste() == "two ", d.paste()
        d.key("End"); d.copy(" and\nfour"); d.key("ctrl+v"); field("one three and four")
        d.key("ctrl+z"); field("one three")
        d.key("ctrl+z"); field("one two three")
        d.key("ctrl+shift+z"); field("one three")
        d.key("ctrl+a"); d.key("ctrl+c"); d.until(lambda: d.paste() == "one three", "copies")
        d.key("BackSpace"); field("")
        d.copy("by mouse", primary=True); d.hover("entry:What needs"); d.press(0x112); field("by mouse")
        d.key("ctrl+a"); d.key("Delete")
        step("clipboard, undo and the middle button")

        d.compose("ni"); field("ni"); d.compose("nihao"); field("nihao"); d.shot(shots / "native-compose.png")
        d.compose("你好", commit=True); field("你好"); d.key("ctrl+z"); field("")
        for t in ("你好", "สวัสดีชาวโลก", "नमस्ते दुनिया", "안녕하세요 세계", "שלום עולם", "مرحبا بالعالم", "Party 🎉 👨‍👩‍👧 🇸🇪"): d.compose(t, commit=True); field(t); d.key("Return"); field("")
        d.get("Party"); time.sleep(0.5); d.still(); d.shot(shots / "native-scripts.png")
        step("an input method, and other scripts")

        for i in range(12): d.type(f"Another {i}"); d.key("Return")
        d.until(lambda: len(saved.read_text().split("\n")) == 22, "all are saved")
        top = lambda: d.get("heading:todos")[3]
        d.get("label:Another 11"); d.still(); home = top()
        d.move(400, 400); d.pad(-400, 8); d.padup(); d.still(); d.until(lambda: top() == home, "back at the top")
        blank = lambda: next((y for y in range(100, 400) if (p := d.image()).getpixel((400, y)) == (255, 255, 255)), None)
        card = blank()
        d.pad(-12, 12); stretched = blank()
        assert stretched > card + 10, f"fingers pull it past the top: {card} to {stretched}"
        d.padup(); d.until(lambda: blank() == card, "it springs back")
        d.pad(12, 8); at_lift = d.image(); d.padup(); time.sleep(0.15)
        assert ImageChops.difference(at_lift, d.image()).getbbox(), "it glides on"
        d.still(); d.pad(-400, 8); d.padup(); d.until(lambda: top() == home, "and back"); d.wheel(2)
        d.until(lambda: top() == home - 200, "a wheel goes in notches")
        d.wheel(-9)
        step("trackpad and wheel")

        d.wheel(20); d.until(lambda: d.get("button:Completed")[3] < 650, "to the end"); d.click("button:Completed"); d.gone("label:Buy milk")
        d.key("alt+Left"); d.get("label:Buy milk"); d.move(400, 400); d.wheel(-20)
        light = d.image().getpixel((3, 3)); d.set("dark", "on"); d.until(lambda: sum(d.image().getpixel((3, 3))) < 90 < sum(light), "goes dark with the desktop")
        d.move(5, 5); d.still(); d.shot(shots / "native-dark.png")
        small = d.get("heading:todos")[5]; d.set("text", "1.5"); d.until(lambda: d.get("heading:todos")[5] > small * 1.3, "takes the desktop's text size"); d.set("text", "1")
        d.until(lambda: d.get("heading:todos")[5] == small, "and gives it back")
        box = next(n for n in objects(d) if n.get_name() == "Buy milk" and "check" in n.get_role_name())
        box.get_action_iface().do_action(0); d.until(lambda: saved.read_text().startswith("xBuy milk"), "a screen reader can press things")
        d.size = (420, 640); d.output(); d.until(lambda: d.get("heading:todos")[2] < 200, "resizes"); d.still(); d.shot(shots / "native-narrow.png")
        step("going back, dark mode, text size, a screen reader, resizing")

        ticks = lambda: sum(map(int, open(f"/proc/{d.app.pid}/stat").read().rsplit(")")[1].split()[11:13])) * 10
        t = ticks(); time.sleep(2); busy = (ticks() - t) / 2
        assert busy < 60, f"doing nothing takes {busy} ms a second"
        before = saved.read_text()
        d.sway("[app_id=todomvc] kill"); assert d.app.wait(5) == 0
        # What the driver compiled is kept after its checksum, and a damaged file of it is made anew.
        kept, = (pathlib.Path(os.environ["XDG_CACHE_HOME"]) / "todomvc").iterdir()
        fine = lambda: (b := kept.read_bytes())[:4] == zlib.crc32(b[4:]).to_bytes(4, "little")
        assert fine(); b = kept.read_bytes(); kept.write_bytes(b[:-1] + bytes([b[-1] ^ 1])); assert not fine()
        d.open("todomvc"); d.get("Party"); assert saved.read_text() == before and fine()
        d.sway("[app_id=todomvc] kill"); assert d.app.wait(5) == 0
        step(f"idles at {busy:.0f} ms a second, closes, and remembers")

        d.size, d.scale = (800, 1000), 1.5; d.output(); d.open("gallery")
        d.get("Hills at dawn."); d.still(); d.shot(shots / "native-pictures.png")
        sun = d.get("image:Dawn"); p = d.image().getpixel((round((sun[2] + sun[4] * 0.694) * 1.5), round((sun[3] + sun[5] * 0.467) * 1.5)))
        assert all(abs(a - b) < 24 for a, b in zip(p, (255, 250, 235))), f"the sun is {p}"
        step("pictures")
        d.sway("[app_id=gallery] kill"); assert d.app.wait(5) == 0

        d.size, d.scale = (800, 700), 1.5; d.output(); d.open("virtualisation")
        d.get("button:Async scrolling on"); d.still()
        d.click("button:Async scrolling on"); d.get("button:Async scrolling off"); d.still()
        # The app has the first thread to itself, so that says whether it's busy.
        busy = lambda: open(f"/proc/{d.app.pid}/task/{d.app.pid}/stat").read().rsplit(")")[1].split()[0] == "R"
        def frozen(scroll):
            """What's on screen after scrolling while the app is busy, and once it has caught up."""
            d.click("button:Freeze the app"); d.move(400, 400); time.sleep(0.2)
            assert busy(), "it's frozen"
            before = d.image(); scroll(); time.sleep(0.3); during = d.image()
            assert busy(), "it's frozen for long enough"
            d.until(lambda: not busy(), "it's no longer frozen", 60); d.still()
            return before, during, d.image()
        away = (0, 210, 1200, 1050)  # From the toolbars.
        same = lambda a, b: ImageChops.difference(a.crop(away), b.crop(away)).convert("L").point(lambda v: 255 if v > 3 else 0).getbbox() is None
        before, during, after = frozen(lambda: d.wheel(2))
        assert same(before, during) and not same(before, after), "without async scrolling, it waits for the app"
        d.click("button:Async scrolling off"); d.get("button:Async scrolling on"); d.move(400, 400); time.sleep(1); d.still()
        before, during, after = frozen(lambda: d.wheel(3))
        d.shot(shots / "native-apart.png"); during.save(shots / "native-frozen.png")
        assert not same(before, during), "with it, it doesn't"
        assert same(during, after), "and the app puts it in the same place"
        before, during, after = frozen(lambda: (d.pad(12, 8), d.padup()))
        assert not same(before, during), "fingers on a trackpad scroll it too"
        # Far past what there is: nothing shows there yet, and then it does.
        before, during, after = frozen(lambda: [d.wheel(15) for _ in range(6)])
        during.save(shots / "native-past.png")
        plain = lambda i: len(set(i.crop((0, 210, 1180, 1050)).resize((60, 60)).getdata())) == 1
        assert plain(during) and not plain(after), "there's nothing where the app hasn't drawn yet"
        d.click("button:Async scrolling on"); d.get("button:Async scrolling off"); d.move(400, 400); time.sleep(0.5); d.still()
        assert same(after, d.image()), "it looks the same in one piece"
        step("scrolls on while the app is frozen")
    except BaseException:
        try: d.shot(shots / "native-failed.png"); print(*d.see(), sep="\n")
        except Exception: pass
        raise
    finally: d.close()
    print("ok")


def objects(d):
    def go(n):
        for i in range(n.get_child_count()):
            if c := n.get_child_at_index(i): yield c; yield from go(c)
    return list(go(d.atspi.get_desktop(0)))
