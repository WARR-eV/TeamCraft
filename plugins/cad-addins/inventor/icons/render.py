#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Renders the SVG sources next to this file to png/<theme>/<name>-<size>.png.

Needs rsvg-convert (librsvg), nothing else.
    python3 render.py                        the PNGs
    python3 render.py --overview FILE.png    also one sheet with all of them
"""
import argparse
import base64
import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent
SIZES = (16, 20, 24, 32, 48, 64)
SMALL_UP_TO = 20  # these sizes come from small/, drawn on a 16 px grid

# The sources carry the light colours (shared/css/skins.css); dark replaces them.
DARK = {
    "#4a5464": "#b8c1cc",  # ink
    "#0761b0": "#6cb2f5",  # blue
    "#166a3f": "#5fcb8f",  # green
    "#8a5300": "#e9b949",  # amber
    "#b42318": "#f28b82",  # red
    "#6941c6": "#b9a3f5",  # violet
    "#b54708": "#f3a15f",  # orange
    "#ffffff": "#171a1f",  # marks inside a filled shape
}
BACKGROUND = {"light": "#f5f6f8", "dark": "#3b4453"}  # for the sheet only


def recolour(svg, theme):
    if theme == "dark":
        for light, dark in DARK.items():
            svg = svg.replace(light, dark)
    return svg


def rsvg(svg, target, *args):
    subprocess.run(["rsvg-convert", *args, "-o", str(target)], input=svg.encode(), check=True)


def render(names):
    for theme in BACKGROUND:
        out = ROOT / "png" / theme
        out.mkdir(parents=True, exist_ok=True)
        for name in names:
            for size in SIZES:
                source = ROOT / ("small" if size <= SMALL_UP_TO else ".") / f"{name}.svg"
                svg = recolour(source.read_text(encoding="utf-8"), theme)
                rsvg(svg, out / f"{name}-{size}.png", "-w", str(size), "-h", str(size))


def overview(names, target):
    """Per theme: every size as it is, then 16 px enlarged and in grey."""
    label, row, half = 180, 76, 660
    width, height = 2 * half, 40 + row * len(names)
    parts = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" font-family="sans-serif" font-size="13">',
             '<filter id="grey"><feColorMatrix type="saturate" values="0"/></filter>']
    for t, theme in enumerate(BACKGROUND):
        left = t * half
        ink = "#1a1d21" if theme == "light" else "#e6e9ed"
        parts.append(f'<rect x="{left}" width="{half}" height="{height}" fill="{BACKGROUND[theme]}"/>')

        def image(name, size, x, y, shown=None, extra=""):
            data = base64.b64encode((ROOT / "png" / theme / f"{name}-{size}.png").read_bytes()).decode()
            shown = shown or size
            parts.append(f'<image x="{x}" y="{y}" width="{shown}" height="{shown}" {extra} href="data:image/png;base64,{data}"/>')

        def text(x, y, s):
            parts.append(f'<text x="{x}" y="{y}" fill="{ink}">{s}</text>')

        columns, x = [], left + label
        for size in SIZES:
            columns.append(x)
            x += size + 22
        for size, cx in zip(SIZES, columns):
            text(cx, 24, size)
        text(x + 10, 24, "16 x4")
        text(x + 100, 24, "16 grey")
        for i, name in enumerate(names):
            y = 40 + i * row
            text(left + 10, y + 37, name)
            for size, cx in zip(SIZES, columns):
                image(name, size, cx, y + (row - size) // 2)
            image(name, 16, x + 10, y + 6, 64, 'style="image-rendering:pixelated"')
            image(name, 16, x + 106, y + 30, extra='filter="url(#grey)"')
    parts.append("</svg>")
    rsvg("".join(parts), target)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--overview", metavar="FILE.png")
    args = parser.parse_args()
    if not shutil.which("rsvg-convert"):
        sys.exit("rsvg-convert (librsvg) is not on the PATH")
    names = sorted(p.stem for p in ROOT.glob("*.svg"))
    render(names)
    if args.overview:
        overview(names, pathlib.Path(args.overview))
    print(f"{len(names)} icons, {len(SIZES)} sizes, {len(BACKGROUND)} themes")


if __name__ == "__main__":
    main()
