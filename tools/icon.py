#!/usr/bin/env python3
"""Makes every icon of the program from the emblem: python3 tools/icon.py [<emblem.png>]

Needs Pillow. With a picture (square, the emblem filling it) the two sources in `assets/` are made anew first: the
whole emblem, and for small sizes the man in the middle before the moon, lighter and in a ring of his own.
"""
import base64
import io
import pathlib
import re
import sys

from PIL import Image, ImageDraw, ImageEnhance

ROOT = pathlib.Path(__file__).resolve().parent.parent
LARGE, SMALL = ROOT / "assets/icon-source.png", ROOT / "assets/icon-source-small.png"
RING = (214, 178, 134, 255)
# Up to this size the small picture is used.
SMALL_TO = 64
# The middle and the radius of the small picture in the emblem, as shares of its width.
CUT = (0.5, 0.435, 0.205)


def rounded(picture, ring=0.0):
    """`picture` as a disc on a clear ground, with a ring of the share `ring` of its width."""
    size = picture.width
    fine = Image.new("L", (size * 4, size * 4))
    ImageDraw.Draw(fine).ellipse((4, 4, size * 4 - 5, size * 4 - 5), fill=255)
    out = picture.convert("RGBA")
    if ring:
        line = Image.new("L", fine.size)
        ImageDraw.Draw(line).ellipse((4, 4, size * 4 - 5, size * 4 - 5), outline=255, width=int(size * 4 * ring))
        out.paste(RING, (0, 0), line.resize(picture.size, Image.LANCZOS))
    out.putalpha(fine.resize(picture.size, Image.LANCZOS))
    return out


def sources(path):
    emblem = Image.open(path).convert("RGB")
    size = emblem.width
    rounded(emblem.resize((512, 512), Image.LANCZOS)).save(LARGE, optimize=True)
    x, y, r = (share * size for share in CUT)
    man = emblem.crop([round(v) for v in (x - r, y - r, x + r, y + r)]).resize((512, 512), Image.LANCZOS)
    man = ImageEnhance.Contrast(man.point(lambda v: min(255, int((v / 255) ** 0.72 * 255 * 1.18)))).enhance(1.15)
    rounded(man, 0.055).save(SMALL, optimize=True)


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
