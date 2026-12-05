"""Bake where the painted map draws each Zone site, and where its own marks must stay, for the map.

python3 tools/bake_site_covers.py src/world/site_covers.rs [--preview out.png]

`doc/Roadside_map.jpg` paints some sites as an icon and a name (the Garage's building, "Old Factory
Ruins", "The Marsh / Swamp"), and the sites' world centres do not lie under that art. BOXES below were
measured once by eye on enlarged crops of the jpg with a pixel grid: one rectangle per painted site
(two where one box would cut a neighbouring painted label, as at the Golden Sphere, whose icon sits
beside the base map's "Meat Grinder" label), in map pixels (x0, y0, x1, y1), keyed by the site's index in
`LANDMARKS` (`world/sites.rs`). A site the map paints nothing for has no row. The script checks that no box's edge cuts through ink (a glyph or
the icon's outline would show through the cover), writes the Rust table that `ui/map.rs` sizes its
cover nodes from, and with --preview draws the boxes on the map for review. Run once; nothing is
measured at load or per frame. Requires Pillow and NumPy.

AUTHORED_MARKS is the other half of the ruling (user, 2026-12-05): the base map's own marks stay
painted from the first frame -- the "Meat Grinder" label and the yellow lightning triangle at the
quarry rim (Chapter 4's annotations, which sit with the red story route), the lettering "THE QUARRY"
and the Ridge's painted peaks (terrain art, not site icons). So no cover may reach their ink: the
script fails rather than bake a table that smokes one of them over, and the same rectangles go into
`src/world/site_covers.rs` for the gate (`world/sites.rs`, test
`no_site_cover_hides_an_authored_base_map_mark`), which keeps a hand-added cover honest even when
this script is not rerun.
"""

import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

MAP = Path(__file__).resolve().parent.parent / "doc" / "Roadside_map.jpg"

# (index in LANDMARKS, name, (x0, y0, x1, y1)), in index order
BOXES = [
    (9, "Abandoned Suburbs", (498, 545, 602, 590)),
    (11, "Abandoned Suburbs (north)", (481, 181, 585, 226)),
    (14, "Broken Asphalt Highway", (600, 322, 736, 366)),
    (15, "Old Factory Ruins", (620, 228, 724, 275)),
    (19, "The Garage", (730, 207, 841, 315)),
    (24, "The Marsh / Swamp (Witches' Jelly)", (740, 514, 921, 578)),
    (26, "Railway Embankment", (858, 340, 977, 386)),
    (29, "Hills / Ridge", (974, 165, 1088, 193)),
    # The icon box starts right of the base map's "Meat Grinder" label (x 1148-1208, y 305-345), which
    # AUTHORED_MARKS keeps painted; the name's box lies below that label and reaches left to cover "THE".
    (31, "The Golden Sphere (icon)", (1208, 300, 1300, 349)),
    (31, "The Golden Sphere (name)", (1180, 352, 1300, 403)),
]

# The base map's own marks, which stay painted from the start (user ruling 2026-12-05), as the same
# kind of map-pixel rectangle. No cover may reach their ink; the peaks' box is the drawn mountains.
AUTHORED_MARKS = [
    ("the Meat Grinder label", (1148, 305, 1208, 345)),
    ("the lightning triangle", (1075, 323, 1108, 350)),
    ("THE QUARRY title", (1168, 90, 1312, 116)),
    ("the Ridge peaks", (980, 194, 1116, 456)),
]

INK = 110  # grey level below which a pixel is ink
MAX_INK_ON_EDGE = 0.15  # share of a box edge that may be ink (map lines pass through) before it cuts a glyph
MIN_MARK_INK = 100  # pixels of art a kept mark's box must hold, so a mistyped box cannot pass by holding nothing


def edge_ink(gray, box):
    x0, y0, x1, y1 = box
    edges = [gray[y0, x0:x1], gray[y1 - 1, x0:x1], gray[y0:y1, x0], gray[y0:y1, x1 - 1]]
    return max(float((edge < INK).mean()) for edge in edges)


def mark_ink(gray, box):
    x0, y0, x1, y1 = box
    return gray[y0:y1, x0:x1] < INK


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out")
    parser.add_argument("--preview")
    args = parser.parse_args()
    image = Image.open(MAP).convert("RGB")
    gray = np.asarray(image.convert("L"))
    height, width = gray.shape
    rows = []
    covered = np.zeros_like(gray, dtype=bool)
    for index, name, box in BOXES:
        ink = edge_ink(gray, box)
        print(f"{index:2} {name:36} {box} edge ink {ink:.2f}")
        assert ink <= MAX_INK_ON_EDGE, f"{name}: the box edge cuts through art"
        x0, y0, x1, y1 = box
        covered[y0:y1, x0:x1] = True
        rows.append(f"    // {name}\n    ({index}, [{', '.join(f'{v:.1f}' for v in box)}]),")
    marks = []
    for name, box in AUTHORED_MARKS:
        x0, y0, x1, y1 = box
        assert 0 <= x0 < x1 <= width and 0 <= y0 < y1 <= height, f"{name}: the box leaves the map"
        art = mark_ink(gray, box)
        held = int(art.sum())
        hid = int((art & covered[y0:y1, x0:x1]).sum())
        print(f"   {name:36} {box} ink {held:5} under a cover {hid:4}")
        assert held >= MIN_MARK_INK, f"{name}: no art in the box ({held} ink): mis-measured"
        assert hid == 0, f"{name} stays painted (user ruling 2026-12-05), but a cover hides {hid} of its pixels"
        marks.append(f"    ({json.dumps(name)}, [{', '.join(f'{v:.1f}' for v in box)}]),")
    Path(args.out).write_text(
        "//! Generated by `tools/bake_site_covers.py`: where `doc/Roadside_map.jpg` paints\n"
        "//! each Zone site (icon and name), as map-pixel rectangles `[x0, y0, x1, y1]`\n"
        "//! keyed by the site's index in `LANDMARKS`, and the base map's own authored\n"
        "//! marks, which stay painted from the start. Regenerate, don't hand-edit.\n\n"
        "pub(crate) const SITE_COVERS: &[(u8, [f32; 4])] = &[\n"
        + "\n".join(rows)
        + "\n];\n\n"
        "/// The base map's authored marks, by name, as map-pixel rectangles: no site cover\n"
        "/// may reach their ink (user ruling 2026-12-05: they stay painted from the start).\n"
        "#[cfg(test)]\n"
        "pub(crate) const AUTHORED_MARKS: &[(&str, [f32; 4])] = &[\n"
        + "\n".join(marks)
        + "\n];\n"
    )
    if args.preview:
        draw = ImageDraw.Draw(image)
        for _, name, box in BOXES:
            draw.rectangle(box, outline=(255, 0, 0), width=2)
        for _, box in AUTHORED_MARKS:
            draw.rectangle(box, outline=(0, 160, 0), width=2)
        image.save(args.preview)


if __name__ == "__main__":
    main()
