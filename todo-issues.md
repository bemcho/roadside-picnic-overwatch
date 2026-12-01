# Tooling issues (work queue)

Defects in this repo's tooling (`tools/`, the asset pipeline, build and playtest
setup, agent docs) found while using it, and the game items carried over from
the old `doc/to-do.txt` (below). New game features and bugs go in
`todo-new.md`. Agents read this before using or changing that
tooling, fix entries when cheap or when the task touches them (deleting the
entry in the same commit as the fix), and report new and open entries to the
human. Each entry: what is wrong, how it shows, where, when it was found, and a
suggested fix.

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

## Harmont buildings float in the air

- **What:** "Harmont buildings are in the air": some New Harmont buildings stand above the
  ground instead of on it.
- **Where:** `src/world/town.rs` (New Harmont); ground them through `Terrain` (`height_at`), never
  hardcoded heights.
- **How to check:** a walk.sh run in Harmont (+X of the Perimeter, x > 700), looking at the
  building bases.

## Add the Institute vehicle

- **What:** "add Institute vehicle", from the Tripo studio model
  https://studio.tripo3d.ai/3d-model/military-armored-vehicle-with-tracked-wheels-heavy-armor-rooftop-car-64efb0f3-6039-48fa-a8c7-44b7e3201c5f
- **Note:** the game already has the Institute carrier
  (`INSTITUTE_CARRIER`, `models/vehicles/medium/institute_carrier.glb`,
  `player/vehicle/carrier.rs`); check whether it is this model before adding another.

## Skeletons and broken vehicles mark known anomalies

- **What:** "skeletons, broken vehicles mark known anomalies": remains left at anomalies that
  have already killed, so a known anomaly shows itself.
- **Note:** designed in
  `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/specs/2026-12-01-zone-anomalies-03-remains-design.md`.

## Intro and story scenes

- **What:** "Intro scene Earth globe showing zones"; "Scene 1 trip 1"; "Scene 2 need second for
  the trap in Quary"; "Scene 3 trip 2".
- **Where:** cut scenes live in `src/story/{cutscene,shots}.rs` (see "Chapter 1 cut scenes" in
  `doc/world-reference.md`).

## Intermittent segfault on quitting a playtest build

- **What:** a segfault on quitting (Q) a playtest build, after the save was written.
- **Found:** once in about 5 walk.sh runs on 2026-11-29 (branch `chapter-one-polish`); it did not
  reproduce.
- **Fix:** next time, run with `RUST_BACKTRACE=1` and catch a core dump.
