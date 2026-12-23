"""The program icons in assets/icon, drawn from the mark in src/logo.rs. Needs Pillow."""
import pathlib, re
from PIL import Image, ImageDraw

root = pathlib.Path(__file__).resolve().parent.parent
out = root / "assets" / "icon"
out.mkdir(parents=True, exist_ok=True)
mark = re.findall(r'^    "([.mw]{12})",$', (root / "src/logo.rs").read_text(encoding="utf8"), re.M)
assert len(mark) == 12
TILE, COLORS = (20, 23, 32, 255), {"m": (255, 107, 26, 255), "w": (245, 241, 228, 255)}


def draw(side, cell, tile):
    """The mark in whole pixels in the middle of `side`, on `tile`: its inset and corner radius."""
    image = Image.new("RGBA", (side * 4, side * 4))
    inset, radius = (round(value * 4) for value in tile)
    ImageDraw.Draw(image).rounded_rectangle((inset, inset, side * 4 - inset - 1, side * 4 - inset - 1), radius, TILE)
    image = image.resize((side, side), Image.BOX)
    start = (side - cell * 12) // 2
    pen = ImageDraw.Draw(image)
    for y, row in enumerate(mark):
        for x, code in enumerate(row):
            if code in COLORS:
                left, top = start + x * cell, start + y * cell
                pen.rectangle((left, top, left + cell - 1, top + cell - 1), COLORS[code])
    return image


# Windows shows these as they are, so each size has pixels of its own.
sizes = {16: 1, 20: 1, 24: 2, 32: 2, 40: 3, 48: 3, 64: 4, 96: 6, 128: 8, 256: 16}
pictures = [draw(side, cell, (0, side / 10)) for side, cell in sizes.items()]
pictures[-1].save(out / "vela.ico", sizes=[(side, side) for side in sizes], append_images=pictures[:-1])
pictures[-1].save(out / "vela.png")
# Mac icons sit on a tile with a margin and round corners.
draw(1024, 56, (100, 185)).save(out / "vela.icns")
# The picture beside the installer's text: the boat above a pixel sea.
side = Image.new("RGBA", (240, 459), TILE)
boat = draw(240, 14, (0, 0))
side.paste(boat.crop((0, 0, 240, 180)), (0, 90))
pen = ImageDraw.Draw(side)
for row, (gap, color) in enumerate([(3, "w"), (4, "m"), (6, "m"), (5, "w"), (7, "m")]):
    for x in range(row * 28 % 84 - 84, 240, gap * 14):
        pen.rectangle((x, 284 + row * 34, x + 27, 297 + row * 34), COLORS[color])
side.save(out / "setup.png")
print(*(f"{path.name} {path.stat().st_size // 1024} KB" for path in sorted(out.iterdir())))
