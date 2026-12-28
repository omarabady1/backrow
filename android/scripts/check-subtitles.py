#!/usr/bin/env python3
"""Goes through the subtitle menu on an emulator, as a person would, with a friend in the party.

check-subtitles.py APK FRIEND FILM PICTURES      (a room server has to be on port 8787)

FILM is the start of a film whose name says which one it is, so that its subtitles are found online.
It has none of its own, so they're timed by what's said in it.
"""
import re
import subprocess
import sys
import time
from pathlib import Path

from emulator import ACTIVITY, Phone, adb, shell

apk, friend, film, pictures = sys.argv[1:]
film = Path(film)
# How far into the film people are talking, 0 to 1.
TALKING = 0.4
# The player's controls are surely gone after this many seconds without a touch.
HIDDEN_AFTER = 6

adb("install", "-r", "-g", apk)
adb("reverse", "tcp:8787", "tcp:8787")
# Android's file picker shows only what its media index knows, and the index can take a while. A phone
# that has just started can lose what it's given, so it's given that again.
for turn in range(30):
    if turn % 10 == 0:
        adb("push", str(film), "/sdcard/Download/")
    shell("content call --uri content://media --method scan_volume --arg external_primary")
    if film.name in shell("content query --uri content://media/external/file --projection _display_name"):
        break
    time.sleep(2)
else:
    sys.exit("Android's media index never got the film")
phone = Phone(Path(pictures))
print(shell(f"am start -W -n {ACTIVITY} --es server http://127.0.0.1:8787"))

phone.tap("Search", 60)
for _ in range(3):
    phone.tap("Open a file", 60)
    time.sleep(3)
    phone.picture("1-choosing")
    phone.tap(re.escape(film.name))
    # Everything played is a party friends can join, and the controls have its code.
    code = phone.wait_for(r"Code \d{4} \d{4}|Couldn't open that file.*", 60)[0]
    if code.startswith("Code"):
        break
    # The phone lost it after all.
    adb("push", str(film), "/sdcard/Download/")
    time.sleep(5)
code = "".join(re.findall(r"\d", code))
with_friend = subprocess.Popen(
    [friend, "http://127.0.0.1:8787", code, str(film), "150"],
    stdout=subprocess.PIPE,
    stderr=subprocess.STDOUT,
    text=True,
)
time.sleep(6)
phone.picture("2-playing")


def find_controls():
    """Where the player's controls are. They hide soon, and a touch on the movie brings them back."""
    for _ in range(12):
        found = dict(phone.words())
        if {"Subtitles", "Playback position"} <= found.keys():
            return found
        phone.tap_at(0.3, 0.3)
    phone.finish("the player's controls never came")


def press_control(across, down):
    """Reading the screen takes longer than the controls stay, so this goes by where they were."""
    time.sleep(HIDDEN_AFTER)
    phone.tap_at(0.3, 0.3)
    time.sleep(0.5)
    shell(f"input tap {across} {down}")


controls = find_controls()
press_control(*controls["Subtitles"])
found = phone.wait_for(r"Arabic  [1-9]\d*", 60)[0]
print(found)
phone.picture("3-found")
# One for the same version of the film. The first ones are for a DVD, and this little of the film
# isn't enough to time those.
phone.tap(r"Charade\.1963\.720p\.BluRay.*")
phone.tap("Timing and look")
print(phone.wait_for("Timed to this movie.|These already fit this movie.", 90)[0])
phone.tap("Show subtitles later")
phone.wait_for("0.05 s later")
phone.tap("0.05 s later")
phone.wait_for("On time")
phone.tap("Large")
# The rest is further down the menu.
across, down = (int(size * 0.65) for size in phone.size)
shell(f"input swipe {across} {down} {across} {down // 3} 400")
time.sleep(1)
phone.tap("Box")
time.sleep(1)
phone.picture("4-look")
phone.tap("Back to the list")
phone.tap(r"English  [1-9]\d*")
# The slow emulator takes a moment to get there.
time.sleep(1.5)
phone.picture("4-english")
phone.tap("Close")
time.sleep(1)
press_control(int(phone.size[0] * TALKING), controls["Playback position"][1])
time.sleep(3)
phone.picture("5-over-the-controls")
time.sleep(4)
for shot in "678":
    phone.picture(f"{shot}-talking")
    time.sleep(2)

said = with_friend.communicate(timeout=180)[0]
print("FRIEND\n" + said)
if "subtitles=Charade" not in said:
    phone.problems.append("the subtitles picked on the phone didn't reach the friend")
phone.finish()
