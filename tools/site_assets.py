"""Fonts, pictures and small pixel strips for site/. Needs fonttools, brotli and Pillow.
usage: site_assets.py SHOTS_FOLDER"""
import pathlib, shutil, subprocess, sys
from PIL import Image
root = pathlib.Path(__file__).resolve().parent.parent
site, shots = root / "site", pathlib.Path(sys.argv[1])
for name in ("fonts", "img"): (site / name).mkdir(parents=True, exist_ok=True)
for source, name in [("DepartureMono-Regular.otf", "departure"), ("HankenGrotesk-Regular.ttf", "hanken"), ("HankenGrotesk-Bold.ttf", "hanken-bold")]:
    subprocess.run([sys.executable, "-m", "fontTools.subset", str(root / "assets/fonts" / source), "--unicodes=U+0020-007E,U+00A0-00FF,U+2013,U+2014,U+2018,U+2019,U+201C,U+201D,U+2026",
                    "--flavor=woff2", "--layout-features=*", f"--output-file={site / 'fonts' / (name + '.woff2')}"], check=True)
for name in ("DepartureMono-OFL.txt", "HankenGrotesk-OFL.txt"): shutil.copy(root / "assets/fonts" / name, site / "fonts" / name)
for name in ("winter", "spring", "summer", "autumn"):
    Image.open(shots / f"{name}.png").convert("RGB").save(site / "img" / f"{name}.webp", lossless=True, method=6)
# Only the page of the others, without the bars around it.
for name, box in {"stage": (0, 72, 1920, 1062), "sky": (408, 162, 1920, 1062), "logbook": (408, 312, 1920, 1062)}.items():
    Image.open(shots / f"{name}.png").convert("RGB").crop(box).save(site / "img" / f"{name}.webp", lossless=True, method=6)
Image.open(shots / "stage.png").convert("RGB").crop((0, 72, 1920, 1080)).resize((1200, 630), Image.LANCZOS).save(site / "img/card.png")
MARK = [".....m....w.", ".....mm.....", "...w.mmm....", "..ww.mmmm...", "..ww.mmmmm..", ".www.mmmmmm.", ".www.mmmmmm.", "............", "wwwwwwwwwwww", ".wwwwwwwwww.", "............", "mm..mm..mm.."]
icon = Image.new("RGBA", (16, 16), (20, 23, 32, 255)); logo = Image.new("RGBA", (12, 12))
for y, row in enumerate(MARK):
    for x, code in enumerate(row):
        if code != ".":
            color = (255, 107, 26, 255) if code == "m" else (245, 241, 228, 255)
            icon.putpixel((x + 2, y + 2), color); logo.putpixel((x, y), color)
icon.resize((64, 64), Image.NEAREST).save(site / "img/icon.png"); logo.save(site / "img/logo.png")
