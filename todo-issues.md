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
  holds them all. **Decided 2026-11-29: (b)**, a native `--dump-colliders` launch
  option that walks every tile once in game and writes what it spawned. The audit
  exists to catch gaps in the *streamed* population — trees, rocks, scan collision —
  so a static-only dump (a) would omit the part that matters, and 40 refactored
  spawners risk changing what they place. (a) stays the follow-up if the walk proves
  too slow to repeat, and then the spawner must *call* the pure function, never
  mirror it. The dump writes a `#` coverage block naming the tiles visited, the tiles
  that settled, and the static/streamed counts; a dump without a complete block must
  not be read as whole. Spec section 1, revised. Spec (section 1):
  `~/Projects/agentic/roadside-picnic-overwatch/specs/2026-11-29-world-dump-example.md`.
  Read-only: nothing in the game reads it back.
