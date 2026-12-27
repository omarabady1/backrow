#!/usr/bin/env python3
"""What check.py uses instead of the internet, on this computer only: an addon with movies and two
shows, their video as a link and as a torrent, the tracker for that torrent, and where the opening and
credits of one show are.

stand_in.py MOVIE INFO_HASH SEEDER_PORT
"""
import json
import re
import socket
import struct
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qsl, unquote, urlsplit

PORT = 8791
HERE = f"http://127.0.0.1:{PORT}"
SHOW = "check:show"
NAMES = [
    "The Long Way Home", "Ticket Check", "A Cup of Tea", "Lighthouse", "Paper Boats", "The Quiet Hour",
    "Two Rivers", "Snow on the Roof", "Old Friends", "The Last Reel", "Sunday Market",
    "Blue Door Check",
]
STORY = (
    "Two friends find an old projector in a closed cinema, and spend one summer bringing it back "
    "for the whole street."
)


def movie_card(at):
    return {
        "id": f"check:{at}",
        "type": "movie",
        "name": NAMES[at % len(NAMES)] + ("" if at < len(NAMES) else f" {at // len(NAMES) + 1}"),
        "releaseInfo": str(1950 + at),
        "description": STORY,
    }


SHOW_CARD = {
    "id": SHOW,
    "type": "series",
    "name": "Check Show",
    "releaseInfo": "2020–",
    "description": STORY,
}


# The service with the parts to skip goes by IMDb ids, so this one has something like it.
SKIP_SHOW = "tt9000001"
SKIP_CARD = {**SHOW_CARD, "id": SKIP_SHOW, "name": "Skip Show"}


def parts_to_skip(asked):
    """Of the first episode only, as TheIntroDB says it."""
    first = {"imdb_id": SKIP_SHOW, "season": "1", "episode": "1"}
    if any(asked.get(name) != value for name, value in first.items()):
        return None
    return {
        "tvdb_id": 1, "type": "tv", "season": 1, "episode": 1,
        "group_duration_ms": int(asked["duration_ms"]),
        "intro": [{"start_ms": None, "end_ms": 40_000}],
        "credits": [{"start_ms": 48_000, "end_ms": None}],
    }


def episodes(show=SHOW):
    for season in (1, 2):
        for number in range(1, 6):
            yield {
                "id": f"{show}:{season}:{number}",
                "season": season,
                "episode": number,
                "title": ["First", "Second", "Third", "Fourth", "Fifth"][number - 1],
                "released": f"202{season}-01-0{number}T00:00:00.000Z",
                "overview": STORY,
            }


def answer(path):
    if path == "/manifest.json":
        return {
            "id": "check.stand-in",
            "version": "1.0.0",
            "name": "Stand-in",
            "description": "For checking BackRow",
            "types": ["movie", "series"],
            "idPrefixes": ["check:", SKIP_SHOW],
            "resources": ["catalog", "meta", "stream"],
            "catalogs": [
                {"type": "movie", "id": "movies", "name": "Check movies",
                 "extra": [{"name": "search"}, {"name": "skip"}]},
                {"type": "series", "id": "shows", "name": "Check shows"},
            ],
        }
    parts = [unquote(part) for part in path.removesuffix(".json").split("/")[1:]]
    if parts[0] == "catalog" and parts[1] == "series":
        return {"metas": [SHOW_CARD, SKIP_CARD]}
    if parts[0] == "catalog":
        extra = parts[3] if len(parts) > 3 else ""
        if search := re.search(r"search=([^&]*)", extra):
            words = search[1].lower()
            return {"metas": [c for c in map(movie_card, range(12)) if words in c["name"].lower()]}
        skip = int((re.search(r"skip=(\d+)", extra) or [0, 0])[1])
        return {"metas": [movie_card(at) for at in range(skip, min(skip + 20, 60))]}
    if parts[0] == "meta" and parts[2] == SHOW:
        return {"meta": {**SHOW_CARD, "videos": list(episodes())}}
    if parts[0] == "meta" and parts[2] == SKIP_SHOW:
        return {"meta": {**SKIP_CARD, "videos": list(episodes(SKIP_SHOW))}}
    if parts[0] == "meta":
        more = {"runtime": "1 h 34 min", "genres": ["Drama"], "imdbRating": "7.4",
                "director": ["Sam Check"], "cast": ["Ada Check", "Noor Check"]}
        return {"meta": {**movie_card(int(parts[2].split(":")[1])), **more}}
    if parts[0] == "stream" and parts[2] == f"check:{NAMES.index('Blue Door Check')}":
        return {"streams": [
            {"name": "Check", "description": "Gone", "url": f"{HERE}/gone.mkv"},
            {"name": "Check", "description": "Not a video", "url": f"{HERE}/words.mkv"},
            {"name": "Check", "description": "Silent", "url": f"{HERE}/silent.mkv"},
            {"name": "Check", "description": "Nobody has it", "infoHash": "ab" * 20,
             "sources": [f"tracker:{HERE}/nobody"]},
        ]}
    if parts[0] == "stream":
        return {"streams": [
            {"name": "Check\n1080p", "description": "A link", "url": f"{HERE}/video/{parts[2]}.mkv",
             "behaviorHints": {"videoSize": 1_400_000_000, "filename": "Check.1080p.WEB-DL.mkv"}},
            {"name": "Check\n1080p BluRay", "infoHash": info_hash,
             "description": "A torrent\n👤 12 💾 2.1 GB ⚙️ Example Site",
             "fileIdx": 0, "sources": [f"tracker:{HERE}/announce"]},
        ]}
    return None


class Answers(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        path = urlsplit(self.path).path
        if path.startswith("/video/"):
            return self.video()
        if path == "/words.mkv":
            return self.give(b"This is not a video. " * 5000, "video/x-matroska")
        if path == "/silent.mkv":
            time.sleep(90)
            return self.give(b"", "video/x-matroska", 503)
        if path == "/nobody":
            return self.give(b"d8:intervali60e5:peers0:e", "text/plain")
        if path == "/announce":
            peer = socket.inet_aton("127.0.0.1") + struct.pack(">H", seeder)
            return self.give(b"d8:intervali60e5:peers6:" + peer + b"e", "text/plain")
        asked = dict(parse_qsl(urlsplit(self.path).query))
        found = parts_to_skip(asked) if path == "/skips" else answer(path)
        self.give(json.dumps(found or {}).encode(), "application/json", 200 if found else 404)

    def give(self, body, kind, status=200):
        self.send_response(status)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def video(self):
        size = len(movie)
        asked = re.match(r"bytes=(\d+)-(\d*)", self.headers.get("range", ""))
        start = int(asked[1]) if asked else 0
        end = min(int(asked[2]) if asked and asked[2] else size - 1, size - 1)
        self.send_response(206 if asked else 200)
        self.send_header("accept-ranges", "bytes")
        self.send_header("content-type", "video/x-matroska")
        self.send_header("content-length", str(end - start + 1))
        if asked:
            self.send_header("content-range", f"bytes {start}-{end}/{size}")
        self.end_headers()
        try:
            self.wfile.write(movie[start:end + 1])
        except OSError:
            self.close_connection = True

    def log_message(self, form, *args):
        print(form % args, flush=True)


if __name__ == "__main__":
    movie = Path(sys.argv[1]).read_bytes()
    info_hash, seeder = sys.argv[2], int(sys.argv[3])
    ThreadingHTTPServer(("127.0.0.1", PORT), Answers).serve_forever()
