# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it, and the game items carried over from
the old `doc/to-do.txt` (below). New game features and bugs go in
`todo-new.md`. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

## Frame trace cannot measure per-frame CPU cost

- **What:** `src/frame_trace.rs` writes elapsed frame time, scan traffic,
  delayed GPU timestamps, VRAM and shadow quality to the nine-column
  `--trace-frames` CSV. It has no CPU timing, so existing traces cannot
  reconstruct per-frame process CPU or main-app CPU work; elapsed frame
  intervals also include waiting and scheduling.
- **Where / when:** 2026-12-05, Avatar A11's matched before/after acceptance.
  The worker used the external observer
  `/home/bemcho/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-05-avatar-A11-factory/measurements/sample_frame_cpu.py`.
  It samples Linux's cumulative game-process CPU clock on trace flush
  notifications, records coalesced rows, and only attributes CPU deltas to
  adjacent frame indices. This approximates total process CPU across
  threads, with notification timing uncertainty; it is neither main-app
  wall time nor isolated physics-step cost.
- **Suggested fix:** Add a backward-compatible opt-in CPU trace (or a separate
  versioned file/explicit flag), with timestamps at the actual frame
  boundary and named CPU metric and units. Keep the existing nine columns
  unchanged for TraceLab and current readers. If exposing `MainCpuTime`
  and process CPU, distinguish those measurements and retain the existing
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
- **Fix:** fix the existing errors, then add `--tests` to the gate in agentic-tooling `testing/roadside-queue/rpq`.

## The footprint bake silently keeps a stale committed table when the row set is re-ordered

- **What:** Re-baking the wave without first truncating `src/zone/footprint/rows.rs` to rows 0-152 keeps the stale committed rows, misaligned against the new scatter rows; it showed once as a footprint clash at rows 567 and 601.
- **Where / when:** `src/zone/footprint_bake.rs`; found 2026-12-04 by the zone-saturation re-bake.
- **Fix:** make the bake refuse a table whose row count or digest does not match the scatter rows, or state the truncation step in `doc/world-reference.md`.

## No galosh staging aid: a galosh-on-an-anomaly walk is a 550 m drive through baldes

- **What:** `--place` stages only `mutt`, `machine` and `gun-lock` (`src/playtest_aid.rs`), and the save codec does not restore a galosh's position or `Driving`: a fresh process puts the Chapter 1 galosh at the yard berth (805, -75). So a walk that must show the galosh on a heat patch (or any anomaly) has to drive there.
- **How it shows:** round 3, 2026-12-06, task a2-galosh-heat: four drives from the berth toward the authored heat patch (252, -88.8) all failed to reach it. Walk 8b45d2bc gave no drive order (my steps `down:1 up:1` pressed the keyboard digit 1, the mouse click is `click:1`); walks c68596c8 and 22c3435b ran into a Mosquito bald (death splash, respawn at the hangar); 650d6ff0 died in baldes about 150 m out on the straight line west. The K view at whole-map zoom is too dense (hundreds of rings and labels) to pick a heat ring by eye. The galosh heat rule is proven by world-level tests and reviews only.
- **Where:** `src/playtest_aid.rs` (`Aid`, `--place`), `story::BERTH`, `player/vehicle/galosh.rs`; walk grammar in `~/Projects/agentic/agentic-tooling/media/x11-app-screenshot/xinput.py` (`click:BUTTON`; `down:`/`up:` are keys).
- **Fix:** a `--place galosh <x> <z>` fixture that moves the real galosh and seats the stalker aboard after the restore (the way `--place mutt` is placed), so a walk is `board, wait 12 s, step off, wait 4 s`; pick a heat patch from `anomalies.csv` (the authored one is at (252, -88.8), `zone/anomalies.rs` `OPEN_GROUND`). Then run the walk and delete this entry.

# Game items carried over from `doc/to-do.txt`

Moved here on 2026-12-01 when `doc/to-do.txt` was dropped for `todo-new.md`;
the wording is the user's, with a note where the code already says more.
`todo-new.md` wins: when an item added there covers one of these, delete this
one in the same commit (carry over any note it has that the new item lacks).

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
  `/home/bemcho/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-04-avatar-A4/verified-restore/`
  and `/home/bemcho/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-04-avatar-A4/verified-restore-retry/`.
- **Fix:** capture a core or debugger backtrace on a reproducing quit, isolate
  the crashing layer (graphics, audio or game teardown) before changing
  code, and verify repeated clean exits on unchanged inputs.
