#!/usr/bin/env python3
"""Draw the anomaly scatter over the Zone for review.

Reads the world dump (`cargo test --release dump_ -- --ignored`) and the
scatter bake (`cargo test --release bake_scatter -- --ignored`), both in
target/world-dump/ or $WORLD_DUMP_DIR, and writes one PNG: hillshaded ground,
water and wet ground, site footprints, the marked routes, the railway and
the pylon line, the hand-placed rows (grey rings) and the appended rows
(coloured by kind, numbered; lightning pairs joined). With --artifacts it
also draws the artifacts (`cargo test --release bake_artifacts -- --ignored`,
artifacts.json): diamonds by tier, a tick to the anomaly each was born of,
and writes artifacts_overlay.png instead.

    python3 tools/plot_scatter_overlay.py [--dump DIR] [--out FILE] [--scale M_PER_PX] [--artifacts]

x runs to the right, z down the image (the dump's row order); the Perimeter
wall is the right edge.
"""
import argparse
import json
import os
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

KIND_COLOURS = {
    "MosquitoBald": (230, 40, 40),
    "MeatGrinder": (200, 0, 200),
    "WitchsJelly": (40, 200, 60),
    "MerryGhost": (0, 210, 230),
    "Lightning": (255, 235, 0),
    "HeatPatch": (255, 140, 0),
    "BurningFluff": (255, 120, 200),
    "SilverCobweb": (255, 255, 255),
    "Shadow": (120, 120, 120),
    "CrawlingShimmer": (80, 120, 255),
}
TIER_COLOURS = {
    "Common": (255, 255, 255),
    "Uncommon": (0, 230, 255),
    "Rare": (255, 0, 255),
}
ROUTE_COLOURS = {
    "marked_road": (255, 255, 255),
    "chapter_four": (255, 220, 120),
    "quarry_ramp": (255, 220, 120),
    "crater_ramp": (255, 220, 120),
}


def load_planes(path, meta, names):
    n = meta["dim_x"] * meta["dim_z"]
    data = np.fromfile(path, dtype="<f4")
    planes = data.reshape(len(names), meta["dim_z"], meta["dim_x"])
    assert planes[0].size == n
    return dict(zip(names, planes))


def hillshade(height, spacing):
    dz, dx = np.gradient(height, spacing)
    light = np.array([-1.0, -1.0, 1.5])
    light /= np.linalg.norm(light)
    normal = np.dstack([-dx, -dz, np.ones_like(height)])
    normal /= np.linalg.norm(normal, axis=2, keepdims=True)
    return np.clip(normal @ light, 0.0, 1.0)


def main():
    default_dump = os.environ.get("WORLD_DUMP_DIR", "target/world-dump")
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--dump", default=default_dump, type=Path)
    parser.add_argument("--out", default=None, type=Path)
    parser.add_argument("--scale", default=1.0, type=float, help="meters per pixel")
    parser.add_argument("--artifacts", action="store_true", help="draw artifacts.json too")
    args = parser.parse_args()
    dump = args.dump
    name = "artifacts_overlay.png" if args.artifacts else "scatter_overlay.png"
    out = args.out or dump / name

    meta = json.loads((dump / "masks" / "meta.json").read_text())
    field = load_planes(dump / "masks" / "field.bin", meta, meta["field_planes"])
    wet = load_planes(dump / "masks" / "wetlands.bin", meta, meta["wetland_planes"])
    scatter = json.loads((dump / "scatter.json").read_text())
    alignments = json.loads((dump / "alignments.json").read_text())

    spacing, ox, oz = meta["spacing"], meta["origin_x"], meta["origin_z"]
    min_x, min_z, max_x, max_z = scatter["window"]
    max_x += 40.0  # show the wall
    i0, i1 = int((min_x - ox) / spacing), int((max_x - ox) / spacing)
    j0, j1 = int((min_z - oz) / spacing), int((max_z - oz) / spacing)
    shade = hillshade(field["height"], spacing)[j0:j1, i0:i1]
    water = field["water_depth"][j0:j1, i0:i1] > 0.0
    wetness = np.clip(wet["wetness"][j0:j1, i0:i1], 0.0, 1.0)

    grey = (60 + 140 * shade)[..., None] * np.ones(3)
    wet_tint = np.array([60.0, 110.0, 140.0])
    rgb = grey * (1 - 0.6 * wetness[..., None]) + wet_tint * 0.6 * wetness[..., None]
    rgb[water] = (30, 60, 120)
    image = Image.fromarray(rgb.astype(np.uint8))
    zoom = spacing / args.scale
    image = image.resize((int(image.width * zoom), int(image.height * zoom)), Image.BILINEAR)
    draw = ImageDraw.Draw(image)

    def px(x, z):
        return ((x - min_x) / args.scale, (z - min_z) / args.scale)

    def ring(x, z, radius, outline, width=1, fill=None):
        r = max(radius / args.scale, 3.0)
        cx, cy = px(x, z)
        draw.ellipse((cx - r, cy - r, cx + r, cy + r), outline=outline, width=width, fill=fill)

    for x, z, radius in scatter["sites"]:
        ring(x, z, radius, (190, 160, 90))
        ring(x, z, radius + 3.0, (120, 100, 60))
    draw.line([px(*p) for p in alignments["railway"]["points"]], fill=(150, 90, 60), width=3)
    pylons = alignments["pylons"]
    draw.line([px(*pylons["wall"]), px(*pylons["substation"])], fill=(170, 170, 200), width=1)
    for name, points in scatter["routes"].items():
        draw.line([px(*p) for p in points], fill=ROUTE_COLOURS.get(name, (255, 255, 255)), width=2)

    def footprint(row, outline, width=1, fill=None):
        # The row's own outline (world points), or a ring where it is too
        # small to read or the dump predates outlines.
        points = row.get("outline")
        if points and row["extent"] / args.scale >= 3.0:
            draw.polygon([px(*p) for p in points], outline=outline, width=width, fill=fill)
        else:
            ring(row["x"], row["z"], row["radius"], outline, width, fill)

    rows = scatter["rows"]
    by_index = {row["index"]: row for row in rows}
    for row in rows:
        if row["batch"] == 0:
            footprint(row, (200, 200, 200))
    for row in rows:
        if row["batch"] == 0:
            continue
        colour = KIND_COLOURS.get(row["kind"], (255, 255, 255))
        partner = row["partner"]
        if partner is not None and partner > row["index"]:
            other = by_index[partner]
            draw.line([px(row["x"], row["z"]), px(other["x"], other["z"])], fill=colour, width=2)
        footprint(row, (0, 0, 0), width=1, fill=colour)
        cx, cy = px(row["x"], row["z"])
        draw.text((cx + 6, cy - 6), str(row["index"]), fill=(255, 255, 255), stroke_width=2,
                  stroke_fill=(0, 0, 0))

    artifacts = []
    if args.artifacts:
        artifacts = json.loads((dump / "artifacts.json").read_text())["artifacts"]
        for artifact in artifacts:
            cx, cy = px(artifact["x"], artifact["z"])
            source = by_index.get(artifact["from"])
            if source is not None:
                draw.line([(cx, cy), px(source["x"], source["z"])], fill=(0, 0, 0), width=1)
            r = 4
            colour = TIER_COLOURS.get(artifact["tier"], (255, 255, 255))
            draw.polygon([(cx, cy - r), (cx + r, cy), (cx, cy + r), (cx - r, cy)],
                         fill=colour, outline=(0, 0, 0))
            if artifact.get("sited"):
                # Lying by a site, building, wreck or stash: ringed.
                draw.ellipse((cx - 9, cy - 9, cx + 9, cy + 9), outline=(255, 140, 0), width=2)
            elif artifact["from"] is None:
                draw.text((cx + 6, cy - 6), artifact["kind"], fill=colour, stroke_width=2,
                          stroke_fill=(0, 0, 0))

    legend = [(kind, colour) for kind, colour in KIND_COLOURS.items()
              if any(r["kind"] == kind and r["batch"] == 1 for r in rows)]
    y = 8
    for kind, colour in legend:
        draw.rectangle((8, y, 20, y + 12), fill=colour, outline=(0, 0, 0))
        draw.text((26, y), kind, fill=(255, 255, 255), stroke_width=2, stroke_fill=(0, 0, 0))
        y += 16
    notes = ["grey rings: rows 0-40", "white: marked road", "amber: Chapter 4",
             "brown: railway", "violet: pylon line", "tan: site + 3 m corridor",
             f"{args.scale:g} m/px, x right, z down"]
    if artifacts:
        notes += [f"diamonds: {len(artifacts)} artifacts",
                  "white common, cyan uncommon, magenta rare", "named: loose", "orange ring: by a leftover"]
    for note in notes:
        draw.text((8, y), note, fill=(255, 255, 255), stroke_width=2, stroke_fill=(0, 0, 0))
        y += 14
    image.save(out)
    print(f"wrote {out} ({image.width}x{image.height}, {len(rows)} rows)")


if __name__ == "__main__":
    main()
