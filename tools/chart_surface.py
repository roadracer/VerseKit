# -*- coding: utf-8 -*-
#
# VerseKit — companion for Star Citizen.
# Copyright (C) 2026 Xharig
#
# SPDX-License-Identifier: GPL-3.0-only
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, version 3.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with this program.  If not, see <https://www.gnu.org/licenses/>.
"""Prepare local HoboKit surface maps. Requires Pillow. No network access.

Example (PowerShell):
  python tools/chart_surface.py 'pyro iv.webp' --height Pyro_4_Heightmap.png --out surfaces

Use north-up equirectangular images with longitude zero at the centre.
The colour file stem must match the chart name (or supply --name).
Place surfaces/ next to HoboKit.exe or in the working directory for cargo run.
HOBOKIT_SURFACES overrides both directories.
Restart after import. Only use files you have rights to use. Do not bundle
third-party data. Height is relative, for illustration only, never altitude.
"""
import argparse
from pathlib import Path

from PIL import Image, ImageChops, ImageFilter, ImageOps


def prepare(source, height, out, name):
    key = (name or source.stem).lower()
    if not key.isascii() or not key.replace(" ", "").isalnum():
        raise ValueError("Expected a chart body name")
    size = (2048, 1024)
    with Image.open(source) as image:
        if image.width != 2 * image.height:
            raise ValueError("Expected a 2:1 colour map")
        rgb = image.convert("RGB").resize(size, Image.Resampling.LANCZOS)
    elevation = Image.new("L", size, 0)
    if height:
        with Image.open(height) as image:
            if image.mode in ("RGB", "RGBA"):
                r, g, b = image.convert("RGB").split()
                if ImageChops.difference(r, g).getbbox() or ImageChops.difference(r, b).getbbox():
                    raise ValueError("Height map must be grayscale")
                image = r
            if image.mode != "L" or image.width != 2 * image.height:
                raise ValueError("Expected an aligned 2:1 8-bit grayscale height map")
            elevation = ImageOps.autocontrast(image.resize(size))
        # Bake slope lighting once. Longitude wraps, latitude does not.
        softened = elevation.filter(ImageFilter.GaussianBlur(1))
        slope = ImageChops.subtract(ImageChops.offset(softened, 2, 1),
                                    ImageChops.offset(softened, -2, -1), offset=128)
        slope.paste(128, (0, 0, size[0], 1))
        slope.paste(128, (0, size[1] - 1, size[0], size[1]))
        shade = slope.point(lambda v: max(72, min(196, 128 + (v - 128) * 3)))
        rgb = Image.merge("RGB", [ImageChops.add(ImageChops.multiply(b, shade),
                                                  ImageChops.multiply(b, shade)) for b in rgb.split()])
    # Fixed dimensions and byte order bound the loader and avoid decoding on the UI thread.
    out.mkdir(parents=True, exist_ok=True)
    (out / (key + ".surface")).write_bytes(rgb.tobytes() + elevation.resize((256, 128)).tobytes())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("source", type=Path)
    parser.add_argument("--height", type=Path)
    parser.add_argument("--name")
    parser.add_argument("--out", type=Path, default=Path("surfaces"))
    prepare(**vars(parser.parse_args()))
