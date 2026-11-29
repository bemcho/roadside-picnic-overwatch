# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it. Game features and bugs go in
`doc/to-do.txt`, not here. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

## No `dump pillars` — the collider coverage auditor cannot run

- **What:** every solid in the game is approximated by upright `Pillar` cylinders
  built from GLB geometry (`src/world/collision.rs`, `src/world/pillars/*.rs`), and
  nothing emits the posed result. There is no way to ask whether the union of those
  cylinders actually seals the model against a body of radius 0.35 m or a
  1.47 × 2.6 m car footprint.
- **How it shows:** the audit the research pass ranked first ("give every new solid
  model a `Collider`", asserted in `CLAUDE.md`, measured for two scans only) cannot
  be written at all. A gap between two generation columns stays invisible until
  someone walks through a wall.
- **Found:** 2026-11-29, planning ColliderLab (candidate C1 of the Julia use-case
  research).
- **Fix:** `cargo run --release --example dump -- pillars <out.csv>` emitting
  `model,pillar_index,x,z,radius,bottom,top`, one row per posed pillar, every
  `Collider` the game builds including the scanned cut pillars. Exact columns,
  requirements and tests: `~/Projects/agentic/roadside-picnic-overwatch/specs/2026-11-29-world-dump-example.md`
  (section 1). Read-only: nothing in the game reads it back.

## No `dump routes` — the swept-path validator cannot run

- **What:** the ramp planner (`tools/plan_quarry_ramp.py`) guards the centreline
  only: 9 m minimum turn radius, grade limit. The swept body is unguarded, and the
  polylines and envelopes live in Rust (`src/world/pillars/{quarry_ramp,golden_crater_ramp}.rs`,
  `roads::traffic_routes`, `roads::expedition_route`, and the perimeter patrol built
  from `world::PATROL_TURNS`), so no tool can read them.
- **How it shows:** both route incidents the docs record were found by driving — the
  car taking a bend at 21 m/s and running 6 m wide, and the carrier's 3.9 m hull
  corner meeting a bank past its 2.3 m routing clearance. Both are computable
  offline, but only with the polyline and the mover envelope in hand.
- **Found:** 2026-11-29, planning RouteLab (candidate C2).
- **Fix:** `dump routes <out.json>`: one object per route with `name`, `movers`,
  `envelope` (half extents **from the Rust constants** — `HALF_EXTENTS` today,
  0.736 × 1.3 m for the car — so a change there cannot leave the dump stale),
  `points` in world metres, and `lane_offset_m` for a lane-keeping mover. A patrol
  is emitted as the turn list it is composed from. Spec section 2.

## No `dump turrets` — gun coverage stays an assertion

- **What:** twelve guns stand about 9 m up with a ±60° sweep and a 60–400 m nod,
  and the beam is traced to the ground with one terrain sample per gun per frame
  (`src/world/turrets.rs`, `src/world/turrets/scan.rs`): the model has no notion of
  a ridge blocking a beam. Their poses are computed, not tabulated — `stations()`
  spaces `GUNS` of them along `guarded_span()` on the Perimeter, alternating
  `Gun::Gatling`/`Gun::Naval`, with the one at the Institute gate stepped clear of
  the opening — and the foot and muzzle are derived from the wall top.
- **How it shows:** TerrainLab can already union viewsheds from an observer list
  (`--observers`), and on the real dump twelve 9 m masts on a 1300 m ring see 51% of
  the Zone. Feeding it the real guns needs their posed positions, which nothing
  emits, so the coverage question stays answered by hand.
- **Found:** 2026-11-29, adding `--observers` to TerrainLab (candidate C4).
- **Fix:** `dump turrets <out.csv>` emitting
  `gun,x,z,muzzle_y,sweep_phase,reach_min_m,reach_max_m`, reading the stations from
  `stations()` and the muzzle from the `Turret` component it already computes —
  **not** a re-derived copy, or the dump can disagree with the guns on screen.
  `x,z,muzzle_y` converts straight into TerrainLab's observer list. Spec section 3.

## No `dump masks` — placement tools cannot evaluate the terrain offline

- **What:** rock, plant, canopy and wildlife placement all test candidates against
  the same pure terrain mathematics, which exists only in Rust:
  `Terrain::height_at` / `mesh_height_at` (`src/world/terrain.rs:113,118`),
  `road_mask` (:251), `water_depth_at` (:181), `base_mask` (:246),
  `sites::clear_footprint` (:929) and `canopy::wood` (:63). Nothing writes those
  as data, so any offline placement study has to reimplement them and then argue
  with the game about the difference — the existing research already records one
  such trap (`mesh_height_at` differs from `height_at` by up to 0.11 m on the bed
  and by metres on the crater banks).
- **How it shows:** `src/world/rocks.rs:120` rejects candidates one at a time
  against those predicates, with per-cell densities that are hand-tuned to whatever
  the rejection sampler happens to accept. Whether a density target is *met* is
  only observable by running the game and counting; a placement search cannot be
  built or graded offline at all.
- **Found:** 2026-11-29, picking optimisation candidates for the Julia tooling
  (the rock-placement search is blocked without it).
- **Fix:** `cargo run --release --example dump -- masks <out.bin> --start X,Z --cells N --spacing M`
  writing a header plus `Float32` planes in the format `TerrainLab` already reads
  (`field.bin` + `meta.json`): `height` (from `mesh_height_at`, the *rendered*
  mesh — say in the header which one), `road_mask`, `water_depth`, `base_mask`,
  `canopy_wood`, `site_clearance`. Same convention as the other dumps in
  `~/Projects/agentic/roadside-picnic-overwatch/specs/2026-11-29-world-dump-example.md`:
  read-only, nothing in the game reads it back.

## `rig_stalker.py`: the Idle clip's head snaps as the loop wraps

- **What:** Idle turns the head with `sin(TAU*t*0.5 + 1)`, half the clip's
  frequency, so the head jumps about 3.4° each time the loop restarts.
- **How it shows:** a small head twitch every Idle cycle on every rigged person
  (stalker, guards, townsfolk, the Borscht people).
- **Where:** `tools/rig_stalker.py:699` (the Idle clip's `head`).
- **Found:** 2026-11-29, rigging the eight Borscht people (`--tavern`).
- **Fix:** `sin(TAU*t + 1)`, then rebuild every rig (it changes every shipped GLB,
  so do it as one rebuild).

## `rig_stalker.py --weights-from` builds are not reproducible

- **What:** two runs of the same `--weights-from` build give different skin weights
  (seen on the scientist with the tool unchanged), so a rebuild can't be checked by
  comparing bytes.
- **Where:** `tools/rig_stalker.py`, the weight copy.
- **Found:** 2026-11-29, Borscht rigging.
- **Fix:** find what makes the copy nondeterministic (iteration order, BVH ties), or
  compare skeleton and clips instead of bytes.

## `rig_stalker.py` cannot fit arms held out in an A-pose

- **What:** the joint fit reads hanging arms or a T-pose only; arms held out at an
  angle need joints read by hand into `tools/rig_joints/*.json`.
- **Where:** `tools/rig_stalker.py`; the hand-read files `tools/rig_joints/borscht-*.json`.
- **Found:** 2026-11-29, Borscht rigging (all eight Tripo people are A-pose).
- **Fix:** fit the arm along its own direction (principal axis of the arm's
  vertices) so the joint files become unnecessary.

## Compressed GLBs fail `gltf-transform validate` on `image/ktx2`

- **What:** after `tools/compress_glb_textures.py`, every GLB, the shipped ones
  included, fails validation on the `image/ktx2` MIME type, so CLAUDE.md's
  "Validate a changed GLB" step reports errors on a correct file.
- **Where:** CLAUDE.md (Build & Run), `tools/compress_glb_textures.py`.
- **Found:** 2026-11-29, Borscht rigging.
- **Fix:** document validating before compression (or which error to expect after),
  or have the script run the validator itself with that error filtered.

## Rigged cloth and long hair swing through the body when seated

- **What:** bone heat gives aprons, coat skirts, scarf ends and long hair to the
  chest, head or hips bones, so bent and seated poses push them through the body.
- **How it shows:** Ernest's apron, Gutalin's coat and Creon's scarf in the Borscht
  evening's seated and leaning shots.
- **Where:** `tools/rig_stalker.py` (`--tavern` builds).
- **Found:** 2026-11-29, Borscht rigging and the epilogue playtests.
- **Fix:** a lighter variant of the existing `--coat` cloth bones for skirts, aprons
  and scarves.
