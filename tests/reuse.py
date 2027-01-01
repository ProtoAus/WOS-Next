# SPDX-License-Identifier: GPL-2.0-or-later
"""Private labwc only. WOS_REUSE_CHECK=1 bash tests/switch.sh."""
import json
import os
import re
import time
from pathlib import Path


def sample(pid, level, index):
    # Sample this process only. VRAM counters are driver dependent; missing
    # fdinfo is not a reading of zero. Deduplicate shared DRM client handles.
    proc = Path('/proc') / str(pid)
    status = (proc / 'status').read_text()
    row = {'level': level, 'switch': index}
    for name in ('VmRSS', 'VmHWM'):
        row[name + '_KiB'] = int(re.search(rf'^{name}:\s+(\d+) kB', status, re.M)[1])
    clients = {}
    for fd in (proc / 'fdinfo').iterdir():
        try:
            info = fd.read_text()
        except OSError:  # A frame can close a fence while we enumerate it.
            continue
        client = re.search(r'^drm-client-id:\s*(\d+)', info, re.M)
        usage = re.search(r'^drm-resident-vram:\s*(\d+) KiB', info, re.M)
        if client and usage:
            clients[client[1]] = int(usage[1])
    if clients:
        row['resident_vram_KiB'] = sum(clients.values())
    return row


def check_textures(text, maps):
    # One successful upload per level. A rejected request must not commit one.
    uploads = re.findall(r'^load_texture_cache (.+)$', text, re.M)
    if len(uploads) != len(maps):
        raise RuntimeError(f'{len(uploads)} texture submissions for {len(maps)} maps')
    sizes = {}
    for level, line in zip(maps, uploads):
        row = {k: int(v) for k, v in re.findall(r'(\w+)=(\d+)(?= |$)', line)}
        if row['entries'] > 4096 or row['retained_bytes'] > 128 << 20:
            raise RuntimeError(f'texture cache over budget: {line}')
        total = row['upload_bytes'] + row['saved_bytes'] + row['shared_bytes']
        if sizes.setdefault(level, total) != total or not total:
            raise RuntimeError(f'inconsistent texture payload on {level}: {line}')
        if bool(row['hits']) != bool(row['saved_bytes']) or bool(row['shared']) != bool(row['shared_bytes']):
            raise RuntimeError(f'inconsistent reuse counts: {line}')


def check(game, log, keys, wait):
    # Already at Anubis. Use the actual console rather than an exec script:
    # each request must reach a responsive event loop before we send another.
    def console():
        keys(41)
        time.sleep(.15)

    def query(level):
        keys(50, 30, 25, 28)  # map
        wait('Current map: ' + level)

    def reject(level):
        keys(50, 30, 25, 57, 44, 44, 44, 44, 44, 44, 44, 28)  # map zzzzzzz
        wait('unknown map zzzzzzz; see --maps')
        query(level)

    transitions = [('surf_boreas', (48, 24, 19, 18, 30, 31)),
                   ('surf_anubis', (30, 49, 22, 48, 23, 31))]
    pairs = int(os.environ.get('WOS_SWITCH_PAIRS', '1'))
    if not 1 <= pairs <= 50:
        raise ValueError('WOS_SWITCH_PAIRS must be 1..50')
    transitions *= pairs
    console()
    reject('surf_anubis')
    for index, (name, stem) in enumerate(transitions, 1):
        keys(50, 30, 25, 57, *stem, 15, 28)  # Tab completion then Enter
        wait('Switching to ' + name)
        wait('{"map":"' + name + '"')
        time.sleep(.75)
        # F9 reads back the new scene, exercising textures and geometry
        # after release of the previous map; image files are local-only.
        if index > len(transitions) - 2:
            keys(67)
            wait('triangles |')
        console()
        if pairs > 1:
            with (log.parent / 'memory.jsonl').open('a') as stream:
                print(json.dumps(sample(game.pid, name, index)), file=stream)
        reject(name)
    keys(41, 68)
    if game.wait(timeout=5) != 0:
        raise RuntimeError('abnormal close')
    text = log.read_text(errors='replace')
    devices = re.findall(r'^SDL3 vulkan\b', text, re.M)
    switches = re.findall(r'^Switching to (\w+)', text, re.M)
    maps = re.findall(r'^\{"map":"([^"]+)"', text, re.M)
    frames = re.findall(r'^shots/\d+\.png: cluster -?\d+ \| (\d+) triangles \| (\d+) batches', text, re.M)
    if (len(devices) != 1 or switches != [name for name, _ in transitions]
            or maps != ['surf_anubis', *switches] or len(frames) != 2
            or any(int(n) == 0 for frame in frames for n in frame)):
        raise RuntimeError(f'devices={len(devices)}, switches={switches}, maps={maps}, draws={frames}')
    check_textures(text, maps)
    print(f'PASS one Vulkan device, {len(switches)} live transitions, '
          f'{1+len(switches)} rejected requests, two readbacks and normal exit')
