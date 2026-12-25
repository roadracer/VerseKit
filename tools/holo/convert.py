#!/usr/bin/env python3
"""Makes the small model files (`*.holo`) of the projections from glTF files.

    python3 tools/holo/convert.py --out <folder> [--body <pilot.glb> [--worn] | --ship] [--only <node>] [--max-triangles N] <file.glb>...

Needs `numpy`, `scipy` and the program `gltfpack` (`npm i gltfpack`; `--gltfpack <path>`). With `--body` every
point of a model carries the part of the body it lies nearest to, so a hurt part can glow on whatever is worn over
it. With `--worn`, meant for torsos, loose pieces that stand off the body are left out: the game lets cloth and
belts hang by its physics, in the file they lie in the air. With `--ship` the many pieces of a ship become one, which
leaves far fewer triangles at the same precision. The models themselves are no part of this repository
and stand under terms of their own.

The file: `HOLO`, the version (one byte, 1), then raw deflate of: number of points and of indices (u32), the lowest
corner (3 x f32), the size of one step (f32); the points as planes x, y, z (u16, each the difference to the one
before), normals x, y, z (i8), the part (u8); the indices (each the difference to the one before, zigzag, LEB128).
All little endian.
"""
import argparse
import json
import pathlib
import struct
import subprocess
import tempfile
import zlib

import numpy as np

# The order of `Piece::ALL` of the biometrics card.
PARTS = ["body_head", "body_torso", "body_armL", "body_armR", "body_legL", "body_legR"]
# How far a piece of a worn thing may reach from the body, and from the other pieces, in metres.
OFF_THE_BODY, ALONE = 0.27, 0.04
KINDS = {5120: "i1", 5121: "u1", 5122: "<i2", 5123: "<u2", 5125: "<u4", 5126: "<f4"}
WIDE = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}


def matrix(node):
    if "matrix" in node:
        return np.array(node["matrix"], float).reshape(4, 4).T
    x, y, z, w = node.get("rotation", [0, 0, 0, 1])
    turn = np.array([
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
    ])
    out = np.eye(4)
    out[:3, :3] = turn * np.array(node.get("scale", [1, 1, 1]))
    out[:3, 3] = node.get("translation", [0, 0, 0])
    return out


def pieces(path):
    """Every mesh of a plain glb: (name of its outermost named node, points, normals, indices)."""
    data = pathlib.Path(path).read_bytes()
    size = struct.unpack_from("<I", data, 12)[0]
    head = json.loads(data[20:20 + size])
    body = data[28 + size:]

    def values(index):
        a = head["accessors"][index]
        view = head["bufferViews"][a["bufferView"]]
        kind = np.dtype(KINDS[a["componentType"]])
        row = kind.itemsize * WIDE[a["type"]]
        start = view.get("byteOffset", 0) + a.get("byteOffset", 0)
        raw = np.lib.stride_tricks.as_strided(
            np.frombuffer(body, "u1", offset=start), (a["count"], row), (view.get("byteStride", row), 1))
        out = np.frombuffer(raw.tobytes(), kind).reshape(-1, WIDE[a["type"]])
        return out / np.iinfo(kind).max if a.get("normalized") else out

    def walk(index, before, name):
        node = head["nodes"][index]
        here = before @ matrix(node)
        name = name or node.get("name")
        if "mesh" in node:
            for part in head["meshes"][node["mesh"]]["primitives"]:
                if part.get("mode", 4) != 4 or "NORMAL" not in part["attributes"]:
                    continue
                points = values(part["attributes"]["POSITION"])[:, :3] @ here[:3, :3].T + here[:3, 3]
                normals = values(part["attributes"]["NORMAL"])[:, :3] @ np.linalg.inv(here[:3, :3])
                indices = values(part["indices"]).ravel().astype("i8")
                if np.linalg.det(here[:3, :3]) < 0:
                    indices = indices.reshape(-1, 3)[:, ::-1].ravel()
                yield name, points, normals, indices
        for child in node.get("children", []):
            yield from walk(child, here, name)

    for root in head["scenes"][head.get("scene", 0)]["nodes"]:
        yield from walk(root, np.eye(4), None)


def flat(data, folder):
    """A copy of the glb `data` without its tree of nodes: gltfpack refuses some of the trees."""
    size = struct.unpack_from("<I", data, 12)[0]
    head = json.loads(data[20:20 + size])
    nodes = []

    def walk(index, before):
        node = head["nodes"][index]
        here = before @ matrix(node)
        if "mesh" in node:
            nodes.append({"mesh": node["mesh"], "matrix": here.T.ravel().tolist()})
        for child in node.get("children", []):
            walk(child, here)

    for root in head["scenes"][head.get("scene", 0)]["nodes"]:
        walk(root, np.eye(4))
    head |= {"nodes": nodes, "scenes": [{"nodes": list(range(len(nodes)))}], "scene": 0,
             "materials": [{} for _ in head.get("materials", [])]}
    text = json.dumps(head).encode()
    text += b" " * (-len(text) % 4)
    rest = data[20 + size:]
    out = pathlib.Path(folder) / "flat.glb"
    out.write_bytes(struct.pack("<4sIIII", b"glTF", 2, 20 + len(text) + len(rest), len(text), 0x4E4F534A) + text + rest)
    return str(out)


def plain(tool, source, folder, limit, ship=False):
    """`source` simplified without a visible loss (0.2 % of its size) and unpacked."""
    size = pathlib.Path(source).read_bytes()
    head = json.loads(size[20:20 + struct.unpack_from("<I", size, 12)[0]])
    if ship:
        source = flat(size, folder)
    # A primitive may come without indices, its points are the corners then.
    corners = (p.get("indices", p["attributes"]["POSITION"]) for m in head["meshes"] for p in m["primitives"])
    count = sum(head["accessors"][index]["count"] // 3 for index in corners)
    out = str(pathlib.Path(folder) / "plain.glb")
    share = min(1.0, limit / max(count, 1))
    subprocess.run([*tool.split("|"), "-i", source, "-o", out, "-noq", "-sp" if ship else "-kn", "-si", str(share),
                    "-se", "0.002"], check=True, capture_output=True)
    return out


def fitting(points, indices, tree):
    """The triangles without the connected pieces that reach far from the body, and without what hung on those."""
    from scipy.sparse import coo_matrix
    from scipy.sparse.csgraph import connected_components
    from scipy.spatial import cKDTree
    same = np.unique(np.rint(points * 5000).astype("i8"), axis=0, return_inverse=True)[1].ravel()
    corners = same[indices].reshape(-1, 3)
    a, b = corners[:, [0, 1]].ravel(), corners[:, [1, 2]].ravel()
    piece = connected_components(coo_matrix((np.ones(len(a)), (a, b)), shape=(same.max() + 1,) * 2))[1]
    away, of = tree.query(points, workers=-1)[0], piece[same]
    far = list(np.unique(of[away > OFF_THE_BODY]))
    if far:
        for one in np.setdiff1d(of, far):
            others = cKDTree(points[~np.isin(of, [*far, one])])
            if others.query(points[of == one], workers=-1)[0].min() > ALONE:
                far.append(one)
    return indices.reshape(-1, 3)[~np.isin(piece[corners[:, 0]], far)].ravel()


def pack(points, normals, parts, indices):
    low = points.min(0)
    step = float((points.max(0) - low).max()) / 65535 or 1.0
    grid = np.rint((points - low) / step).astype("i8")
    length = np.linalg.norm(normals, axis=1, keepdims=True)
    light = np.rint(normals / np.where(length > 0, length, 1) * 127).astype("i1")
    out = [struct.pack("<II4f", len(points), len(indices), *low, step)]
    for axis in range(3):
        out.append((np.diff(grid[:, axis], prepend=0) & 0xFFFF).astype("<u2").tobytes())
    out += [light[:, axis].tobytes() for axis in range(3)]
    out.append(parts.astype("u1").tobytes())
    change = np.diff(indices, prepend=0)
    rest = np.where(change >= 0, change * 2, -change * 2 - 1).tolist()
    code = bytearray()
    for value in rest:
        while value > 127:
            code.append(value & 127 | 128)
            value >>= 7
        code.append(value)
    out.append(bytes(code))
    deflate = zlib.compressobj(9, zlib.DEFLATED, -15)
    return b"HOLO\x01" + deflate.compress(b"".join(out)) + deflate.flush()


def main():
    asked = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    asked.add_argument("files", nargs="+")
    asked.add_argument("--out", required=True)
    asked.add_argument("--body")
    asked.add_argument("--worn", action="store_true", help="leave out loose pieces that stand off the body")
    asked.add_argument("--ship", action="store_true", help="join the pieces of a ship")
    asked.add_argument("--only", help="this node alone, the file is named after it")
    asked.add_argument("--max-triangles", type=int, default=300_000)
    asked.add_argument("--gltfpack", default="gltfpack", help="the program, `node|cli.js` with an interpreter")
    asked = asked.parse_args()
    out = pathlib.Path(asked.out)
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        tree = owner = None
        if asked.body:
            from scipy.spatial import cKDTree
            found = [(PARTS.index(n), p) for n, p, _, _ in pieces(plain(asked.gltfpack, asked.body, folder, 1e9))
                     if n in PARTS]
            tree = cKDTree(np.vstack([p for _, p in found]))
            owner = np.concatenate([np.full(len(p), n) for n, p in found])
            # What hangs on the back is near the head, but belongs to the torso: the head ends at the chin.
            chin = min(p[:, 1].min() for n, p in found if n == 0)
            rest = cKDTree(tree.data[owner != 0])
        for source in asked.files:
            points, normals, indices, base = [], [], [], 0
            for name, p, n, i in pieces(plain(asked.gltfpack, source, folder, asked.max_triangles, asked.ship)):
                if name and name.startswith("bones_") or asked.only and name != asked.only:
                    continue
                points.append(p)
                normals.append(n)
                indices.append(i + base)
                base += len(p)
            points, normals, indices = np.vstack(points), np.vstack(normals), np.concatenate(indices)
            if asked.worn and tree is not None:
                indices = fitting(points, indices, tree)
                used, indices = np.unique(indices, return_inverse=True)
                points, normals, indices = points[used], normals[used], indices.ravel()
            parts = np.zeros(len(points))
            if tree is not None:
                parts = owner[tree.query(points, workers=-1)[1]]
                below = points[:, 1] < chin
                parts[below] = owner[owner != 0][rest.query(points[below], workers=-1)[1]]
                # The arms of the body reach to the shoulder blades; what is worn there is part of the torso.
                parts[np.isin(parts, (2, 3)) & (np.abs(points[:, 0]) < 0.155)] = 1
            target = out / ((asked.only or pathlib.Path(source).stem) + ".holo")
            target.write_bytes(pack(points, normals, parts, indices))
            print(target.name, len(indices) // 3, "triangles", target.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
