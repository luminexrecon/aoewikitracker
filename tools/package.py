#!/usr/bin/env python3
"""Makes the ZIP players download: python tools/package.py

Takes the release builds (cargo build --release, and the same with
--target i686-pc-windows-msvc for 32-bit), dist/data.pack (build_pack.py) and the player notes.
Makes one ZIP per build. Nothing of the developer's own progress is included.
"""
import json
import os
import re
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FOLDER = 'WikiTracker'


def stop(message):
    sys.exit(f'ERROR: {message}')


BUILDS = [('win64', ROOT / 'target' / 'release' / 'wikitracker.exe'),
          ('win32', ROOT / 'target' / 'i686-pc-windows-msvc' / 'release' / 'wikitracker.exe')]


def main():
    for label, program in BUILDS:
        make(label, program)


def make(label, program):
    pack = ROOT / 'dist' / 'data.pack'
    notes = ROOT / 'tools' / 'baca-dulu.txt'
    for file in (program, pack, notes):
        if not file.is_file():
            stop(f'missing {file}')
    # A build older than the code would ship yesterday's program.
    sources = [*ROOT.glob('src/*.rs'), *ROOT.glob('ui/*.slint'), *ROOT.glob('assets/*'), ROOT / 'Cargo.toml', ROOT / 'build.rs']
    newer = [s.name for s in sources if s.stat().st_mtime > program.stat().st_mtime]
    if newer:
        stop(f'{newer} changed after the build; run cargo build --release first')

    version = re.search(r'^version = "([^"]+)"', (ROOT / 'Cargo.toml').read_text(encoding='utf-8'), re.M).group(1)
    with zipfile.ZipFile(pack) as inside:
        data = json.loads(inside.read('pack.json'))['version']
    out = ROOT / 'dist' / f'WikiTracker-{label}-{version}-data-{data}.zip'
    temporary = out.with_name(out.name + '.new')
    with zipfile.ZipFile(temporary, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        archive.write(program, f'{FOLDER}/wikitracker.exe')
        archive.write(pack, f'{FOLDER}/data.pack')
        # Windows line ends, so every editor shows the lines.
        text = notes.read_text(encoding='utf-8').replace('\r\n', '\n').replace('\n', '\r\n')
        archive.writestr(f'{FOLDER}/Baca dulu.txt', text.encode('utf-8-sig'))
    os.replace(temporary, out)
    print(f'{out}  {out.stat().st_size / 1024 / 1024:.1f} MB')


if __name__ == '__main__':
    main()
