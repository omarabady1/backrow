#!/usr/bin/env python3
"""Hosts a party on an emulator, as a person would: chat, who's here, removing someone, the end.

check_party.py APK FRIEND PICTURES      (a room server has to be on port 8787)
"""
import base64
import io
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image

apk, friend, pictures = sys.argv[1:]
package = "app.backrow.test"
activity = f"{package}/app.backrow.compose.MovieActivity"
server = "http://127.0.0.1:8787"
sample = str(Path(__file__).parent.parent / "sample/sample.mkv")
pictures = Path(pictures)
pictures.mkdir(parents=True, exist_ok=True)
problems = []


def adb(*args, **more):
    done = subprocess.run(["adb", *args], capture_output=True, timeout=90, **more)
    return done.stdout


def shell(line):
    return adb("shell", line).decode(errors="replace")


def picture(name):
    image = Image.open(io.BytesIO(adb("exec-out", "screencap", "-p"))).convert("RGB")
    image.save(pictures / f"{name}.png")
    small = image.copy()
    small.thumbnail((760, 760))
    out = io.BytesIO()
    small.save(out, "JPEG", quality=62)
    print(f"PICTURE {name} {base64.b64encode(out.getvalue()).decode()}", flush=True)
    return image


def nodes():
    """What a screen reader finds: words, and where they are."""
    for _ in range(4):
        shell("uiautomator dump /sdcard/ui.xml")
        raw = adb("exec-out", "cat", "/sdcard/ui.xml")
        try:
            tree = ET.fromstring(raw)
        except ET.ParseError:
            time.sleep(1)
            continue
        found = []
        for node in tree.iter("node"):
            words = node.get("text") or node.get("content-desc") or ""
            box = [int(n) for n in re.findall(r"-?\d+", node.get("bounds", ""))]
            if words and len(box) == 4:
                found.append((words, ((box[0] + box[2]) // 2, (box[1] + box[3]) // 2)))
        if found:
            return found
        time.sleep(1)
    return []


def size():
    image = Image.open(io.BytesIO(adb("exec-out", "screencap", "-p")))
    return image.size


def tap(label, tries=6):
    found = []
    for _ in range(tries):
        found = nodes()
        for words, (x, y) in found:
            if words.lower() == label.lower():
                shell(f"input tap {x} {y}")
                time.sleep(1.2)
                return True
        time.sleep(1)
    problems.append(f"no '{label}' on screen, only {[words for words, _ in found][:30]}")
    return False


def shows(*labels):
    found = " | ".join(words for words, _ in nodes()).lower()
    for label in labels:
        if label.lower() not in found:
            problems.append(f"'{label}' isn't on screen: {found[:400]}")


def tap_middle():
    width, height = size()
    shell(f"input tap {width // 2} {height // 2}")


def finish():
    out = shell("logcat -d -v brief | grep -i 'backrow\\|AndroidRuntime' | tail -60")
    print("LOG\n" + out)
    print("PROBLEMS", problems)
    sys.exit(bool(problems))


adb("install", "-r", "-g", apk)
adb("reverse", "tcp:8787", "tcp:8787")
adb("push", sample, "/sdcard/Download/sample.mkv")
shell("settings put secure immersive_mode_confirmations confirmed")
shell("settings put global hide_error_dialogs 1")
print(shell(f"am start -W -n {activity} --es server {server}"))
time.sleep(6)

tap("Your name")
shell("input text Omar")
shell("input keyevent BACK")
tap("Start a party")
time.sleep(4)
codes = [words.replace(" ", "") for words, _ in nodes()]
codes = [found[1] for words in codes if (found := re.fullmatch(r"(?:Code)?(\d{8})", words))]
if not codes:
    problems.append("no code for friends")
    picture("no-code")
    finish()

with open(pictures / "friend.txt", "w") as said:
    with_friend = subprocess.Popen(
        [friend, server, codes[0], sample, "240"], stdout=said, stderr=subprocess.STDOUT
    )
time.sleep(6)
picture("1-waiting-room")
shows("Friend")

if tap("Choose a movie on this phone"):
    time.sleep(3)
    if not any(words == "sample.mkv" for words, _ in nodes()):
        tap("Show roots")
        tap("Downloads")
    tap("sample.mkv")
    time.sleep(14)
    picture("2-playing")

# Stops for both. The friend presses play, and then it waits for this phone, controls and all.
tap_middle()
time.sleep(0.6)
tap_middle()
time.sleep(7)
picture("3-paused")
shows("Friend: ready", "Omar: not ready yet")

if tap("Chat"):
    picture("4-chat")
    tap("Message")
    shell("input text hello%sthere")
    time.sleep(1.5)
    picture("5-typing")
    tap("Send")
    time.sleep(1)
    picture("6-sent")
    shows("hello there")
    shell("input keyevent BACK")
    time.sleep(1)
    shell("input keyevent BACK")
    # The friend answers 8 seconds after.
    for n in range(8):
        time.sleep(0.8)
        picture(f"7-answer-{n}")

if tap("2 here"):
    picture("8-people")
    shows("Friend", "Remove Friend")
    tap("Remove Friend")
    picture("9-question")
    tap("Remove")
    time.sleep(2)
    picture("10-removed")
    shows("1 here")
    tap("Close")

if tap("Host tools"):
    picture("11-host-tools")
    tap("End party")
    picture("12-end")
    tap("End party")
    time.sleep(3)
    picture("13-ended")
    shows("That's a wrap")
    tap("Close")

try:
    with_friend.wait(20)
except subprocess.TimeoutExpired:
    problems.append("the friend is still in the party")
    with_friend.kill()
said = (pictures / "friend.txt").read_text()
print("FRIEND\n" + said)
for wanted in ['"Omar" at', "hello there", 'closed="kicked"']:
    if wanted not in said:
        problems.append(f"the friend never had {wanted}")
finish()
