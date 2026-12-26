#!/usr/bin/env python3
"""Makes every icon of the program from the emblem: python3 tools/icon.py [<emblem.png>]

Needs Pillow. With a picture (square, white on a clear ground) the two sources in `assets/` are made anew first: the
whole emblem on a dark disc, and for small sizes the hand with the bottle in the middle, in the ring around it.
"""
import base64
import io
import pathlib
import re
import sys

from PIL import Image, ImageDraw

ROOT = pathlib.Path(__file__).resolve().parent.parent
LARGE, SMALL = ROOT / "assets/icon-source.png", ROOT / "assets/icon-source-small.png"
GROUND = (13, 20, 30, 255)
# Up to this size the small picture is used.
SMALL_TO = 64
# The middle and the radius of the two pictures in the emblem, as shares of its width.
WHOLE, CUT = (0.5, 0.535, 0.535), (0.5, 0.467, 0.25)
SIZE = 512


def crisp(picture):
    """`picture` eight times as large, its edges drawn sharp again."""
    size = [side * 8 for side in picture.size]
    steep = [max(0, min(255, round((v - 128) * 2.2 + 128))) for v in range(256)]
    light, alpha = (band.resize(size, Image.BICUBIC).point(steep) for band in picture.convert("LA").split())
    return Image.merge("LA", (light, alpha)).convert("RGBA")


def disc(emblem, middle):
    """The part of `emblem` around `middle` on a dark disc."""
    x, y, r = (share * emblem.width for share in middle)
    fine = Image.new("L", (SIZE * 4, SIZE * 4))
    ImageDraw.Draw(fine).ellipse((4, 4, SIZE * 4 - 5, SIZE * 4 - 5), fill=255)
    part = emblem.crop([round(v) for v in (x - r, y - r, x + r, y + r)])
    # Reduced with its cover, or the clear ground would darken the edges.
    part = part.convert("RGBa").resize((SIZE, SIZE), Image.LANCZOS).convert("RGBA")
    out = Image.new("RGBA", (SIZE, SIZE), GROUND)
    out.alpha_composite(part)
    out.putalpha(fine.resize((SIZE, SIZE), Image.LANCZOS))
    return out


def sources(path):
    emblem = crisp(Image.open(path))
    disc(emblem, WHOLE).save(LARGE, optimize=True)
    disc(emblem, CUT).save(SMALL, optimize=True)


def main():
    if len(sys.argv) > 1:
        sources(sys.argv[1])
    large, small = Image.open(LARGE), Image.open(SMALL)

    def at(size):
        return (small if size <= SMALL_TO else large).resize((size, size), Image.LANCZOS)

    def ico(path, sizes):
        pictures = [at(size) for size in sorted(sizes, reverse=True)]
        pictures[0].save(path, sizes=[(size, size) for size in sizes], append_images=pictures[1:])

    at(256).save(ROOT / "assets/icon.png", optimize=True)
    # The windows, the head bar and the pages show it at 16 to 48 points.
    small.resize((128, 128), Image.LANCZOS).save(ROOT / "assets/icon-small.png", optimize=True)
    ico(ROOT / "icon.ico", [16, 20, 24, 32, 40, 48, 64, 128, 256])
    ico(ROOT / "favicon.ico", [16, 32, 48])
    data = io.BytesIO()
    at(64).save(data, "PNG", optimize=True)
    script = ROOT / "tools/nutzung-worker/icon.js"
    code = "data:image/png;base64," + base64.b64encode(data.getvalue()).decode()
    script.write_text(re.sub(r"data:image/png;base64,[A-Za-z0-9+/=]+", code, script.read_text("utf-8")), "utf-8")


if __name__ == "__main__":
    main()
