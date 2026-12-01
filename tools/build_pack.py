#!/usr/bin/env python3
"""Builds data.pack from the wiki: python tools/build_pack.py [--wiki FOLDER] [--out FILE]

Reads the collection tables from Supabase with the wiki's public key (read only), takes the
guide's set list from the wiki scripts and the pictures from the wiki folder.
"""
import argparse
import json
import os
import re
import sys
import time
import urllib.request
import zipfile
from pathlib import Path

FORMAT = 1
ROOT = Path(__file__).resolve().parent.parent


def stop(message):
    sys.exit(f'ERROR: {message}')


def found(pattern, file):
    match = re.search(pattern, file.read_text(encoding='utf-8'))
    if not match:
        stop(f'cannot find {pattern!r} in {file}')
    return match.group(1)


def fetch_all(url, key, query):
    rows, size = [], 500
    while True:
        address = f'{url}/rest/v1/{query}&limit={size}&offset={len(rows)}'
        request = urllib.request.Request(address, headers={'apikey': key})
        with urllib.request.urlopen(request, timeout=60) as response:
            page = json.load(response)
        rows += page
        if len(page) < size:
            return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--wiki', type=Path, default=Path('F:/aoeternal wiki new'), help='the wiki folder')
    parser.add_argument('--out', type=Path, default=ROOT / 'dist' / 'data.pack')
    args = parser.parse_args()
    wiki = args.wiki.resolve()

    config = wiki / 'assets' / 'config.js'
    url = found(r'(https://[a-z0-9]+\.supabase\.co)', config)
    key = found(r'(sb_publishable_[A-Za-z0-9_-]+|eyJ[A-Za-z0-9._-]+)', config)
    guide = found(r'confirmed = new Set\(\[([\d,\s]+)\]\)', wiki / 'assets' / 'guide.js')
    defaults = found(r'const EFFECTS = \[([^\]]+)\]', wiki / 'assets' / 'guide-data.js')

    effects = fetch_all(url, key, 'collection_effects?select=name,position&order=position,name')
    rows = fetch_all(url, key, 'collection_sets?select=id,name,tag,'
                     'collection_set_effects(class,effect,value,position,id),'
                     'collection_items(id,part,note,method,im_box,cost,gc_cost,icon,position)'
                     '&order=id&collection_set_effects.order=position,id&collection_items.order=position,id')

    icons, missing, sets = {}, set(), []
    for row in rows:
        items = []
        for item in row['collection_items']:
            name = ''
            path = item.pop('icon') or ''
            item.pop('position')
            if path:
                source = (wiki / path).resolve()
                # Only pictures from the wiki's asset folder go into the pack.
                if source.is_file() and source.is_relative_to(wiki / 'assets') and source.suffix.lower() == '.png':
                    name = 'icons/' + source.relative_to(wiki / 'assets').as_posix()
                    icons[name] = source
                else:
                    missing.add(path)
            items.append({**{k: (v or '') if k != 'id' else v for k, v in item.items()}, 'icon': name})
        if not items:
            continue  # the wiki does not list a set without items either
        bonuses = [{'class': b['class'], 'effect': b['effect'], 'value': b['value']}
                   for b in row['collection_set_effects']]
        sets.append({'id': row['id'], 'name': row['name'], 'tag': row['tag'], 'effects': bonuses, 'items': items})

    ids = {s['id'] for s in sets}
    data = {
        'effects': [e['name'] for e in effects],
        'default_effects': re.findall(r"'([^']+)'", defaults),
        'guide': [int(n) for n in guide.split(',') if n.strip() and int(n) in ids],
        'sets': sets,
    }
    # A half-empty answer must not replace a good pack.
    count = sum(len(s['items']) for s in sets)
    if len(sets) < 100 or count < 500 or not data['guide']:
        stop(f'only {len(sets)} sets, {count} items and {len(data["guide"])} guide sets; nothing written')
    unknown = [e for e in data['default_effects'] if e not in data['effects']]
    if unknown:
        stop(f'the guide effects {unknown} are not in the effect table')

    version = time.strftime('%Y-%m-%d.%H%M')
    manifest = {'format': FORMAT, 'version': version, 'sets': len(sets), 'items': count}
    args.out.parent.mkdir(parents=True, exist_ok=True)
    temporary = args.out.with_name(args.out.name + '.new')
    with zipfile.ZipFile(temporary, 'w', zipfile.ZIP_DEFLATED) as pack:
        pack.writestr('pack.json', json.dumps(manifest))
        pack.writestr('data.json', json.dumps(data, ensure_ascii=False, separators=(',', ':')))
        for name, source in sorted(icons.items()):
            pack.write(source, name, zipfile.ZIP_STORED)  # PNG is already compressed
    os.replace(temporary, args.out)

    print(f'{args.out}  version {version}')
    print(f'  {len(sets)} sets, {count} items, {len(data["guide"])} guide sets, {len(icons)} pictures, '
          f'{args.out.stat().st_size / 1024 / 1024:.2f} MB')
    if missing:
        print(f'  {len(missing)} pictures not found: {sorted(missing)[:5]}')


if __name__ == '__main__':
    main()
