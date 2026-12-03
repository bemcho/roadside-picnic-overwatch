# Game work queue

Game features and bugs, by priority: work them top down. Tooling defects
(`tools/`, the asset pipeline, build and playtest setup) go in
`todo-issues.md`, not here. Agents read this before starting game work, delete
an item in the same commit that finishes it, and report the open ones relevant
to their task. Each item: what is wrong or wanted, where, and how to check it.
When you add an item that covers one of the game items carried over at the end
of `todo-issues.md`, delete that entry there in the same commit.

**Who takes what (2026-12-03).** Every item is `[agent-1]`'s (the session merging into main): there is no agent-2 any more (user ruling 2026-12-03, "replace all with agent-1 you are him"). Subagents are Sonnet or Haiku, work in their own worktree and branch from a brief and hand it back for the merge; a finished item is deleted in its own commit as always.

## High priority

- [ ] **[agent-1]** **Prove the bodies and the gun line in headless tests, and make the scene aid say what it did.** The bulk playtest of 2026-12-03 (`reports/wave2/playtest-bulk.md`) could not show (7) and (8) by screenshot. In a Bevy `App` test (like the existing remains and fire-line tests, no window): (a) a Mutt and a machine each entering a bald, a jelly and a grinder end as a body in the remains log of that kind and pose (the walk found a Mutt lured into a grinder and a jelly left NO remains line: find out if that is a bug in the lure (`world/wildlife/placed.rs`), in the anomaly judging (`world/wildlife/victims.rs`) or just the creature not reaching it), (b) saving and loading that log restores the same bodies once, (c) the gun holds fire with a body on the line and fires 2 m aside (extend `world/turrets/fire.rs` tests only if one is missing). Make `--place` log one line per placed thing when it is placed and when its lure ends (taken by which anomaly, body kept or not) so a playtest can read the result. Fix any real bug the tests expose. **Check:** the tests pass and fail when the rule is broken (try one).
- [ ] **[agent-1]** **The Zone as a maze: what phase 2 left.** Phase 2 (branch `maze-rows`, report `~/Projects/Hobby/rp-wt/reports/wave2/maze-rows.md`) built four walls of big balds and heat (rows 87-152) closed by dead-grove plugs, two gaps each, plus seven heat trips on the marked road and Chapter 4's track; pinned in `zone/maze.rs`. Left: (a) the walls end at z about +-430 and the outer ways run round their ends: anchor the ends on water, rock or the cordon, or ring the Quarry, to lift directness (now 1.09-1.15) toward 1.15-1.4; (b) the new rows breed no artifacts until `bake_artifacts` runs on a fresh `--dump-colliders`; (c) props that hint the gaps (tells, gear, cairns) round the walls; (d) the Sphere keeps one way by ruling, the barring bald only literally bars the last pole's line; (e) Chapter 4's track still lies open for 508 m on the game's grid (`the_marked_road_and_chapter_four_s_track_are_tripped` caps it at 518; MazeLab, which cuts the track into its zone_track and quarry_ramp legs, says 273 and 284): trip its western stretch toward the Quarry rim with heat between the railway wall and the ramp, off the crater road, then lower `TRACK_OPEN`.
- [ ] **[agent-1]** **Chase the glibc heap abort at quit.** After the jelly-stay death and respawn the game aborted at quit with "corrupted double-linked list" (found 2026-12-01 by the wreck stream; safe Rust, so the driver or audio). Reproduce with a scratch save before blaming anything.
  **Progress (2026-12-02):** At `8695370`, five scratch-save playtests on RTX 2060/Vulkan
  (NVIDIA 595.99.02) all reached jelly row 9 death, respawned at `(840, -108)`, and
  exited via Q with actual `wait` status 0. A baseline seated/no-death control and
  a control with the same diagnostic instrumentation also exited 0. The original
  car spawn `(-218.59769, 182.88316)` did not drive into the pit on this baseline,
  so a **temporary F10 hook** moved the already-seated car to `(-214.4, 185.19)`,
  within 0.32 m of the original wreck, and logged death and post-respawn position;
  it did not alter the wreck, death, respawn or quit logic. Each resulting save
  records `wreck 0 car jelly 9` at that point. The temporary hook was removed from
  the tracked source; the diagnostic patch, binaries, scratch saves, screenshots,
  logs and direct exit statuses are in the worktree's ignored
  `target/playtest/quit-repro/` (`jelly-hook-01` through `-05`, controls
  `seat-control-unix-02` and `seat-control-hook-01`).
  To repeat with the retained binary and a fresh tag:
  `python3 target/playtest/quit-repro/run.py jelly-hook-06 jelly --instrumented --unix`.
  These clean exits are not a fix: the original abort remains unexplained. The
  driver/audio suggestion above is unverified, and the game itself contains unsafe
  Vulkan calls (`src/assets/gpu_scans/vram.rs`); glibc's message identifies where
  corruption was detected, not its source. The baseline also logs
  `world_tangent` shader-validation errors from `plant_wind.wesl`, absent from
  the original log and fixed separately in `9230909`; no connection to the
  abort is established.
  An additional run (`jelly-heap-checked`) with glibc's debug allocator
  (`--check-heap`) also confirmed jelly death and hangar respawn and exited
  0 after Q. This does not identify the original corruption or rule out an
  intermittent fault.
- [ ] **[agent-1]** **Turn people's deaths into remains records.** The remains log, its save lines, caps and the walk's retry merge are in (`zone/remains.rs`, branch `remains-persist`), and the anomalies' creature victims are laid in it, but no person's death is: `player::DeathOutcome { who, cause, at, anomaly_index, position, yaw, pose }` is written (`story/expedition/{mod,sacrifice}.rs`, `player/death.rs`) and nothing reads it into `RemainsLog::insert`. Add the cause-to-`RemainsKind` table (bald `silhouette`, grinder `candle`, jelly `boot`, ghost `body`, lightning `scorch`, heat `ash`; Red leaves `gear` only, since he wakes at the hangar; kinds with no gear leave nothing), one record per outcome under `next_id`, captured before the death splash's retry or load (`ui/death.rs` `mourn`). Arthur's sacrifice and the jelly's non-fatal maiming use explicit handoffs. **Done when:** tests for Red's gear-only outcome, the no-remains causes, Arthur's sacrifice (normal and skipped) and a retry that keeps the record once. Plan task 2: `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/plans/2026-12-01-zone-persistent-remains.md`.
- [ ] **[agent-1]** **Bodies kept by the anomalies: the looks left.** Mutants and machines taken by an anomaly now lie there for good (`world/wildlife/{victims,bodies}.rs`, branch `remains-persist`), posed by transform only (`downed::lay`: scale, roll, wring about the length). Left: (a) `Pose::Scorched` has no tint: darken the body's material once per species (a cached clone, not per body) for heat and a bolt; (b) a grinder's `Wrung` is a roll plus a squeeze, not the hull's twist (`wreck::Deformation::Twist`): bake a wrung pose per species into the rig, or deform a frozen copy of the skinned mesh once; (c) a jelly's half-sunk body has no colloid sheen on its sunk half. No Tripo; reuse the existing models.
- [ ] **[agent-1]** **Seed and render anomaly remains.** Extend `src/zone/{remains,tells,mod}.rs` and `src/assets/mod.rs` with deterministic per-kind environmental remains, including jelly gear/canisters, lightning scorches, heat bottles/carcass, fluff gear/wire and cobweb valuables. Adapt the existing six grinder candles rather than duplicating them; allow only documented footprint overlaps. Depends on persistent remains and catalogue assets. **Done when:** seed IDs/placement are stable, walkability exceptions are tested and representative remains render in release. Plan: `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/plans/2026-12-01-zone-persistent-remains.md`.
- [ ] **[agent-1]** **Validate full-route occlusion and dressing performance.** Check actual visibility in-engine across every corridor and both chapters; terrain-only Julia viewshed is not proof of occlusion by buildings, vegetation or fog. Measure same-device frame-time p99 and VRAM. Depends on dressing loader and completed catalogue. **Done when:** actual hazard-tell coverage is at least 0.9, p99 is within 5% of baseline, and current VRAM tiers are respected. Plan: `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/plans/2026-12-01-zone-ambient-saturation.md`.

### Responsive avatar and selective ragdolls

Approved direction (2026-12-01): **very crisp, responsive controls first**; animation follows accepted movement, physical ragdolls only for involuntary knockdowns/falls. Mud changes capability and visible effort. Expose a future carried-load input (four small artefacts OR one large, no mixing), but **do not implement inventory, hiding/stashes, trading or upgrades here**; missing inventory means empty load. Ragdolls do not depend on inventory, and nothing automatically unloads at the Institute: illegal expeditions, guards and guns remain dangerous. Keep the existing bog task's 0.5x walking/no-run rule in one shared effort policy, not a second stacked slowdown.

**Ragdoll reference (2026-12-02):** Make the player's balance loss, impact reactions, falls and recovery feel as close as possible to **Death Stranding**, while keeping ordinary controls crisp. Compare against gameplay footage during tuning; do not assume the reference game's internal implementation.

**Coordination before implementation:** The newer inventory item above says 3-4 small items *and* one big item, conflicting with the earlier either/or ruling recorded here; confirm capacity before enforcing it. The prop-marker item proposes R, so choose a non-conflicting roll binding rather than assuming R is free.

Detailed tasks, interfaces, failing-test names, commands and release gates: `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/plans/2026-12-01-responsive-avatar.md`. Approved design: `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/specs/2026-12-01-responsive-avatar-design.md`. A1-A6 can ship independently of physics; A7 is an independent compatibility gate. These are planned work, not implemented features.

**Ragdoll rollout hold (2026-12-03, user direction):** The new ragdoll is experimental
and must not replace, alter, or take control of the existing playable avatar.
Use the ragdoll portions of A8-A11 and the linked plan as technical references
for the isolated A12 experiment below. This hold takes precedence over any older
instructions to wire ragdolls into ordinary gameplay. A1-A6 are unaffected.
Passing tests, recording footage, or merging the sandbox does not lift the hold:
integration or replacement needs the user's separate, explicit approval.

- [ ] **[agent-1]** **Avatar A3: Add one mud/bog/load effort policy.** Add `src/player/effort.rs`, wire it through `player/{mod,animation}.rs`, `world/footing.rs` and audio. Consume actual supporting surface, water depth, optional bog input and normalized future load; never use historical `Claimed` counts as carried weight. Reduce pace/jump/roll capability and show effort without delayed input; retain some walking at full load. **Done when:** `avatar_effort_` tests cover empty/partial/full fixtures, metal above mud, water interactions and bog penalties applied once, with matching gait/audio recordings. Plan task A3; depends on A1+A2. Coordinate with the existing dressing/bog task.
- [ ] **[agent-1]** **Avatar A4: Add real crouch and responsive jump/landing.** Add `src/player/actions.rs` and update `player/{mod,animation}.rs`, the rig generator and affected gait consumers. Introduce exclusive-action priority, proposed Left Alt crouch with headroom-aware collider, and takeoff/air/landing presentation; preserve Ctrl prone/crawl and Space jump. **Done when:** `avatar_actions_` tests prove same-frame valid jump, no ordinary landing lock, safe blocked standing, unchanged prone behavior and one action owner; render on uneven ground. Plan task A4; depends on A1+A2+A3.
- [ ] **[agent-1]** **Avatar A5: Add a deliberate collision-safe roll.** In `player/{actions,mod,animation,effort}.rs` and the rig generator, implement roll with a non-conflicting binding as an authored action, not ragdoll motion; use bounded collision-safe travel, limited steering, reduced range under burden and prompt recovery when blocked. No invulnerability frames. **Done when:** `avatar_roll_` tests and wall/slope/mud recordings prove immediate acceptance, no tunneling/deep-water bypass and no unexpected queued roll. Plan task A5; depends on A4.
- [ ] **[agent-1]** **Avatar A6: Animate interruptible artefact pickup.** In `player/{actions,animation}.rs`, `zone/collect.rs` and the rig generator, replace immediate claiming with proximity-initiated reach/bend and exactly-once hand-contact commit. Recheck reach/target and future capacity provider at contact; cancel pre-contact on movement, jump, roll or takeover without granting/losing an item. Never force movement into an anomaly. **Done when:** `avatar_pickup_` and collection tests cover interruption, missing targets, repeated contact, pause/unseen rigs and old saves; recovery after commit is cancellable. Plan task A6; depends on A4. No inventory implementation.
- [ ] **[agent-1]** **Avatar A8: Mirror bounded local collision for ragdolls.** Add `src/player/ragdoll/collision.rs` using Terrain's rendered-surface triangulation, `Collider::posed`, source-entity tracking and kinematic vehicle proxies. Keep required proxies across visual streaming, remove/update crushed/moved/despawned sources, and expand before a body escapes its region. **Done when:** `avatar_proxy_` tests cover surface agreement, tile edges, moving vehicles, thin obstacles and source removal; counts remain bounded. Plan task A8; depends on A7. No full-world physics conversion.
  - A7 retained an isolated Avian 0.8 proof (`examples/avatar_ragdoll.rs`, Bevy 0.20.1 unchanged). It uses symmetric ball bounds because the XPBD solver did not honor independent swing and twist bounds in a driven probe. Its fall needed an angular guard and still had contact jitter. Resolve anatomical limits and explicit body/joint teardown before enabling ragdolls in gameplay; the example is not production tuning.
- [ ] **[agent-1]** **Avatar A9: Add physical knockdown and safe get-up.** In `player/{ragdoll,mod,animation,actions}.rs` and the rig generator, implement Controlled -> KnockedDown -> Settling -> GettingUp -> Controlled with current-pose/velocity transfer, limited joints, front/back get-ups and clear supported recovery placement. Keep one pose owner and the camera on a stable gameplay root. **Done when:** `avatar_recovery_` tests and front/rear/oblique slope impacts show no return-to-impact teleport, floor penetration, standing through ceilings or animation/physics fighting. Plan task A9; depends on A2+A4+A8.
- [ ] **[agent-1]** **Avatar A10: Connect real impacts and lifecycle safely.** Add swept relative-contact signals from existing vehicle movers and hard landings to `player/ragdoll.rs`; coordinate actions, `player/death.rs`, `save/mod.rs` and `render/rigs.rs`. Keep traffic yielding and vehicle handling intact; preserve authored anomaly deaths, guards/guns, rescue and story rules. Pause freezes physics; load/respawn clears transient bodies and restores a safe logical root, not saved joints. **Done when:** `avatar_impact_`/`avatar_lifecycle_` tests cover fast crossing, repeat contact, pause/unseen rigs, load/respawn, fatal overrides and zero/multiple physics ticks; scratch-save playtests pass. Plan task A10; depends on A5+A6+A9.
- [ ] **[agent-1]** **Avatar A11: Verify the full avatar experience and document it.** Run the plan's targeted tests, `cargo check`, `cargo fmt -- --check`, `cargo clippy -- -D warnings`, and a release playtest with scratch saves. Compare measured input timings and CPU frame-time percentiles against baseline; record the surface/load/action/knockdown matrix and regressions for shared rigs, guards, guns, chapters, boarding/rescue and anomaly deaths. Update controls, world reference, architecture docs and any stale skills. **Done when:** measured/rendered evidence supports responsiveness and believable effort, all checks pass, and fixture-only load is not presented as implemented inventory. Plan task A11; depends on A1-A10.

- [ ] **[agent-1]** **Avatar A12: Build a separate, opt-in player ragdoll experiment.**
  Deliver a rendered, replayable test scene with a separate controllable stalker
  using the real rig, not the existing player entity. A hard vehicle hit should
  visibly take the character's balance, send their weight in the contact direction,
  carry them into a believable fall and settle, then let them get up where they
  landed. Use **Death Stranding** gameplay as the reference for bracing, weight,
  ground contacts and recovery timing, not as evidence of its implementation.
  Controlled movement stays animation-led and responsive; ordinary steps, hops
  and weak contacts must not send the actor limp. Depends on A7 (done), not on
  unfinished avatar actions or inventory work.

  **Start from the A7 evidence, not its tuning.** `3a2f763` added only the headless
  `examples/avatar_ragdoll.rs` proof and a dev-only Avian `=0.8.0` pin (`3d`,
  `parry-f32`, `xpbd_joints`, defaults off) on Bevy 0.20.1. Ten focused tests passed
  on an approximate 12-body/11-joint rig at 120 Hz with six substeps on a flat floor.
  There was no rendered stalker, game terrain, vehicle contact, get-up, or gameplay
  ragdoll footage. In a driven probe, a 0.60 rad twist limit allowed 1.10 rad of
  twist; equal swing/twist bounds were a workaround, not anatomical validation.
  The measured fall still reached ~2.1 cm below the floor and 61.0 rad/s before
  a 20 rad/s guard (22 capped body-ticks), with residual settling jitter. Process
  CPU was 1.133 ms/fixed step falling, 0.889 ms settled and 0.678 ms ground-only
  under contention; these are headless measurements, not game-frame costs. See
  `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-02-avatar-A7.md`.

  1. **Isolate the sandbox first.** Gate the experimental module and optional Avian
     runtime dependency behind a non-default native `experimental-ragdoll` Cargo
     feature, and require `--experimental-ragdoll` to start the separate test scene
     (`src/launch.rs`, `src/main.rs`; keep the implementation together under
     `src/player/ragdoll_experiment/`). An ordinary launch, even with the feature
     compiled, must register no experimental physics systems, spawn no proxies,
     and leave A1/A2's same-update input, accepted-distance gait, and foot planting,
     as well as the existing `Died`/`DeathOutcome` and save paths, unchanged.
     Label the test mode, reject its flag without build support, and use only a
     private scratch save or no persistence; never read or write normal save slots.
     Instantiate the existing stalker rig separately; any new get-up clips are
     sandbox-only. Do not edit the shipped rig or rebind stock controls.
  2. **Prove the handoff and anatomical limits on the real rig.** Keep A7 runnable
     as a baseline. Resolve bones by name and inspect the GLB's parent hierarchy,
     bind rotations and scale. On the first eligible fixed tick, start from the
     last evaluated pose, seed each body with `v + omega.cross(offset)` and the
     accepted angular velocity, and apply the hit at its contact point. Write back
     parent-first with stable scale and normalized rotations. Exactly one of
     animation/foot planting, physics, or the get-up blend owns the pose at a time;
     interpolate only the physical pose, not normal input. Drive knee/elbow flexion
     and shoulder/hip swing and twist independently in tests on the chosen backend.
     Keep the rig small and filter nearby self-contacts, but use verified constraints
     rather than treating A7's equal bounds or speed clamp as a fix. Measure joint
     gaps, penetration, raw angular peaks, guard use and resting jitter; visible
     limb flips, repeated guard hits in normal trials, and persistent jitter fail
     acceptance.
  3. **Mirror local collisions and use real contact motion.** Use terrain's rendered
     triangulation, `Collider::posed` and kinematic vehicle proxies, not a second
     height function or a plane. Bound the mirror to the body's reachable region
     and expand it before the next step can leave it. Keep needed proxies through
     visual streaming; update or remove moved, crushed or despawned sources by
     entity. Use a deterministic armored-car crossing fixture with the game's
     collider and mover poses, so normal traffic can keep yielding. Sweep
     previous/current relative poses; use contact point, normal and closing speed
     for a bounded knockdown, once per contact episode. Distinguish near misses,
     separating/glancing touches, light bracing and a genuine hit; do not apply the
     same impact twice via a shove and the solver. Test fast crossings, hard vs
     ordinary landings, slopes, tile edges, thin obstacles and disappearing sources.
     No driving, traction, AI, injury or vehicle damage changes.
  4. **Recover safely and tear down explicitly.** Use Controlled -> KnockedDown ->
     Settling -> GettingUp -> Controlled, with a brief step/brace before a fall where
     appropriate. Settle from measured body motion; choose a face-up or face-down
     get-up from the resting pose. Use existing collision/footing queries for a
     supported, clear standing pose near the resting body; check clearance through
     the get-up path. If blocked by a rock, low ceiling, car, or missing support,
     stay down safely and retry; never stand through solids or snap back to the
     impact point. Keep the camera on a stable root, suppress conflicting actions
     while down, and resume control on the first eligible update without replaying
     queued actions. Pause freezes simulation and transition clocks; culling never
     changes outcomes. Test zero/multiple fixed ticks and a fatal override in the
     harness, not a new death path for the stock avatar. Explicitly remove joints,
     bodies and proxies on recovery, reset/load, respawn or exit; assert live entity
     IDs/counts return to baseline over repeated cycles. A scratch restore keeps
     only a supported logical root, never joint state.
  5. **Leave reproducible gameplay evidence.** Rerun
     `cargo test --locked -j 2 --profile playtest --example avatar_ragdoll avatar_ragdoll_`
     and `cargo run --locked -j 2 --profile playtest --example avatar_ragdoll`. Add
     focused `avatar_proxy_`, `avatar_recovery_`, `avatar_impact_` and
     `avatar_lifecycle_` experiment tests plus isolation regressions (default build
     and feature build without the launch flag). Check `cargo tree --locked -e normal`
     has no Avian by default; run `cargo check`, `cargo fmt -- --check` and strict
     `cargo clippy -- -D warnings` with the applicable default and experimental
     configurations. For the sandbox, run
     `cargo run --locked --profile playtest --features experimental-ragdoll -- --experimental-ragdoll`
     under the shared playtest lock/RAM rules. Save MP4s, the fixture/seed and exact
     commands: front, rear and oblique car hits, a near-miss control, a hard landing,
     a tumble on uneven/muddy ground, front/back get-ups and a blocked get-up that
     remains down. Include an unmodified avatar/death control clip and compare
     timing and weight against reference footage. On the same build profile/device,
     report ordinary input latency, CPU frame p50/p95/p99 for stock and experiment
     idle/active/settled, fixed-step cost and peak live body/proxy counts; don't
     substitute the A7 CPU numbers for rendered measurements.

  **Done when:** the sandbox is explicitly opt-in and reproducible, the stock avatar
  and save/death behavior remain unchanged, and the real-rig tests and recorded footage
  demonstrate stable, directional falls and safe recovery. Document limits and any
  failing cases rather than marking them solved. This completes the experiment only;
  the user decides whether it ever replaces or connects to the existing avatar.

## Medium priority

- [ ] **[agent-1]** **Prove `--place gun-lock` in a walk.** The scene aid (`src/playtest_aid.rs`, 2026-12-03) places a still Mutt (`--place gun-lock 600 120` put one down), but no walk yet showed a Perimeter gun locking it (screenshot with the beam, the stalker on and 2 m off the line). `--place mutt` (body in the remains log inside bald 0) and `--orders` (a 400 m route walked) ran in one `walk.sh` call each. Pick the gun and a spot in its sight from `world/turrets.rs` `stations()`, then run playtest (8).
- [ ] **[agent-1]** **A rendering Out-of-Memory burst on a car-death respawn.** Found 2026-12-02 in a playtest of main bca70fa (RTX 2060 6 GB, Exceptional tier): the respawn after the armored car died in bald 0 logged one `bevy_render::error_handler: Caught rendering error: Out of Memory` and 14 `Validation Error` lines at the same moment the silos scan left the GPU and the hangar scans came back (GPU use 5.7 GB then); the picture stayed fine and later deaths logged none. Reproduce with `CAR="30 0 10 -1.5708"` (a scratch walk.sh copy), `-x 30 -z 13`, `-e "chapter1 done|finished 1"`, E, hold W 14 s. Look at `GpuScans` prefill on the respawn teleport and the 6 GB budget headroom. **Check:** ten car deaths in a row log no render error.
- [ ] **[agent-1]** **K labels collide where an artifact lies on an anomaly's rim.** With K on, an artifact born at an anomaly's rim (0.2-0.7 m outside its edge since 2026-12-03; it was inside before) prints its name over the anomaly's name (bald 0, merry ghost 3). Offset the artifact label (below its ring) or stack label rows by screen distance (`zone/highlight.rs` `place_names`); the heat patch labels also show a faint dark second copy of the text under the pink one: drop it if it is a K label shadow. **Check:** K at (45, 25) zoomed out reads every name.
- [ ] **[agent-1]** **Inventory: a way to unload.** The inventory (`zone/inventory.rs`, `ui/inventory.rs`) fills up and only dying empties it: no drop key, no selling or handing over to the Institute or a middleman. Add a drop (from the list on I, or a key) that lays the thing down where the stalker stands, and the sale/hand-over (out of scope there). Also save where dropped things lie: a thing dropped at a death lies at its baked row again after a load (`drop_on_death` moves the entity only). Depends on the Institute/middleman economy for the sale.
- [ ] **[agent-1]** **Playtests waiting (the user released the hold 2026-12-02: a runner agent does them one at a time under `flock ~/Projects/Hobby/rp-wt/playtest.lock`, >= 12 GB free RAM).** (2) Refraction tell in motion (natural tells). (3) Splash audio by ear (far bald 64 Hz, the animal calls). (5) Maze walls (`maze-rows`): the SOUTH walk passed 2026-12-03 (`-x 690 -z 79`, `--orders "533,-322 264,-208 97,-225"`, alive at X 97.2 Z -224.8, 0 anomalies); the NORTH walk (`533,160 264,15 97,105`) dies on the way (alive at X 401 Z 127, then dead by 82 s, likely heat patch 148 near (354, 98) on that line: the maze working as meant, but the recipe's waypoints are not a safe way): find a safe north route with K on (a gap between the balds and heat) and check it reaches the Garage, or drop the north walk. (7) Bodies kept by the anomalies (`remains-persist`; 2026-12-03 run: a Mutt and a clawdrone were kept in a bald and still logged after 10 min, but a `--place mutt` into a grinder and a jelly left no remains line: see the item "Prove the bodies and the gun line in headless tests"): with a scratch save, lure a Mutt into a bald, a jelly and a grinder (aggro it, then step round the anomaly so its chase crosses it; K shows the outlines), and watch a machine wave (T to time-lapse) walk into a bald, a jelly and a grinder east of `ZONE_MIDDLE` (-510, 0): each body lies inside its outline, flattened, half sunk, wrung, Mutts under flies by day, wrecks giving off a few sparks and a puff every 7-19 s; after 10 in-game minutes (T) they still lie there, and after F5 save, Q and `--continue` they lie in the same places, each Mutt lying only once and never walking its route again; a fourth Mutt taken by the same anomaly makes the oldest sink out. (8) Gun line of fire (`gun-fireline-k-artifacts`; 2026-12-03 run at (630, 91): unproven, the Mutt was never visible): scratch save, enter by the crawl hole, let a gun lock a creature (or walk Arthur's leg on Chapter 4) and walk the stalker onto the line between that gun's muzzle and the creature, standing: no burst and no death while you stand on it, barrels still whirring; step 2 m aside: the burst starts and the creature drops; repeat at the wheel of the car. Run 2026-12-02 on main bca70fa (`reports/wave2/playtest-main.md`): the armored-car respawn, (1) inventory, (4) K outlines, (6) carried props and (9) K and artifacts PASSED and are deleted; (8), (7) and (5) are unscriptable until the debug aid below exists; (2) and (3) need the user's eyes and ears;. Recipe fixes learned: artifact row 0 at `-17.1 11.6` is inside bald 0 (the stalker dies at once), start at `-18.8 10.85` and walk east with A for 0.45 s; the boards of row 893 need start z 72.8 (not 73.3), within the 1.5 m reach. (10) Bald mud and crater leftovers (the day look passed 2026-12-03, merged as `bald-mud`; report `~/Projects/Hobby/rp-wt/reports/wave2/bald-mud-tune.md`): at night, on a slope (bald 49) and at bald 0; a crater on a slope; F5, Q, `--continue`: craters still there; bald 47's large sky-mirroring pools (pink at dusk, stair-stepped edges, not the mud shader's puddles: suspect the bald's scrap paint decals `zone/tells/weathered.rs` `ScrapLook`) look wrong; from the default shoulder view the crater lands 3-4 m ahead and the stalker hides it. (11) Rocks stop a body at the stone (`collider-fit`; 2026-12-03 run: the stalker stopped beside the 4 m rock at (571.4, -278.2) but a tree hides the contact, the 10 m rock was not reached in 36 s): with a scratch save, walk the stalker and drive the car into a 4 m, a 10 m and a 15-17 m rock from several sides (K off; the rocks stand on the road shoulders and on high ground): they stop within about 0.3 m of the visible stone, the stalker still climbs onto each and walks over its top, and nothing passes into the stone; ask the user for the HUD's X/Z of the cream egg-shaped boulder they reported (likely the 10 m or 4 m rounded one) and check that one. (12) audio by ear: hangar bald barely there, steps under the ambience, sounds fade by distance. Delete each line when it is done.
- [ ] **[agent-1]** **Dressing leftovers.** 16 crows, 26 leaf particles, 7 fly swarms and 3 living dead rows have no model and are skipped with one warning (raven is in `todo-tripo3d.md`). Add particle systems for the leaves and flies and a model for the dead.
- [ ] **[agent-1]** **Spend the T1200's spare GPU with stronger knobs than shadows.** The GPU governor (`render/governor.rs`, 2026-12-01) steps only the sun's shadows, which span about 1 ms of a 10.5 ms GPU frame on the RTX 2060 proxy; the main opaque pass dominates. First run the agent instructions in agentic-tooling `testing/roadside-gpu-headroom-check/` on the T1200 (`run.sh` walks with `gpu_ms`, `vram_mb`, `shadows` trace columns plus nvidia-smi; its verdict table tells vsync quantization from a GPU, CPU or PRIME bound). Then add: a runtime `--present-mode`/vsync option (Mailbox/Immediate/FifoRelaxed, no pipeline compile), and a render-scale or LOD swap-distance knob the governor can step (LOD constants are spread over many modules: gather them first). **Done when:** on the T1200, GPU time sits near the frame budget at 60 Hz with no new hitches or out-of-memory errors, measured before/after with the recipe.
- [ ] **[agent-1]** **Build missing Blender ambient models and tiers.** Use checked-in asset tools for hard-surface rolling stock, pylons, warehouse/garage clutter, civilian/industrial wreck variants and needed animal/gear forms; compress textures last. Depends on catalogue audit. Keep small props ≤3k triangles/1k texture medium and ≤600 triangles low; rolling stock/pylons ≤12k medium. **Done when:** Blender/GLB checks and LODLab/VramLab plus in-engine grounding pass within current VRAM tiers. Plan: `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/plans/2026-12-01-zone-remains-and-ambient-models.md`. **Progress (2026-12-01):** rolling stock, decal atlas and 26 Blender placeholder props merged (488a3e2, `assets/zone.rs`); in-engine grounding and LODLab zone swap distances are left.
- [ ] **[agent-1]** **Gate any paid organic model generation on explicit approval.** Minimize Tripo use; present the specific asset, prompt and credit use before generation, otherwise use Blender/procedural placeholders. Depends on catalogue audit and user credit approval. **Done when:** no credit-requiring generation occurs without approval and any approved outputs pass tier/material/VRAM checks. Plan: `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/plans/2026-12-01-zone-remains-and-ambient-models.md`. **Status (2026-12-01):** the required three were approved and generated (275 credits; wallet 325 left): the station wagon is in the catalogue (b381ffa); the pine and the feral dog wait in the workspace (items below). The optional rubber suit, skeleton and candle figure (~180) are not approved.
- [ ] **[agent-1]** **Collision pillars still a cell off their models: sites, Harmont, vehicles, props.** ColliderLab's fit (`~/Projects/Hobby/julia-projects/ColliderLab/bin/colliderfit.jl --game <checkout> --out <dir>`, 2026-12-03 on `collider-fit`) puts 69 of the 79 non-rock solids over 0.3 m or 10%: the 24 sites 0.3-1.95 m or over 10% (Old Factory, Crater amphitheater, The Ridge, Quarry rim, Golden Sphere worst), the 17 Harmont buildings and the checkpoint 1.2-1.3 m (cell 0.006 at 170 m per unit), the train 1.5 m, the dressing wrecks and props, the vegetation stands. Each is about one grid cell times the placed scale, the same flaw the rocks had. Refit the worst with `tools/trim_tree_base.py --fit` (the sites' and Harmont's files come from `tools/sample_landmark_ground.py`, which needs the same option through `tools/pillar_fit.py`); keep `--split-columns` where bodies pass under roofs, and watch the pillar count (Harmont files are already the largest). Re-run `--dump-colliders` afterwards: the fit's placement counts match colliders by shape, so the rocks read "pillars newer than the sweep" until then. Also delete the unused `world/pillars/{tall_tree,roadside_tree,uhd_town_harmont,uhd_town_harmont_ground}.rs` (included nowhere). **Check:** the fit lists no refitted solid as an offender, `collision::tests::the_other_pillar_files_are_pinned` is re-pinned, and a walk past a refitted site stops at its walls.
- [ ] **[agent-1]** **Add the Tripo Scots pine to the Zone woods.** Add `Species::Pine` in `src/world/canopy.rs` (`MODELS`, scale about 15-22 m, a `Weight`) with path constants in `src/assets/mod.rs`. Middle tier from the workspace's `models/trees/medium/pine.glb` (39.5k triangles, 2048 px; compress last); close scan from `models/trees/uhd/pine.glb` (1.98 M triangles; compress its 8K map to 4096 px, then `tools/split_scan_meshes.py`, listed in `UhdFiles`); a ~500-triangle crown card for `trees/low/` (no crown-card tool exists: queue it in `todo-issues.md`); trunk pillars with `tools/trim_tree_base.py`; plant pines in `canopy::WOODS` instead of some `tree_dead`. Tripo made blade-like leaves, not needles: decide on a re-roll (~60 credits, needs approval) first. **Done when:** `cargo test world::tests::uhd_files` and the canopy tests pass, the three tiers share one frame, the pine blocks, crushes and falls like the other trees, and a playtest shows it in the woods with no FPS loss against main. Source: Tripo task 79e2c12a; renders in `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-01-zone-tripo/`.

- [ ] **[agent-1]** **Distance law leftovers.** `audio/falloff.rs` now carries creatures, guns, blasts, nuts, anomaly hums and cues and rotors. Still outside it: the nut pouch's clink and dry click (`audio/nuts.rs`, fixed gain 0.18-0.22 at the stalker), the wind spells (`audio/wind.rs`, not positional) and the engine and doors (flat on the occupied vehicle). Move the pouch cues if they ever sound from elsewhere; behind-wall dulling is not done. **Check:** by ear, walk away from a gun, a Mutt and an anomaly; each fades smoothly to nothing at its reach.

## Very low priority

- [ ] **[agent-1]** **Throw a carried stone to the pointer.** R (`zone/carry.rs`, `carry_props`) puts a carried prop down 1 m ahead; the 2026-12-02 ruling also allowed throwing a stone to land at the pointer, a marker only (it sets nothing off). Reuse `nuts::lob` for the flight (do not change `zone/nuts*`): a `CairnStone` row in hand plus a pointer beyond `PUT_AHEAD` lobs it, and `PlacedProps::put` records where it lands. **Done when:** a test lands the stone at the pointer within `nuts::RANGE`, the save keeps it there, and nothing triggers.

Lane corners are tighter than the 9 m they claim: `round_corners` (src/player/vehicle/traffic.rs:236) cuts at `TURN_RADIUS * tan(turn/2)` — the right tangency distance for a 9 m circle — but then joins the two tangent points with a *quadratic Bezier*, which is a parabola, not an arc. Its curvature peaks at the apex, so the path the car actually steers is tighter than TURN_RADIUS names: measured radius is 0.718 x nominal at 90 deg (6.46 m), 0.87 at 30 deg, and 0.52 at 120 deg (4.71 m). Waypoint geometry itself is fine (the tightest centreline turn between existing waypoints is 73 m), so the problem is purely the rounding. This is the same family as the "car took a bend at 21 m/s and ran 6 m wide" note. Options: replace the quadratic with a circular arc (exact, matches the constant), or raise TURN_RADIUS by 1/0.718 so the apex equals 9 m; `Round corners` is untested at the apex, so any fix wants a test asserting the polyline's minimum circumradius at each corner. Reproduce with RouteLab (Julia, in ~/Projects/Hobby/julia-projects): `cd ~/Projects/Hobby/julia-projects && julia --startup-file=no --project=RouteLab RouteLab/bin/routelab.jl --roads ~/Projects/RustWorld/roadside-picnic-overwatch/src/world/roads.rs --out /tmp/rl`.

- [ ] **[agent-1]** **Artifacts regrow after an emission.** Today a taken artifact stays taken for good (`zone::collect::Claimed`, saved as `claimed artifact <id>...`). In the novel the Zone renews its stock: after an emission (none exists yet), clear some or all of `Claimed`'s `Hoard::Artifact` IDs (whole anomaly broods, so a bald's nest refills), let `hide_claimed` show them again and write it to the save. **Done when:** an emission (or a stand-in trigger) brings back taken artifacts deterministically, the save round-trips it, and stash loot (`Hoard::Stash`, design 8) is left alone. Spec: `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/specs/2026-12-01-zone-anomalies-09-artifacts-design.md` (ruling 5).
- [ ] **[agent-1]** **Give a waterfall or fast river the rushing-water sound.** the ambience's old base wind (one-pole low-passed noise at ~350 Hz with a brown rumble and a hiss, swelling with slow LFOs) sounded like falling water, so on 2026-12-01 it left the ambience and was kept as `add_rushing_water` in `src/audio/ambience.rs` (marked dead code; `rushing_water_is_a_swelling_low_roar` tests its character). The Harmont map has no river or waterfall yet (`world/hydrology.rs`). When one is added, play it as a spatial loop from the water (the `rotors.rs`/`anomalies.rs` voice pattern: one voice in hearing, gain by distance, despawned when paused or out of range), made seamless with the `anomalies::seamless` pre-run, and drop the `expect(dead_code)`. Listen to `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-01-gust-wind/old-wind-rushing-water.wav` for what it sounds like.

- Artifacts: 20 brood slots still find no legal nest outside the edge (anomalies 1, 13, 16, 17, 21, 22, 27, 33, 34, 37, 38, 39, 58, 60, 62, 71, 120; all but 120 were barren before, none moved): crowded by roads, routes or neighbours. Look at each with K, or widen the nest search, if the Zone feels short of artifacts there.
