# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it. Game features and bugs go in
`doc/to-do.txt`, not here. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

## The thornbush's far LOD stays thinner than its near model at twice the budget

- **What:** `tools/build_far_lod.py` collapse-decimates the near model, which removes whole UV
  islands and thin parts first. `DENSER` in `tools/build_far_plant_lods.py` now doubles the
  thornbush's and the shrub's budgets (1,455 and 1,457 triangles), which fixed the shrub's holey
  shell (soft IoU 0.66 -> 0.78 at 30 m, 0.67 -> 0.79 at 66 m). The thornbush rose only from
  0.39 / 0.48 to 0.50 / 0.60 (30 m / 66 m, textured renders at 25 degrees, three azimuths). It reaches
  0.60 / 0.70 at 2,181 triangles (3x) and plateaus at 0.62 / 0.72 by 2,907; for scale, the near model
  scores 0.62 / 0.75 against itself turned by 6 degrees.
- **How it shows:** past the 30 m hand-over the thornbush keeps its main branches but loses many
  fine twigs, so it reads sparser than up close.
- **Where:** `assets/models/plants/low/thornbush.glb`, `DENSER` in `tools/build_far_plant_lods.py`.
- **Found:** 2026-12-01 (branch `far-plant-lod-budget`), measured on branch `thornbush-far-lod`.
  Tried at the same budget, none better than plain collapse: thin parts protected by a decimate
  vertex group (0.50 / 0.61), twigs thickened to a 6-14 mm minimum before collapsing
  (0.51 / 0.63), welded UV seams (webs the twigs into sheets; the collapse stalls at 3,284 until
  the 278 edges with three or more faces are split), and 3-6 crossed alpha cards baked from the
  near model, in wedges or whole (0.42-0.54 / 0.51-0.60, and worse from steep views). Numbers,
  sheet, card baker and scorer in
  `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-01-thornbush-far-lod/`.
- **Fix:** if the thornbush should read denser at 30-66 m, set its `DENSER` factor to 3 (2,181
  triangles; the plant far tier's GPU cost measured negligible on 2026-12-01) and rebuild it with
  `python3 tools/build_far_plant_lods.py thornbush`.
