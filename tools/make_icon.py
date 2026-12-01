#!/usr/bin/env python3
"""Draws the app icon from the wiki's logo layers: python tools/make_icon.py [--wiki FOLDER]

The same picture as the turning logo on the wiki home page, standing still. Small sizes
leave out the circling name, which would only be a blur, and draw the arrow larger.
Needs Pillow. The results in assets/ are part of the project, so this runs only when the
logo changes.
"""
import argparse
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
# Width of each layer as a share of the white disc, as in the wiki's style.css.
FULL = [('base', 1.0), ('ring-outer', .8939), ('ring-inner', .8277), ('text', .6994), ('mark', .3155)]
SMALL = [('base', 1.0), ('ring-outer', .93), ('mark', .50)]
TINY = [('base', 1.0), ('mark', .64)]
CANVAS = 1024
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def draw(folder, layers):
    picture = Image.new('RGBA', (CANVAS, CANVAS))
    for name, share in layers:
        layer = Image.open(folder / f'lumi-{name}.png').convert('RGBA')
        width = round(CANVAS * share)
        height = round(layer.height * width / layer.width)
        layer = layer.resize((width, height), Image.LANCZOS)
        picture.alpha_composite(layer, ((CANVAS - width) // 2, (CANVAS - height) // 2))
    return picture


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--wiki', type=Path, default=Path('F:/aoeternal wiki new'), help='the wiki folder')
    folder = parser.parse_args().wiki / 'assets' / 'logo'

    full, small, tiny = (draw(folder, layers) for layers in (FULL, SMALL, TINY))
    pictures = [(tiny if size <= 24 else small if size <= 64 else full).resize((size, size), Image.LANCZOS)
                for size in SIZES]
    out = ROOT / 'assets'
    out.mkdir(exist_ok=True)
    pictures[-1].save(out / 'icon.ico', sizes=[(s, s) for s in SIZES], append_images=pictures[:-1])
    pictures[-1].save(out / 'icon.png', optimize=True)
    # The title bar and taskbar of the open window.
    small.resize((64, 64), Image.LANCZOS).save(out / 'window-icon.png', optimize=True)

    # Read the icon back: every size must be the drawing made for it.
    for size, wanted in zip(SIZES, pictures):
        with Image.open(out / 'icon.ico') as icon:
            stored = icon.ico.getimage((size, size)).convert('RGBA')
        if stored.size != (size, size) or stored.tobytes() != wanted.tobytes():
            raise SystemExit(f'ERROR: the {size} px picture in icon.ico is not the one drawn')
    print(f'{out}: icon.ico ({len(SIZES)} sizes), icon.png, window-icon.png')


if __name__ == '__main__':
    main()
