"""Bring the Tripo Borscht hall diorama to real size: floor at 0, centred, 5.7 m per unit.

The source (the assets workspace's tripo-out/borscht-hall-aaaa8c2a/model.glb) is one fused mesh
about one unit long with its floor at z = -0.222. At 5.7 m per unit its door is 1.97 m tall, the bar
counter 0.94 m, the tables 0.91 m and the booth seats 0.43 m: the scale that keeps a 1.8 m person
plausible beside both the door and the furniture. The texture is kept native (8192 px); the
simplify's 0.0002 error (0.7 mm on the hall's 3.5 m radius) leaves 300,879 of 1.82M triangles.

  blender -b --factory-startup --python-exit-code 1 --python tools/place_borscht_hall.py -- \
      model.glb placed.glb
  npx @gltf-transform/cli@4 simplify placed.glb assets/models/borscht/uhd/hall.glb \
      --ratio 0 --error 0.0002
  python3 tools/compress_glb_textures.py assets/models/borscht/uhd/hall.glb

Axes after export (glTF): the window wall is -Z, the shelves and the door are on the -X wall, the bar
counter runs along +Z with its stools outside it, and +X is open.
"""

import sys

import bpy
from mathutils import Matrix, Vector

METERS_PER_UNIT = 5.7
FLOOR = -0.222

src, dst = sys.argv[sys.argv.index('--') + 1:][:2]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=src)
hall = next(o for o in bpy.data.objects if o.type == 'MESH')
corners = [hall.matrix_world @ Vector(c) for c in hall.bound_box]
middle = sum(corners, Vector()) / 8
move = Matrix.Translation((-middle.x, -middle.y, -FLOOR))
hall.matrix_world = Matrix.Scale(METERS_PER_UNIT, 4) @ move @ hall.matrix_world
bpy.ops.object.select_all(action='SELECT')
bpy.context.view_layer.objects.active = hall
bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
bpy.ops.export_scene.gltf(filepath=dst, export_format='GLB', export_image_format='AUTO',
                          export_apply=True)
print('EXPORTED', dst)
