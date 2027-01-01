# SPDX-License-Identifier: GPL-2.0-or-later
"""Exercise the native dependency graph without touching checkout timestamps.

Run python3 -B tests/desktop_build.py on a Linux desktop build host with menu-web.
"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class DesktopBuild(unittest.TestCase):
    def test_rebuilds_only_dependants(self):
        with tempfile.TemporaryDirectory(prefix='desktop build ') as target:
            result = subprocess.check_output([
                'cargo', 'check', '--locked', '--offline', '--lib', '--features', 'box3d menu-web',
                '--target-dir', target, '--message-format=json',
            ], cwd=ROOT, text=True)
            out, = (Path(event['out_dir']) for event in map(json.loads, result.splitlines())
                    if event['reason'] == 'build-script-executed' and 'MOTION_ID' in dict(event['env']))
            self.assertEqual(len(list(out.glob('*.spv'))), 23)
            self.assertTrue((out / 'rider.bin').is_file())
            env = dict(os.environ, OUT_DIR=str(out), CARGO_FEATURE_BOX3D='1',
                       CARGO_FEATURE_MENU_WEB='1', MAKEFLAGS='')

            def outputs():
                return {p.name: p.stat().st_mtime_ns for p in out.iterdir()
                        if p.suffix in ('.a', '.o', '.spv', '.bin')}

            def check(source, *expected):
                before = outputs()
                args = ['make', '-sr', '-f', 'tools/desktop.mk']
                if source:
                    args.extend(['-W', source])  # pretend this input just changed
                subprocess.run(args, cwd=ROOT, env=env, check=True)
                after = outputs()
                self.assertEqual(after.keys(), before.keys())
                changed = {file for file in after if before[file] != after[file]}
                self.assertEqual(changed, set(expected), source)

            check(None)
            check('shaders/ui.frag', 'ui.frag.spv')
            check('shaders/lights.glsl', 'lit.frag.spv', 'lit_solid.frag.spv',
                  'lit_capture.frag.spv', 'lit_capture_solid.frag.spv')
            check('rider_gpu.h', 'gpu.o', 'libplatform.a')
            check('menu_web.c', 'menu_web.o', 'libplatform.a')
            check('third_party/box3d/src/aabb.c', 'aabb.o', 'librider_physics.a')
            check('tools/rider_source.py', 'rider.bin')
            check(None)


if __name__ == '__main__':
    unittest.main()
