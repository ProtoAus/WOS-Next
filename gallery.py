#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Local-only proof sheet. No server, API, web requests or external links."""
import html
import json
import os
from pathlib import Path
import re

from PIL import Image

os.chdir(Path(__file__).resolve().parent)
root = Path('shots/gallery')
thumbs = root / 'thumbs'
thumbs.mkdir(exist_ok=True, parents=True)
rows = [json.loads(line) for line in Path('logs/maps-final.jsonl').read_text().splitlines()]
flags = {}
for line in Path('logs/screening.txt').read_text().splitlines():
    tokens = line.split()
    if tokens and tokens[0] in ('FLAG', 'FAIL'):
        notes = ' '.join(tokens[7:]).replace('duplicate-of:', 'same view as ')
        flags[Path(tokens[1]).stem] = notes or 'Check view'

# Structural counts are review leads, not proof of missing visible geometry.
counts = {}
for line in Path('logs/check-final.txt').read_text().splitlines():
    if line.startswith('FLAG '):
        key, notes = line[5:].split(': ', 1)
        counts[key] = [note for note in notes.split('; ') if not note.startswith('fallback ')]

# Surface the playable map and a few varied course entrances before the A–Z list.
featured = ('surf_anubis', 'surf_boreas', 'surf_demise', 'surf_tensor2', 'surf_garden', 'surf_botanica',
            'surf_mesa_revo', 'surf_ambiguous', 'surf_andromeda', 'surf_kitsune')
order = {name: i for i, name in enumerate(featured)}
rows.sort(key=lambda row: (order.get(row['map'], len(order)), row['map']))
cards = []
for row in rows:
    name = row['map']
    if not re.fullmatch('[a-zA-Z0-9_-]+', name):
        raise ValueError('unsafe map ID')
    png, thumb = root / (name+'.png'), thumbs / (name+'.webp')
    if not png.is_file():
        raise FileNotFoundError(png)
    if not thumb.is_file() or thumb.stat().st_mtime_ns < png.stat().st_mtime_ns:
        with Image.open(png) as image:
            image = image.convert('RGB')
            image.thumbnail((480,300), Image.Resampling.LANCZOS)
            image.save(thumb, quality=87)
    issues = []
    if name in flags:
        issues.append(flags[name])
    if row['missing']:
        issues.append(f"{row['missing']} material fallback" + ('s' if row['missing'] != 1 else ''))
    if row['skipped_props']:
        issues.append(f"{row['skipped_props']} skipped prop" + ('s' if row['skipped_props'] != 1 else ''))
    issues.extend(counts.get(name, []))
    version = {30:'GoldSrc',25:'Strata'}.get(row['version'],'Source')
    mode = ('Playable' if name == 'surf_anubis' else 'Practice' if name in ('surf_tensor2','surf_boreas','surf_demise') else 'Free flight')
    notice = ' · '.join(issues)
    cards.append(f'''<article data-name="{name.lower()}" data-check="{int(bool(issues))}">
    <a href="{name}.png"><img loading="lazy" width="480" height="300" alt="{name}" src="thumbs/{name}.webp"></a>
    <div><small>{version} {row['version']} · {row['faces']:,} faces · {mode}</small>
    <h2>{name}</h2><p>{html.escape(notice)}</p><button title="Copy console command">map {name}</button></div></article>''')
page = '''<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>World of Surf / Local map browser</title><style>
:root{color-scheme:dark;font:15px system-ui;background:#10131a;color:#eef2ff;--blue:#8fcaff}body{margin:0 auto;padding:0 4vw 6rem;max-width:1720px}header{padding:3rem 0 1rem}h1{margin:0;font-size:clamp(2.3rem,5vw,4rem);letter-spacing:-.055em}header strong{color:var(--blue);letter-spacing:.2em;font-size:.87rem}header p{color:#c0cce1;line-height:1.7}code{color:var(--blue)}nav{position:sticky;top:0;background:#10131af5;padding:1rem 0;display:flex;gap:1rem;align-items:center;flex-wrap:wrap;z-index:1}input[type=search]{font:inherit;background:#202738;color:inherit;border:1px solid #445470;border-radius:.6rem;padding:.8rem 1rem;width:min(100%,30rem)}output{margin-left:auto;color:var(--blue)}main{display:grid;gap:1.3rem;grid-template-columns:repeat(auto-fill,minmax(min(100%,300px),1fr))}article{overflow:hidden;border-radius:12px;background:#1c2130}article div{padding:1rem}img{width:100%;height:auto;display:block}a:focus img,a:hover img{filter:brightness(1.15)}h2{font-size:1.13rem;margin:.25rem 0 0;overflow-wrap:anywhere}p{color:#aac4e3;margin:.45rem 0 .95rem}article[data-check="1"] p{color:#ffd296}small{color:#95a5bf}button{display:block;background:#111622;border:none;color:var(--blue);font:14px monospace;cursor:pointer;text-align:left;width:100%;padding:.7rem;border-radius:.4rem;overflow-wrap:anywhere}button:hover{background:#27364b}button:focus-visible,input:focus-visible{outline:2px solid var(--blue)}
article:not([hidden]){display:flex;flex-direction:column}article div{flex:1;display:flex;flex-direction:column}article button{margin-top:auto}p:empty{margin:.45rem}a{color:var(--blue)}nav{backdrop-filter:blur(8px)}
</style><header><strong>WORLD OF SURF / NEXT</strong><h1>Local map browser</h1>
<p>Open a picture at 1920 × 1200 or click a command to copy it. In WOS Next, press <code>Esc</code>, paste and hit Enter.<br>Play Anubis or try offline practice on Boreas, Demise and Tensor2. Use <code>course</code>, <code>stage 2</code> or <code>bonus 1</code>. Other maps are free-flight previews. Press <code>R</code> to return.</p>
<p>“Needs review” marks asset, geometry count or screenshot warnings. It isn’t a visual verdict. <a href="../../logs/map-comparisons.jpg">Compare five views with the original</a>.</p></header>
<nav><input type="search" placeholder="Search by map name" aria-label="Search by map name"><label><input type="checkbox"> Needs review</label><output></output></nav><main>''' + '\n'.join(cards) + '''</main>
<script>
const cards = document.querySelectorAll('article');
const search = document.querySelector('input[type=search]');
const check = document.querySelector('input[type=checkbox]');
function update() {
  const text = search.value.trim().toLowerCase();
  let n = 0;
  for (const c of cards) {
    c.hidden = !c.dataset.name.includes(text) || (check.checked && c.dataset.check === '0');
    if (!c.hidden) n++;
  }
  document.querySelector('output').value = `${n} / ${cards.length} maps`;
}
search.value = new URLSearchParams(location.search).get('map') || '';
search.oninput = check.onchange = update;
update();
for (const button of document.querySelectorAll('button')) {
  const cmd = button.textContent;
  button.onclick = async () => {
    try {
      await navigator.clipboard.writeText(cmd);
      button.textContent = 'Copied';
      setTimeout(() => { button.textContent = cmd; }, 900);
    } catch {
      // Some browsers disable Clipboard API for file:// pages.
      const range = document.createRange();
      range.selectNodeContents(button);
      const sel = document.getSelection();
      sel.removeAllRanges();
      sel.addRange(range);
      document.querySelector('output').value = 'Press Ctrl+C to copy';
    }
  };
}
</script></html>'''
(root / 'index.html').write_text(page)
print(f'{len(cards)} previews, {len(flags)} screening flags: {root}/index.html')
