#!/usr/bin/env python3
"""Goes through one of the test apps on an emulator, as a person would, with a friend in the party.

check.py rune|compose APK FRIEND PICTURES [NAME=VALUE;...]      (a room server has to be on port 8787)

Pictures go to the folder and, small, into the log, where they can be read without downloading.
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

which, apk, friend, pictures, *env = sys.argv[1:]
package = f"app.backrow.test.{which}"
activity = f"{package}/app.backrow.{which}.MovieActivity"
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
    image.save(pictures / f"{which}-{name}.png")
    small = image.copy()
    small.thumbnail((760, 760))
    out = io.BytesIO()
    small.save(out, "JPEG", quality=62)
    print(f"PICTURE {which}-{name} {base64.b64encode(out.getvalue()).decode()}", flush=True)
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


def tap_middle(times=1):
    """Several touches in one go: the controls go away by themselves after a few seconds."""
    width, height = size()
    touch = f"input tap {width // 2} {height // 2}"
    shell("; sleep 1; ".join([touch] * times))


def tap(label):
    for _ in range(8):
        found = nodes()
        for words, (x, y) in found:
            if words.lower() == label.lower():
                shell(f"input tap {x} {y}")
                return True
        time.sleep(1)
    problems.append(f"no '{label}' on screen, only {[words for words, _ in found][:30]}")
    return False


def size():
    image = Image.open(io.BytesIO(adb("exec-out", "screencap", "-p")))
    return image.size


def has_movie(image):
    """The sample's red bar and white time are in the picture."""
    small = image.resize((192, 108))
    reds = sum(1 for r, g, b in small.getdata() if r > 150 and g < 70 and b < 80)
    whites = sum(1 for r, g, b in small.getdata() if min(r, g, b) > 200)
    return reds > 20 and whites > 100


adb("install", "-r", "-g", apk)
adb("reverse", "tcp:8787", "tcp:8787")
shell("settings put secure immersive_mode_confirmations confirmed")
# The slow emulator's own apps stop answering now and then, and a box about it covers ours.
shell("settings put global hide_error_dialogs 1")
adb("logcat", "-c")
# Written as it comes: the emulator's own chatter soon pushes the app's out of its memory.
log_file = pictures / f"{which}-log.txt"
logging = subprocess.Popen(["adb", "logcat", "-v", "brief"], stdout=log_file.open("wb"))


def finish():
    """Prints what the app said and what went wrong, and ends."""
    logging.terminate()
    log = log_file.read_text(errors="replace").splitlines()
    ours = {pid for line in log for pid in re.findall(rf"Start proc (\d+):{package}", line)}
    wanted = [
        line[:300]
        for line in log
        if re.match(r"./[^(]*\(\s*(\d+)\)", line)
        and (re.search(r"\(\s*(\d+)\)", line)[1] in ours or package in line or " DEBUG " in line
             or line[2:].startswith("DEBUG"))
    ]
    print("LOG\n" + "\n".join(wanted[:150] + ["..."] + wanted[150:][-150:]))
    print("ENDED", shell(f"dumpsys activity exit-info {package}")[:1500])
    print("PROBLEMS", problems)
    sys.exit(bool(problems))


print(shell(f"am start -W -n {activity} --es server http://127.0.0.1:8787"
            + (f" --es env '{env[0]}'" if env and env[0] else "")))
time.sleep(6)
picture("1-start")
if not shell(f"pidof {package}").strip():
    problems.append("the app closed by itself at the start")
    finish()
print("LAYERS", *[line for line in shell("dumpsys SurfaceFlinger").splitlines() if package in line][:40], sep="\n")

if tap("Play the sample movie"):
    time.sleep(12)
    if not has_movie(picture("2-alone")):
        problems.append("the movie doesn't show when it plays alone")
    tap_middle()
    time.sleep(1)
    picture("3-controls")
    print("MEMORY", re.findall(r"TOTAL PSS:\s+(\d+)", shell(f"dumpsys meminfo {package}")))
    print("PROCESSOR\n", shell("top -b -n 1 -m 6 | tail -8"))
    shell("input keyevent BACK")
    time.sleep(2)

if tap("Start a party"):
    time.sleep(5)
    picture("4-party")
    codes = [words.replace(" ", "") for words, _ in nodes()]
    codes = [words for words in codes if re.fullmatch(r"\d{8}", words)]
    if not codes:
        problems.append("no code for friends")
    elif tap("Play the sample movie"):
        with_friend = subprocess.Popen(
            [friend, "http://127.0.0.1:8787", codes[0], sample, "55"],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        time.sleep(14)
        if not has_movie(picture("5-with-friend")):
            problems.append("the movie doesn't show in a party")
        tap_middle()
        time.sleep(1.5)
        picture("6-in-step")
        time.sleep(6)
        # The first touch brings the controls, and the second pauses for both.
        tap_middle(2)
        time.sleep(1.5)
        picture("7-paused")
        # The friend presses play after 4 seconds; then it's this phone's turn.
        time.sleep(5)
        tap_middle()
        time.sleep(7)
        picture("8-again")
        said = with_friend.communicate(timeout=90)[0]
        print("FRIEND\n" + said)
        lines = said.splitlines()
        if not any("here=2 playing=true" in line and "drift=Some" in line for line in lines):
            problems.append("the friend never watched along")
        paused = [i for i, line in enumerate(lines) if re.search(r"here=2 playing=false at=[1-9]", line)]
        if not paused:
            problems.append("a pause on the phone didn't reach the friend")
        elif not any("playing=true" in line for line in lines[paused[0]:]):
            problems.append("the movie didn't go on after both pressed play")

finish()
