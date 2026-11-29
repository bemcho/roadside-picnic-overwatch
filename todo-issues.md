# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it. Game features and bugs go in
`doc/to-do.txt`, not here. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

_No open entries._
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
