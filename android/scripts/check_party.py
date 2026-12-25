#!/usr/bin/env python3
"""Hosts a party on an emulator, as a person would: chat, who's here, removing someone, the end.

check_party.py APK TOOLS PICTURES

A room server has to be on port 8787. TOOLS has the example `friend`.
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

apk, tools, pictures = sys.argv[1:]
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
        # A box about one of the slow emulator's own apps covers ours.
        waits = [at for words, at in found if words == "Wait"]
        if waits and any("isn't responding" in words for words, _ in found):
            shell(f"input tap {waits[0][0]} {waits[0][1]}")
        elif found:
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
        # The last one, since a box to type in comes after its label, which says the same.
        for words, (x, y) in reversed(found):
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


def tap_middle(times=1):
    """Several touches in one go: the controls go away by themselves after a few seconds."""
    width, height = size()
    touch = f"input tap {width // 2} {height // 2}"
    shell("; sleep 1; ".join([touch] * times))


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

tap("Settings")
tap("Your name, for friends in a party")
shell("input text Omar")
time.sleep(1)
tap("Save")
tap("Search")
picture("1-search")


def choose(name):
    """Android's own list of files."""
    time.sleep(2)
    if not any(words == name for words, _ in nodes()):
        tap("Show roots")
        tap("Downloads")
    tap(name)
    # The list doesn't always hear the first touch.
    time.sleep(3)
    if "documentsui" in shell("dumpsys activity activities | grep ResumedActivity"):
        tap(name)


if tap("Open a file"):
    choose("sample.mkv")
    time.sleep(8)


def code_for_friends():
    tap_middle()
    time.sleep(1)
    for words, _ in nodes():
        if found := re.search(r"\b(\d{4}) ?(\d{4})\b", words):
            return "".join(found.groups())


# The controls come with the first touch, or go when they were still there.
code = code_for_friends() or code_for_friends()
picture("1-code")
if not code:
    problems.append("no code for friends")
    finish()

with open(pictures / "friend.txt", "w") as said:
    with_friend = subprocess.Popen(
        [f"{tools}/friend", server, code, sample, "200"], stdout=said, stderr=subprocess.STDOUT
    )
time.sleep(14)
picture("2-playing")

# Stops for both. The friend presses play, and then it waits for this phone, controls and all.
tap_middle(2)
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

# The other way round: a friend's party, joined from the phone with their code. The movie is one
# this phone hasn't opened before, or it would open by itself: the sample with a few empty bytes
# more. The friend starts last, since it's a minute long.
another = "/tmp/another.mkv"
Path(another).write_bytes(Path(sample).read_bytes() + b"\xec\x84back")
adb("push", another, "/sdcard/Download/another.mkv")
if tap("Join a party"):
    # The ticket takes a second to come over the page, and leaves it as it was.
    time.sleep(2)
    picture("13-ticket")
    shell("input keyevent BACK")
    time.sleep(2)
    picture("13-ticket-gone")
    if "Invite code" in [words for words, _ in nodes()]:
        problems.append("the ticket didn't go away")
    tap("Join a party")
    time.sleep(1)
    tap("Invite code")
theirs = pictures / "host.txt"
with open(theirs, "w") as said:
    host = subprocess.Popen(
        [f"{tools}/friend", server, "start", another, "240"], stdout=said, stderr=subprocess.STDOUT
    )


def host_says(pattern, seconds, after=0, needed=True):
    """Waits for it in what the friend said after that many letters."""
    end = time.time() + seconds
    while time.time() < end:
        if found := re.search(pattern, theirs.read_text()[after:]):
            return found.group(1)
        time.sleep(0.5)
    if needed:
        problems.append(f"the friend who hosts never said {pattern}")


code = host_says(r"code=(\d{8})", 30)
if code:
    shell(f"input text {code}")
    time.sleep(1)
    picture("14-code")
    shell("input keyevent ENTER")
    time.sleep(3)
    picture("15-waiting-room")
    shows("Friend", "Open your copy")
    if tap("Choose it on this phone"):
        choose("another.mkv")
        chosen = len(theirs.read_text())
        both = r"here=2 playing=(true)"
        if not host_says(both, 15, chosen, needed=False):
            # The room may have stopped for this phone, and then everyone presses play.
            picture("16-asked")
            tap("Play")
            host_says(both, 15, chosen)
        time.sleep(4)
        picture("16-watching")
        # Not the host here, so this phone gets no host's tools, and can't remove anyone.
        watching = len(theirs.read_text())
        tap_middle(2)
        host_says(r"here=2 playing=(false)", 10, watching)
        time.sleep(5)
        picture("17-paused")
        found = [words for words, _ in nodes()]
        if "Host tools" in found:
            problems.append("a guest has the host's tools")
        if tap("2 here"):
            picture("18-people")
            shows("Friend", "Host", "Copy link")
            if any(words.startswith("Remove") for words, _ in nodes()):
                problems.append("a guest can remove people")
            tap("Close")
        leaving = len(theirs.read_text())
        tap("Leave")
        # And the question whether to.
        tap("Leave")
        host_says(r"here=(1)", 10, leaving)
        picture("19-left")
        # Back in with the link, as the website's "Open in BackRow" does, with the app closed.
        if link := host_says(r"link=http\S+/r/(\S+)", 1):
            shell(f"am force-stop {package}")
            linked = len(theirs.read_text())
            view = f"-a android.intent.action.VIEW -c android.intent.category.BROWSABLE -p {package}"
            print(shell(f"am start -W {view} -d 'backrow://r/{link}' --es server {server}"))
            host_says(r"here=(2)", 30, linked)
            time.sleep(4)
            # The movie turned the phone, and may not move for a while: all of it is there anyway.
            # It's dark until the movie is open, and never drawn out of shape.
            for _ in range(8):
                linked = picture("20-by-link")
                width, height = linked.size
                missing = [(x, y) for x, y in [(0.3, 0.2), (0.6, 0.26), (0.3, 0.7), (0.6, 0.7)]
                           if linked.getpixel((int(width * x), int(height * y)))[0] < 22]
                if not missing:
                    break
                time.sleep(2)
            if missing:
                problems.append(f"the movie isn't drawn whole at {missing} after the link")
host.kill()
print("HOST\n" + theirs.read_text())
finish()
