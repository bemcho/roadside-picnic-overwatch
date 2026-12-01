#!/usr/bin/env python3
"""Paint the Zone's flat decals into one 4 x 4 atlas (requires Pillow, numpy and the ctt CLI).

Each 512 px cell holds one shape on a transparent ground, in the order of
`ZoneDecal` in src/assets/zone.rs (row by row from the top left): a body
pressed flat by a bald, its star stain, a lightning's fern scorch, a heat
anomaly's ash outline, a grinder's bitumen smear, an iridescent oil puddle,
a stash stump's hollow and four painted stalker symbols. Everything is drawn
from fixed seeds, so a re-run gives the same pixels. Straight alpha; a
transparent texel keeps its cell's ink colour so mipmaps fade without dark
fringes.

    python3 tools/paint_zone_decals.py assets/textures/zone/decals.ktx2 \\
        --png ~/Projects/agentic/archive/RoadSide-Picnic/textures/zone/decals.png

The PNG is kept in the assets workspace; the game loads the KTX2 (sRGB BC7
with mips, the color preset of tools/compress_glb_textures.py).
"""

import argparse
import math
import subprocess
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

from compress_glb_textures import ctt_arguments

CELL = 512
GRID = 4


def noise(seed, scale, size=CELL):
    """Smooth value noise in 0..1: random cells of `scale` px, bicubically enlarged."""
    rng = np.random.default_rng(seed)
    cells = max(2, size // scale)
    small = Image.fromarray((rng.random((cells, cells)) * 255).astype(np.uint8))
    return np.asarray(small.resize((size, size), Image.BICUBIC), dtype=np.float32) / 255.0


def fractal(seed, size=CELL):
    return (noise(seed, 128, size) * 0.5 + noise(seed + 1, 32, size) * 0.3 + noise(seed + 2, 8, size) * 0.2)


def blurred(mask, radius):
    image = Image.fromarray((np.clip(mask, 0, 1) * 255).astype(np.uint8))
    return np.asarray(image.filter(ImageFilter.GaussianBlur(radius)), dtype=np.float32) / 255.0


def cell(rgb, alpha):
    """An RGBA cell from a colour field (h x w x 3, 0..1) and an alpha field (0..1)."""
    rgba = np.dstack([np.clip(rgb, 0, 1), np.clip(alpha, 0, 1)])
    return (rgba * 255 + 0.5).astype(np.uint8)


def flat(color):
    return np.broadcast_to(np.array(color, dtype=np.float32), (CELL, CELL, 3)).copy()


def body_mask(draw_width=1.0):
    """A body lying spread-eagled, seen from above, head toward the top: a 0/1 mask."""
    image = Image.new("L", (CELL, CELL), 0)
    draw = ImageDraw.Draw(image)
    c = CELL / 2
    w = draw_width
    draw.ellipse([c - 34, 40, c + 34, 116], fill=255)  # head
    draw.rounded_rectangle([c - 62 * w, 112, c + 62 * w, 300], radius=40, fill=255)  # torso
    for side in (-1, 1):
        # arms flung out and up, legs splayed
        draw.line([(c + side * 50, 140), (c + side * 150, 96), (c + side * 226, 60)], fill=255, width=int(36 * w))
        draw.ellipse([c + side * 226 - 24, 36, c + side * 226 + 24, 84], fill=255)
        draw.line([(c + side * 34, 290), (c + side * 92, 390), (c + side * 132, 470)], fill=255, width=int(44 * w))
        draw.ellipse([c + side * 132 - 30, 446, c + side * 132 + 30, 500], fill=255)
    return np.asarray(image, dtype=np.float32) / 255.0


def pressed_silhouette():
    mask = body_mask()
    grain = fractal(11)
    # the suit's olive rubber and the dark of what was pressed into the ground
    rgb = flat((0.30, 0.31, 0.20)) * (0.6 + 0.6 * grain[..., None])
    rgb = rgb * (0.75 + 0.25 * blurred(mask, 18)[..., None])
    # frayed where the suit tore and the ground took it
    edge = blurred(mask, 6) + (fractal(12) - 0.5) * 0.45
    alpha = np.clip((edge - 0.4) / 0.12, 0, 1) * (0.78 + 0.2 * grain)
    return cell(rgb, alpha)


def star_stain():
    y, x = np.mgrid[0:CELL, 0:CELL] - CELL / 2 + 0.5
    radius = np.hypot(x, y) / (CELL / 2)
    angle = np.arctan2(y, x)
    rng = np.random.default_rng(21)
    rays = np.zeros_like(radius)
    for _ in range(14):
        heading = rng.uniform(-math.pi, math.pi)
        reach = rng.uniform(0.55, 0.95)
        spread = rng.uniform(0.05, 0.12)
        off = np.angle(np.exp(1j * (angle - heading)))
        rays = np.maximum(rays, np.exp(-(off / spread) ** 2) * reach)
    edge = np.maximum(rays, 0.32) + (fractal(22) - 0.5) * 0.12
    alpha = np.clip((edge - radius) / 0.06, 0, 1) * (0.85 - 0.35 * radius)
    rgb = flat((0.10, 0.07, 0.05)) * (0.7 + 0.6 * fractal(23)[..., None])
    return cell(rgb, alpha)


def fern_scorch():
    image = Image.new("L", (CELL, CELL), 0)
    draw = ImageDraw.Draw(image)
    rng = np.random.default_rng(31)

    def branch(x, y, heading, length, width, depth):
        if depth == 0 or length < 6:
            return
        steps = int(length // 8)
        for _ in range(steps):
            heading += rng.normal(0, 0.35)
            nx, ny = x + math.cos(heading) * 8, y + math.sin(heading) * 8
            draw.line([(x, y), (nx, ny)], fill=255, width=max(1, int(width)))
            x, y = nx, ny
            if rng.random() < 0.28:
                side = rng.choice([-1, 1])
                branch(x, y, heading + side * rng.uniform(0.5, 1.1), length * 0.55, width * 0.6, depth - 1)
            width *= 0.97

    for k in range(5):
        branch(CELL / 2, CELL / 2, k * 2 * math.pi / 5 + rng.normal(0, 0.3), 200, 9, 5)
    lines = np.asarray(image, dtype=np.float32) / 255.0
    halo = blurred(lines, 10)
    y, x = np.mgrid[0:CELL, 0:CELL] - CELL / 2 + 0.5
    inside = np.clip((0.97 - np.hypot(x, y) / (CELL / 2)) / 0.15, 0, 1)
    alpha = np.clip(lines * 0.9 + halo * 0.8, 0, 0.92) * inside
    rgb = flat((0.08, 0.06, 0.05)) + halo[..., None] * np.array([0.18, 0.10, 0.04])
    return cell(rgb, alpha)


def ash_outline():
    mask = body_mask()
    outer = blurred(mask, 10) > 0.15
    inner = blurred(mask, 10) > 0.75
    ring = outer.astype(np.float32) - inner.astype(np.float32)
    speck = fractal(41)
    alpha = blurred(ring, 4) * (0.55 + 0.45 * speck) + blurred(mask, 20) * 0.25
    rgb = flat((0.62, 0.61, 0.58)) * (0.8 + 0.3 * speck[..., None])
    return cell(rgb, alpha)


def bitumen_smear():
    y, x = np.mgrid[0:CELL, 0:CELL] - CELL / 2 + 0.5
    # a long smear dragged toward the top, with runs at its foot
    shape = (x / 120) ** 2 + ((y + 50) / 180) ** 2
    rng = np.random.default_rng(51)
    for _ in range(6):
        cx = rng.uniform(-90, 90)
        shape = np.minimum(shape, ((x - cx) / 18) ** 2 + ((y - rng.uniform(110, 160)) / 45) ** 2)
    edge = 1.0 + (fractal(52) - 0.5) * 0.6
    alpha = np.clip((edge - shape) / 0.15, 0, 1) * 0.95
    gloss = noise(53, 24) ** 3
    rgb = flat((0.03, 0.03, 0.035)) + gloss[..., None] * 0.18
    return cell(rgb, alpha)


def iridescent_puddle():
    y, x = np.mgrid[0:CELL, 0:CELL] - CELL / 2 + 0.5
    radius = np.hypot(x / 1.15, y) / (CELL / 2)
    edge = 0.8 + (fractal(61) - 0.5) * 0.35
    alpha = np.clip((edge - radius) / 0.05, 0, 1) * 0.85
    # thin-film colours where the oil thins toward the rim
    film = fractal(62) * 6.0 + radius * 9.0
    hue = np.dstack([np.sin(film), np.sin(film + 2.1), np.sin(film + 4.2)]) * 0.5 + 0.5
    rim = np.clip((radius / edge - 0.35) / 0.5, 0, 1)[..., None]
    rim = rim * 0.7
    sheen = 0.10 + 0.22 * hue + 0.08 * (1 - hue.mean(axis=2, keepdims=True))
    rgb = flat((0.05, 0.06, 0.06)) * (1 - rim) + sheen * rim
    return cell(rgb, alpha)


def stump_cavity():
    y, x = np.mgrid[0:CELL, 0:CELL] - CELL / 2 + 0.5
    radius = np.hypot(x, y * 1.1) / (CELL / 2)
    edge = 0.85 + (fractal(71) - 0.5) * 0.25
    alpha = np.clip((edge - radius) / 0.08, 0, 1)
    depth = np.clip(1 - radius / edge, 0, 1)
    rgb = flat((0.25, 0.17, 0.10)) * (1 - depth[..., None] * 0.92) * (0.8 + 0.4 * fractal(72)[..., None])
    return cell(rgb, alpha)


def painted(seed, color, strokes):
    """A brushed paint symbol: thick strokes, frayed edges, a few runs downward."""
    image = Image.new("L", (CELL, CELL), 0)
    draw = ImageDraw.Draw(image)
    strokes(draw)
    rng = np.random.default_rng(seed)
    mask = np.asarray(image, dtype=np.float32) / 255.0
    for _ in range(5):
        xs = np.flatnonzero(mask.max(axis=0) > 0.5)
        x = int(rng.choice(xs))
        ys = np.flatnonzero(mask[:, x] > 0.5)
        top = int(ys.max())
        draw.line([(x, top), (x, top + rng.uniform(25, 70))], fill=255, width=5)
    mask = np.asarray(image, dtype=np.float32) / 255.0
    fray = fractal(seed + 1)
    alpha = np.clip((blurred(mask, 2.5) - 0.35 + (fray - 0.5) * 0.5) / 0.25, 0, 1) * 0.9
    rgb = flat(color) * (0.85 + 0.3 * fray[..., None])
    return cell(rgb, alpha)


RED = (0.62, 0.08, 0.05)
WHITE = (0.86, 0.84, 0.78)


def symbol_arrow():
    def strokes(draw):
        draw.line([(90, 256), (400, 256)], fill=255, width=46)
        draw.line([(400, 256), (290, 150)], fill=255, width=46)
        draw.line([(400, 256), (290, 362)], fill=255, width=46)

    return painted(81, WHITE, strokes)


def symbol_danger():
    def strokes(draw):
        draw.ellipse([70, 70, 442, 442], outline=255, width=40)
        draw.line([(150, 150), (362, 362)], fill=255, width=44)
        draw.line([(362, 150), (150, 362)], fill=255, width=44)

    return painted(91, RED, strokes)


def symbol_stash():
    def strokes(draw):
        draw.ellipse([90, 90, 422, 422], outline=255, width=40)
        draw.ellipse([216, 216, 296, 296], fill=255)

    return painted(101, WHITE, strokes)


def symbol_anomaly():
    def strokes(draw):
        draw.line([(70, 330), (170, 170), (256, 330), (342, 170), (442, 330)], fill=255, width=42, joint="curve")

    return painted(111, RED, strokes)


CELLS = [
    pressed_silhouette,
    star_stain,
    fern_scorch,
    ash_outline,
    bitumen_smear,
    iridescent_puddle,
    stump_cavity,
    symbol_arrow,
    symbol_danger,
    symbol_stash,
    symbol_anomaly,
]


def inked(rgba):
    """Gives transparent texels the cell's mean ink colour, so mips fade to it, not to black."""
    alpha = rgba[..., 3:4].astype(np.float32) / 255.0
    ink = (rgba[..., :3] * alpha).sum(axis=(0, 1)) / max(alpha.sum(), 1.0)
    rgba = rgba.copy()
    rgba[..., :3] = np.where(alpha > 0.02, rgba[..., :3], ink.astype(np.uint8))
    return rgba


def atlas():
    sheet = np.zeros((CELL * GRID, CELL * GRID, 4), dtype=np.uint8)
    for index, paint in enumerate(CELLS):
        row, column = divmod(index, GRID)
        sheet[row * CELL : (row + 1) * CELL, column * CELL : (column + 1) * CELL] = inked(paint())
    return Image.fromarray(sheet, "RGBA")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("ktx2", type=Path)
    parser.add_argument("--png", type=Path, required=True, help="where to keep the painted PNG")
    args = parser.parse_args()
    args.png.parent.mkdir(parents=True, exist_ok=True)
    args.ktx2.parent.mkdir(parents=True, exist_ok=True)
    atlas().save(args.png)
    subprocess.run(
        ["ctt", str(args.png), "-o", str(args.ktx2), "--quality", "basic", "--zstd=19"]
        + ctt_arguments("color"),
        check=True,
    )
    print(f"{args.ktx2}: {args.ktx2.stat().st_size / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
