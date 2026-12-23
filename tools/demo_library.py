"""An invented music library for public screenshots. Nothing in it is real.
usage: demo_library.py FOLDER"""
import csv, json, math, os, pathlib, random, subprocess, sys
import numpy as np
from PIL import Image

root = pathlib.Path(sys.argv[1]); random.seed(11)
lib, cat = root / "library", root / "catalog"
(lib / "_covers").mkdir(parents=True, exist_ok=True); cat.mkdir(parents=True, exist_ok=True)

# Three tunes of our own making, shared by every file.
def tune(seed, bpm, scale, path):
    rate, length = 22050, 190
    rng = np.random.default_rng(seed); out = np.zeros(rate * length); beat = 60 / bpm
    def add(at, wave):
        a = int(at * rate); b = min(len(out), a + len(wave)); out[a:b] += wave[: b - a]
    parts = [.35, .7, 1, .55, 1, .25, 1, .8, .4]
    for n in range(int(length / beat)):
        t = n * beat; force = parts[int(t / length * len(parts))]
        s = np.arange(int(.22 * rate)) / rate
        if force > .5 and n % 2 == 0: add(t, .8 * force * np.sin(2 * np.pi * (45 * s + 9 * (1 - np.exp(-s * 30)))) * np.exp(-s * 14))
        if force > .6 and n % 4 == 2: add(t, .25 * force * rng.normal(size=len(s)) * np.exp(-s * 25))
        s = np.arange(int(beat * 1.6 * rate)) / rate
        for k in range(2):
            f = 220 * 2 ** (scale[rng.integers(len(scale))] / 12) * (1 + k)
            add(t + k * beat / 2, .16 * force * np.sign(np.sin(2 * np.pi * f * s)) * np.exp(-s * 5))
        f = 55 * 2 ** (scale[(n // 8) % len(scale)] / 12); add(t, .3 * force * np.sin(2 * np.pi * f * s) * np.exp(-s * 2))
    pcm = (np.tanh(out) * 26000).astype("<i2").tobytes()
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "s16le", "-ar", str(rate), "-ac", "1", "-i", "-", "-b:a", "64k", str(path)], input=pcm, check=True)
tunes = []
for n, (bpm, scale) in enumerate([(104, [0, 3, 5, 7, 10]), (86, [0, 2, 4, 7, 9]), (124, [0, 2, 3, 7, 8])]):
    tunes.append(root / f"tune{n}.mp3"); tune(n, bpm, scale, tunes[-1])

RAMPS = [["0b1030", "263a78", "e0567a", "ffb36b", "fff0c9"], ["10251f", "1f5b4c", "5fae6e", "cfe58a", "fbfbe3"], ["2b0f2e", "7a1f4f", "e2413f", "ff9a3c", "ffe9a6"],
 ["0d2136", "16598a", "38a8c9", "a6e3e0", "fdfbf0"], ["2a1a12", "6d3b22", "c97c3d", "efc88b", "fff6df"], ["191433", "4b3aa0", "9a7bea", "f0b3e8", "fff1fa"],
 ["1a1a1a", "4a4a4a", "8f8f8f", "d0d0d0", "ffffff"], ["0f2a2a", "e8503a", "f7c948", "f5efe0", "2f7f79"], ["f2e9d8", "d24b3e", "20304f", "f0b541", "7fb0a8"], ["e9f1f2", "f27c9b", "343a6b", "7cc3d6", "ffd977"]]
BAYER = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]
def cover(seed, path):
    r = random.Random(seed); ramp = [tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)) for h in RAMPS[seed % len(RAMPS)]]
    n = 40; kind = (seed * 7 + seed // 10) % 11; px, py, w = r.uniform(.25, .75), r.uniform(.28, .5), r.uniform(.13, .24); im = Image.new("RGB", (n, n)); a, b = r.uniform(3, 9), r.uniform(0, 6)
    def level(x, y):
        d = math.hypot(x - px, y - py)
        if kind == 0: return 4 if d < w else (1 + y * 2 if y < .62 else (0 if math.sin(y * 60 + math.sin(x * a) * 2) > 0 else 3))
        if kind == 1: return max(0, 3.6 - 3 * abs(math.sin(d * a * 2.2 + b)))
        if kind == 2: return 4 if d < w * .7 else (0 if y > .55 + .16 * math.sin(x * a + b) else 1 if y > .4 + .14 * math.sin(x * a * .7) else 2 + y)
        if kind == 3: return [0, 2, 3, 4][int((math.atan2(y - .5, x - .5) + math.pi) * a / 2) % 4]
        if kind == 4:
            h = r2[int(x * 8)]; return (4 if int(x * 40) % 5 in (1, 2) and int(y * 40) % 4 == 1 and (int(x * 40) * 7 + int(y * 40) * 3) % 5 else 0) if y > h else 1 + y * 2.4
        if kind == 5: return 3.4 if abs(x - .5) < .3 and .2 < y < .85 and not (abs(x - .5) < .22 and .28 < y < .6) else (4 if abs(x - .5) < .22 and .28 < y < .6 and d > .12 else 1)
        if kind == 6: return 4 if (int(x * 5) + int(y * 5)) % 2 and math.hypot(x * 5 % 1 - .5, y * 5 % 1 - .5) < .4 else int(x * 5 + y * 5) % 3
        if kind == 7: return 3 if abs(y - .5 - .22 * math.sin(x * a + b)) < .06 else 4 if abs(y - .4 - .2 * math.sin(x * a + b + .8)) < .04 else y * 1.6
        if kind == 8:
            ex, ey = (x - .47) / .27, (y - .5) / .17; fish = ex * ex + ey * ey < 1 or (.7 < x < .9 and abs(y - .5) < (x - .68) * .9)
            return (0 if math.hypot(x - .32, y - .46) < .035 else 3.2 - (y - .4) * 4) if fish else 1 + .8 * math.sin(y * 26)
        if kind == 9: return 4 if abs(x - .5) + abs(y - .5) < .16 else 3 - 5 * abs(abs(x - .5) + abs(y - .5) - .3)
        stem = abs(x - .5 - .05 * math.sin(y * 7)) < .02 and y > .3
        leaf = any(((x - .5 - s * .15) / .15) ** 2 + ((y - q) / .05) ** 2 < 1 for s, q in ((1, .4), (-1, .5), (1, .6), (-1, .7)))
        return 0 if y > .86 else 3.2 if leaf or stem else 4 if d < w * .5 else 1.2 + y
    r2 = [r.uniform(.3, .7) for _ in range(9)]
    for y in range(n):
        for x in range(n):
            v = min(4, max(0, level(x / n, y / n))); lo = int(v)
            im.putpixel((x, y), ramp[min(4, lo + (v - lo > (BAYER[y % 4][x % 4] + .5) / 16))])
    im.resize((640, 640), Image.NEAREST).save(path, quality=93)

ARTISTS = "Salt Ferry|Moth Parade|The Low Lanterns|Ada Quill|Kite Weather|Paper Harbour|Glass Orchard|Juno Marrow|Tin Comet|Half Moon Laundry|Oslo Bakery Fire|Nine Quiet Dogs|Velvet Ladder|Morrow & Finch|Copper Tide|Slow Telescope|Pilot Whale Choir|Ivy Undertow|Radio Fennel|North of Sunday".split("|")
A = "Paper|Slow|Glass|Winter|Borrowed|Salt|Quiet|Second|Copper|Midnight|Soft|Distant|Golden|Broken|Green|Last|Hollow|Electric|Little|Open".split("|")
B = "Harbour|Weather|Engines|Windows|Gardens|Signals|Rivers|Machines|Letters|Animals|Stairs|Oceans|Lanterns|Mornings|Satellites|Kitchens|Bridges|Holiday|Thunder|Maps".split("|")
used = set()
def name():
    while True:
        text = f"{random.choice(A)} {random.choice(B)}"
        if text not in used: used.add(text); return text
extra = ["Ferry Home", "Eleven Swimmers", "Tell the Tide", "Good Morning, Static", "Umbrella Season", "Nobody's Compass", "Cloud Motel", "Saturday Is a Boat", "Small Hours", "Rain on the Aerial", "Long Way to the Lake", "Postcards from the Moon"]
rows, tracks, albums = [], [], []
for artist in ARTISTS:
    for _ in range(random.choice([2, 2, 3])):
        album = extra.pop() if extra and random.random() < .4 else name(); number = len(albums); ident = f"demo{number:018d}"
        cover(number, lib / "_covers" / f"{ident}.jpg"); albums.append(ident)
        folder = lib / artist / album; folder.mkdir(parents=True, exist_ok=True)
        for _ in range(random.randint(4, 8)):
            title = name() if len(used) < 330 else f"{random.choice(A)} {random.choice(B)} II"; seconds = random.randint(140, 320); at = len(tracks) + 1
            file = folder / f"{at}. {title}.mp3"
            if not file.exists(): os.link(tunes[number % 3], file)
            tracks.append(dict(track=title, artists=[{"name": artist}], album=album, album_id=ident, duration="3:10", track_id=f"song{at:018d}",
              date_added=f"202{random.randint(3, 6)}-{random.randint(1, 11):02d}-{random.randint(1, 28):02d}T12:00:00Z"))
with open(cat / "spotify_unique_tracks.csv", "w", newline="", encoding="utf-8-sig") as f:
    w = csv.writer(f); w.writerow("track artists album duration track_url track_id sources album_id".split())
    for t in tracks: w.writerow([t["track"], t["artists"][0]["name"], t["album"], t["duration"], "", t["track_id"], "", t["album_id"]])
lists = {}
for n, title in enumerate("Night bus|Sunday, late|Loud kitchen|Rain songs|Long drives|For the garden|Work, headphones on|Sea air".split("|")):
    near = [t for t in tracks if ARTISTS.index(t["artists"][0]["name"]) % 8 in (n, (n + 3) % 8)]
    lists[title] = random.sample(near, min(len(near), random.randint(12, 26)))
(lib / "_playlists").mkdir(exist_ok=True)
place = {t["track_id"]: f'../{t["artists"][0]["name"]}/{t["album"]}/{n}. {t["track"]}.mp3' for n, t in enumerate(tracks, 1)}
liked = random.sample(tracks, 74)
for title, rows in [*lists.items(), ("Liked Songs", liked)]:
    (lib / "_playlists" / f"{title}.m3u8").write_text("#EXTM3U\n" + "\n".join(place[t["track_id"]] for t in rows) + "\n", encoding="utf8")
meta = lambda name: {"name": name, "id": name.replace(" ", "")}
(cat / "spotify_library.json").write_text(json.dumps({"liked_songs": {"metadata": meta("Liked Songs"), "tracks": liked},
  "playlists": [{"playlist": meta(k), "tracks": v} for k, v in lists.items()]}), encoding="utf8")
print(len(albums), "albums", len(tracks), "songs")
