"""Tests for split_scan_meshes.py, run on a synthetic GLB.

python3 -m unittest tools/test_split_scan_meshes.py -v
"""

import sys
import tempfile
import unittest
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))

import split_scan_meshes as split  # noqa: E402

IMAGE = b"\xabKTX2-not-really\xcd" * 7


def grid(side=40):
    """A side x side grid of quads: positions, uvs and triangle indices."""
    xs, zs = np.meshgrid(np.arange(side + 1, dtype=np.float32), np.arange(side + 1, dtype=np.float32))
    positions = np.stack([xs.ravel(), (xs * zs).ravel() * 0.01, zs.ravel()], axis=1)
    uvs = positions[:, [0, 2]] / side
    triangles = []
    for row in range(side):
        for col in range(side):
            a = row * (side + 1) + col
            triangles += [[a, a + 1, a + side + 1], [a + 1, a + side + 2, a + side + 1]]
    return positions, uvs, np.array(triangles, dtype=np.uint32)


def scan_glb(positions, uvs, triangles):
    """A one-primitive GLB with an embedded image, as the scans are laid out."""
    blocks = [positions.tobytes(), uvs.astype(np.float32).tobytes(), triangles.tobytes(), IMAGE]
    views, binary = [], b""
    for block in blocks:
        binary += b"\0" * (-len(binary) % 4)
        views.append({"buffer": 0, "byteOffset": len(binary), "byteLength": len(block)})
        binary += block
    views[0]["byteStride"] = 12
    gltf = {
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
        "textures": [{"source": 0}],
        "images": [{"bufferView": 3, "mimeType": "image/ktx2"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "indices": 2, "material": 0, "mode": 4}]}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": len(positions), "type": "VEC3",
             "min": positions.min(0).tolist(), "max": positions.max(0).tolist()},
            {"bufferView": 1, "componentType": 5126, "count": len(uvs), "type": "VEC2"},
            {"bufferView": 2, "componentType": 5125, "count": triangles.size, "type": "SCALAR"},
        ],
        "bufferViews": views,
        "buffers": [{"byteLength": len(binary)}],
    }
    return gltf, binary


def corners(gltf, binary):
    """Every triangle of every primitive as its corners' positions and uvs, in order."""
    out = []
    for mesh in gltf["meshes"]:
        for primitive in mesh["primitives"]:
            positions = split.read_accessor(gltf, binary, primitive["attributes"]["POSITION"])
            uvs = split.read_accessor(gltf, binary, primitive["attributes"]["TEXCOORD_0"])
            indices = split.read_accessor(gltf, binary, primitive["indices"]).reshape(-1)
            out.append(np.hstack([positions[indices], uvs[indices]]))
    return np.vstack(out)


class SplitScanMeshesTest(unittest.TestCase):
    def setUp(self):
        self.gltf, self.binary = scan_glb(*grid())
        self.size = split.primitive_bytes(self.gltf, self.gltf["meshes"][0]["primitives"][0])

    def test_a_large_primitive_splits_into_pieces_under_the_limit(self):
        out, chunk, count = split.split_glb(self.gltf, self.binary, self.size // 4)
        pieces = out["meshes"][0]["primitives"]
        self.assertEqual(count, 1)
        self.assertGreaterEqual(len(pieces), 4)
        for piece in pieces:
            # Seam vertices are shared by two pieces, so allow a little over.
            self.assertLess(split.primitive_bytes(out, piece), self.size // 4 * 1.2)
            self.assertEqual(piece["material"], 0)

    def test_the_triangles_and_their_corners_stay_the_same(self):
        out, chunk, _ = split.split_glb(self.gltf, self.binary, self.size // 4)
        np.testing.assert_array_equal(corners(out, chunk), corners(self.gltf, self.binary))

    def test_each_piece_has_its_own_position_bounds(self):
        out, chunk, _ = split.split_glb(self.gltf, self.binary, self.size // 4)
        for piece in out["meshes"][0]["primitives"]:
            accessor = out["accessors"][piece["attributes"]["POSITION"]]
            values = split.read_accessor(out, chunk, piece["attributes"]["POSITION"])
            self.assertEqual(accessor["min"], values.min(0).tolist())
            self.assertEqual(accessor["max"], values.max(0).tolist())

    def test_the_image_bytes_survive_and_the_file_round_trips(self):
        out, chunk, _ = split.split_glb(self.gltf, self.binary, self.size // 4)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "scan.glb"
            split.write_glb(path, out, chunk)
            gltf, binary = split.read_glb(path)
        view = gltf["bufferViews"][gltf["images"][0]["bufferView"]]
        start = view["byteOffset"]
        self.assertEqual(binary[start : start + view["byteLength"]], IMAGE)
        np.testing.assert_array_equal(corners(gltf, binary), corners(self.gltf, self.binary))

    def test_a_small_primitive_is_left_alone(self):
        out, chunk, count = split.split_glb(self.gltf, self.binary, self.size * 2)
        self.assertEqual(count, 0)
        self.assertEqual(len(out["meshes"][0]["primitives"]), 1)
        np.testing.assert_array_equal(corners(out, chunk), corners(self.gltf, self.binary))


if __name__ == "__main__":
    unittest.main()
