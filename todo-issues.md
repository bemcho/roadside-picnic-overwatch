# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it. Game features and bugs go in
`doc/to-do.txt`, not here. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

## Collapse decimation erases the thornbush's twigs in its far LOD

- **What:** `tools/build_far_lod.py` collapse-decimates the near model, which deletes whole thin
  parts (twigs, blades, stems) first. For the thornbush (thin bare branches) no affordable budget
  keeps its silhouette: soft IoU against its near model at in-game size is 0.35 at its 727-triangle
  budget and only 0.53 at 2,000. The shrub's dense foliage turns to a holey shell (0.64 at 729).
- **How it shows:** at the 30 m hand-over the thornbush loses most of its branches and shrinks to its
  base clump; it stays thin out to 66 m.
- **Where:** `assets/models/plants/low/{thornbush,shrub}.glb`, built by
  `tools/build_far_plant_lods.py` -> `tools/build_far_lod.py`.
- **Found:** 2026-12-01, while budgeting far LODs by projected area (branch
  `far-plant-lod-budget`). Silhouette sweep 150-2,000 triangles for all 15 species, renders and
  scripts in `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-01-far-plant-lod/`.
- **Fix:** try a decimation that keeps thin parts (vertex-group weights from edge length or
  thickness, or a planar dissolve pass before collapsing), or give the thornbush a far LOD of
  crossed cards baked from the near model; compare IoU with `score_silhouettes.py` there.
