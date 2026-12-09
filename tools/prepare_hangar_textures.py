"""Bake poured concrete and extract hangar reference swatches, and bake the shell's grime mask
(requires Pillow; the grime mask also numpy and the ctt CLI).

python3 tools/prepare_hangar_textures.py image_3.png image_2.png image_1.png \
    image_0.png assets/textures/base

The shell's grime mask (`--shell-grime`) replaces the lumps of the scan's colour on the procedural
walls (`shaders/cutaway.wesl`, `wall_surface`) with their slow shading. It is baked from the
runtime shell's own base colour, so it lies in the shell's UVs:

python3 tools/prepare_hangar_textures.py --shell-grime assets/models/hangar/medium/hangar.glb \
    assets/textures/hangar/shell_grime.ktx2 [--sources DIR]

Its one channel is the base colour's linear luminance, reduced to GRIME_SIZE px, blurred by
GRIME_BLUR of its width, divided by its mean and stretched so that its extremes (the 98th
percentile of the deviation) are 0 and 1, and the average is 0.5: the shader maps it to plus or
minus 15 % of the paint's tone. A BC4 KTX2 with a full mip chain; the PNG it is encoded from
goes to `--sources` (default: a temporary folder).
"""

import argparse
import io
import json
import math
import random
import struct
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image, ImageOps

from prepare_asphalt_textures import blur, encode_ktx2, to_linear
from prepare_terrain_textures import tileable


SIZE = 192
CONCRETE_SIZE = 512
GRIME_SIZE = 512  # px: the grime mask's side
GRIME_BLUR = 0.02  # sigma of its Gaussian blur, as a fraction of its width
GRIME_EXTREME = 98  # percentile of the deviation from the mean that maps to the mask's ends
GRIME_FLAT = 0.01  # a deviation under this is no shading at all: a flat colour stays a flat mask
LUMINANCE = (0.2126, 0.7152, 0.0722)
VK_FORMAT_BC7_UNORM, VK_FORMAT_BC7_SRGB = 145, 146
# Board, then source bounds of albedo, normal, roughness, metallic and AO.
SURFACES = {
    "wall": (
        2, (54, 647, 110, 759), (220, 647, 277, 759), (388, 647, 445, 759),
        (555, 647, 612, 759), (722, 647, 779, 759),
    ),
    "steel": (
        0, (47, 608, 91, 665), (216, 608, 260, 665), (384, 608, 428, 665),
        (550, 608, 594, 665), (717, 608, 761, 665),
    ),
}


def poured_concrete():
    """Seamless, slightly polished concrete without plate seams or painted marks."""
    rng = random.Random(0xC0C2E7E)
    size = CONCRETE_SIZE

    def noise(cells):
        samples = [rng.uniform(-1, 1) for _ in range(cells * cells)]
        pad = 2
        width = cells + 2 * pad
        field = Image.new("F", (width, width))
        field.putdata([
            samples[((y - pad) % cells) * cells + (x - pad) % cells]
            for y in range(width)
            for x in range(width)
        ])
        return field.resize(
            (size, size), Image.Resampling.BICUBIC, box=(pad, pad, pad + cells, pad + cells)
        ).getdata()

    albedo, arm, height = [], [], []
    for broad, mottle, grain, pores in zip(noise(5), noise(19), noise(73), noise(251)):
        grey = round(111 + 17 * broad + 10 * mottle + 5 * grain + 3 * pores)
        albedo.append((grey - 2, grey, grey + 2))
        arm.append((round(239 + 6 * grain + 4 * pores), round(137 + 24 * broad + 23 * mottle), 0))
        height.append(0.65 * mottle + 0.56 * grain + 0.16 * pores)

    normal = []
    for y in range(size):
        for x in range(size):
            nx = (height[y * size + (x - 1) % size] - height[y * size + (x + 1) % size]) * 0.22
            ny = (height[((y + 1) % size) * size + x] - height[((y - 1) % size) * size + x]) * 0.22
            length = math.sqrt(nx * nx + ny * ny + 1.0)
            normal.append(tuple(round((component / length + 1.0) * 127.5) for component in (nx, ny, 1.0)))

    for name, pixels in (("albedo", albedo), ("normal", normal), ("arm", arm)):
        image = Image.new("RGB", (size, size))
        image.putdata(pixels)
        yield image, "concrete_" + name


def glb_chunks(data):
    """(json, binary) of a GLB: the glTF document and its binary buffer."""
    magic, version = struct.unpack_from("<4sI", data)
    if (magic, version) != (b"glTF", 2):
        raise ValueError("Expected a glTF 2.0 binary")
    document, binary, offset = None, b"", 12
    while offset < len(data):
        length, kind = struct.unpack_from("<II", data, offset)
        chunk = data[offset + 8 : offset + 8 + length]
        if kind == 0x4E4F534A:
            document = json.loads(chunk)
        elif kind == 0x004E4942:
            binary = chunk
        offset += 8 + length
    if document is None:
        raise ValueError("The GLB has no JSON chunk")
    return document, binary


def zstd_decompress(data, size):
    """Zstandard decompression of one KTX2 level: the standard library's (Python 3.14), else `zstandard`."""
    try:
        from compression import zstd
    except ImportError:
        import zstandard

        return zstandard.ZstdDecompressor().decompress(data, max_output_size=size)
    return zstd.decompress(data)


def decode_bc7_ktx2(data):
    """RGBA image of the first (largest) level of a BC7 KTX2, through a DDS header Pillow reads."""
    ident, vk_format, _, width, height, depth, layers, faces, _, scheme = struct.unpack_from("<12s9I", data)
    if ident != b"\xabKTX 20\xbb\r\n\x1a\n":
        raise ValueError("Not a KTX2 file")
    if vk_format not in (VK_FORMAT_BC7_UNORM, VK_FORMAT_BC7_SRGB) or scheme not in (0, 2):
        raise ValueError(f"Only BC7 KTX2, plain or zstd, is read (format {vk_format}, scheme {scheme})")
    if depth or layers or faces != 1:
        raise ValueError("Only a plain 2D KTX2 is read")
    offset, length, raw_length = struct.unpack_from("<3Q", data, 80)  # the first level index entry
    blocks = data[offset : offset + length]
    if scheme == 2:
        blocks = zstd_decompress(blocks, raw_length)
    dxgi = 99 if vk_format == VK_FORMAT_BC7_SRGB else 98
    header = b"DDS " + struct.pack("<7I", 124, 0x81007, height, width, len(blocks), 0, 1) + bytes(44)
    header += struct.pack("<2I4s5I", 32, 4, b"DX10", 0, 0, 0, 0, 0) + struct.pack("<5I", 0x1000, 0, 0, 0, 0)
    header += struct.pack("<5I", dxgi, 3, 0, 1, 0)  # a 2D texture
    image = Image.open(io.BytesIO(header + blocks))
    image.load()
    return image.convert("RGB")


def shell_base_colour(glb):
    """The shell's base colour image (sRGB RGB), from the GLB's first material."""
    document, binary = glb_chunks(glb)
    material = document["materials"][0]["pbrMetallicRoughness"]
    texture = document["textures"][material["baseColorTexture"]["index"]]
    image = document["images"][texture["source"]]
    view = document["bufferViews"][image["bufferView"]]
    start = view.get("byteOffset", 0)
    data = binary[start : start + view["byteLength"]]
    if image.get("mimeType") == "image/ktx2":
        return decode_bc7_ktx2(data)
    return Image.open(io.BytesIO(data)).convert("RGB")


def grime_mask(base_colour, size=GRIME_SIZE):
    """float32 (size, size) in 0..1, 0.5 on average: the base colour's slow luminance.

    Linear luminance (the shader's `dot(base, LUMA)`), area-averaged to `size`, blurred, divided
    by its mean, then its deviation from 1 stretched so that the GRIME_EXTREME-th percentile of
    it reaches the ends of the range: whatever the scan's contrast, the shader's +-15 % is used (unless the scan is flat: GRIME_FLAT).
    """
    linear = to_linear(base_colour) @ np.asarray(LUMINANCE, np.float32)
    reduced = np.asarray(Image.fromarray(linear).resize((size, size), Image.Resampling.BOX), np.float32)
    slow = blur(reduced, GRIME_BLUR * size)
    deviation = slow / max(float(slow.mean()), 1e-6) - 1.0
    extreme = max(float(np.percentile(np.abs(deviation), GRIME_EXTREME)), GRIME_FLAT)
    return np.clip(0.5 + 0.5 * deviation / extreme, 0.0, 1.0).astype(np.float32)


def bake_shell_grime(glb, ktx2, sources=None):
    """Writes the grime mask of the shell GLB `glb` as the BC4 KTX2 `ktx2`."""
    mask = grime_mask(shell_base_colour(glb.read_bytes()))
    grey = np.round(mask * 255).astype(np.uint8)
    with tempfile.TemporaryDirectory() as scratch:
        png = (sources or Path(scratch)) / "shell_grime.png"
        png.parent.mkdir(parents=True, exist_ok=True)
        Image.fromarray(np.dstack([grey] * 3)).save(png)
        ktx2.parent.mkdir(parents=True, exist_ok=True)
        encode_ktx2(png, ktx2, "depth")  # one channel, read as red: BC4, linear, mipmapped


def build(boards, output):
    def sample(index, box, mode="RGB", seamless=True):
        image = boards[index].crop(box).convert(mode).resize((SIZE, SIZE), Image.Resampling.LANCZOS)
        return tileable(image) if seamless else image

    def save(image, name):
        image.save(output / f"{name}.png", optimize=True)

    for image, name in poured_concrete():
        save(image, name)

    for name, (board, albedo, normal, roughness, metallic, ao) in SURFACES.items():
        save(sample(board, albedo), name + "_albedo")
        save(sample(board, normal), name + "_normal")
        rough = sample(board, roughness, "L").point(lambda x: round(46 + x * 0.74))
        metal = sample(board, metallic, "L")
        ambient = sample(board, ao, "L").point(lambda x: round(78 + x * 0.69))
        save(Image.merge("RGB", (ambient, rough, metal)), name + "_arm")

    save(sample(3, (11, 579, 45, 625)), "grate_albedo")
    wear = sample(3, (523, 930, 617, 992), "L")
    save(ImageOps.colorize(wear, "#603c1d", "#e7ae31"), "yellow_albedo")
    clean = ImageOps.colorize(wear, "#644721", "#f7ba36")
    dark = ImageOps.colorize(wear, "#191718", "#3c3631")
    mask = Image.new("L", (SIZE, SIZE))
    mask.putdata([255 if ((x + y) % SIZE) < SIZE // 2 else 0 for y in range(SIZE) for x in range(SIZE)])
    save(Image.composite(clean, dark, mask), "hazard_albedo")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("paths", nargs="*", type=Path, metavar="BOARD... OUTPUT")
    parser.add_argument(
        "--shell-grime", nargs=2, type=Path, metavar=("GLB", "KTX2"),
        help="bake the shell's grime mask from GLB's base colour to KTX2, instead of the swatches",
    )
    parser.add_argument("--sources", type=Path, help="folder for the grime mask's source PNG")
    args = parser.parse_args()
    if args.shell_grime:
        bake_shell_grime(*args.shell_grime, sources=args.sources)
        raise SystemExit
    if len(args.paths) != 5:
        parser.error("Expected four 1024 x 1024 reference sheets and an output folder")
    *board_paths, output = args.paths
    boards = [Image.open(path).convert("RGB") for path in board_paths]
    if any(board.size != (1024, 1024) for board in boards):
        parser.error("Expected four 1024 x 1024 reference sheets")
    output.mkdir(parents=True, exist_ok=True)
    build(boards, output)
