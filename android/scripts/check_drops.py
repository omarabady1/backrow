#!/usr/bin/env python3
"""What goes wrong in a party, on an emulator: lost connections, the app put away and in its small
window, bad invites.

check_drops.py APK TOOLS PICTURES

A room server has to be on port 8787. TOOLS has the example `friend`. The phone reaches the server
through a wire that can be cut, and its friend doesn't.
"""
import re
import signal
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path

from emulator import ACTIVITY, PACKAGE, Phone, adb, shell

apk, tools, pictures = sys.argv[1:]
SERVER = "http://127.0.0.1:8787"
WIRED = "http://127.0.0.1:8788"
sample = Path(__file__).parent.parent / "sample/sample.mkv"


class Wire:
    def __init__(self, port, to):
        self.to = to
        self.is_cut = False
        self.ends = set()
        self.door = socket.create_server(("127.0.0.1", port), backlog=50)
        threading.Thread(target=self.take, daemon=True).start()

    def take(self):
        while True:
            near, _ = self.door.accept()
            if self.is_cut:
                near.close()
                continue
            far = socket.create_connection(("127.0.0.1", self.to))
            self.ends |= {near, far}
            for a, b in [(near, far), (far, near)]:
                threading.Thread(target=self.pass_on, args=(a, b), daemon=True).start()

    def pass_on(self, a, b):
        try:
            while data := a.recv(65536):
                b.sendall(data)
        except OSError:
            pass
        self.close(a, b)

    def close(self, *ends):
        for end in ends:
            try:
                end.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    def cut(self):
        self.is_cut = True
        self.close(*self.ends)
        self.ends.clear()

    def mend(self):
        self.is_cut = False


class Friend:
    """Someone else, whose app says what happens in their party."""

    def __init__(self, name):
        self.file = phone.pictures / f"{name}.txt"
        self.app = subprocess.Popen(
            [f"{tools}/friend", SERVER, "start", movie, "1500"],
            stdin=subprocess.PIPE,
            stdout=self.file.open("w"),
            stderr=subprocess.STDOUT,
            text=True,
        )

    def said(self):
        return self.file.read_text()

    def does(self, line):
        self.app.stdin.write(line + "\n")
        self.app.stdin.flush()

    def says(self, pattern, seconds, after=0, what=None):
        end = time.time() + seconds
        while time.time() < end:
            if found := re.search(pattern, self.said()[after:]):
                return found.group(1)
            time.sleep(0.3)
        wrong(f"{what or 'the friend'} never said {pattern}")

    def mark(self):
        return len(self.said())


def torn_apart(frame):
    """How many rows of the picture are dark from side to side, with pink paper above and below."""
    small = frame.convert("RGB").resize((40, 560))
    rows = [[small.getpixel((x, y)) for x in range(5, 35)] for y in range(560)]
    is_pink = [sum(r > 220 and 180 < g < 235 and 170 < b < 230 for r, g, b in row) > 8 for row in rows]
    is_dark = [max(max(dot) for dot in row) < 90 for row in rows]
    if not any(is_pink):
        return 0
    first, last = is_pink.index(True), 559 - is_pink[::-1].index(True)
    dark = "".join("#" if each else " " for each in is_dark[first:last])
    return max(map(len, dark.split()), default=0)


def wrong(what):
    print("WRONG", what, flush=True)
    phone.problems.append(what)


def tap(label, tries=8):
    """The last one of that name: a box to type in comes after its label."""
    words = []
    for _ in range(tries):
        words = phone.words()
        for said, (x, y) in reversed(words):
            if said.lower() == label.lower():
                shell(f"input tap {x} {y}")
                time.sleep(1)
                return True
        time.sleep(0.7)
    wrong(f"no '{label}' to press, only {[said for said, _ in words][:30]}")
    return False


def shows(*labels, seconds=12):
    """The screen can't be read while the movie plays."""
    end = time.time() + seconds
    while True:
        words = " | ".join(said for said, _ in phone.words())
        missing = [label for label in labels if label.lower() not in words.lower()]
        if not missing:
            return True
        if time.time() > end:
            wrong(f"{missing} isn't on screen: {words[:500]}")
            return False


def middle(times=1):
    width, height = phone.size
    touch = f"input tap {width // 2} {height // 2}"
    shell("; sleep 1; ".join([touch] * times))


def open_link(link):
    view = "-a android.intent.action.VIEW -c android.intent.category.BROWSABLE"
    shell(f"am start -W {view} -p {PACKAGE} -d 'backrow://r/{link}'")


def clock():
    """How far the movie is, in seconds, while it's paused."""
    for said, _ in phone.words():
        if found := re.fullmatch(r"(\d+):(\d\d)", said):
            return int(found[1]) * 60 + int(found[2])


def step(what):
    print(f"STEP {time.strftime('%H:%M:%S')} {what}", flush=True)


phone = Phone(Path(pictures))
wire = Wire(8788, 8787)
movie = str(Path(pictures).absolute() / "long.mkv")
loop = ["-stream_loop", "9", "-i", str(sample), "-map", "0:v", "-map", "0:a", "-c", "copy"]
subprocess.run(["ffmpeg", "-v", "error", "-y", *loop, movie], check=True)
adb("install", "-r", "-g", apk)
adb("reverse", "tcp:8788", "tcp:8788")
adb("push", movie, "/sdcard/Download/long.mkv")
print(shell(f"am start -W -n {ACTIVITY} --es server {WIRED}"))
time.sleep(6)

step("alone, and the internet goes")
tap("Search")
if tap("Open a file"):
    # Android's list of files can still be moving when it's pressed.
    for _ in range(3):
        time.sleep(2)
        if not any(said == "long.mkv" for said, _ in phone.words()):
            tap("Show roots")
            time.sleep(1)
            tap("Downloads")
            time.sleep(1)
        tap("long.mkv")
        time.sleep(8)
        if not any(said == "Show roots" for said, _ in phone.words()):
            break
phone.picture("1-alone")
wire.cut()
time.sleep(3)
middle(2)
time.sleep(1)
shows("Reconnecting", "Play")
phone.picture("2-alone-cut-off")
before = clock()
tap("Forward 10 seconds")
tap("Forward 10 seconds")
tap("Play")
time.sleep(6)
wire.mend()
time.sleep(14)
middle(2)
time.sleep(1)
shows("Connected", "Play")
after = clock()
phone.picture("3-alone-again")
print("CLOCK", before, after)
if before is None or after is None or after < before + 30:
    wrong(f"the movie didn't go on alone: from {before} to {after}")

# The movie this phone watches alone makes room for the ticket.
step("someone without a name opens a link")
friend = Friend("friend")
link = friend.says(r"link=http\S+/r/(\S+)", 40)
open_link(link)
time.sleep(3)
phone.picture("4-link-on-ticket")
# As its code, the way friends know it.
code = friend.says(r"code=(\d{8})", 10)
shows(f"{code[:4]} {code[4:]}")
if any("#t=" in said for said, _ in phone.words()):
    wrong("the ticket shows the link")
tap("Join them")
phone.picture("4-no-name")
shows("Write your name, so friends know it's you.", "Join them")
if "here=2" in friend.said():
    wrong("someone got in without a name")
# The name's box has the keyboard already.
shell("input text Omar")
time.sleep(1)
phone.picture("5-named")
# Reading the screen takes seconds that aren't to be on the film.
_, (x, y) = phone.wait_for("Join them")
frames = phone.film("5-torn", lambda: shell(f"input tap {x} {y}"), seconds=8)
# The stub comes off before the phone turns for the movie. A slow emulator shows only a few steps
# of that, but in one of them the page is seen between the two parts of the paper.
gaps = [torn_apart(frame) for frame in frames]
print("GAPS", gaps)
if max(gaps, default=0) < 5:
    wrong("the ticket wasn't seen being torn")
friend.says(r"(here=2 playing=true)", 40)
time.sleep(4)
phone.picture("6-together")

step("cut off for a moment")
mark = friend.mark()
wire.cut()
friend.says(r"(playing=false)", 5, mark, "cut off, the friend's app")
time.sleep(1)
phone.picture("7-cut-off")
shows("Connecting again")
mark = friend.mark()
wire.mend()
friend.says(r"(here=2 playing=true)", 25, mark, "after a moment, the friend's app")
time.sleep(3)
phone.picture("8-goes-on")

step("cut off for longer, with something to say")
wire.cut()
time.sleep(2)
if tap("Chat"):
    tap("Message")
    shell("input text wait%sfor%sme")
    time.sleep(1)
    tap("Send")
    phone.picture("9-not-sent")
    shows("wait for me")
time.sleep(25)
mark = friend.mark()
wire.mend()
time.sleep(12)
phone.picture("10-back")
tap("Send")
friend.says(r"(wait for me)", 10, mark)
shell("input keyevent BACK")
time.sleep(1)
if any(said == "Close" for said, _ in phone.words()):
    tap("Close")
phone.picture("11-asks")
# The friend may have pressed play first, or waits for this phone to.
mark = friend.mark()
if re.findall(r"playing=(\w+)", friend.said())[-1] != "true":
    tap("Play")
    friend.says(r"(here=2 playing=true)", 15, mark)

step("the app is left, and the movie goes on in a small window")
time.sleep(3)
mark = friend.mark()
shell("input keyevent HOME")
box = phone.small_window()
if not box:
    wrong("there's no small window")
time.sleep(6)
phone.picture("12-small-window")
if "playing=false" in friend.said()[mark:]:
    wrong("the movie stopped for the friend when the app was left")
if box:
    print("WINDOW", box)
    shape = (box[2] - box[0]) / (box[3] - box[1])
    if abs(shape - 16 / 9) > 0.05:
        wrong(f"the small window isn't of the movie's shape but {shape:.2f}")

    def press_its_button(name, until):
        """Its button is under the middle, which is the way back to the whole window. Presses it
        until the friend's app says that."""
        for _ in range(3):
            mark = friend.mark()
            left, top, right, bottom = phone.small_window() or box
            # The first touch brings Android's own buttons, which take a moment on a slow emulator,
            # and go again after a few seconds.
            for down in (0.4, 0.8):
                shell(f"input tap {(left + right) // 2} {int(top + (bottom - top) * down)}")
                time.sleep(1.8)
            for _ in range(8):
                if until in friend.said()[mark:]:
                    time.sleep(1)
                    return phone.picture(name)
                time.sleep(0.5)
        phone.picture(name)
        wrong(f"the small window's button didn't do it: the friend's app never said {until}")

    press_its_button("12-paused-in-it", "playing=false")
    # The friend presses play by now, and waits for this phone to.
    time.sleep(7)
    phone.picture("12-window-paused")
    press_its_button("12-played-in-it", "playing=true")

    step("the phone is locked with the small window open")
    time.sleep(3)
    mark = friend.mark()
    shell("input keyevent SLEEP")
    friend.says(r"(playing=false)", 8, mark, "with the phone locked, the friend's app")
    shell("input keyevent WAKEUP; wm dismiss-keyguard")
    time.sleep(3)
    phone.picture("12-unlocked")
    print(shell(f"am start -W -n {ACTIVITY}"))
    time.sleep(4)
    phone.picture("12-whole-again")
    if phone.small_window(2):
        wrong("the small window didn't become the whole one")
    mark = friend.mark()
    tap("Play")
    friend.says(r"(here=2 playing=true)", 15, mark, "back from the small window, the friend's app")

step("the small window is closed, for longer than Android lets the app run")
time.sleep(3)
shell("input keyevent HOME")
phone.small_window()
mark = friend.mark()
if not phone.close_window():
    phone.picture("12-not-closed")
    wrong("the small window couldn't be closed")
friend.says(r"(playing=false)", 8, mark, "with the app put away, the friend's app")
time.sleep(75)
if "playing=true" in friend.said()[mark:].split("playing=false", 1)[-1]:
    wrong("the movie went on while the app was put away")
print(shell(f"am start -W -n {ACTIVITY}"))
time.sleep(6)
phone.picture("12-back-in-app")
shows("Play")
mark = friend.mark()
tap("Play")
friend.says(r"(here=2 playing=true)", 15, mark, "back in the app, the friend's app")
time.sleep(3)
phone.picture("13-together-again")

step("the friend vanishes")
friend.app.send_signal(signal.SIGKILL)
time.sleep(4)
phone.picture("14-friend-gone")
shows("Waiting for", "Remove Friend")
if tap("Remove Friend"):
    phone.picture("15-question")
    tap("Remove")
    time.sleep(2)
    phone.picture("16-removed")
    shows("1 here", "Play")
    tap("Play")
    time.sleep(3)
    phone.picture("17-goes-on-alone")
    middle(2)
    time.sleep(1)
tap("Leave")
time.sleep(2)

step("codes that don't work")
if tap("Join a party"):
    time.sleep(1.5)
    tap("Invite code")
    shell("input text 00000000")
    shell("input keyevent ENTER")
    shows("No party has that code")
    phone.picture("18-wrong-code")
    wire.cut()
    tap("Join them")
    shows("Couldn't reach the party", seconds=25)
    phone.picture("19-no-internet")
    wire.mend()
    tap("Close")
    time.sleep(1)
    phone.picture("20-no-ticket")
    if "Couldn't reach" in str(phone.words()):
        wrong("what was wrong with the code stays after the ticket is gone")

step("a party that's over")
over = Friend("over")
link = over.says(r"link=http\S+/r/(\S+)", 40)
over.does('party {"do":"end"}')
time.sleep(2)
open_link(link)
time.sleep(4)
phone.picture("21-over")
shows("party")
tap("Close")

step("another party's link, with friends here")
one, two = Friend("one"), Friend("two")
first, second = (each.says(r"link=http\S+/r/(\S+)", 40) for each in (one, two))
open_link(first)
one.says(r"(here=2 playing=true)", 30)
time.sleep(3)
# Paused, so that the screen can be read.
middle(2)
time.sleep(1)
open_link(second)
time.sleep(2)
phone.picture("22-another")
mark = one.mark()
shows("Leave this party for another?")
if tap("Join it"):
    two.says(r"(here=2)", 25)
    one.says(r"here=(1)", 10, mark)
    time.sleep(4)
    phone.picture("23-in-the-other")
two.does('party {"do":"end"}')
time.sleep(3)
phone.picture("24-wrap")
shows("That's a wrap")

for each in (friend, over, one, two):
    each.app.kill()
    lines = each.said().splitlines()
    told = [a for a, b in zip(lines, [""] + lines) if re.sub("at=.*", "", a) != re.sub("at=.*", "", b)]
    print(f"{each.file.stem.upper()}\n" + "\n".join(told[-60:]))
phone.finish()
