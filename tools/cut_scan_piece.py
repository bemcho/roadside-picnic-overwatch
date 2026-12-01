"""Cut one piece out of a multi-object scan, in headless Blender, and stand it up in meters.

A Tripo scan of a scene (a train of four cars, a yard of wrecks) is one mesh. This keeps the
faces whose centers lie inside a box (glTF axes: x, y up, z), scales the piece uniformly so
its width across x is --width meters, centers its footprint on the origin and grounds it at
y = 0. Material and texture ride along untouched; the GLB written has one mesh, one
primitive and an identity node, so the game can load it by mesh (`load_single_primitive`).

    "$BLENDER" -b --factory-startup --python-exit-code 1 -P tools/cut_scan_piece.py -- \\
        train.glb boxcar.glb --box=-0.23,-0.2,-0.215,0,0.2,0.31 --width 3.0

Find the boxes with agentic-tooling's glb-components (`list`), which prints each connected
piece's glTF bounds. The longest side should run along z (the game's forward axis): when it
does not, --turn yaws the piece (degrees about the up axis, counter-clockwise seen from above,
after the cut and before the width is measured). A whole model is a box around all of it.
"""

import argparse
import sys

import bpy
import numpy as np


def arguments():
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("source")
    parser.add_argument("target")
    parser.add_argument("--box", required=True, help="xmin,ymin,zmin,xmax,ymax,zmax in glTF axes")
    parser.add_argument("--width", type=float, required=True, help="meters across x")
    parser.add_argument("--turn", type=float, default=0.0, help="yaw in degrees after the cut")
    return parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])


def to_blender(box):
    """glTF (x, y up, z) corners to Blender's (x, -z, y up)."""
    (x0, y0, z0), (x1, y1, z1) = box
    return np.array([x0, -z1, y0]), np.array([x1, -z0, y1])


def main():
    args = arguments()
    values = [float(value) for value in args.box.split(",")]
    low, high = to_blender((values[:3], values[3:]))

    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=args.source)
    meshes = [obj for obj in bpy.context.scene.objects if obj.type == "MESH"]
    if len(meshes) != 1:
        raise SystemExit(f"expected one mesh, found {len(meshes)}")
    obj = meshes[0]
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)

    mesh = obj.data
    centers = np.empty(len(mesh.polygons) * 3)
    mesh.polygons.foreach_get("center", centers)
    centers = centers.reshape(-1, 3)
    outside = ~np.all((centers >= low) & (centers <= high), axis=1)
    bpy.context.tool_settings.mesh_select_mode = (False, False, True)
    mesh.polygons.foreach_set("select", outside)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.delete(type="FACE")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.mesh.delete_loose()
    bpy.ops.object.mode_set(mode="OBJECT")
    if not mesh.polygons:
        raise SystemExit("the box holds no faces")

    if args.turn:
        # A yaw about glTF's up axis is the same yaw about Blender's z; applying it as the
        # object's rotation turns the imported normals with the vertices.
        obj.rotation_mode = "XYZ"
        obj.rotation_euler = (0.0, 0.0, np.radians(args.turn))
        bpy.ops.object.transform_apply(location=False, rotation=True, scale=False)

    corners = np.empty(len(mesh.vertices) * 3)
    mesh.vertices.foreach_get("co", corners)
    corners = corners.reshape(-1, 3)
    lo, hi = corners.min(axis=0), corners.max(axis=0)
    scale = args.width / (hi[0] - lo[0])
    center = np.array([(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, lo[2]])
    mesh.vertices.foreach_set("co", ((corners - center) * scale).ravel())
    mesh.update()

    bpy.ops.export_scene.gltf(
        filepath=args.target,
        export_format="GLB",
        use_selection=True,
        export_yup=True,
        export_apply=True,
        export_image_format="AUTO",
        export_animations=False,
    )
    size = (hi - lo) * scale
    print(f"{args.target}: {len(mesh.polygons)} faces, {size[0]:.2f} x {size[2]:.2f} x {size[1]:.2f} m "
          f"(across, up, along), scale {scale:.2f}")


main()
