# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it. Game features and bugs go in
`doc/to-do.txt`, not here. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

## Far plant LODs get a flat 450-triangle budget whatever their size

- **What:** `tools/build_far_lod.py:61,67,85` budgets every far LOD at 450 triangles, so a 0.5 m
  grass tuft and a 2.5 m thornbush get the same allowance, with no screen-size or silhouette term.
- **How it shows:** large bushes thin out between 30 m (where the textured model hands over) and
  66 m, while small weeds carry more triangles than they can show.
- **Found:** 2026-11-29, quality research pass (`LODLab`, Julia, measures triangles against
  screen-projected pixels at each class's swap distance). Narrowed 2026-11-30: trees got a middle
  tier (branch `tree-middle-tier`); wildlife ships 38-40k triangles (about 2% of its scans; the
  documented 0.0015 ratio was stale and is corrected), and a normal-weighted rebuild at that budget renders the same, so it
  stays; the other single-mesh classes are not a tooling defect.
- **Fix:** budget triangles proportional to the asset's projected area at `NEAR` (30 m), then
  regenerate `assets/models/plants/low/` and compare renders before and after.
