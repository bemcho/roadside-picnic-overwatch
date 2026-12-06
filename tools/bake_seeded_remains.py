#!/usr/bin/env python3
"""Bake immutable anomaly hints from a current world dump and collider sweep.

Usage: python3 tools/bake_seeded_remains.py DUMP_DIR COLLIDERS.csv
        [--output FILE]

From the repository root, in an exclusively owned build checkout:
    export WORLD_DUMP_DIR="$PWD/target/world-dump"
    mkdir -p "$WORLD_DUMP_DIR"
    export CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_BUILD_DIR="$PWD/target"
    cargo test --release dump_ -- --ignored
    cargo run --profile playtest -- --dump-colliders "$WORLD_DUMP_DIR/colliders.csv"
    python3 tools/bake_seeded_remains.py "$WORLD_DUMP_DIR" "$WORLD_DUMP_DIR/colliders.csv"

Use that checkout's private Cargo target/build directories (or the project's
serialized build queue). The dump and the sweep must name the same revision
(the game writes it from `git rev-parse HEAD` in its working directory): a
sweep of another revision is refused. Bake from a clean checkout: a dirty one is
named `SHA-dirty`, so a new untracked file between the dump and the sweep refuses
them, and two different dirty states share one name. The anomaly digest is FNV-1a over the canonical
CSV data rows, including one LF per row, excluding header and comments.
Uses numpy for the dumped terrain planes (no game/build needed).
"""
import argparse
import collections
import csv
import json
import math
from pathlib import Path

import numpy as np

RECIPES = {
    "mosquito_bald": ("FlattenedBird", "PartialSkeleton"),
    "meat_grinder": ("CandleFigure",) * 6,
    "witchs_jelly": ("BootSoftened", "LeadCanister"),
    "burning_fluff": ("RubberSuit", "MetalScrap"),
    "silver_cobweb": ("AmpouleBundle", "CeramicContainer"),
    "merry_ghost": ("PapersAndBoards", "GasMaskCracked"),
    "shadow": ("BootPair",),
    "lightning": ("FernScorch", "BootPair"),
    "heat_patch": ("BurstBottles", "BirdCarcass"),
    "crawling_shimmer": ("MetalScrap", "GasMaskCracked"),
}


def read_csv(path):
    with path.open() as file:
        return list(csv.DictReader(line for line in file if not line.startswith("#")))


def source(path):
    with path.open() as file:
        for line in file:
            if line.startswith("# source "):
                return line.removeprefix("# source ").strip()
    raise ValueError(f"{path}: missing source revision")


def anomaly_digest(path):
    lines = [line for line in path.read_text().splitlines() if not line.startswith("#")]
    assert lines[0].startswith("index,kind,"), "standard anomaly dump required"
    digest = 0xcbf29ce484222325
    for byte in ("\n".join(lines[1:]) + "\n").encode():
        digest = ((digest ^ byte) * 0x100000001b3) & 0xffffffffffffffff
    return f"{digest:016x}"


def rust_float(value):
    # Preserve the bake's four-decimal placement precision, then emit the
    # shortest decimal that round-trips the actual f32, not padded f64 text.
    number = np.format_float_positional(np.float32(f"{value:.4f}"), unique=True, trim="-")
    return number if "." in number else number + ".0"


def hash_unit(i, j, seed):
    """The game's lattice_hash, with explicit 32-bit wrapping."""
    mask = 0xffffffff
    h = ((i * 0x8da6b343) ^ (j * 0xd8163841) ^ (seed * 0xcb1ab31f)) & mask
    h = ((h ^ (h >> 15)) * 0x2c1b3c6d) & mask
    return (h ^ (h >> 12)) / mask


class Ground:
    def __init__(self, directory, colliders):
        meta = json.loads((directory / "masks/meta.json").read_text())
        self.step = meta["spacing"]
        self.origin = np.array([meta["origin_x"], meta["origin_z"]])
        dims = (3, meta["dim_z"], meta["dim_x"])
        self.field = np.fromfile(directory / "masks/field.bin", "<f4").reshape(dims)
        self.masks = np.fromfile(directory / "masks/masks.bin", "<f4").reshape(dims)
        self.pillars = collections.defaultdict(list)
        for path in (colliders, directory / "dressing_pillars.csv"):
            for row in read_csv(path):
                if row["moving"] != "0":
                    continue
                x, z, radius = (float(row[k]) for k in ("x", "z", "radius"))
                # Index each expanded pillar in all the cells it touches.
                radius += 1.1
                for a in range(math.floor((x-radius)/16), math.floor((x+radius)/16)+1):
                    for b in range(math.floor((z-radius)/16), math.floor((z+radius)/16)+1):
                        self.pillars[a, b].append((x, z, radius))

    def clear(self, point, rare):
        x, z = point
        col, row = np.floor((point - self.origin) / self.step).astype(int)
        if not (1 <= row < self.field.shape[1]-2 and 1 <= col < self.field.shape[2]-2):
            return False
        # Conservative four-by-four neighborhood guards against sampling
        # between grid points. Flat ground keeps the scorch quad visible.
        height, water, road = self.field[:, row-1:row+3, col-1:col+3]
        base, wood, site = self.masks[:, row-1:row+3, col-1:col+3]
        if (water.max() > 0.15 or road.max() > 0.001 or
                base.max() > 0.01 or wood.max() > 0.1 or
                (not rare and site.max() > 0.01)):
            return False
        if max(np.abs(np.diff(height, axis=0)).max(),
               np.abs(np.diff(height, axis=1)).max()) > 0.15 * self.step:
            return False
        return not any(math.hypot(x-a, z-b) < r
                       for a, b, r in self.pillars[math.floor(x/16), math.floor(z/16)])


def bake(rows, ground):
    centers = np.array([[float(r["x"]), float(r["z"])] for r in rows])
    radii = np.array([float(r["radius_m"]) for r in rows])
    terms = np.array([[float(r[k]) for k in ("a2", "p2", "a3", "p3", "a4", "p4", "a5", "p5")]
                      for r in rows])
    partners = np.array([int(r["link"]) if r["link"] else i for i, r in enumerate(rows)])
    segments = centers[partners] - centers
    lengths = np.maximum((segments**2).sum(axis=1), 1e-6)

    def edges(point):
        offset = point - centers
        along = np.clip((offset*segments).sum(axis=1)/lengths, 0, 1)
        offset -= along[:, None]*segments
        angle = np.arctan2(offset[:, 1], offset[:, 0])
        reach = radii * (1 + (terms[:, ::2] * np.cos(
            angle[:, None]*np.arange(2, 6) + terms[:, 1::2])).sum(axis=1))
        return np.linalg.norm(offset, axis=1) - reach

    result = []
    for i, row in enumerate(rows):
        kind = row["kind"]
        rare = kind in ("shadow", "silver_cobweb", "burning_fluff", "meat_grinder", "lightning")
        if not rare and hash_unit(i, 0, 719) >= 0.15:
            continue
        # All authored grinders straddle roads. Keep the exact six relative
        # candle offsets, translating the cluster together onto a clear verge
        # if its original center is not clear. No procedural tell is restored.
        if kind == "meat_grinder":
            offsets = [np.array([math.cos(slot*1.9+i), math.sin(slot*1.9+i)]) *
                       (0.6 + hash_unit(slot, i, 41)*1.6) for slot in range(6)]
            for attempt in range(97):
                bearing = math.tau*hash_unit(i, 0, 720) + attempt*2.399963229728653
                shift = (0 if attempt == 0 else 4 + (attempt-1)//16)
                origin = centers[i] + shift*np.array([math.cos(bearing), math.sin(bearing)])
                points = [origin + offset for offset in offsets]
                if all(ground.clear(point, True) and
                       np.delete(edges(point), i).min() > 1.0 for point in points):
                    result.extend((i, slot, "CandleFigure", point, (slot*1.9+i)%math.tau)
                                  for slot, point in enumerate(points))
                    break
            continue
        group = []
        for slot, model in enumerate(RECIPES[kind]):
            carcass = kind == "heat_patch" and model == "BirdCarcass"
            angle = math.tau * hash_unit(i, slot, 720)
            for attempt in range(48):
                bearing = angle + attempt * 2.399963229728653
                direction = np.array([math.cos(bearing), math.sin(bearing)])
                extent = radii[i] * (1 + sum(terms[i, 2*k] *
                    math.cos((k+2)*bearing + terms[i, 2*k+1]) for k in range(4)))
                reach = extent*0.65 if carcass else extent+2.0+attempt//16
                point = centers[i] + direction * reach
                edge = edges(point)
                own_edge = edge[i]
                edge[i] = math.inf
                if edge.min() < 1.0 or (own_edge > -0.5 if carcass else not 1.0 <= own_edge <= 4.000001):
                    continue
                if not ground.clear(point, rare):
                    continue
                if any(np.linalg.norm(point - p[3]) < 1.1 for p in group):
                    continue
                yaw = math.tau * hash_unit(i, slot, 721)
                group.append((i, slot, model, point, yaw))
                break
            else:
                break
        if len(group) == len(RECIPES[kind]):
            result.extend(group)
    return result


def render(pieces, anomaly_path, colliders, dressing):
    lines = ["// Generated by tools/bake_seeded_remains.py; do not edit by hand.",
             f"// Anomaly source: {source(anomaly_path)}",
             f"// Anomaly digest: {anomaly_digest(anomaly_path)}",
             f"// Collider source: {source(colliders)}",
             f"// Dressing pillar source: {source(dressing)}",
             f"// Terrain mask source: {json.loads((anomaly_path.parent / 'masks/meta.json').read_text())['source']}",
             "&["]
    for index, slot, model, (x, z), yaw in pieces:
        look = ("Look::Symbol(ZoneDecal::FernScorch)" if model == "FernScorch"
                else f"Look::Prop(ZoneProp::{model})")
        lines.append(f"    SeededPiece::new({index}, {slot}, {look}, {rust_float(x)}, {rust_float(z)}, {rust_float(yaw)}),")
    return "\n".join(lines + ["]", ""])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dump", type=Path)
    parser.add_argument("colliders", type=Path)
    parser.add_argument("--output", type=Path, default=Path("src/zone/remains/seeded_rows.rs"))
    args = parser.parse_args()
    anomaly_path = args.dump / "anomalies.csv"
    dressing = args.dump / "dressing_pillars.csv"
    with args.colliders.open() as file:
        assert any(line.strip() == "# complete: yes" for line in file), "complete collider sweep required"
    mask_source = json.loads((args.dump / "masks/meta.json").read_text())["source"]
    assert source(anomaly_path) == source(dressing) == mask_source, "world dump inputs must share a revision"
    if source(anomaly_path) != source(args.colliders):
        parser.error("collider sweep revision differs from anomaly dump; rebake from matching current inputs")
    rows = read_csv(anomaly_path)
    assert all(int(r["index"]) == i for i, r in enumerate(rows)), "save-order anomaly rows required"
    pieces = bake(rows, Ground(args.dump, args.colliders))
    args.output.write_text(render(pieces, anomaly_path, args.colliders, dressing))
    groups = {i for i, *_ in pieces}
    print(f"{len(rows)} anomalies; {len(groups)} groups; {len(pieces)} pieces")
    print(collections.Counter(rows[i]["kind"] for i in groups))
    tiles = collections.Counter(tuple(np.floor(p[3]/128).astype(int)) for p in pieces)
    print("max pieces per tile:", max(tiles.values()))


if __name__ == "__main__":
    main()
