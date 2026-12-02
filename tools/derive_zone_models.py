#!/usr/bin/env python3
"""Derive the Zone's models: from scans that already exist (spec 07: reuse before building),
or built in Blender where nothing fits.

    python3 tools/derive_zone_models.py warehouse rolling-stock props tripo

`warehouse` restores the abandoned shed the game once loaded (its collider,
src/world/pillars/warehouse.rs, was generated from this very file): the assets
workspace's grounded medium model, tangents baked, and a far tier collapsed
to 6,000 triangles by tools/build_far_lod.py.

`rolling-stock` cuts the boxcar, the rusted tanker, the small tank wagon and the
twisted bogie wreck out of the UHD train scan (tools/cut_scan_piece.py, each
scaled to its real width in meters), slims each to the rolling-stock budget
(tools/slim_dense_model.py: at most 12,000 triangles, the 8K map down to
2048 px) and collapses a 1,500-triangle far tier. The four share one map, so
they install with one external KTX2 beside them.

`props` builds the small props and the rigs in Blender (tools/build_zone_props.py,
in meters, one baked 1024 px map each) and collapses their far tiers.

`tripo` frames the Tripo generations kept as the workspace's models/zone/uhd/<name>.glb
(the task's model.glb as downloaded): turned lengthwise along +Z and scaled to their real
width (tools/cut_scan_piece.py, a box around the whole model), slimmed within an error bound
with their map at 2048 px (tools/slim_dense_model.py), and a far tier collapsed.

Sources come from the assets workspace (~/Projects/agentic/archive/RoadSide-Picnic,
or $ROADSIDE_WORKSPACE). The uncompressed tiers land in the workspace's
models/zone/{medium,low}/ (Blender and glTF Transform can still read them);
the runtime copies in assets/models/zone/{medium,low}/, textures compressed
last by tools/compress_glb_textures.py. Run from the repository root.

Requires Node (npx fetches @gltf-transform/cli), Blender 4.5 ($BLENDER or
`blender` on PATH) and the ctt CLI.
"""

import argparse
import json
import os
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path

import numpy as np

WORKSPACE = Path(
    os.environ.get("ROADSIDE_WORKSPACE", Path.home() / "Projects/agentic/archive/RoadSide-Picnic")
)
TOOLS = Path(__file__).resolve().parent
RUNTIME = TOOLS.parent / "assets/models/zone"
GLTF_TRANSFORM = ["npx", "--yes", "@gltf-transform/cli"]


def run(command):
    print("+", " ".join(str(part) for part in command), flush=True)
    subprocess.run([str(part) for part in command], check=True)


def blender():
    return os.environ.get("BLENDER", "blender")


class Glb:
    """A GLB's JSON and binary chunk, with float accessors as numpy views to edit in place."""

    def __init__(self, path):
        self.path = Path(path)
        data = self.path.read_bytes()
        json_length = struct.unpack_from("<I", data, 12)[0]
        self.json = json.loads(data[20 : 20 + json_length])
        binary_length = struct.unpack_from("<I", data, 20 + json_length)[0]
        self.binary = bytearray(data[28 + json_length : 28 + json_length + binary_length])

    def floats(self, accessor):
        """An accessor's float rows (count x components), a view into the binary chunk."""
        accessor = self.json["accessors"][accessor]
        assert accessor["componentType"] == 5126, "float accessors only"
        view = self.json["bufferViews"][accessor["bufferView"]]
        width = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[accessor["type"]]
        stride = view.get("byteStride", 4 * width)
        start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
        flat = np.frombuffer(self.binary, dtype="<f4", offset=start, count=1)
        return np.lib.stride_tricks.as_strided(
            flat, shape=(accessor["count"], width), strides=(stride, 4), writeable=True
        )

    def attributes(self):
        for mesh in self.json["meshes"]:
            for primitive in mesh["primitives"]:
                yield primitive["attributes"]

    def save(self):
        text = json.dumps(self.json, separators=(",", ":")).encode()
        text += b" " * (-len(text) % 4)
        self.binary += b"\0" * (-len(self.binary) % 4)
        total = 12 + 8 + len(text) + 8 + len(self.binary)
        self.path.write_bytes(
            struct.pack("<III", 0x46546C67, 2, total)
            + struct.pack("<II", len(text), 0x4E4F534A) + text
            + struct.pack("<II", len(self.binary), 0x004E4942) + bytes(self.binary)
        )


def fix_zero_tangents(path):
    """Gives each zero tangent (a degenerate UV triangle) a unit vector perpendicular to its normal."""
    glb = Glb(path)
    fixed = 0
    for attributes in glb.attributes():
        if "TANGENT" not in attributes:
            continue
        tangents = glb.floats(attributes["TANGENT"])
        normals = glb.floats(attributes["NORMAL"])
        bad = np.abs(np.linalg.norm(tangents[:, :3], axis=1) - 1.0) > 0.01
        for row in np.flatnonzero(bad):
            normal = normals[row] / max(np.linalg.norm(normals[row]), 1e-9)
            helper = np.array([0.0, 1.0, 0.0]) if abs(normal[1]) < 0.9 else np.array([1.0, 0.0, 0.0])
            side = np.cross(helper, normal)
            tangents[row, :3] = side / np.linalg.norm(side)
            tangents[row, 3] = 1.0
        fixed += int(bad.sum())
    glb.save()
    print(f"{path}: {fixed} zero tangents fixed")


def clamp_to_ground(path):
    """Lifts the vertices a far tier's decimation pushed below y = 0 back onto the ground."""
    glb = Glb(path)
    for attributes in glb.attributes():
        positions = glb.floats(attributes["POSITION"])
        np.maximum(positions[:, 1], 0.0, out=positions[:, 1])
        accessor = glb.json["accessors"][attributes["POSITION"]]
        accessor["min"] = positions.min(axis=0).tolist()
        accessor["max"] = positions.max(axis=0).tolist()
    glb.save()


def far_lod(near, far, triangles, weld=False):
    run([blender(), "-b", "--factory-startup", "--python-exit-code", "1",
         "-P", TOOLS / "build_far_lod.py", "--", near, far, "--triangles", triangles,
         *(["--weld"] if weld else [])])
    clamp_to_ground(far)


def install(*names, shared_texture=False):
    """Copies models' workspace tiers into the game and compresses the near tiers' textures.

    With `shared_texture` the models' identical maps are written once, as a KTX2 file in
    assets/models/zone/medium/textures/, and each GLB refers to it by URI.
    """
    nears = []
    for name in names:
        for tier in ("medium", "low"):
            target = RUNTIME / tier / f"{name}.glb"
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(WORKSPACE / "models/zone" / tier / f"{name}.glb", target)
        nears.append(RUNTIME / "medium" / f"{name}.glb")
    shared = ["--external-images", RUNTIME / "medium/textures"] if shared_texture else []
    run(["python3", TOOLS / "compress_glb_textures.py", *shared, *nears])


def warehouse():
    source = WORKSPACE / "models/warehouse/medium/warehouse.glb"
    near = WORKSPACE / "models/zone/medium/warehouse.glb"
    far = WORKSPACE / "models/zone/low/warehouse.glb"
    near.parent.mkdir(parents=True, exist_ok=True)
    far.parent.mkdir(parents=True, exist_ok=True)
    # Normal-mapped: bake the tangents once here, not in Bevy at every load.
    run(GLTF_TRANSFORM + ["tangents", source, near, "--overwrite"])
    fix_zero_tangents(near)
    far_lod(near, far, 6000)
    install("warehouse")


# Pieces of the UHD train scan: a box around each (glTF axes, from glb-components `list`)
# and its width in meters.
TRAIN_PIECES = {
    "boxcar": ("-0.23,-0.2,-0.215,0.0,0.2,0.31", 3.0),
    "tanker": ("-0.18,-0.2,-0.50,-0.02,0.2,-0.24", 2.9),
    "tank_wagon": ("-0.17,-0.2,0.32,-0.05,0.2,0.50", 2.8),
    "bogie_wreck": ("0.07,-0.2,-0.45,0.23,0.2,-0.14", 2.9),
}
ROLLING_STOCK_TRIANGLES = 12000


def rolling_stock():
    scan = WORKSPACE / "models/vehicles/uhd/vehicle-train.glb"
    for name, (box, width) in TRAIN_PIECES.items():
        piece = WORKSPACE / "models/zone/uhd" / f"{name}.glb"
        near = WORKSPACE / "models/zone/medium" / f"{name}.glb"
        far = WORKSPACE / "models/zone/low" / f"{name}.glb"
        for path in (piece, near, far):
            path.parent.mkdir(parents=True, exist_ok=True)
        run([blender(), "-b", "--factory-startup", "--python-exit-code", "1",
             "-P", TOOLS / "cut_scan_piece.py", "--", scan, piece, f"--box={box}", "--width", width])
        ratio = min(1.0, ROLLING_STOCK_TRIANGLES / triangles(piece))
        run(["python3", TOOLS / "slim_dense_model.py", piece, near,
             "--ratio", f"{0.97 * ratio:.5f}", "--error", "0.02", "--max-texture", "2048"])
        name_images(near, "rolling_stock")
        far_lod(near, far, 1500)
    install(*TRAIN_PIECES, shared_texture=True)


def name_images(path, name):
    """Names a GLB's one image, which names the shared KTX2 file it is written to."""
    glb = Glb(path)
    (image,) = glb.json["images"]
    image["name"] = name
    glb.save()


def triangles(path):
    glb = Glb(path)
    return sum(
        glb.json["accessors"][primitive["indices"]]["count"] // 3
        for mesh in glb.json["meshes"]
        for primitive in mesh["primitives"]
    )


# The Blender-built props (tools/build_zone_props.py) and their far tiers' triangle budgets:
# 600 for small props, 1,500 for the rigs and the flatcar (`far_triangles`).
PROPS = {
    **dict.fromkeys(
        ["candle_figure", "boot", "boot_pair", "boot_softened", "gas_mask", "gas_mask_cracked",
         "rubber_suit", "ceramic_container", "lead_canister", "ampoule_bundle", "burst_bottles",
         "papers_and_boards", "human_skeleton", "partial_skeleton", "dog_skeleton",
         "bird_carcass", "flattened_bird", "metal_scrap", "table_clutter", "searchlight", "acoustic_pole",
         "motion_pole"],
        600,
    ),
    **dict.fromkeys(["hydraulic_lift", "pylon", "toppled_pylon", "watchtower", "flatbed"], 1500),
}


def props(names=None):
    names = names or list(PROPS)
    out = WORKSPACE / "models/zone/medium"
    run([blender(), "-b", "--factory-startup", "--python-exit-code", "1",
         "-P", TOOLS / "build_zone_props.py", "--", out, *names])
    for name in names:
        near = out / f"{name}.glb"
        far_lod(near, WORKSPACE / "models/zone/low" / f"{name}.glb", far_triangles(name, near))
    install(*names)


def far_triangles(name, near):
    """A prop's far budget, or half of a near tier that is already under it."""
    return min(PROPS[name], max(48, triangles(near) // 2))


# Tripo generations (the uhd source's task in the workspace's models/tripo-out/): the turn in
# degrees that puts the length along +Z, the width in meters, the near triangle budget, the
# simplification error bound (relative to the extent) and the far tier's triangles.
TRIPO_MODELS = {
    # Task 9e11c65f, a VAZ-2102-like estate with its bonnet toward +X. 1.66 m across the
    # mirrors puts it at the real car's 4.05 m length and 1.5 m height.
    # An error bound of 0.5% (2 cm) keeps it whole at 46k triangles; 1% rags the tyres and
    # tears a door seam, 2% opens holes in the roof (renders, 2026-12-01).
    "station_wagon": (-90, 1.66, 48000, 0.005, 2000),
}
WHOLE = "-10,-10,-10,10,10,10"


def tripo():
    for name, (turn, width, budget, error, far) in TRIPO_MODELS.items():
        source = WORKSPACE / "models/zone/uhd" / f"{name}.glb"
        near = WORKSPACE / "models/zone/medium" / f"{name}.glb"
        with tempfile.TemporaryDirectory() as scratch:
            framed = Path(scratch) / f"{name}.glb"
            run([blender(), "-b", "--factory-startup", "--python-exit-code", "1",
                 "-P", TOOLS / "cut_scan_piece.py", "--", source, framed, f"--box={WHOLE}",
                 "--width", width, "--turn", turn])
            ratio = min(1.0, budget / triangles(framed))
            run(["python3", TOOLS / "slim_dense_model.py", framed, near,
                 "--ratio", f"{0.97 * ratio:.5f}", "--error", error, "--max-texture", "2048"])
        far_lod(near, WORKSPACE / "models/zone/low" / f"{name}.glb", far, weld=True)
    install(*TRIPO_MODELS)


STEPS = {"warehouse": warehouse, "rolling-stock": rolling_stock, "props": props, "tripo": tripo}


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("steps", nargs="+", choices=sorted(STEPS))
    for step in parser.parse_args().steps:
        STEPS[step]()


if __name__ == "__main__":
    main()
