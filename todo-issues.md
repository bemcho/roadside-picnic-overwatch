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
- **Fix:** a `pillars.csv` dump emitting `model,pillar_index,x,z,radius,bottom,top`,
  one row per posed pillar, every `Collider` the game builds including the scanned
  cut pillars. The other three dumps (masks, turrets, routes) are ignored tests
  beside the data they read (`src/dump.rs`); pillars cannot follow that pattern
  as-is. About 40 call sites spawn `Collider`s (`grep -rn 'Collider(' src`), most
  posed under a parent at spawn time, and trees, rocks and scan collision stream in
  by tile near a `StreamAnchor`, so neither a pure function nor one in-game frame
  holds them all. Two ways, to choose between: (a) give each spawner a pure
  `placed_colliders()` the spawn system and the dump both call (sites, town, rocks,
  canopy, cordon, base first: the static world), or (b) a native `--dump-colliders`
  launch option that walks every tile once in game and writes what it spawned. A
  partial dump must say what it left out. Spec (section 1):
  `~/Projects/agentic/roadside-picnic-overwatch/specs/2026-11-29-world-dump-example.md`.
  Read-only: nothing in the game reads it back.

## Long hair rides the head bone stiffly in bowed poses

- **What:** long hair is held by the head bone alone, so when the head bows (the
  `--tavern` Asleep clip: neck 40°, head 45°) the hair turns with it and stands out
  behind the head like a slab instead of falling.
- **How it shows:** Guta's Asleep renders (`glb_preview.py ... --action Asleep`). Not
  seen in the game: no one with long hair plays Asleep in the Borscht evening.
- **Where:** `tools/rig_stalker.py` (weights; the `--drape` reweighting covers cloth
  below the hips only).
- **Found:** 2026-11-29, fixing cloth through the body with `--drape`.
- **Fix:** a hair chain under the head (like the `--coat` chains), keyed in the bowed
  clips to counter the head's turn so the hair keeps hanging.
