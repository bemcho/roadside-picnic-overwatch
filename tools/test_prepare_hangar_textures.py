"""Tests for prepare_hangar_textures.py's shell grime mask, run on synthetic images.

python3 -m unittest tools/test_prepare_hangar_textures.py -v
"""

import io
import json
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))

import prepare_hangar_textures as hangar  # noqa: E402

HAS_CTT = shutil.which("ctt") is not None


def png_bytes(image):
    buffer = io.BytesIO()
    image.save(buffer, "PNG")
    return buffer.getvalue()


def glb(image_bytes, mime):
    """A GLB whose one material's base colour is `image_bytes`, stored as `mime`."""
    document = {
        "asset": {"version": "2.0"},
        "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
        "textures": [{"source": 0}],
        "images": [{"bufferView": 0, "mimeType": mime}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": len(image_bytes)}],
        "buffers": [{"byteLength": len(image_bytes)}],
    }
    text = json.dumps(document).encode()
    text += b" " * (-len(text) % 4)
    binary = image_bytes + bytes(-len(image_bytes) % 4)
    total = 12 + 8 + len(text) + 8 + len(binary)
    return (
        struct.pack("<4sII", b"glTF", 2, total)
        + struct.pack("<II", len(text), 0x4E4F534A) + text
        + struct.pack("<II", len(binary), 0x004E4942) + binary
    )


def ramp(size, low=60, high=200):
    """Grey sRGB, brightening to the right."""
    row = np.linspace(low, high, size).astype(np.uint8)
    return Image.fromarray(np.dstack([np.tile(row, (size, 1))] * 3))


def speckled(size, seed=3):
    """The ramp under fine, strong speckle: the scan's blotches and grain, in miniature."""
    noise = np.random.default_rng(seed).integers(-45, 46, (size, size)).astype(np.int16)
    grey = np.asarray(ramp(size), np.int16)[..., 0] + noise
    return Image.fromarray(np.dstack([np.clip(grey, 0, 255).astype(np.uint8)] * 3))


def encode_bc7(image, directory):
    """The KTX2 bytes `ctt` makes of `image`, the way the shell's textures are made."""
    png, ktx2 = directory / "in.png", directory / "out.ktx2"
    image.save(png)
    subprocess.run(
        ["ctt", str(png), "-o", str(ktx2), "-f", "bc7", "--ic", "srgb", "--mipmap", "--zstd=19"],
        check=True,
        capture_output=True,
    )
    return ktx2.read_bytes()


class GrimeMask(unittest.TestCase):
    def test_the_mask_is_one_channel_of_the_asked_size_in_unit_range(self):
        mask = hangar.grime_mask(speckled(256), 64)
        self.assertEqual(mask.shape, (64, 64))
        self.assertEqual(mask.dtype, np.float32)
        self.assertGreaterEqual(mask.min(), 0.0)
        self.assertLessEqual(mask.max(), 1.0)
        self.assertEqual(hangar.grime_mask(speckled(1024)).shape, (hangar.GRIME_SIZE,) * 2)

    def test_a_flat_colour_is_an_average_mask(self):
        mask = hangar.grime_mask(Image.new("RGB", (128, 128), (90, 100, 110)), 32)
        self.assertTrue(np.allclose(mask, 0.5, atol=1e-3))

    def test_the_slow_shading_stays_and_the_speckle_goes(self):
        mask = hangar.grime_mask(speckled(512), 128)
        # The ramp survives: darker on the left, lighter on the right, steadily.
        columns = mask.mean(axis=0)
        self.assertLess(columns[10], 0.2)
        self.assertGreater(columns[-10], 0.8)
        self.assertTrue(np.all(np.diff(columns[8:-8]) > -0.01))
        # The speckle does not: no row of the mask wobbles around its trend.
        trend = np.polyval(np.polyfit(np.arange(128), mask[64], 3), np.arange(128))
        self.assertLess(np.abs(mask[64] - trend)[8:-8].max(), 0.03)
        # Without the blur the same image would be noisy (the test's control).
        raw = hangar.to_linear(speckled(512)) @ np.asarray(hangar.LUMINANCE, np.float32)
        self.assertGreater(np.std(np.diff(raw[64])), 20 * np.std(np.diff(mask[64])))

    def test_the_average_is_half_whatever_the_scans_contrast(self):
        for low, high in ((100, 140), (20, 230)):
            mask = hangar.grime_mask(ramp(256, low, high), 64)
            self.assertAlmostEqual(float(mask.mean()), 0.5, delta=0.06, msg=(low, high))
            # The extremes use the whole range: about the top and bottom 2 % are clipped
            # (the luminance is not symmetric about its mean, so one end may stop short).
            self.assertTrue(mask.min() == 0.0 or mask.max() == 1.0, (low, high))
            self.assertGreater(float(mask.max() - mask.min()), 0.6, (low, high))

    def test_it_is_the_linear_luminance_of_the_colour(self):
        # Equal sRGB values, but green is far brighter than blue in the shader's `dot(base, LUMA)`.
        image = Image.new("RGB", (128, 128))
        image.paste((0, 200, 0), (0, 0, 64, 128))
        image.paste((0, 0, 200), (64, 0, 128, 128))
        mask = hangar.grime_mask(image, 32)
        self.assertGreater(mask[16, 2], mask[16, 29])


class ShellBaseColour(unittest.TestCase):
    def test_a_png_base_colour_is_read_from_the_glb(self):
        source = ramp(32)
        read = hangar.shell_base_colour(glb(png_bytes(source), "image/png"))
        self.assertEqual(read.size, source.size)
        self.assertTrue(np.array_equal(np.asarray(read), np.asarray(source)))

    def test_something_that_is_not_a_glb_is_refused(self):
        with self.assertRaises(ValueError):
            hangar.shell_base_colour(b"version https://git-lfs.github.com/spec/v1\n")

    def test_a_ktx2_that_is_not_bc7_is_refused(self):
        header = b"\xabKTX 20\xbb\r\n\x1a\n" + struct.pack("<9I", 37, 1, 4, 4, 0, 0, 1, 1, 0)
        with self.assertRaises(ValueError):
            hangar.decode_bc7_ktx2(header + bytes(80))

    @unittest.skipUnless(HAS_CTT, "needs the ctt CLI")
    def test_a_bc7_ktx2_base_colour_is_decoded_as_the_game_reads_it(self):
        source = ramp(64)
        with tempfile.TemporaryDirectory() as scratch:
            ktx2 = encode_bc7(source, Path(scratch))
        try:
            read = hangar.shell_base_colour(glb(ktx2, "image/ktx2"))
        except ImportError:
            self.skipTest("needs Python 3.14 or the zstandard module to read the texture")
        self.assertEqual(read.size, source.size)
        error = np.abs(np.asarray(read, np.int16) - np.asarray(source, np.int16))
        self.assertLess(error.mean(), 3.0)


@unittest.skipUnless(HAS_CTT, "needs the ctt CLI")
class BakeShellGrime(unittest.TestCase):
    def test_the_bake_writes_a_mipmapped_bc4_ktx2_of_the_mask_size(self):
        with tempfile.TemporaryDirectory() as scratch:
            scratch = Path(scratch)
            shell = scratch / "hangar.glb"
            shell.write_bytes(glb(png_bytes(speckled(128)), "image/png"))
            ktx2 = scratch / "out" / "shell_grime.ktx2"
            hangar.bake_shell_grime(shell, ktx2, sources=scratch / "sources")
            self.assertTrue((scratch / "sources" / "shell_grime.png").is_file())
            vk_format, _, width, height, _, _, _, levels = struct.unpack_from("<8I", ktx2.read_bytes(), 12)
        self.assertEqual(vk_format, 139)  # VK_FORMAT_BC4_UNORM_BLOCK
        self.assertEqual((width, height), (hangar.GRIME_SIZE,) * 2)
        self.assertEqual(levels, hangar.GRIME_SIZE.bit_length())  # down to 1 x 1


if __name__ == "__main__":
    unittest.main()
