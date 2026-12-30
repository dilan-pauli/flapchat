#!/usr/bin/env python3
"""Runs the whole loop on a connected phone or emulator: shoot, caption, send, view, gone.

Controls are found by their accessible names, so this also checks that a screen reader can
reach them. Fails on any crash or missing step, leaving screenshots and the log behind.

Usage: smoke_android.py app.apk [--out folder] [--wait seconds-per-step]
"""

import argparse
import os
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path


def adb(*args: str, binary: bool = False, check: bool = True):
    done = subprocess.run(["adb", *args], capture_output=True, check=False)
    if check and done.returncode:
        raise RuntimeError(f"adb {' '.join(args)}: {done.stderr.decode(errors='replace').strip()}")
    return done.stdout if binary else done.stdout.decode(errors="replace")


class Failure(Exception):
    pass


class Phone:
    def __init__(self, app: str, wait: float, out: Path):
        self.app, self.wait, self.out = app, wait, out
        self.shots = 0

    def until(self, what: str, attempt):
        deadline = time.monotonic() + self.wait
        while True:
            if self.app in adb("logcat", "-d", "-b", "crash"):
                raise Failure(f"the app crashed before: {what}")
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

    def find(self, name: str):
        """The centre of the control whose name starts with `name`, if it's on screen."""
        dump = adb("exec-out", "uiautomator", "dump", "/dev/tty", check=False)
        if "<hierarchy" not in dump:
            return None
        tree = ET.fromstring(dump[dump.index("<hierarchy") : dump.rindex(">") + 1])
        for node in tree.iter("node"):
            label = node.get("content-desc") or node.get("text") or ""
            left, top, right, bottom = map(int, re.findall(r"-?\d+", node.get("bounds", "0 0 0 0")))
            if label.startswith(name) and right > left and bottom > top:
                return (left + right) // 2, (top + bottom) // 2
        return None

    def tap(self, name: str):
        x, y = self.until(f"“{name}” on screen", lambda: self.find(name))
        adb("shell", "input", "tap", str(x), str(y))
        print(f"  tapped {name}")

    def screenshot(self, name: str):
        time.sleep(1)
        self.shots += 1
        (self.out / f"{self.shots}-{name}.png").write_bytes(adb("exec-out", "screencap", "-p", binary=True))


def loop(phone: Phone):
    phone.logged("first live frame")
    phone.until("the camera screen", lambda: phone.find("Take photo"))
    phone.screenshot("camera")

    phone.tap("Take photo")
    phone.logged("shot 1 frozen")
    phone.logged("shot 1 ready")
    phone.tap("Edit photo")
    time.sleep(2)
    adb("shell", "input", "text", "hello%sfrom%sthe%ssmoke%stest")
    phone.screenshot("typing")
    adb("shell", "input", "keyevent", "BACK")
    phone.screenshot("captioned")

    phone.tap("Send to")
    phone.tap("Robin")
    phone.screenshot("send-sheet")
    phone.tap("Send")
    phone.logged("shot 1 finished")

    phone.tap("Inbox, 1 waiting")
    phone.tap("R Robin")
    phone.screenshot("viewing")
    phone.until("the snap to be gone", lambda: phone.find("Nothing waiting"))
    phone.screenshot("burned")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("apk", type=Path)
    parser.add_argument("--out", type=Path, default=Path("smoke"))
    parser.add_argument("--wait", type=float, default=30)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)

    newest = max((Path(os.environ["ANDROID_HOME"]) / "build-tools").iterdir())
    app = subprocess.check_output([newest / "aapt2", "dump", "packagename", args.apk], text=True).strip()
    adb("uninstall", app, check=False)
    adb("install", str(args.apk))
    adb("shell", "pm", "grant", app, "android.permission.CAMERA")
    adb("logcat", "-b", "all", "-c", check=False)
    adb("shell", "monkey", "-p", app, "-c", "android.intent.category.LAUNCHER", "1")

    phone = Phone(app, args.wait, args.out)
    try:
        loop(phone)
    except (Failure, RuntimeError) as problem:
        phone.screenshot("failure")
        log = adb("logcat", "-d")
        (args.out / "logcat.txt").write_text(log)
        (args.out / "screen.xml").write_text(adb("exec-out", "uiautomator", "dump", "/dev/tty", check=False))
        useful = re.compile(r"FATAL|AndroidRuntime|CameraLayer|CameraX|Tauri|chromium|RustStd|DEBUG +:")
        print("\n".join([line for line in log.splitlines() if useful.search(line)][-60:]))
        print(f"\nFAILED: {problem}", file=sys.stderr)
        return 1
    print(f"Passed. Screenshots are in {args.out}.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
