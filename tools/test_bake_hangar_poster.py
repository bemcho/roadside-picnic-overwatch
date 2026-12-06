"""Behavior checks for the baked hangar field-notes poster."""

import copy
import importlib.util
import io
from pathlib import Path
import unittest

from PIL import Image, ImageChops, ImageDraw


ROOT = Path(__file__).resolve().parents[1]
BAKER = ROOT / "tools" / "bake_hangar_poster.py"
TEXT = ROOT / "src" / "ui" / "text.rs"
POSTER = ROOT / "assets" / "textures" / "hangar" / "anomaly_signatures.jpg"


def fixture():
    return {
        "title": "FIELD NOTES",
        "subtitle": "THE ZONE / HARMONT",
        "labels": ("LOOK", "SOUND", "BEHAVIOUR"),
        "footer": "READ THE GROUND",
        "rows": [
            {
                "kind": kind,
                "name": f"ANOMALY {i}",
                "look": "A pale mark in the grass.",
                "sound": "A faint dry hiss.",
                "behaviour": "A thrown nut falls straight down.",
            }
            for i, kind in enumerate(
                (
                    "MosquitoBald", "MeatGrinder", "WitchsJelly", "BurningFluff",
                    "SilverCobweb", "MerryGhost", "Shadow", "Lightning",
                    "HeatPatch", "CrawlingShimmer",
                )
            )
        ],
    }


class HangarPosterBakeTests(unittest.TestCase):
    def baker(self):
        self.assertTrue(BAKER.is_file(), "the poster needs a reproducible bake")
        spec = importlib.util.spec_from_file_location("bake_hangar_poster", BAKER)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module

    def test_every_cell_of_the_real_copy_wraps_inside_its_row(self):
        """The committed copy must not overrun a row at the baker's own wrap rule."""
        baker = self.baker()
        data = baker.read_copy(TEXT)
        draw = ImageDraw.Draw(Image.new("RGB", baker.SIZE))
        body = baker.font("LiberationMono-Regular.ttf", 32)
        for row in data["rows"]:
            self.assertIn("its edge", row["sound"], f"{row['name']} must name its hush")
            cursor = 52
            for key in ("look", "sound", "behaviour"):
                lines = baker.wrap(draw, row[key], body, 775)
                self.assertTrue(lines, f"{row['name']} {key} is empty")
                cursor += 36 * len(lines)
                self.assertLessEqual(
                    cursor,
                    248,
                    f"{row['name']} {key} wraps to {len(lines)} lines and overruns its card",
                )
                cursor += 5

    def test_committed_texture_matches_the_current_poster_copy(self):
        baker = self.baker()
        self.assertTrue(POSTER.is_file(), "the game needs the baked texture")
        data = baker.read_copy(TEXT)
        image_bytes = baker.encode_jpeg(baker.render(data), data["source"])
        self.assertEqual(POSTER.read_bytes(), image_bytes, "rebake the changed copy")
        image = Image.open(io.BytesIO(image_bytes))
        self.assertEqual(image.mode, "RGB")
        self.assertGreaterEqual(image.width, 2048)
        self.assertGreaterEqual(image.height, 1400)
        self.assertEqual(image.width * 2, image.height * 3)

    def test_texture_records_the_source_copy_for_rust_tests(self):
        image = POSTER.read_bytes()
        self.assertEqual(image[:4], b"\xff\xd8\xff\xe0", "JPEG must retain its JFIF header")
        offset = 4 + int.from_bytes(image[4:6], "big")
        self.assertEqual(image[offset:offset + 2], b"\xff\xfe", "missing copy fingerprint")
        length = int.from_bytes(image[offset + 2:offset + 4], "big")
        copy_text = (
            TEXT.read_text(encoding="utf-8")
            .split('pub const ANOMALY_POSTER: &str = r#"', 1)[1]
            .split('"#;', 1)[0]
        )
        checksum = 0xCBF29CE484222325
        for byte in copy_text.encode("utf-8"):
            checksum = ((checksum ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
        self.assertEqual(
            image[offset + 4:offset + 2 + length],
            f"ANOMALY_POSTER_FNV1A64={checksum:016x}".encode(),
        )

    def test_every_card_reacts_to_changes_in_each_displayed_field(self):
        baker = self.baker()
        original = fixture()
        baseline = baker.render(original)
        for field in ("name", "look", "sound", "behaviour"):
            changed = copy.deepcopy(original)
            for row in changed["rows"]:
                row[field] = "REVISED " + row[field]
            difference = ImageChops.difference(baseline, baker.render(changed))
            for index in range(10):
                col, row = divmod(index, 5)
                region = (70 + col * 1160, 190 + row * 260,
                          1165 + col * 1160, 190 + (row + 1) * 260)
                self.assertIsNotNone(
                    difference.crop(region).getbbox(),
                    f"{field} for card {index + 1} was not drawn",
                )

    def test_text_that_cannot_fit_is_rejected_not_silently_clipped(self):
        baker = self.baker()
        data = fixture()
        data["rows"][3]["behaviour"] = "unbreakable" * 200
        with self.assertRaisesRegex(ValueError, "fit"):
            baker.render(data)

    def test_long_header_and_footer_are_not_clipped(self):
        baker = self.baker()
        for field in ("title", "subtitle", "footer"):
            with self.subTest(field=field):
                data = fixture()
                data[field] = "LONG " * 200
                with self.assertRaisesRegex(ValueError, "fit"):
                    baker.render(data)

    def test_long_field_labels_do_not_cover_the_observation(self):
        baker = self.baker()
        data = fixture()
        data["labels"] = ("LOOK " * 50, "SOUND", "BEHAVIOUR")
        with self.assertRaisesRegex(ValueError, "fit"):
            baker.render(data)


if __name__ == "__main__":
    unittest.main()
