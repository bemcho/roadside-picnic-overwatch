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

- **Stash locker (hangar).** Placeholder: a plain steel cabinet built from cuboids with a `StandardMaterial` in `src/world/base/props.rs` (`spawn_locker`, a child of the hall at hangar-frame (13.9, 1.0), collider `LOCKER_PILLARS`, 1.0 x 1.8 x 0.5 m). Prompt: "a battered olive-drab steel storage locker, 1.8 m tall, double door, game-ready, 2k triangles". Recipe: text to model, low poly, no rig; ~30 credits. Once it lands: derive a `medium/` GLB under `assets/models/props/`, compress last (`tools/compress_glb_textures.py`), add its path to `src/assets/mod.rs` and preload it, spawn it as a `WorldAssetRoot` on the `Locker` entity in place of the cuboid children (keep `Locker`, `Describe`, the collider and pose, refit `LOCKER_PILLARS` with `tools/fit_collision_pillars.py`), rerun the hangar clearance tests.

- **Crisper throw aim tiers (optional).** The throw aim marker shows the crispest model of the thing to be thrown, but at 12-20 px on screen a `uhd/` tier cannot be told from the `medium/` one, so this is optional: the game is not wrong without it, and it is worth doing only if the marker is later made bigger. Unconfirmed credits (the studio credits reset 2026-12-20).
  Artifacts with no `uhd/` scan (`ARTIFACT_PREVIEWS` minus the six in `ARTIFACT_SCANS`), placeholder = the medium model, which the Zone, the hangar and the marker already show: death lamp (`models/artifacts/medium/artifact-death-lamp.glb`; Big, never thrown), golden sphere (`artifact-golden-sphere.glb`; Big, never thrown, and its existing `uhd/` file is the Sphere anomaly's hero scan, not the preview's), itcher, lobster eyes, spinning ring, sponge, white ring, wriggling magnet (all `models/artifacts/medium/artifact-<name>.glb`; Small, so they can show in the marker). The workspace's `uhd/` files of these eight names are other generations (its sponge is a coral ball), never shown, so a new generation is needed, not a pipeline run. Prompt: "the same <artifact> as the medium model, realistic game-ready scan-like detail, 4k textures"; Recipe: image (a render of the medium model) to model at the high tier; ~30-60 credits each.
  Throwable props with only `low/` + `medium/` (`ZoneProp::heft` Small; `models/zone/medium/<name>.glb`, the cairn stone reused at `models/rocks/medium/rock-2m.glb`): boot, boot pair, softened boot, gas mask, cracked gas mask, ceramic container, ampoule bundle, cairn stone. Placeholder for all: the `low/` + `medium/` `ZoneFiles` pair above, already the marker's prop model (`DressingKit::prop_mesh`). These are Blender-built (`tools/build_zone_props.py`), so the recipe is a denser rebuild from that source (or a Tripo image-to-model from a render, ~30-60 credits each), not a Tripo generation from scratch.
  Once they land: add each artifact to `ARTIFACT_SCANS` and its `ArtifactKind::scan()` mapping (`src/assets/mod.rs`, `src/zone/artifacts.rs`), run `tools/compress_glb_textures.py` then `tools/split_scan_meshes.py` last (the recipe in **Artifact showcase** of `doc/world-reference.md`), list them in `UhdFiles` for streaming and preloading; the marker then shows each through `tier_for` with no code change. A prop's first `uhd/` tier needs a `ZoneFiles` uhd path and a `GpuScans` ask (and a mesh swap) in `DressingKit::prop_mesh`, which the marker's `Shape::Mesh` path can follow.

Balance on 2026-12-01: 325 credits after the station wagon, pine
and feral dog (275).
