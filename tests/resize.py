# SPDX-License-Identifier: GPL-2.0-or-later
"""Physical pixels, shared title bars and pointer hit-testing in the private lab.
Run WOS_RESIZE_CHECK=1 WOS_VALIDATE=1 bash tests/switch.sh. Requires Pillow.
"""
import subprocess
import time
from PIL import Image


def check(send, game, log, keys, words):
    size = [1920, 1200]

    def capture(name):
        time.sleep(.35)
        path = log.parent / (name + '.png')
        subprocess.run(['grim', path], check=True)
        with Image.open(path) as frame:
            assert frame.size == tuple(size)
            return frame.convert('RGB')

    def pointer(x, y, pressed=None):
        stamp = int(time.monotonic() * 1000) & 0xffffffff
        send(8, 1, words(stamp, x, y, *size))
        if pressed is not None:
            send(8, 2, words(stamp, 272, int(pressed)))
        send(8, 4)
        time.sleep(.075)

    def drag(x, y, dx, dy):
        pointer(x, y)
        pointer(x, y, True)
        pointer(x + dx, y + dy)
        pointer(x + dx, y + dy, False)
        pointer(20, 20)

    def resize(w, h):
        subprocess.run(['wlr-randr', '--output', 'HEADLESS-1', '--custom-mode', f'{w}x{h}'], check=True)
        size[:] = [w, h]
        time.sleep(.45)

    def border(frame, x, y, w, h):
        # The two vertical edges each have just one bright column. Measure
        # away from text, corners, and the top and bottom gradient changes.
        for a, step in ((x, 1), (x + w - 1, -1)):
            row = [frame.getpixel((a + n * step, y + 50))[2] for n in range(3)]
            assert row[0] > row[1] + 15 and abs(row[1] - row[2]) <= 2, (a, row)
        assert y + h <= size[1]

    keys(1)
    # The menu opens at 600, 320 and is 720 by 560.
    drag(640, 343, -94, -36)
    drag(1224, 840, 85, -63)
    menu = capture('moved-map')
    border(menu, 506, 284, 805, 497)
    keys(60)  # F2
    bindings = capture('same-header')
    border(bindings, 506, 284, 805, 497)
    # Pixel-identical central strip including both edges of the title bar.
    def header(frame):
        return frame.crop((740, 284, 890, 328)).tobytes()
    assert header(menu) == header(bindings)
    drag(546, 305, -95, -52)
    keys(1)
    border(capture('returned-map'), 411, 232, 805, 497)
    keys(1, 41)
    drag(1458, 750, 47, 35)
    border(capture('odd-console'), 460, 152, 1047, 635)
    # Four-pixel alignment avoids grim/wl_shm's RGB888 stride restriction.
    for w, h in [(1280, 720), (1600, 900), (1920, 1200)]:
        resize(w, h)
        border(capture(f'console-{w}'), min(460, w-1047), min(152, h-635), 1047, 635)
    keys(1, 68)
    if game.wait(timeout=5):
        raise RuntimeError('abnormal exit')
    print('PASS native window resize, one-pixel borders, shared menu geometry and header')
