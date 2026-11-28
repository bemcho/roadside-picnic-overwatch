"""Prepare a Zone machine (the mecha stag, the walker drones) for the wildlife rig.

Run inside Blender. It joins the model into one mesh with one material, turns it
to face +Z (glTF), scales its longest side to 1 (the creature's `Kind::model`
scale gives metres), centres it over the origin and stands it on y = 0. A model
without UVs (the walker drones) is unwrapped with Smart UV Project and painted
with the base colour of `--texture-from`, so the machines share one texture.

    blender -b --factory-startup --python-exit-code 1 -P tools/prepare_zone_machine.py -- \
        SOURCE.glb OUT.glb --yaw DEGREES [--texture-from TEXTURED.glb]

The full pipeline for each machine (see Wildlife in doc/world-reference.md):
glTF Transform simplify on the dense source first, this script, then resize to
2048 and `tools/compress_glb_textures.py --external-images` last.
"""

import argparse
import math
import sys

import bpy
from mathutils import Matrix, Vector


def arguments():
    parser = argparse.ArgumentParser()
    parser.add_argument("source")
    parser.add_argument("out")
    parser.add_argument("--yaw", type=float, required=True, help="degrees about +Y that face it +Z")
    parser.add_argument("--texture-from", help="GLB whose base colour paints an unwrapped model")
    return parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])


def import_meshes(path):
    """The mesh objects a GLB brings in."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=path)
    return [o for o in bpy.data.objects if o not in before and o.type == "MESH"]


def borrowed_image(path):
    """The base colour image of the first material in `path`; its objects are removed."""
    objects = import_meshes(path)
    material = objects[0].active_material
    image = next(n.image for n in material.node_tree.nodes if n.type == "TEX_IMAGE")
    for o in objects:
        bpy.data.objects.remove(o)
    return image


def joined(objects):
    """One object holding every mesh, its transforms applied."""
    bpy.ops.object.select_all(action="DESELECT")
    for o in objects:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objects[0]
    if len(objects) > 1:
        bpy.ops.object.join()
    body = bpy.context.view_layer.objects.active
    bpy.ops.object.parent_clear(type="CLEAR_KEEP_TRANSFORM")
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    return body


def normalise(body, yaw):
    """Face +Z, longest side 1, centred over the origin, standing on the ground."""
    # Blender is Z-up: glTF's yaw about +Y is a turn about Blender's +Z.
    body.data.transform(Matrix.Rotation(math.radians(yaw), 4, "Z"))
    points = [v.co for v in body.data.vertices]
    low = Vector(min(p[i] for p in points) for i in range(3))
    high = Vector(max(p[i] for p in points) for i in range(3))
    scale = 1.0 / max(high - low)
    centre = (low + high) / 2
    body.data.transform(
        Matrix.Scale(scale, 4) @ Matrix.Translation((-centre.x, -centre.y, -low.z))
    )


def paint(body, image):
    """Unwrap the model and give it one material showing `image`."""
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(66), island_margin=0.002)
    bpy.ops.object.mode_set(mode="OBJECT")
    material = bpy.data.materials.new("zone_machine")
    material.use_nodes = True
    shader = material.node_tree.nodes["Principled BSDF"]
    texture = material.node_tree.nodes.new("ShaderNodeTexImage")
    texture.image = image
    material.node_tree.links.new(texture.outputs["Color"], shader.inputs["Base Color"])
    body.data.materials.clear()
    body.data.materials.append(material)


def finish(body):
    """One material, the source's own or the borrowed one, matte like the stag's."""
    material = body.active_material
    shader = material.node_tree.nodes.get("Principled BSDF")
    shader.inputs["Metallic"].default_value = 0.0
    shader.inputs["Roughness"].default_value = 0.9
    while len(body.data.materials) > 1:
        body.data.materials.pop()
    # The shared texture's name names its KTX2 file (compress_glb_textures.py --external-images).
    for node in material.node_tree.nodes:
        if node.type == "TEX_IMAGE":
            node.image.name = "zone_machine_basecolor"


def main():
    args = arguments()
    bpy.ops.wm.read_factory_settings(use_empty=True)
    image = borrowed_image(args.texture_from) if args.texture_from else None
    body = joined(import_meshes(args.source))
    normalise(body, args.yaw)
    if not body.data.uv_layers:
        if image is None:
            sys.exit(f"{args.source} has no UVs: pass --texture-from")
        paint(body, image)
    finish(body)
    bpy.ops.export_scene.gltf(
        filepath=args.out,
        export_format="GLB",
        use_selection=True,
        export_yup=True,
        export_apply=True,
        export_tangents=False,
        export_animations=False,
    )


main()
