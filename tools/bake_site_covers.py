"""Bake where the painted map draws each Zone site, and where its own marks must stay, for the map.

python3 tools/bake_site_covers.py src/world/site_covers.rs [--preview out.png]
python3 tools/bake_site_covers.py --self-test

`doc/Roadside_map.jpg` paints some sites as an icon and a name (the Garage's building, "Old Factory
Ruins", "The Marsh / Swamp"), and the sites' world centres do not lie under that art. BOXES below were
measured once by eye on enlarged crops of the jpg with a pixel grid: one rectangle per painted site
(two where one box would cut a neighbouring painted label, as at the Golden Sphere, whose icon sits
beside the base map's "Meat Grinder" label), in map pixels (x0, y0, x1, y1), keyed by the site's index in
`LANDMARKS` (`world/sites.rs`). A site the map paints nothing for has no row. The script checks that no
box's edge cuts through ink (a glyph or the icon's outline would show through the cover), writes the Rust
table that `ui/map.rs` sizes its cover nodes from, and with --preview draws the boxes on the map for
review. Run once; nothing is measured at load or per frame. Requires Pillow, NumPy and SciPy.

A cover must hide every letter of the site's painted name, not just the dark middle of it: LETTERING is
the measured content box (or boxes) of each painted site's name and icon, and the bake fails when a
pixel of dark lettering (grey below LETTERING_INK) inside one of those boxes lies outside that site's
covers. That is how the trimmed Marsh cover was caught leaking the end of "Swamp": its name runs to x
916, so the site holds a second, tight box over the "mp" (892, 517, 918, 542) beside the wide one over
the icon and the rest of the label (740, 514, 892, 578).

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
INK -- the drawing's faint strokes are down to grey 190 -- with the red story route left out) inside
the drawing's region (`RIDGE_REGION`: the map north of the compass rose at y 592, and west of the
rose's left edge at x 979 down to the drawing's last strokes, which reach y 646) and keeps
**everything in it as art by default**, subtracting only what the paper itself prints:

- the sheet's linework, dropped by two structural rules: its border, roads, swamp outline and crater
  rings are the one connected network longer than `LINEWORK_EXTENT` on the barely dilated ink, and
  the railway is its own long thin component (`LINEWORK_LINE`); at one pixel a hachure near the
  swamp's bold line is a short, thick component of its own and stays art;
- printed matter cut by position (`RIDGE_PRINT`: the labels, the compass rose and its N, the legend
  frame, the crater rings and quarry lettering, and the marsh's reed symbols and water marks around
  its label, which are the swamp's drawing, not the Ridge's relief);
- each painted site's lettering (`LETTERING`), which is not art; and the lettering touch below.

Where lettering and mountain ink truly share the paper -- the Marsh's "mp" sits two pixels from the
Ridge's foot hachures -- lettering wins: `LETTERING_TOUCH` cuts the glyph box and the ink it touches
out of the art, and the Ridge pixels thereby accepted as hidden are counted, printed every run and
capped at `MAX_LETTERING_LOSS` (the current table accepts 10).

The script then asserts that (1) every ink pixel of the art lies inside one of the Ridge's rectangles
in AUTHORED_MARKS -- no rectangle may under-cover, and a failure prints the uncovered count and the
nearest box -- and (2) no cover hides a pixel of the art and none comes within MARGIN pixels of one,
printing each cover's hidden count and its distance to the nearest stroke. Either failure stops the
bake, so neither a widened cover nor a trimmed rectangle can slip back in.

`--self-test` builds everything in memory and replays the counterexamples reviews found -- the
round-1 under-covering rectangles, a widened Marsh cover, three covers over the painting, the Marsh
cover trimmed to x 892 and a foothill box whose west edge sits at x 876 -- requiring each to be
rejected by the bake's own checks and by the equivalent predicate the gate test uses (a cover must be
apart from every mark rectangle, and every painted site's lettering must lie inside one of its
covers). Keep it a table of probes, not a framework.
"""

import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage

MAP = Path(__file__).resolve().parent.parent / "doc" / "Roadside_map.jpg"

# (index in LANDMARKS, name, (x0, y0, x1, y1)), in index order. The Marsh's name runs to x 916
# ("The Marsh / Swamp"), past the wide box's trimmed east edge at x 892, so it holds a second, tight
# box over the "mp" and the line stroke beside it; the wide box stays clear of the hatched foothill at
# x 910-940, y 553-568 (delta review, 2026-12-05).
BOXES = [
    (9, "Abandoned Suburbs", (498, 545, 602, 590)),
    (11, "Abandoned Suburbs (north)", (481, 181, 585, 226)),
    (14, "Broken Asphalt Highway", (600, 322, 736, 366)),
    (15, "Old Factory Ruins", (620, 228, 724, 275)),
    (19, "The Garage", (730, 207, 841, 315)),
    (24, "The Marsh / Swamp (icon and name)", (740, 514, 892, 578)),
    (24, "The Marsh / Swamp (the end of its name)", (892, 517, 918, 542)),
    (26, "Railway Embankment", (858, 340, 977, 386)),
    (29, "Hills / Ridge", (974, 165, 1088, 193)),
    # The icon box starts right of the base map's "Meat Grinder" label (x 1148-1208, y 305-345), which
    # AUTHORED_MARKS keeps painted; the name's box lies below that label and reaches left to cover "THE".
    (31, "The Golden Sphere (icon)", (1208, 300, 1300, 349)),
    (31, "The Golden Sphere (name)", (1180, 352, 1300, 403)),
]

# The measured content of each painted site's name and icon, as map-pixel boxes: the bake fails
# unless every dark lettering pixel (grey below LETTERING_INK) inside them lies inside that site's
# covers, and `src/world/site_covers.rs` carries the boxes (test only) for the gate's
# `every_painted_site_label_lies_inside_its_cover`. The Marsh's first line is split where its cover is.
LETTERING = [
    (9, "Abandoned Suburbs", [(501, 547, 599, 564), (515, 569, 585, 586)]),
    (11, "Abandoned Suburbs (north)", [(485, 184, 583, 201), (499, 206, 569, 224)]),
    (14, "Broken Asphalt Highway", [(604, 324, 732, 344), (632, 345, 701, 366)]),
    (15, "Old Factory Ruins", [(624, 232, 722, 254), (650, 256, 696, 272)]),
    (19, "The Garage", [(749, 210, 832, 287), (732, 293, 831, 314)]),
    (
        24,
        "The Marsh / Swamp (Witches' Jelly)",
        [
            (742, 514, 892, 542),  # "The Marsh / Swa", up to the wide box's east edge
            (892, 517, 918, 542),  # "mp" -- inside the tight box, whose top is above the lowercase tops
            (759, 553, 876, 578),  # "(Witches' Jelly)"
            (795, 536, 861, 553),  # the small painted marsh icon between the lines
        ],
    ),
    (26, "Railway Embankment", [(889, 343, 955, 365), (862, 365, 974, 383)]),
    (29, "Hills / Ridge", [(978, 171, 1087, 192)]),
    (31, "The Golden Sphere (icon)", [(1225, 311, 1259, 345)]),
    (31, "The Golden Sphere (name)", [(1185, 362, 1296, 378), (1207, 384, 1276, 400)]),
]

# Where lettering and the Ridge's ink truly share the paper: the "mp" of "Swamp" sits two pixels from
# the foot's hachures, so its glyph box is cut together with the ink it touches (lettering wins), and
# the Ridge pixels thereby accepted as hidden are counted and capped (the current table: 10).
LETTERING_TOUCH = [(24, "The Marsh / Swamp's \"mp\"", (892, 517, 923, 542))]

# The base map's own marks, which stay painted from the start (user ruling 2026-12-05), as map-pixel
# rectangles. No cover may reach their ink. A mark whose art runs past a cover, or past blank paper
# between two of its parts, holds several rectangles: the Ridge's drawing runs from the "Hills / Ridge"
# label down to the faint strokes at y 646, west to the region's edge at x 862, dividing round the
# Railway's cover
# (858-977, 340-386), the Marsh's two (740-892, 514-578 and 892-918, 517-542) and the compass rose's
# top-left corner (x 979, y 592), so its boxes tile the drawing's ground without swallowing a cover.
AUTHORED_MARKS = [
    ("the Meat Grinder label", [(1148, 305, 1208, 345)]),
    ("the lightning triangle", [(1075, 323, 1108, 350)]),
    ("THE QUARRY title", [(1168, 90, 1312, 116)]),
    (
        "the Ridge peaks",
        [
            (862, 194, 1118, 340),  # the peaks above the Railway's cover
            (981, 340, 1118, 390),  # the band beside the Railway's label and its cover
            (862, 390, 1118, 514),  # the range's body above the Marsh's cover
            (918, 514, 1118, 578),  # the body east of the Marsh's tight box
            (892, 542, 918, 578),  # below that tight box, east of the Marsh's wide one
            (862, 578, 1118, 616),  # the southwest foot below the Marsh's cover
            (862, 616, 979, 634),  # the low foothills west of the compass rose
            (862, 634, 960, 652),  # the faint strokes at the drawing's south end
        ],
    ),
]

# Where the Ridge's drawing lives: the map north of the compass rose at y 592 and, west of the rose's
# left edge at x 979, down to the drawing's last strokes. The last faint ones reach y 646, so the
# region keeps a few pixels of margin below them.
RIDGE_REGION = [(862, 194, 1118, 592), (862, 592, 979, 652)]

# Printed matter cut out of that art by position (map px), with what it is.
RIDGE_PRINT = [
    ("the Hills / Ridge label", (968, 160, 1094, 197)),
    ("the Railway Embankment label", (853, 334, 981, 390)),
    ("the Marsh / Swamp label and its icon", (750, 508, 882, 582)),
    ("the marsh's reeds above its label", (885, 455, 950, 522)),
    ("the marsh's water mark below its label", (890, 535, 918, 556)),
    ("the compass rose and its N", (975, 592, 1065, 705)),
    ("the legend frame", (1072, 582, 1367, 719)),
    ("the Golden Sphere's crater rings and labels", (1100, 124, 1368, 480)),
    ("THE QUARRY lettering", (1164, 86, 1316, 120)),
]

INK = 200  # grey level below which a pixel is ink (the drawing's faint strokes go down to grey 190)
LETTERING_INK = 110  # grey below which a painted label's glyph pixels are lettering
RED_EXCESS = 60  # red is that much above both other channels (the story route), so it is not ink
RED_FLOOR = 120  # ... when it is also at least this bright
DILATE = 1  # pixels a stroke's dashes are joined over before the components are labelled
LINEWORK_EXTENT = 300  # a component wider or taller than this on the barely dilated ink is the sheet's
# printing (border, roads, the swamp's bold outline, the crater rings): it is one connected network
# spanning 1350 x 715 px, while a hachure near a bold line is a component of its own
LINEWORK_LINE = 150  # ... and a long line this long that is thinner than LINEWORK_THINNESS px of ink per
# px of its length is printing too: the railway runs 228 px at 6 px per px, while the ridge's hatched
# body is 236 px at 50 and stays art
LINEWORK_THINNESS = 12
MAX_INK_ON_EDGE = 0.15  # share of a box edge that may be ink (map lines pass through) before it cuts a glyph
MARGIN = 4  # pixels a cover must keep clear of the Ridge's art
MAX_LETTERING_LOSS = 12  # Ridge pixels a cover may accept as hidden where its lettering touches them
MIN_MARK_INK = 100  # pixels of art a kept mark must hold across its boxes, so a mistyped mark cannot
# pass by holding nothing
MIN_BOX_INK = 20  # pixels of art each of a mark's boxes must hold: the faint southern box holds 64,
# so a mistyped box cannot pass by sitting on blank paper


def load_map():
    image = Image.open(MAP).convert("RGB")
    rgb = np.asarray(image).astype(int)
    gray = np.asarray(image.convert("L")).astype(int)
    red = (rgb[:, :, 0] - np.maximum(rgb[:, :, 1], rgb[:, :, 2]) > RED_EXCESS) & (rgb[:, :, 0] > RED_FLOOR)
    return image, gray, red


def mask_of(shape, boxes):
    """The half-open map-pixel rectangles as one boolean mask."""
    mask = np.zeros(shape, dtype=bool)
    for x0, y0, x1, y1 in boxes:
        mask[y0:y1, x0:x1] = True
    return mask


def edge_ink(gray, box, siblings):
    """The worst share of dark ink on a box's edges, ignoring an edge that abuts a sibling's cover.

    The Marsh's tight box over the end of its name starts on the glyph itself: its left edge is the
    wide box's east edge, so no letter can show through there and that edge is not a cut.
    """
    x0, y0, x1, y1 = box
    covered = mask_of(gray.shape, siblings)
    strips = [
        (gray[y0, x0:x1], covered[y0 - 1, x0:x1] if y0 else np.ones(x1 - x0, bool)),  # top
        (gray[y1 - 1, x0:x1], covered[y1, x0:x1] if y1 < gray.shape[0] else np.ones(x1 - x0, bool)),  # bottom
        (gray[y0:y1, x0], covered[y0:y1, x0 - 1] if x0 else np.ones(y1 - y0, bool)),  # left
        (gray[y0:y1, x1 - 1], covered[y0:y1, x1] if x1 < gray.shape[1] else np.ones(y1 - y0, bool)),  # right
    ]
    worst = 0.0
    for edge, hidden_outside in strips:
        exposed = ~hidden_outside
        if exposed.any():
            worst = max(worst, float((edge[exposed] < LETTERING_INK).mean()))
    return worst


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


def contains(outer, inner):
    """Whether the half-open rectangle `inner` lies inside `outer`."""
    ox0, oy0, ox1, oy1 = outer
    x0, y0, x1, y1 = inner
    return ox0 <= x0 and oy0 <= y0 and x1 <= ox1 and y1 <= oy1


def apart(cover, mark):
    """Whether two half-open rectangles do not overlap."""
    cx0, cy0, cx1, cy1 = cover
    x0, y0, x1, y1 = mark
    return cx1 <= x0 or x1 <= cx0 or cy1 <= y0 or y1 <= cy0


def derive_ridge_art(gray, red):
    """The Ridge's art: the region's ink, less the sheet's printing, printed matter and lettering."""
    ink = (gray < INK) & ~red
    region = mask_of(ink.shape, RIDGE_REGION)
    dilated = ndimage.binary_dilation(ink, iterations=DILATE)
    labels, objects = (ndimage.label(dilated, structure=np.ones((3, 3), int))[0], None)
    objects = ndimage.find_objects(labels)
    linework = []
    for label, box in enumerate(objects, start=1):
        if not (labels[box] == label)[region[box]].any():
            continue  # the sheet's printing outside the region does not matter here
        width, height = box[1].stop - box[1].start, box[0].stop - box[0].start
        extent = max(width, height)
        area = int((labels[box] == label).sum())
        if extent > LINEWORK_EXTENT or (extent > LINEWORK_LINE and area < LINEWORK_THINNESS * extent):
            linework.append(label)
    art = ink & region
    print(f"   the Ridge's art: {int(art.sum())} ink pixels in its {len(RIDGE_REGION)} region boxes")
    work = np.isin(labels, linework)
    print(
        f"   the sheet's printing: {len(linework)} component(s) dropped -- the border/road/crater "
        f"network longer than {LINEWORK_EXTENT} px, or a long thin line over {LINEWORK_LINE} px below "
        f"{LINEWORK_THINNESS} px of ink per px of its length -- {int((art & work).sum())} ink pixels"
    )
    art &= ~work
    for name, (x0, y0, x1, y1) in RIDGE_PRINT:
        cut = int(art[y0:y1, x0:x1].sum())
        print(f"   {name:52} cut {cut:5} printed pixels")
        art[y0:y1, x0:x1] = False
    for index, name, boxes in LETTERING:
        for x0, y0, x1, y1 in boxes:
            art[y0:y1, x0:x1] = False
    accepted = 0
    for _, name, (x0, y0, x1, y1) in LETTERING_TOUCH:
        cut = int(art[y0:y1, x0:x1].sum())
        print(
            f"   the lettering touch: {name} {(x0, y0, x1, y1)} accepts {cut:3} Ridge pixels as hidden "
            f"(the cap is {MAX_LETTERING_LOSS})"
        )
        accepted += cut
        art[y0:y1, x0:x1] = False
    assert accepted <= MAX_LETTERING_LOSS, (
        f"the lettering touch hides {accepted} Ridge pixels, over its {MAX_LETTERING_LOSS} px cap"
    )
    return art


def check_art_inside_rectangles(art, boxes):
    """Every art pixel must lie inside one of the mark's rectangles."""
    uncovered = art & ~mask_of(art.shape, boxes)
    count = int(uncovered.sum())
    if count:
        pixels = [(int(x), int(y)) for y, x in zip(*np.nonzero(uncovered))]
        box, distance = nearest_box(pixels, boxes)
        raise AssertionError(
            f"the Ridge peaks' rectangles under-cover its art: {count} ink pixels are outside them, "
            f"the nearest box being {box} at {distance:.1f} px"
        )
    print(f"   the Ridge's art: {int(art.sum())} ink pixels, none outside its {len(boxes)} rectangles")


def check_covers_clear_of_art(art, rows, quiet=False):
    """No cover hides a pixel of the art, and none comes within MARGIN pixels of one."""
    distance = ndimage.distance_transform_edt(~art)
    for index, name, (x0, y0, x1, y1) in rows:
        hidden = int(art[y0:y1, x0:x1].sum())
        margin = float(distance[y0:y1, x0:x1].min())
        if not quiet:
            print(f"   cover {index:2} {name:42} hides {hidden:4} of the Ridge's art, margin {margin:4.1f}")
        assert hidden == 0, (
            f"cover {index} ({name}) {(x0, y0, x1, y1)} hides {hidden} pixels of the Ridge peaks, "
            "which stay painted (user ruling 2026-12-05)"
        )
        assert margin >= MARGIN, (
            f"cover {index} ({name}) {(x0, y0, x1, y1)} comes within {margin:.1f} px of the Ridge peaks "
            f"(a cover keeps {MARGIN} px clear)"
        )


def check_apart(rows, marks):
    """The gate test's predicate: a cover may not overlap any rectangle of a mark."""
    for index, name, cover in rows:
        for mark_name, boxes in marks:
            for box in boxes:
                assert apart(cover, box), (
                    f"cover {index} ({name}) {cover} lies over {mark_name} {box}, which stays painted "
                    "from the start"
                )


def check_lettering(gray, red, rows, quiet=False):
    """Every dark lettering pixel of a painted name or icon must lie inside that site's covers."""
    dark = gray < LETTERING_INK
    for index, name, boxes in LETTERING:
        covered = mask_of(gray.shape, [box for i, _, box in rows if i == index])
        for box in boxes:
            x0, y0, x1, y1 = box
            glyphs = dark[y0:y1, x0:x1] & ~red[y0:y1, x0:x1]
            uncovered = int((glyphs & ~covered[y0:y1, x0:x1]).sum())
            if not quiet:
                print(
                    f"   lettering {name:36} {str(box):26} glyphs {int(glyphs.sum()):4} "
                    f"uncovered {uncovered:4}"
                )
            assert uncovered == 0, (
                f"{name}: {uncovered} dark lettering pixels of {box} lie outside its covers, so the "
                "site's name would leak"
            )
    # The stricter form the gate test can carry without the image: every lettering box must lie
    # inside one of the site's covers (the Marsh's line is split to match its two covers).
    for index, name, boxes in LETTERING:
        for box in boxes:
            assert any(contains(cover, box) for i, _, cover in rows if i == index), (
                f"{name}: the lettering box {box} is not inside one of its covers"
            )


def write_table(path, rows, marks, lettering):
    rendered = "\n".join(
        f"    // {name}\n    ({index}, [{', '.join(f'{v:.1f}' for v in box)}])," for index, name, box in rows
    )
    marks_rendered = []
    for name, boxes in marks:
        rects = [f"[{', '.join(f'{v:.1f}' for v in box)}]" for box in boxes]
        if len(rects) == 1:
            marks_rendered.append(f"    ({json.dumps(name)}, &[{rects[0]}]),")
        else:
            body = "\n".join(f"            {rect}," for rect in rects)
            marks_rendered.append(f"    (\n        {json.dumps(name)},\n        &[\n{body}\n        ],\n    ),")
    lettering_rendered = "\n".join(
        f"    // {name}\n    ({index}, [{', '.join(f'{v:.1f}' for v in box)}]),"
        for index, name, boxes in lettering
        for box in boxes
    )
    Path(path).write_text(
        "//! Generated by `tools/bake_site_covers.py`: where `doc/Roadside_map.jpg` paints\n"
        "//! each Zone site (icon and name), as map-pixel rectangles `[x0, y0, x1, y1]`\n"
        "//! keyed by the site's index in `LANDMARKS`, the base map's own authored marks,\n"
        "//! which stay painted from the start, and the measured lettering each cover must\n"
        "//! hide. Regenerate, don't hand-edit.\n\n"
        "pub(crate) const SITE_COVERS: &[(u8, [f32; 4])] = &[\n"
        + rendered
        + "\n];\n\n"
        "/// The base map's authored marks, by name, as map-pixel rectangles: no site cover\n"
        "/// may reach their ink (user ruling 2026-12-05: they stay painted from the start).\n"
        "/// A mark holds several rectangles where its art runs past a cover's ground.\n"
        "#[cfg(test)]\n"
        "pub(crate) const AUTHORED_MARKS: &[(&str, &[[f32; 4]])] = &[\n"
        + "\n".join(marks_rendered)
        + "\n];\n\n"
        "/// The measured content of each painted site's name and icon, as map-pixel boxes:\n"
        "/// a site's cover must hide every one of them or the painted name leaks.\n"
        "#[cfg(test)]\n"
        "pub(crate) const SITE_LETTERING: &[(u8, [f32; 4])] = &[\n"
        + lettering_rendered
        + "\n];\n"
    )


def preview(image, rows, marks):
    draw = ImageDraw.Draw(image)
    for _, _, box in rows:
        draw.rectangle(box, outline=(255, 0, 0), width=2)
    for _, boxes in marks:
        for box in boxes:
            draw.rectangle(box, outline=(0, 160, 0), width=2)
    return image


def self_test(gray, red):
    """Every counterexample a review found must fail the bake and the gate's predicate."""
    art = derive_ridge_art(gray, red)
    ridge = next(boxes for name, boxes in AUTHORED_MARKS if name == "the Ridge peaks")
    round_one = [(952, 194, 1116, 340), (980, 340, 1116, 386), (922, 386, 1116, 578), (876, 578, 1010, 616)]
    narrowed = [
        (862, 194, 1118, 340),
        (981, 340, 1118, 390),
        (862, 390, 1118, 514),
        (918, 514, 1118, 578),
        (892, 542, 918, 578),
        (862, 578, 1118, 616),
        (876, 616, 979, 634),  # the probe: this box's west edge moved from x 862 to x 876
        (862, 634, 960, 652),
    ]
    marsh_trimmed = [(index, name, box) for index, name, box in BOXES if index != 24] + [
        (24, "The Marsh / Swamp (icon and name)", (740, 514, 892, 578))
    ]
    probes = [
        ("the round-1 under-covering rectangles", lambda: check_art_inside_rectangles(art, round_one)),
        (
            "the Marsh cover widened to (740, 514, 1105, 578)",
            lambda: check_covers_clear_of_art(
                art, BOXES + [(24, "the probe's widened Marsh cover", (740, 514, 1105, 578))], quiet=True
            ),
        ),
        (
            "a cover (890, 617, 955, 634)",
            lambda: check_covers_clear_of_art(
                art, BOXES + [(24, "the probe's foothill cover", (890, 617, 955, 634))], quiet=True
            ),
        ),
        (
            "a cover (855, 616, 876, 634)",
            lambda: check_covers_clear_of_art(
                art, BOXES + [(24, "the probe's foot cover", (855, 616, 876, 634))], quiet=True
            ),
        ),
        (
            "a cover (870, 634, 955, 651)",
            lambda: check_covers_clear_of_art(
                art, BOXES + [(24, "the probe's south cover", (870, 634, 955, 651))], quiet=True
            ),
        ),
        (
            "the Marsh cover trimmed to x 892 (its name leaks)",
            lambda: check_lettering(gray, red, marsh_trimmed, quiet=True),
        ),
        ("a fifth rectangle whose west edge is x 876", lambda: check_art_inside_rectangles(art, narrowed)),
    ]
    failures = 0
    for name, probe in probes:
        try:
            probe()
        except AssertionError as rejected:
            print(f"ok   {name}:\n       the bake rejects it: {rejected}")
        else:
            failures += 1
            print(f"FAIL {name}: the bake accepted it")
    # The gate's own predicates, replayed on the same probes: a cover must be apart from every mark
    # rectangle, and every lettering box must lie inside one of its site's covers.
    covers = [
        (24, "the probe's widened Marsh cover", (740, 514, 1105, 578)),
        (24, "the probe's foothill cover", (890, 617, 955, 634)),
        (24, "the probe's foot cover", (855, 616, 876, 634)),
        (24, "the probe's south cover", (870, 634, 955, 651)),
    ]
    for index, name, cover in covers:
        try:
            check_apart([(index, name, cover)], AUTHORED_MARKS)
        except AssertionError as rejected:
            print(f"ok   the gate's cover predicate rejects {name}: {rejected}")
        else:
            failures += 1
            print(f"FAIL the gate's cover predicate accepted {name}")
    try:
        check_lettering(gray, red, marsh_trimmed, quiet=True)
    except AssertionError as rejected:
        print(f"ok   the gate's lettering predicate rejects the trimmed Marsh cover: {rejected}")
    else:
        failures += 1
        print("FAIL the gate's lettering predicate accepted the trimmed Marsh cover")
    assert failures == 0, f"{failures} probe(s) were not rejected"
    print(f"\nall {len(probes)} probes were rejected, and both gate predicates hold")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", nargs="?")
    parser.add_argument("--preview")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    image, gray, red = load_map()
    if args.self_test:
        self_test(gray, red)
        return
    assert args.out, "usage: bake_site_covers.py OUT [--preview PNG] [--self-test]"
    height, width = gray.shape
    for index, name, box in BOXES:
        siblings = [other for i, _, other in BOXES if i == index and other != box]
        ink = edge_ink(gray, box, siblings)
        print(f"{index:2} {name:42} {box} edge ink {ink:.2f}")
        assert ink <= MAX_INK_ON_EDGE, f"{name}: the box edge cuts through art"
    art = derive_ridge_art(gray, red)
    ridge = next(boxes for name, boxes in AUTHORED_MARKS if name == "the Ridge peaks")
    check_art_inside_rectangles(art, ridge)
    check_covers_clear_of_art(art, BOXES)
    check_lettering(gray, red, BOXES)
    check_apart(BOXES, AUTHORED_MARKS)
    for name, boxes in AUTHORED_MARKS:
        held = 0
        for box in boxes:
            x0, y0, x1, y1 = box
            assert 0 <= x0 < x1 <= width and 0 <= y0 < y1 <= height, f"{name}: {box} leaves the map"
            in_box = int(((gray[y0:y1, x0:x1] < INK) & ~red[y0:y1, x0:x1]).sum())
            print(f"   {name:36} {box} ink {in_box:5}")
            assert in_box >= MIN_BOX_INK, f"{name}: {box} holds no art ({in_box} ink): mis-measured"
            held += in_box
        assert held >= MIN_MARK_INK, f"{name}: no art in its boxes ({held} ink): mis-measured"
    for index, name, box in BOXES:
        x0, y0, x1, y1 = box
        assert 0 <= x0 < x1 <= width and 0 <= y0 < y1 <= height, f"{name}: {box} leaves the map"
    write_table(args.out, BOXES, AUTHORED_MARKS, LETTERING)
    if args.preview:
        preview(image, BOXES, AUTHORED_MARKS).save(args.preview)


if __name__ == "__main__":
    main()
