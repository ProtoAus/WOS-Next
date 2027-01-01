#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Bake the original World of Surf Ragdoll Man rig for the native player renderer.

Offline tool only. This is a pinned source conversion, not a general IQM loader.
No skins, animation scripts, developer paths or legacy engine code are embedded.
"""
import argparse
import hashlib
import math
from pathlib import Path
from struct import pack, unpack_from

SOURCE = '374f8bcc8a5589df422f0676c4f4660cebcf9e5396db551545bea03baacf2e42'


def add(a, b):
    return tuple(x + y for x, y in zip(a, b))


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def multiply(a, b):
    x, y, z, w = a
    i, j, k, r = b
    return (w*i + x*r + y*k - z*j, w*j - x*k + y*r + z*i,
            w*k + x*j - y*i + z*r, w*r - x*i - y*j - z*k)


def rotate(q, v):
    x, y, z, w = q
    return multiply(multiply(q, (*v, 0)), (-x, -y, -z, w))[:3]


def bake(data):
    if hashlib.sha256(data).hexdigest() != SOURCE:
        raise ValueError('expected the original WOS ragman.iqm, not a replacement model')
    h = unpack_from('<27I', data, 16)
    arrays = {a[0]: a[4] for a in (unpack_from('<5I', data, h[9]+20*i) for i in range(h[7]))}
    bind = []
    for i in range(h[13]):
        _, parent, *t = unpack_from('<Ii3f', data, h[14]+48*i)
        bind.append(add(bind[parent], t) if parent >= 0 else tuple(t))
    vertices = {}
    indices = []
    bounds = [[] for _ in bind]

    def vertex(p, bone, normal, material):
        # Rigid weighting, in bind-local coordinates: 12 bytes, no UV seams.
        key = pack('<4h4b', *(round(x*512) for x in p), bone,
                   *(round(x*127) for x in normal), material)
        return vertices.setdefault(key, len(vertices))

    remap = []
    for i in range(h[8]):
        bone = data[arrays[4]+4*i]
        point = sub(unpack_from('<3f', data, arrays[0]+12*i), bind[bone])
        normal = unpack_from('<3f', data, arrays[2]+12*i)
        u, v = unpack_from('<2f', data, arrays[1]+8*i)
        material = int(4*u) + 4*int(4*v)
        # Retain the joint layout but slim the helmet/hand shells, rake the
        # chin inward and flare the shoulder armour above the waist. The LOD
        # is built from these same adjusted points, not the original boxes.
        x, y, z = point
        if bone == 10:
            x, y = x*.93 + min(0, z+1)*.23, y*.92
            z *= .94
        elif bone == 7:
            y *= .95 + .011*max(0, z-4)
        elif bone in (13, 16):
            x, y = x*.92, y*.92
        point = (x, y, z)
        bounds[bone].append(point)
        remap.append(vertex(point, bone, normal, material))
    for i in range(h[10]):
        indices.extend(remap[j] for j in unpack_from('<3I', data, h[11]+12*i))
    detailed = len(indices)
    # Distant silhouette: one oriented box per rigid part. Same joint indices,
    # foot contacts and animation as the near mesh. Winding follows IQM.
    for bone, points in enumerate(bounds):
        if not points:
            continue
        dims = [(min(axis), max(axis)) for axis in zip(*points)]
        for axis in range(3):
            for face in (0, 1):
                normal = [0, 0, 0]
                normal[axis] = 2*face-1
                mat = 3 if bone in (2, 5, 7, 10, 11, 12, 14, 15) else 5
                if bone == 10 and axis == 0 and face:
                    mat = 10
                corners = []
                for a, b in ((0, 0), (1, 0), (1, 1), (0, 1)):
                    sel = [0, 0, 0]
                    sel[axis], sel[(axis+1)%3], sel[(axis+2)%3] = face, a, b
                    p = [d[s] for d, s in zip(dims, sel)]
                    corners.append(vertex(p, bone, normal, mat))
                if face:
                    corners.reverse()
                indices.extend(corners[j] for j in (0, 1, 2, 2, 3, 0))

    # Decode hierarchy once. Each immutable frame is an array of 17 rigid
    # transforms. A clip costs only two palette lookups per vertex at runtime.
    palette = bytearray()
    offset = h[21]
    for frame in range(h[19]):
        joints = []
        for i in range(h[15]):
            parent, mask, *channels = unpack_from('<iI20f', data, h[16]+88*i)
            for k in range(10):
                if mask & (1 << k):
                    channels[k] += channels[k+10] * unpack_from('<H', data, offset)[0]
                    offset += 2
            t, q = channels[:3], channels[3:7]
            if parent >= 0:
                pt, pq = joints[parent]
                t = add(pt, rotate(pq, t))
                q = multiply(pq, q)
            else:
                t[2] += 24  # remove the old engine's origin offset
            length = math.hypot(*q)
            q = tuple(v/length for v in q)
            joints.append((t, q))
            palette.extend(pack('<8f', *q, *t, 0))
    header = pack('<4s3I', b'WOR1', len(vertices), detailed, len(indices))
    return header + b''.join(vertices) + pack(f'<{len(indices)}H', *indices) + palette


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    from rider_source import iqm, mannequin
    blob = bake(iqm(mannequin()))
    args.output.write_bytes(blob)
    _, n, first, total = unpack_from('<4s3I', blob)
    print(f'{len(blob)} bytes: {n} vertices, {first//3} near / {(total-first)//3} far triangles')
