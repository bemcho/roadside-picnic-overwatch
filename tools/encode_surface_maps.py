"""Encode the baked surface sets into the game's KTX2 maps (requires Pillow, numpy and the ctt CLI).

The sets are generated, not photographed: `gt_surface::bake` writes each as float arrays
(`.npy`) with a `<set>.json` giving its tile's width and its height map's span in meters,
from the ignored test `bake_surface_maps`, which bakes the crate's stock sets and then Roadside's own
(`src/surface/sets.rs`: plaster, bitumen, rust). Every set found there becomes three maps in the
layout the shaders already read, each KTX2 with a full mip chain; the PNGs they were
encoded from go to the assets workspace.

    SURFACE_BAKE_DIR=$PWD/target/surface-bake \
        cargo test --profile playtest bake_surface_maps -- --ignored --nocapture
    python3 tools/encode_surface_maps.py target/surface-bake assets/textures/surface \
        --sources ~/Projects/agentic/archive/RoadSide-Picnic/textures/surface

Output maps (tangent y UP the texture, OpenGL, as in prepare_asphalt_textures.py):
  <set>_albedo   sRGB colour
  <set>_normal   RGB tangent normal, from the height at its true slope
  <set>_surface  R ambient occlusion, G roughness, B height (1 at the top), A the set's
                 own channel. All four are data: alpha is not blended.
"""

import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image

from prepare_asphalt_textures import encode_ktx2, normal_from_height, to_srgb

# How ctt encodes each map (compress_glb_textures.ctt_arguments).
ROLES = {"albedo": "color", "normal": "data", "surface": "data"}


def set_maps(source, name):
    """{"albedo", "normal", "surface"} images of the set `name` baked in `source`."""
    meta = json.loads((source / f"{name}.json").read_text())
    kinds = ("albedo", "height", "roughness", "occlusion", "extra")
    baked = {kind: np.load(source / f"{name}_{kind}.npy") for kind in kinds}
    size = baked["height"].shape[0]
    for kind, values in baked.items():
        expected = (size, size, 3) if kind == "albedo" else (size, size)
        if values.shape != expected or size % 4:
            raise ValueError(f"{name}_{kind} is {values.shape}: want {expected}, a multiple of 4 wide")

    # The height map's 1 stands for `height_m`, and a texel is `tile_m / size` wide.
    strength = meta["height_m"] * size / meta["tile_m"]
    normal = normal_from_height(Image.fromarray(baked["height"].astype(np.float32)), strength)
    surface = np.dstack([baked[kind] for kind in ("occlusion", "roughness", "height", "extra")])
    return {
        "albedo": to_srgb(baked["albedo"]),
        "normal": normal,
        "surface": Image.fromarray(np.round(np.clip(surface, 0, 1) * 255).astype(np.uint8)),
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("baked", type=Path, help="the bake's folder (SURFACE_BAKE_DIR)")
    parser.add_argument("output", type=Path, help="folder for the KTX2 maps")
    parser.add_argument("--sources", type=Path, required=True, help="folder for the source PNGs")
    args = parser.parse_args(argv)
    names = sorted(path.stem for path in args.baked.glob("*.json"))
    if not names:
        parser.error(f"no baked sets (<set>.json) in {args.baked}")
    args.output.mkdir(parents=True, exist_ok=True)
    args.sources.mkdir(parents=True, exist_ok=True)

    for name in names:
        for kind, image in set_maps(args.baked, name).items():
            png = args.sources / f"{name}_{kind}.png"
            image.save(png)
            ktx2 = args.output / f"{name}_{kind}.ktx2"
            encode_ktx2(png, ktx2, ROLES[kind])
            print(f"{ktx2}: {image.width}x{image.height}, {ktx2.stat().st_size} bytes")


if __name__ == "__main__":
    main()
