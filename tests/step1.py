# SPDX-License-Identifier: GPL-2.0-or-later
"""Private pinned evidence required. Run: ./queue.sh unshare -cn python3 -B tests/step1.py
Add --accept for the five-distinct-PASS movement gate. Recordings the server
refuses, and older input it has flown again on this movement, must match every
bit as well, but never count toward those five.
"""
import csv, hashlib, json, math, os, re, shutil, subprocess, sys, tempfile, time
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[1]
QA = ROOT / '.local/qa'
PACK = QA / 'pack-0.2.22'
sys.dont_write_bytecode = True
sys.path.insert(0, str(QA))
if not (QA / 'console_accept.py').is_file():
    raise SystemExit('Requires the independent .local/qa fixtures; not part of the engine distribution.')
import console_accept as con
import drops, supplement
from compare import CONTACT, energy, f, grade, packets
from console_accept import require as check


def logging(cwd, run):
    log = cwd / 'logs/console.log'
    old = log.with_name('console.previous.log')

    def cmd(script, *opts):
        return run(*opts, '--exec', script + '; quit').stderr.splitlines()

    aliases = [('cl_maxfps', 'fps_max', 0, 123), ('vid_vsync', 'mat_vsync', 0, 1),
               ('vid_multisample', 'mat_antialias', 4, 2),
               ('pm_noclipspeed', 'sv_noclipspeed', 4, 6), ('showfps', 'cl_showfps', 0, 1)]
    script, expected = [], []
    for legacy, name, default, changed in aliases:
        script.append(f'{legacy.upper()} {changed};{name};{name} {default};{legacy}')
        notice = f'{legacy} is now {name}'
        expected.extend([notice, con.value(name, changed, default), notice, con.value(name, default, default)])
    start = time.time()
    out = cmd(';'.join(script) + ';echo "password QA_SECRET_A";echo "token QA_SECRET_B";echo QA_FIRST')
    con.expect(out, *expected, 'QA_FIRST')
    first = log.read_bytes()
    stop = time.time()
    check(b'QA_SECRET_A' not in first and b'QA_SECRET_B' not in first, 'secret leaked')
    messages = []
    for line in first.decode().splitlines():
        m = re.fullmatch(r'\[(\d+\.\d{3})\] (.*)', line)
        check(m and start - .001 <= float(m[1]) <= stop + .001, 'invalid UTC epoch timestamp')
        messages.append(m[2])
    check('QA_FIRST' in messages, 'echo missing from log')
    cmd('echo QA_SECOND')
    second = log.read_bytes()
    check(old.read_bytes() == first and b'QA_SECOND' in second and b'QA_FIRST' not in second, 'rotation')
    cmd('echo QA_SWITCH', '--switched')
    appended = log.read_bytes()
    check(appended.startswith(second) and b'QA_SWITCH' in appended[len(second):], 'switch append')
    for flag in ('--factory', '--no-log'):
        con.expect(cmd('echo QA_BYPASS', flag), 'QA_BYPASS')
        check(log.read_bytes() == appended and old.read_bytes() == first, flag)
    check(log.stat().st_mode & 0o077 == 0, 'console file permissions')
    (cwd / 'cfg/flood.cfg').write_text(('echo ' + 'x' * 180 + '\n') * 225)
    con.expect(cmd('echo QA_HEAD;exec flood;exec flood;echo QA_TAIL', '--log-kib', '64'), 'QA_TAIL')
    check(all(0 < p.stat().st_size <= 65536 for p in (log, old)), '64 KiB cap')
    check(b'QA_HEAD' in old.read_bytes() and b'QA_TAIL' in log.read_bytes(), 'size rotation')
    log.parent.rename(cwd / 'saved-logs')
    log.parent.write_text('not a directory')
    con.expect(cmd('echo QA_SURVIVED'), 'QA_SURVIVED')
    log.parent.unlink()
    log.parent.mkdir()
    victim = cwd / 'untouched.txt'
    victim.write_text('untouched')
    log.symlink_to(victim)
    con.expect(cmd('echo QA_LINK', '--switched'), 'QA_LINK')
    check(log.is_symlink() and victim.read_text() == 'untouched', 'followed a log symlink')
    log.unlink()
    print('PASS console logging, rotation, bypass, failure and numeric aliases')


def teleports(cwd, run):
    cases = supplement.probes()
    path = cwd / 'drops.txt'

    def probe(rows):
        path.write_text(''.join(' '.join(f'{x:.9g}' for x in row) + '\n' for row in rows))
        return run('--factory', '--drops', path, '--contacts', '--winner').stdout.splitlines()

    lines = probe(p.pos for p, _ in cases)
    check(not supplement.check(cases, [line.rsplit(' ', 1)[0] for line in lines]), 'three-column drops')
    winners, isolated = {}, set()
    for line in lines:
        fields = line.split()
        contacts = cases[int(fields[0])][0].contacts
        winner = int(fields[-1])
        check(winner in contacts and winners.setdefault(contacts, winner) == winner, 'inconsistent winner')
        if len(contacts) == 1:
            isolated.add(winner)
    check(len(isolated) == 251 and any(len(k) > 1 for k in winners), 'isolated/overlap coverage')
    _, grid = drops.geometry(*drops.load())
    for p, want in cases:
        if p.floor or p.prop or p.interior or len(p.contacts) != 1:
            continue
        x, y, z = p.pos
        spans = [(m, *r) for m, planes in grid[math.floor(x/512), math.floor(y/512)]
                 if (r := drops.column(planes, x, y))]
        if all(b < z-6 or a > z+7 or (m == p.model and a < z-6 and b < z) for m, a, b in spans):
            break
    else:
        raise AssertionError('no clear moving probe')
    # Both moving hits end at the same point after 15 ms and split gravity.
    rows = probe([(x-.45, y-.6, z+dz, 30, 40, vz) for dz, vz in ((0, -100), (-3, 100), (1, 100))])
    check(len(rows) == 3, 'six-column drop count')
    for i, line in enumerate(sorted(rows, key=lambda s: int(s.split()[0]))):
        a = line.split()
        check(len(a) == 13 and int(a[0]) == i, 'moving drop shape')
        if i < 2:
            check(tuple(map(f, a[1:11])) == (*want[:7], (-112, 0)[i], 1, 0), 'VelocityMode 2')
            check(a[11:] == [str(p.model)] * 2, 'moving winner')
        else:
            check(tuple(map(f, a[6:11])) == (30, 40, 88, 0, 0) and a[11:] == ['-', '-1'], 'miss')
    print('PASS independent contacts, overlap consistency, moving drops and miss')


def trace_phases(cwd, run, rec, ref, expected_ticks):
    from compare import FIELDS, Report, reference

    logs = cwd / 'logs'
    before, after = logs / 'ticks-before.csv', logs / 'ticks.csv'
    for path in (before, after, logs / 'hud.csv'):
        path.unlink(missing_ok=True)  # One scratch directory serves multiple recordings.
    run('--trace', rec)
    check(ref.with_suffix('.rec').is_file(), 'missing teleport reference')
    check(not before.samefile(after), 'aliased phase dumps')

    # The CLI exit status only grades post. Match each dump to its own
    # oracle phase, with both streams aligned to the same packet substep.
    reports = Report('tick'), Report('post')
    columns = sorted(FIELDS + ['tick'])
    count = 0
    with before.open(newline='') as left, after.open(newline='') as right:
        readers = csv.DictReader(left, strict=True), csv.DictReader(right, strict=True)
        for report, rows in zip(reports, readers):
            check(sorted(rows.fieldnames or []) == columns, f'{ref.stem} {report.phase} header')
        for index, packet, sub, tick, post in reference(ref):
            for report, rows, want in zip(reports, readers, (tick, post)):
                row = next(rows, None)
                check(row is not None and None not in row and None not in row.values()
                      and row['tick'] == str(index), f'{ref.stem} {report.phase} malformed tick {index}')
                report.check(index, packet, sub, want, row)
            count += 1
        check(count == expected_ticks and count > 0, f'{ref.stem} reference tick count')
        for report, rows in zip(reports, readers):
            check(next(rows, None) is None, f'{ref.stem} {report.phase} extra tick')
            check(report.checked['teleports'] == count, f'{ref.stem} {report.phase} teleport coverage')
            check(not report.errors, f'{ref.stem} {report.phase}: {report.bad_ticks} bad ticks; {report.first}')
    print('PASS movement before/after events', ref.stem, count)


def recordings(pack):
    accepted, others, seen = [], [], {}
    manifest = json.loads((pack / 'manifest.json').read_text())
    check(manifest['movement'] == 26, 'answers from another movement')
    for pin in manifest['records']:
        name = pin['id']
        check(re.fullmatch(r'r[0-9]+', name), 'unsafe recording id')
        for ext, key in [('rec', 'sha256'), ('csv', 'csv_sha256')]:
            check(hashlib.sha256((pack / f'{name}.{ext}').read_bytes()).hexdigest() == pin[key], f'{name} pin')
        key = pin['sha256']
        spec = (pin['csv_sha256'], pin['ticks'], pin['verdict'])
        check(seen.get(key, spec) == spec, f'{name}: conflicting duplicate')
        if key in seen:
            continue
        seen[key] = spec
        check((pin['kind'], pin['verdict']) in (('native', 'PASS'), ('native', 'REFUSE'), ('reflown', 'REFLOWN')),
              f'{name} verdict')
        (accepted if pin['verdict'] == 'PASS' else others).append(pin)
    # Never fewer than on the day the pack was made.
    check({f'r{i:02}' for i in range(1, 11)} <= {row['id'] for row in accepted + others}, 'recordings missing')
    return accepted, others


def hud(cwd, run, pin):
    name = pin['id']
    rec = cwd / f'{name}.rec'
    shutil.copyfile(PACK / rec.name, rec)
    trace_phases(cwd, run, rec, PACK / f'{name}.csv', pin['ticks'])
    whole = lambda x: str(math.trunc(x + math.copysign(.5, x)))
    zero = last = None
    clock = count = enters = leaves = 0
    with (PACK / f'{name}.csv').open() as src, (cwd / 'logs/hud.csv').open() as dst:
        actual = csv.reader(dst)
        check(next(actual) == 'tick speed energy enter leave'.split(), 'HUD header')
        for pre, ticks, post in packets(csv.DictReader(src)):
            for i, tick in enumerate(ticks):
                end = post if i+1 == len(ticks) else tick
                if int(pre['ground']) and not int(tick['ground']) and f(tick['vz']) > 0:
                    zero = f(pre['z'])
                # A watched flight that starts in the air has no zero until it first
                # stands; a teleport moves a known zero, it does not make one.
                if int(end['ground']) if zero is None else math.dist(
                        [f(pre[k]) for k in 'xyz'], [f(end[k]) for k in 'xyz']) > 512:
                    zero = f(end['z'])
                relative = lambda e: '--' if zero is None else whole(f(e-zero))
                e, enter, leave = energy(end), '', ''
                if f(tick['boardcount']) != f(pre['boardcount']):
                    n = [f(tick[k]) for k in CONTACT[:3]]
                    g = grade([f(tick[k]) for k in CONTACT[3:]], n)
                    if g:
                        enter = relative(f(e+g['cost']))
                        enters += 1
                clock += f(tick['ticrate'])
                if int(tick['rampcontact']):
                    last = clock
                elif last is not None and clock-last > f(.08):
                    last, leave, leaves = None, relative(e), leaves+1
                want = [str(count), whole(f(end['speed'])), relative(e), enter, leave]
                got = next(actual, None)
                check(got == want, f'{name} HUD mismatch at tick {count}: {got} vs {want}')
                count, pre = count+1, tick
        check(count == pin['ticks'] and enters and leaves and next(actual, None) is None, 'HUD coverage')
    print('PASS HUD ticks, energy and enter/leave', name, count, enters, leaves)


if __name__ == '__main__':
    check(os.environ.get('WOS_LOCK_GAME_FD'), 'use ./queue.sh unshare -cn python3 -B tests/step1.py')
    check(sys.argv[1:] in ([], ['--accept']), 'usage: tests/step1.py [--accept]')
    accepted, others = recordings(PACK)
    with tempfile.TemporaryDirectory(prefix='step1-') as tmp:
        cwd = con.fixture(Path(tmp), SimpleNamespace(bsp=ROOT.parent/con.MAP, cache=ROOT/con.CACHE))
        # The portable catalog ignores symlinks. Copy the fixture locally;
        # never write through the legacy symlink to the owner's original BSP.
        (cwd / 'maps').mkdir()
        shutil.copyfile(ROOT.parent / con.MAP, cwd / 'maps' / con.MAP.name)
        env = dict(PATH=os.defpath, HOME=str(cwd), XDG_CONFIG_HOME=str(cwd), XDG_CACHE_HOME=str(cwd),
                   SDL_VIDEO_DRIVER='dummy', VK_DRIVER_FILES=str(cwd/'no-vulkan.json'))
        def run(*args):
            return subprocess.run([ROOT/'target/release/wosnext', *args], cwd=cwd, env=env,
                                  stdin=subprocess.DEVNULL, capture_output=True, text=True, check=True, timeout=20)
        logging(cwd, run)
        teleports(cwd, run)
        for recording in accepted + others:
            hud(cwd, run, recording)
        summary = f"{len(accepted)} distinct verifier PASS recordings, {len(others)} refused or flown again"
        if len(accepted) < 5:
            print('Movement acceptance pending:', summary)
            if '--accept' in sys.argv:
                raise SystemExit('Requires at least five distinct verifier PASS recordings')
        else:
            print('Movement acceptance:', summary)
