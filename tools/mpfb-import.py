#!/usr/bin/env python3
"""Wandelt die CC0-Daten von MakeHuman/MPFB in die kompakte Datei
crates/gs-avatar/assets/mpfb-human.bin um.

Aufruf:  python3 tools/mpfb-import.py <mpfb2-Checkout> [Ausgabe]

Verwendet werden nur Assets (CC0 1.0): Grundnetz base.obj, Morph-Ziele (*.target.gz),
das Skelett rig.game_engine.json (53 Knochen) und dessen Gewichte. Programmcode von
MPFB (GPL) wird nicht übernommen; hier werden nur die Datenformate gelesen.

Dateiaufbau (alles little endian, danach mit zlib/deflate gepackt):
  "GSHUMAN1"  u32 Kopflänge  Kopf (JSON, UTF-8)  Datenblock
Der Kopf beschreibt, wo im Datenblock welche Felder liegen (Byte-Versatz, Anzahl).
Koordinaten: Meter, y oben, Blick nach +z, linke Körperseite bei +x.
"""
import gzip, json, os, re, struct, sys, zlib, hashlib, glob

SRC = sys.argv[1] if len(sys.argv) > 1 else os.path.expanduser('~/makehumancommunity/mpfb2')
OUT = sys.argv[2] if len(sys.argv) > 2 else os.path.join(
    os.path.dirname(__file__), '..', 'crates', 'gs-avatar', 'assets', 'mpfb-human.bin')
D = os.path.join(SRC, 'src', 'mpfb', 'data')
SCALE = 0.1          # MakeHuman rechnet in Dezimetern
STEP = 5e-5          # Quantisierung der Morph-Verschiebungen: 0,05 mm

# ---------------------------------------------------------------- Grundnetz
verts, faces = [], []
group = None
for line in open(os.path.join(D, '3dobjs', 'base.obj')):
    p = line.split()
    if not p:
        continue
    if p[0] == 'v':
        verts.append(tuple(float(x) * SCALE for x in p[1:4]))
    elif p[0] == 'g':
        group = p[1]
    elif p[0] == 'f':
        faces.append((group, [int(x.split('/')[0]) - 1 for x in p[1:]]))

keep_groups = ['body', 'helper-l-eye', 'helper-r-eye']
old_to_new = {}
order = []
for g in keep_groups:
    for gg, f in faces:
        if gg != g:
            continue
        for i in f:
            if i not in old_to_new:
                old_to_new[i] = len(order)
                order.append(i)
tri_ranges = {}
indices = []
for g in keep_groups:
    start = len(indices)
    for gg, f in faces:
        if gg != g:
            continue
        q = [old_to_new[i] for i in f]
        if len(q) == 4:
            indices += [q[0], q[1], q[2], q[0], q[2], q[3]]
        else:
            for k in range(1, len(q) - 1):
                indices += [q[0], q[k], q[k + 1]]
    tri_ranges[g] = [start // 3, (len(indices) - start) // 3]
n = len(order)
body_count = sum(1 for i in order if old_to_new[i] < n)  # alle
print('Punkte', n, 'Dreiecke', len(indices) // 3, tri_ranges)

blob = bytearray()
fields = {}


def put(name, data, count, kind):
    while len(blob) % 4:
        blob.append(0)
    fields[name] = {'offset': len(blob), 'count': count, 'type': kind}
    blob.extend(data)


put('positions', struct.pack('<%df' % (3 * n), *[c for i in order for c in verts[i]]), n, 'f32x3')
put('indices', struct.pack('<%dI' % len(indices), *indices), len(indices), 'u32')

# ---------------------------------------------------------------- Morph-Ziele


def read_target(path):
    out = {}
    for line in gzip.open(path, 'rt'):
        if line.startswith('#'):
            continue
        p = line.split()
        if len(p) != 4:
            continue
        i = int(p[0])
        if i in old_to_new:
            d = tuple(round(float(x) * SCALE / STEP) for x in p[1:])
            if d != (0, 0, 0):
                out[old_to_new[i]] = d
    return out


T = os.path.join(D, 'targets')
macro = []
for f in sorted(glob.glob(os.path.join(T, 'macrodetails', '**', '*.target.gz'), recursive=True)):
    b = os.path.basename(f)[:-len('.target.gz')]
    if 'baby' in b or 'proportions' in f:
        continue
    macro.append(b)
for f in sorted(glob.glob(os.path.join(T, 'breast', 'female-*.target.gz'))):
    b = os.path.basename(f)[:-len('.target.gz')]
    if 'baby' not in b:
        macro.append(b)


def find(name):
    hits = glob.glob(os.path.join(T, '**', name + '.target.gz'), recursive=True)
    assert len(hits) == 1, (name, hits)
    return hits[0]


local_names = []
for f in sorted(glob.glob(os.path.join(T, '*', 'measure-*.target.gz'))):
    local_names.append(os.path.basename(f)[:-len('.target.gz')])
local_names += [
    'breast-dist-decr', 'breast-dist-incr', 'breast-point-decr', 'breast-point-incr',
    'breast-trans-down', 'breast-trans-up', 'breast-volume-vert-down', 'breast-volume-vert-up',
    'buttocks-volume-decr', 'buttocks-volume-incr',
    'stomach-pregnant-decr', 'stomach-pregnant-incr',
    'hip-scale-depth-decr', 'hip-scale-depth-incr', 'hip-scale-horiz-decr', 'hip-scale-horiz-incr',
]

# Ziele werden dicht (alle Punkte) oder dünn (nur bewegte Punkte) abgelegt; gleiche Ziele nur einmal.
targets = {}
unique = {}
for name in macro + local_names:
    t = read_target(find(name))
    key = hashlib.sha1(repr(sorted(t.items())).encode()).hexdigest()
    if key not in unique:
        idx = sorted(t)
        dense = len(idx) > n // 3
        if dense:
            arr = [0] * (3 * n)
            for i, d in t.items():
                arr[3 * i:3 * i + 3] = d
            data = struct.pack('<%dh' % (3 * n), *arr)
            put('t%d' % len(unique), data, n, 'dense_i16x3')
        else:
            data = struct.pack('<%dI' % len(idx), *idx) + struct.pack(
                '<%dh' % (3 * len(idx)), *[c for i in idx for c in t[i]])
            put('t%d' % len(unique), data, len(idx), 'sparse_u32_i16x3')
        unique[key] = 't%d' % len(unique)
    targets[name] = unique[key]
print('Ziele', len(targets), 'verschieden', len(unique))

# ---------------------------------------------------------------- Skelett
vgroups = json.load(open(os.path.join(D, 'mesh_metadata', 'basemesh_vertex_groups.json')))


def group_indices(name):
    out = []
    for r in vgroups[name]:
        out += list(range(r[0], r[1] + 1))
    return out


rig = json.load(open(os.path.join(D, 'rigs', 'standard', 'rig.game_engine.json')))
joints = {}


def end(spec):
    if spec['strategy'] == 'CUBE':
        joints[spec['cube_name']] = group_indices(spec['cube_name'])
        return spec['cube_name']
    if spec['strategy'] == 'MEAN':
        name = 'mean-' + '-'.join(map(str, spec['vertex_indices']))
        joints[name] = spec['vertex_indices']
        return name
    raise ValueError(spec)


bones = []
for name, b in rig.items():
    bones.append({'name': name, 'parent': b['parent'] or None, 'head': end(b['head']),
                  'tail': end(b['tail']), 'roll': b['roll']})
# Gelenkwürfel liegen außerhalb der behaltenen Gruppen: Original-Positionen + Morphs mitnehmen.
joint_verts = sorted({i for v in joints.values() for i in v})
jmap = {i: k for k, i in enumerate(joint_verts)}
put('joint_positions', struct.pack('<%df' % (3 * len(joint_verts)),
    *[c for i in joint_verts for c in verts[i]]), len(joint_verts), 'f32x3')
# Morph-Anteil der Gelenkpunkte (je eindeutigem Ziel), damit das Skelett den Maßen folgt.
joint_targets = {}
for name in macro + local_names:
    key = targets[name]
    if key in joint_targets:
        continue
    t = {}
    for line in gzip.open(find(name), 'rt'):
        p = line.split()
        if len(p) == 4 and not line.startswith('#') and int(p[0]) in jmap:
            t[jmap[int(p[0])]] = tuple(round(float(x) * SCALE / STEP) for x in p[1:])
    idx = sorted(t)
    data = struct.pack('<%dI' % len(idx), *idx) + struct.pack(
        '<%dh' % (3 * len(idx)), *[c for i in idx for c in t[i]])
    put('j' + key, data, len(idx), 'sparse_u32_i16x3')
    joint_targets[key] = 'j' + key

weights_src = json.load(open(os.path.join(D, 'rigs', 'standard', 'weights.game_engine.json')))['weights']
bone_index = {b['name']: k for k, b in enumerate(bones)}
wl = []
for bname, lst in weights_src.items():
    for i, w in lst:
        if i in old_to_new and w > 0:
            wl.append((old_to_new[i], bone_index[bname], w))
wl.sort()
put('weights', b''.join(struct.pack('<IHHf', v, b, 0, w) for v, b, w in wl), len(wl), 'u32_u16_pad_f32')

header = {
    'source': 'MakeHuman/MPFB 2 assets (CC0 1.0), https://github.com/makehumancommunity/mpfb2',
    'vertex_count': n,
    'triangles': tri_ranges,
    'step': STEP,
    'targets': targets,
    'joint_targets': joint_targets,
    'joints': {k: [jmap[i] for i in v] for k, v in joints.items()},
    'bones': bones,
    'fields': fields,
}
hj = json.dumps(header, separators=(',', ':')).encode()
raw = b'GSHUMAN1' + struct.pack('<I', len(hj)) + hj + bytes(blob)
packed = zlib.compress(raw, 9)
os.makedirs(os.path.dirname(OUT), exist_ok=True)
open(OUT, 'wb').write(packed)
print('roh %.1f MB, gepackt %.2f MB -> %s' % (len(raw) / 1e6, len(packed) / 1e6, OUT))
