#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Compare the Vulkan definitions written out in latency.c with the official
header: every number, and the size and place of every field.

usage: vulkan_abi.py [folder that holds vulkan/vulkan_core.h]
"""
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OFFICIAL = {
    'Feature': ['VkPhysicalDevicePresentIdFeaturesKHR',
                'VkPhysicalDevicePresentWaitFeaturesKHR'],
}
HEAD_ONLY = {'VkSwapchainCreateInfoKHR'}


def fields(body):
    names = []
    for line in re.sub(r'//.*', '', body).split(';'):
        line = line.strip()
        if line:
            names += [re.search(r'(\w+)(\[\d+\])?$', part.strip()).group(1)
                      for part in line.split(',')]
    return names


def run(source, include):
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder)
        (path / 'a.c').write_text(source)
        subprocess.run(['cc', '-w', *include, 'a.c', '-o', 'a'], cwd=path, check=True)
        return subprocess.run([str(path / 'a')], check=True, capture_output=True,
                              text=True).stdout.splitlines()


def main():
    include = Path(sys.argv[1] if len(sys.argv) > 1 else '/usr/include').resolve()
    if not (include / 'vulkan/vulkan_core.h').is_file():
        sys.exit(f'no vulkan/vulkan_core.h in {include}: install the Vulkan headers')
    text = (ROOT / 'latency.c').read_text()
    text = text[text.index('typedef struct VkInstance_T'):]
    text = text[:text.index('// End of the Vulkan definitions.')]
    numbers = re.findall(r'\b(VK_\w+) = -?\d+', text)
    structs = re.findall(r'typedef struct \{(.*?)\} (\w+);', text, re.S)
    assert len(numbers) > 15 and len(structs) > 10

    def program(first, names):
        lines = [f'printf("{n} %lld\\n", (long long){n});' for n in numbers]
        for body, name in structs:
            for real in names(name):
                f = ['sType', 'pNext'] if name in HEAD_ONLY else fields(body)
                official = real != name
                # The one switch of a feature has another name in each structure.
                size = '0' if name in HEAD_ONLY else f'sizeof({real})'
                lines.append(f'printf("{name} size %zu\\n", (size_t){size});')
                for i, field in enumerate(f):
                    if name == 'Feature' and i == 2 and official:
                        field = SWITCH[real]
                    lines.append(f'printf("{name} field {i} %zu %zu\\n", '
                                 f'offsetof({real}, {field}), sizeof((({real}*)0)->{field}));')
        return first + '\nint main(void){' + '\n'.join(lines) + 'return 0;}'

    common = '#include <stddef.h>\n#include <stdint.h>\n#include <stdio.h>\n'
    copies = {k: len(v) for k, v in OFFICIAL.items()}
    ours = run(program(common + text,
                       lambda n: [n] * copies.get(n, 1)), [])
    theirs = run(program(common + '#include <vulkan/vulkan_core.h>\n',
                         lambda n: OFFICIAL.get(n, [n])), [f'-I{include}'])
    wrong = [(a, b) for a, b in zip(ours, theirs) if a != b]
    assert len(ours) == len(theirs) and not wrong, wrong
    print(f'PASS: {len(numbers)} numbers and {len(structs)} structures as in the official header')


SWITCH = {
    'VkPhysicalDevicePresentIdFeaturesKHR': 'presentId',
    'VkPhysicalDevicePresentWaitFeaturesKHR': 'presentWait',
}

if __name__ == '__main__':
    main()
