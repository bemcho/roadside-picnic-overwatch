"""Tests for encode_surface_maps.py, run on synthetic sets.

python3 -m unittest tools/test_encode_surface_maps.py -v
"""

import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))

import encode_surface_maps as encoder  # noqa: E402
from test_prepare_asphalt_textures import ktx2_header  # noqa: E402

SIZE = 64
TILE_M = 2.0
HEIGHT_M = 0.1


def write_set(folder, name="plate", size=SIZE, **maps):
    """A baked set as the game's test writes it; `maps` replaces the flat ones."""
    flat = {
        "albedo": np.full((size, size, 3), 0.2),
        "height": np.full((size, size), 0.5),
        "roughness": np.full((size, size), 0.5),
        "occlusion": np.full((size, size), 1.0),
        "extra": np.zeros((size, size)),
    }
    for kind, values in {**flat, **maps}.items():
        np.save(folder / f"{name}_{kind}.npy", values.astype("<f4"))
    (folder / f"{name}.json").write_text(json.dumps({"tile_m": TILE_M, "height_m": HEIGHT_M}))


class SetMapsTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.folder = Path(scratch.name)

    def maps(self, **maps):
        write_set(self.folder, **maps)
        return {kind: np.asarray(image) for kind, image in encoder.set_maps(self.folder, "plate").items()}

    def test_the_surface_map_packs_occlusion_roughness_height_and_extra(self):
        values = {"occlusion": 0.2, "roughness": 0.4, "height": 0.6, "extra": 0.8}
        surface = self.maps(**{kind: np.full((SIZE, SIZE), v) for kind, v in values.items()})["surface"]
        self.assertEqual(surface.shape, (SIZE, SIZE, 4))
        self.assertEqual(surface[3, 5].tolist(), [51, 102, 153, 204])

    def test_the_albedo_is_stored_as_srgb(self):
        # Linear 0.21586 is sRGB 128 of 255; linear 128 of 255 would be 0.502.
        albedo = self.maps(albedo=np.full((SIZE, SIZE, 3), 0.21586))["albedo"]
        self.assertEqual(albedo[0, 0].tolist(), [128, 128, 128])

    def test_a_tileable_height_gives_a_tileable_normal_with_its_true_slope(self):
        phase = (np.arange(SIZE) + 0.5) / SIZE * 2 * np.pi
        height = np.tile(0.5 + 0.5 * np.sin(phase), (SIZE, 1))
        normal = self.maps(height=height)["normal"].astype(np.int32)

        steps = np.abs(np.diff(normal[..., 0], axis=1))
        seam = np.abs(normal[:, 0, 0] - normal[:, -1, 0])
        self.assertLessEqual(seam.max(), steps.max())
        # The steepest slope of the wave, in meters per meter.
        slope = HEIGHT_M / 2 * 2 * np.pi / TILE_M
        steepest = (slope / np.hypot(slope, 1) * 0.5 + 0.5) * 255
        self.assertAlmostEqual(normal[..., 0].max(), steepest, delta=1.5)

    def test_normal_green_points_up_the_texture(self):
        # A rise down the rows leans the normal up the texture.
        rows = (np.arange(SIZE) + 0.5) / SIZE * 2 * np.pi
        height = np.tile((0.5 + 0.5 * np.sin(rows))[:, None], (1, SIZE))
        self.assertGreater(self.maps(height=height)["normal"][0, 0, 1], 128)

    def test_maps_of_different_sizes_are_refused(self):
        write_set(self.folder, roughness=np.zeros((SIZE, SIZE // 2)))
        with self.assertRaises(ValueError):
            encoder.set_maps(self.folder, "plate")


@unittest.skipUnless(shutil.which("ctt"), "needs the ctt CLI")
class MainTest(unittest.TestCase):
    def test_every_set_becomes_three_ktx2_maps_with_mips_and_their_pngs(self):
        with tempfile.TemporaryDirectory() as scratch:
            baked, out, sources = (Path(scratch) / name for name in ("baked", "out", "sources"))
            baked.mkdir()
            for name in ("plate", "wall"):
                write_set(baked, name, size=16)
            encoder.main([str(baked), str(out), "--sources", str(sources)])

            names = [f"{s}_{m}" for s in ("plate", "wall") for m in ("albedo", "normal", "surface")]
            self.assertEqual(sorted(p.name for p in out.iterdir()), sorted(f"{n}.ktx2" for n in names))
            self.assertEqual(sorted(p.name for p in sources.iterdir()), sorted(f"{n}.png" for n in names))
            for name in names:
                _, width, height, levels = ktx2_header(out / f"{name}.ktx2")
                self.assertEqual((width, height, levels), (16, 16, 5), name)

    def test_an_empty_bake_folder_is_refused(self):
        with tempfile.TemporaryDirectory() as scratch:
            with self.assertRaises(SystemExit):
                encoder.main([scratch, f"{scratch}/out", "--sources", f"{scratch}/sources"])


if __name__ == "__main__":
    unittest.main()
