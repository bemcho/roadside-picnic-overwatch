"""Build the Zone's small props and rigs in headless Blender (spec 07's new-B models).

    "$BLENDER" -b --factory-startup --python-exit-code 1 -P tools/build_zone_props.py -- \\
        OUT_DIR [NAME ...]

Run through `python3 tools/derive_zone_models.py props`, which then collapses each far tier
and installs both tiers in the game. Without names, every prop below is built.

Each prop is put together from primitives in meters, each part with a procedural paint
(two tones mixed by noise, dirt toward the ground). The paints and the ambient occlusion
against a ground plane are baked into one 1024 px base-color map, so the GLB written to
OUT_DIR/<name>.glb has one mesh, one primitive, one material and an identity node. The
footprint is centered on the origin, the lowest point at y = 0, and the longest side of the
footprint runs along glTF +Z (Blender -Y), as `assets::zone` expects.

The props stand in for what the novel leaves lying in the Zone: what anomalies left of
people, animals and their things, and the hardware around it (the Perimeter's towers and
poles, pylons, a flatcar). Shapes are deliberately plain; no plant or tree geometry here.
"""

import math
import sys
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Vector, noise

TEXTURE = 1024
# Railway gauge (src/world/railway.rs) and a wheel's tread radius, for the flatcar.
GAUGE, WHEEL = 1.435, 0.475


def srgb(r, g, b):
    return tuple((channel / 255.0) ** 2.2 for channel in (r, g, b)) + (1.0,)


# Two tones each (linear RGBA): the noise mixes them across a prop.
PAINTS = {
    "rust": (srgb(92, 52, 30), srgb(140, 82, 44)),
    "steel": (srgb(72, 72, 70), srgb(108, 82, 60)),
    "galvanized": (srgb(122, 124, 120), srgb(92, 84, 74)),
    "leather": (srgb(84, 62, 44), srgb(52, 40, 30)),
    "sole": (srgb(26, 26, 24), srgb(44, 42, 38)),
    "rubber": (srgb(56, 60, 50), srgb(84, 88, 70)),
    "suit": (srgb(80, 86, 64), srgb(52, 56, 42)),
    "bone": (srgb(200, 190, 164), srgb(146, 134, 108)),
    "char": (srgb(16, 14, 13), srgb(44, 36, 30)),
    "ceramic": (srgb(214, 210, 198), srgb(156, 146, 126)),
    "lead": (srgb(98, 100, 104), srgb(70, 72, 76)),
    "glass_green": (srgb(38, 70, 40), srgb(82, 102, 70)),
    "glass_amber": (srgb(112, 70, 24), srgb(152, 112, 52)),
    "glass_clear": (srgb(170, 178, 170), srgb(120, 126, 118)),
    "lens": (srgb(38, 46, 52), srgb(82, 92, 98)),
    "lens_cracked": (srgb(38, 46, 52), srgb(82, 92, 98)),
    "paper": (srgb(192, 178, 140), srgb(136, 120, 88)),
    "wood": (srgb(112, 100, 84), srgb(70, 62, 52)),
    "feathers": (srgb(24, 24, 28), srgb(50, 48, 54)),
    "beak": (srgb(60, 54, 44), srgb(30, 28, 26)),
    "concrete": (srgb(132, 130, 122), srgb(100, 98, 92)),
    "paint_blue": (srgb(52, 84, 112), srgb(96, 72, 52)),
    "paint_red": (srgb(132, 42, 32), srgb(92, 60, 42)),
    "paint_white": (srgb(204, 204, 194), srgb(132, 122, 102)),
    "black": (srgb(22, 22, 22), srgb(46, 46, 46)),
    "lamp": (srgb(214, 212, 190), srgb(160, 158, 140)),
    "fabric": (srgb(140, 102, 64), srgb(104, 78, 52)),
    "toy": (srgb(172, 44, 32), srgb(196, 160, 48)),
}


# --- Parts -------------------------------------------------------------------------------


def active():
    return bpy.context.view_layer.objects.active


def painted(obj, paint):
    obj.data.materials.append(material(paint))
    return obj


def box(size, at=(0, 0, 0), rot=(0, 0, 0), paint="rust", bevel=0.0):
    bpy.ops.mesh.primitive_cube_add(size=1, location=at, rotation=rot)
    obj = active()
    obj.scale = size
    if bevel:
        apply(obj)
        modifier = obj.modifiers.new("bevel", "BEVEL")
        modifier.width, modifier.segments = bevel, 1
        bpy.ops.object.modifier_apply(modifier="bevel")
    return painted(obj, paint)


def cylinder(radius, depth, at=(0, 0, 0), rot=(0, 0, 0), paint="rust", verts=12, cap=True):
    bpy.ops.mesh.primitive_cylinder_add(
        vertices=verts, radius=radius, depth=depth, location=at, rotation=rot,
        end_fill_type="NGON" if cap else "NOTHING",
    )
    return painted(active(), paint)


def cone(radius1, radius2, depth, at=(0, 0, 0), rot=(0, 0, 0), paint="rust", verts=12):
    bpy.ops.mesh.primitive_cone_add(
        vertices=verts, radius1=radius1, radius2=radius2, depth=depth, location=at, rotation=rot
    )
    return painted(active(), paint)


def ball(radius, at=(0, 0, 0), scale=(1, 1, 1), paint="bone", segments=12, rings=6, rot=(0, 0, 0)):
    bpy.ops.mesh.primitive_uv_sphere_add(
        segments=segments, ring_count=rings, radius=radius, location=at, rotation=rot
    )
    obj = active()
    obj.scale = scale
    return painted(obj, paint)


def strut(a, b, radius, paint="rust", verts=4):
    """A bar from a to b (angle iron, bones, poles)."""
    a, b = Vector(a), Vector(b)
    direction = b - a
    rotation = direction.to_track_quat("Z", "Y").to_euler()
    return cylinder(radius, direction.length, at=(a + b) / 2, rot=rotation, paint=paint, verts=verts)


def lathe(profile, at=(0, 0, 0), rot=(0, 0, 0), paint="ceramic", verts=16):
    """A turned shape: `profile` lists (radius, height) from the bottom up; ends are capped."""
    mesh = bpy.data.meshes.new("lathe")
    built = bmesh.new()
    rings = []
    for radius, height in profile:
        ring = [
            built.verts.new((radius * math.cos(angle), radius * math.sin(angle), height))
            for angle in np.linspace(0, 2 * math.pi, verts, endpoint=False)
        ]
        rings.append(ring)
    for lower, upper in zip(rings, rings[1:]):
        for i in range(verts):
            j = (i + 1) % verts
            built.faces.new((lower[i], lower[j], upper[j], upper[i]))
    for ring, radius, flip in ((rings[0], profile[0][0], True), (rings[-1], profile[-1][0], False)):
        if radius > 1e-4:
            built.faces.new(list(reversed(ring)) if flip else ring)
    built.to_mesh(mesh)
    built.free()
    obj = bpy.data.objects.new("lathe", mesh)
    bpy.context.collection.objects.link(obj)
    obj.location, obj.rotation_euler = at, rot
    return painted(obj, paint)


def apply(obj):
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)


def deform(obj, move):
    """Moves an object's vertices: `move` maps an (N, 3) array of world positions to new ones."""
    apply(obj)
    corners = np.empty(len(obj.data.vertices) * 3)
    obj.data.vertices.foreach_get("co", corners)
    obj.data.vertices.foreach_set("co", move(corners.reshape(-1, 3)).ravel())
    obj.data.update()
    return obj


def subdivide(obj, cuts):
    apply(obj)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.mesh.subdivide(number_cuts=cuts)
    bpy.ops.object.mode_set(mode="OBJECT")
    return obj


def lumpy(amount, frequency, seed=0):
    """A deformation that pushes vertices along a smooth 3D noise (folds, melt, rot)."""

    def move(points):
        offset = Vector((seed * 17.3, seed * 5.1, seed * 9.7))
        shift = np.array([
            noise.noise_vector(Vector(point) * frequency + offset) for point in points
        ])
        return points + amount * shift

    return move


def rotate(points, angle, axis="z", origin=(0, 0, 0)):
    matrix = np.array(Euler({"x": (angle, 0, 0), "y": (0, angle, 0), "z": (0, 0, angle)}[axis]).to_matrix())
    return (points - origin) @ matrix.T + origin


def parts():
    return [obj for obj in bpy.context.scene.objects if obj.type == "MESH"]


# --- Remains -----------------------------------------------------------------------------


def candle_figure():
    """A person burned into a black twisted candle, hunched forward over the feet."""
    profile = [(0.30, 0.0), (0.24, 0.04), (0.16, 0.10), (0.15, 0.45), (0.13, 0.80), (0.18, 0.95),
               (0.21, 1.15), (0.19, 1.30), (0.10, 1.38), (0.09, 1.44), (0.11, 1.52), (0.10, 1.62),
               (0.04, 1.68), (0.0, 1.70)]
    body = subdivide(lathe(profile, paint="char", verts=18), 1)
    arms = [strut((side * 0.18, 0, 1.28), (side * 0.12, -0.30, 0.95), 0.05, "char", 8)
            for side in (-1, 1)]
    arms += [strut((side * 0.12, -0.30, 0.95), (side * 0.04, -0.38, 1.10), 0.045, "char", 8)
             for side in (-1, 1)]
    for part in [body] + arms:
        deform(part, twisted)
        deform(part, lumpy(0.035, 7.0, seed=3))


def twisted(points):
    """Twists a standing figure about its axis and bends its top forward."""
    height = np.clip(points[:, 2] / 1.7, 0, 1)
    out = points.copy()
    for i, (x, y, z) in enumerate(points):
        angle = 1.4 * height[i] ** 1.5
        out[i, 0] = x * math.cos(angle) - y * math.sin(angle)
        out[i, 1] = x * math.sin(angle) + y * math.cos(angle)
    out[:, 1] -= 0.45 * height**2
    out[:, 2] -= 0.18 * height**3
    return out


def boot_parts(at=(0, 0, 0), yaw=0.0, lying=False):
    """An army boot: sole, foot, heel and shaft (0.30 m long, 0.27 m tall)."""
    pieces = [
        box((0.11, 0.30, 0.03), (0, -0.01, 0.015), paint="sole", bevel=0.01),
        ball(0.07, (0, -0.07, 0.06), (0.75, 1.25, 0.6), "leather", 12, 6),
        box((0.10, 0.12, 0.10), (0, 0.07, 0.08), paint="leather", bevel=0.02),
        cylinder(0.055, 0.17, (0, 0.08, 0.185), paint="leather", verts=12),
        cylinder(0.058, 0.02, (0, 0.08, 0.27), paint="leather", verts=12, cap=False),
    ]
    for piece in pieces:
        deform(piece, lambda points: placed(points, at, yaw, lying))
    return pieces


def placed(points, at, yaw, lying):
    if lying:
        points = rotate(points, math.pi / 2, "y")
        points[:, 2] += 0.055
    return rotate(points, yaw) + np.array(at)


def boot():
    boot_parts()


def boot_pair():
    boot_parts(at=(-0.08, 0.0, 0.0), yaw=0.08)
    boot_parts(at=(0.12, 0.16, 0.0), yaw=-0.5, lying=True)


def boot_softened():
    """A boot gone soft, its shaft sagged forward over the toe."""
    pieces = boot_parts()
    for piece in pieces:
        deform(piece, sagged)
        deform(piece, lumpy(0.008, 30.0, seed=5))


def sagged(points):
    t = np.clip(points[:, 2] / 0.28, 0, 1)
    out = points.copy()
    out[:, 1] -= 0.10 * t**2
    out[:, 2] *= 1 - 0.45 * t
    out[:, 0] *= 1 + 0.25 * (1 - t)
    return out


def gas_mask(cracked=False):
    """A GP-5 mask lying face up: rubber hood, two eyepieces, the filter at the chin."""
    hood = ball(0.12, (0, 0, 0.06), (0.85, 1.1, 0.5), "rubber", 16, 8)
    if cracked:
        deform(hood, lambda points: points * np.array([1.06, 1.0, 0.8]))
    lens = "lens_cracked" if cracked else "lens"
    for side in (-1, 1):
        cylinder(0.034, 0.03, (side * 0.045, -0.035, 0.115), paint="rubber", verts=14)
        cylinder(0.028, 0.006, (side * 0.045, -0.035, 0.131), paint=lens, verts=14)
    cylinder(0.022, 0.03, (0, -0.125, 0.06), (math.pi / 2, 0, 0), "rubber", verts=10)
    cylinder(0.05, 0.085, (0, -0.18, 0.05), (math.pi / 2, 0, 0), "steel", verts=16)
    cylinder(0.045, 0.004, (0, -0.225, 0.05), (math.pi / 2, 0, 0), "black", verts=16)
    for side in (-1, 1):
        strut((side * 0.09, 0.02, 0.04), (side * 0.06, 0.14, 0.02), 0.01, "rubber", 4)


def gas_mask_cracked():
    gas_mask(cracked=True)


def rubber_suit():
    """A torn protective suit lying flat, folds pressed into it, one sleeve flung out."""
    pieces = [
        box((0.46, 0.62, 0.07), (0, 0.15, 0.035), paint="suit", bevel=0.03),
        ball(0.13, (0, 0.55, 0.06), (1.0, 1.1, 0.55), "suit", 12, 6),
        strut((-0.20, 0.38, 0.035), (-0.55, 0.10, 0.03), 0.06, "suit", 8),
        strut((-0.55, 0.10, 0.03), (-0.66, -0.18, 0.025), 0.055, "suit", 8),
        strut((0.20, 0.38, 0.035), (0.30, 0.0, 0.03), 0.06, "suit", 8),
        strut((0.30, 0.0, 0.03), (0.26, -0.22, 0.025), 0.05, "suit", 8),
        strut((-0.12, -0.16, 0.035), (-0.18, -0.62, 0.03), 0.075, "suit", 8),
        strut((-0.18, -0.62, 0.03), (-0.20, -1.05, 0.03), 0.065, "suit", 8),
        strut((0.12, -0.16, 0.035), (0.24, -0.60, 0.03), 0.075, "suit", 8),
        strut((0.24, -0.60, 0.03), (0.22, -0.86, 0.025), 0.06, "suit", 8),
        box((0.10, 0.16, 0.06), (-0.21, -1.10, 0.03), paint="sole", bevel=0.02),
    ]
    for piece in pieces:
        subdivide(piece, 1)
        deform(piece, flattened)
        deform(piece, lumpy(0.025, 6.0, seed=11))


def flattened(points):
    out = points.copy()
    out[:, 2] = np.clip(out[:, 2] * 0.6, 0.0, None)
    return out


def ceramic_container():
    """A lidded ceramic jar, the kind the Institute ships samples in."""
    lathe([(0.0, 0.0), (0.10, 0.0), (0.12, 0.03), (0.125, 0.22), (0.10, 0.26), (0.08, 0.27),
           (0.08, 0.29)], paint="ceramic", verts=20)
    lathe([(0.0, 0.285), (0.095, 0.285), (0.095, 0.305), (0.03, 0.32), (0.03, 0.345), (0.0, 0.345)],
          paint="ceramic", verts=20)


def lead_canister():
    """A leaded transport canister: thick walls, a bolted lid and a carrying bail."""
    lathe([(0.0, 0.0), (0.15, 0.0), (0.16, 0.02), (0.16, 0.38), (0.175, 0.39), (0.175, 0.43),
           (0.12, 0.45), (0.0, 0.45)], paint="lead", verts=20)
    for angle in np.linspace(0, 2 * math.pi, 8, endpoint=False):
        cylinder(0.012, 0.02, (0.16 * math.cos(angle), 0.16 * math.sin(angle), 0.44), paint="steel", verts=6)
    strut((0, -0.09, 0.45), (0, -0.07, 0.55), 0.01, "steel", 6)
    strut((0, 0.09, 0.45), (0, 0.07, 0.55), 0.01, "steel", 6)
    strut((0, -0.07, 0.55), (0, 0.07, 0.55), 0.01, "steel", 6)


def ampoule(at, yaw, paint):
    profile = [(0.0, 0.0), (0.008, 0.002), (0.009, 0.045), (0.004, 0.055), (0.002, 0.065),
               (0.004, 0.075), (0.0, 0.08)]
    obj = lathe(profile, paint=paint, verts=8)
    deform(obj, lambda points: rotate(rotate(points, math.pi / 2, "x"), yaw) + np.array(at))


def ampoule_bundle():
    """Six ampoules held by a rubber band, lying in a row."""
    for i, (x, z) in enumerate([(-0.018, 0.009), (0.0, 0.009), (0.018, 0.009),
                                 (-0.009, 0.024), (0.009, 0.024), (0.0, 0.039)]):
        ampoule((x, 0.04, z), 0.0, "glass_amber" if i % 2 else "glass_clear")
    cylinder(0.032, 0.008, (0, 0.0, 0.022), (math.pi / 2, 0, 0), "rubber", verts=12)


def bottle(at, yaw, paint, burst=False):
    profile = [(0.0, 0.0), (0.034, 0.0), (0.036, 0.01), (0.036, 0.17), (0.02, 0.21), (0.013, 0.24),
               (0.014, 0.26), (0.0, 0.26)]
    if burst:
        profile = profile[:4] + [(0.03, 0.15), (0.0, 0.15)]
    obj = lathe(profile, paint=paint, verts=12)

    def lay(points):
        points = rotate(points, math.pi / 2, "x")
        points[:, 2] += 0.036
        return rotate(points, yaw) + np.array(at)

    deform(obj, lay)
    if burst:
        deform(obj, lumpy(0.006, 40.0, seed=int(at[0] * 100)))


def burst_bottles():
    """Bottles burst where they lay, and their shards."""
    bottle((-0.12, 0.10, 0), 0.3, "glass_green", burst=True)
    bottle((0.10, -0.05, 0), -1.2, "glass_amber")
    bottle((0.02, 0.26, 0), 2.6, "glass_green", burst=True)
    for i, (x, y) in enumerate([(-0.02, -0.18), (0.14, 0.18), (-0.16, -0.06), (0.06, 0.06)]):
        box((0.03, 0.045, 0.004), (x, y, 0.002), (0, 0, i * 1.3), "glass_green" if i % 2 else "glass_amber")


def papers_and_boards():
    """Rotten boards dropped across each other and the papers that blew under them."""
    for at, yaw, z in [((-0.08, 0.0, 0.0125), 0.15, 0), ((0.12, 0.05, 0.0), -0.35, 1),
                       ((0.0, -0.05, 0.0), 1.2, 2)]:
        board = box((0.12, 0.95, 0.025), (at[0], at[1], 0.0125 + 0.026 * z), (0, 0, yaw), "wood")
        subdivide(board, 3)
        deform(board, lumpy(0.008, 5.0, seed=z))
    for i, (x, y, yaw) in enumerate([(0.18, -0.30, 0.4), (-0.22, 0.32, -0.2), (0.05, 0.40, 1.0),
                                     (-0.15, -0.38, 2.2)]):
        sheet = box((0.21, 0.30, 0.002), (x, y, 0.004 + 0.001 * i), (0, 0, yaw), "paper")
        subdivide(sheet, 3)
        deform(sheet, curled)


def curled(points):
    out = points.copy()
    center = points[:, :2].mean(axis=0)
    out[:, 2] += 1.2 * np.sum((points[:, :2] - center) ** 2, axis=1) ** 1.5 * 3.0
    return out


def skull(at, scale=1.0, yaw=0.0):
    pieces = [
        ball(0.085 * scale, at, (0.85, 1.05, 0.9), "bone", 12, 7),
        ball(0.05 * scale, (at[0], at[1] - 0.075 * scale, at[2] - 0.035 * scale), (1.0, 0.8, 0.8), "bone", 10, 5),
    ]
    for piece in pieces:
        deform(piece, lambda points: rotate(points, yaw, "z", at))


def ribcage(at, length, width, pairs, radius=0.008, up=0.08):
    """Rib pairs along -Y from `at`, each an arch of four bars over the spine."""
    for i in range(pairs):
        y = at[1] - i * length / pairs
        span = width * (0.75 + 0.25 * math.sin(math.pi * (i + 1) / (pairs + 1)))
        points = [(at[0] + span * s, y - 0.05 * abs(s), at[2] + up * (1 - abs(s) ** 2))
                  for s in (-1, -0.6, 0, 0.6, 1)]
        for a, b in zip(points, points[1:]):
            strut(a, b, radius, "bone", 4)


def spine(points, radius):
    for a, b in zip(points, points[1:]):
        strut(a, b, radius, "bone", 6)
        ball(radius * 1.4, b, (1.2, 0.8, 1.0), "bone", 6, 4)


def human_skeleton():
    """A skeleton lying on its back, 1.75 m from skull to heel."""
    z = 0.03
    skull((0, 0.78, 0.08))
    spine([(0, 0.66, z), (0, 0.50, z), (0, 0.30, z), (0, 0.12, z), (0, -0.02, z)], 0.017)
    ribcage((0, 0.56, z), 0.34, 0.16, 10, up=0.12)
    ball(0.13, (0, -0.06, 0.04), (1.0, 0.55, 0.35), "bone", 10, 5)
    for side in (-1, 1):
        strut((side * 0.05, 0.60, z), (side * 0.19, 0.58, z), 0.01, "bone")
        strut((side * 0.19, 0.58, z), (side * 0.25, 0.30, z), 0.016, "bone", 6)
        strut((side * 0.25, 0.30, z), (side * 0.30, 0.06, z), 0.013, "bone", 6)
        strut((side * 0.30, 0.06, z), (side * 0.32, -0.04, 0.02), 0.02, "bone", 4)
        strut((side * 0.09, -0.10, z), (side * 0.12, -0.52, z), 0.02, "bone", 6)
        ball(0.025, (side * 0.12, -0.53, z), paint="bone", segments=8, rings=4)
        strut((side * 0.12, -0.54, z), (side * 0.13, -0.92, z), 0.017, "bone", 6)
        box((0.06, 0.15, 0.03), (side * 0.13, -0.98, 0.02), paint="bone", bevel=0.01)


def partial_skeleton():
    """What scavengers and the Zone left: a skull, part of the chest and an arm, scattered."""
    z = 0.03
    skull((0.18, 0.45, 0.075), yaw=0.9)
    spine([(0, 0.28, z), (0, 0.12, z), (0.02, -0.04, z)], 0.017)
    ribcage((0, 0.26, z), 0.20, 0.13, 5)
    strut((-0.22, 0.10, z), (-0.30, -0.18, z), 0.016, "bone", 6)
    strut((-0.30, -0.18, z), (-0.20, -0.40, z), 0.013, "bone", 6)
    strut((0.15, -0.30, z), (0.05, -0.68, z), 0.02, "bone", 6)
    ball(0.11, (0.04, -0.12, 0.035), (1.0, 0.55, 0.32), "bone", 10, 5)


def dog_skeleton():
    """A dog's bones lying on their side, nose to tail 0.95 m."""
    z = 0.025
    skull((0.0, 0.40, 0.06), scale=0.8, yaw=0.0)
    ball(0.04, (0.0, 0.48, 0.045), (0.7, 1.6, 0.6), "bone", 8, 5)
    spine([(0, 0.32, 0.05), (0, 0.18, 0.06), (0, 0.02, 0.06), (0, -0.14, 0.05), (0, -0.26, 0.04),
           (0.03, -0.40, z), (0.07, -0.52, z)], 0.012)
    ribcage((0, 0.17, 0.05), 0.20, 0.08, 6, radius=0.006, up=0.06)
    for y, side in [(0.20, 1), (0.16, -1), (-0.22, 1), (-0.26, -1)]:
        strut((side * 0.03, y, z), (side * 0.18, y - 0.08, z), 0.01, "bone", 6)
        strut((side * 0.18, y - 0.08, z), (side * 0.32, y - 0.03, 0.015), 0.008, "bone", 6)


def bird_body(paint_feathers="feathers", spread=0.3, flat=False):
    """A crow: body, head, beak, the tail and two wings, folded back along the body by
    `spread` = 0 or spread wide at 1."""
    pieces = [
        ball(0.06, (0, 0, 0.05), (0.9, 1.6, 0.8), paint_feathers, 12, 6),
        ball(0.032, (0, 0.11, 0.045), paint=paint_feathers, segments=10, rings=5),
        cone(0.012, 0.0, 0.05, (0, 0.155, 0.045), (-math.pi / 2, 0, 0), "beak", 6),
        box((0.08, 0.10, 0.008), (0, -0.14, 0.02), (0.1, 0, 0), paint_feathers),
    ]
    for side in (-1, 1):
        wing = box((0.30, 0.10, 0.012), (0.15, 0.0, 0.0), paint=paint_feathers)
        deform(wing, tapered)
        # Hinged at the shoulder: swung back along the body when folded, out when spread.
        sweep = (1 - spread) * 1.35

        def hinged(points, side=side, sweep=sweep):
            points = rotate(points, -sweep, "z") * np.array([side, 1, 1])
            return points + np.array([side * 0.045, 0.04, 0.045])

        deform(wing, hinged)
        pieces.append(wing)
    if flat:
        for piece in pieces:
            deform(piece, lambda points: points * np.array([1.15, 1.15, 0.12]) + np.array([0, 0, 0.002]))


def tapered(points):
    out = points.copy()
    reach = np.clip(np.abs(points[:, 0]) / 0.30, 0, 1)
    out[:, 1] *= 1 - 0.5 * reach
    out[:, 1] -= 0.06 * reach
    return out


def bird_carcass():
    bird_body(spread=0.15)


def flattened_bird():
    """A crow pressed into the ground, wings spread: the bald's or a gravy's work."""
    bird_body(spread=1.0, flat=True)


# --- Interiors ---------------------------------------------------------------------------


def table_clutter():
    """A kitchen table left set: plates, cups, a radio, a toy car and a bear.

    No wire aerial on the radio: the far tier's decimation would erase it and shrink the frame."""
    top = 0.75
    box((0.80, 1.20, 0.04), (0, 0, top - 0.02), paint="wood", bevel=0.01)
    for x in (-0.35, 0.35):
        for y in (-0.54, 0.54):
            box((0.05, 0.05, top - 0.04), (x, y, (top - 0.04) / 2), paint="wood")
    for x, y in [(-0.2, 0.35), (0.2, 0.35), (-0.2, -0.05), (0.18, -0.30)]:
        lathe([(0.0, top), (0.08, top), (0.11, top + 0.015), (0.105, top + 0.02), (0.0, top + 0.008)],
              at=(x, y, 0), paint="ceramic", verts=16)
    for x, y in [(-0.05, 0.45), (0.28, 0.08)]:
        lathe([(0.0, top), (0.035, top), (0.04, top + 0.08), (0.036, top + 0.08), (0.0, top + 0.005)],
              at=(x, y, 0), paint="ceramic", verts=12)
    box((0.26, 0.10, 0.16), (-0.18, -0.42, top + 0.08), (0, 0, 0.2), "fabric", bevel=0.01)
    cylinder(0.04, 0.005, (-0.16, -0.48, top + 0.09), (math.pi / 2, 0, 0.2), "black", verts=12)
    box((0.07, 0.14, 0.04), (0.20, 0.10, top + 0.035), paint="toy", bevel=0.01)
    for x in (0.165, 0.235):
        for y in (0.05, 0.15):
            cylinder(0.015, 0.01, (x, y, top + 0.015), (0, math.pi / 2, 0), "black", verts=8)
    ball(0.06, (0.02, -0.18, top + 0.06), paint="fabric", segments=10, rings=6)
    ball(0.04, (0.02, -0.18, top + 0.15), paint="fabric", segments=10, rings=5)
    for x in (-0.03, 0.07):
        ball(0.015, (x, -0.18, top + 0.185), paint="fabric", segments=6, rings=4)


# --- Hardware ----------------------------------------------------------------------------


def hydraulic_lift():
    """A two-post garage lift, arms swung out, its paint gone to rust."""
    for side in (-1, 1):
        x = side * 1.55
        box((0.60, 0.50, 0.02), (x, 0, 0.01), paint="steel")
        box((0.28, 0.32, 2.80), (x, 0, 1.42), paint="paint_blue", bevel=0.02)
        box((0.32, 0.36, 0.30), (x - side * 0.06, 0, 0.75), paint="steel", bevel=0.02)
        for y, swing in ((-1, 0.5), (1, -0.3)):
            end = (x - side * 0.95, y * 0.55 + swing * 0.2, 0.62)
            strut((x - side * 0.12, y * 0.12, 0.66), end, 0.045, "steel", 6)
            cylinder(0.07, 0.06, (end[0], end[1], end[2] + 0.05), paint="black", verts=10)
        cylinder(0.05, 1.6, (x + side * 0.20, 0.12, 0.9), paint="steel", verts=10)
    box((3.38, 0.24, 0.20), (0, 0, 2.92), paint="paint_blue", bevel=0.02)
    box((0.22, 0.16, 0.30), (1.85, 0.22, 1.30), paint="paint_red", bevel=0.01)
    strut((1.55, 0.0, 2.70), (-1.55, 0.0, 2.70), 0.01, "black", 4)


def lattice(height, base, top_width, levels, paint="galvanized", leg=0.08, brace=0.035):
    """A square lattice mast: four legs tapering from `base` to `top_width`, braced in X."""
    corners = [(-1, -1), (1, -1), (1, 1), (-1, 1)]

    def corner(i, z):
        half = (base + (top_width - base) * z / height) / 2
        return (corners[i][0] * half, corners[i][1] * half, z)

    heights = [height * (k / levels) ** 0.85 for k in range(levels + 1)]
    for i in range(4):
        for low, high in zip(heights, heights[1:]):
            strut(corner(i, low), corner(i, high), leg, paint)
    for low, high in zip(heights, heights[1:]):
        for i in range(4):
            j = (i + 1) % 4
            strut(corner(i, low), corner(j, high), brace, paint)
            strut(corner(j, low), corner(i, high), brace, paint)
            strut(corner(i, high), corner(j, high), brace, paint)
    return corner


def pylon_parts():
    """A 110 kV lattice pylon: a 27 m mast, three crossarms and their insulator strings."""
    corner = lattice(24.0, 5.2, 1.6, 9)
    for i in range(4):
        x, y, _ = corner(i, 24.0)
        strut((x, y, 24.0), (x * 0.3, y * 0.3, 27.0), 0.06, "galvanized")
    for z, reach in ((16.5, 4.2), (20.0, 5.6), (23.5, 4.2)):
        half = (5.2 + (1.6 - 5.2) * z / 24.0) / 2
        for side in (-1, 1):
            tip = (side * reach, 0, z)
            for y in (-1, 1):
                strut((side * half, y * half, z), tip, 0.05, "galvanized")
                strut((side * half, y * half, z - 1.3), tip, 0.04, "galvanized")
            for k in range(8):
                ball(0.13, (side * (reach - 0.2), 0, z - 0.25 - 0.17 * k), (1, 1, 0.35), "glass_green", 10, 4)
            strut((side * (reach - 0.2), 0, z), (side * (reach - 0.2), 0, z - 1.6), 0.015, "steel", 4)


def pylon():
    pylon_parts()
    for x in (-2.6, 2.6):
        for y in (-2.6, 2.6):
            box((0.7, 0.7, 0.4), (x, y, 0.1), paint="concrete", bevel=0.03)


def toppled_pylon():
    """The same pylon fallen on its side, kinked at a third of its height, its leg stumps standing."""
    pylon_parts()
    mast = parts()
    for part in mast:
        deform(part, fallen)
    for x in (-2.6, 2.6):
        for y in (-2.6, 2.6):
            box((0.7, 0.7, 0.4), (x, y + 2.6, 0.1), paint="concrete", bevel=0.03)
            strut((x, y + 2.6, 0.2), (x * 0.95, y + 2.6 + 0.2, 1.6), 0.08, "galvanized")


def fallen(points):
    out = rotate(points, -math.pi / 2 * 0.97, "x")  # the top falls toward -Y (forward)
    reach = -out[:, 1]
    beyond = reach > 9.0
    kinked = rotate(out[beyond] - np.array([0, -9.0, 0]), 0.22, "z") + np.array([0, -9.0, 0])
    out[beyond] = kinked
    out[:, 2] -= out[:, 2].min()
    out[:, 1] += 2.6
    return out


def watchtower():
    """A UN Perimeter tower: four legs, a boarded platform at 6 m, rails, a ladder and a roof."""
    corner = lattice(6.0, 3.6, 2.8, 3, paint="paint_white", leg=0.09, brace=0.04)
    floor = 6.0
    box((3.4, 3.4, 0.12), (0, 0, floor + 0.06), paint="wood")
    for i in range(4):
        x, y, _ = corner(i, floor)
        strut((x, y, floor), (x * 1.1, y * 1.1, floor + 2.3), 0.06, "paint_white", 6)
    for z in (floor + 0.55, floor + 1.05):
        for i in range(4):
            j = (i + 1) % 4
            a, b = corner(i, floor), corner(j, floor)
            if i == 3:
                continue  # the ladder side is open
            strut((a[0] * 1.02, a[1] * 1.02, z), (b[0] * 1.02, b[1] * 1.02, z), 0.03, "paint_white", 6)
    box((1.6, 0.04, 0.95), (0, 1.62, floor + 0.6), paint="paint_white")
    roof = box((3.9, 3.9, 0.06), (0, 0, floor + 2.45), (0.06, 0, 0), "steel")
    deform(roof, lumpy(0.02, 2.0, seed=2))
    # The searchlight's plinth: its top, the tower's highest point, is the lamp's mount.
    box((0.8, 0.8, 0.25), (0, 0, floor + 2.6), paint="steel")
    for side in (-1, 1):
        strut((-1.75, side * 0.25, 0.0), (-1.55, side * 0.25, floor), 0.03, "steel", 4)
    for k in range(1, 20):
        z = k * floor / 20
        lean = 0.2 * z / floor
        strut((-1.75 + lean, -0.25, z), (-1.75 + lean, 0.25, z), 0.015, "steel", 4)


def searchlight():
    """A Perimeter searchlight: drum, lens, yoke and swivel base; it faces +Z (glTF)."""
    lathe([(0.0, 0.0), (0.30, 0.0), (0.30, 0.04), (0.10, 0.10), (0.08, 0.26)], paint="steel", verts=16)
    for side in (-1, 1):
        box((0.04, 0.10, 0.36), (side * 0.40, 0, 0.42), paint="steel")
    box((0.84, 0.10, 0.05), (0, 0, 0.27), paint="steel")
    drum_z = 0.58
    cylinder(0.34, 0.70, (0, 0, drum_z), (math.pi / 2, 0, 0), "paint_white", verts=20)
    cylinder(0.36, 0.06, (0, -0.36, drum_z), (math.pi / 2, 0, 0), "steel", verts=20)
    cylinder(0.31, 0.02, (0, -0.39, drum_z), (math.pi / 2, 0, 0), "lamp", verts=20)
    cylinder(0.24, 0.20, (0, 0.44, drum_z), (math.pi / 2, 0, 0), "steel", verts=16)
    for side in (-1, 1):
        cylinder(0.05, 0.06, (side * 0.36, 0, drum_z), (0, math.pi / 2, 0), "black", verts=10)


def pole_foot(height):
    box((0.5, 0.5, 0.3), (0, 0, 0.1), paint="concrete", bevel=0.03)
    cylinder(0.06, height, (0, 0, height / 2), paint="galvanized", verts=10)


def acoustic_pole():
    """A Perimeter listening post: 4 m pole, two horn microphones and the junction box."""
    pole_foot(4.0)
    box((0.30, 0.20, 0.40), (0, -0.14, 1.3), paint="paint_white", bevel=0.02)
    box((0.12, 0.08, 0.6), (0, 0.0, 3.6), paint="steel")
    for side in (-1, 1):
        cone(0.04, 0.20, 0.42, (side * 0.18, -0.15, 3.75), (math.pi / 2 - 0.2, 0, side * 0.6),
             "paint_white", 14)
    strut((0, -0.08, 1.5), (0, -0.07, 3.3), 0.015, "black", 4)


def motion_pole():
    """A Perimeter motion sensor: 3 m pole, a sensor head with its dome and a hood."""
    pole_foot(3.0)
    box((0.26, 0.34, 0.24), (0, -0.10, 2.95), paint="paint_white", bevel=0.02)
    ball(0.08, (0, -0.27, 2.95), (1, 0.6, 1), "lens", 12, 6)
    box((0.30, 0.42, 0.03), (0, -0.12, 3.09), (0.12, 0, 0), "steel")
    box((0.18, 0.12, 0.26), (0, 0.10, 1.2), paint="paint_white", bevel=0.01)
    strut((0, 0.06, 1.35), (0, 0.04, 2.83), 0.012, "black", 4)


def flatbed():
    """A 13.4 m railway flatcar on two two-axle bogies, gauge 1.435 m, its deck boards rotting."""
    length, width, deck = 13.4, 2.8, 1.30
    box((width, length, 0.12), (0, 0, deck - 0.06), paint="rust")
    for k in range(14):
        y = -length / 2 + (k + 0.5) * length / 14
        board = box((width - 0.06, length / 14 - 0.03, 0.05), (0, y, deck + 0.025), paint="wood")
        deform(board, lumpy(0.012, 3.0, seed=k))
    for side in (-1, 1):
        box((0.16, length, 0.32), (side * (width / 2 - 0.08), 0, deck - 0.22), paint="rust")
        for k in range(7):
            y = -length / 2 + 0.9 + k * (length - 1.8) / 6
            box((0.10, 0.10, 0.18), (side * (width / 2 + 0.03), y, deck - 0.10), paint="rust")
    box((0.30, length - 1.0, 0.36), (0, 0, deck - 0.30), paint="rust")
    for end in (-1, 1):
        y0 = end * (length / 2 - 2.0)
        box((2.10, 2.6, 0.22), (0, y0, WHEEL + 0.05), paint="rust", bevel=0.03)
        for axle in (-0.925, 0.925):
            y = y0 + axle
            cylinder(0.08, GAUGE + 0.2, (0, y, WHEEL), (0, math.pi / 2, 0), "steel", verts=8)
            for side in (-1, 1):
                cylinder(WHEEL, 0.13, (side * (GAUGE / 2 + 0.035), y, WHEEL), (0, math.pi / 2, 0),
                         "rust", verts=18)
        box((0.5, 0.5, 0.3), (0, y0, WHEEL + 0.30), paint="steel")
        box((0.25, 0.6, 0.25), (0, end * (length / 2 + 0.25), deck - 0.30), paint="steel")


def metal_scrap():
    """A torn sheet wrung around its length, with two chipped edges."""
    vertices = []
    faces = []
    sections = 13
    for i in range(sections):
        t = i / (sections - 1)
        tilt = 1.4 * math.pi * t
        width = 0.17 * (0.85 + 0.15 * math.sin(17.0 * t))
        x = 0.08 * math.sin(2.5 * math.pi * t)
        z = 0.18 * math.sin(math.pi * t) ** 2 + 0.035 * math.sin(4.0 * math.pi * t)
        for side, skin in [(-1, -1), (1, -1), (1, 1), (-1, 1)]:
            across, thickness = width * side, 0.009 * skin
            vertices.append((
                x + across * math.cos(tilt) - thickness * math.sin(tilt),
                t - 0.5 + 0.028 * side * math.sin(27.0 * t),
                z + across * math.sin(tilt) + thickness * math.cos(tilt),
            ))
        if i:
            for corner in range(4):
                next_corner = (corner + 1) % 4
                first = 4 * (i - 1)
                faces.append((first + corner, first + next_corner, first + next_corner + 4, first + corner + 4))
    faces.extend([(3, 2, 1, 0), tuple(range(4 * (sections - 1), 4 * sections))])
    mesh = bpy.data.meshes.new("wrung_sheet")
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    obj = bpy.data.objects.new("wrung_sheet", mesh)
    bpy.context.collection.objects.link(obj)
    painted(obj, "steel")


BUILDS = {
    "candle_figure": candle_figure,
    "boot": boot,
    "boot_pair": boot_pair,
    "boot_softened": boot_softened,
    "gas_mask": gas_mask,
    "gas_mask_cracked": gas_mask_cracked,
    "rubber_suit": rubber_suit,
    "ceramic_container": ceramic_container,
    "lead_canister": lead_canister,
    "ampoule_bundle": ampoule_bundle,
    "burst_bottles": burst_bottles,
    "papers_and_boards": papers_and_boards,
    "human_skeleton": human_skeleton,
    "partial_skeleton": partial_skeleton,
    "dog_skeleton": dog_skeleton,
    "bird_carcass": bird_carcass,
    "flattened_bird": flattened_bird,
    "metal_scrap": metal_scrap,
    "table_clutter": table_clutter,
    "hydraulic_lift": hydraulic_lift,
    "pylon": pylon,
    "toppled_pylon": toppled_pylon,
    "watchtower": watchtower,
    "searchlight": searchlight,
    "acoustic_pole": acoustic_pole,
    "motion_pole": motion_pole,
    "flatbed": flatbed,
}


# --- Paint, bake and export --------------------------------------------------------------


_MATERIALS = {}


def material(paint):
    """A paint's procedural material: two tones by noise, grime toward the ground, cracks on glass."""
    if paint in _MATERIALS:
        return _MATERIALS[paint]
    first, second = PAINTS[paint]
    made = bpy.data.materials.new(paint)
    made.use_nodes = True
    nodes, links = made.node_tree.nodes, made.node_tree.links
    shader = nodes["Principled BSDF"]
    coordinates = nodes.new("ShaderNodeTexCoord")
    blotches = nodes.new("ShaderNodeTexNoise")
    blotches.inputs["Scale"].default_value = 9.0
    blotches.inputs["Detail"].default_value = 8.0
    links.new(coordinates.outputs["Generated"], blotches.inputs["Vector"])
    tones = nodes.new("ShaderNodeMix")
    tones.data_type = "RGBA"
    tones.inputs["A"].default_value, tones.inputs["B"].default_value = first, second
    ramp = nodes.new("ShaderNodeMapRange")
    ramp.inputs["From Min"].default_value, ramp.inputs["From Max"].default_value = 0.35, 0.65
    links.new(blotches.outputs["Fac"], ramp.inputs["Value"])
    links.new(ramp.outputs["Result"], tones.inputs["Factor"])
    color = tones.outputs["Result"]
    if paint == "lens_cracked":
        cracks = nodes.new("ShaderNodeTexVoronoi")
        cracks.feature = "DISTANCE_TO_EDGE"
        cracks.inputs["Scale"].default_value = 60.0
        links.new(coordinates.outputs["Generated"], cracks.inputs["Vector"])
        line = nodes.new("ShaderNodeMapRange")
        line.inputs["From Min"].default_value, line.inputs["From Max"].default_value = 0.0, 0.03
        links.new(cracks.outputs["Distance"], line.inputs["Value"])
        crack = nodes.new("ShaderNodeMix")
        crack.data_type = "RGBA"
        crack.inputs["A"].default_value = srgb(196, 204, 204)
        links.new(color, crack.inputs["B"])
        links.new(line.outputs["Result"], crack.inputs["Factor"])
        color = crack.outputs["Result"]
    # Dirt splashed up from the ground: darker in the lowest tenth of the prop.
    height = nodes.new("ShaderNodeSeparateXYZ")
    links.new(coordinates.outputs["Generated"], height.inputs["Vector"])
    dirt = nodes.new("ShaderNodeMapRange")
    dirt.inputs["From Min"].default_value, dirt.inputs["From Max"].default_value = 0.0, 0.12
    dirt.inputs["To Min"].default_value, dirt.inputs["To Max"].default_value = 0.55, 1.0
    links.new(height.outputs["Z"], dirt.inputs["Value"])
    grimed = nodes.new("ShaderNodeMix")
    grimed.data_type = "RGBA"
    grimed.blend_type = "MULTIPLY"
    grimed.inputs["Factor"].default_value = 1.0
    links.new(color, grimed.inputs["A"])
    links.new(dirt.outputs["Result"], grimed.inputs["B"])
    links.new(grimed.outputs["Result"], shader.inputs["Base Color"])
    _MATERIALS[paint] = made
    return made


def joined():
    meshes = parts()
    bpy.ops.object.select_all(action="DESELECT")
    for obj in meshes:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = meshes[0]
    bpy.ops.object.join()
    obj = active()
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    return obj


def framed(obj):
    """Grounds the prop, centers its footprint and turns its longest side along Blender -Y."""
    corners = np.empty(len(obj.data.vertices) * 3)
    obj.data.vertices.foreach_get("co", corners)
    corners = corners.reshape(-1, 3)
    low, high = corners.min(axis=0), corners.max(axis=0)
    if high[0] - low[0] > high[1] - low[1]:
        corners = rotate(corners, math.pi / 2)
        low, high = corners.min(axis=0), corners.max(axis=0)
    center = np.array([(low[0] + high[0]) / 2, (low[1] + high[1]) / 2, low[2]])
    obj.data.vertices.foreach_set("co", (corners - center).ravel())
    obj.data.update()
    return high - low


def unwrapped(obj):
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.mesh.quads_convert_to_tris()
    bpy.ops.uv.smart_project(angle_limit=math.radians(60), island_margin=0.01, scale_to_bounds=True)
    bpy.ops.object.mode_set(mode="OBJECT")
    obj.data.shade_smooth()
    obj.data.set_sharp_from_angle(angle=math.radians(40))


def baked(obj, name, out_dir, size):
    """Bakes the paints and ground AO into one image and leaves `obj` with one material using it.

    The AO reaches a tenth of the prop's size: contact with the ground and creases darken,
    while a tall mast's struts are not shadowed by the whole ground plane below them.
    """
    scene = bpy.context.scene
    scene.world = bpy.data.worlds.new("bake")
    scene.world.light_settings.distance = 0.1 * float(max(size))
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.render.threads_mode, scene.render.threads = "FIXED", 4
    scene.render.bake.margin = 6
    color = bpy.data.images.new(f"{name}_color", TEXTURE, TEXTURE)
    shade = bpy.data.images.new(f"{name}_ao", TEXTURE, TEXTURE, float_buffer=True)
    shade.colorspace_settings.name = "Non-Color"

    def target(image):
        for slot in obj.material_slots:
            nodes = slot.material.node_tree.nodes
            node = nodes.get("bake") or nodes.new("ShaderNodeTexImage")
            node.name, node.image = "bake", image
            nodes.active = node

    target(color)
    scene.cycles.samples = 1
    bpy.ops.object.bake(type="DIFFUSE", pass_filter={"COLOR"})
    bpy.ops.mesh.primitive_plane_add(size=1000, location=(0, 0, -0.001))
    ground = active()
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    ground.select_set(False)
    target(shade)
    scene.cycles.samples = 64
    bpy.ops.object.bake(type="AO")
    bpy.data.objects.remove(ground)

    pixels = np.empty(TEXTURE * TEXTURE * 4, dtype=np.float32)
    color.pixels.foreach_get(pixels)
    occlusion = np.empty_like(pixels)
    shade.pixels.foreach_get(occlusion)
    pixels = pixels.reshape(-1, 4)
    pixels[:, :3] *= 0.45 + 0.55 * occlusion.reshape(-1, 4)[:, :1]
    pixels[:, 3] = 1.0
    color.pixels.foreach_set(pixels.ravel())
    color.filepath_raw = str(out_dir / f"{name}.png")
    color.file_format = "PNG"
    color.save()

    final = bpy.data.materials.new(f"zone_{name}")
    final.use_nodes = True
    shader = final.node_tree.nodes["Principled BSDF"]
    shader.inputs["Roughness"].default_value = 0.85
    shader.inputs["Metallic"].default_value = 0.0
    texture = final.node_tree.nodes.new("ShaderNodeTexImage")
    texture.image = color
    final.node_tree.links.new(texture.outputs["Color"], shader.inputs["Base Color"])
    obj.data.materials.clear()
    obj.data.materials.append(final)
    for polygon in obj.data.polygons:
        polygon.material_index = 0


def build(name, out_dir):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    _MATERIALS.clear()
    BUILDS[name]()
    obj = joined()
    size = framed(obj)
    unwrapped(obj)
    baked(obj, name, out_dir, size)
    obj.name = obj.data.name = name
    target = out_dir / f"{name}.glb"
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.ops.export_scene.gltf(
        filepath=str(target), export_format="GLB", use_selection=True, export_yup=True,
        export_apply=True, export_image_format="AUTO", export_animations=False,
    )
    (out_dir / f"{name}.png").unlink(missing_ok=True)
    print(f"{target}: {len(obj.data.polygons)} triangles, "
          f"{size[0]:.2f} x {size[2]:.2f} x {size[1]:.2f} m (across, up, along)", flush=True)


def main():
    arguments = sys.argv[sys.argv.index("--") + 1 :]
    out_dir = Path(arguments[0]).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    names = arguments[1:] or list(BUILDS)
    unknown = sorted(set(names) - set(BUILDS))
    if unknown:
        raise SystemExit(f"unknown props: {', '.join(unknown)}")
    for name in names:
        build(name, out_dir)


main()
