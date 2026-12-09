"""Bake the yard helipad's textures: poured concrete from the baked `concrete` set, with worn painted markings.

python3 tools/bake_helipad.py ~/Projects/agentic/archive/RoadSide-Picnic/textures/surface assets/textures/helipad

Reads the `concrete` set's source PNGs (`concrete_{albedo,normal,surface}.png`, 4 m to a tile at
2 mm a texel, from `tools/encode_surface_maps.py`), filters one tile down to the pad's texel
(PAD_SIDE over SIZE: about 13 mm) in linear light, tiles it across one SIZE x SIZE image and
paints the pad's markings on it: a white border, a yellow touchdown ring and a white H, chipped
by seeded wear. Writes `pad_{albedo,normal,surface}.png` (the surface map packs AO, roughness and
metallic): the concrete's AO and roughness, no metal, paint matte and not metallic, and the
normals the concrete's. `world/rescue.rs` lays the pad from them, one texture across its whole
square. The concrete's crack field is left out: at this texel a tile's cracks would only show
as a 4 m grid. Requires Pillow and NumPy.
"""

import argparse
from pathlib import Path

import numpy as np
from PIL import Image

PAD_SIDE = 26.0  # meters: `PAD_SIDE` in src/world/rescue.rs
SIZE = 2048
TILE_M = 4.0  # the concrete set's tile (`CONCRETE.tile_m`, src/surface/bake/sets.rs)
SEED = 0x4E11
# Markings in fractions of the pad's side, from its centre.
BORDER = (0.47, 0.49)  # inner and outer edge of the border stripe
RING = (0.33, 0.37)
H_HEIGHT, H_WIDTH, H_STROKE = 0.30, 0.20, 0.055
WHITE = np.array([0.86, 0.86, 0.82])
YELLOW = np.array([0.88, 0.70, 0.12])
PAINT_ROUGHNESS, PAINT_METALLIC = 0.62, 0.0
# Share of the paint worn through to the concrete, and the wear's grain in pixels (about 0.15 m).
WEAR, GRAIN = 0.18, 12


def tile_px(size):
    """Pixels one concrete tile covers on a pad image `size` wide."""
    return round(size * TILE_M / PAD_SIDE)


def srgb_to_linear(values):
    return np.where(values <= 0.04045, values / 12.92, ((values + 0.055) / 1.055) ** 2.4)


def linear_to_srgb(values):
    return np.where(values <= 0.0031308, values * 12.92, 1.055 * np.maximum(values, 0.0) ** (1 / 2.4) - 0.055)


def reduced(channels, side):
    """`channels` (rows, columns, n) filtered down to side x side with a box, channel by channel."""
    return np.dstack([
        np.asarray(
            Image.fromarray(channels[..., i].astype(np.float32)).resize(
                (side, side), Image.Resampling.BOX
            ),
            dtype=np.float32,
        )
        for i in range(channels.shape[2])
    ])


def read(path, mode="RGB"):
    with Image.open(path) as image:
        return np.asarray(image.convert(mode), dtype=np.float32) / 255.0


def tiled(tile, size):
    """One tile repeated over a size x size image, from the corner."""
    reps = -(-size // tile.shape[0])
    return np.tile(tile, (reps, reps, 1))[:size, :size]


def concrete_albedo(source, size):
    """The concrete's colour at the pad's texel, averaged in linear light, sRGB again."""
    linear = srgb_to_linear(read(source / "concrete_albedo.png"))
    return linear_to_srgb(tiled(reduced(linear, tile_px(size)), size))


def concrete_normal(source, size):
    """The tangent normals averaged over each pad texel, renormalized (0 to 1 encoded)."""
    vectors = read(source / "concrete_normal.png") * 2.0 - 1.0
    mean = tiled(reduced(vectors, tile_px(size)), size)
    mean /= np.maximum(np.linalg.norm(mean, axis=2, keepdims=True), 1.0e-6)
    return mean * 0.5 + 0.5


def concrete_surface(source, size):
    """AO and roughness of the concrete, and no metal: the pad's material reads R, G and B."""
    maps = read(source / "concrete_surface.png", "RGBA")
    tile = reduced(maps[..., :2], tile_px(size))
    surface = tiled(tile, size)
    return np.dstack([surface, np.zeros(surface.shape[:2], dtype=np.float32)])


def markings(size=SIZE):
    """Coverage of each marking (0 to 1, antialiased): white and yellow."""
    centers = (np.arange(size) + 0.5) / size - 0.5
    x, y = np.meshgrid(centers, centers)
    px = 1.0 / size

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


def wear(size=SIZE):
    """Where the paint holds (1) or is chipped through (0): blotchy, seeded noise."""
    grain = max(1, GRAIN * size // SIZE)
    rng = np.random.default_rng(SEED)
    coarse = rng.random((size // grain + 2, size // grain + 2))
    noise = np.asarray(Image.fromarray((coarse * 255).astype(np.uint8)).resize(
        (size + 2 * grain, size + 2 * grain), Image.Resampling.BICUBIC), dtype=np.float32)[grain:-grain, grain:-grain]
    noise = noise / 255.0 * 0.7 + rng.random((size, size)) * 0.3
    return np.clip((noise - WEAR) / 0.08, 0.0, 1.0)


def bake(source, output, size=SIZE):
    albedo = concrete_albedo(source, size)
    normal = concrete_normal(source, size)
    surface = concrete_surface(source, size)
    white, yellow = markings(size)
    held = wear(size)
    # The paint takes on the concrete's grime: darker where the concrete is dark.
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
    parser.add_argument("source", type=Path, help="the folder holding the concrete set's source PNGs")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    bake(args.source, args.output)
