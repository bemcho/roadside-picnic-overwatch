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

## LOD tiers are uneven and unmeasured, and some classes have no chain

- **What:** the tier choices come from three different decimators with three different error
  metrics, and nothing measures what each tier delivers on screen:
  - far LODs use a flat absolute budget of 450 triangles regardless of the asset's size
    (`tools/build_far_lod.py:61,67,85`), so a 0.5 m grass tuft and a 2.5 m thornbush get the same
    allowance, with no screen-size or silhouette term;
  - `gltf-transform simplify` is position-only (`--ratio 0.0015` for wildlife, i.e. 0.15 %, 0.02
    for the Institute stand-in) and `tools/slim_dense_model.py` itself records that this path
    "crumples the shading on these scans";
  - trees have no middle tier: a ~500-triangle cutout beyond 8 m, then a 1.9 M-triangle scan
    within it (`src/world/plants.rs` `FULL_RANGE 8.0`), so forests read as flat crowns until the
    player is almost touching a trunk;
  - animals, mutants, vehicles, artifacts, hangar props, guards and Borscht people ship a single
    mesh at every distance (asset tables in `src/assets/mod.rs`).
- **How it shows:** exactly the "some models look low quality" complaint — worst on trees beyond
  8 m, wildlife at 0.15 % seen close, and traffic vehicles.
- **Found:** 2026-11-29, quality research pass; `LODLab` (Julia) measures triangles against
  screen-projected pixels per tier at each class's own swap distance, and flags assets more than
  4x off the median.
- **Fix:** one error metric instead of three — budget triangles proportional to screen-projected
  area at the tier's swap distance, decimate with a normal-weighted collapse, and add the missing
  middle tiers where `LODLab` flags a gap (trees first). Keep the deterministic asset paths.

## Texture resolution is fixed per class and ignores how large an asset gets on screen

- **What:** resolution is an authoring choice per class (1024 wildlife/props, 2048 hangar/machines,
  4K Tripo heroes, 8K sphere/Borscht) with nothing tying it to maximum on-screen size. Two
  extremes are measured: a 4096 squared traffic atlas (~22 MB of VRAM) stays resident for three
  4-6k-triangle cars never seen close, and the 14 artifact 4K PBR scans are archived and unused
  while `ARTIFACTS` names the medium files.
- **How it shows:** VRAM spent where it cannot be seen (traffic atlas), and detail paid for and
  thrown away (artifact scans); `GPU_BYTES_PER_FILE_BYTE` pressure and scan admission are both
  affected.
- **Found:** 2026-11-29, quality research pass.
- **Fix:** size each class's textures by the largest projected pixels it can occupy from the
  highest camera it is seen from, then shrink the traffic atlas to 2048 with island padding and
  re-pack (a mip-bleed risk without padding), and either ship or delete the archived artifact 4K
  scans. `VramLab` and `TextureLab` can grade the result: VRAM cost before and after, sharpness of
  the rendered frame.
