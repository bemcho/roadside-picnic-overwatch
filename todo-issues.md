# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it. Game features and bugs go in
`doc/to-do.txt`, not here. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

## Playtests on Xvfb fall into a slow mode: ~600 ms frames with the GPU idle

- **What:** some runs of the same build and walk (walk.sh `-x 389 -z -264.5`, W held 25 s) run
  at ~610 ms a frame for the whole session instead of ~33 ms. In that mode the render world's
  uploads crawl: `allocate_and_free_meshes` ~320 ms and `prepare_assets<GpuImage>` ~240 ms a
  frame, each scan taking 6-7 s to land at the paced 12 MB a frame, while the GPU sits in
  P8/P5 at 3-33 % utilization. Without the upload pacing (`gpu_scans/upload.rs` removed) the
  mode still occurs, milder: p50 71 ms with 1.5 s frames as whole scans land.
- **How it shows:** bimodal p50 (33 vs 610 ms) between identical runs: 1 of 5 and 1 of 6 runs
  in one session, 5 of 6 an hour later, and 3 of 3 traced (`trace_chrome`) runs. VRAM budget,
  RAM read, CPU governor/power (performance, on AC) and kernel memory stalls
  (`compact_stall`, `allocstall_*`, direct scans) do not differ between good and bad runs.
  Any measurement taken in the mode is wrong for the render world (main-world system times
  still match).
- **Where:** `~/Projects/agentic/agentic-tooling/testing/roadside-playtest-walk/walk.sh`,
  `run-traced.sh`, the game's `gpu_scans/upload.rs` and Bevy's mesh allocator/`write_buffer`.
- **Found:** 2026-11-30, while measuring the locator ring (`locator-patch`).
- **Likely cause:** the NVIDIA driver's own governor holding the GPU at low clocks, which
  `doc/world-reference.md` (RAM and GPU, *Light clustering*) already records in about one run
  in three; there it cost GPU light clustering 30-44 ms a view. Here it slows every staging
  write, and the paced upload pays that every frame instead of once per scan.
- **Fix:** have walk.sh and run-traced.sh log P-states by default and flag a run whose p50 is
  off the usual band, so no measurement is taken in the mode unawares; measure with
  PowerMizer at "Prefer Maximum Performance" when the user allows changing it. On players'
  machines the mode is possible, so make the upload budget adapt to the measured cost of the
  frames that upload (fewer bytes, or every other frame, when an upload frame runs long),
  so the paced mode cannot pin every frame at 600 ms.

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
