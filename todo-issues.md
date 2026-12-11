# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it, and the game items carried over from
the old `doc/to-do.txt` (below). New game features and bugs go in
`todo-new.md`. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

## The map's pins are not lit or ticked under the pointer

- **What:** a pin on the open map is clickable (a left drag moves it, a right click rubs it out) but,
  unlike every menu row, button and swatch since `menu-hover`, it shows no lit look and makes no tick when
  the pointer moves onto it. Its strokes (a right click rubs one out) are the same.
- **How it shows:** open the map (M), drop a pin with a right click, move the pointer over it: nothing
  changes and nothing ticks. `gt_map` finds the pin by distance (`pins.nearest(spot, pin_reach)` in
  `press_marks`), not by picking: the pin layer is `Pickable::IGNORE`, so the shared `Hoverable` cannot see it.
- **Where:** `rust-game-template/crates/gt_map/src/plugin/{gestures,draw,marks}.rs`; Roadside's
  `ui/map_input.rs` for the tick.
- **Found:** 2026-12-11, `menu-hover` audit (a pin is a world annotation, not a menu item: left out of that task).
- **Suggested fix:** in `gt_map`, a system after `MapSystems::Input` that runs `pins.nearest` for the pointer
  when no note is typed and no gesture is in flight, stores `MapHovered(Option<pin index>)`, draws that pin
  with the note's bright keyline ring in `draw_pins`, and writes a message the game turns into
  `MenuMoved { Hover }` once per pin entered.

## The hull shader cannot tell a model's glass or own rust from its paint by colour alone

- **What:** `metal_paint` and the grown-rust amount in `assets/shaders/weathering/hull.wesl` take
  everything from the model's base colour: the vehicle atlases are one `tripo_material`, one mesh,
  with no ARM map, so there is no flag for glass and no measure of how rusty the scan already is. The
  sedan's windows and the galosh's blue-grey deck are the same colour (median sRGB 79, 85, 90 against
  86, 89, 96), so after `GLASS_BRIGHT` the galosh still has 14.8 % of its surface read as glass (no
  grown rust, chips or wreck state on its dark and mid deck) and the sedan's blue-grey door paint
  reads as glass in speckles (2.2 % of its atlas). A car whose scan is already very rusty (the
  sedan) takes as much grown rust as one with none (the crawler's pale deck).
- **How it shows:** weathering-fix-5's atlas table (`doc/world-reference.md`, *Hull metal*); round 1
  review-hull B3 and N1.
- **Where:** `hull.wesl` (`metal_paint`, `rust_cover`), `Weatherable::Hull` (a unit tag, so a
  look cannot say what it is) in `src/world/weathering/shared.rs`, the looks in
  `src/world/dressing/kit.rs`, the wrecks' materials in `wreck.rs`.
- **Found:** 2026-12-10, `weathering-fix-5`.
- **Suggested fix:** let a hull look carry two numbers (a uniform on `HullMetal`, set where the
  look's material is made, copied to the wrecks' own materials): `glassy` (0 for the galosh, the
  rolling stock and the crawler; 1 for the sedan and the station wagon) and `own_rust` (the
  atlas's measured share of rust texels, so the growth starts from it). The atlas table is the
  source of the numbers (decode the atlases once with a script in `tools/`, or bake the share once).

## `assets/textures/cordon/wall_depth.ktx2` is not covered by an LFS rule

- **What and how it shows:** `.gitattributes` has LFS rules for `assets/models/**/*.ktx2`,
  `assets/textures/surface/*.ktx2` and `assets/textures/hangar/*.ktx2`, but none for
  `assets/textures/cordon/`; `git check-attr filter assets/textures/cordon/wall_depth.ktx2`
  says `unspecified`, so the 1.1 MB file lives as a plain blob in git history (and every
  re-bake of it adds another).
- **Where:** `.gitattributes`, `assets/textures/cordon/wall_depth.ktx2`.
- **Found:** 2026-12-10, the weathering round 1 survey (A1 cordon plumbing).
- **Fix:** add `assets/textures/cordon/*.ktx2 filter=lfs diff=lfs merge=lfs -text` and
  `git lfs migrate` the existing file (rewrites history: only on the user's word), or
  accept the one 1.1 MB blob and add the rule so later versions go to LFS.

## `doc/world-reference.md` refers to a `**Procedural surfaces**` heading that does not exist

- **What and how it shows:** the hangar bullet (line about 2150) says "see **Procedural
  surfaces**", but no such bold section name exists in the file (`grep -n "Procedural
  surfaces" doc/world-reference.md` finds only that reference). A reader cannot find the
  description of the baked sets and the live layers.
- **Where:** `doc/world-reference.md` (the hangar section and the surfaces bullets).
- **Found:** 2026-12-10, the weathering round 1 survey.
- **Fix:** add the section (or point the reference at the existing text that covers the
  baked `SurfaceDetail` sets, the wet-ground model and the weathering families).

## `Origin::Bend`'s doc comment says "deformed once where it spawns (design 4)"

- **What and how it shows:** `src/assets/zone.rs:36-37` describes `Origin::Bend` as a model
  "deformed once where it spawns (design 4)". The wreck bends now run on `gt_vfx`'s
  deformations chosen in `zone/wreck.rs` (`choose`), and the wreck looks (soot, jelly, mud)
  are the weathering round 1 `HullMetal` states, so the comment may be stale. Not verified
  against `existing(..., Bend)` users beyond the four wreck vehicles.
- **Where:** `src/assets/zone.rs:36-37`, `src/zone/wreck.rs`.
- **Found:** 2026-12-10, the weathering round 1 survey.
- **Fix:** read the `Bend` users, reword the comment to what it does now (name `gt_vfx`
  and `zone/wreck.rs`) or delete the "design 4" pointer.

## Weathering round 1 delta-review nits (none blocking)

- **What and how it shows:** the independent delta review of fix-4, fix-5 and h3
  (`reports/review-delta.md`, Opus 5.5) accepted with nits, none fixed in round 1:
  1. `across_the_face` (`assets/shaders/weathering/common.wesl` ~242-244) is a hard
     `select` at |n.x| = |n.z|: a cordon panel at exactly 45 degrees could pick a
     different coordinate per pixel (column stipple). Check whether any layout segment is
     within 1e-4 rad of 45 degrees, or use the panel's along-wall lane.
  2. `vertical_fbm` / `biplanar_fbm` average two independent noises over a 27 degree band of
     azimuth (31.6-58.5), so a facade turned that far is wholly blended and its spread drops
     by 0.71 (masonry's dirt columns about 19 % down to 10 %, streaks 35 % to 29 %), at
     2 `fbm` per pixel. Cheap fix: divide the blended sum by `sqrt(sum of squared shares)`;
     at least say "wide band", not "narrow corner band" (doc ~5045/5068).
  3. The doc's "continuous ... slope under 2" holds away from the cube diagonals (near them
     the shares turn through all three planes, slope about 1/theta); stale comments at
     `common.wesl` ~70-71 and ~98-99.
  4. The azimuth text pin (`src/world/weathering/shared.rs` ~498-532) leaves out
     `cutaway.wesl` and catches only the literals `dot(world.xz` / `side` / `atan`; the
     `plane_shares` pin does not pin the final renormalisation or the epsilon.
  5. `RUST_RATIO_MAX` also caps the model's own rust and wrecks' set texels (docs
     ~5172-5173 and the `hull.wesl` ~132 comment say "the grown rust"); the doc's "a quarter
     to a third" for the upper body is "a third to a half" (7/14, 14/43, 25/76 %).
  6. The derivative test (`tests/terrain_shader.rs` ~449-469) checks the callers of the
     shell's own functions only; a library function that wraps `band`/`stripes`/`grating`
     would pass. It is an `#[ignore]` test: the gate does not run it, `pwq test --test
     terrain_shader --ignored` does.
- **Found:** 2026-12-11, weathering round 1 review-delta.
- **Fix:** each is a few lines; take 1 and 2 together with a walk of a 45 degree facade.

## Out-of-memory recovery leaves a dropped scan's parts in the upload queue

- **What:** `gt_stream::recover_from_out_of_memory` (`plugin/recovery.rs` in the
  template's `crates/gt_stream`) unloads every resident scan and forgets each in
  `ModelResidency`, but not in `UploadQueue`, so a scan still waiting to upload
  keeps its parts queued. Roadside's old `handle_render_error` did not clear the
  queue either, so this is not a regression of the `gt_stream` swap.
- **Status:** the defect lives in the template, not here. Queued in the template:
  see its `todo-issues.md` for the entry and the suggested fix. Once the template
  fixes it, Roadside takes the fix with a pin bump; delete this pointer in that
  commit.
- **Found:** 2026-12-09, by the independent review of the `gt_stream` swap
  (`stream-traces`).

## Frame trace cannot measure per-frame CPU cost

- **What:** `src/frame_trace.rs` writes elapsed frame time, scan traffic,
  delayed GPU timestamps, VRAM and shadow quality to the nine-column
  `--trace-frames` CSV. It has no CPU timing, so existing traces cannot
  reconstruct per-frame process CPU or main-app CPU work; elapsed frame
  intervals also include waiting and scheduling.
- **Where / when:** 2026-12-05, Avatar A11's matched before/after acceptance.
  The worker used the external observer
  `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-05-avatar-A11-factory/measurements/sample_frame_cpu.py`.
  It samples Linux's cumulative game-process CPU clock on trace flush
  notifications, records coalesced rows, and only attributes CPU deltas to
  adjacent frame indices. This approximates total process CPU across
  threads, with notification timing uncertainty; it is neither main-app
  wall time nor isolated physics-step cost.
- **Suggested fix:** Add a backward-compatible opt-in CPU trace (or a separate
  versioned file/explicit flag), with timestamps at the actual frame
  boundary and named CPU metric and units. Keep the existing nine columns
  unchanged for TraceLab and current readers. If exposing the main app's
  CPU time (private `MainCpuTime` in `gt_gpu` since 2026-12-07: that needs a
  template hook) and process CPU, distinguish those measurements and retain the existing
  elapsed and GPU timings. Test inactive/default behavior and verify paired
  captures on the same exact executable.

## No tree crown-card bake for a new canopy species

- **What:** The canopy accepts a low tier, but `tools/` has no repeatable way
  to bake a textured crown card from a new tree while retaining its trunk
  origin and scale across tiers.
- **Where / when:** `src/world/canopy.rs` and `tools/`; confirmed against the
  existing tree pipeline during the Scots pine asset gate on 2026-12-02.
- **Fix:** When the pine source passes visual review, add a headless bake
  that keeps the medium-tier frame, makes the textured crown readable from
  the tactical camera, and checks its roughly 500-triangle budget and
  alignment in the woods.

## walk.sh needs an absolute binary path when the target dir is outside the checkout

- **What:** `tools/walk.sh -b <binary>` resolves a relative path against the checkout, so a build made with `CARGO_TARGET_DIR=~/Projects/Hobby/rp-wt/target-<branch>` is not found and the walk fails to start (or runs a stale binary).
- **Where / when:** `tools/walk.sh`; found 2026-12-02 by the zone-dressing rebase playtest.
- **Fix:** resolve `-b` with `realpath` (or accept `~`) before use, and say so in the usage line and in the bevy-game-dev skill's playtest notes.

## DressingLab's default 20 000 annealing iterations fail coverage on the saturated table

- **What:** After the saturation wave (773 anomalies), DressingLab at its default 20 000 iterations reaches coverage 0.85 and fails `--strict`; 120 000 gave 0.88; 400 000 gave 0.94, which passes.
- **Where / when:** `~/Projects/Hobby/julia-projects/DressingLab`, `bake_dressing`; found 2026-12-04 by the zone-saturation re-bake.
- **Fix:** raise the default (or scale it with the row count) and say so in the julia-tools skill's DressingLab section.

## `cargo clippy --release --tests` has errors that the gate does not see

- **What:** The gate runs `cargo clippy --release -- -D warnings` (no `--tests`), so test code is never linted; adding `--tests` shows errors that were already there (`src/zone/wreck.rs:591`, `chunks_exact`, `from_home`, and others).
- **Where / when:** `src/zone/wreck.rs` and other test modules; found 2026-12-04 by the zone-saturation worker.
- **Fix:** fix the existing errors, then add `--tests` to the gate in dark-factory `integrations/roadside/pwq`.

## The queue never compiles or tests the `experimental-ragdoll` lab

- **What:** `pwq check`, `test` and `gate` run cargo without `--features`, so `src/player/ragdoll_experiment/` and its tests are neither type-checked nor run. A change that breaks the lab passes the gate.
- **Where / when:** dark-factory `queue/drivers/roadside.py` (the check and gate commands); found 2026-12-09 during the `gt_ragdoll` swap, which edits `scene.rs` and was checked by hand with `cargo clippy --features experimental-ragdoll`.
- **Fix:** have `check` also type-check with `--features experimental-ragdoll`, and `gate` run the lab's tests with it.

## The footprint bake silently keeps a stale committed table when the row set is re-ordered

- **What:** Re-baking the wave without first truncating `src/zone/footprint/rows.rs` to rows 0-152 keeps the stale committed rows, misaligned against the new scatter rows; it showed once as a footprint clash at rows 567 and 601.
- **Where / when:** `src/zone/footprint_bake.rs`; found 2026-12-04 by the zone-saturation re-bake.
- **Fix:** make the bake refuse a table whose row count or digest does not match the scatter rows, or state the truncation step in `doc/world-reference.md`.

## Extract dioramas into separate building models

- **What:** "extract dioramas like buildings models as separate models in order to navigate":
  the site scans that are whole dioramas (buildings baked into one scan with their ground) should
  yield the buildings as separate models, so the stalker can move among and into them.
- **Where:** `src/world/sites.rs`, the site scans under `assets/models/*/uhd/` and their `low/`
  stand-ins.

## Intro and story scenes

- **What:** "Intro scene Earth globe showing zones"; "Scene 1 trip 1"; "Scene 2 need second for
  the trap in Quary"; "Scene 3 trip 2".
- **Where:** cut scenes live in `src/story/{cutscene,shots}.rs` (see "Chapter 1 cut scenes" in
  `doc/world-reference.md`).

## Intermittent segfault on quitting a playtest build

- **What:** a segfault on quitting (Q) a playtest build, after the save was written.
- **Found:** once in about 5 walk.sh runs on 2026-11-29 (branch `chapter-one-polish`); it did not
  reproduce.
- **Reproduced:** 2026-12-04 during A4's scratch-save roof restore on game
  revision `d8bcdce97fe8046676e37c3ed9cbc464a027964a`: the game logged
  safe crouch restoration and a clear-standing exit, wrote its private
  autosave, and died with SIGSEGV (139) on Q. No Rust panic was logged;
  the core limit was zero. `RUST_BACKTRACE=1` and an unlimited core limit
  on the identical repeat produced exit 0, so no new core was available.
  Both raw runs are retained at
  `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-04-avatar-A4/verified-restore/`
  and `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-04-avatar-A4/verified-restore-retry/`.
- **Fix:** capture a core or debugger backtrace on a reproducing quit, isolate
  the crashing layer (graphics, audio or game teardown) before changing
  code, and verify repeated clean exits on unchanged inputs.

## The ramp grinder rests 600 s after a Rim scene cut short by a respawn

- **What:** every close of the Rim's cut scene rests the ramp grinder for 600 s,
  also when a respawn cut the scene and the walk's handover was skipped.
- **Where:** `close_walk_scene` sets `calm_until` on any Rim close
  (`src/story/expedition/mod.rs`); `end_sacrifice` skips the handover on a
  respawn (`src/story/expedition/sacrifice.rs`). A game bug, queued here until it
  has an item in `todo-new.md`.
- **Found:** 2026-12-08, surveying the cut scenes for the `gt_cutscene` adoption,
  by reading the code only; not reproduced.
- **Fix:** set the rest only on the Rim scene's `CutsceneEnded` with `Finished`
  or `Skipped`.

## `AGENTS.md` and `CLAUDE.md` have drifted apart

- **What and how it shows:** the two agent guides differ by well over a hundred
  lines, so an agent reading one misses rules or facts the other has.
- **Where:** `AGENTS.md`, `CLAUDE.md`.
- **Found:** 2026-12-08, moving the camera, guards and Arthur onto the template
  crates (only `CLAUDE.md` was updated).
- **Fix:** bring them in step, or make one point at the other.

## Arthur's trace comparison would also accept a crawl turning into a stand

- **What:** where the old Arthur's step was under 1 mm, any moving gait may
  become `Idle`. Today's fixture only has `Walk` there; after a re-recording,
  `Crawl` becoming `Idle` would pass.
- **Where:** `src/story/expedition/arthur_trace.rs`, `compare`.
- **Found:** 2026-12-08, review of the `gt_npc` swap.
- **Fix:** allow only `Walk` to become `Idle`.

## The map reads the pointer on the frame's border box, the sheet lies inside it

- **What and how it shows:** the pointer's share of the map is measured over the
  frame's outer box (`RelativeCursorPosition`), while the sheet is laid out
  inside the frame's 2 px border. At the frame's edges the world point under a
  click, a pin, a stroke or the wheel's anchor is up to 2 px off; none in the
  middle.
- **Where:** `gt_map`'s `spawn_full_map` (the frame's `FRAME_BORDER`) and its
  `plugin/gestures.rs` (`press_marks`, `cursor.normalized`).
- **Found:** 2026-12-09, planning the `gt_map` swap, which keeps the offset
  (the controller's ruling).
- **Fix:** measure the pointer over the padding box, and give
  `src/ui/map_trace.rs`'s comparison an allowance for the shift.

## `gt_map::end_pen_stroke` cannot be added by a game, so Roadside carries a copy

- **What and how it shows:** the crate's `pub fn end_pen_stroke` takes
  `Res<Config>`, and `Config` is crate-private (`#[allow(private_interfaces)]`
  says "the game adds it by name"). Naming it in `add_systems` fails in
  Roadside with `error: type gt_map::plugin::Config is private`. Roadside's
  `ui/map_input.rs::end_pen_stroke` writes the same body out with its own
  `PEN_SIMPLIFY` (1.5, the crate's constant, which the crate does not export), so
  the release tolerance is a number in two repos.
- **Where:** `gt_map` (`plugin/gestures.rs`, `plugin.rs` `Config`) and
  `src/ui/map_input.rs`.
- **Found:** 2026-12-09, the pins and pen swap (`pwq check` on the first try).
- **Fix:** in the template, take the config as a public wrapper the game need
  not name (or make `Config` `pub` and re-exported), add a test that a game adds
  the system by name, tag, bump the pin; then delete `map_input::end_pen_stroke`
  and its constant here. The template fix (`MapConfig` made public, and the
  pin drag ended too, as a pause or death leaves it in flight) is on the
  template branch `map-endpen`; the copy goes when Roadside pins its tag.

## The map's pointer rests on `ui_focus_system`, which also drives the deprecated `Interaction`

- **What and how it could show:** `gt_map` with `MapHit::Bounds` and Roadside's
  pins and pen read the pointer on the map's frame from `bevy_ui`'s
  `RelativeCursorPosition`. Its updater, `ui_focus_system`, also drives
  `Interaction`, deprecated in 0.20 and noted for removal after it. If the
  updater goes with it, the map takes no click, wheel or stroke after the
  upgrade (not checked against a later Bevy).
- **Where:** `src/ui/map.rs` (`map_plugin`, `hit`), `src/ui/map_input.rs`
  (`hide_map_press`), `gt_map`'s `plugin/gestures.rs` (`FramePointer`) and
  `plugin/input.rs` (`UnderMouse::within`).
- **Found:** 2026-12-09, the `gt_map` swap.
- **Fix:** at the Bevy upgrade, check `RelativeCursorPosition` is still written;
  if not, take the frame's pointer from picking or from the window's cursor and
  the node's rectangle, in `gt_map` and the pins.

## `tools/encode_surface_maps.py` is not byte-deterministic, so a re-encode rewrites sets that did not change

- **What and how it shows:** after the surfaces batch 2 re-bake the encoder rewrote the
  KTX2 maps of `concrete`, `steel_plate` and `painted_steel` although their baked
  `.npy` arrays are byte-identical to the previous bake (`cmp` on albedo, height and
  occlusion). Committing the encoder's output would put megabytes of LFS churn into
  every re-bake commit.
- **Where:** `tools/encode_surface_maps.py` (its `ctt`/KTX2 step).
- **Found:** 2026-12-09, the surfaces batch 2 fix round 1 re-bake.
- **Workaround used:** `git checkout --` the KTX2 files of sets whose recipe did not
  change, commit only the changed sets.
- **Fix:** find the nondeterminism (thread order in the BC7 encode, an embedded
  timestamp or a random seed) and pin it, or skip a set whose `.npy` hash equals the
  hash stored next to its KTX2; add a test that encodes one small set twice and
  compares the bytes.
