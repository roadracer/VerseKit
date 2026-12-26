# HoboKit, a fork of VerseKit. SPDX-License-Identifier: GPL-3.0-only
"""Packs the models of the holograms into one release file, or lays them out from it.

    python tools/hobokit-release/models.py pack <folder with *.holo and kit.json> <number> <out folder>
    python tools/hobokit-release/models.py unpack <file.bin> <folder>

`pack` also writes crates/versekit-core/hobokit-models.json, which tells the program what to fetch. `unpack` checks the
file against it. The layout stands in crates/versekit-core/src/hobokit_models.rs.
"""
import hashlib
import json
from pathlib import Path
import re
import shutil
import struct
import sys

HEAD = b"HOLOS\x01"
TABLE = Path(__file__).resolve().parents[2] / "crates/versekit-core/hobokit-models.json"


def sum_of(path):
    with open(path, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def pack(folder, number, out):
    files = [Path(folder) / "kit.json", *sorted(Path(folder).glob("*.holo"))]
    assert all(re.fullmatch(r"[A-Za-z0-9_-]{1,110}\.(holo|json)", path.name) for path in files)
    names = {path.stem for path in files}
    kit = json.loads(files[0].read_text(encoding="utf-8"))
    missing = sorted(set(kit["ships"].values()) - names)
    assert not missing, missing
    tag = f"hobokit-models-{int(number)}"
    target = Path(out) / f"HoboKit-models-{int(number)}.bin"
    head = json.dumps([[path.name, path.stat().st_size] for path in files], separators=(",", ":")).encode()
    with open(target, "wb") as file:
        file.write(HEAD + struct.pack("<I", len(head)) + head)
        for path in files:
            with open(path, "rb") as source:
                shutil.copyfileobj(source, file, 1 << 20)
    table = {"tag": tag, "asset": target.name, "size": target.stat().st_size, "sha256": sum_of(target)}
    TABLE.write_text(json.dumps(table, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(target, table["size"], table["sha256"], len(files))


def unpack(source, folder):
    table = json.loads(TABLE.read_text(encoding="utf-8"))
    if Path(source).stat().st_size != table["size"] or sum_of(source) != table["sha256"]:
        raise SystemExit("The models are not those of this program")
    folder = Path(folder)
    folder.mkdir(parents=True)
    with open(source, "rb") as file:
        assert file.read(len(HEAD)) == HEAD
        size, = struct.unpack("<I", file.read(4))
        for name, size in json.loads(file.read(size)):
            assert re.fullmatch(r"[A-Za-z0-9_-]+\.(holo|json)", name), name
            (folder / name).write_bytes(file.read(size))
    (folder / "models.txt").write_text(table["sha256"], encoding="ascii")


if __name__ == "__main__":
    {"pack": pack, "unpack": unpack}[sys.argv[1]](*sys.argv[2:])
