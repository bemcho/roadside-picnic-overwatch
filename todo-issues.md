# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it. Game features and bugs go in
`doc/to-do.txt`, not here. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

## Player collision scans every spawned pillar, every frame

- **What:** `solids()` (`src/player/mod.rs:95`) filters colliders by climbability only — not by
  distance — and `push_out`, `fence_out`, `support_height` and `climb_top`
  (`src/world/collision.rs:118,138,158,192`) each iterate every collider in the world and call
  `collider.posed(transform)` (`collision.rs:53`), which transforms **every pillar** of that
  collider before any test. The player runs three of these unconditionally and a fourth when
  climbing (`player/mod.rs:438-452`).
- **How it shows:** cost scales with the whole spawned world, not with what is near the player.
  The collider dump measures 139,628 pillars in 35,622 lists, so a frame moves ~420k-560k pillar
  positions per player query set. In the captures that matches the two regimes: 34.7 ms median in
  the sparse hangar walk, 76.8 ms in the Zone. This is the largest steady-state CPU lever found
  by code reading.
- **Found:** 2026-11-29, ranking optimisation candidates from `target/playtest` captures and the
  code (research pass, no profile taken yet).
- **Fix:** a uniform grid or spatial hash over pillar AABBs with broadphase-then-narrowphase, keyed
  by the collider's world AABB so the `posed()` transform is also skipped for distant colliders,
  and updated incrementally as tiles stream in and out. `BroadphaseLab` (Julia, in
  ~/Projects/Hobby/julia-projects) measures the exact transform and test counts the current code
  does versus a grid on the real dump — run it first to size the win. A profile should confirm the
  split before the work starts: the captures cannot say CPU from GPU.

## A UHD scan uploads all its meshes in one frame, stalling 1.2-2.6 s

- **What:** a multipart scan carries 11-78 meshes and they become resident in the frame that
  uploads them; the mesh allocator does not honour `RenderAssetBytesPerFrame`. `src/frame_trace.rs`
  documents that the `landed` column names the scan first on the GPU that frame, so the gap
  *before* a `landed` row is the uploading frame.
- **How it shows:** in `target/playtest/frames.csv` every large gap precedes a `landed` row — the
  tree trio lands after a 2.43 s frame, plant scans after 1.17-1.98 s. Those frames are the whole
  p99 (1179 ms) and max (2622 ms) of the capture; the median (76.8 ms) is untouched by them. The
  player sees the game freeze while a scan lands.
- **Found:** 2026-11-29, same research pass; `UploadLab` (Julia) quantifies the tail and models
  spreading an upload over k frames.
- **Fix:** budget residency across frames — upload the scan's sub-meshes over several frames under
  a byte or mesh budget, swapping to the full-detail draw only when complete (the existing
  "measure, then resident" path in `src/assets/gpu_scans/streaming.rs` is the natural place), or
  pre-upload before the swap. Must keep the deterministic ordering the scan plan relies on.

## `mesh_height_at` runs a multi-layer analytic chain in per-frame loops

- **What:** `Terrain::mesh_height_at` (`src/world/terrain.rs:139`) goes through
  `interpolated_height` and calls `height_at` three to four times, and each `height_at` runs
  `land_height` — roads, wetlands, diorama relief, base mask, hole depth. It is called per frame by
  the locator ring (96 segments x 2 vertices, `src/ui/locator.rs:136-138`), by wildlife feet
  (`src/world/wildlife/rig.rs` `pose_wildlife`), four to thirteen times per vehicle
  (`src/player/vehicle/contact.rs` `sample`), and per turret.
- **How it shows:** hundreds of samples per frame of an expensive function, on data that changes
  only when terrain or hydrology changes. Unmeasured as a share of the frame; the call count is
  from reading, not a profile.
- **Found:** 2026-11-29, same pass.
- **Fix:** reuse the sampled patch Terrain already caches for click pathfinding
  (`mesh_patch`), or call the cheaper analytical `height_at` for feet, tyres and turret bases. Any
  cache must be invalidated with the terrain it samples.

## Per-frame work that only changes on events (locator ring, shroud, turret targets, townsfolk)

- **What:** four systems rebuild or re-scan each frame what only changes when something happens:
  - the locator ring rebuilds its mesh and re-inserts two attributes every frame
    (`src/ui/locator.rs:136-141`), including a `mesh_height_at` per vertex, for a ring that only
    moves with the player (`SEGMENTS = 96`);
  - shroud culling re-tests every visible entity in every view and the sun cascade every frame
    (`src/world/shroud.rs` `cull_shrouded`), doing a bounds lookup plus five `Explored::hides`
    per entity, while the shroud mask itself is already dirty-flagged (`paint_shroud_mask`);
  - `aim_turrets` (`src/world/turrets/scan.rs:227`) rebuilds its target list and, per gun, finds
    its lock and filters touching targets across all of them — twelve guns by every creature;
  - `watch_the_way` (`src/world/townsfolk.rs:601`) collects the stalker and every `Describe` entity
    into a fresh `Vec` each frame, then lets fifteen pedestrians scan it twice.
- **How it shows:** steady CPU that does not shrink when the scene is static; invisible in a
  one-frame profile, obvious in a trace.
- **Found:** 2026-11-29, same pass.
- **Fix:** drive each from the state it depends on — a dirty flag on camera/player movement for the
  locator ring, an `Explored` change stamp for shroud culling, a rebuilt target list only on
  creature spawn/death/spawn-radius change for turrets, and a filtered reused buffer for
  `watch_the_way`. Do them one at a time so each change is separately testable.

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
