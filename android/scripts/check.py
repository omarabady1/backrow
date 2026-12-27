#!/usr/bin/env python3
"""Goes through the app on an emulator, as a person would: finding something to watch, playing it from
a torrent with a friend in the party, and the episodes of a show.

check.py APK TOOLS PICTURES

A room server has to be on port 8787. TOOLS has the examples `friend` and `seed`.

Pictures go to the folder and, small, into the log, where they can be read without downloading.
"""
import base64
import io
import re
import shutil
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image

apk, tools, pictures = sys.argv[1:]
package = "app.backrow.test"
activity = f"{package}/app.backrow.compose.MovieActivity"
scripts = Path(__file__).parent
sample = str(scripts.parent / "sample/sample.mkv")
ports = {"room server": 8787, "addon": 8791, "seeder": 8793}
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


def tap_middle(times=1):
    """Several touches in one go: the controls go away by themselves after a few seconds."""
    width, height = size()
    touch = f"input tap {width // 2} {height // 2}"
    shell("; sleep 1; ".join([touch] * times))


def find(label, tries=8):
    """Where it is. What's in front comes last."""
    found = []
    for _ in range(tries):
        found = nodes()
        for words, at in reversed(found):
            if re.fullmatch(label, words, re.IGNORECASE):
                return at
        time.sleep(1)
    picture(f"stuck-{len(problems)}")
    problems.append(f"no '{label}' on screen, only {[words for words, _ in found][:40]}")
    return None


def tap(label, tries=8):
    at = find(label, tries)
    if at:
        shell(f"input tap {at[0]} {at[1]}")
        time.sleep(1)
    return at


class Stuck(Exception):
    """What was looked for isn't there, and the rest of the part can't go on without it."""


def need(label, tries=8):
    """The same, for what the part doesn't go on without."""
    if not tap(label, tries):
        raise Stuck


def scroll_to(label):
    """Down the page until it's there."""
    for _ in range(8):
        if any(words == label for words, _ in nodes()):
            return True
        shell("input swipe 500 1500 500 700 400")
        time.sleep(1)
    return False


def write(field, words):
    need(field)
    for _ in range(3):
        shell("input text '" + words.replace(" ", "%s") + "'")
        # On a slow emulator letters come late, or not at all.
        for _ in range(5):
            time.sleep(1)
            if any(said == words for said, _ in nodes()):
                return
        picture("mistyped")
        shell("input keyevent MOVE_END; input keyevent" + " DEL" * (len(words) + 5))
    problems.append(f"'{words}' couldn't be typed")
    raise Stuck


def expect(what, holds):
    if not holds:
        problems.append(what)


def size():
    image = Image.open(io.BytesIO(adb("exec-out", "screencap", "-p")))
    return image.size


def has_movie(name):
    """The sample's red bar and white time are in a picture. The bar goes off the side now and then."""
    for _ in range(3):
        small = picture(name).resize((192, 108))
        reds = sum(1 for r, g, b in small.getdata() if r > 150 and g < 70 and b < 80)
        whites = sum(1 for r, g, b in small.getdata() if min(r, g, b) > 200)
        if reds > 20 and whites > 100:
            return True
        time.sleep(0.7)
    return False


seeded = Path(tempfile.mkdtemp())
shutil.copy(sample, seeded)
helpers = []


def start(*command, **more):
    helpers.append(subprocess.Popen(command, text=True, **more))
    return helpers[-1]


tracker = f"http://127.0.0.1:{ports['addon']}/announce"
seeder = start(f"{tools}/seed", str(seeded / "sample.mkv"), str(ports["seeder"]), tracker,
               stdout=subprocess.PIPE)
info_hash = seeder.stdout.readline().strip()
start(sys.executable, str(scripts / "stand_in.py"), sample, info_hash, str(ports["seeder"]),
      stdout=(pictures / "addon.txt").open("w"), stderr=subprocess.STDOUT)
adb("install", "-r", "-g", apk)
for port in ports.values():
    adb("reverse", f"tcp:{port}", f"tcp:{port}")
shell("settings put secure immersive_mode_confirmations confirmed")
# The slow emulator's own apps stop answering now and then, and a box about it covers ours.
shell("settings put global hide_error_dialogs 1")
adb("logcat", "-c")
# Written as it comes: the emulator's own chatter soon pushes the app's out of its memory.
log_file = pictures / "log.txt"
logging = subprocess.Popen(["adb", "logcat", "-v", "brief"], stdout=log_file.open("wb"))


def finish():
    """Prints what the app said and what went wrong, and ends."""
    logging.terminate()
    for helper in helpers:
        helper.kill()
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


def code_for_friends():
    # A picture first would take so long that the controls are gone again.
    tap_middle()
    for words, _ in nodes():
        if found := re.search(r"\b(\d{4}) (\d{4})\b", words):
            picture("09-controls")
            return "".join(found.groups())


def open_app():
    shell(f"am force-stop {package}")
    print(shell(f"am start -W -n {activity} --es server http://127.0.0.1:{ports['room server']}"
                f" --es skips http://127.0.0.1:{ports['addon']}/skips"))
    time.sleep(12)
    if not shell(f"pidof {package}").strip():
        problems.append("the app closed by itself at the start")
        finish()


def addon():
    """An addon of their own, and its lists."""
    picture("01-home")
    need("Addons")
    write("The addon's link", f"http://127.0.0.1:{ports['addon']}/manifest.json")
    picture("02-addons")
    shell("input keyevent ENTER")
    expect("the addon wasn't added", find("Use Stand-in"))
    picture("03-added")
    shell("input keyevent BACK")
    time.sleep(2)
    need("Shows")
    time.sleep(6)
    picture("04-shows")
    need("Home")
    expect("the addon's list isn't on Home", scroll_to("Check movies"))


def folder():
    """Another folder for movies, which this phone has to be asked for."""
    need("Settings")
    expect("Downloads isn't where movies go", scroll_to("Downloads/BackRow"))
    shell("mkdir -p /sdcard/Movies/Films")
    need("Change folder")
    time.sleep(3)
    picture("20-choosing")
    tap("Films")
    need("Use this folder")
    need("Allow")
    time.sleep(2)
    picture("21-asking")
    need("Open the phone's settings")
    time.sleep(3)
    picture("22-allowing")
    need("Allow access to manage all files")
    shell("input keyevent BACK")
    time.sleep(3)
    picture("23-folder")
    expect("the folder wasn't changed", find("Movies/Films"))
    need("Use Downloads")
    expect("it didn't go back to Downloads", find("Downloads/BackRow"))


def quick():
    """One title right after another: the first one's cover doesn't stay in front of the second."""
    scroll_to("Check movies")
    shell("input swipe 500 1300 500 900 400")
    time.sleep(3)
    second = find("Ticket Check")
    if not second:
        raise Stuck
    # A slow emulator can need longer than this for "back", and then the touch is still the first's.
    for _ in range(3):
        need("The Long Way Home")
        time.sleep(3)
        # While its page is still on its way out.
        shell(f"input keyevent BACK; sleep 0.3; input tap {second[0]} {second[1]}")
        for moment in "abc":
            picture(f"24-second-{moment}")
        time.sleep(3)
        picture("25-second")
        opened = any(words == "Use a file on your phone" for words, _ in nodes())
        if opened:
            break
    expect("the second title didn't open", opened)
    shell("input keyevent BACK")
    picture("26-closing")
    time.sleep(2)
    picture("27-closed")


def saved():
    """The movies that were downloaded, whole or not."""
    return "sample.mkv" in shell("ls -R /sdcard/Download/BackRow")


def notices():
    """What the app says in notifications."""
    said = shell("dumpsys notification --noredact")
    ours = said[:said.find("mArchive")].split("NotificationRecord(")
    ours = [one for one in ours if f"pkg={package} " in one]
    return " ".join(re.findall(r"android\.(?:title|text)=\S+ \((.*)\)", "\n".join(ours)))


def wait_for(holds, seconds):
    end = time.time() + seconds
    while time.time() < end:
        if holds():
            return True
        time.sleep(1)
    return False


def download():
    need("Download")
    need("A torrent")
    if not any(words == "Download" for words, _ in nodes()[-3:]):
        problems.append("the button under the sources doesn't say Download")
    picture("30-sources")
    need("I have the rights to share and watch this")
    need("Download")
    time.sleep(3)


def downloads():
    """A download that waits for Wi-Fi, goes on while the app isn't on screen, plays and is deleted,
    and one that's watched while it's on its way."""
    need("Search")
    write("Search movies and shows", "ticket check")
    time.sleep(4)
    need("Ticket Check")
    time.sleep(3)
    shell("svc wifi disable")
    time.sleep(5)
    download()
    picture("31-waits")
    expect("it doesn't wait for Wi-Fi", find("Waits for Wi-Fi"))
    expect("there's no way to use mobile data", find("Use mobile data"))
    need("Pause")
    expect("it can't be paused", find("Paused"))
    need("Resume")
    shell("input keyevent HOME")
    shell("svc wifi enable")
    expect("a notification doesn't show how far it is", wait_for(lambda: "% ·" in notices(), 60))
    shell("cmd statusbar expand-notifications")
    time.sleep(2)
    picture("32-notification")
    shell("cmd statusbar collapse")
    expect("it doesn't go on while the app isn't on screen", wait_for(lambda: "Downloaded" in notices(), 90))
    print("NOTIFICATIONS", notices())
    print(shell(f"am start -W -n {activity}"))
    time.sleep(3)
    picture("33-downloaded")
    need("Downloaded")
    time.sleep(2)
    picture("34-page")
    need("Play")
    time.sleep(10)
    expect("a downloaded movie doesn't show", has_movie("35-from-the-file"))
    shell("input keyevent BACK")
    time.sleep(3)
    need("Delete")
    picture("36-asks")
    need("Delete it")
    time.sleep(3)
    expect("a deleted movie is still there", not saved())
    expect("a deleted movie is still in the list", find("Nothing downloaded yet.*"))
    picture("37-deleted")
    shell("input keyevent BACK")
    time.sleep(2)

    download()
    picture("38-on-its-way")
    need("Play")
    time.sleep(10)
    expect("a movie doesn't show while it's downloaded", has_movie("39-meanwhile"))
    shell("input keyevent BACK")
    expect("it didn't go on after the movie was left", find("Downloaded", 30))
    # The way there from Home.
    shell("input keyevent BACK")
    time.sleep(2)
    need("Home")
    need("Downloads")
    need("Delete")
    need("Delete it")
    expect("the list isn't empty again", find("Nothing downloaded yet.*"))
    shell("input keyevent BACK")
    time.sleep(2)
    need("Search")
    need("Clear search")


def movie():
    """A movie, from a torrent, with a friend."""
    need("Search")
    write("Search movies and shows", "ticket check")
    time.sleep(4)
    picture("05-search")
    need("Ticket Check")
    time.sleep(3)
    picture("06-title")
    need("Play")
    need("A torrent")
    need("I have the rights to share and watch this")
    picture("07-sources")
    told = [words for words, _ in nodes()]
    expect(f"the site and the seeders aren't on the source: {told}",
           {"12 seeders", "Example Site", "2.1 GB"} <= set(told))
    need("Play")
    time.sleep(14)
    # The emulator's Wi-Fi goes away now and then, and the app asks then.
    if at := next((at for words, at in nodes() if words == "Download it now"), None):
        shell(f"input tap {at[0]} {at[1]}")
        time.sleep(10)
    expect("the movie doesn't show when it plays alone", has_movie("08-alone"))
    print("MEMORY", re.findall(r"TOTAL PSS:\s+(\d+)", shell(f"dumpsys meminfo {package}")))
    print("PROCESSOR\n", shell("top -b -n 1 -m 6 | tail -8"))

    # The controls come with the first touch, or go when they were still there.
    code = code_for_friends() or code_for_friends()
    if not code:
        problems.append("no code for friends")
    else:
        heard = Path(tempfile.mkdtemp(), "friend.txt")
        with_friend = start(f"{tools}/friend", f"http://127.0.0.1:{ports['room server']}", code, sample, "180",
                            stdin=subprocess.PIPE, stdout=heard.open("w"), stderr=subprocess.STDOUT)
        # The room waits while the friend's download is behind, for as long as that takes.
        end = time.time() + 90
        while time.time() < end and not re.search(
                r"here=2 playing=true.* drift=Some.*Downloaded", heard.read_text(errors="replace")):
            time.sleep(1)
        # Back to where there's enough of this minute left for the rest.
        with_friend.stdin.write('movie {"do":"seek","to":5}\n')
        with_friend.stdin.flush()
        # The controls stay while it waits, and go a little after.
        time.sleep(8)
        expect("the movie doesn't show in a party", has_movie("10-with-friend"))
        # The first touch brings the controls, and the second pauses for both.
        tap_middle(2)
        time.sleep(1.5)
        picture("11-paused")
        # The friend presses play after 4 seconds; then it's this phone's turn.
        time.sleep(5)
        # Who is ready shows under the button then, so it isn't in the middle of the screen.
        expect("there's no way to play on after a pause", tap("Play"))
        time.sleep(7)
        picture("12-again")
        time.sleep(3)
        with_friend.stdin.write('movie {"do":"leave"}\n')
        with_friend.stdin.flush()
        time.sleep(3)
        with_friend.kill()
        said = heard.read_text(errors="replace")
        print("FRIEND\n" + said)
        lines = said.splitlines()
        along = [line for line in lines if "here=2 playing=true" in line and "drift=Some" in line]
        expect("the friend never watched along", along)
        expect("the friend didn't get the torrent", any(re.search(r"from \d|Downloaded", line) for line in lines))
        # While the room waits for someone, the friend says so.
        paused = [i for i, line in enumerate(lines) if re.search(r"here=2 playing=false at=[1-9]", line)]
        expect("a pause on the phone didn't reach the friend", paused)
        if paused:
            on = any("playing=true" in line for line in lines[paused[0]:])
            expect("the movie didn't go on after both pressed play", on)
    shell("input keyevent BACK")
    time.sleep(3)
    picture("13-left")
    tap("Keep it")
    shell("input keyevent BACK")
    time.sleep(1)


def show():
    """The first episode of a show, and the next one from the player."""
    need("Home")
    need("Shows")
    scroll_to("Check Show")
    need("Check Show")
    time.sleep(3)
    shell("input swipe 500 1700 500 900 400")
    time.sleep(1)
    picture("14-episodes")
    need(r"2\. Second")
    need("A link")
    need("I have the rights to share and watch this show")
    need("Play")
    time.sleep(10)
    expect("the episode doesn't show", has_movie("15-episode"))
    # Paused, so the controls stay.
    tap_middle(2)
    time.sleep(1)
    need("Subtitles")
    need("Turn off")
    shell("input keyevent BACK")
    need("Next episode")
    time.sleep(12)
    expect("the next episode doesn't show", has_movie("15-next"))
    tap_middle(2)
    time.sleep(1)
    expect("it isn't the next episode", any("S01E03" in words for words, _ in nodes()))
    need("Subtitles")
    time.sleep(1)
    picture("15-subtitles-still-off")
    expect("the subtitles didn't stay off", not any(words == "Turn off" for words, _ in nodes()))
    shell("input keyevent BACK")
    need("Previous episode")
    time.sleep(12)
    tap_middle(2)
    time.sleep(1)
    expect("it isn't the previous episode", any("S01E02" in words for words, _ in nodes()))
    need("Episodes")
    time.sleep(2)
    picture("16-episode-panel")
    need(r"3\. Third")
    time.sleep(3)
    picture("17-another")


def said_title(episode):
    return any(episode in words for words, _ in nodes())


def skips():
    """Past the opening of an episode, and on to the next one by itself, which has nothing to skip."""
    need("Shows")
    scroll_to("Skip Show")
    need("Skip Show")
    time.sleep(3)
    shell("input swipe 500 1700 500 900 400")
    time.sleep(1)
    need(r"1\. First")
    need("A link")
    need("I have the rights to share and watch this show")
    need("Play")
    expect("there's no way past the opening", at := find("Skip intro", 15))
    picture("40-skip-intro")
    if at:
        shell(f"input tap {at[0]} {at[1]}")
    # The credits are 8 seconds on, and the next episode 10 after that.
    expect("the next episode isn't announced", find(r"Next episode in \d+.*", 15))
    picture("41-next-in")
    time.sleep(22)
    expect("the next episode doesn't show", has_movie("42-next"))
    tap_middle(2)
    time.sleep(1)
    expect("it isn't the next episode", said_title("S01E02"))
    expect("there's something to skip where nothing is known",
           not any(words == "Skip intro" for words, _ in nodes()))
    shell("input keyevent BACK")
    time.sleep(2)


def my_list():
    """A title that's put on My List is on Home, also the next time, until it's taken off."""
    scroll_to("Check movies")
    need("Ticket Check")
    time.sleep(3)
    need("Add to My List")
    expect("the button doesn't say that it's on the list", find("Remove from My List"))
    picture("40-listed")
    shell("input keyevent BACK")
    time.sleep(2)
    # The row before the addons' own.
    shell("input swipe 500 700 500 1500 400")
    expect("the list isn't on Home", find("My List"))
    open_app()
    expect("the list isn't there the next time", scroll_to("My List"))
    picture("41-my-list")
    # Its poster in this row: the addon's own list has one too.
    row = find("My List")
    if not row:
        raise Stuck
    shell(f"input tap 200 {row[1] + 250}")
    time.sleep(3)
    need("Remove from My List")
    picture("42-taken-off")
    shell("input keyevent BACK")
    time.sleep(2)
    expect("the row is still there", not any(words == "My List" for words, _ in nodes()))
    picture("43-without")


def lines():
    """Subtitles from this phone, moved by pressing one of their lines."""
    shell("mkdir -p /sdcard/Download")
    adb("push", str(scripts.parent.parent / "rust/testdata/lines.srt"), "/sdcard/Download/lines.ar.srt")
    # Android's file picker shows only what its media index knows.
    shell("content call --uri content://media --method scan_volume --arg external_primary")
    need("Shows")
    scroll_to("Check Show")
    need("Check Show")
    time.sleep(3)
    shell("input swipe 500 1700 500 900 400")
    time.sleep(1)
    need(r"1\. First")
    need("A link")
    # The rights to this show are ticked already, since it was played before.
    need("Play")
    time.sleep(10)
    # Paused, so the controls stay.
    tap_middle(2)
    time.sleep(1)
    need("Subtitles")
    need("Add a file from this phone")
    time.sleep(3)
    picture("40-choosing")
    need(r"lines\.ar\.srt")
    time.sleep(4)
    picture("41-added")
    need("Timing and look")
    need("Press the line you hear")
    time.sleep(2)
    picture("42-lines")
    timed = r"Timed by the line you pressed\.|Timed to this movie\."
    expect("they're timed before a line is pressed",
           not any(re.fullmatch(timed, words) for words, _ in nodes()))
    numbers = [re.fullmatch(r".*رقم (\d+)\W*", words) for words, _ in nodes()]
    numbers = [found[1] for found in numbers if found]
    print("LINES", numbers)
    if len(numbers) < 3:
        problems.append(f"there are no lines to press, only {numbers}")
        raise Stuck
    # The last one may be half behind the edge.
    need(rf".*رقم {numbers[-2]}\W*")
    expect("pressing a line didn't move the subtitles", find(timed))
    picture("43-pressed")
    need("Back to the list")
    expect("it doesn't go back to the timing", find("Match the movie"))


def settings():
    """The download that stayed, and where it is."""
    here = shell("ls -R /sdcard/Download/BackRow")
    expect(f"the movie isn't in Downloads: {here}", "sample.mkv" in here)
    need("Settings")
    time.sleep(1)
    picture("18-settings")
    need("Downloads · .*")
    time.sleep(1)
    picture("19-downloads")
    expect("the download isn't in the list", any("sample.mkv" in words for words, _ in nodes()))


# Each from the start, so one that gets stuck doesn't keep the others from being tried.
for part in (addon, quick, downloads, movie, show, skips, lines, settings, folder, my_list):
    open_app()
    try:
        part()
    except Stuck:
        problems[-1] = f"{part.__name__}: {problems[-1]}"
finish()
