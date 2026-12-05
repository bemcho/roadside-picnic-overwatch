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
measured at load or per frame. Requires Pillow, NumPy and SciPy.

AUTHORED_MARKS is the other half of the ruling (user, 2026-12-05): the base map's own marks stay
painted from the first frame -- the "Meat Grinder" label and the yellow lightning triangle at the
quarry rim (Chapter 4's annotations, which sit with the red story route), the lettering "THE QUARRY"
and the Ridge's painted peaks (terrain art, not site icons). So no cover may reach their ink: the
script fails rather than bake a table that smokes one of them over, and the same rectangles go into
`src/world/site_covers.rs` for the gate (`world/sites.rs`, test
`no_site_cover_hides_an_authored_base_map_mark`), which keeps a hand-added cover honest even when
this script is not rerun. A mark holds as many rectangles as its art needs; a mark's boxes must hold
`MIN_MARK_INK` together.

The Ridge's mountain art is not measured by eye. `derive_ridge_art` takes the map's ink (grey below
INK, the red story route left out), dilates it by DILATE pixels so the dashes of one pen stroke
join, labels the 8-connected components and keeps every component that touches a seed box
(`RIDGE_SEED`: the apex around (1033, 201), the four peak boxes the first guard measured, and the
low foothill the delta review found). The sheet's printed linework -- the border, the railway, the
roads, the swamp's outline, the Golden Sphere's crater rings, the story route's own dashes -- is one
component spanning the sheet at this dilation, so it is dropped by span (`LINEWORK_SPAN`): it is the
paper's printing, not the Ridge's drawing. Printed matter inside the drawing's reach is cut out by
position (`RIDGE_PRINT`: the "Hills / Ridge", "Railway Embankment" and "Marsh / Swamp" labels, the
compass rose and its N, the legend frame, the crater rings and the quarry's lettering). The script
then asserts that (1) every ink pixel of that art lies inside one of the Ridge's rectangles in
AUTHORED_MARKS -- no rectangle may under-cover, and a failure prints the uncovered count and the
nearest box -- and (2) no cover reaches a pixel of the art, printing the offending cover and its
count. Either failure stops the bake, so neither a widened cover nor a trimmed rectangle can slip
back in.
"""

import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage

MAP = Path(__file__).resolve().parent.parent / "doc" / "Roadside_map.jpg"

# (index in LANDMARKS, name, (x0, y0, x1, y1)), in index order
BOXES = [
    (9, "Abandoned Suburbs", (498, 545, 602, 590)),
    (11, "Abandoned Suburbs (north)", (481, 181, 585, 226)),
    (14, "Broken Asphalt Highway", (600, 322, 736, 366)),
    (15, "Old Factory Ruins", (620, 228, 724, 275)),
    (19, "The Garage", (730, 207, 841, 315)),
    # The lettering and its small painted swamp icon end at x 877; the box stops at x 892 so that
    # the hatched foothill at x 910-940, y 553-568 stays uncovered (delta review, 2026-12-05).
    (24, "The Marsh / Swamp (Witches' Jelly)", (740, 514, 892, 578)),
    (26, "Railway Embankment", (858, 340, 977, 386)),
    (29, "Hills / Ridge", (974, 165, 1088, 193)),
    # The icon box starts right of the base map's "Meat Grinder" label (x 1148-1208, y 305-345), which
    # AUTHORED_MARKS keeps painted; the name's box lies below that label and reaches left to cover "THE".
    (31, "The Golden Sphere (icon)", (1208, 300, 1300, 349)),
    (31, "The Golden Sphere (name)", (1180, 352, 1300, 403)),
]

# The base map's own marks, which stay painted from the start (user ruling 2026-12-05), as map-pixel
# rectangles. No cover may reach their ink. A mark whose art runs past a cover, or past blank paper
# between two of its parts, holds several rectangles: the Ridge's peak drawing runs from the "Hills /
# Ridge" label down to the low foothills at y 633, west to x 871 (the southwest stroke at the swamp)
# and x 893 (the mid-range hachures), so its boxes skirt the Railway's cover (which ends at x 977 and
# y 386), the Marsh's (trimmed to x 892, y 578) and the compass rose's top-left (x 979, y 616), and
# protect all of the peaks without swallowing a cover's own ground or the printed features.
AUTHORED_MARKS = [
    ("the Meat Grinder label", [(1148, 305, 1208, 345)]),
    ("the lightning triangle", [(1075, 323, 1108, 350)]),
    ("THE QUARRY title", [(1168, 90, 1312, 116)]),
    (
        "the Ridge peaks",
        [
            (944, 194, 1116, 340),  # the peaks under the label, above the Railway's cover
            (980, 340, 1116, 386),  # the band beside that cover, which ends at x 977
            (892, 386, 1116, 578),  # the range's body east of the marsh's trimmed cover
            (871, 578, 1010, 616),  # the southwest foot below that cover, west to the swamp stroke
            (871, 616, 979, 634),  # the low foothills past y 616, left of the compass rose
        ],
    ),
]

# The known ground the Ridge's art grows from: the apex region, the four peak boxes the first guard
# measured and the low foothill the delta review measured at (895-937, 621-630). Every 8-connected
# component of the dilated ink that touches one of these is the Ridge's drawing.
RIDGE_SEED = [
    (1016, 196, 1050, 214),  # the apex at (1033, 201)
    (952, 194, 1116, 340),
    (980, 340, 1116, 386),
    (922, 386, 1116, 578),
    (876, 578, 1010, 616),
    (890, 617, 955, 634),  # the low foothill the delta review measured
]

# Printed matter cut out of that art by position (map px), with what it is.
RIDGE_PRINT = [
    ("the Hills / Ridge label", (968, 160, 1094, 197)),
    ("the Railway Embankment label", (853, 334, 981, 390)),
    ("the Marsh / Swamp label and its icon", (750, 508, 882, 582)),
    ("the compass rose and its N", (975, 592, 1065, 701)),
    ("the legend frame", (1072, 582, 1367, 719)),
    ("the Golden Sphere's crater rings and labels", (1100, 124, 1368, 480)),
    ("THE QUARRY lettering", (1164, 86, 1316, 120)),
]

INK = 110  # grey level below which a pixel is ink
RED_EXCESS = 60  # red is that much above both other channels (the story route), so it is not ink
RED_FLOOR = 120  # ... when it is also at least this bright
DILATE = 3  # pixels a stroke's dashes are joined over before the components are labelled
LINEWORK_SPAN = 400  # a component wider or taller than this is the sheet's printing, not the drawing
MAX_INK_ON_EDGE = 0.15  # share of a box edge that may be ink (map lines pass through) before it cuts a glyph
MIN_MARK_INK = 100  # pixels of art a kept mark must hold across its boxes, so a mistyped mark cannot
# pass by holding nothing
MIN_BOX_INK = 20  # pixels of art each of a mark's boxes must hold: the low foothills' box is the
# smallest at 27, so a mistyped box cannot pass by sitting on blank paper


def edge_ink(gray, box):
    x0, y0, x1, y1 = box
    edges = [gray[y0, x0:x1], gray[y1 - 1, x0:x1], gray[y0:y1, x0], gray[y0:y1, x1 - 1]]
    return max(float((edge < INK).mean()) for edge in edges)


def mark_ink(gray, box):
    x0, y0, x1, y1 = box
    return gray[y0:y1, x0:x1] < INK


def box_distance(x, y, box):
    """Distance from a pixel to a half-open rectangle: 0 inside it."""
    x0, y0, x1, y1 = box
    dx = max(x0 - x, 0, x - (x1 - 1))
    dy = max(y0 - y, 0, y - (y1 - 1))
    return float(np.hypot(dx, dy))


def nearest_box(pixels, boxes):
    """The box nearest to any of the pixels, and that distance."""
    best = (None, float("inf"))
    for box in boxes:
        distance = min(box_distance(x, y, box) for x, y in pixels)
        if distance < best[1]:
            best = (box, distance)
    return best


def derive_ridge_art(image, gray):
    """The Ridge's mountain art: the ink components that touch RIDGE_SEED, print cut out."""
    rgb = np.asarray(image).astype(int)
    red = (rgb[:, :, 0] - np.maximum(rgb[:, :, 1], rgb[:, :, 2]) > RED_EXCESS) & (rgb[:, :, 0] > RED_FLOOR)
    ink = (gray < INK) & ~red
    dilated = ndimage.binary_dilation(ink, iterations=DILATE)
    labels, _ = ndimage.label(dilated, structure=np.ones((3, 3), int))
    seed = np.zeros_like(ink)
    for x0, y0, x1, y1 in RIDGE_SEED:
        seed[y0:y1, x0:x1] = True
    seeded = sorted(set(int(label) for label in np.unique(labels[seed])) - {0})
    objects = ndimage.find_objects(labels)
    art = ink & np.isin(labels, seeded)
    drawing = 0
    for label in seeded:
        box = objects[label - 1]
        height, width = box[0].stop - box[0].start, box[1].stop - box[1].start
        if width > LINEWORK_SPAN or height > LINEWORK_SPAN:
            art &= labels != label
        else:
            drawing += 1
    print(f"   the Ridge's art: {drawing} ink components touch its {len(RIDGE_SEED)} seed boxes")
    for name, (x0, y0, x1, y1) in RIDGE_PRINT:
        cut = int(art[y0:y1, x0:x1].sum())
        print(f"   {name:46} cut {cut:5} printed pixels")
        art[y0:y1, x0:x1] = False
    print(f"   the Ridge's mountain art: {int(art.sum())} ink pixels")
    return art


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
    ridge = next(boxes for name, boxes in AUTHORED_MARKS if name == "the Ridge peaks")
    ridge_art = derive_ridge_art(image, gray)
    inside = np.zeros_like(ridge_art)
    for x0, y0, x1, y1 in ridge:
        inside[y0:y1, x0:x1] = True
    uncovered = ridge_art & ~inside
    uncovered_count = int(uncovered.sum())
    if uncovered_count:
        pixels = list(zip(*np.nonzero(uncovered)))  # rows, columns
        box, distance = nearest_box([(x, y) for y, x in pixels], ridge)
        assert False, (
            f"the Ridge peaks' rectangles under-cover its art: {uncovered_count} ink pixels are "
            f"outside them, the nearest box being {box} at {distance:.1f} px"
        )
    print(f"   the Ridge's art: {int(ridge_art.sum())} ink pixels, none outside its rectangles")
    for index, name, box in BOXES:
        x0, y0, x1, y1 = box
        hidden = int(ridge_art[y0:y1, x0:x1].sum())
        print(f"   cover {index:2} {name:36} {box} hides {hidden:4} of the Ridge's art")
        assert hidden == 0, (
            f"cover {index} ({name}) {box} hides {hidden} pixels of the Ridge peaks, which stay painted "
            "(user ruling 2026-12-05)"
        )
    marks = []
    for name, boxes in AUTHORED_MARKS:
        held = hidden = 0
        for box in boxes:
            x0, y0, x1, y1 = box
            assert 0 <= x0 < x1 <= width and 0 <= y0 < y1 <= height, f"{name}: {box} leaves the map"
            art = mark_ink(gray, box)
            in_box = int(art.sum())
            in_cover = int((art & covered[y0:y1, x0:x1]).sum())
            print(f"   {name:36} {box} ink {in_box:5} under a cover {in_cover:4}")
            assert in_box >= MIN_BOX_INK, f"{name}: {box} holds no art ({in_box} ink): mis-measured"
            held += in_box
            hidden += in_cover
        assert held >= MIN_MARK_INK, f"{name}: no art in its boxes ({held} ink): mis-measured"
        assert hidden == 0, f"{name} stays painted (user ruling 2026-12-05), but a cover hides {hidden} of its pixels"
        rects = [f"[{', '.join(f'{v:.1f}' for v in box)}]" for box in boxes]
        if len(rects) == 1:
            marks.append(f"    ({json.dumps(name)}, &[{rects[0]}]),")
        else:
            body = "\n".join(f"            {rect}," for rect in rects)
            marks.append(f"    (\n        {json.dumps(name)},\n        &[\n{body}\n        ],\n    ),")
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
        "/// A mark holds several rectangles where its art runs past a cover's ground.\n"
        "#[cfg(test)]\n"
        "pub(crate) const AUTHORED_MARKS: &[(&str, &[[f32; 4]])] = &[\n"
        + "\n".join(marks)
        + "\n];\n"
    )
    if args.preview:
        draw = ImageDraw.Draw(image)
        for _, name, box in BOXES:
            draw.rectangle(box, outline=(255, 0, 0), width=2)
        for _, boxes in AUTHORED_MARKS:
            for box in boxes:
                draw.rectangle(box, outline=(0, 160, 0), width=2)
        image.save(args.preview)


if __name__ == "__main__":
    main()
