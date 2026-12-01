"""Tests for build_far_plant_lods.py: the sizes it reads from the game and the budget formula.

python3 -m unittest tools/test_build_far_plant_lods.py -v
"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import build_far_plant_lods as lods  # noqa: E402


class PlantScales(unittest.TestCase):
    def test_every_species_gets_its_kinds_largest_scale(self):
        scales = lods.plant_scales(lods.PLANTS_RS, lods.ASSETS_RS)
        shipped = {path.stem for path in (lods.PLANTS / "low").glob("*.glb")}
        self.assertEqual(set(scales), shipped)
        self.assertEqual(scales["drygrass"], 1.08)
        self.assertEqual(scales["hogweed"], 1.92)
        # The crawl hole's thicket grows shrubs and thornbushes to THICKET_BUSH's top.
        self.assertEqual(scales["juniper"], 2.5)
        self.assertEqual(scales["thornbush"], 2.5)


class Budget(unittest.TestCase):
    def test_budget_grows_with_projected_area_above_the_floor(self):
        big = lods.budget(2.5, [1.0, 1.0, 1.0], 30.0)
        self.assertGreater(big, lods.FLOOR)
        # Twice the scale is four times the area, so four times the triangles.
        self.assertAlmostEqual(lods.budget(5.0, [1.0, 1.0, 1.0], 30.0) / big, 4.0, places=2)
        # Seen from farther away, the same plant covers fewer pixels.
        self.assertLess(lods.budget(2.5, [1.0, 1.0, 1.0], 40.0), big)

    def test_small_weeds_keep_the_floor(self):
        self.assertEqual(lods.budget(0.5, [0.2, 0.5, 0.2], 30.0), lods.FLOOR)

    def test_every_shipped_species_has_a_budget(self):
        table = lods.budgets()
        self.assertEqual(len(table), 15)
        self.assertTrue(all(triangles >= lods.FLOOR for _, triangles in table.values()))

    def test_denser_species_get_their_multiple_of_the_pixel_budget(self):
        extent = [1.0, 1.0, 1.0]
        plain = lods.budget(2.5, extent, 30.0)
        self.assertAlmostEqual(lods.budget(2.5, extent, 30.0, denser=2) / plain, 2.0, places=2)
        table = lods.budgets()
        # The shrub and the thornbush outgrow the bigger bushes once doubled.
        self.assertGreater(table["thornbush"][1], table["wormwood"][1])
        self.assertGreater(table["shrub"][1], table["wormwood"][1])


if __name__ == "__main__":
    unittest.main()
