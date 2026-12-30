# SPDX-License-Identifier: GPL-2.0-or-later
"""Check named launches and exercise short trigger contacts on pinned maps.
No input is injected into a desktop or into a running WOS instance.
"""
import os
from pathlib import Path
import re
import subprocess
import tempfile

EXE = Path('target/release/wosnext')


def launch(name, args):
    proc = subprocess.run([EXE, 'surf_'+name, '--factory', *args],
                          text=True, capture_output=True, timeout=30)
    if proc.returncode:
        raise RuntimeError(proc.stderr[-400:])
    return proc.stdout+'\n'+proc.stderr


def poses(name, stages, bonuses):
    requests = ['main']+[f'stage {n}' for n in range(1, stages+1)] + [f'bonus {n}' for n in range(1, bonuses+1)]
    commands = ';'.join(f'{r}; getpos; restart; getpos' for r in requests)
    commands += ';bonus 900;stage 999;stage 0;main;getpos;quit'
    log = launch(name, ['--exec', commands])
    points = re.findall(r'^setpos (.*)$', log, re.M)
    assert len(points) == len(requests)*2+1 and points[0] == points[-1], log
    assert all(a == b for a,b in zip(points[::2], points[1::2])), points
    assert log.count('No such stage or bonus') == 3, log
    assert len(set(points)) == stages + bonuses, points
    print(name, stages, 'stages,', bonuses, 'bonuses, valid restarts')


def triggers(name, cases):
    with tempfile.TemporaryDirectory(dir='logs') as directory:
        path = Path(directory)/'probes.txt'
        path.write_text(''.join(' '.join(map(str, pos))+'\n' for pos in cases))
        rows = launch(name, ['--contacts', '--drops', str(path)]).splitlines()
    results = [row for row in rows if re.match(r'^\d+ ', row)]
    assert len(results)==len(cases), rows
    for pos,row in zip(cases,results):
        values, _, contacts = row.rpartition(' ')
        result = list(map(float, values.split()))
        print(name, pos, result, contacts)
        # The mover's contact list enumerates teleport candidates only.
        if cases[pos][0].isdisjoint({455,247}):
            assert contacts != '-' and int(contacts.split(',')[0]) in cases[pos][0], (pos, contacts)
        target = cases[pos][1]
        if target:
            assert result[9] >= 1 and all(abs(a-b)<2 for a,b in zip(result[1:4],target)), row
        elif 455 in cases[pos][0]:
            assert 2200 < result[7] < 2300 and 150 < result[8] < 280, row
        elif 247 in cases[pos][0]:
            assert result[3] < pos[2]-65, row
        else:
            assert result[9] == 1 and result[1:3] == [-1856,3920], row
            assert abs(result[3]+11072.84)<.02 and result[8]==-62, row


if __name__ == '__main__':
    if not os.environ.get('WOS_LOCK_GAME_FD'):
        raise SystemExit('use ./queue.sh python3 -B tests/courses.py')
    poses('boreas',1,0)
    poses('demise',1,1)
    poses('tensor2',8,6)
    triggers('tensor2', {
        (13312,-1760,7745):({1},(13312,6144,10913)),
        (-1856,-9888,-10464):({455},None),
        (-1856,-13992,-13312):({130},None),
        (-11776,-12864,12600):({247},None),
    })
    triggers('boreas',{(14256,-8640,12992):({33},(12768,-12048,14871))})
    triggers('demise',{(10496,-10496,-4223):({4},(10496,-10496,-2175))})
    print('PASS all stage/bonus restarts and selected drop contacts')
