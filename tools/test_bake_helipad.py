"""Tests for bake_helipad.py, run on a synthetic concrete set.

python3 -m unittest tools/test_bake_helipad.py -v
"""

import sys
import tempfile
import unittest
from pathlib import Path

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))

import bake_helipad as pad  # noqa: E402

SIZE = 128  # a pad image of this size: a tile is round(128 * 4 / 26) = 20 px
SOURCE = 80  # the synthetic concrete tile's side in px: four to a pad texel, a whole number


def write(path, values):
    Image.fromarray(np.round(np.clip(values, 0, 1) * 255).astype(np.uint8)).save(path)


def write_set(folder, albedo=0.5, normal=(0.0, 0.0, 1.0), ao=0.9, roughness=0.8):
    """A flat concrete set: a constant colour, normal and surface (R AO, G roughness, B height, A cracks)."""
    rng = np.random.default_rng(3)
    grain = rng.random((SOURCE, SOURCE, 1)) * 0.2
    write(folder / "concrete_albedo.png", np.broadcast_to(albedo + grain, (SOURCE, SOURCE, 3)))
    write(folder / "concrete_normal.png", np.broadcast_to(np.array(normal) * 0.5 + 0.5, (SOURCE, SOURCE, 3)))
    surface = np.broadcast_to(np.array([ao, roughness, 0.7, 1.0]), (SOURCE, SOURCE, 4))
    write(folder / "concrete_surface.png", surface)


class TilingTest(unittest.TestCase):
    def test_a_tile_covers_four_metres_of_the_pad(self):
        # 2048 px over 26 m: 4 m is 315 px (a 13 mm texel), where the old plates took 8 tiles.
        self.assertEqual(pad.tile_px(2048), 315)
        self.assertEqual(pad.SIZE, 2048)
        self.assertAlmostEqual(pad.PAD_SIDE / pad.SIZE, 0.0127, places=4)

    def test_the_tiling_repeats_seamlessly_every_tile(self):
        tile = np.random.default_rng(1).random((20, 20, 3)).astype(np.float32)
        image = pad.tiled(tile, SIZE)
        self.assertEqual(image.shape, (SIZE, SIZE, 3))
        self.assertTrue(np.array_equal(image[:20, :20], tile))
        self.assertTrue(np.array_equal(image[:, 20:40], image[:, :20][:, : image[:, 20:40].shape[1]]))
        self.assertTrue(np.array_equal(image[40:60], image[:20]))

    def test_the_filter_averages_in_linear_light(self):
        # Black and white texels average to mid grey in linear light, 0.735 as sRGB, not 0.5.
        checker = np.zeros((4, 4, 1), dtype=np.float32)
        checker[::2, ::2] = 1.0
        checker[1::2, 1::2] = 1.0
        mean = pad.linear_to_srgb(pad.reduced(pad.srgb_to_linear(checker), 1))
        self.assertAlmostEqual(float(mean[0, 0, 0]), 0.735, places=2)

    def test_the_srgb_curve_round_trips(self):
        values = np.linspace(0, 1, 11)
        self.assertTrue(np.allclose(pad.linear_to_srgb(pad.srgb_to_linear(values)), values, atol=1e-6))


class MapsTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.folder = Path(scratch.name)

    def test_opposed_slopes_average_to_a_level_surface(self):
        # Half the tile leans +x and half -x: filtered to the pad's texel it is flat, and unit length.
        left = np.array([0.6, 0.0, 0.8]) * 0.5 + 0.5
        right = np.array([-0.6, 0.0, 0.8]) * 0.5 + 0.5
        halves = np.empty((SOURCE, SOURCE, 3))
        halves[:, ::2], halves[:, 1::2] = left, right
        write(self.folder / "concrete_normal.png", halves)
        normal = pad.concrete_normal(self.folder, SIZE) * 2.0 - 1.0
        self.assertTrue(np.allclose(np.linalg.norm(normal, axis=2), 1.0, atol=0.02))
        self.assertTrue(np.all(normal[..., 2] > 0.97))
        self.assertLess(float(np.abs(normal[..., 0]).max()), 0.1)

    def test_the_surface_keeps_ao_and_roughness_and_has_no_metal(self):
        write_set(self.folder)
        surface = pad.concrete_surface(self.folder, SIZE)
        self.assertEqual(surface.shape, (SIZE, SIZE, 3))
        self.assertTrue(np.allclose(surface[..., 0], 0.9, atol=0.01))
        self.assertTrue(np.allclose(surface[..., 1], 0.8, atol=0.01))
        # The source's blue is the height map, not metal: the pad's material multiplies it in.
        self.assertEqual(float(surface[..., 2].max()), 0.0)

    def test_the_baked_pad_is_concrete_under_the_markings(self):
        write_set(self.folder, ao=0.8)
        output = self.folder / "pad"
        pad.bake(self.folder, output, SIZE)
        names = [f"pad_{name}.png" for name in ("albedo", "normal", "surface")]
        self.assertEqual(sorted(path.name for path in output.iterdir()), names)
        albedo, normal, surface = (np.asarray(Image.open(output / name), dtype=np.float32) / 255 for name in names)
        for image in (albedo, normal, surface):
            self.assertEqual(image.shape, (SIZE, SIZE, 3))
        # The middle of the pad is bare concrete (inside the ring, off the H): its AO is the set's.
        corner = SIZE // 2 - SIZE // 5
        self.assertAlmostEqual(float(surface[corner, corner, 0]), 0.8, places=1)
        # Paint is matte, never metallic, wherever the concrete's own roughness is.
        self.assertEqual(float(surface[..., 2].max()), 0.0)
        # The border stripe, 0.48 of the side from the middle, is mostly white paint, brighter than the concrete.
        stripe = albedo[SIZE // 2, int(SIZE * (0.5 + 0.48))]
        self.assertGreater(float(stripe.mean()), float(albedo[corner, corner].mean()) + 0.05)
        # The normals stay the concrete's: flat.
        self.assertTrue(np.allclose(normal, [0.5, 0.5, 1.0], atol=0.02))


class MarkingsTest(unittest.TestCase):
    def test_the_markings_are_where_they_were(self):
        white, yellow = pad.markings(SIZE)
        middle = SIZE // 2
        # A white H bar in the middle, the yellow ring 0.35 out, the white border 0.48 out.
        self.assertEqual(float(white[middle, middle]), 1.0)
        self.assertEqual(float(yellow[middle, middle]), 0.0)
        self.assertEqual(float(yellow[middle, int(SIZE * 0.85)]), 1.0)
        self.assertEqual(float(white[middle, int(SIZE * 0.98)]), 1.0)

    def test_the_wear_is_seeded_and_chips_a_share_of_the_paint(self):
        first, second = pad.wear(SIZE), pad.wear(SIZE)
        self.assertTrue(np.array_equal(first, second))
        chipped = float((first < 0.5).mean())
        self.assertTrue(0.05 < chipped < 0.4, chipped)


if __name__ == "__main__":
    unittest.main()
