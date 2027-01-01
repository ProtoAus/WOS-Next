# SPDX-License-Identifier: GPL-2.0-or-later
"""Ragdoll Man: procedural mesh, bind poses and animation keys.

Adapted from World of Surf tools/ragman.py (see NOTICE). The in-memory
IQM intermediate preserves the source precision. No textures or game files
are needed to build the desktop.
"""
from math import acos, atan2, cos, degrees, hypot, radians, sin, sqrt
from struct import pack, pack_into

SKINS = ('breaker', 'pulse', 'impact')
# Skin index = paint + 3 * reaction. No extra surface, entity or bone for the visor.
FACES = ('', '_zap', '_out', '_lid', '_blink')
# Each paint is RGB plus the weights of the player's Body and Belt. The player
# renderer swaps colours, so Body is _shirt (not _pants as on the stock hull).
INK, STEEL, MILK, BODY, BELT, SHADE, GLASS, LIGHT, BIB, BACK, FACE, STRIPE, PIN, CLIP, EAR, SOCKET = range(16)

# Legs precede Spine1: CSQC can blend a separate upper-body pose from here.
BONES = [('Hip', None, (0, 0, 32))]
SIDES = (('_L', 1), ('_R', -1))
for side, sign in SIDES:
    BONES.extend([('UpperLeg'+side, 'Hip', (0, sign*5, 31)),
                  ('LowerLeg'+side, 'UpperLeg'+side, (0, sign*5, 17.5)),
                  ('Foot'+side, 'LowerLeg'+side, (0, sign*5, 4))])
BONES.extend([('Spine1', 'Hip', (0, 0, 36)), ('Spine2', 'Spine1', (0, 0, 46)),
              ('Neck', 'Spine2', (0, 0, 55)), ('Head', 'Neck', (0, 0, 62))])
for side, sign in SIDES:
    BONES.extend([('UpperArm'+side, 'Spine2', (0, sign*11.4, 49)),
                  ('LowerArm'+side, 'UpperArm'+side, (0, sign*11.4, 38)),
                  ('Hand'+side, 'LowerArm'+side, (0, sign*11.4, 27))])
INDEX = {name: i for i, (name, _, _) in enumerate(BONES)}


def poses():
    # Local bends about X (outward on the left), Y (backward), and Z (turn).
    def arms(l, r):
        return {'UpperArm_L': l[:2], 'LowerArm_L': (0, l[2]),
                'UpperArm_R': (-r[0], r[1]), 'LowerArm_R': (0, r[2])}
    yield 'idle', arms((3, 8, -19), (3, 5, -12))
    for step in range(6):
        swing = sin(radians(60*step + 30))
        pose = {'Spine1': (0, 9, -9*swing), 'Neck': (0, -9, 9*swing)}
        for side, sign in SIDES:
            reach = swing*sign
            pose['UpperLeg'+side] = (2*sign, -31*reach-11)
            pose['LowerLeg'+side] = (0, 17 + 44*max(0, cos(radians(60*step + 30))*sign))
            pose['UpperArm'+side] = (6*sign, 36*reach+7)
            pose['LowerArm'+side] = (0, -45+12*reach)
        yield 'stride%d' % step, pose
    surf = arms((62, -34, -22), (42, 48, -16))
    surf.update(Spine1=(9, 13, -28), Neck=(-7, -11, 28), UpperLeg_L=(10, -44),
                LowerLeg_L=(0, 42), UpperLeg_R=(-9, 16), LowerLeg_R=(0, 31))
    yield 'carve', surf
    yield 'cheer', arms((31, -29, -22), (84, -52, -67))

    yield 'crouch', stance(True)
    yield from gait('low', duck=True)
    yield from gait('side', lateral=True)
    yield from gait('low_side', duck=True, lateral=True)
    yield from gait('walk')
    yield 'brace', arms((10, -4, -107), (10, -4, -107))


def gait(name, duck=False, lateral=False):
    for step in range(6):
        yield name+str(step), stance(duck, radians(60*step), lateral)


def stance(duck, phase=None, lateral=False):
    # Two equal links: place the ankle, bisect the knee bend, undo both
    # rotations at the boot. The supporting sole stays at z=0 through a step.
    swing = sin(phase) if phase is not None else 0
    lift = cos(phase) if phase is not None else 0
    lean = 22 if duck else 8
    twist = (4 if duck else 9)*swing
    drop = (15.6 if duck else 1) + (0.6 if duck else 2)*swing*swing
    seat = -5 if duck else 0
    pose = {'offset': (seat, 0, -drop), 'Spine1': (0, lean, -twist), 'Neck': (0, -lean, twist)}
    for side, sign in SIDES:
        reach = swing*sign
        x = -seat + (0 if lateral else (5 if duck else 11)*reach)
        y = sign*((1 if duck else 0) + ((4 + 4*swing) if lateral else 0))
        z = 27-drop-(2 if duck else 4)*max(0, lift*sign)
        roll = degrees(atan2(y, z))
        half = degrees(acos(hypot(x, y, z)/27))
        pitch = -degrees(atan2(x, hypot(y, z)))-half
        pose['UpperLeg'+side] = (roll, pitch)
        pose['LowerLeg'+side] = (0, 2*half)
        pose['Foot'+side] = (-roll, -pitch-2*half)
        pose['UpperArm'+side] = (sign*(12 if duck else 6), (18 if duck else 33)*reach-lean+8)
        pose['LowerArm'+side] = (0, (-68 if duck else -43)+10*reach)
    return pose


def local_transform(name, parent, pos, pose):
    origin = BONES[INDEX[parent]][2] if parent else (0, 0, 24)
    delta = tuple(x-y for x, y in zip(pos, origin))
    if not parent and 'offset' in pose:
        delta = tuple(x+y for x, y in zip(delta, pose['offset']))
    a, b, *turn = pose.get(name, (0, 0))
    x, y, z = map(radians, (a/2, b/2, sum(turn)/2))
    sx, sy, sz, cx, cy, cz = sin(x), sin(y), sin(z), cos(x), cos(y), cos(z)
    # Swing the entire leg sideways (Rx Ry); the boot undoes it in Ry Rx order.
    xy = sx*sy if 'offset' in pose and name.startswith('UpperLeg') else -sx*sy
    return (*delta, sx*cy*cz-cx*sy*sz, cx*sy*cz+sx*cy*sz, cx*cy*sz+xy*cz, cx*cy*cz-xy*sz, 1, 1, 1)


class Mesh:
    def __init__(self):
        self.verts = {}
        self.tris = []

    def face(self, bone, colour, points):
        # Clockwise in IQM, UV origin at the top. Plain swatches leave a wide
        # gutter even at distance; never degenerate the tangent basis to one UV.
        p, q, r = points[:3]
        a, b, c = (q[i]-p[i] for i in range(3))
        d, e, f = (r[i]-p[i] for i in range(3))
        n = (b*f-c*e, c*d-a*f, a*e-b*d)
        length = sqrt(sum(v*v for v in n))
        normal = tuple(v/length for v in n)
        idx = []
        for i, (x, y, z) in enumerate(points):
            if len(points) == 4:
                u, v = ((-1, 1), (1, 1), (1, -1), (-1, -1))[i]
            else:
                t = radians(360*i/len(points))
                u, v = cos(t), sin(t)
            radius = 27 if colour >= BIB else 4
            uv = ((64*(colour % 4)+32+radius*u)/256, (64*(colour//4)+32+radius*v)/256)
            joint = bone[z] if isinstance(bone, dict) else bone
            key = ((x, y, z-24), uv, normal, INDEX[joint])
            idx.append(self.verts.setdefault(key, len(self.verts)))
        for i in range(2, len(idx)):
            self.tris.append((idx[0], idx[i], idx[i-1]))

    def shell(self, bone, y, rings, x=0, panel=None, round=False, hub=None):
        # Ring: absolute height, forward and lateral radii, paint up to next ring.
        outline = [(1, -.68), (1, .68), (.6, 1), (-.6, 1), (-1, .68),
                   (-1, -.68), (-.6, -1), (.6, -1)]
        if round:
            sides = 8 if hub else 6
            outline = [(cos(radians((i-.5)*360/sides)), sin(radians((i-.5)*360/sides))) for i in range(sides)]
        for k, (z, rx, ry, paint) in enumerate(rings):
            ring = [(x+rx*u, y+ry*v, z) for u, v in outline]
            if not k:
                self.face(bone, paint, ring[::-1])
            else:
                for i in range(len(ring)):
                    j = (i+1) % len(ring)
                    mat = rings[k-1][3]
                    if panel and panel[0] == k-1:
                        if i == 0:
                            mat = panel[1]
                        if i == 4:
                            mat = panel[2]
                    if hub and k == 2 and i in (2, 6):
                        mat = hub
                    self.face(bone, mat, (prev[i], prev[j], ring[j], ring[i]))
            prev = ring
        self.face(bone, paint, ring)

    def ball(self, bone, y, z, radius, colour=BELT):
        hub = (PIN if colour == BELT else SOCKET) if y else None
        self.shell(bone, y, [(z+h*radius, r*radius, r*radius, colour)
                             for h, r in ((-.94, .37), (-.4, .99), (.4, .99), (.94, .37))], round=True, hub=hub)


def mannequin():
    m = Mesh()
    m.shell('Hip', 0, [(28.5, 3, 5, INK), (31.5, 5, 8, SHADE), (33, 5.1, 8.1, BELT),
                       (35.4, 5.1, 8.1, INK), (36, 4, 6, INK)], panel=(2, CLIP, BELT))
    m.ball('Spine1', 0, 37, 4.5, STEEL)
    m.shell('Spine1', 0, [(38, 3.5, 5, INK), (40, 4.7, 6, BODY), (50.8, 6, 9.2, BODY),
                          (53.5, 4, 6.2, INK)], panel=(1, BIB, BACK))
    m.ball('Neck', 0, 55, 3.6)
    m.shell('Head', 0, [(56.5, 4, 4, SHADE), (58.75, 6.4, 6.8, INK), (65.25, 6.4, 6.8, BELT),
                        (66.2, 6.5, 6.9, BODY), (68.7, 4.1, 4.8, BODY)], panel=(1, FACE, SHADE), hub=EAR)
    for side, sign in SIDES:
        y = sign*11.4
        upper, lower = 'UpperArm'+side, 'LowerArm'+side
        m.ball(upper, y, 49, 4.65)
        m.shell(upper, y, [(39, 2.3, 2.3, INK), (42, 2.75, 2.75, BODY), (46, 2.75, 2.75, BODY)], round=True)
        m.ball(lower, y, 38, 3.65, STEEL)
        m.shell(lower, y, [(27, 2.4, 2.4, STRIPE), (30, 3.6, 3.5, BODY),
                            (34.8, 4, 3.7, INK), (36.3, 2.4, 2.4, INK)], round=True)
        m.shell('Hand'+side, y, [(22, 2, 1.7, INK), (23.5, 3.6, 3, MILK), (27, 3.2, 2.9, INK),
                                 (28, 2.1, 2, INK)], x=.7, round=True)
        y = sign*5
        upper, lower = 'UpperLeg'+side, 'LowerLeg'+side
        m.ball(upper, y, 30, 4.2, STEEL)
        m.shell(upper, y, [(19, 2.9, 2.9, INK), (21, 3.8, 3.8, SHADE),
                            (27.5, 4.4, 4.4, INK), (29, 3, 3, INK)], round=True)
        m.ball(lower, y, 17.5, 4.25)
        m.shell(lower, y, [(4, 2.7, 2.7, INK), (7, 3.1, 3.1, BODY),
                            (12, 3.65, 3.65, STRIPE), (14.5, 2.6, 2.6, STEEL)], round=True)
        m.shell('Foot'+side, y, [(0, 6.4, 3.7, INK), (1.5, 6.6, 3.9, MILK),
                                 (2.6, 6.6, 3.9, SHADE), (5.2, 4.1, 3.2, BODY)], x=1.6)
    return m


def iqm(mesh):
    data = bytearray(124)
    text = bytearray(b'\0')

    def string(s):
        pos = len(text)
        text.extend(s.encode('ascii') + b'\0')
        return pos

    def lump(raw):
        data.extend(b'\0'*(-len(data) % 4))
        pos = len(data)
        data.extend(raw)
        return pos

    def records(fmt, rows):
        return lump(b''.join(pack('<'+fmt, *row) for row in rows))

    mats = [string('models/ragman/'+s+face) for face in FACES for s in SKINS]
    count = len(mats)
    skins = pack('<3I', count, count, count) + b''.join(pack('<2I', mat, 0) for mat in mats)
    skins += b''.join(pack('<2If', i, 1, 1) for i in range(count))
    ext = lump(pack('<4I', string('FTE_SKINS'), len(skins), lump(skins), 0))
    n = len(mesh.verts)
    model = lump(pack('<6I', string('Ragdoll Man'), mats[0], 0, n, 0, len(mesh.tris)))
    positions, coords, normals, bones = zip(*mesh.verts)
    fields = [(0, 0, 7, 3, records('3f', positions)),
                             (1, 0, 7, 2, records('2f', coords)),
                             (2, 0, 7, 3, records('3f', normals)),
                             (4, 0, 1, 4, records('4B', ((b, 0, 0, 0) for b in bones))),
                             (5, 0, 1, 4, lump(bytes([255, 0, 0, 0])*n))]
    arrays = records('5I', fields)
    tris = records('3I', mesh.tris)
    joints = records('Ii10f', ((string(name), INDEX.get(parent, -1), *local_transform(name, parent, p, {}))
                               for name, parent, p in BONES))
    keys = list(poses())
    anims = records('IIIfI', ((string(name), i, 1, 10, 0) for i, (name, _) in enumerate(keys)))
    # IQM poses store per-channel minima and 16-bit steps. Constant channels
    # (including every non-root translation and scale) cost nothing in the frame stream.
    pose_data = []
    frames = [[] for _ in keys]
    for name, parent, p in BONES:
        samples = [local_transform(name, parent, p, pose) for _, pose in keys]
        mask, offsets, steps = 0, [], []
        for i, values in enumerate(zip(*samples)):
            lo, hi = min(values), max(values)
            offsets.append(lo)
            steps.append((hi-lo)/65535)
            if hi != lo:
                mask |= 1 << i
                for row, value in zip(frames, values):
                    row.append(round((value-lo)/steps[-1]))
        pose_data.append((INDEX.get(parent, -1), mask, *offsets, *steps))
    pose_offset = records('iI20f', pose_data)
    channels = len(frames[0])
    frame_offset = records(f'{channels}H', frames)
    # Conservative for interpolated poses, including the raised glove.
    bounds = records('8f', [(-40, -40, -28, 40, 40, 56, 57, 80)]*len(keys))
    text_offset = lump(text)
    data.extend(b'\0'*(-len(data) % 4))
    pack_into('<16s27I', data, 0, b'INTERQUAKEMODEL\0', 2, len(data), 0, len(text), text_offset,
              1, model, len(fields), n, arrays, len(mesh.tris), tris, 0, len(BONES), joints, len(BONES),
              pose_offset, len(keys), anims, len(keys), channels, frame_offset, bounds, 0, 0, 1, ext)
    return bytes(data)
