# HoboKit, a fork of VerseKit. SPDX-License-Identifier: GPL-3.0-only
"""Splits the ships into hull and landing gear, so that the gear can go in and out.

    python tools/holo/gear.py --gltfpack <gltfpack> --out <folder> <ship.glb> ...

A model that names its gear parts is written anew as <name>.holo without them, and the parts as <name>_gear.holo.
The others are left alone: the program draws plain legs under them. `--jobs` says how many run at once.
"""
import argparse
import concurrent.futures
import json
import os
import re
import struct
import subprocess
import sys
import tempfile

import numpy as np

sys.dont_write_bytecode = True
import convert  # noqa: E402

YES = re.compile(r'landing_?gear|^LG_', re.I)
NO = re.compile(r'door|housing|panel|_box|cover|hatch|btn|switch|label|light|decal', re.I)


def parts(head, gear):
    """The meshes of the scene that belong to the gear, or those that do not, each with its place."""
    found = []

    def walk(at, before, inside):
        node = head['nodes'][at]
        here = before @ convert.matrix(node)
        name = node.get('name') or ''
        inside = inside or bool(YES.search(name) and not NO.search(name))
        # What closes over the gear stays with the hull, also where it hangs on the gear.
        if 'mesh' in node and (inside and not NO.search(name)) == gear:
            found.append({'mesh': node['mesh'], 'matrix': here.T.ravel().tolist()})
        for child in node.get('children', []):
            walk(child, here, inside)

    for root in head['scenes'][head.get('scene', 0)]['nodes']:
        walk(root, np.eye(4), False)
    return found


def head_of(data):
    size = struct.unpack_from('<I', data, 12)[0]
    return json.loads(data[20:20 + size]), data[20 + size:]


def flat_with(gear):
    def flat(data, folder):
        head, rest = head_of(data)
        nodes = parts(head, gear)
        head |= {'nodes': nodes, 'scenes': [{'nodes': list(range(len(nodes)))}], 'scene': 0,
                 'materials': [{} for _ in head.get('materials', [])]}
        text = json.dumps(head).encode()
        text += b' ' * (-len(text) % 4)
        out = os.path.join(folder, 'flat.glb')
        with open(out, 'wb') as file:
            file.write(struct.pack('<4sIIII', b'glTF', 2, 20 + len(text) + len(rest), len(text), 0x4E4F534A))
            file.write(text + rest)
        return out
    return flat


def low_only(hull, gear):
    """Gives the hull back what is called gear and starts above its lower third."""
    (points, normals, indices), (own, turned, faces) = hull, gear
    low, high = points[:, 1].min(), points[:, 1].max()
    # Points at the same place belong together, though each face has its own.
    _, same = np.unique(own.round(3), axis=0, return_inverse=True)
    same = same.ravel()
    ends = same[faces].reshape(-1, 3)
    label = np.arange(same.max() + 1)
    while True:
        least = label[ends].min(1)
        after = label.copy()
        for corner in range(3):
            np.minimum.at(after, ends[:, corner], least)
        after = after[after]
        if np.array_equal(after, label):
            break
        label = after
    piece = label[same]
    lowest = np.full(piece.max() + 1, np.inf)
    np.minimum.at(lowest, piece, own[:, 1])
    above = (lowest[piece] > low + (high - low) / 3)[faces.reshape(-1, 3)[:, 0]]
    back = faces.reshape(-1, 3)[above].ravel()

    def used(points, normals, indices):
        kept, indices = np.unique(indices, return_inverse=True)
        return points[kept], normals[kept], indices.ravel()

    joined = np.vstack([points, own]), np.vstack([normals, turned]), np.concatenate([indices, back + len(points)])
    return used(*joined), used(own, turned, faces.reshape(-1, 3)[~above].ravel())


def split(path, tool, out, most):
    name = os.path.splitext(os.path.basename(path))[0]
    with open(path, 'rb') as file:
        head, _ = head_of(file.read())
    if not parts(head, True) or not parts(head, False):
        return f'{name}: no gear of its own'
    meshes = []
    for gear in (False, True):
        convert.flat = flat_with(gear)
        points, normals, indices, base = [], [], [], 0
        with tempfile.TemporaryDirectory() as folder:
            for _, places, turned, faces in convert.pieces(convert.plain(tool, path, folder, most, True)):
                points.append(places)
                normals.append(turned)
                indices.append(faces + base)
                base += len(places)
        meshes.append((np.vstack(points), np.vstack(normals), np.concatenate(indices)))
    said = []
    for end, (points, normals, indices) in zip(('', '_gear'), low_only(*meshes)):
        if not len(indices):
            return f'{name}: no gear below the hull'
        target = os.path.join(out, name + end + '.holo')
        with open(target + '.part', 'wb') as file:
            file.write(convert.pack(points, normals, np.zeros(len(points)), indices))
        os.replace(target + '.part', target)
        said.append(f"{'gear' if end else 'hull'} {len(indices) // 3}")
    return f"{name}: {', '.join(said)}"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--gltfpack', required=True)
    parser.add_argument('--out', required=True)
    parser.add_argument('--most', type=int, default=300000, help='triangles of a hull')
    parser.add_argument('--jobs', type=int, default=1)
    parser.add_argument('files', nargs='+')
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)
    if args.jobs == 1:
        for path in args.files:
            print(split(path, args.gltfpack, args.out, args.most), flush=True)
        return
    # Each model in a process of its own, as they take much memory.
    hidden = 0x08004000 if os.name == 'nt' else 0

    def one(path):
        call = [sys.executable, os.path.abspath(__file__), '--gltfpack', args.gltfpack, '--out', args.out,
                '--most', str(args.most), path]
        ended = subprocess.run(call, capture_output=True, text=True, creationflags=hidden)
        return ended.stdout.strip() or f'{path}: FAILED {ended.stderr[-400:]}'

    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        for said in pool.map(one, args.files):
            print(said, flush=True)


if __name__ == '__main__':
    main()
