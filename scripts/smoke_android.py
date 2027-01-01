#!/usr/bin/env python3
"""Goes through the app on a connected phone or emulator like a new person would: signs in, adds a
friend, then takes, captions, sends and opens a photo.

Needs scripts/test_server.sh running on this computer, and the `friend` example built, who sends
the photo back. Controls are found by their accessible names, so this also checks that a screen
reader can reach them. Fails on a crash, a missing step or a wrong picture, leaving screenshots
and the log behind.

Usage: smoke_android.py app.apk --friend path [--out folder] [--wait seconds-per-step]
"""

import argparse
import json
import os
import re
import struct
import subprocess
import sys
import time
import urllib.request
import xml.etree.ElementTree as ET
import zlib
from pathlib import Path

SERVER = "http://localhost:8008"
PASSWORD = "smoke-test-password"


def adb(*args: str, binary: bool = False, check: bool = True):
    done = subprocess.run(["adb", *args], capture_output=True, check=False)
    if check and done.returncode:
        raise RuntimeError(f"adb {' '.join(args)}: {done.stderr.decode(errors='replace').strip()}")
    return done.stdout if binary else done.stdout.decode(errors="replace")


class Failure(Exception):
    pass


class Screen:
    """What was on screen, sampled across the middle, where only the picture and caption are."""

    def __init__(self, raw: bytes):
        self.width, self.height = struct.unpack("<II", raw[:8])
        self.pixels = raw[len(raw) - self.width * self.height * 4 :]
        columns = [self.width * i // 32 for i in range(2, 31)]
        rows = [self.height * i // 200 for i in range(30, 160)]
        self.rows = [[self.at(x, y) for x in columns] for y in rows]

    def at(self, x: int, y: int) -> bytes:
        start = (y * self.width + x) * 4
        return self.pixels[start : start + 3]

    def contrast(self) -> int:
        """Between the darkest and brightest samples. An empty screen has none."""
        light = [sum(pixel) // 3 for row in self.rows for pixel in row]
        return max(light) - min(light)

    def differences(self, other: "Screen") -> list[float]:
        """How far apart each row is, from 0 to 255."""
        return [
            sum(abs(a - b) for one, two in zip(mine, theirs) for a, b in zip(one, two)) / len(mine) / 3
            for mine, theirs in zip(self.rows, other.rows)
        ]

    def changes(self, other: "Screen") -> list[tuple[float, float]]:
        """Bands that clearly differ, as percentages of the screen height."""
        bands: list[tuple[int, int]] = []
        for row, by in enumerate(self.differences(other), start=30):
            if by <= 12:
                continue
            if bands and row - bands[-1][1] <= 3:
                bands[-1] = (bands[-1][0], row)
            else:
                bands.append((row, row))
        return [(first / 2, (last + 1) / 2) for first, last in bands]

    def png(self) -> bytes:
        def chunk(kind: bytes, body: bytes) -> bytes:
            return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

        stride = self.width * 4
        lines = b"".join(b"\0" + self.pixels[y * stride : (y + 1) * stride] for y in range(self.height))
        header = struct.pack(">IIBBBBB", self.width, self.height, 8, 6, 0, 0, 0)
        return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(lines, 1)) + chunk(b"IEND", b"")


class Phone:
    def __init__(self, app: str, wait: float, out: Path):
        self.app, self.wait, self.out = app, wait, out
        self.shots = 0

    def until(self, what: str, attempt):
        deadline = time.monotonic() + self.wait
        while True:
            if self.app in adb("logcat", "-d", "-b", "crash"):
                raise Failure(f"the app crashed before: {what}")
            if f"ANR in {self.app}" in adb("logcat", "-d", "-s", "ActivityManager:E"):
                raise Failure(f"the app stopped responding before: {what}")
            if (found := attempt()) is not None:
                return found
            if time.monotonic() > deadline:
                raise Failure(f"never happened: {what}")
            time.sleep(0.5)

    def logged(self, what: str):
        """Waits for the camera layer to report something, and prints it: these are timings."""

        def look():
            lines = adb("logcat", "-d", "-s", "CameraLayer").splitlines()
            return next((line for line in lines if what in line), None)

        print("  " + self.until(what, look).split("CameraLayer: ")[-1])

    def visible(self, wanted):
        """The centres of everything on screen that `wanted` picks out."""
        return [(x, y) for x, y, _ in self.nodes(wanted)]

    def nodes(self, wanted):
        """The same, each with the node itself."""
        dump = adb("exec-out", "uiautomator", "dump", "/dev/tty", check=False)
        if "<hierarchy" not in dump:
            return []
        tree = ET.fromstring(dump[dump.index("<hierarchy") : dump.rindex(">") + 1])
        # A stalled home screen says so on top of the app. If it's the app itself that stalled,
        # `until` finds that in the log and fails, whatever happens to the dialog.
        for node in tree.iter("node"):
            if node.get("resource-id") == "android:id/aerr_wait":
                left, top, right, bottom = map(int, re.findall(r"-?\d+", node.get("bounds")))
                adb("shell", "input", "tap", str((left + right) // 2), str((top + bottom) // 2))
                print("  closed a dialog about something else not responding")
                return []
        found = []
        for node in tree.iter("node"):
            left, top, right, bottom = map(int, re.findall(r"-?\d+", node.get("bounds", "0 0 0 0")))
            if right > left and bottom > top and wanted(node):
                found.append(((left + right) // 2, (top + bottom) // 2, node))
        return found

    def find(self, name: str):
        """The centre of whatever has an accessible name matching the pattern `name`, if on screen."""
        labels = ("content-desc", "text", "hint")
        return next(iter(self.visible(lambda n: any(re.fullmatch(name, n.get(k, "").strip(), re.S) for k in labels))), None)

    def fill(self, position: int, of: int, text: str):
        """Fills a text field with key presses, which can stop arriving once there's a keyboard.
        Fields in a page are found by their order, because Android leaves out their names."""
        # Android turns them back on by itself now and then.
        for keyboard in adb("shell", "ime", "list", "-s").split():
            adb("shell", "ime", "disable", keyboard)

        def fields():
            return self.nodes(lambda n: n.get("class") == "android.widget.EditText")

        x, y, node = self.until(f"{of} text fields", lambda: found if len(found := fields()) == of else None)[position]
        empty = node.get("text", "")
        adb("shell", "input", "tap", str(x), str(y))
        time.sleep(1)
        adb("shell", "input", "text", f"'{text}'")
        last = None

        def complete():
            """Types whatever is missing, once what did arrive has stopped changing."""
            nonlocal last
            # Filling in one field can bring up more below it, so there's no counting them here.
            if len(found := fields()) <= position:
                return None
            node = found[position][2]
            there = node.get("text", "")
            there = "" if there == empty else there
            # Passwords show as dots.
            arrived = text[: len(there)] if node.get("password") == "true" else there
            if arrived == text and len(there) == len(text):
                return True
            if not text.startswith(arrived) or len(there) > len(text):
                raise Failure(f"typed “{text}” but the field has “{there}”")
            if there != last:
                last = there
                return None
            print(f"  only {len(there)} of {len(text)} characters arrived, typing the rest")
            if "mInputShown=true" in adb("shell", "dumpsys", "input_method"):
                adb("shell", "input", "keyevent", "BACK")
                time.sleep(1)
            adb("shell", "input", "text", f"'{text[len(there):]}'")
            last = None
            return None

        self.until(f"“{text}” in field {position + 1}", complete)
        print(f"  filled field {position + 1} of {of}")

    def tap(self, name: str):
        def still():
            """Where it is, once it has stopped moving."""
            first = self.find(name)
            return first if first and first == self.find(name) else None

        x, y = self.until(f"“{name}” on screen", still)
        adb("shell", "input", "tap", str(x), str(y))
        print(f"  tapped {name} at {x},{y}")

    def type(self, text: str):
        """Taps keys on Android's stock keyboard. Injected key presses are no substitute: they
        stop arriving once the on-screen keyboard attaches."""

        def keyboard():
            if "mInputShown=true" not in adb("shell", "dumpsys", "input_method"):
                return None
            found = re.search(r"touchable region=SkRegion\(\((\d+),(\d+),(\d+),(\d+)\)", adb("shell", "dumpsys", "window", "InputMethod"))
            return found and tuple(map(int, found.groups()))

        def settled():
            # It's reported as shown while still sliding up, when taps would land on the photo.
            before, frame = Screen(adb("exec-out", "screencap", binary=True)), keyboard()
            time.sleep(0.5)
            after = Screen(adb("exec-out", "screencap", binary=True))
            covered = "onShown" in adb("logcat", "-d", "-s", "ImeTracker")
            return frame if frame and covered and not after.changes(before) else None

        left, top, right, bottom = self.until("the keyboard", settled)
        # Each row: its keys, how far across the first one is, and how far down the row is.
        rows = [("qwertyuiop", 0.05, 0.27), ("asdfghjkl", 0.1, 0.49), ("zxcvbnm", 0.2, 0.7), (" ", 0.5, 0.9)]
        taps = []
        for key in text:
            keys, first, down = next(row for row in rows if key in row[0])
            across = first + keys.index(key) / 10
            taps.append(f"input tap {left + int((right - left) * across)} {top + int((bottom - top) * down)}")
        adb("shell", "; ".join(taps))
        print(f"  typed {text}")

    def see(self, name: str):
        self.until(f"“{name}” on screen", lambda: self.find(name))
        print(f"  saw {name}")

    def screenshot(self, name: str) -> Screen:
        time.sleep(1)
        screen = Screen(adb("exec-out", "screencap", binary=True))
        self.shots += 1
        (self.out / f"{self.shots}-{name}.png").write_bytes(screen.png())
        return screen


def expect(what: str, value: float, ok: bool):
    print(f"  {what}: {value:.1f}")
    if not ok:
        raise Failure(f"{what} was {value:.1f}")


def cold_starts(phone: Phone, times: int):
    """Starts from nothing, repeatedly: whatever goes wrong here goes wrong only sometimes."""
    for _ in range(times):
        adb("shell", "am", "force-stop", phone.app)
        adb("logcat", "-b", "all", "-c", check=False)
        adb("shell", "monkey", "-p", phone.app, "-c", "android.intent.category.LAUNCHER", "1")
        phone.logged("first live frame")
        phone.see("Take photo")


def camera_is_live(phone: Phone):
    phone.see("Take photo")
    contrast = phone.screenshot("camera").contrast()
    expect("contrast of the live camera", contrast, contrast > 20)


def interruptions(phone: Phone):
    """Things people do in the phone's settings that make Android rebuild every open screen."""
    navigation = "cmd overlay enable-exclusive --category com.android.internal.systemui.navbar."
    changes = [
        ("larger text", "settings put system font_scale 1.3", "settings put system font_scale 1.0"),
        ("another theme overlay", f"{navigation}gestural", f"{navigation}threebutton"),
        ("dark mode", "cmd uimode night yes", "cmd uimode night no"),
    ]
    for what, apply, undo in changes:
        print(f"  changing to {what} and back")
        for command in (apply, undo):
            adb("shell", command)
            time.sleep(2)
        camera_is_live(phone)
    rebuilt = [line for line in adb("logcat", "-d", "-b", "events").splitlines() if "wm_relaunch" in line and phone.app in line]
    if rebuilt:
        raise Failure(f"the screen was torn down: {rebuilt}")

    print("  leaving, with the phone told not to keep screens")
    adb("shell", "settings", "put", "global", "always_finish_activities", "1")
    adb("shell", "input", "keyevent", "HOME")
    time.sleep(3)
    adb("shell", "monkey", "-p", phone.app, "-c", "android.intent.category.LAUNCHER", "1")
    camera_is_live(phone)
    adb("shell", "settings", "put", "global", "always_finish_activities", "0")


def loop(phone: Phone):
    phone.tap("Take photo")
    phone.logged("shot 1 frozen")
    phone.logged("shot 1 ready")
    phone.see("Edit photo")
    plain = phone.screenshot("frozen")
    phone.tap("Edit photo")
    phone.type("hello there")
    typing = phone.screenshot("typing")
    print(f"  while typing, changed at {typing.changes(plain)} % down the screen")
    phone.see("Hello there")
    adb("shell", "input", "keyevent", "BACK")

    def one_bar():
        """The caption alone, once the keyboard has slid away."""
        screen = Screen(adb("exec-out", "screencap", binary=True))
        changes = screen.changes(plain)
        return (screen, changes) if len(changes) == 1 and changes[0][1] - changes[0][0] <= 10 else None

    captioned, changes = phone.until("the caption as a single bar across the photo", one_bar)
    print(f"  once typed, changed at {changes} % down the screen")
    phone.screenshot("captioned")
    bar = range(int(changes[0][0] * 2) - 30, int(changes[0][1] * 2) - 30)

    # The longest time, so that a slow emulator gets to look before it's gone.
    phone.tap("Visible for 5 seconds.*")
    phone.see("Visible for 10 seconds.*")
    phone.tap("Send to")
    phone.tap("robin.*")
    phone.screenshot("send-sheet")
    phone.tap("Send")
    phone.logged("shot 1 finished")

    phone.tap("Friends, 1 waiting")
    phone.see("robin.*New photo")
    phone.tap("robin.*New photo")
    tapped = time.monotonic()

    def opened():
        off = Screen(adb("exec-out", "screencap", binary=True)).differences(captioned)
        return off if sum(off) / len(off) < 6 else None

    off = phone.until("the opened photo matching what was sent", opened)
    print(f"  opened photo on screen within {time.monotonic() - tapped:.1f} s")
    phone.screenshot("viewing")
    expect("opened photo, average difference from what was sent", sum(off) / len(off), True)
    in_bar = sum(off[row] for row in bar) / len(bar)
    expect("the same within the caption", in_bar, in_bar < 12)
    # Our own photo was opened too, on the way.
    phone.see("robin.*Opened.*")
    phone.screenshot("gone")
    phone.tap("Back to camera")


def register(name: str):
    body = {"username": name, "password": PASSWORD, "auth": {"type": "m.login.dummy"}}
    request = urllib.request.Request(f"{SERVER}/_matrix/client/v3/register", json.dumps(body).encode(), method="POST")
    urllib.request.urlopen(request, timeout=30).close()


def launch(phone: Phone):
    adb("shell", "am", "force-stop", phone.app)
    adb("shell", "monkey", "-p", phone.app, "-c", "android.intent.category.LAUNCHER", "1")


def first_launch(phone: Phone):
    keyboards = adb("shell", "ime", "list", "-s").split()
    for keyboard in keyboards:
        adb("shell", "ime", "disable", keyboard)

    # The only step that needs the internet. Without the certificate setup in Tls.kt it fails.
    launch(phone)
    phone.see("Your Matrix server")
    phone.screenshot("welcome")
    phone.fill(0, 1, "matrix.org")
    phone.see("Continue to matrix.org")
    phone.screenshot("https")

    # Back to an empty first screen.
    launch(phone)
    phone.fill(0, 1, SERVER)
    phone.see("Sign in")
    phone.fill(1, 3, "ann")
    phone.fill(2, 3, PASSWORD)
    phone.tap("Sign in")
    phone.tap("Make a recovery key")
    phone.see("Save this key")
    phone.screenshot("recovery-key")
    phone.tap("I.ve saved it")
    phone.see("Take photo")

    phone.tap("Friends, 0 waiting")
    phone.tap("Add a friend")
    phone.fill(0, 1, "robin")
    phone.tap("Add robin")
    phone.see("Friends|Asked")
    phone.screenshot("added")
    phone.tap("Back")
    phone.see("robin.*No photos yet")
    phone.tap("Back to camera")

    for keyboard in keyboards:
        adb("shell", "ime", "enable", keyboard)
    adb("shell", "ime", "set", keyboards[0])


def explain(phone: Phone):
    """Leaves behind what's needed to work out a failure without the phone in hand."""
    contrast = phone.screenshot("failure").contrast()
    log = adb("logcat", "-d")
    (phone.out / "logcat.txt").write_text(log)
    dump = adb("exec-out", "uiautomator", "dump", "/dev/tty", check=False)
    pid = adb("shell", "pidof", phone.app, check=False).strip()
    ours = [line for line in log.splitlines() if f" {pid} " in line or "FATAL" in line or "ANR in" in line]
    print("\n".join([line[:240] for line in ours if not re.search("RustStdoutStderr: s_gl|unlockImpl|Gralloc3|EGL_emulation|CXCP|DeferrableSurface|MetadataImageReader|HWUI", line)][-80:]))
    # Only test images allow this. It shows what a stuck app is waiting for.
    adb("root", check=False)
    adb("wait-for-device")
    stacks = adb("shell", "debuggerd", "-j", pid or "0", check=False)
    main_thread = re.search(r'"main".*?(?:\n\n|\Z)', stacks, re.S)
    print("Main thread:", main_thread.group()[:3000] if main_thread else stacks[:500])
    print("Camera service:", adb("shell", "dumpsys", "-t", "5", "media.camera", check=False)[:600])
    print("Screen contrast:", contrast)
    print("App messages:", [line.split("RustStdoutStderr: ")[-1] for line in ours if "RustStdoutStderr" in line and "s_gl" not in line][-10:])
    print("On screen:", re.findall(r'(?:text|content-desc)="([^"]+)"', dump) or dump[:300])


def main() -> int:
    sys.stdout.reconfigure(line_buffering=True)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("apk", type=Path)
    parser.add_argument("--friend", type=Path, required=True)
    parser.add_argument("--out", type=Path, default=Path("smoke"))
    parser.add_argument("--wait", type=float, default=30)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)

    newest = max((Path(os.environ["ANDROID_HOME"]) / "build-tools").iterdir())
    app = subprocess.check_output([newest / "aapt2", "dump", "packagename", args.apk], text=True).strip()
    adb("uninstall", app, check=False)
    adb("install", str(args.apk))
    adb("shell", "pm", "grant", app, "android.permission.CAMERA")
    # On a slow machine the home screen can stall, and its dialog would cover the app. Crashes and
    # stalls in the app itself are read from the log instead.
    adb("shell", "settings", "put", "global", "hide_error_dialogs", "1")
    # Makes the server on this computer the phone's own localhost, the only place the app accepts
    # an unencrypted connection to.
    adb("reverse", "tcp:8008", "tcp:8008")
    register("ann")
    register("robin")
    diary = args.out / "friend.txt"
    friend = subprocess.Popen(
        [args.friend.resolve(), SERVER, "robin"], env={**os.environ, "FRIEND_PASSWORD": PASSWORD}, stdout=diary.open("w"), stderr=subprocess.STDOUT
    )
    phone = Phone(app, args.wait, args.out)
    try:
        first_launch(phone)
        cold_starts(phone, 5)
        interruptions(phone)
        cold_starts(phone, 1)
        loop(phone)
        phone.until("our friend hearing that their photo was opened", lambda: "opened the photo" in diary.read_text() or None)
    except (Failure, RuntimeError) as problem:
        explain(phone)
        print("Our friend:", diary.read_text())
        print(f"\nFAILED: {problem}", file=sys.stderr)
        return 1
    finally:
        friend.terminate()
    print(f"Passed. Screenshots are in {args.out}.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
