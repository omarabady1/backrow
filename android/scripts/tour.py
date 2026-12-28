#!/usr/bin/env python3
"""Goes through the app the way a picky person would, and takes pictures to look at: every page on
several phones, the back button, leaving and coming back, bad sources, no internet, and the
animations frame by frame.

tour.py PART APK TOOLS PICTURES     PART: pages, away, trouble, motion or starts

The same things have to be there as for check.py.
"""
import re
import shutil
import subprocess
import sys
import tempfile
import time
from functools import partial
from pathlib import Path

from PIL import Image

from emulator import ACTIVITY, PACKAGE, Phone, adb, shell

which, apk, tools, pictures = sys.argv[1:]
scripts = Path(__file__).parent
sample = str(scripts.parent / "sample/sample.mkv")
SERVER, ADDON, SEEDER = 8787, 8791, 8793


class Stuck(Exception):
    pass


class Person(Phone):
    def finish(self, problem=None):
        if problem:
            self.problems.append(problem)
            raise Stuck
        super().finish()

    def there(self, pattern):
        return next((at for words, at in reversed(self.words())
                     if re.fullmatch(pattern, words)), None)

    def tap(self, pattern, seconds=40):
        """Presses what's in front, where the page behind it has the same words."""
        end = time.time() + seconds
        while time.time() < end:
            if at := self.there(pattern):
                shell(f"input tap {at[0]} {at[1]}")
                return
            time.sleep(1)
        self.picture("stuck")
        self.finish(f"no '{pattern}' on screen, only {[words for words, _ in self.words()][:30]}")

    def expect(self, what, pattern, seconds=8):
        end = time.time() + seconds
        while time.time() < end:
            if self.there(pattern):
                return True
            time.sleep(0.5)
        self.picture("missing-" + re.sub(r"\W+", "-", what))
        self.problems.append(f"{what}: only {[words for words, _ in self.words()][:25]}")
        return False

    def back(self, wait=1.5):
        shell("input keyevent BACK")
        time.sleep(wait)

    def scroll_to(self, pattern):
        for _ in range(10):
            if self.there(pattern):
                return
            wide, tall = self.screen()
            shell(f"input swipe {wide // 2} {tall * 3 // 4} {wide // 2} {tall * 2 // 5} 400")
            time.sleep(1)
        self.finish(f"never got to {pattern}")

    def screen(self):
        # Turned sideways, `wm size` still has it upright.
        box = re.search(r"mAppBounds=Rect\(0, 0 - (\d+), (\d+)\)|cur=(\d+)x(\d+)",
                        shell("dumpsys window displays | grep cur="))
        numbers = [int(n) for n in box.groups() if n]
        self.size = tuple(numbers)
        return numbers


phone = Person(Path(pictures))
helpers = []


def open_app(seconds=10):
    print(shell(f"am start -W -n {ACTIVITY} --es server http://127.0.0.1:{SERVER}"))
    time.sleep(seconds)


def close_app():
    shell(f"am force-stop {PACKAGE}")


def look(width, height, density, letters=1.0, sideways=False):
    """Makes it another phone."""
    # Upright first: a new size that comes while it's on its side stays on its side.
    shell("settings put system accelerometer_rotation 0; settings put system user_rotation 0")
    time.sleep(2)
    shell(f"wm size {width}x{height}; wm density {density}; settings put system font_scale {letters}")
    time.sleep(2)
    shell(f"settings put system user_rotation {int(sideways)}")
    time.sleep(3)


def usual():
    shell("wm size reset; wm density reset; settings put system font_scale 1.0; "
          "settings put system accelerometer_rotation 0; settings put system user_rotation 0")
    time.sleep(3)


def add_addon():
    phone.tap("Addons")
    for _ in range(3):
        phone.tap("The addon's link")
        shell(f"input text http://127.0.0.1:{ADDON}/manifest.json")
        time.sleep(4)
        if any("8791/manifest.json" in words for words, _ in phone.words()):
            break
        shell("input keyevent MOVE_END; input keyevent" + " DEL" * 45)
    shell("input keyevent ENTER")
    phone.wait_for("Use Stand-in")
    phone.back()


def open_title(name):
    phone.tap("Search")
    time.sleep(1)
    if clear := phone.there("Clear search"):
        shell(f"input tap {clear[0]} {clear[1]}")
        time.sleep(1)
    shell("input text '" + name.lower().replace(" ", "%s") + "'")
    found = []
    for _ in range(6):
        time.sleep(4)
        # What was found has the name in its own letters, and what was typed hasn't.
        found = [at for words, at in phone.words() if words == name]
        if found:
            break
    if not found:
        phone.picture("not-found")
        phone.finish(f"{name} wasn't found")
    at = found[0]
    shell(f"input tap {at[0]} {at[1]}")
    phone.wait_for("Play|Play S1 E1")


def controls():
    """Brings the player's controls, and stops the movie so they stay."""
    wide, tall = phone.screen()
    for _ in range(4):
        if phone.there("Leave"):
            return
        shell(f"input tap {wide // 4} {tall // 4}")
        time.sleep(0.4)
        shell(f"input tap {wide // 2} {tall // 2}")
        time.sleep(1.5)
    phone.finish("the controls never came")


def play(name, source):
    open_title(name)
    phone.tap("Play|Play S1 E1")
    phone.tap(source)
    if not phone.there("Play"):
        phone.finish("no way to play")
    phone.tap("I have the rights to share and watch this.*")
    phone.tap("Play")


# ---- the parts ----

PHONES = {
    "usual": (1080, 2400, 420, 1.0),
    "small": (720, 1280, 320, 1.0),
    "letters": (1080, 2400, 420, 1.3),
    "tablet": (1600, 2560, 320, 1.0),
}


def pages(name):
    size = PHONES[name]
    for sideways in (False, True):
        look(*size, sideways=sideways)
        close_app()
        open_app(12)
        tag = f"{name}-{'side' if sideways else 'up'}"
        phone.picture(f"{tag}-1-home")
        wide, tall = phone.screen()
        shell(f"input swipe {wide // 2} {tall * 3 // 4} {wide // 2} {tall // 4} 300")
        time.sleep(2)
        phone.picture(f"{tag}-2-rows")
        phone.tap("Search")
        time.sleep(2)
        phone.picture(f"{tag}-3-search")
        shell("input text dune")
        time.sleep(5)
        phone.picture(f"{tag}-4-found")
        if not phone.there("Settings"):
            phone.back()
        phone.tap("Settings")
        time.sleep(1.5)
        phone.picture(f"{tag}-5-settings")
        shell(f"input swipe {wide // 2} {tall * 3 // 4} {wide // 2} {tall // 5} 300")
        time.sleep(1.5)
        phone.picture(f"{tag}-6-settings-more")
        phone.tap("Addons")
        time.sleep(1.5)
        phone.picture(f"{tag}-7-addons")
        phone.back()
        phone.tap("My List")
        time.sleep(1.5)
        phone.picture(f"{tag}-7-my-list")
        phone.tap("Join a party")
        time.sleep(2)
        phone.picture(f"{tag}-8-ticket")
        phone.back()
        phone.back()
        phone.tap("Home")
        time.sleep(1.5)
        # Pressed again, it goes up to where the page begins.
        phone.tap("Home")
        time.sleep(1.5)
        phone.tap("Shows")
        time.sleep(3)
        phone.scroll_to("Check Show")
        phone.tap("Check Show")
        time.sleep(3)
        phone.picture(f"{tag}-9-show")
        phone.tap("Play S1 E1")
        time.sleep(2)
        phone.picture(f"{tag}-10-sources")
        phone.back()
        phone.back()


def going_back():
    """The back button, from everywhere, one step at a time."""
    phone.tap("Movies")
    phone.back()
    phone.expect("back from Movies goes to Home's own list", "Check shows")
    open_title("Ticket Check")
    phone.back()
    phone.expect("back from a title goes to what was found", "Clear search")
    phone.back()
    phone.expect("back clears the search", "Open a file")
    phone.back()
    # The first one may have been for the keyboard.
    if phone.there("Open a file"):
        phone.back()
    phone.expect("back from Search goes Home", "Check movies")


def leaving():
    """Panels over the movie, and leaving the app and coming back."""
    play("Ticket Check", "A link")
    time.sleep(8)
    controls()
    phone.picture("1-player")
    phone.tap("Subtitles")
    time.sleep(1)
    phone.picture("2-subtitles")
    phone.back()
    phone.expect("back closes the subtitles and not the movie", "Leave")
    phone.tap("Change source")
    time.sleep(2)
    phone.picture("3-sources")
    phone.back()
    phone.expect("back closes the sources and not the movie", "Leave")

    # Leaving the app while it plays.
    phone.tap("Play")
    time.sleep(3)
    phone.film("4-leaving", lambda: shell("input keyevent HOME"), seconds=3)
    if not phone.small_window():
        phone.problems.append("it doesn't go on in a small window")
    phone.picture("4-small-window")
    if not phone.close_window():
        phone.problems.append("the small window couldn't be closed")
    phone.picture("4-closed")
    time.sleep(4)
    open_app(4)
    phone.picture("4-came-back")
    controls()
    phone.expect("it waits for the person after coming back", "Play")
    phone.tap("Play")
    time.sleep(4)
    phone.picture("5-goes-on")

    # The buttons on headphones.
    shell("input keyevent MEDIA_PAUSE")
    phone.expect("headphones can pause it", "Play")
    shell("input keyevent MEDIA_PLAY")
    time.sleep(6)
    if phone.there("Play"):
        phone.problems.append("headphones can't start it again")
    phone.picture("5-headphones")

    # The phone's lock.
    shell("input keyevent POWER")
    time.sleep(4)
    shell("input keyevent POWER; wm dismiss-keyguard")
    time.sleep(4)
    phone.picture("6-after-the-lock")
    controls()
    phone.tap("Play")
    time.sleep(3)
    phone.picture("7-goes-on")

    # Another app takes all the memory, and Android closes this one.
    controls()
    for _ in range(4):
        phone.tap("Forward 10 seconds")
    time.sleep(4)
    shell("input keyevent HOME")
    time.sleep(3)
    shell(f"am kill {PACKAGE}")
    time.sleep(2)
    open_app(12)
    phone.picture("8-opened-again")
    phone.expect("what was playing can be carried on with", "Continue watching|Carry on.*")


def filling():
    """A movie that fills a wide screen, with its subtitles still there."""
    def beside():
        """How red it is where there's black beside a whole picture."""
        picture = Image.open(phone.pictures / f"{name}.png").convert("RGB")
        wide, tall = picture.size
        return max(picture.getpixel((wide // 40, tall * part // 10))[0] for part in (4, 5, 6))

    play("Ticket Check", "A link")
    time.sleep(8)
    controls()
    name = "fill-1-whole"
    phone.picture(name)
    whole = beside()
    phone.tap("Fill the screen")
    time.sleep(2)
    name = "fill-2-filled"
    phone.picture(name)
    filled = beside()
    print("BESIDE", whole, filled)
    if not whole < 20 < filled:
        phone.problems.append(f"the movie doesn't fill the screen: {whole} and then {filled}")
    phone.expect("there's no way back to the whole picture", "Show the whole picture")
    # Each kind of the movie's own subtitles, which are at the bottom.
    for i, row in enumerate(("Arabic · With styling", "English")):
        controls()
        phone.tap("Subtitles")
        time.sleep(1)
        phone.tap("In the file.*")
        time.sleep(1)
        phone.picture(f"fill-3-menu-{i}")
        phone.tap(row)
        time.sleep(1)
        phone.back()
        phone.tap("Play")
        time.sleep(6)
        phone.picture(f"fill-4-subtitles-{i}")

    # It's for the next movies too.
    controls()
    phone.tap("Leave")
    time.sleep(2)
    close_app()
    # The movie turned it, and it stays that way.
    usual()
    open_app()
    play("Ticket Check", "A link")
    time.sleep(8)
    controls()
    name = "fill-5-another-time"
    phone.picture(name)
    if beside() < 20:
        phone.problems.append("the next movie doesn't fill the screen")
    phone.tap("Show the whole picture")
    time.sleep(2)
    name = "fill-6-whole-again"
    phone.picture(name)
    if beside() > 20:
        phone.problems.append("the whole picture doesn't come back")


def starts():
    """A movie opened by an app that just started, again and again: what's only set up then once
    waited for something else that waited for it, now and then."""
    for _ in range(12):
        play("Ticket Check", "A link")
        time.sleep(6)
        controls()
        # They may have been there from the start, with the movie still going. Then they leave again.
        for _ in range(3):
            if phone.there("Play"):
                break
            controls()
        phone.tap("Leave")
        time.sleep(2)
        close_app()
        # The movie turned it, and it stays that way.
        usual()
        open_app()
    phone.picture("20-after-many-starts")


def turning():
    """Turned while something's typed, and in a title's page."""
    open_title("Ticket Check")
    shell("settings put system user_rotation 1")
    time.sleep(3)
    phone.picture("9-title-sideways")
    phone.expect("the title is still open after turning", "Use a file on your phone")
    usual()
    phone.back()
    phone.expect("what was typed is still there", "ticket check")


def bad_source(source):
    tag = source.lower().replace(" ", "-")
    play("Blue Door Check", source)
    time.sleep(3)
    phone.picture(f"{tag}-1")
    time.sleep(25)
    phone.picture(f"{tag}-2")
    print(source, [words for words, _ in phone.words()][:30])
    for _ in range(4):
        if phone.there("Home") and phone.there("Settings"):
            break
        phone.back()
        for answer in ("Leave", "Stop the movie", "Yes, leave"):
            if at := phone.there(answer):
                shell(f"input tap {at[0]} {at[1]}")
                time.sleep(1)
                break
    phone.picture(f"{tag}-3-left")
    phone.expect(f"back leaves {source}", "Use a file on your phone|Settings")


def offline():
    shell("svc wifi disable; svc data disable")
    time.sleep(4)
    close_app()
    open_app(12)
    phone.picture("offline-1-home")
    print("OFFLINE", [words for words, _ in phone.words()][:30])
    phone.tap("Search")
    time.sleep(1)
    shell("input text dune")
    time.sleep(6)
    phone.picture("offline-2-search")
    phone.back()
    phone.tap("Home")
    shell("svc wifi enable; svc data enable")
    time.sleep(12)
    phone.picture("offline-3-online-again")
    phone.expect("Home comes back by itself with the internet", "Popular movies", 25)
    phone.picture("offline-4-after")


def motion():
    """The animations, frame by frame."""
    usual()
    open_app(15)
    wide, tall = phone.screen()
    phone.scroll_to("Popular.*")
    shell(f"input swipe {wide // 2} {tall * 3 // 5} {wide // 2} {tall // 2} 300")
    time.sleep(3)
    heading = phone.there("Popular.*")
    first = (wide * 3 // 20, heading[1] + tall // 9)
    second = (wide * 9 // 20, first[1])
    press = lambda at: shell(f"input tap {at[0]} {at[1]}")
    phone.film("1-opens-a-title", lambda: press(first))
    phone.film("2-closes-it", lambda: shell("input keyevent BACK"))
    press(first)
    time.sleep(3)
    phone.film("3-another-right-after",
               lambda: shell(f"input keyevent BACK; sleep 0.3; input tap {second[0]} {second[1]}"), 3)
    phone.picture("4-the-second")
    phone.expect("another title opens while the first one's page leaves", "Use a file on your phone")
    if not phone.there("Settings"):
        phone.back(2)
    phone.tap("Home")
    time.sleep(1)
    phone.tap("Home")
    time.sleep(1)
    shows = phone.there("Shows")
    phone.film("5-category", lambda: press(shows))
    settings = phone.there("Settings")
    phone.film("6-settings", lambda: press(settings))
    addons = phone.there("Addons")
    phone.film("7-addons", lambda: press(addons))
    phone.film("8-addons-close", lambda: shell("input keyevent BACK"))
    join = phone.there("Join a party")
    phone.film("9-ticket", lambda: press(join))
    phone.film("10-ticket-closes", lambda: shell("input keyevent BACK"))
    phone.back()
    open_title("Ticket Check")
    at = phone.there("Play")
    phone.film("11-sources", lambda: press(at))
    other = phone.there("A torrent")
    phone.film("12-other-source", lambda: press(other))
    phone.film("13-sources-close", lambda: shell("input keyevent BACK"))
    press(at)
    time.sleep(2)
    phone.tap("A link")
    if phone.there("I have the rights to share and watch this"):
        phone.tap("I have the rights to share and watch this")
    at = phone.there("Play")
    phone.film("14-movie-starts", lambda: press(at), 5)
    wide, tall = phone.screen()
    time.sleep(4)
    phone.film("15-controls", lambda: shell(f"input tap {wide // 4} {tall // 4}"), 5)
    controls()
    at = phone.there("Subtitles")
    phone.film("16-subtitles", lambda: press(at))
    phone.film("17-subtitles-close", lambda: shell("input keyevent BACK"))
    phone.film("18-leaves", lambda: shell("input keyevent BACK"))
    phone.picture("19-after-leaving")


seeded = Path(tempfile.mkdtemp())
shutil.copy(sample, seeded)
# As long as a movie that's worth carrying on with.
long = str(seeded / "long.mkv")
subprocess.run(["ffmpeg", "-v", "error", "-stream_loop", "9", "-i", sample,
                "-map", "0:v", "-map", "0:a", "-map", "0:s?", "-c", "copy", long], check=True)
seeder = subprocess.Popen(
    [f"{tools}/seed", str(seeded / "sample.mkv"), str(SEEDER), f"http://127.0.0.1:{ADDON}/announce"],
    text=True, stdout=subprocess.PIPE)
helpers.append(seeder)
info_hash = seeder.stdout.readline().strip()
helpers.append(subprocess.Popen(
    [sys.executable, str(scripts / "stand_in.py"), long, info_hash, str(SEEDER)],
    stdout=(phone.pictures / "addon.txt").open("w"), stderr=subprocess.STDOUT))
adb("install", "-r", "-g", apk)
for port in (SERVER, ADDON, SEEDER):
    adb("reverse", f"tcp:{port}", f"tcp:{port}")
phone.picture("0-phone")
open_app()
BAD = ("Gone", "Not a video", "Silent", "Nobody has it")
parts = {
    "pages": [partial(pages, name) for name in PHONES],
    "away": [going_back, leaving, filling, turning],
    "trouble": [*(partial(bad_source, source) for source in BAD), offline],
    "motion": [motion],
    "starts": [starts],
}[which]
# Each from the start, so one that gets stuck doesn't keep the others from being tried.
for part in [add_addon, *parts]:
    try:
        part()
    except Stuck:
        pass
    # Something that wasn't there to press. The others still get their turn.
    except (TypeError, IndexError) as error:
        phone.picture("stopped")
        phone.problems.append(f"{part}: {error!r}")
    usual()
    close_app()
    open_app()
for helper in helpers:
    helper.kill()
phone.finish()
