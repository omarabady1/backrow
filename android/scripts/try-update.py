#!/usr/bin/env python3
"""Updates the released app on an emulator, as a person would.

try-update.py UNSIGNED PICTURES

UNSIGNED has 0.1.0.apk, 98.0.0.apk and 99.0.0.apk, built with -Preal. They're signed and listed with
sign.sh, as a release is, but with a key made here for the occasion. Pictures go to the folder and,
small, into the log.
"""
import base64
import functools
import http.server
import io
import os
import re
import subprocess
import sys
import tempfile
import threading
import time
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image

unsigned, pictures = (Path(path).resolve() for path in sys.argv[1:])
pictures.mkdir(parents=True, exist_ok=True)
scripts = Path(__file__).resolve().parent
site = Path(tempfile.mkdtemp())
package = "app.backrow"
here = "http://127.0.0.1:8788/android/android.yml"


def run(*args, **more):
    return subprocess.run(args, check=True, stdout=subprocess.PIPE, text=True, **more).stdout


def make_key(name):
    """A key as make-key.ps1 makes it, and its fingerprint."""
    made = site.parent / f"{site.name}-{name}"
    run("openssl", "req", "-x509", "-newkey", "rsa:2048", "-sha256", "-days", "30", "-nodes",
        "-subj", "/CN=BackRow", "-keyout", f"{made}.pem", "-out", f"{made}.crt")
    run("openssl", "pkcs12", "-export", "-name", "backrow", "-inkey", f"{made}.pem",
        "-in", f"{made}.crt", "-out", f"{made}.p12", "-passout", "pass:occasion")
    print_ = run("openssl", "x509", "-in", f"{made}.crt", "-noout", "-fingerprint", "-sha256")
    Path(f"{made}.sha256").write_text(print_.split("=")[1].replace(":", "").lower())
    return made


def release(app, version, key):
    """Puts a version where the app looks, as the newest one."""
    env = {
        **os.environ,
        "KEY": base64.b64encode(Path(f"{key}.p12").read_bytes()).decode(),
        "KEY_PASSWORD": "occasion",
        "RELEASE_KEY": f"{key}.sha256",
    }
    to = site / f"android-v{version}"
    run(str(scripts / "sign.sh"), str(unsigned / f"{app}.apk"), str(to), version, env=env)
    (site / "android").mkdir(exist_ok=True)
    (to / "android.yml").rename(site / "android/android.yml")
    return to / "BackRow.apk"


def adb(*args):
    return subprocess.run(["adb", *args], capture_output=True, timeout=120).stdout


def shell(line):
    return adb("shell", line).decode(errors="replace")


def picture(name):
    image = Image.open(io.BytesIO(adb("exec-out", "screencap", "-p"))).convert("RGB")
    image.save(pictures / f"{name}.png")
    image.thumbnail((760, 760))
    out = io.BytesIO()
    image.save(out, "JPEG", quality=62)
    print(f"PICTURE {name} {base64.b64encode(out.getvalue()).decode()}", flush=True)


def nodes():
    """What's on screen: words, and where they are."""
    shell("rm -f /sdcard/ui.xml; uiautomator dump /sdcard/ui.xml")
    try:
        tree = ET.fromstring(adb("exec-out", "cat", "/sdcard/ui.xml"))
    except ET.ParseError:
        return []
    found = []
    for node in tree.iter("node"):
        words = node.get("text") or node.get("content-desc") or ""
        box = [int(n) for n in re.findall(r"-?\d+", node.get("bounds", ""))]
        if words and len(box) == 4:
            found.append((words, ((box[0] + box[2]) // 2, (box[1] + box[3]) // 2)))
    return found


def finish(problem=None):
    log = adb("logcat", "-d", "-v", "brief").decode(errors="replace").splitlines()
    ours = [line for line in log if re.match(r"./(BackRow|PackageInstaller|PackageManager|AndroidRuntime|InstallStag|ActivityManager|ActivityTaskManager)", line)
            and not re.match("[DI]/AndroidRuntime", line)]
    print("LOG\n" + "\n".join(line[:300] for line in ours[-120:]))
    print("PROBLEM", problem)
    sys.exit(problem is not None)


def wait_for(pattern, seconds=60):
    """Waits for words on screen, and says where they are."""
    end = time.time() + seconds
    found = []
    while time.time() < end:
        found = nodes()
        for words, at in found:
            if re.fullmatch(pattern, words, re.IGNORECASE):
                return at
        time.sleep(1)
    picture("stuck")
    finish(f"no '{pattern}' on screen, only {[words for words, _ in found][:30]}")


def tap(pattern, seconds=60):
    x, y = wait_for(pattern, seconds)
    shell(f"input tap {x} {y}")


def has_version(version, seconds=60):
    end = time.time() + seconds
    while time.time() < end:
        if f"versionName={version}\n" in shell(f"dumpsys package {package}").replace("\r", ""):
            return True
        time.sleep(1)
    return False


def open_app(updates=here):
    shell(f"am force-stop {package}")
    shell(f"timeout 60 am start -W -n {package}/app.backrow.compose.MovieActivity --es updates {updates}")


def ready(version):
    """Waits until it's downloaded. On mobile data, which some emulators have, it asks first."""
    wait_for(rf"BackRow {re.escape(version)} is (out|ready)", 90)
    if any(words == "Download" for words, _ in nodes()):
        print(f"{version}: asked before downloading on mobile data")
        picture(f"{version}-asks")
        tap("Download")
    wait_for(rf"BackRow {re.escape(version)} is ready", 180)


handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(site))
server = http.server.ThreadingHTTPServer(("127.0.0.1", 8788), handler)
threading.Thread(target=server.serve_forever, daemon=True).start()
adb("reverse", "tcp:8788", "tcp:8788")
shell("settings put global hide_error_dialogs 1")
android = int(shell("getprop ro.build.version.sdk"))
key = make_key("key")

# From a browser, the first one. Then the first update, which Android asks about.
print(adb("install", str(release("0.1.0", "0.1.0", key))).decode())
release("98.0.0", "98.0.0", key)
open_app()
ready("98.0.0")
picture("1-ready")
tap("Update now")
wait_for("Allow from this source")
picture("2-allow")
tap("Allow from this source")
time.sleep(2)
shell("input keyevent BACK")
# Android 11 closes the app when it's allowed something, and asks about every update.
if android < 31:
    time.sleep(3)
    picture("3-back")
    if not any(re.fullmatch("update|install", words, re.IGNORECASE) for words, _ in nodes()):
        open_app()
        ready("98.0.0")
        tap("Update now")
    tap("update|install")
if not has_version("98.0.0"):
    picture("stuck")
    finish("the first update wasn't installed")
print("the first update is in", flush=True)
updated = time.time()

# The next one: Android 12 and later doesn't ask anymore, unless the last one was under 30 seconds ago.
release("99.0.0", "99.0.0", key)
open_app()
ready("99.0.0")
picture("5-next-ready")
time.sleep(max(0, updated + 40 - time.time()))
tap("Update now")
if android < 31:
    tap("update|install")
if not has_version("99.0.0"):
    picture("stuck")
    finish("the next update wasn't installed")
print("the next update is in")
time.sleep(3)
picture("6-after")
open_app()
time.sleep(6)
picture("7-newest")
if any("is ready" in words for words, _ in nodes()):
    finish("the newest version still offers an update")
if "BackRow" in shell(f"su 0 ls /data/data/{package}/files/updates"):
    finish("the installer is still on the phone")

# Someone else's app isn't taken for an update.
release("99.0.0", "99.0.1", make_key("other"))
open_app()
ready("99.0.1")
tap("Update now")
# Android may ask here, also where it doesn't for a real update.
time.sleep(5)
picture("8-refusing")
if any(re.fullmatch("update|install", words, re.IGNORECASE) for words, _ in nodes()):
    tap("update|install")
wait_for("It wasn't installed. It doesn't fit the BackRow on this phone.")
picture("9-refused")
print("someone else's app was refused")

# And a real download from GitHub, by way of its redirects.
adb("uninstall", package)
adb("install", str(site / "android-v0.1.0/BackRow.apk"))
open_app("https://github.com/omarabady1/backrow/releases/latest/download/latest.yml")
wait_for(r"BackRow \d+\.\d+\.\d+ is (out|ready)", 60)
if any(words == "Download" for words, _ in nodes()):
    tap("Download")
wait_for(r"BackRow \d+\.\d+\.\d+ is ready", 180)
print("a file from GitHub's releases arrived whole")
finish()
