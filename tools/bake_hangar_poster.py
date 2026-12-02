#!/usr/bin/env python3
"""Bake the hangar's original field-notes poster from src/ui/text.rs.

Run from the repository root: python3 tools/bake_hangar_poster.py [--check]
Requires Pillow and the Liberation Mono regular and bold fonts.
"""

import argparse
import io
import math
from pathlib import Path
import random
import re
import sys

from PIL import Image, ImageDraw, ImageFont


COPY = Path("src/ui/text.rs")
OUTPUT = Path("assets/textures/hangar/anomaly_signatures.jpg")
FONT_DIR = Path("/usr/share/fonts/truetype/liberation")
KINDS = (
    "MosquitoBald",
    "MeatGrinder",
    "WitchsJelly",
    "BurningFluff",
    "SilverCobweb",
    "MerryGhost",
    "Shadow",
    "Lightning",
    "HeatPatch",
    "CrawlingShimmer",
)

SIZE = (2400, 1600)
INK = (50, 47, 42)
FADED_INK = (94, 83, 68)
RED = (131, 57, 48)
BLUE = (91, 112, 115)


def read_copy(path):
    source = path.read_text(encoding="utf-8")
    match = re.search(
        r'pub const ANOMALY_POSTER: &str = r#"(.*?)"#;', source, re.DOTALL
    )
    if not match:
        raise ValueError("ANOMALY_POSTER is missing from ui/text.rs")
    source_copy = match.group(1)
    lines = [line.strip() for line in source_copy.splitlines() if line.strip()]
    if len(lines) != 14:
        raise ValueError("the poster needs a heading, labels, ten rows and a footer")
    title, subtitle = lines[:2]
    labels = tuple(lines[2].split("|"))
    if len(labels) != 3 or not all(labels):
        raise ValueError("the poster needs three column labels")
    rows = []
    for line in lines[3:-1]:
        fields = line.split("|")
        if len(fields) != 5 or not all(field.strip() for field in fields):
            raise ValueError("each poster row needs its kind, name and three tells")
        rows.append(dict(zip(("kind", "name", "look", "sound", "behaviour"), fields)))
    if {row["kind"] for row in rows} != set(KINDS) or len(rows) != len(KINDS):
        raise ValueError("the poster needs each anomaly kind exactly once")
    return {
        "title": title,
        "subtitle": subtitle,
        "labels": labels,
        "footer": lines[-1],
        "rows": rows,
        "source": source_copy,
    }


def font(name, size):
    return ImageFont.truetype(str(FONT_DIR / name), size)


def wrap(draw, text, face, width):
    lines = []
    current = ""
    for word in text.split():
        candidate = f"{current} {word}".strip()
        if draw.textlength(candidate, font=face) <= width:
            current = candidate
        else:
            if not current or draw.textlength(word, font=face) > width:
                raise ValueError(f"text does not fit: {word[:30]}")
            lines.append(current)
            current = word
    if current:
        lines.append(current)
    return lines


def single_line(draw, position, text, face, color, width):
    if not text or "\n" in text or draw.textlength(text, font=face) > width:
        raise ValueError(f"text does not fit: {text[:30]}")
    draw.text(position, text, font=face, fill=color)


def sketch(draw, kind, x, y):
    """Small original ink observations, not symbols copied from a game."""
    def line(points, fill=INK, width=3):
        draw.line([(x + px, y + py) for px, py in points], fill=fill, width=width)

    def ellipse(box, fill=None, outline=INK, width=3):
        left, top, right, bottom = box
        draw.ellipse((x + left, y + top, x + right, y + bottom),
                     fill=fill, outline=outline, width=width)

    if kind == "MosquitoBald":
        line([(5, 115), (140, 115)])
        for i in range(7):
            bx = 17 + 18 * i
            lean = -18 if i < 3 else 18
            line([(bx, 115), (bx + lean, 108), (bx + lean * 1.4, 103)])
        ellipse((65, 38, 77, 50), fill=FADED_INK)
        line([(71, 58), (71, 91)], RED)
        line([(62, 82), (71, 92), (80, 82)], RED)
        draw.arc((x + 25, y + 97, x + 120, y + 131), 180, 360, fill=FADED_INK, width=2)
    elif kind == "MeatGrinder":
        for i in range(5):
            line([(42 + i * 5, 120), (22 + i * 7, 94), (106 - i * 4, 65),
                  (32 + i * 5, 37), (94 - i * 5, 13)])
        for i in range(5):
            line([(30 + i * 21, 132), (20 + i * 22, 126), (13 + i * 22, 119)],
                 fill=FADED_INK, width=2)
    elif kind == "WitchsJelly":
        draw.arc((x + 4, y + 75, x + 145, y + 140), 0, 180, fill=INK, width=3)
        line([(4, 107), (18, 92), (33, 99), (47, 84), (63, 96), (81, 87),
              (98, 97), (113, 90), (145, 107)])
        for bx, by, r in [(32, 54, 8), (83, 44, 13), (118, 65, 6)]:
            ellipse((bx - r, by - r, bx + r, by + r), outline=FADED_INK, width=2)
        line([(48, 71), (42, 59), (51, 41), (55, 58), (61, 64)], BLUE)
        line([(105, 78), (99, 66), (105, 52), (110, 67)], BLUE)
    elif kind == "BurningFluff":
        for cx, cy in [(32, 32), (91, 25), (63, 65), (123, 82), (25, 102), (82, 122)]:
            ellipse((cx - 3, cy - 3, cx + 3, cy + 3), fill=INK, width=1)
            for dx, dy in [(13, 0), (0, 13), (9, 9), (9, -9)]:
                line([(cx - dx, cy - dy), (cx + dx, cy + dy)], FADED_INK, 2)
        line([(4, 58), (25, 54), (39, 57)], BLUE, 2)
        line([(92, 111), (118, 105), (141, 109)], BLUE, 2)
    elif kind == "SilverCobweb":
        center = (73, 22)
        ends = [(8, 118), (35, 136), (73, 139), (111, 136), (140, 118)]
        for end in ends:
            line([center, end], FADED_INK, 2)
        for fraction in (0.34, 0.58, 0.8):
            points = [(center[0] + (ex - center[0]) * fraction,
                       center[1] + (ey - center[1]) * fraction) for ex, ey in ends]
            line(points, BLUE, 2)
        line([(8, 118), (140, 118)], INK, 2)
    elif kind == "MerryGhost":
        line([(16, 128), (117, 128), (136, 136), (27, 136), (16, 128)])
        line([(30, 121), (126, 112), (136, 119), (38, 130)])
        for i in range(4):
            line([(25 + i * 4, 107 - i * 6), (119 - i * 5, 94 - i * 8),
                  (34 + i * 8, 78 - i * 8), (103 - i * 8, 61 - i * 8)])
        line([(117, 40), (136, 32), (145, 35)], RED, 2)
    elif kind == "Shadow":
        ellipse((12, 72, 72, 125), fill=(84, 78, 70), width=3)
        ellipse((26, 84, 58, 113), fill=(219, 209, 181), width=2)
        draw.polygon([(x + 63, y + 94), (x + 143, y + 69),
                      (x + 141, y + 95), (x + 65, y + 118)], fill=(108, 99, 84))
        ellipse((113, 13, 135, 35), outline=RED, width=2)
        for dx, dy in [(-14, 0), (14, 0), (0, -14), (0, 14)]:
            line([(124 + dx * 1.1, 24 + dy * 1.1),
                  (124 + dx * 1.5, 24 + dy * 1.5)], RED, 2)
    elif kind == "Lightning":
        line([(15, 135), (15, 68)], FADED_INK)
        line([(130, 135), (130, 68)], FADED_INK)
        line([(15, 72), (39, 51), (55, 63), (71, 28), (78, 53),
              (99, 43), (108, 62), (130, 72)], RED, 4)
        for i in range(3):
            line([(28 + i * 5, 126), (62 + i * 3, 119), (103 + i * 4, 128)], BLUE, 2)
        for cx, cy in [(38, 23), (111, 24), (10, 43)]:
            line([(cx - 5, cy), (cx + 5, cy)], RED, 2)
            line([(cx, cy - 5), (cx, cy + 5)], RED, 2)
    elif kind == "HeatPatch":
        line([(6, 116), (30, 105), (58, 113), (87, 103), (143, 116)])
        for points in [[(28, 107), (38, 124), (31, 136)], [(67, 110), (60, 127),
                       (75, 135)], [(103, 106), (94, 122), (108, 136)]]:
            line(points, FADED_INK, 2)
        for start in (35, 72, 109):
            points = [(start + math.sin(i * 0.7) * 7, 92 - i * 8) for i in range(9)]
            line(points, RED, 2)
    elif kind == "CrawlingShimmer":
        draw.arc((x + 20, y + 30, x + 113, y + 124), 20, 330, fill=BLUE, width=3)
        draw.arc((x + 26, y + 35, x + 107, y + 119), 200, 125, fill=FADED_INK, width=2)
        line([(7, 80), (0, 75), (8, 70)], RED, 2)
        line([(128, 80), (142, 80), (135, 75)], RED, 2)
        ellipse((54, 58, 83, 87), outline=INK, width=2)
        line([(68, 64), (68, 73), (75, 77)], INK, 2)
    else:
        raise ValueError(f"no field sketch for {kind}")


def render(copy):
    if len(copy["rows"]) != 10 or len(copy["labels"]) != 3:
        raise ValueError("the poster needs ten rows and three labels")
    image = Image.new("RGB", SIZE, (63, 60, 51))
    draw = ImageDraw.Draw(image)
    draw.rectangle((30, 30, 2370, 1570), fill=(94, 86, 69))
    draw.rectangle((46, 46, 2354, 1554), fill=(219, 209, 181),
                   outline=(131, 117, 91), width=5)

    rng = random.Random(1971)
    for _ in range(6500):
        x, y = rng.randrange(53, 2347), rng.randrange(53, 1547)
        shade = rng.choice([(210, 199, 171), (215, 205, 178), (225, 215, 187)])
        draw.line((x, y, x + rng.randrange(1, 5), y), fill=shade)
    draw.line((100, 177, 2300, 177), fill=RED, width=4)
    draw.line((1200, 194, 1200, 1491), fill=(169, 153, 125), width=3)
    for x in (74, 2326):
        for y in (73, 1527):
            draw.ellipse((x - 10, y - 10, x + 10, y + 10), fill=(96, 90, 77))
            draw.ellipse((x - 5, y - 5, x + 3, y + 3), fill=(191, 181, 154))

    title = font("LiberationMono-Bold.ttf", 62)
    subtitle = font("LiberationMono-Regular.ttf", 24)
    heading = font("LiberationMono-Bold.ttf", 34)
    label = font("LiberationMono-Bold.ttf", 21)
    body = font("LiberationMono-Regular.ttf", 32)
    single_line(draw, (105, 64), copy["title"], title, INK, 2190)
    single_line(draw, (107, 140), copy["subtitle"], subtitle, FADED_INK, 2190)
    single_line(draw, (105, 1510), copy["footer"], subtitle, FADED_INK, 2190)
    for caption in copy["labels"]:
        if not caption or "\n" in caption or draw.textlength(caption, font=label) > 120:
            raise ValueError(f"label does not fit: {caption[:30]}")

    for index, row in enumerate(copy["rows"]):
        col, slot = divmod(index, 5)
        x, y = 70 + col * 1160, 190 + slot * 260
        draw.line((x + 16, y + 252, x + 1086, y + 252),
                  fill=(172, 155, 128), width=2)
        sketch(draw, row["kind"], x + 17, y + 50)
        text_x = x + 185
        name = f"{index + 1:02d} / {row['name']}"
        if draw.textlength(name, font=heading) > 895:
            raise ValueError(f"heading does not fit: {row['name']}")
        draw.text((text_x, y + 9), name, font=heading, fill=INK)
        cursor = y + 52
        for caption, key in zip(copy["labels"], ("look", "sound", "behaviour")):
            lines = wrap(draw, row[key], body, 775)
            if not lines or cursor + 36 * len(lines) > y + 248:
                raise ValueError(f"{row['name']} {caption} does not fit")
            draw.text((text_x, cursor + 3), caption, font=label, fill=RED)
            for text in lines:
                draw.text((text_x + 130, cursor), text, font=body, fill=INK)
                cursor += 36
            cursor += 5
    return image


def encode_jpeg(image, source):
    out = io.BytesIO()
    image.save(out, format="JPEG", quality=96, subsampling=0, optimize=True)
    checksum = 0xCBF29CE484222325
    for byte in source.encode("utf-8"):
        checksum = ((checksum ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    comment = f"ANOMALY_POSTER_FNV1A64={checksum:016x}".encode("ascii")
    jpeg = out.getvalue()
    if jpeg[:4] != b"\xff\xd8\xff\xe0":
        raise ValueError("the poster JPEG has no JFIF header")
    offset = 4 + int.from_bytes(jpeg[4:6], "big")
    return (
        jpeg[:offset]
        + b"\xff\xfe"
        + (len(comment) + 2).to_bytes(2, "big")
        + comment
        + jpeg[offset:]
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail if the baked image is stale")
    args = parser.parse_args()
    copy = read_copy(COPY)
    baked = encode_jpeg(render(copy), copy["source"])
    if args.check:
        if not OUTPUT.is_file() or OUTPUT.read_bytes() != baked:
            print(f"{OUTPUT} is missing or stale; rerun the bake", file=sys.stderr)
            return 1
        print(f"{OUTPUT} matches {COPY}")
    else:
        OUTPUT.write_bytes(baked)
        print(f"wrote {OUTPUT} ({len(baked)} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
