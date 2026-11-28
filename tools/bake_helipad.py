"""Bake the yard helipad's textures: the hangar's steel floor plates, tiled, with worn painted markings.

python3 tools/bake_helipad.py assets/textures/hangar assets/textures/helipad

Reads the hangar floor's tiling maps (`floor_{albedo,normal,surface}.png`, from
`tools/prepare_hangar_floor.py`), tiles them TILES x TILES across one square image and paints the
pad's markings on it: a white border, a yellow touchdown ring and a white H, chipped by seeded wear.
Writes `pad_{albedo,normal,surface}.png` (the surface map packs AO, roughness and metallic like the
floor's): paint is matte and not metallic, and the normals stay the plates'. `world/rescue.rs` lays
the pad from them, one texture across its whole square. Requires Pillow and NumPy.
"""

import argparse
from pathlib import Path

import numpy as np
from PIL import Image

TILES = 8
SIZE = 1024
SEED = 0x4E11
# Markings in fractions of the pad's side, from its centre.
BORDER = (0.47, 0.49)  # inner and outer edge of the border stripe
RING = (0.33, 0.37)
H_HEIGHT, H_WIDTH, H_STROKE = 0.30, 0.20, 0.055
WHITE = np.array([0.86, 0.86, 0.82])
YELLOW = np.array([0.88, 0.70, 0.12])
PAINT_ROUGHNESS, PAINT_METALLIC = 0.62, 0.0
# Share of the paint worn through to the steel, and the wear's grain in pixels.
WEAR, GRAIN = 0.18, 6


def tiled(path, mode):
    with Image.open(path) as image:
        tile = np.asarray(image.convert(mode), dtype=np.float32) / 255.0
    return np.tile(tile, (TILES, TILES, 1))


def markings():
    """Coverage of each marking (0 to 1, antialiased): white and yellow."""
    centers = (np.arange(SIZE) + 0.5) / SIZE - 0.5
    x, y = np.meshgrid(centers, centers)
    px = 1.0 / SIZE

    def band(distance, inner, outer):
        return np.clip(np.minimum(distance - inner, outer - distance) / px + 0.5, 0.0, 1.0)

    def inside(distance, edge):
        return np.clip((edge - distance) / px + 0.5, 0.0, 1.0)

    square = np.maximum(abs(x), abs(y))
    border = band(square, *BORDER)
    ring = band(np.hypot(x, y), *RING)
    legs = inside(abs(abs(x) - (H_WIDTH - H_STROKE) / 2), H_STROKE / 2) * inside(abs(y), H_HEIGHT / 2)
    bar = inside(abs(x), H_WIDTH / 2) * inside(abs(y), H_STROKE / 2)
    white = np.maximum(border, np.maximum(legs, bar))
    return white, ring


def wear():
    """Where the paint holds (1) or is chipped through (0): blotchy, seeded noise."""
    rng = np.random.default_rng(SEED)
    coarse = rng.random((SIZE // GRAIN + 2, SIZE // GRAIN + 2))
    noise = np.asarray(Image.fromarray((coarse * 255).astype(np.uint8)).resize(
        (SIZE + 2 * GRAIN, SIZE + 2 * GRAIN), Image.Resampling.BICUBIC), dtype=np.float32)[GRAIN:-GRAIN, GRAIN:-GRAIN]
    noise = noise / 255.0 * 0.7 + rng.random((SIZE, SIZE)) * 0.3
    return np.clip((noise - WEAR) / 0.08, 0.0, 1.0)


def bake(floor, output):
    albedo = tiled(floor / "floor_albedo.png", "RGB")
    normal = tiled(floor / "floor_normal.png", "RGB")
    surface = tiled(floor / "floor_surface.png", "RGB")
    white, yellow = markings()
    held = wear()
    # The paint takes on the plates' grime: darker where the steel is dark.
    grime = (albedo.mean(axis=2, keepdims=True) / albedo.mean()) ** 0.5
    for coverage, color in ((white, WHITE), (yellow, YELLOW)):
        paint = (coverage * held)[..., None]
        albedo = albedo * (1.0 - paint) + np.clip(color * grime, 0.0, 1.0) * paint
        surface[..., 1:] = surface[..., 1:] * (1.0 - paint) + np.array([PAINT_ROUGHNESS, PAINT_METALLIC]) * paint
    output.mkdir(parents=True, exist_ok=True)
    for name, image in (("albedo", albedo), ("normal", normal), ("surface", surface)):
        path = output / f"pad_{name}.png"
        Image.fromarray((np.clip(image, 0.0, 1.0) * 255 + 0.5).astype(np.uint8)).save(path, optimize=True)
        print(path)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("floor", type=Path, help="the folder holding the hangar floor maps")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    bake(args.floor, args.output)
