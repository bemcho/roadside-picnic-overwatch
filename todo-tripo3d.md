# Tripo 3D work queue

Generations that wait for Tripo credits. When the credits run out (the Tripo
studio credits reset on 2026-12-20), nothing in the game waits for a model: build
it with a placeholder (a reused model, a Blender or procedural stand-in, as the
Zone catalogue's `Origin` does in `src/assets/zone.rs`) and queue the paid
generation here. Generating still needs the user's yes to the credit plan.

Each item: the asset, the placeholder the game uses meanwhile (path and where it
is spawned), the prompt, the recipe (text/image to model, rig, clips) and the
estimated credits, and what to do once it lands (pipeline steps, the code to
flip from the placeholder). Delete an item in the commit that swaps its model in.

- **Raven (crow perch).** Placeholder: none, the 16 `crow_perch` rows DressingLab places (on dead trees and pylons near anomalies) are skipped by `world::dressing` (`SKIPPED`, warned once). Prompt: "a black raven perched, wings folded, realistic, game-ready, 1.5k triangles". Recipe: text to model, low poly, no rig (a perched pose); ~30 credits. Once it lands: `tools/derive_zone_models.py` into `models/zone/medium/raven.glb` with a far tier, compress last, add `ZoneProp::Raven` (`Origin::Tripo`), map `raven` in `dressing/bake.rs`'s `look`, rebake.

- **Stash locker (hangar).** Placeholder: a plain steel cabinet built from cuboids with a `StandardMaterial` in `src/world/base/props.rs` (`spawn_locker`, a child of the hall at hangar-frame (13.9, 2.0), collider `LOCKER_PILLARS`, 1.0 x 1.8 x 0.5 m). Prompt: "a battered olive-drab steel storage locker, 1.8 m tall, double door, game-ready, 2k triangles". Recipe: text to model, low poly, no rig; ~30 credits. Once it lands: derive a `medium/` GLB under `assets/models/props/`, compress last (`tools/compress_glb_textures.py`), add its path to `src/assets/mod.rs` and preload it, spawn it as a `WorldAssetRoot` on the `Locker` entity in place of the cuboid children (keep `Locker`, `Describe`, the collider and pose, refit `LOCKER_PILLARS` with `tools/fit_collision_pillars.py`), rerun the hangar clearance tests.

Balance on 2026-12-01: 325 credits after the station wagon, pine
and feral dog (275).
