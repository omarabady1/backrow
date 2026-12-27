"""What the checks on an emulator share: touching the app as a person would, by the words on screen."""
import base64
import io
import re
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image

PACKAGE = "app.backrow.test"
ACTIVITY = f"{PACKAGE}/app.backrow.compose.MovieActivity"


def adb(*args):
    return subprocess.run(["adb", *args], capture_output=True, timeout=300).stdout


def shell(line):
    return adb("shell", line).decode(errors="replace")


class Phone:
    def __init__(self, pictures):
        self.pictures = pictures
        pictures.mkdir(parents=True, exist_ok=True)
        self.problems = []
        # The slow emulator's own apps stop answering now and then, and a box about it covers ours.
        shell("settings put global hide_error_dialogs 1")
        shell("settings put secure immersive_mode_confirmations confirmed")
        adb("logcat", "-c")
        # Written as it comes: the emulator's own chatter soon pushes the app's out of its memory.
        self.log = pictures / "log.txt"
        self.logging = subprocess.Popen(
            ["adb", "logcat", "-v", "brief"], stdout=self.log.open("wb")
        )

    def picture(self, name):
        """Goes to the folder and, small, into the log, where it's read without downloading."""
        image = Image.open(io.BytesIO(adb("exec-out", "screencap", "-p"))).convert("RGB")
        image.save(self.pictures / f"{name}.png")
        self.size = image.size
        self.show(image, name, 900)

    def show(self, image, name, most):
        """Puts a picture into the log, no larger than this."""
        image.thumbnail((most, most))
        out = io.BytesIO()
        image.save(out, "JPEG", quality=62)
        print(f"PICTURE {name} {base64.b64encode(out.getvalue()).decode()}", flush=True)

    def film(self, name, doing, seconds=2):
        """Films what `doing` does, and puts the frames side by side: about 15 a second.
        Returns them."""
        filming = subprocess.Popen(
            ["adb", "shell", f"screenrecord --bit-rate 12000000 --time-limit {seconds + 2} /sdcard/film.mp4"]
        )
        time.sleep(1.2)
        doing()
        filming.wait()
        with tempfile.TemporaryDirectory() as folder:
            adb("pull", "/sdcard/film.mp4", f"{folder}/film.mp4")
            # The film itself too, small enough for the log.
            subprocess.run(["ffmpeg", "-v", "error", "-i", f"{folder}/film.mp4", "-vf",
                            "scale=720:720:force_original_aspect_ratio=decrease:force_divisible_by=2",
                            "-crf", "27", "-movflags", "+faststart", f"{folder}/small.mp4"])
            film = Path(folder, "small.mp4").read_bytes()
            print(f"FILM {name} {base64.b64encode(film).decode()}", flush=True)
            subprocess.run(["ffmpeg", "-v", "error", "-i", f"{folder}/film.mp4", "-vf",
                            "mpdecimate,scale=-2:560", "-fps_mode", "vfr", f"{folder}/%03d.jpg"])
            frames = [Image.open(at) for at in sorted(Path(folder).glob("*.jpg"))]
            if not frames:
                self.problems.append(f"nothing moved in {name}")
                return []
            print(name, len(frames), "frames")
            frames = frames[:36]
            wide, tall = frames[0].size
            across = max(1, 2700 // wide)
            sheet = Image.new("RGB", (across * wide, -(-len(frames) // across) * tall))
            for i, frame in enumerate(frames):
                sheet.paste(frame, (i % across * wide, i // across * tall))
        self.show(sheet, name, 2700)
        return frames

    def words(self):
        """What a screen reader finds: words, and where they are."""
        shell("rm -f /sdcard/ui.xml; uiautomator dump /sdcard/ui.xml")
        try:
            tree = ET.fromstring(adb("exec-out", "cat", "/sdcard/ui.xml"))
        except ET.ParseError:
            return []
        found = []
        for node in tree.iter("node"):
            box = [int(n) for n in re.findall(r"-?\d+", node.get("bounds", ""))]
            for words in {node.get("text"), node.get("content-desc")} - {None, ""}:
                if len(box) == 4:
                    found.append((words, ((box[0] + box[2]) // 2, (box[1] + box[3]) // 2)))
        # A box about another app that's too slow for the emulator covers ours all the same.
        at = dict(found)
        if "Wait" in at and any("isn't responding" in words for words in at):
            print("Closed a box:", list(at))
            shell(f"input tap {at['Wait'][0]} {at['Wait'][1]}")
            return []
        return found

    def wait_for(self, pattern, seconds=40):
        """Waits for words on screen, and gives them and where they are."""
        end = time.time() + seconds
        while True:
            found = self.words()
            for words, at in found:
                if re.fullmatch(pattern, words, re.IGNORECASE):
                    return words, at
            if time.time() > end:
                self.picture("stuck")
                self.finish(f"no '{pattern}' on screen, only {[words for words, _ in found][:30]}")
            time.sleep(1)

    def tap(self, pattern, seconds=40):
        words, (x, y) = self.wait_for(pattern, seconds)
        shell(f"input tap {x} {y}")
        return words

    def tap_at(self, across, down):
        """By how far across and down the screen it is, 0 to 1."""
        shell(f"input tap {int(self.size[0] * across)} {int(self.size[1] * down)}")

    def small_window(self, seconds=10):
        """Where the small window is that floats over other apps, or nothing."""
        end = time.time() + seconds
        while time.time() < end:
            for task in re.split(r"\n(?=\s*\* Task\{)", shell("dumpsys activity activities")):
                box = re.search(r"mBounds=Rect\((-?\d+), (-?\d+) - (-?\d+), (-?\d+)\)[^\n]*"
                                r"mWindowingMode=pinned", task)
                if box and PACKAGE in task:
                    # It's on its way there for a moment.
                    time.sleep(2)
                    return tuple(int(n) for n in box.groups())
            time.sleep(0.5)
        return None

    def close_window(self):
        """Drags it down to where Android lets go of it. Gives whether it's gone."""
        for _ in range(3):
            box = self.small_window(3)
            if not box:
                return True
            across, down = (box[0] + box[2]) // 2, (box[1] + box[3]) // 2
            numbers = re.findall(r"cur=(\d+)x(\d+)", shell("dumpsys window displays"))[0]
            wide, tall = map(int, numbers)
            shell(f"input draganddrop {across} {down} {wide // 2} {tall * 93 // 100} 1500")
            time.sleep(2)
        return not self.small_window(2)

    def where_it_froze(self):
        """What the app's main thread was doing when Android said that it doesn't answer."""
        adb("root")
        adb("wait-for-device")
        newest = shell("ls -t /data/anr").split()[:1]
        if not newest:
            return "Android kept no record"
        trace = shell(f"cat /data/anr/{newest[0]}")
        # It's about Android's own processes too, each with a main thread.
        ours = next((each for each in re.split(r"\n(?=----- pid )", trace)
                     if re.search(rf"^Cmd line: {re.escape(PACKAGE)}$", each, re.MULTILINE)), trace)
        # What waits for what is in the threads that stand in our own code or in mpv.
        told = r'^"(main|RenderThread)"|app\.backrow|libbackrow|libmpv|waiting to lock'
        threads = [each for each in ours.split("\n\n") if re.search(told, each, re.MULTILINE)]
        threads.sort(key=lambda each: not each.lstrip().startswith('"main"'))
        return "\n\n".join(each[:2500] for each in threads[:14])

    def finish(self, problem=None):
        """Prints what the app said and what went wrong, and ends."""
        if problem:
            self.problems.append(problem)
        self.logging.terminate()
        log = self.log.read_text(errors="replace").splitlines()
        ours = [
            line[:300]
            for line in log
            # The emulator's graphics talk through the app's own output.
            if re.search(r"BackRow|AndroidRuntime|DEBUG", line) and "s_gl" not in line
        ]
        print("LOG\n" + "\n".join(ours[-250:]))
        ended = shell(f"dumpsys activity exit-info {PACKAGE}")
        print("ENDED", ended[:1000])
        if "(ANR)" in ended:
            self.problems.append("the app froze")
            print("FROZE", self.where_it_froze())
        print("PROBLEMS", self.problems)
        sys.exit(bool(self.problems))
