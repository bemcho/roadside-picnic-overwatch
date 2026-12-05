"""Bake the M map's sheet: the painted map carried onto a square sheet of the whole world.

python3 tools/bake_world_map.py [--field target/world-dump/masks/field.bin] [--preview out.png]

`doc/Roadside_map.jpg` paints only 3.2 x 1.7 km of the 3.44 km square playable world. The sheet
(`SHEET_SIZE` in `src/world/map.rs`, 1440 px square at the painted map's 2.4 m per pixel, the world
origin at its middle) keeps the painted image untouched at `PAINTED_AT` and draws the ground above
and below it, and the strips beside it, from the game's own terrain in the paper's ink: contour
lines (every 10 m, a stronger line every 50 m), a faint hill wash, water, the roads, the old railway
and the Perimeter wall carried on to the world's edge, and a ruled border at the edge. Nothing is
drawn inside the painted image's rectangle (its margin stays paper, as the painted map always
showed), so the default view is the painted map exactly. The sheet is baked once; nothing is
measured at load or per frame. Unsurveyed ground is hidden by the fog the game lays over the sheet.

Inputs: the terrain dump's `field.bin` (`cargo test --release dump_masks -- --ignored`, planes
height, water depth and road mask over the 1721 x 1721 grid at 2 m, see `src/world/dump.rs`), the
painted jpg, and the constants in `src/world/map.rs` (parsed here, so the script cannot drift from
the game). Writes `assets/textures/ui/roadside_map_world.png`. Requires Pillow, NumPy and SciPy.
"""

import argparse
import re
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage

ROOT = Path(__file__).resolve().parent.parent
PAINTED = ROOT / "doc" / "Roadside_map.jpg"
MAP_RS = ROOT / "src" / "world" / "map.rs"
OUT = ROOT / "assets" / "textures" / "ui" / "roadside_map_world.png"

DIM = 1721  # the dump's grid, spacing 2 m, origin -1720 m
SPACING = 2.0
HALF = 1720.0
SS = 2  # the ink is drawn at this supersampling, then reduced: thin lines stay smooth

PAPER = np.array([240.5, 237.0, 225.2])  # the painted paper's tone (its margin)
INK = np.array([52.0, 46.0, 42.0])  # the painted line work
WATER = np.array([196.0, 206.0, 208.0])
CONTOUR_STEP = 10.0
INDEX_EVERY = 5
# The painted Perimeter wall's outer edges, in painted-image pixels, and its inner column lines.
WALL = (408, 438)
WALL_COLUMNS = (420, 430)


def const_pair(source, name):
    """A `const NAME: Vec2 = Vec2::new(a, b)` of map.rs."""
    found = re.search(rf"const {name}: Vec2 = Vec2::new\(([\d.]+), ([\d.]+)\)", source)
    return float(found.group(1)), float(found.group(2))


def railway_points(source):
    """The RAILWAY polyline of map.rs in world (x, z): `map(px, py)` rows and Vec2 end points."""
    body = source[source.index("pub(crate) const RAILWAY") :]
    body = body[: body.index("];")]
    center = const_pair(source, "CENTER")
    scale = float(re.search(r"METERS_PER_PIXEL: f32 = ([\d.]+)", source).group(1))
    points = []
    for line in body.splitlines():
        mapped = re.search(r"map\(([\d.]+), ([\d.]+)\)", line)
        plain = re.search(r"Vec2::new\((-?[\d.]+), (-?[\d.]+)\)", line)
        if mapped:
            px, py = float(mapped.group(1)), float(mapped.group(2))
            points.append(((center[0] - px) * scale, (center[1] - py) * scale))
        elif plain:
            points.append((float(plain.group(1)), float(plain.group(2))))
    return points


def load_field(path):
    planes = np.fromfile(path, dtype="<f4").reshape(3, DIM, DIM)  # [plane][z][x]
    return planes[0], planes[1], planes[2]


def sample(plane, x, z, order=1):
    """The plane at world (x, z) arrays, bilinear."""
    rows = (z + HALF) / SPACING
    cols = (x + HALF) / SPACING
    return ndimage.map_coordinates(plane, [rows, cols], order=order, mode="nearest")


def hill_wash(height, x, z):
    """Faint shading from the north-west: darker on slopes facing away, none on level ground."""
    smooth = ndimage.gaussian_filter(height, 2.0)
    d_z, d_x = np.gradient(smooth, SPACING)
    shade = (d_x * 0.7 - d_z * 0.7) / np.sqrt(1.0 + d_x**2 + d_z**2)
    wash = np.clip(sample(shade, x, z) * 0.9, 0.0, 0.5)
    return wash


def contour_ink(height, x, z, size):
    """Contour lines: 1 on the index lines, 0.55 on the others, 0 elsewhere."""
    level = np.floor(sample(ndimage.gaussian_filter(height, 3.0), x, z) / CONTOUR_STEP)
    edge = np.zeros(size, dtype=bool)
    edge[:, :-1] |= level[:, :-1] != level[:, 1:]
    edge[:-1, :] |= level[:-1, :] != level[1:, :]
    strong = edge & (np.maximum(level, np.roll(level, -1, axis=1)) % INDEX_EVERY == 0)
    return np.where(strong, 1.0, np.where(edge, 0.55, 0.0))


def metres_per_pixel(source):
    return float(re.search(r"METERS_PER_PIXEL: f32 = ([\d.]+)", source).group(1))


def grid(size, source):
    """World (x, z) of each pixel centre of a `size`-square supersampled sheet; north is up."""
    px = (np.arange(size) + 0.5) / SS
    xs = (size / SS / 2 - px) * metres_per_pixel(source)
    return np.meshgrid(xs, xs)  # x along the columns, z down the rows


def line(canvas, a, b, value=1.0, width=1.0):
    """Ink a line between two points in supersampled pixels, by sampling along it."""
    steps = int(np.hypot(b[0] - a[0], b[1] - a[1]) * 2) + 2
    radius = max(width * SS / 2.0, 0.5)
    reach = int(np.ceil(radius))
    height, wide = canvas.shape
    for t in np.linspace(0.0, 1.0, steps):
        cx, cy = a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t
        for dy in range(-reach, reach + 1):
            for dx in range(-reach, reach + 1):
                x, y = int(cx) + dx, int(cy) + dy
                if 0 <= x < wide and 0 <= y < height and dx * dx + dy * dy <= radius * radius:
                    canvas[y, x] = max(canvas[y, x], value)


def world_to_ss(at, size, source):
    scale = metres_per_pixel(source)
    return (size / 2 - at[0] / scale * SS, size / 2 - at[1] / scale * SS)


def drawn_ink(height, water, roads, painted_at, source):
    sheet = int(const_pair(source, "SHEET_SIZE")[0])
    size = sheet * SS
    x, z = grid(size, source)
    ink = np.zeros((size, size))
    ink = np.maximum(ink, contour_ink(height, x, z, (size, size)) * 0.55)
    wet = sample(water, x, z) > 0.15
    roaded = sample(roads, x, z) > 0.4
    ink = np.where(roaded, 0.85, ink)
    layer = np.zeros((size, size))
    # The Perimeter wall: the painted bar's edges and column lines carried to the world's edge.
    for column in WALL:
        px = (painted_at[0] + column) * SS
        line(layer, (px, 0), (px, size), 0.9, 1.4)
    for column in WALL_COLUMNS:
        px = (painted_at[0] + column) * SS
        line(layer, (px, 0), (px, size), 0.5, 0.8)
    left, right = (painted_at[0] + WALL[0]) * SS, (painted_at[0] + WALL[1]) * SS
    for y in range(0, size, 7 * SS):
        line(layer, (left, y), (right, y + 4 * SS), 0.45, 0.8)
    # The old railway: a double line.
    points = [world_to_ss(p, size, source) for p in railway_points(source)]
    for a, b in zip(points, points[1:]):
        for offset in (-4 * SS / 2, 4 * SS / 2):
            line(layer, (a[0] + offset, a[1]), (b[0] + offset, b[1]), 0.8, 1.2)
    # The world's edge: a ruled border, as the painted map has.
    for inset, weight in ((3, 1.6), (7, 0.8)):
        a, b = inset * SS, size - inset * SS
        for p, q in (((a, a), (b, a)), ((b, a), (b, b)), ((b, b), (a, b)), ((a, b), (a, a))):
            line(layer, p, q, 0.9, weight)
    ink = np.maximum(ink, layer)
    wash = hill_wash(height, x, z)
    return ink, wet, wash, size


def reduce(array):
    """Average SS x SS blocks."""
    size = array.shape[0] // SS
    return array.reshape(size, SS, size, SS).mean(axis=(1, 3))


def compose(height, water, roads, source):
    painted = np.asarray(Image.open(PAINTED).convert("RGB"))
    painted_at = tuple(int(v) for v in const_pair(source, "PAINTED_AT"))
    ink, wet, wash, size = drawn_ink(height, water, roads, painted_at, source)
    ink, wet, wash = reduce(ink), reduce(wet.astype(float)), reduce(wash)
    sheet = size // SS
    rng = np.random.default_rng(2412)
    grain = ndimage.gaussian_filter(rng.normal(0.0, 1.0, (sheet, sheet)), 0.8) * 2.2
    rgb = PAPER[None, None, :] + grain[..., None]
    rgb = rgb * (1.0 - 0.10 * wash[..., None])  # the hill wash, a faint grey
    rgb = rgb * (1.0 - wet[..., None]) + WATER[None, None, :] * wet[..., None]
    rgb = rgb * (1.0 - ink[..., None]) + INK[None, None, :] * ink[..., None]
    out = np.clip(rgb, 0, 255).astype(np.uint8)
    x0, y0 = painted_at
    h, w = painted.shape[:2]
    out[y0 : y0 + h, x0 : x0 + w] = painted  # the painted map, untouched
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--field", default=str(ROOT / "target" / "world-dump" / "masks" / "field.bin"))
    parser.add_argument("--preview")
    args = parser.parse_args()
    source = MAP_RS.read_text()
    center, painted_at, sheet = (const_pair(source, n) for n in ("CENTER", "PAINTED_AT", "SHEET_SIZE"))
    assert (center[0] + painted_at[0], center[1] + painted_at[1]) == (sheet[0] / 2, sheet[1] / 2), (
        "the world origin must lie at the sheet's middle"
    )
    height, water, roads = load_field(args.field)
    out = compose(height, water, roads, source)
    Image.fromarray(out).save(OUT, optimize=True)
    print(f"wrote {OUT} {out.shape[1]}x{out.shape[0]}")
    painted = np.asarray(Image.open(PAINTED).convert("RGB"))
    x0, y0 = (int(v) for v in const_pair(source, "PAINTED_AT"))
    same = np.array_equal(out[y0 : y0 + painted.shape[0], x0 : x0 + painted.shape[1]], painted)
    assert same, "the painted image must lie untouched on the sheet"
    print("painted image untouched on the sheet: ok")
    if args.preview:
        Image.fromarray(out).resize((720, 720), Image.LANCZOS).save(args.preview)


if __name__ == "__main__":
    main()
