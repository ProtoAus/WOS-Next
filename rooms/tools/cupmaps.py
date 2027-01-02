#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Make the small courses for the ignored tournament tests.

    python3 -B rooms/tools/cupmaps.py surf_anubis.bsp NEW-FOLDER

surf_fixture_0 to _3 take 135 ms straight ahead, surf_staged has two stages.
All are links to one copy of the given surf_anubis.bsp, each with its own timer,
because an operator's folder may hold links too. Use the folder as WOS_CUP_MAPS.
Never publish the copy.
"""
import json
from pathlib import Path
import shutil
import sys


def region(x):
    return {'points': [[x-20, -120], [x+20, -120], [x+20, 120], [x-20, 120]],
            'bottom': -300, 'height': 200}


def course(starts, end):
    segments = [{'checkpoints': [{'regions': [
        {**region(x), 'teleDestPos': [x, 0, -191], 'teleDestYaw': 0}]}]} for x in starts]
    return {'formatVersion': 1, 'tracks': {'main': {'zones': {
        'segments': segments, 'end': {'regions': [region(end)]}}}}}


if len(sys.argv) != 3:
    sys.exit(__doc__)
bsp, out = map(Path, sys.argv[1:])
courses = {f'surf_fixture_{i}': course([-3216], -3116) for i in range(4)}
courses['surf_staged'] = course([-3216, -3116], -3016)
(out/'zones/local').mkdir(parents=True)
shutil.copyfile(bsp, out/'course.bsp')
for name, timer in courses.items():
    (out/f'{name}.bsp').symlink_to('course.bsp')
    (out/f'zones/local/{name}.json').write_text(json.dumps(timer))
