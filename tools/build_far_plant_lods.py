"""Budget and build every plant's far LOD (`assets/models/plants/low/`) from its in-game size.

The far mesh takes over from the textured near model at `NEAR` (30 m) and shows out to `FAR`, so it
is largest on screen at `NEAR`; its triangle budget follows the pixels it covers there on the
1280x720 reference view, with Bevy's default 45-degree vertical field of view:

    mean_area = scale^2 * (x*y + y*z + z*x) / 2       box area seen from an average direction
                                                      (Cauchy: a quarter of its surface area)
    pixels    = mean_area * (focal_px / NEAR)^2,      focal_px = 360 / tan(22.5 deg) = 869 px
    triangles = max(FLOOR, round(pixels * TRIANGLES_PER_PIXEL))

`scale` is the largest the game grows the species: the top of its kind's range in
`Kind::size_and_roots` (`src/world/plants.rs`), or `THICKET_BUSH` for the kinds the crawl hole's
thicket grows. x, y, z are the bounds of the near model (`medium/<name>.glb`, the far mesh's
source). Both are read from the sources, so the budgets follow any change to the sizes or models.

Collapse decimation loses a weed's or bush's silhouette by deleting whole blades, stems and twigs,
so the loss shows at 66 m as much as at 30 m. Measured as the soft IoU of each far LOD's silhouette
against its near model's at their in-game pixel size (2026-12-01), every species still gained
from 600 to 2,000 triangles, and the small weeds lost visibly below 600 (dry grass 0.55 -> 0.36 at
300). So the floor is 600, the most the old flat budgets (400 or 600) gave: no species loses, and
the six weeds that had 400 gain. Above it, one triangle per 8 bounding-box pixels lets the bushes
grow with their size: dog rose 638 up to wormwood 977 (IoU at 30 m: bramble 0.70 -> 0.78, elder
0.72 -> 0.77, juniper 0.81 -> 0.89).

Two bushes lose their outline faster than their size predicts, so `DENSER` raises their
triangles per pixel (shrub 2x, thornbush 3x). Their meshes are cut into small UV islands, which collapse removes whole: the
shrub's leaf shell turns holey, and the thornbush's bare twigs go first. Their IoU against the
near model (textured renders at 30 m / 66 m, 25 degrees up, three azimuths, 2026-12-01): shrub
0.66 / 0.67 at 729 -> 0.78 / 0.79 at 1,457, thornbush 0.39 / 0.48 at 727 -> 0.50 / 0.60 at 1,455 (2x) -> 0.60 / 0.70 at 2,182 (3x),
where it nears its plateau (0.62 / 0.72 at 4x).
For scale, the thornbush scores only 0.62 / 0.75 against itself turned by 6 degrees. Neither
keeping thin parts (weighted or thickened before collapsing), welding the UV seams first, nor
crossed alpha cards baked from the near model beat plain collapse at the same budget. The 15
species total about 12,900 triangles (7,800 under the old flat budgets).

    python3 tools/build_far_plant_lods.py --dry-run          # print the budgets only
    python3 tools/build_far_plant_lods.py                    # rebuild all 15 far LODs
    python3 tools/build_far_plant_lods.py shrub thornbush    # rebuild some

Each build runs `tools/build_far_lod.py` in headless Blender (`$BLENDER`, else `blender` on PATH),
then `tools/compress_glb_textures.py` as the pipeline's last step (a no-op on these image-free files).
"""

import argparse
import json
import math
import os
import re
import struct
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PLANTS_RS = ROOT / "src/world/plants.rs"
ASSETS_RS = ROOT / "src/assets/mod.rs"
PLANTS = ROOT / "assets/models/plants"

VIEW_HEIGHT_PX = 720
FOV_Y = math.pi / 4
TRIANGLES_PER_PIXEL = 1 / 8
FLOOR = 600
# Species whose outline decimation erodes fastest, with their triangles-per-pixel multiplier.
DENSER = {"shrub": 2, "thornbush": 3}


def rust_const(source, name):
    match = re.search(rf"const {name}: [^=]+= ([^;]+);", source)
    if not match:
        raise ValueError(f"no const {name}")
    return [float(number) for number in re.findall(r"[\d.]+", match.group(1))]


def plant_scales(plants_rs, assets_rs):
    """Each species' largest in-game scale, by model name, read from the Rust sources."""
    plants, assets = plants_rs.read_text(), assets_rs.read_text()
    sizes = {
        kind: float(big)
        for kind, big in re.findall(r"Self::(\w+) => \([\d.]+, ([\d.]+), [\d.]+\)", plants)
    }
    tables = dict(re.findall(r"Self::(\w+) => &assets::(\w+)", plants))
    thicket = re.search(r"fn thicket_bush.*?matches!\(self, ([^)]*)\)", plants, re.DOTALL)
    thicket_kinds = set(re.findall(r"Self::(\w+)", thicket.group(1))) if thicket else set()
    thicket_scale = max(rust_const(plants, "THICKET_BUSH"))
    if not sizes or set(sizes) != set(tables) or not thicket_kinds <= set(sizes):
        raise ValueError(f"cannot match plant kinds in {plants_rs}: {sizes} {tables} {thicket_kinds}")

    scales = {}
    for kind, table in tables.items():
        body = re.search(rf"pub const {table}: \[PlantModel; \d+\] = \[(.*?)\];", assets, re.DOTALL)
        if not body:
            raise ValueError(f"no table {table} in {assets_rs}")
        scale = max(sizes[kind], thicket_scale) if kind in thicket_kinds else sizes[kind]
        for name in re.findall(r'plant!\("(\w+)"', body.group(1)):
            scales[name] = scale
    return scales


def bounds(glb):
    """The x, y, z extent of a single-primitive GLB, from its POSITION accessor's min and max."""
    data = glb.read_bytes()
    length, _ = struct.unpack_from("<II", data, 12)
    gltf = json.loads(data[20 : 20 + length])
    position = gltf["accessors"][gltf["meshes"][0]["primitives"][0]["attributes"]["POSITION"]]
    return [high - low for low, high in zip(position["min"], position["max"])]


def budget(scale, extent, near, denser=1):
    """Far-LOD triangles for a model of `extent` (meters) grown to `scale`, handed over at `near`."""
    x, y, z = (scale * side for side in extent)
    mean_area = (x * y + y * z + z * x) / 2
    focal_px = VIEW_HEIGHT_PX / 2 / math.tan(FOV_Y / 2)
    pixels = mean_area * (focal_px / near) ** 2
    return max(FLOOR, round(pixels * TRIANGLES_PER_PIXEL * denser))


def budgets():
    """Every species' (scale, far-LOD triangles), by model name."""
    near = rust_const(PLANTS_RS.read_text(), "NEAR")[0]
    return {
        name: (
            scale,
            budget(scale, bounds(PLANTS / "medium" / f"{name}.glb"), near, DENSER.get(name, 1)),
        )
        for name, scale in plant_scales(PLANTS_RS, ASSETS_RS).items()
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("names", nargs="*", help="species to rebuild (default: all)")
    parser.add_argument("--dry-run", action="store_true", help="print the budgets, build nothing")
    args = parser.parse_args()
    sys.stdout.reconfigure(line_buffering=True)  # keep our lines in order with the children's

    table = budgets()
    unknown = set(args.names) - set(table)
    if unknown:
        parser.error(f"unknown species {sorted(unknown)}; known: {sorted(table)}")
    names = args.names or sorted(table)
    for name in names:
        scale, triangles = table[name]
        print(f"{name:10} scale {scale:4.2f}  {triangles:4d} triangles")
    print(f"total {sum(table[name][1] for name in names)} triangles")
    if args.dry_run:
        return

    blender = os.environ.get("BLENDER", "blender")
    targets = []
    for name in names:
        target = PLANTS / "low" / f"{name}.glb"
        command = [blender, "-b", "--factory-startup", "--python-exit-code", "1"]
        command += ["-P", str(ROOT / "tools/build_far_lod.py"), "--"]
        command += [str(PLANTS / "medium" / f"{name}.glb"), str(target), "--triangles", str(table[name][1])]
        result = subprocess.run(command, capture_output=True, text=True)
        if result.returncode:
            sys.exit(f"{name}: Blender failed\n{result.stdout}\n{result.stderr}")
        print(*(line for line in result.stdout.splitlines() if line.endswith(" triangles")))
        targets.append(str(target))
    subprocess.run([sys.executable, str(ROOT / "tools/compress_glb_textures.py"), *targets], check=True)


if __name__ == "__main__":
    main()
