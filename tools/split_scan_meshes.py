#!/usr/bin/env python3
"""Split a UHD scan's large primitives into pieces of at most --limit MB.

Bevy's mesh allocator writes each mesh in the frame it reaches the render
world, so a 70 MB single-primitive scan costs one ~150 ms frame however the
game paces its upload (`src/assets/gpu_scans/upload.rs` hands a scan's meshes
over a few per frame). Splitting the primitive lets that pacing work.

Each large primitive becomes several that share its material and mode: its
triangles in their original order, cut into contiguous runs, each run with
only the vertices it uses. Geometry, textures and everything else stay as
they were, so it runs on the game's KTX2-compressed GLBs (after
compress_glb_textures.py) and needs neither Blender nor glTF Transform.

    python3 tools/split_scan_meshes.py assets/models/plants/uhd/shrub.glb ...
    python3 -m unittest tools/test_split_scan_meshes.py -v
"""

import argparse
import json
import math
import struct
import sys
from pathlib import Path

import numpy as np

GLB_MAGIC = 0x46546C67
JSON_CHUNK = 0x4E4F534A
BIN_CHUNK = 0x004E4942
DEFAULT_LIMIT_MB = 8.0

COMPONENTS = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}
DTYPES = {5120: np.int8, 5121: np.uint8, 5122: np.int16, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}


def read_glb(path):
    """The glTF JSON and the binary chunk of a GLB."""
    data = Path(path).read_bytes()
    magic, _, _ = struct.unpack_from("<III", data, 0)
    if magic != GLB_MAGIC:
        raise ValueError(f"{path} is not a GLB")
    offset, gltf, binary = 12, None, b""
    while offset < len(data):
        length, kind = struct.unpack_from("<II", data, offset)
        chunk = data[offset + 8 : offset + 8 + length]
        if kind == JSON_CHUNK:
            gltf = json.loads(chunk)
        elif kind == BIN_CHUNK:
            binary = chunk
        offset += 8 + length
    return gltf, binary


def write_glb(path, gltf, binary):
    """Writes a GLB, both chunks padded to 4 bytes."""
    text = json.dumps(gltf, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    binary += b"\0" * (-len(binary) % 4)
    total = 12 + 8 + len(text) + 8 + len(binary)
    out = struct.pack("<III", GLB_MAGIC, 2, total)
    out += struct.pack("<II", len(text), JSON_CHUNK) + text
    out += struct.pack("<II", len(binary), BIN_CHUNK) + binary
    Path(path).write_bytes(out)


def read_accessor(gltf, binary, index):
    """An accessor's elements as an (count, components) array."""
    accessor = gltf["accessors"][index]
    if "sparse" in accessor:
        raise ValueError(f"accessor {index} is sparse")
    view = gltf["bufferViews"][accessor["bufferView"]]
    dtype = np.dtype(DTYPES[accessor["componentType"]])
    width = COMPONENTS[accessor["type"]]
    element = dtype.itemsize * width
    stride = view.get("byteStride", element)
    start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
    count = accessor["count"]
    raw = np.frombuffer(binary, np.uint8, count=(count - 1) * stride + element if count else 0, offset=start)
    rows = np.lib.stride_tricks.as_strided(raw, (count, element), (stride, 1))
    return np.ascontiguousarray(rows).view(dtype).reshape(count, width)


def primitive_bytes(gltf, primitive):
    """What a primitive uploads: its vertex attributes and indices."""
    total = 0
    for index in list(primitive["attributes"].values()) + [primitive.get("indices")]:
        if index is None:
            continue
        accessor = gltf["accessors"][index]
        width = COMPONENTS[accessor["type"]]
        total += accessor["count"] * width * np.dtype(DTYPES[accessor["componentType"]]).itemsize
    return total


class Builder:
    """Collects the new binary chunk: kept views copied once, new data appended."""

    def __init__(self, gltf, binary):
        self.gltf, self.binary = gltf, binary
        self.chunk = bytearray()
        self.views = []
        self.accessors = []
        self.moved_views = {}

    def _append(self, data, target=None, stride=None):
        self.chunk += b"\0" * (-len(self.chunk) % 4)
        view = {"buffer": 0, "byteOffset": len(self.chunk), "byteLength": len(data)}
        if target is not None:
            view["target"] = target
        if stride is not None:
            view["byteStride"] = stride
        self.chunk += data
        self.views.append(view)
        return len(self.views) - 1

    def keep_view(self, index):
        """Copies an old buffer view, once; its new index."""
        if index not in self.moved_views:
            old = self.gltf["bufferViews"][index]
            start = old.get("byteOffset", 0)
            data = self.binary[start : start + old["byteLength"]]
            new = self._append(bytes(data), old.get("target"), old.get("byteStride"))
            for key in ("name", "extensions", "extras"):
                if key in old:
                    self.views[new][key] = old[key]
            self.moved_views[index] = new
        return self.moved_views[index]

    def keep_accessor(self, index):
        """An old accessor, pointed at its copied view."""
        accessor = dict(self.gltf["accessors"][index])
        if "bufferView" in accessor:
            accessor["bufferView"] = self.keep_view(accessor["bufferView"])
        self.accessors.append(accessor)
        return len(self.accessors) - 1

    def add_accessor(self, values, like, target, bounds=False):
        """A new tightly packed accessor holding `values`, typed like accessor `like`."""
        old = self.gltf["accessors"][like]
        view = self._append(values.tobytes(), target)
        accessor = {
            "bufferView": view,
            "componentType": old["componentType"],
            "count": int(values.shape[0]),
            "type": old["type"],
        }
        if old.get("normalized"):
            accessor["normalized"] = True
        if bounds:
            accessor["min"] = values.min(axis=0).tolist()
            accessor["max"] = values.max(axis=0).tolist()
        self.accessors.append(accessor)
        return len(self.accessors) - 1


def split_primitive(builder, primitive, pieces):
    """The primitive cut into `pieces` runs of its triangles, each with its own vertices."""
    gltf, binary = builder.gltf, builder.binary
    if primitive.get("mode", 4) != 4 or "indices" not in primitive or "targets" in primitive:
        raise ValueError("only indexed triangle lists without morph targets are split")
    indices = read_accessor(gltf, binary, primitive["indices"]).reshape(-1, 3)
    attributes = {name: read_accessor(gltf, binary, index) for name, index in primitive["attributes"].items()}
    out = []
    for run in np.array_split(indices, pieces):
        used, local = np.unique(run.reshape(-1), return_inverse=True)
        piece = {key: value for key, value in primitive.items() if key not in ("attributes", "indices")}
        piece["attributes"] = {
            name: builder.add_accessor(values[used], primitive["attributes"][name], 34962, bounds=name == "POSITION")
            for name, values in attributes.items()
        }
        index_type = np.uint16 if len(used) < 65536 else np.uint32
        index_accessor = builder.add_accessor(local.astype(index_type).reshape(-1, 1), primitive["indices"], 34963)
        builder.accessors[index_accessor]["componentType"] = 5123 if index_type is np.uint16 else 5125
        piece["indices"] = index_accessor
        out.append(piece)
    return out


def split_glb(gltf, binary, limit_bytes):
    """The GLB with every primitive above `limit_bytes` split; (gltf, binary, primitives split)."""
    for unsupported in ("skins", "animations"):
        if gltf.get(unsupported):
            raise ValueError(f"GLBs with {unsupported} are not split")
    builder = Builder(gltf, binary)
    kept_accessors = {}

    def keep(index):
        if index not in kept_accessors:
            kept_accessors[index] = builder.keep_accessor(index)
        return kept_accessors[index]

    split = 0
    meshes = []
    for mesh in gltf.get("meshes", []):
        primitives = []
        for primitive in mesh["primitives"]:
            size = primitive_bytes(gltf, primitive)
            if size > limit_bytes:
                primitives += split_primitive(builder, primitive, math.ceil(size / limit_bytes))
                split += 1
                continue
            kept = dict(primitive)
            kept["attributes"] = {name: keep(index) for name, index in primitive["attributes"].items()}
            if "indices" in primitive:
                kept["indices"] = keep(primitive["indices"])
            primitives.append(kept)
        meshes.append({**mesh, "primitives": primitives})
    images = [
        {**image, "bufferView": builder.keep_view(image["bufferView"])} if "bufferView" in image else image
        for image in gltf.get("images", [])
    ]
    out = dict(gltf)
    out["meshes"] = meshes
    if images:
        out["images"] = images
    out["accessors"] = builder.accessors
    out["bufferViews"] = builder.views
    out["buffers"] = [{"byteLength": len(builder.chunk) + (-len(builder.chunk) % 4)}]
    return out, bytes(builder.chunk), split


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("glbs", nargs="+", type=Path)
    parser.add_argument("--limit", type=float, default=DEFAULT_LIMIT_MB, help="MB per primitive (default 8)")
    args = parser.parse_args(argv)
    limit = int(args.limit * (1 << 20))
    for path in args.glbs:
        gltf, binary = read_glb(path)
        if len(gltf.get("buffers", [])) > 1:
            print(f"{path}: more than one buffer, left alone", file=sys.stderr)
            continue
        out, chunk, split = split_glb(gltf, binary, limit)
        if not split:
            print(f"{path}: no primitive above {args.limit} MB")
            continue
        write_glb(path, out, chunk)
        pieces = sum(len(mesh["primitives"]) for mesh in out["meshes"])
        print(f"{path}: split {split} primitive(s), {pieces} in all, {len(binary) >> 20} -> {len(chunk) >> 20} MB")


if __name__ == "__main__":
    main()
