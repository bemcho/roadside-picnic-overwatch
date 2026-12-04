"""Measure a dense (UHD) landmark GLB's walkable ground and its collision pillars.

Reads geometry only, so it works on GLBs whose textures are already KTX2. Coordinates
stay in the model's own units and axes (glTF Y up), matching the runtime transform.

    python3 tools/sample_landmark_ground.py assets/models/landmarks/uhd/<name>.glb \
        src/world/pillars/<name>.rs --cell 0.012 [--relief src/world/pillars/<name>_ground.rs \
        --opening 0.03 --scale 120]

Pillars: the surface is binned into upright columns `--cell` wide, split wherever a column
has a vertical gap of more than two cells (roofs over open bays, overhangs). Each column
spans its lowest to highest geometry.

Relief (dioramas with their own ground, such as a town on a slope or a quarry): the top
surface is opened (eroded, then dilated) by `--opening` model units, which removes
buildings, posts and trees narrower than twice that while keeping slopes, then stored as
a 64 x 64 height grid over the model's footprint. The game lays the middle of the edge
facing the road on the land there, and the terrain just below the rest. Pillars whose top
stays within `--step` meters of that ground (at `--scale`) are walkable surface and are
dropped.

Fitting (`--fit`, models whose pillars stand a cell off, ColliderLab's `colliderfit.jl`
measures it): every pillar file stands a disc of 0.6 cells on each column the surface
touches, so it reaches up to 1.3 cells past the model, times the placed scale. `--fit T`
clips each disc to stand at most T model units off the model's plan footprint and patches
what that uncovers (`pillar_fit.py`; pass 0.25 m over the largest placed scale). It reads
the pillars of the file given with `--from-pillars` (the one it writes to, to refit in
place) instead of re-sampling the GLB, so a ground file written from an older scan stays
valid; fitting a fitted file again changes nothing.

    python3 tools/sample_landmark_ground.py assets/models/harmont/uhd/harmont_05.glb \
        src/world/pillars/harmont_05.rs --from-pillars src/world/pillars/harmont_05.rs \
        --cell 0.006 --fit 0.0015 --ground mesh --band 0.0106

`--ground` (model units, or `mesh` for the lowest vertex) with `--band` (a stalker's 1.8 m in
model units) clips the pillars standing in the body's band to the model's section there.
`--no-patch` only clips (a diorama with its own ground, where the footprint is the slab);
`--only NODE` keeps one mesh node (a vehicle's Body without its wheels). The options are
kept on the file's second line.
"""

import argparse
import json
import struct
from pathlib import Path

import re
import sys

import numpy as np
from scipy import ndimage

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pillar_fit import Footprint, clip_pillars, fit_pillars, surface_samples  # noqa: E402

COMPONENTS = {5126: np.float32, 5125: np.uint32, 5123: np.uint16, 5121: np.uint8}
WIDTH = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}
GRID = 64
FINE = 384
CHUNK = 250_000  # triangles sampled at once when fitting


def load(path):
    data = path.read_bytes()
    json_length, = struct.unpack_from("<I", data, 12)
    gltf = json.loads(data[20 : 20 + json_length])
    bin_length, = struct.unpack_from("<I", data, 20 + json_length)
    return gltf, data[28 + json_length : 28 + json_length + bin_length]


def accessor(gltf, binary, index):
    meta = gltf["accessors"][index]
    view = gltf["bufferViews"][meta["bufferView"]]
    dtype = np.dtype(COMPONENTS[meta["componentType"]])
    width = WIDTH[meta["type"]]
    offset = view.get("byteOffset", 0) + meta.get("byteOffset", 0)
    stride = view.get("byteStride", width * dtype.itemsize)
    rows = np.frombuffer(binary, np.uint8, meta["count"] * stride, offset).reshape(-1, stride)
    return rows[:, : width * dtype.itemsize].copy().view(dtype).reshape(-1, width)


def surface_points(path, spacing=0.002):
    """Vertices, triangle centroids, and a barycentric lattice over every triangle wider
    than `spacing`, so large flat faces (streets, slabs, walls) leave no empty columns."""
    gltf, binary = load(path)
    points = []
    for mesh in gltf["meshes"]:
        for primitive in mesh["primitives"]:
            positions = accessor(gltf, binary, primitive["attributes"]["POSITION"]).astype(np.float64)
            corners = positions[accessor(gltf, binary, primitive["indices"]).reshape(-1, 3)]
            points += [positions, corners.mean(axis=1)]
            edges = np.linalg.norm(corners - np.roll(corners, 1, axis=1), axis=2).max(axis=1)
            steps = np.ceil(edges / spacing).astype(int)
            for n in np.unique(steps[steps > 1]):
                a, b, c = (corners[steps == n][:, k] for k in range(3))
                i, j = np.meshgrid(np.arange(n + 1), np.arange(n + 1))
                keep = i + j <= n
                u, v = i[keep] / n, j[keep] / n
                points.append(
                    (a[:, None] + (b - a)[:, None] * u[None, :, None] + (c - a)[:, None] * v[None, :, None]).reshape(-1, 3)
                )
    return np.concatenate(points)


def node_matrix(node):
    if "matrix" in node:
        return np.array(node["matrix"], dtype=np.float64).reshape(4, 4, order="F")
    x, y, z, w = node.get("rotation", [0, 0, 0, 1])
    rotation = np.array([
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
    ])
    pose = np.eye(4)
    pose[:3, :3] = rotation * np.array(node.get("scale", [1, 1, 1]))[None, :]
    pose[:3, 3] = node.get("translation", [0, 0, 0])
    return pose


def world_corners(path, only=None):
    """Every triangle the default scene draws, posed by its node transforms
    (the frame the game draws the model in): an m x 3 x 3 float32 array. `only` keeps
    the mesh nodes of that name."""
    gltf, binary = load(path)
    corners = []

    def visit(index, parent):
        node = gltf["nodes"][index]
        pose = parent @ node_matrix(node)
        if "mesh" in node and only in (None, node.get("name")):
            for primitive in gltf["meshes"][node["mesh"]]["primitives"]:
                if primitive.get("mode", 4) != 4:
                    continue
                local = accessor(gltf, binary, primitive["attributes"]["POSITION"]).astype(np.float64)
                points = (local @ pose[:3, :3].T + pose[:3, 3]).astype(np.float32)  # a diorama is millions
                if "indices" in primitive:
                    index_list = accessor(gltf, binary, primitive["indices"]).reshape(-1, 3)
                else:
                    index_list = np.arange(len(points)).reshape(-1, 3)
                corners.append(points[index_list])
        for child in node.get("children", []):
            visit(child, pose)

    scenes = gltf.get("scenes")
    roots = scenes[gltf.get("scene", 0)]["nodes"] if scenes else range(len(gltf["nodes"]))
    for root in roots:
        visit(root, np.eye(4))
    if not corners:
        raise ValueError(f"{path}: no triangles" + (f" in node {only}" if only else ""))
    return np.concatenate(corners)


PILLAR_LINE = re.compile(
    r"Pillar \{ x: (\S+), z: (\S+), radius: (\S+), bottom: (\S+), top: (\S+) \}"
)


def read_pillars(path):
    return [tuple(float(v) for v in m.groups()) for m in PILLAR_LINE.finditer(path.read_text())]


def fill_empty(grid):
    """Give empty cells the value of the nearest filled cell."""
    empty = np.isnan(grid)
    if empty.all():
        raise ValueError("no geometry")
    _, (rows, cols) = ndimage.distance_transform_edt(empty, return_indices=True)
    return grid[rows, cols]


def relief(points, lo, hi, opening):
    """Opened top surface on a FINE grid, downsampled (by minimum) to GRID x GRID."""
    span = hi - lo
    cells = ((points[:, [0, 2]] - lo) / span * FINE).astype(int).clip(0, FINE - 1)
    top = np.full((FINE, FINE), -np.inf)
    np.maximum.at(top, (cells[:, 1], cells[:, 0]), points[:, 1])
    empty = np.isinf(top)
    # Open with the empty cells sunk below everything, so posts at the footprint's edge
    # erode away instead of spreading into the gaps; fill the gaps afterwards.
    top[empty] = top[~empty].min() - 1.0
    radius = np.maximum(1, np.round(opening / span * FINE)).astype(int)
    footprint = (2 * radius[1] + 1, 2 * radius[0] + 1)
    opened = ndimage.grey_opening(top, size=footprint, mode="nearest")
    opened[empty | (opened < top[~empty].min())] = np.nan
    opened = fill_empty(opened)
    block = FINE // GRID
    return opened.reshape(GRID, block, GRID, block).min(axis=(1, 3))


def sample_relief(grid, lo, cell, x, z):
    """Bilinear lookup matching the game's sampler (cell centers at lo + (i + 0.5) * cell)."""
    u = np.clip((x - lo[0]) / cell[0] - 0.5, 0, GRID - 1)
    v = np.clip((z - lo[1]) / cell[1] - 0.5, 0, GRID - 1)
    i0, j0 = np.minimum(u.astype(int), GRID - 2), np.minimum(v.astype(int), GRID - 2)
    fu, fv = u - i0, v - j0
    a, b = grid[j0, i0], grid[j0, i0 + 1]
    c, d = grid[j0 + 1, i0], grid[j0 + 1, i0 + 1]
    return (a * (1 - fu) + b * fu) * (1 - fv) + (c * (1 - fu) + d * fu) * fv


def pillars(points, cell):
    keys = np.round(points[:, [0, 2]] / cell).astype(np.int64)
    order = np.lexsort((points[:, 1], keys[:, 1], keys[:, 0]))
    keys, heights = keys[order], points[order, 1]
    starts = np.flatnonzero(np.r_[True, np.any(keys[1:] != keys[:-1], axis=1)])
    ends = np.r_[starts[1:], len(keys)]
    for start, end in zip(starts, ends):
        if end - start < 3:
            continue
        column = heights[start:end]
        breaks = np.flatnonzero(np.diff(column) > 2 * cell)
        lows = np.r_[column[0], column[breaks + 1]]
        highs = np.r_[column[breaks], column[-1]]
        for low, high in zip(lows, highs):
            yield keys[start, 0] * cell, keys[start, 1] * cell, low, high


def clip_only(pillars, corners, args, ground):
    """`--no-patch`: clip to the plan footprint, rasterised triangle chunk by
    chunk (a diorama is millions of triangles, too many to sample at once)."""
    low = min(p[3] for p in pillars)
    high = max(p[4] for p in pillars)
    grid, pad = args.fit / 4, args.cell * args.widen + args.fit
    flat = corners.reshape(-1, 3)
    plan_bounds = [flat[:, [0, 2]].min(axis=0), flat[:, [0, 2]].max(axis=0)]
    plan = Footprint(None, grid, pad, plan_bounds)
    section = None
    if ground is not None:
        section = Footprint(None, grid, pad, plan_bounds)
    for start in range(0, len(corners), CHUNK):
        samples = surface_samples(corners[start:start + CHUNK], args.fit / 8)
        plan.add(samples[(samples[:, 1] >= low) & (samples[:, 1] <= high)])
        if section is not None:
            section.add(samples[(samples[:, 1] >= ground) & (samples[:, 1] <= ground + args.band)])
    plan.close()
    if section is not None:
        if section.occupied.any():
            section.close()
        else:
            section = None
    return clip_pillars(pillars, plan, section, args.fit, ground, args.band)


def fit_file(args):
    if args.fit is None:
        sys.exit("--from-pillars goes with --fit")
    if (args.ground is None) != (args.band is None):
        sys.exit("--ground and --band go together")
    pillars = read_pillars(args.from_pillars)
    header = args.from_pillars.read_text().split("\n")[0]
    corners = world_corners(args.glb, args.only)
    corners[..., 0] *= args.widen
    pillars = [(x * args.widen, z, r * args.widen, low, high) for x, z, r, low, high in pillars]
    ground = None
    if args.ground is not None:
        ground = float(corners[..., 1].min()) if args.ground == "mesh" else float(args.ground)
    if args.no_patch:
        fitted = clip_only(pillars, corners, args, ground)
    else:
        samples = surface_samples(corners, args.fit / 8)
        fitted = fit_pillars(pillars, samples, args.fit, args.cell * args.widen, ground, args.band, keep_open=True)
    fitted = [(x / args.widen, z, r / args.widen, low, high) for x, z, r, low, high in fitted]
    options = f"--cell {args.cell:g} --fit {args.fit:g}"
    if args.ground is not None:
        options += f" --ground {args.ground} --band {args.band:g}"
    options += " --no-patch" * args.no_patch
    options += f" --only {args.only}" * bool(args.only)
    options += f" --widen {args.widen:g}" * (args.widen != 1.0)
    with args.pillars.open("w") as out:
        out.write(f"{header}\n// Options: {options}\n&[\n")
        for x, z, radius, low, high in sorted(fitted, key=lambda p: (p[0], p[1], p[3])):
            out.write(
                f"    Pillar {{ x: {x:.4f}, z: {z:.4f}, radius: {radius:.4f}, "
                f"bottom: {low:.4f}, top: {high:.4f} }},\n"
            )
        out.write("]\n")
    print(f"PILLARS {len(pillars)} -> {len(fitted)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("glb", type=Path)
    parser.add_argument("pillars", type=Path)
    parser.add_argument("--cell", type=float, default=0.03, help="pillar column width, model units")
    parser.add_argument("--relief", type=Path, help="write the ground grid here")
    parser.add_argument("--opening", type=float, default=0.03, help="feature width removed from the ground, model units")
    parser.add_argument("--scale", type=float, default=1.0, help="meters per model unit in the game")
    parser.add_argument("--step", type=float, default=0.28, help="meters above the ground that stay walkable")
    parser.add_argument("--spacing", type=float, default=0.002,
                        help="surface lattice spacing, model units (a prop in meters wants about a quarter --cell)")
    parser.add_argument("--from-pillars", type=Path, help="fit this pillar file instead of re-sampling the GLB")
    parser.add_argument("--fit", type=float, help="most the pillars may stand off the model, model units")
    parser.add_argument("--ground", help="model units where the land meets the model, or 'mesh' (its lowest vertex)")
    parser.add_argument("--band", type=float, help="a walking body's height above --ground, model units")
    parser.add_argument("--no-patch", action="store_true", help="only clip the pillars, do not patch the gaps")
    parser.add_argument("--only", help="fit against this mesh node only")
    parser.add_argument("--widen", type=float, default=1.0,
                        help="the game stretches the model in x by this (discs scale with x): fit in that frame")
    args = parser.parse_args()
    if args.from_pillars:
        return fit_file(args)

    points = surface_points(args.glb, args.spacing)
    lo3, hi3 = points.min(axis=0), points.max(axis=0)
    columns = list(pillars(points, args.cell))
    header = f"// Generated by tools/sample_landmark_ground.py from {args.glb.name}; do not edit.\n"

    if args.relief:
        lo, hi = lo3[[0, 2]], hi3[[0, 2]]
        cell = (hi - lo) / GRID
        ground = relief(points, lo, hi, args.opening)
        xs = np.array([c[0] for c in columns])
        zs = np.array([c[1] for c in columns])
        floor = sample_relief(ground, lo, cell, xs, zs)
        columns = [c for c, f in zip(columns, floor) if (c[3] - f) * args.scale >= args.step]
        with args.relief.open("w") as out:
            out.write(header)
            out.write(f"Relief {{\n    min: Vec2::new({lo[0]:.5f}, {lo[1]:.5f}),\n")
            out.write(f"    cell: Vec2::new({cell[0]:.6f}, {cell[1]:.6f}),\n")
            out.write("    heights: &[\n")
            for row in ground:
                out.write("        " + ", ".join(f"{h:.4f}" for h in row) + ",\n")
            out.write("    ],\n}\n")
        center = sample_relief(ground, lo, cell, np.array(0.0), np.array(0.0))
        print(f"RELIEF min {ground.min():.4f} max {ground.max():.4f} center {float(center):.4f}")

    radius = 0.6 * args.cell
    with args.pillars.open("w") as out:
        out.write(header + "&[\n")
        for x, z, low, high in columns:
            out.write(
                f"    Pillar {{ x: {x:.4f}, z: {z:.4f}, radius: {radius:.4f}, "
                f"bottom: {low:.4f}, top: {high:.4f} }},\n"
            )
        out.write("]\n")
    low_1 = np.percentile(points[:, 1], 1)
    print(f"BOUNDS {np.round(lo3, 4)} {np.round(hi3, 4)} Y1% {low_1:.4f} PILLARS {len(columns)}")


if __name__ == "__main__":
    main()
