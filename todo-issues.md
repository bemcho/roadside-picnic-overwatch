# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it. Game features and bugs go in
`doc/to-do.txt`, not here. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

## Shroud culling re-tests every visible entity each frame

- **What:** `cull_shrouded` (`src/world/shroud.rs`) re-tests every visible entity in every view
  and the sun cascade every frame, a bounds lookup plus five `Explored::hides` per entity, while
  the shroud mask itself is already dirty-flagged (`paint_shroud_mask`).
- **How it shows:** 0.24-0.40 ms a frame on a Zone walk and 0.43 ms in the hangar yard (traced,
  RTX 2060 under Xvfb), steady while the scene is static.
- **Found:** 2026-11-29, performance pass; measured 2026-11-30. The rest of that entry is closed:
  the locator ring reads its ground from a `MeshPatch` (0.62 -> 0.09 ms), and `aim_turrets` and
  `watch_the_way` measured under 0.08 ms, below the trace's top-25 cut, so they stay as they are.
  The `mesh_height_at` entry closed with it: the locator was its main caller; vehicle contact is
  inside `drive_vehicle` (0.15 ms) and wildlife feet inside `pose_wildlife` (0.08 ms).
- **Fix:** an `Explored` change stamp plus the camera's moved/zoomed state: re-test only when
  either changed, or only entities whose bounds crossed a newly surveyed cell.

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
- **Fix:** first tell environment from game: repeat on Xephyr and on the real display, and
  profile a bad run (perf is blocked: `perf_event_paranoid` = 4; needs root or
  `bevy/trace_tracy` with wgpu spans). Then have walk.sh flag a run whose p50 is off the
  usual band. If it can happen on a player's machine, make the upload budget adapt to the
  measured cost of the frames that upload, so the paced mode cannot pin every frame at 600 ms.

## Wildlife and far bodies are posed and animated at full rate regardless of distance

- **What:** `pose_wildlife` (`src/world/wildlife/rig.rs:750`) poses every bone of every creature
  within range each frame and samples terrain per foot; the near/far split for townsfolk animation
  exists but far animators are matched by a linear scan (`follow_near_animators`,
  `src/world/townsfolk.rs`).
- **How it shows:** CPU cost proportional to visible creatures and bone count, at a time when
  most of them are tens of metres away and a few centimetres on screen.
- **Found:** 2026-11-29, same pass.
- **Fix:** amortise distant rigs — pose them every nth frame with interpolation, and cache foot
  heights; replace the linear near/far match with a join on a stable id.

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
