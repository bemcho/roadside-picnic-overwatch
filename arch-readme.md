# Roadside-Picnic Architecture Readme

This document is the bird's-eye map of the codebase: what owns what, which
systems run when, how data reaches the player, and where to make a safe change.
For contributor rules, read [`CLAUDE.md`](./CLAUDE.md) as well; for each
system's details and asset recipes, [`doc/world-reference.md`](./doc/world-reference.md).
For each code path end to end, with diagrams and the reasons behind each design,
read [`arch-readme-detailed.md`](./arch-readme-detailed.md).

## Project shape

Roadside-Picnic is a Bevy 0.20 ECS application. The top-level composition root
is [`src/main.rs`](./src/main.rs). It installs Bevy's default plugins, the
state machine, shared asset preloading, and seven project plugins:

- `GameAudioPlugin`: synthesized audio, footsteps by the ground underfoot
  (`world::footing_under`), engine, mute, creature cues, and the menu's tick
  (`gt_settings`' `MenuSoundPlugin`, `audio/menu.rs`).
- `WorldPlugin`: terrain, water, roads, scenery, base, sites, wildlife, and lighting.
- `PlayerPlugin`: stalker, animation, camera, input, collision, and armored vehicle.
- `ZonePlugin`: the novel's anomalies (`AnomalyKind`, one pure `effect` rule,
  one footprint rule and the `AnomalyField` lookup in `field.rs`, what each
  anomaly is doing for the senses (`Stir`), the load-time ground influence
  mask consumed by terrain, vegetation and reed mesh generation (`influence.rs`),
  and where it hushes birds and insects or warns a Mutt in `senses.rs`,
  code-built tells including the weather-driven leaves and steam in
  `tells/weathered.rs` and the humidity-driven pillars of vapor over one heat
  patch in three and over fluff, and one to four small pet clouds hovering over the other
  heat patches (`tells/vapor/clouds.rs`), in `tells/vapor.rs` (which also feeds
  fluff's `VaporFog` to the ground fog pass; every third row of a kind is baked plain by
  `influence::plain_rows`), `AnomalyDischarged`), thrown nuts (G), the marked road's
  27 poles, the Garage's
  spots, Chapter 4's hazards (`chapter_four.rs`, `crater_seal.rs`) and the
  artifacts the anomalies breed (`artifacts.rs`, a baked table), taken on
  foot through the reusable `Collectible` mechanism (`collect.rs`).
- `StoryPlugin` (`src/story/`): Chapter 1, the run for the full empty: a
  `Chapter` resource moved through `Stage`s by a pure rule (`next_stage`), the
  galosh in the yard, Kirill and Tender, the full empty and canisters, the
  shimmer's crossing, the clock hold, its HUD lines, and the cut scenes that
  open its stages (`CutScene` sub-state; the template's `gt_cutscene` plays
  them, `cutscene.rs` is the game's side, `shots.rs` frames each scene; the epilogue's evening at the Borscht is scripted in
  `evening.rs` and filmed on a hidden set, `borscht.rs`, on its own render
  layer, with the camera switched in by `world::Indoors`). Chapter 4, the last
  walk to the Golden Sphere with Arthur, is `ExpeditionPlugin`
  (`src/story/expedition/`), added by `StoryPlugin` and run beside Chapter 1's
  machinery rather than through it: its own `Walk` resource and `Leg` stages
  (`legs.rs`, a pure `next_leg`), Arthur and the trail he follows (`arthur.rs`,
  `gt_npc`'s `Follow`), and its cut scenes (`shots.rs`, played through Chapter 1's
  `cutscene.rs`). The `Expedition` sub-state is what the other plugins read.
- `UiPlugin`: the dialogs (`gt_settings`' `DialogPlugin`, added by `add_dialogs` with its keys under `keys_on_world`; the lists below are its dialogs in Roadside's look), splash, the save menu (`ui/saves.rs`, `SaveMenu` state, which ends with Settings and Quit on the splash), the settings screen (`ui/settings.rs`: `gt_settings::SettingsPlugin` with the `effects` channel, the graphics presets and the save list's colours, opened by `OpenSettings` from the pause list or the start screen), loading state, entry curtain, death splash, HUD, vehicle prompt, pause list (Resume, Save, Load, Settings, Quit; its words and buttons, and the start screen's list, hide under the settings screen and come back as they were), FPS and the stalker's x, y, z.
- `SavePlugin` (`src/save/`): seven save slots (survey, clock, stalker, car, a taken carrier, the anomalies found, the Zone sites come near, the victim remains and the chapters finished), loading in place and the danger autosave; the slot files, their atomic writes and the minute's and quit autosave come from the template's `gt_save` crate.

Native builds also add `gt_playtest`'s `AgentPlaytestPlugin` (`main.rs`: F12
quits a run launched with `--agent-playtest`) and `FrameColumnsPlugin`
(`src/frame_trace.rs`), which adds `gt_playtest`'s `FrameTracePlugin` and does
nothing unless `--trace-frames <FILE>` names a CSV to log every frame to,
and `ColliderDumpPlugin` (`src/collider_dump.rs`), which does nothing unless
`--dump-colliders <FILE>` asks it to sweep the map and write every collider,
and `PlaytestAidPlugin` (`src/playtest_aid.rs`), which does nothing unless
`--place <kind> <x> <z>` or `--orders "x,z ..."` asks it to put a lured Mutt or
machine (`world/wildlife/placed.rs`) or a still one for the guns down, or to
move the Chapter 1 galosh **standing** (its keel on the ground, not at its
flying altitude) and seat the stalker aboard (`playtest_aid/galosh.rs`),
or to queue waypoints for the stalker (`player/orders.rs`, `ScriptedOrders`), or
`--survey-all` asks it to survey every cell of the map (`world/places.rs`,
`Explored::survey_all`), so a walk can judge the whole sheet by eye; the
fixtures a save's load would undo are staged after it (`add_after_the_load`,
PostUpdate after `save::RestoreProgress`, only in `AppState::InGame` and only
while no `save::SavedProgress` is pending; the galosh fixture counts its settle
frames only where the game runs, `InGamePhase::Running`, as the story's
re-berth does), so the waypoints are planned from
where the save puts the stalker and the galosh is moved after the story
re-berths it. It leaves `SitesFound` alone, so the sites the stalker has not
come near stay covered,
and it puts the run's saves off (`save::SavesOff`) for the flags that fill or
stage a fixture (`--survey-all`, `--place galosh`), so the fixture survey or
staged galosh never reaches a save file.

World dumps for the offline Julia tools are ignored tests, not game code
(`src/dump.rs`, `world/dump.rs`, `player/vehicle/dump.rs`, `zone/dump.rs`,
`story/dump.rs`): each sits beside the data it reads and calls the functions
the game itself runs (`Terrain`, `turrets::posts`, the fleet's lanes, the
carrier's paths, `anomalies::placements`, the chapters' roads), so a dump cannot
disagree with what is on screen. Run them with
`cargo test --release dump_ -- --ignored`. Offline bakes follow the same
rule: the anomaly scatter (`zone/bake.rs`, ignored test `bake_scatter`)
reads the ground through `world::dump::Ground`, the very cell `dump_masks`
writes, and writes its chosen rows as Rust (`zone/scatter/rows.rs`, included
by `zone/scatter.rs`) for the game to read; it only appends to them. The
maze's walls (`zone/maze.rs`) take the same road: MazeLab lays them on the
bake's spots (`dump_maze_spots`), `bake_scatter` appends them from the
dump's `maze/` folder and writes their dead-grove plugs
(`zone/maze/plugs.rs`), which DressingLab dresses (`dump_maze_plugs`); the saturation wave (`zone/saturation.rs`, rows 153 on) is chosen by the same bake from the lattice, leaving the maze's ways open. Alignments shared between a bake and a lab live
once in the world (`world/pylons.rs`, dumped as `alignments.json`). The colliders are the exception:
rocks, trees, site and building solids and the wall's posts stream in by tile
near a `StreamAnchor`, so no function or frame holds them all, and
`--dump-colliders` measures them in the running game instead: it steps its own
anchor over the map and records what spawns (groups spawned by tile carry the
`Streamed` marker, and the dump labels them so). It reads pillars through
`Collider::posed`, the same posing every collision query uses.

There is deliberately no separate engine, physics crate or networking layer.
Most runtime state is local ECS data, and the world is rebuilt
deterministically from fixed seeds and placements. Only the player's progress
is saved, in seven slot files (the autosave and Save 1 to 6), which
`gt_save::SavePlugin` keeps (`SaveSlots`; `save/slots.rs` is the menus'
decoded view, sorted by the date written in each save, and the old
`progress.txt` migration, run in `Startup` before `gt_save` touches a slot).
The splash's load list (`ui/saves.rs`, `SaveMenu::Load`, a `gt_settings` dialog) puts the chosen save
into `SavedProgress` before entering the Zone (`--continue` takes the newest,
`--new` none); `restore_progress` (PostUpdate, `RestoreProgress` set) applies it (the `Explored` grid,
`WorldClock`, the stalker's, car's and carrier's transforms, the found
anomalies, `Chapter` and `Finished`) and removes it. Loading over a running
Zone is a respawn with the save on top: `LoadSave` -> `begin_load`
(PostUpdate: resume) -> `apply_load` (`StateTransition`, right after the
resume and before Update, so the old game runs no frame in between: `Respawn`,
so every reader clears what the save replaces, then `SavedProgress`) ->
`restore_progress`. Dressing reconciles the restored placed props in the same
PostUpdate before transform propagation. Saving goes through `gt_save`'s
`SaveTo(Slot)`: the F5 list writes a player slot, `request_danger_autosave`
(`Last`) the autosave after danger (`save/autosave.rs`), and `gt_save` itself
the autosave every 60 s in the Zone and on an `AppExit` (in `Last`'s
`OnAppExitSystems`, so a closed window's exit is seen too). `gt_save`'s
`save` takes one `snapshot` (Roadside's `take_snapshot`, run as a one-shot
system; `None` outside the Zone, while a load is pending or restored, or
before the stalker, car, survey and clock exist), writes each slot
atomically (temporary file, synced, then renamed) and sends `Saved` for the
HUD notice (`SaveFailed` logs `Could not save progress`). While `PendingLoad`
or `SavedProgress` exists, `hold_autosave_while_loading` keeps `AutosaveHold`
on (no minute, no quit save); `SavesOff` (a dump run, the staging playtest
aids) writes nothing at all. A stalker saved at the wheel is restored
on foot beside the car; what the rescue helicopter holds (`Slung`) is saved
where it takes it (`rescue::drop_spot`, `rescue::landing_spot`). A save during
an ordinary death splash records the same yard replacement of a wrecked car as
the ensuing respawn, without changing the live fleet or removing the wreck;
Chapter 4's checkpoint retry retains its walk-save policy. The web build reads
and writes nothing.

### Template crates

`gt_cutscene`, `gt_playtest`, `gt_gpu`, `gt_save`, `gt_sound`, `gt_settings`,
`gt_hud`, `gt_camera`, `gt_npc`, `gt_map`, `gt_collision`, `gt_path`, `gt_stream`, `gt_terrain`, `gt_synth`, `gt_anim`, `gt_atmos`, `gt_surface`, `gt_vfx`, `gt_drive` and
`gt_ragdoll` (native only) come from the rust-game-template repo, each in `Cargo.toml` as
`git = "https://github.com/bemcho/rust-game-template"` at
`rev = "ebff09875ca4992f5797a68cf41fc35e60417d04"` (tagged
`roadside-pin-2026-12-11-4` there, so it stays reachable; all twenty-one are template crates; `gt_drive` is adopted for the car's body, autopilot and tyre fit). `gt_anim` owns the leg IK,
the stride curves, the bone roles, the leg binding and the unseen-rig freeze; `gt_atmos` owns the clock, the
sun and moon, the climate, the wind, the water on the ground and the sky's light (`world/sky.rs` keeps
the numbers, the sky's spawn and the T key); `gt_surface` the surfaces' bake, WESL library, `SurfaceDetail` and
the wetness input (Roadside keeps the materials, the tier policy and `surface_water`); `gt_vfx` the blast and the
wreck bends (Roadside keeps who sets a blast off, its sound and `zone/wreck.rs` `choose`); `gt_drive` the wheeled body: `Wheeled::step`/`advance`, the four-tyre fit `sample`, `autopilot` and `bend_limit` on a `Leg`, and `pose_wheel` (Roadside keeps `CAR_BUILD`, `drive_vehicle`, the keys, the solids, the lamps and the other four motors; `vehicle/{drive,seat}_trace.rs` are the golden traces). `gt_settings` owns
the settings file, the window it starts, the volume channels and the settings
screen; `gt_hud` says whether a UI layer holds the keys, which is what keeps the
Esc that closes the settings screen from also resuming the game, and keeps a
`Floating` panel (the hover tooltip) clear of the `KeepClear` text of the HUD. `gt_camera`
owns the orbit camera's input: the drags, the wheel and its zoom pitch, the key
and edge pans with their sets, the follow lag, the ground-clearance hook and the
yaw easing; `player/camera.rs` keeps what the view follows and when (`ViewRoam`,
`aim_view`, `floor_under_eye`). `gt_npc` owns the guards' beats, Arthur's
trail, the townsfolk's routes and Kirill's walk (`WalkRoute`, `Follow`, `StandOff`,
`NpcSystems`); Roadside keeps their motors, gaits, orders, the town, the pauses and
panic beats. `gt_map` owns the M map's frame, view, open state,
wheel zoom, arrow slide, fog of war and the survey grid (`Explored` is its
`MapSurvey`); `ui/map.rs` keeps the sheet, what is drawn on it, the pins and
the pen. `gt_collision` owns the upright-pillar model and its queries, and the
walker (`Walker::step`, the stalker's motor: `move_player` builds its intent,
limits and posed pillars); Roadside keeps the step height, what gives way
(`Weight`, `Crusher`, `Unclimbable`), the generated pillar files, streaming,
the rules (`STALKER_WALK`), the keys, the bodies and the pickup. `gt_path`
owns one mover's trip search and waypoint order, which Roadside calls `MoveOrder` and runs on the
crate's default rules (`player/{path,orders}.rs` keep what fills the grid, which
solids a route sees, the click, the markers and the motors). `gt_ragdoll` owns
the stalker's ragdoll body: its parts and joints, the bounded hit, rest, the
get-up and its ground fit, on the crate's humanoid and default rules;
`player/ragdoll/` keeps the knockdown lifecycle, the collision mirror, the
impacts, where the stalker may stand and the vehicle back-off, and
`player/ragdoll_experiment/` the lab. `gt_stream` owns the books of big models on
the GPU (`GpuScans` is its `StreamedModels`, `ScanTraffic` its `StreamTraffic`),
the live VRAM budget, the held-back glTF loads, the paced upload, residency and
out-of-memory recovery, on the crate's default `StreamRules`, which are Roadside's
numbers (`assets/gpu_scans.rs` pins them); Roadside keeps which files are scans
(`assets::uhd`, `UhdFiles`; `gt_stream` also owns the `ram://` fill behind the
splash, `assets::ram_fill` setting its words), every caller's distance and
stand-in, `GpuTier`, the death wiring (`note_respawn_coming`) and `--vram`
(`assets/gpu_scans/` keeps the plugin's values). `gt_terrain` owns open ground
(`Rings`, `OpenGround`, `GroundPatch`: the drawn surface, vertex patches and tile geometry from a
live height function; Roadside keeps the height function, water, colours, streaming and
`terrain.wesl`; `world/terrain/trace.rs` is the golden trace that proves the swap bit for bit).
`gt_synth` (std only) owns the sound clips made in code: the WAV encoder, the seeded noise, the render
helpers, the footsteps by `Surface` and `Tread`, the step, door, engine, ready chime, call voice, blast, bursts of
fire, the rotor loop and the wind's gust one-shots with their `GustScheduler`; Roadside keeps its creature, anomaly,
nut and ambience content, every playback rule and the `Footing` to `Surface` map (`audio/`), and
`audio/clip_trace.rs` is the golden trace of every clip and of the scheduler's events (plus the menu's `menu_tick` and
`menu_confirm`, appended at the end of its fixture; re-recorded once, on purpose, when the one-shots were primed). `gt_settings` also writes `MenuMoved` when a menu's focus moves and
`MenuSoundPlugin` plays `MenuSounds` for it (see **Audio**). `gt_sound` is `ears` and the distance law's curve (`gain_with_floor`); `audio/falloff.rs` keeps the `Reach` classes and the 1 m floor.

- **Bumping:** commit in the template, merge to its main (its gate) and push it,
  so GitHub has the commit; change all twenty-one `rev`s together, run
  `cargo update -p gt_cutscene -p gt_gpu -p gt_save -p gt_playtest -p gt_sound -p gt_settings -p gt_hud -p gt_camera -p gt_npc -p gt_map -p gt_collision -p gt_path -p gt_ragdoll -p gt_stream -p gt_terrain -p gt_synth -p gt_anim -p gt_atmos -p gt_surface -p gt_vfx -p gt_drive`, then the Roadside gate.
- **Working on both repos at once:** put this patch in a file outside git, such
  as `~/.config/rgt/patch.toml` (one path entry per crate you are changing), and
  pass it with `cargo --config ~/.config/rgt/patch.toml <command>`. Not in the
  committed `.cargo/config.toml`: a dirty checkout is refused by `pwq` and the
  patch could slip into a commit. Never commit the `Cargo.lock` change it makes,
  and never put a path dependency in `Cargo.toml`.

```toml
[patch."https://github.com/bemcho/rust-game-template"]
gt_anim = { path = "/path/to/rust-game-template/crates/gt_anim" }
gt_atmos = { path = "/path/to/rust-game-template/crates/gt_atmos" }
gt_camera = { path = "/path/to/rust-game-template/crates/gt_camera" }
gt_collision = { path = "/path/to/rust-game-template/crates/gt_collision" }
gt_cutscene = { path = "/path/to/rust-game-template/crates/gt_cutscene" }
gt_gpu = { path = "/path/to/rust-game-template/crates/gt_gpu" }
gt_hud = { path = "/path/to/rust-game-template/crates/gt_hud" }
gt_map = { path = "/path/to/rust-game-template/crates/gt_map" }
gt_npc = { path = "/path/to/rust-game-template/crates/gt_npc" }
gt_path = { path = "/path/to/rust-game-template/crates/gt_path" }
gt_playtest = { path = "/path/to/rust-game-template/crates/gt_playtest" }
gt_ragdoll = { path = "/path/to/rust-game-template/crates/gt_ragdoll" }
gt_save = { path = "/path/to/rust-game-template/crates/gt_save" }
gt_settings = { path = "/path/to/rust-game-template/crates/gt_settings" }
gt_sound = { path = "/path/to/rust-game-template/crates/gt_sound" }
gt_stream = { path = "/path/to/rust-game-template/crates/gt_stream" }
gt_synth = { path = "/path/to/rust-game-template/crates/gt_synth" }
gt_surface = { path = "/path/to/rust-game-template/crates/gt_surface" }
gt_terrain = { path = "/path/to/rust-game-template/crates/gt_terrain" }
gt_vfx = { path = "/path/to/rust-game-template/crates/gt_vfx" }
gt_drive = { path = "/path/to/rust-game-template/crates/gt_drive" }
```

## Bird's-eye runtime graph

```mermaid
flowchart LR
    MAIN["main.rs\ncomposition root"]

    MAIN --> ASSETS["assets\npaths + preload handles"]
    ASSETS --> RAM["ram:// source\nUHD files read into RAM"]
    ASSETS --> SCANS["GpuScans\nwant / pin / prefill\nlive VRAM budget"]
    RAM --> SCANS
    MAIN --> STATES["states\nLoading -> InGame\nRunning / Paused / Dead"]
    MAIN --> SPLASH["ui/splash\nloading gate"]
    MAIN --> WORLD["WorldPlugin"]
    MAIN --> PLAYER["PlayerPlugin"]
    MAIN --> AUDIO["GameAudioPlugin"]
    MAIN --> ZONE["ZonePlugin"]
    MAIN --> STORY["StoryPlugin"]
    MAIN --> UI["UiPlugin"]

    ASSETS --> SPLASH
    RAM -->|"fill done"| SPLASH
    STATES --> SPLASH
    SPLASH -->|"all handles loaded + key"| WORLD
    SPLASH -->|"state transition"| PLAYER
    SPLASH -->|"state transition"| AUDIO
    SPLASH -->|"state transition"| ZONE
    SPLASH -->|"state transition"| UI

    WORLD --> TERRAIN["Terrain\nheight, water, roads, masks"]
    WORLD --> LANDSCAPE["Landscape\nasync tile build + streaming"]
    WORLD --> SCENERY["Scenery\nplants, trees, rocks, colliders"]
    WORLD --> SITES["Sites\nmodels, pads, roads, train"]
    WORLD --> WILDLIFE["Wildlife + mutants\nrigging and AI"]
    WORLD --> TURRETS["Perimeter guns\nlaser scan, fire"]
    TURRETS -->|"Downed"| WILDLIFE
    TURRETS -->|"Died"| UI
    UI -->|"Respawn"| PLAYER
    TURRETS -->|"GunSound"| AUDIO
    WORLD --> BASE["Base\nhangar, props, vehicles, artifacts"]
    WORLD --> SPHERE["Golden Sphere\npool, ferrofluid, reflection probe"]

    TERRAIN --> LANDSCAPE
    TERRAIN --> SCENERY
    TERRAIN --> PLAYER
    TERRAIN --> WILDLIFE
    TERRAIN --> SITES
    TERRAIN --> SPHERE

    PLAYER --> COLLISION["Pillar collision"]
    SCENERY --> COLLISION
    SITES --> COLLISION
    BASE --> COLLISION
    SPHERE --> COLLISION

    SCENERY -->|"want / pin UHD scans"| SCANS
    SITES -->|"want UHD scans"| SCANS
    SPHERE -->|"want UHD scan (Exceptional and Ultra GPUs)"| SCANS
    SCANS -->|"GpuTier"| SPHERE
    SCANS -->|"settled"| UI
    SCANS -->|"ScanTraffic"| TRACE["frame_trace columns\ngt_playtest --trace-frames CSV"]

    PLAYER --> UI
    PLAYER --> AUDIO
    WILDLIFE --> AUDIO
    ZONE --> UI
```

## Module map

| Area | Source | Owns |
|---|---|---|
| Entry point | `src/main.rs` | App composition, global pause and quit |
| Saved progress | `src/save/`, `src/ui/saves.rs` | `SavePlugin`: slots and format, loading in place, autosave (minute, danger, quit); the save/load menu (`SaveMenu`) |
| States | `src/states.rs` | `AppState::Loading/InGame`, `InGamePhase::Running/Paused/Dead`, `CutScene::Off/Playing`, `Expedition::Off/UnderWay` |
| Asset paths | `src/assets/` | Canonical paths, preload handles, shared GLB loader helpers |
| Zone models | `src/assets/zone.rs` | The catalogue the remains, wrecks and ambient dressing spawn from: `ZoneProp::model()` (reused model, own `models/zone/` file, or a stand-in while one is awaited), `ZoneDecal` atlas cells, `zone::preload` |
| Render tuning | `src/render/mod.rs`, `governor.rs`, `surfaces.rs` | `RenderTuningPlugin`: `gt_surface::SurfacePlugin` registers the WESL surface library (without it the surfaces draw black or magenta); `SurfaceDetailPlugin` inserts `SurfaceDetail` (`classic`, `procedural` or `unfiltered`, from the tier and the graphics preset, or `--surfaces`) in PreStartup after `settle_gpu_tier` and again on each `PresetChanged`; lights clustered on the CPU (`use_cpu_clustering`, in `finish` after `PbrPlugin`'s); rigs no view saw lend their `AnimationGraphHandle` to `UnseenRig`, so Bevy skips their bones (`gt_anim::UnseenRigPlugin`: `UnseenRigSystems::Note -> Freeze`, PostUpdate after visibility); `ShadowGovernorPlugin` puts Roadside's shadow `LADDER` on `gt_gpu::GpuGovernorPlugin`, which sums `RenderDiagnosticsPlugin`'s timestamps into `gt_gpu::GpuFrameTime` and steps `gt_gpu::GpuQuality` with GPU time against the frame budget (`--target-fps`), sizing the sun's map (`fit_view_to_zoom` maps the level through `LADDER` for the cascades); `start_shadows` (Startup) inserts `QualityStart` from the settled `GpuTier`, `--gpu-tier` pins the level (no governor, no ceiling or reserve systems); Ultra starts at Extended with 2048 px point maps and alone may climb to Precision (4 × 8192, reach 2.0, 1 GiB D32 per sun). The ceiling has two limits, `ShadowCaps { room, preset }`: `cap_shadows` (PreUpdate, every frame) writes `room` Precision only while `GpuScans::extra_room` holds and renews the reserve at Precision; `read_preset` (PreUpdate, after `gt_settings`' `Apply`) turns each `PresetChanged` into `preset` (`PRESET_CAPS`: Auto caps nothing, Low is rung 0, Medium Balanced, High BALANCED+1 — a pinned `--gpu-tier` level included); `apply_shadow_ceiling` writes `QualityCeiling(room.min(preset))` only when either changed, so a preset, a memory reading or a driver report steps the shadows the same frame. `hold_precision_room` (PostUpdate, on `QualityStepped`) reserves two new shadow arrays on the step up and releases on the step down, before scan admission, and a failed reserve sets `room` to Extended and the ceiling at once; measured retained arrays contract the scan budget, and memory pressure drops the room to Extended |
| GPU check | `src/render/mod.rs` (`gpu_check`) | `gt_gpu::GpuCheckPlugin` (native, the cfg of the direct `wgpu` dependency) with the game's texts from `ui/text.rs`: in `PreStartup` it logs the chosen adapter and the sysfs display devices and applies `verdict` (CPU rasterizer, or integrated while an NVIDIA device is unmatched: `AppExit::error()` with a message on stderr and the desktop; `--allow-slow-gpu` or `ROADSIDE_ALLOW_SLOW_GPU=1` runs on) |
| RAM and GPU | `src/assets/mod.rs` (`ram_fill`, `uhd`, `UhdFiles`), `assets/gpu_scans.rs`, `gpu_scans/{streaming,vram,tier}.rs`, `src/launch.rs`, `src/frame_trace.rs` | `ram://` fill behind the splash (`gt_stream`'s `RamFillPlugin` with the game's words), `assets::uhd` (`gt_stream::from_ram`), `GpuScansPlugin` (Roadside's values for `gt_stream`'s `StreamPlugin`, `note_respawn_coming`, the fill's sizes and the prefill over `UhdFiles`); `gt_stream` holds `GpuScans`' budget, admission, prefill and eviction, the held-back loads, paced upload (`UploadQueue`), render-world residency, the live `VK_EXT_memory_budget` reading and the out-of-memory recovery; `GpuTier` (modest, strong, exceptional or ultra from the card's size, or forced by `--gpu-tier`), Ultra keeps Exceptional effects and raises glTF and explicit 8x samplers to 16x before Startup; the `ScanTraffic` message and the `--trace-frames` CSV's columns (`FrameColumnsPlugin`; `gt_playtest` writes the file) |
| Player | `src/player/` | Stalker, camera, input, gravity, crawling, vehicle interaction, night lamps (`lamps.rs`: head lamp with the **O** key's automatic/on/off toggle, galosh bow lamp) |
| Vehicle | `src/player/vehicle.rs` (the body, tyre fit, autopilot and wheel pose are `gt_drive`'s) | `CAR_BUILD`, `drive_vehicle` (keys, order, solids), wheels, spotlight |
| World | `src/world/mod.rs` | World plugin, terrain/material setup, sky, fog, spawn and teardown |
| Terrain | `src/world/terrain.rs`, `hydrology.rs`, `roads.rs` | Deterministic heights, water, road grading and masks |
| Quarry ramp | `src/world/quarry_ramp.rs`, `ramp_cut.rs`, `assets/shaders/ramp_cut.wesl` | The haul roads down the Quarry rim's pit and the Golden Sphere's crater: per cut scan (`CutScan`), the pillars dropped from its cut corridor (`CutScan::pillars`), and its cut image and `RampCutMaterial` that hide the scan's stone over the road (and, in the core, over its dark generated backdrop) |
| Golden Sphere | `src/world/golden_sphere.rs`, `golden_sphere/{ferrofluid,mirror,reflection,uhd}.rs`, `assets/shaders/{ferrofluid,golden_sphere}.wesl` | `GoldenSpherePlugin`: the hovering Sphere and its `HoverClock`, the ferrofluid pool (vertex-shader spikes, `Collider`), the six-camera reflection probe (Strong, Exceptional and Ultra GPUs), ray-traced stand-ins (modest GPUs), the streamed UHD scan (Exceptional and Ultra GPUs), `SPHERE_LAYER` |
| Day/night and weather | `gt_atmos` (the crate), `src/world/sky.rs` (the numbers, the spawn, the T key) | `WorldClock`, daily `Weather` (temperature, humidity, fog tendency), sun/moon, exposure |
| Ground fog | `src/world/ground_fog.rs`, `ground_fog/{field,trace}.rs`, `assets/shaders/ground_fog.wesl`; `gt_atmos` (the pass, its WESL library, the fog law, the uniform's feed) | Fog field texture, the pass's fragment (the Zone mist and the shroud's smoke over the crate's ground fog and clouds), `feed_zone_fog`, regional distance fog |
| Places | `src/world/places.rs` | Named places at a point or along a ray, `Describe`, the `Explored` survey grid, `SitesFound` (the Zone sites the stalker came within 10 m of; the map's `SITE_COVERS` hide the rest, never the base map's own marks, `AUTHORED_MARKS`, and every cover must hide all of a painted site's lettering, `SITE_LETTERING`; the Ridge's mark covers its peaks, hill body and foothills to the drawing's last stroke) |
| Fog of war | `src/world/shroud.rs` | `Shroud` state (V or F7), survey mask texture (`gt_atmos::FogOverlay`) for the ground fog pass (opaque drifting black smoke, drawn after the sky), culling of shrouded entities |
| Streaming | `src/world/landscape.rs`, `scenery.rs` | Async terrain build, LOD swaps, 3x3 scenery/collider streaming |
| Site content | `src/world/sites.rs`, `institute.rs`, `borscht.rs`, `cordon.rs`, `base/`, `weathering/masonry.rs` | Landmarks, the Institute's lamps, the Borscht's lit windows, wall/yard, hangar, props, vehicles, artifact showcase |
| Cordons | `src/world/cordon.rs` | Yard wall and gap checkpoint, 3× Perimeter built from a baked box with relief parallax, a razor-wire strip and a sandbag row along the foot (`WallModel::batch` shears all three onto the ground, corners lap), the gates' `Boom`s (`Gate::Yard` lifts for the stalker, `Gate::Institute` for an `InstitutePass`), crawl hole (`hole_depth`) and its thicket, shelterbelts and belt trees (`tree_belt`); the box's batch also writes a second UV lane (panel number, height above the foot) that the weathered concrete reads (`world/weathering/cordon.rs`) |
| Vegetation | `src/world/trees.rs`, `canopy.rs`, `plants.rs` | Imported trees, dense woods and weeds/bushes (no procedural ones), LOD tiers, wind, fall |
| Map dressing | `src/world/map.rs`, `town.rs`, `railway.rs`, `marsh.rs`, `rocks.rs` | Harmont map projection, New Harmont, kit-laid railway, marsh props, big rocks |
| Cordon guards | `src/world/guards.rs` | Two pacing, rigged UN soldiers at each gate and five sentries by the checkpoints |
| Townsfolk | `src/world/townsfolk.rs` | Fifteen rigged pedestrians on New Harmont's sidewalks; scientists walk to the Institute's door, hide inside and come back. On `gt_npc`: `mirror_bodies`, `hold_at_kerbs` → `NpcSystems` → `note_points` → `show_townsfolk` → `move_townsfolk` → `animate_townsfolk` in Update while running; `Place::Townsfolk(Role)` |
| UN patrol | `src/player/vehicle/patrol.rs` | Four white armored cars lapping the Perimeter wall, flank plates, shared `CarWheel`/`in_the_way` |
| Harmont traffic | `src/player/vehicle/traffic.rs` | Sweeper, sedans, ambulance, fire engine and panel van on `roads::traffic_routes`: right-hand lanes, U-turns, right of way, flashing roof beacons |
| Institute carrier | `src/player/vehicle/carrier.rs` | Tracked carrier's expedition cycle (bay → Zone → pivot → home → back in), `InstitutePass`, counter-rolling track wheels (sprocket and idler at the belt's wrap radius from `carrier_track.rs`) and scanned track links (`CarrierLink`, `run_carrier_tracks`, loops in `carrier_track.rs`); patrols and traffic stop for it. The stalker can take it standing still (`Leg::Taken`, `steer_carrier`): tracked driving that fords 1.5 m, climbs 45° and rides over low rocks (`Footing`), its expedition over for the run; lamps lit out on an expedition or driven |
| Institute helicopters | `src/world/helicopters.rs` | Two helicopters: rotor spin-up, climb from the Institute's roof pads, survey passes over the Zone, landing; `fly_helicopters` → `run_rescue` → `spin_rotors` in PostUpdate before propagation |
| Rescue helicopter | `src/world/rescue.rs` | The yard's helipad and an on-call `Helicopter` (`on_call`, `fly_to`, `Hover`): `offer_rescue` (Update) fills `RescueMenu` for the HUD and dispatches on 1-9 or H; `run_rescue` works the winch, carries a `Slung` load (the `Recoverable` car, with or without the stalker at its wheel, or the stalker) and sets it down, retargeting the helicopter (`Helicopter::retarget`) while the stalker or their car moves before the lift. `Slung` keeps the stalker's movement, orders, F, the car's driving and the guns off the load; `save.rs` saves it where it is taken. `rescue/lights.rs`: the pad's green studs, flashing corner beacons (`flash_pad_beacons`, Update) and floodlight |
| Wildlife | `src/world/wildlife/` | Shared rigs, gaits, flyers, predator/mutant AI, spatial cues, the Perimeter herd, the machine waves, the yard's mecha stag, `Downed` creatures |
| Explosions | `gt_vfx` (`VfxPlugin`, wired in `world/mod.rs`) | A shot machine's `Blast` message: flash light, fireballs, sparks, debris and smoke as entity particles from a shared kit; `VfxSystems` (`set_off_blasts` → `give_off_wisps` → `burn_blasts`) in PostUpdate after `fell_downed`, before `pose_wildlife`, while `InGamePhase::Running`; the ground is Roadside's drawn surface |
| Perimeter guns | `src/world/turrets.rs`, `turrets/{scan,fire,beam}.rs` | `TurretPlugin`: twelve guns on the Perimeter wall, Lissajous green laser scan (`LaserMaterial`), beam-touch detection (60% in ground fog), `Trespasser` marking, lock/spin/burst fire, pooled tracers, `GunSound` |
| Collision | `src/world/collision.rs`, `world/pillars/` | `gt_collision`'s pillar colliders and queries under Roadside's names, `STEP_HEIGHT`/`PILLARS`, `Weight`/`Crusher`/`Unclimbable` |
| Crushing | `src/world/crush.rs` | Trampled plants, knocking down lighter solids |
| Audio | `src/audio/` | Synthesized ambience/effects and live audio sinks; `menu.rs` hands `gt_settings` the menu's tick and confirm clips and gates its cue system behind N; `rotors.rs` keeps a rotor loop on each turning `Helicopter`, `blasts.rs` booms on each `Blast`, `wind.rs` sounds each gust of `Wind`; the clips are made by `gt_synth` (the `Footing` to `Surface` map is `footsteps.rs`); every sound carries `gt_settings`' `BaseVolume` on the `effects` channel, or `ManualVolume` for the loops the game re-sets each frame on `effects` and on the undeclared `ambience` channel (master only), and `report_unvolumed_sounds` (last in `Last`) logs an ERROR for one that carries neither |
| UI | `src/ui/` | Splash, entry curtain, death splash, HUD (one bottom-centre flex column for vehicle/rescue prompts and Saved/Taken notices, collapsing hidden boxes), FPS and position, weather line, controls, hover tooltips, stalker locator ring, map overlay (M), pause |
| Zone | `src/zone/` | Anomalies (`anomalies.rs` table and `effect`, `tells.rs` visuals (`Haze`), `Drift`; K's testing highlight and `footprint_outline` (`highlight.rs`); `tells::shows_tell` (one in three of the pale kinds keeps a tell) and the brief reveal of an interacted anomaly's limits (`reveal.rs`: `Reveal`); sleepers, linked bolts, a grinder with its own radius, sent shimmers), Chapter 4's hazard table (`chapter_four.rs`: `ROWS`, `OPENINGS`, `PANIC_BEATS`, the ramp grinder and its excavator) and the crater's seal (`crater_seal.rs`), the scatter's appended rows (`scatter.rs`, generated `scatter/rows.rs`, chosen offline by `bake.rs`; rows 87-152 are the maze's walls, tests only in `maze.rs`, plugs in generated `maze/plugs.rs`; rows 153 on the saturation wave, tests only in `saturation.rs`; a ghost's or shimmer's size sets its tell, whirl or drift, sound: `Anomaly::variety`, `whirl_pace`, `drift_pace`), nuts (`nuts.rs`: glint, streak, `NutLanded`, the bald's slam ring; `nuts/aim.rs`: the aim marker, the thrown thing itself at the landing point), the marked road (`markers.rs`), Garage spots (`garage.rs`), which bend each `AnomalyKind` gives a vehicle wreck (`wreck.rs`: `choose`, `Encounter`; the bends themselves are `gt_vfx`'s), vehicles judged apart from their crews (`hulls.rs`: `hull_effect`, `occupant_effect`, `Fleet`, `HullStruck`) and the wrecks they leave (`wreckage.rs`: `WreckLog`, placeholder, bent wreck entity, morph-target crumple), `Discoveries`, the artifacts (`artifacts.rs`, generated `artifacts/rows.rs`, baked offline by `artifact_bake.rs`, which also lays rows 168 on by the Zone's sites, wrecks, buildings and stashes: `sited`, `lie_by`, `ArtifactRow::sited`; the 4K swap `stream_artifact_scan`) and collectibles (`collect.rs`: `Collectible`, `Claimed`, `Collected`, `PickupRefused`, `collect_on_foot`, `hide_claimed`), the carried things (`inventory.rs`: `Inventory`, `Weight`, `Refusal`, `Helper`, `drop_on_death`; `dropped.rs`: U's `DropItem`, `Dropped`, `Grace`, `Home`, `place_dropped`; `thrown.rs`: J's `ThrowItem`, `ThrowAt`, `Thrown`, `ThrowRefused`, `Flight` (cleared by `clear_flights` on `SaveRestored`), landing by `nuts::landing_on`, the nut's rule for what a landing gives away; `locker.rs`: F's `use_locker`, `Stored`; the list on I in `ui/inventory.rs`), props carried off as markers (`carry.rs`: R's `carry_props`, `PlacedProps`, `MAX_PLACED`, `Hoard::Prop`; drawn by `world/dressing/moved.rs`), run counters (`count_artifacts` sets the artifacts' from `Claimed`) |
| Story | `src/story/` | Chapter 1: `Chapter`/`Stage` and `next_stage` (`mod.rs`), Kirill (on `gt_npc`) and Tender (`crew.rs`), the full empty, canisters and shimmer crossing (`scene.rs`), objective and Red's lines (`hud.rs`), the cut scenes' glue over `gt_cutscene`'s reel, marks and letterbox (`cutscene.rs`: the game's `Shot` with drain and interiors, `play`, input, the camera's finish) and each stage's shots (`shots.rs`) |
| Chapter 4 | `src/story/expedition/` | `ExpeditionPlugin`: `Walk`/`Leg` and `next_leg` (`legs.rs`), the leg driver, scene cues and `close_walk_scene` (`mod.rs`), Arthur on `gt_npc`'s `Follow`, his orders (X, Z), pace and the trail line (`arthur.rs`, `arthur/look.rs`), the walk's shots (`shots.rs`) |
| Asset tooling | `tools/` | Texture/GLB preparation, grounding, rigging, collision generation |
| Shaders | `assets/shaders/` | Terrain, water, hangar cutaway and floor/wall paint, quarry ramp cut, plant wind, ground fog, the Golden Sphere's mirror and its ferrofluid WESL entry points; `weathering/` (`common.wesl` shared by the weathered paints, `cordon.wesl`, `masonry.wesl`, `hull.wesl`, `wreck.wesl` for a wreck's scorch and jelly) |

## State and lifecycle

### 1. Startup and loading

Startup work is split between `preload_game_assets` and `WorldPlugin`'s startup
systems:

1. `src/assets/mod.rs` puts the critical file and scene handles into
   `PreloadedAssets`, and `gt_stream`'s `RamFillPlugin` (`assets::ram_fill`) starts reading every file of
   `UhdFiles` (the trees, the plants, the sites nearest the hangar, the
   showcase's six artifact scans, then on Exceptional and Ultra GPUs the Golden Sphere's) into the `ram://` source, four at a time, while 4 GiB of
   RAM stay free; a file left out loads from `assets/` through the same source.
2. `world/landscape.rs` starts an asynchronous CPU task that builds the distant
   terrain, water, scenery layout, and streamed site data.
3. The world preloads canopies, wildlife primitives, cordon assets, sites, the
   town, railway, old-road and marsh kits, plants, and materials.
4. `ui/splash.rs` displays the hangar backdrop and repeatedly checks both the
   direct load state and recursive dependency state of every preload handle,
   and waits for the RAM fill (`Read N UHD files (X GB) into RAM in S s`).
5. `SplashPhase` becomes `Ready` only after the preload list is complete and
   non-empty. An asset failure moves it to `Failed`.
6. `SaveMenu::Load` opens the load list; choosing a save, a chapter or a new
   game transitions `AppState::Loading` to `AppState::InGame` (`--new`,
   `--continue` and `--dump-colliders` skip the list; the web build still
   enters on any key).
7. `ui/curtain.rs` covers the new world with an "Entering the Zone" screen.
   `gt_gpu`'s `PipelineBacklog` (published from the render world's
   `PipelineCache::waiting_pipelines().count()`) holds the pipeline count, and the world publishes `PlantsGrowing` while any
   streamed tile still has plants to grow or spawn, and `GpuScans::settled`
   stays false while a UHD scan is loading or a pinned one (the three trees,
   pinned by `canopy::pin_tree_scans`) is not yet on the GPU; the curtain
   lifts after all stay idle for 0.4 s (12 s cap: `gt_gpu::WarmUp` with the curtain's `WARM_UP` numbers) and logs `Entered the
   Zone`, hiding shader compilation, first-frame spawn hitches, the trees'
   scan uploads and the plants filling in around the stalker. Until it lifts
   (`GpuScans::entered`), every scan admission leaves `StreamRules::headroom_gb`
   free, as the world's own uploads still raise the rest of the game's VRAM
   and the live budget shrinks with them. `prefill_scans`
   (`assets/gpu_scans/streaming.rs`, `Last`, after `StreamSystems`) then fills
   the scan budget from `UhdFiles` in order, one scan at a time, stopping
   `StreamRules::headroom_gb` (0.5) short of it so a dip in the live budget does
   not evict what was prefilled. A prefill (`GpuScans::prefill`) queues
   after every ask, never evicts anything and is not stamped as shown, so a
   real want or a shrinking budget drops a prefilled scan before a shown one.
   A `Died` is read in Last before `StreamSystems` (`note_respawn_coming`): admissions stop and
   unwanted residents leave to reserve 0.5 GiB and seek 0.6 GiB of physical
   driver headroom. The hold lasts until the respawn or load is applied and
   through its 3 s real-time settle. Another death starts the death hold
   again. An ordinary load or respawn gets just the settle. A 10-minute
   real-time bug safety net (600 s of frames, each capped at one second, and
   restarted while the death splash is up) releases a death hold with no
   applied respawn or load and logs a warning once; a stall counts at most
   one second and a genuine mourning never trips it.

The preload list is also a contract. If a model is needed during `OnEnter` and
is not preloaded, the splash can report ready before that asset is available.

### 2. Entering the Zone

`OnEnter(AppState::InGame)` runs the world and player spawn paths:

- `WorldPlugin` uploads the completed landscape meshes and spawns terrain,
  water, vegetation batches, the clock and weather, sky, sun and moon, the
  fog field resource, hangar, props, yard vehicles, artifact pedestals, cordon,
  wildlife, sites and a fresh `Explored` grid. `prepare_ramp_cut` runs before
  `spawn_sites` (chained), because the cut scans' stand-ins are spawned with
  their cut images' materials. The Golden Sphere's own chain
  (`spawn_reflection_probe` -> `spawn_golden_sphere` -> `spawn_ferrofluid_pool`)
  runs here too: the probe's faces must exist before the two materials bind them.
- `PlayerPlugin` spawns the stalker and its skinned scene, camera, exposure,
  atmosphere, `GroundFog` and distance-fog settings. The camera's depth texture
  is bound for sampling, because the fog pass reads it.
- `GameAudioPlugin` starts the Zone ambience.
- `ZonePlugin` spawns the anomalies (dressed on the next frame by
  `dress_anomalies`), the artifacts (after the anomalies) and the marked
  road's poles.
- `StoryPlugin` spawns its `StoryRoot` (the galosh at its berth, the crew, the
  canisters and the full empty) and its HUD panel.
- `UiPlugin` creates the HUD.

Most persistent roots are tagged and despawned on leaving `InGame`. Pausing does
not leave `AppState::InGame`; it switches the `InGamePhase` substate, so the
world stays alive. Dying works the same way: `Died` switches to
`InGamePhase::Dead`, `ui/death.rs` drains the player camera's `ColorGrading`
to gray under a dark veil and the death words for 4.5 s, then waits up to
5 s more (virtual time) if the latest driver reading shows less than 0.6 GiB
free. With enough room, no reading, or at the timeout it writes `Respawn`
(or `LoadSave` on Chapter 4's walk) and returns to `Running`. `Died { who, cause, at }` carries who died
(`Who::{Stalker, Arthur, Kirill, Tender}`), what killed them (`Cause`) and
where: every body the anomalies and the guns may kill is a `Mortal(Who)`,
Chapter 1's crew included. A required character's death takes the same path
(the splash names them; the respawn restarts their chapter or loads the walk's
save); Arthur's sacrifice alone is scripted (`story/expedition/sacrifice.rs`:
a `Sacrifice` cue, his death motion, one `DeathOutcome`, no `Died`).

Chapter 4's walk is a third overlay of `InGame`, the `Expedition` sub-state
(`Off`/`UnderWay`). It is a state, not a `bool` on the story's resource,
because plugins that know nothing of the story gate on it: a death loads the
newest save instead of respawning (`ui/death.rs`), a save puts Red back at the
Borscht's door (`save/mod.rs`), the danger autosave stays quiet, a click order
ignores found anomalies (`player/orders.rs`), and F and H do nothing
(`interact_vehicle`, `offer_rescue`); a `bool` resource would have each of them
import `story::expedition`, and the rule never to use one for state forbids it.
`enter_leg` sets it on the briefing and clears it as Red reaches the Sphere's
pool (`Leg::Done`); any `SaveRestored` clears it (`end_on_restore`). It is a
separate machine beside Chapter 1's `Chapter`/`Stage`, not a generalisation of
it, so Chapter 1's tested stage logic and its save flag stay as they are.

### 3. Per-frame schedule

```text
First, while InGame (paused too)
  gt_stream: track_vram (live VRAM reading)
  gt_stream: note_resident_models (scans the render world finished: "on the GPU",
    ScanTraffic::Landed)
  log_gpu_card (after StreamSystems, once)

PreUpdate
  stream_scenery -> unload_stale_tiles -> finish_growing_plants
    -> spawn_grown_plants -> note_growing_plants
  stream_ground_detail
  stream_wall_view -> stream_wall_solids -> show_with_wall
  stream_full_sites

Update, always
  gt_stream: measure_models (a scan whose load finished, before extract takes its data),
    release_parts (paced upload)
  survey mask repaint (paint_shroud_mask)

Update, while InGame (paused too)
  suspend or restore stalker clip transitions

Update, only while InGamePhase::Running
  clock + weather -> wind gusts -> ground-cover wind uniform, bush sway
    -> sun/moon, exposure, distance-fog color
  survey around the stalker
  ground-fog uniforms, terrain fog ceiling, distance-fog range, cutaway
  shroud toggle (V or F7)
  map overlay toggle (M), marker, fog and birds
  player/camera input (gt_camera's drags, wheel and pans; `aim_focus` aims the
    roam's start before them, `settle_roam` takes their move)
  click orders (Shift holds a new route), leg replanning
  respawn handling
  vehicle enter/exit
  on-foot motion + collision
  vehicle simulation
  wheel pose + spotlight
  camera aim (after the stalker's move; gt_camera trails it), floor, placement
  order rings (pulsing) and route line
  stalker named-clip graph preparation, accepted-distance animation, body
    pitch, coat swing
  anomaly checks (`wake_sleepers`, `send_shimmers`, then `trigger_anomalies`
  judging every `Mortal` body: `Died` / HeartFailure, `AnomalyDischarged`; it runs
  after vehicle enter/exit and after the story has noted the crew's seats
  and walked them), nuts, finds,
  then `collect_on_foot` (after movement, begins a stationary reach and validates its contact before `Collected`)
  Chapter 1, after the player chain: restart on Respawn -> advance_chapter ->
  enter_stage (course recorder, the clock's jump; StageBegan) ->
  cue_cutscene -> raise_evening (the Borscht set, on Done) -> hold_clock -> cross_shimmer -> note_crew_seats -> move_crew (Kirill steps where `gt_npc` steered him; `steer_crew`, before `NpcSystems`, gave him the stage's walk) -> HUD (not
  during a cut scene); PostUpdate poses the seated crew on the deck and carries the full empty
  Chapter 4 (ExpeditionPlugin): end_on_restore -> advance_walk ->
  enter_leg (the clock, Expedition; LegBegan) -> keep_arthur, then Arthur's
  ArthurOrders: keep_follow -> order_arthur (X, Z) -> startle_arthur ->
  steer_arthur -> mark_red_trail, then gt_npc's NpcSystems, then ArthurMotion:
  move_arthur -> cue_leg_scene -> cue_sacrifice -> reach_grinder ->
  take_sacrifice (the Sacrifice cue);
  animate_arthur and draw_trail run in any InGame phase;
  PostUpdate pose_arthur before Propagate; OnExit(CutScene::Playing)
  end_sacrifice -> close_walk_scene
  Cut scene (CutScene::Playing): PreUpdate send_takes (the cued scene to
    gt_cutscene), swallow_input; PostUpdate stop_on_respawn -> CutsceneSystems
    Control, Roll (camera pose, letterbox) -> film (ground clearance, ViewFocus,
    colour drain, Indoors for set shots), end_on_message, close_epilogue;
    the follow camera systems stand aside; the Borscht evening, after Roll and
    before AnimationSystems: dress_set -> follow_beats -> light_the_set ->
    animate_regulars, struck on exit
  Perimeter guns: mark trespassers -> sweep beams / lock on -> spin, fire
    bursts (tracers, Downed, Respawn, GunSound) -> fly tracers
    -> beams, spots, muzzle flashes + head yaw / barrel spin
  Golden Sphere: pose_golden_sphere -> pull_ferrofluid -> light_probe_faces
    -> reflect_surroundings
    -> gather_stand_ins (modest GPUs) -> stream_uhd_sphere (Exceptional and Ultra GPUs)

PostUpdate, before Transform propagation
  player clips -> soft-leg wobble -> planted-foot/pose handoff -> death-pose
    capture and overrides (`DeathPoseSystems`) -> read-only displayed-pose record
  restored saves reset machine waves; waves set out; wildlife route/mutant AI
  and machine avoidance march -> machine anomaly judgement -> ordinary power-down
  (Downed creatures skip the march), downed creatures fall (machines despawn;
  a shot one sends a Blast first)
  shared creature rig pose
  blasts set off -> particles burn out
  trample plants, knock down lighter solids
  full plant and artifact scans (want and swap in)
  artifact idle motion
  tree fall
  canopy motion, UHD tree scan streaming

PostUpdate, after CheckVisibility and CheckLightVisibility
  cull_shrouded (drops shrouded entities from VisibleEntities and the sun's
  cascade lists while the shroud covers the map)

Last
  mute processing
  footsteps / door / engine
  spatial creature sounds, Perimeter gunfire
  hold_autosave_while_loading, request_danger_autosave -> OnAppExitSystems: gt_save's
    request_autosave (every 60 s, AppExit) -> save (one snapshot, each SaveTo slot)
  note_respawn_coming -> gt_stream: admit_models -> prefill_scans (after every want
    this frame; ScanTraffic::Loading and Left), then fill_frame_columns -> FrameTraceSystems (only with --trace-frames)
```

The transform-changing creature, tree, artifact, and player chains intentionally
run before `TransformSystems::Propagate`. If a new system writes local
transforms after propagation, descendants can appear one frame behind.

Tile, ground, wall and site streaming run in `PreUpdate` whenever the
top-level state is `InGame`, including while paused. The plant, artifact and
tree scan wants run in `PostUpdate`, and the Golden Sphere's in `Update`, only
while `Running`, like gameplay and animal motion.

### 4. Frame lifecycle

Native builds render pipelined (Bevy's `PipelinedRenderingPlugin`, on with the
`multi_threaded` feature): the render thread draws frame N while the main
thread already runs frame N+1, and extract is the only point where they wait
for each other. So a long render frame (a UHD scan's upload) shows up as the
*next* main frame starting late, which is what `Time<Real>`, the FPS readout
and the `--trace-frames` CSV measure. The web build renders on the main
thread, one frame after the other.

```mermaid
flowchart TB
    subgraph MAINW["Main thread: main world, frame N"]
        direction TB
        FIRST["First\nTime advances: a stall in the render thread lands here\ntrack_vram, note_resident_models (ScanTraffic::Landed), log_gpu_card"]
        PRE["PreUpdate\ninput, then tile, plant, wall and site streaming, site scan wants"]
        STATE["StateTransition\nLoading / InGame, Running / Paused / Dead"]
        UPD["Update\nmeasure_models, release_parts, player chain, atmosphere, guns, Golden Sphere scan\n(gameplay only while Running)"]
        POST["PostUpdate\ncreature, crush, tree and artifact transforms, plant, tree and artifact scan wants\nthen TransformSystems::Propagate, visibility, cull_shrouded"]
        LAST["Last\naudio, gt_save's save\nnote_respawn_coming, admit_models, prefill_scans (ScanTraffic::Loading / Left)\nfill_frame_columns -> FrameTraceSystems (--trace-frames)"]
        FIRST --> PRE --> STATE --> UPD --> POST --> LAST
    end
    EXTRACT{{"Extract: the sync point\nwaits for the render thread to finish frame N-1,\nthen copies frame N into the render world"}}
    subgraph RENDERW["Render thread: render world, frame N (beside main frame N+1)"]
        direction TB
        PA["PrepareAssets\nallocate_and_free_meshes, prepare_assets (GpuImage)\na UHD scan's parts upload here, paced to 12 MB a frame (was 115-200 ms per scan on the RTX 2060)"]
        QS["Queue, PhaseSort"]
        PR["PrepareResources, PrepareBindGroups\npublish_residency, fog pipelines"]
        RG["Render graph\nprobe cameras, prepass, shadows, main pass, sky,\ntransparents, ground fog, post-process"]
        PRES["Present"]
        PA --> QS --> PR --> RG --> PRES
    end
    LAST --> EXTRACT
    EXTRACT -->|"frame N's render data"| PA
    EXTRACT -->|"main frame N+1 starts"| FIRST
    PR -.->|"ModelResidency: scans fully on the GPU"| FIRST
```

One UHD scan's trip through that loop (see `arch-readme-detailed.md` §3.2):

1. A caller (`stream_full_sites`, `stream_full_plants`, `stream_close_trees`,
   `stream_uhd_sphere`) calls `GpuScans::want` every frame it would show the
   scan.
2. `admit_models` (`Last`, `gt_stream`) admits it when it fits or can make room:
   `ScanTraffic::Loading`, and the file starts loading from `ram://` on the IO
   threads, seconds of wall time.
3. `measure_models` (`Update`) measures it in the frame its load finishes,
   before extract hands the vertex data to the render world.
4. The next render frame uploads every mesh and image of the scan at once in
   `PrepareAssets`. That frame is the hitch: Bevy's mesh allocator ignores
   `RenderAssetBytesPerFrame`, and a multipart plant scan carries 11-78 meshes.
   `publish_residency` then marks it ready.
5. `note_resident_models` (`First`, a frame or two later) logs `UHD scan … on
   the GPU`, sends `ScanTraffic::Landed`, and `GpuScans::scene` starts
   returning the scene, so the caller swaps it in.
6. When the budget needs the room, `admit_models` drops it
   (`ScanTraffic::Left`), and a later want starts the trip again with a fresh
   upload: that churn was the hangar stutter.

## Terrain, roads, water, and streaming

`Terrain` is the shared source of truth for ground-related systems.

- `height_at(x, z)` samples the analytical terrain in this order: the landform
  (`landform_height`: hills, the Zone's ridge mountains, bald hill, marsh
  hollow, quarry basin), the site foundations (level pads, and the dioramas'
  own ground with a blurred margin), the roads graded over that sited land,
  the wetlands, the dioramas reclaiming their footprints, and the hangar yard.
- `mesh_height_at(point)` follows the rendered triangles, including the 2 m,
  8 m, and horizon interpolation/stitching rules: it is `gt_terrain`'s open
  ground (`Rings::surface_height`) called with `height_at`.
- `water_depth_at(x, z)` is used by walking, driving, wildlife validation, and
  scenery rejection; it skips the land's height where no water can be.
- `mesh_patch(box)` reads the 2 m detail mesh's vertices from `OpenGround`'s
  per-tile cache, shared by every clone of `Terrain`, filled once a session
  when the tile's detail mesh is built or else on the first read (click
  orders' searches, the locator ring); `MeshPatch` wraps `gt_terrain`'s
  `GroundPatch`.
- `normal_at(x, z)` drives slope checks and grounding.
- `woodland_at` and the site masks decide where vegetation belongs.
- `road_mask` drives terrain exposure, grading, and scenery clearances.

### Tile scales

```text
Playable world:      3,440 m x 3,440 m (half size 1,720 m)
Terrain chunk:       128 m
Nearby sample grid:  2 m
Distant sample grid: 8 m
Horizon chunk:       512 m
Horizon sample grid: 16 m
```

The async landscape build prepares coarse scenic terrain and all site/scenery
layouts up front. Nearby ground tiles swap to their detailed mesh on demand.
Collision, imported trees and plants stream around the player in a 3x3 tile
neighborhood rather than following the distant visual range. The Zone's
dressing (`world::dressing`) streams a single index of baked model ranges,
particle spots and cached seeded remains poses within two tiles of each
anchor, admitting at most one tile per frame. Every streamed
system caps its work per frame, so crossing into a new tile never stalls one:
`stream_scenery` spawns at most one new tile per frame, nearest an anchor
first, and marks tiles that left `Unloading`; `unload_stale_tiles` despawns
300 of their children per frame, then the tile. `stream_ground_detail`
switches one tile to its 2 m mesh per frame (back to the distant mesh at
once). `stream_wall_view` builds one drawn wall chunk per frame (its three
sheared meshes, up to ~4 ms) within 800 m of the player's camera, nearest first;
`stream_wall_solids` spawns the wall's collision posts around the anchors, and
`show_with_wall` hides anything `OnWall` (the Perimeter guns and their effects)
whose chunk is not drawn. Colliders spawn with the tile; each tile's plant sites are grown by a
`plants::PendingPlants` task on the async compute pool, `finish_growing_plants`
turns a finished task into `GrownPlants`, and `spawn_grown_plants` spawns at
most `PLANTS_PER_FRAME` of them per frame, nearest an anchor first.
Every weed and bush is an imported model (`assets::PlantModel`): an entity with
the textured `medium/` mesh within 30 m of the camera and a child with the
texture-free `low/` mesh (same material) out to the scenery range, so plants
sharing a model draw as one GPU instance batch. `stream_full_plants` wants the
full `uhd/` scans of the three species nearest the stalker within `UPLOAD_LEAD`
(40 m) from `GpuScans` (`SCAN_SPECIES`: only the nearest plant ever shows one), and once the scan of the one plant nearest the stalker within 8 m
is on the GPU, puts it in place of that plant and hides the plant. If the scan
leaves the GPU the instance goes (that is when the GPU frees it) and the plant
shows again.
Dry-weed seeds grow patches of up to 5 plants, other weeds and bushes up to 15;
every placement passes the road, water, yard, and site-clearance filters.

`RoadNetwork` indexes route segments by terrain tile. It produces both:

1. a smooth graded height surface for walking/driving, and
2. a world-space RGBA8 texture with gravel (R), tire-rut (G), asphalt (B) and
   old-asphalt (A) masks, which `terrain.wesl` turns into gravel, ruts, smooth
   tar and, where A is set, the old broken asphalt.

Each route has a `Surface`: dirt, `Asphalt` (the old roads, painted by the
terrain shader from the A mask and four asphalt maps; from 20 m inside the
Zone they degrade over 15 m into the retired road kit, baked into one
road-aligned strip by `tools/bake_road_kit.py` and laid along each road
through `RoadNetwork::leg_frame`), `Street` (New
Harmont's smooth streets, B only: no A, no cracks) or `Ramp` (a pit's haul
road, the quarry's or the Golden Sphere's: a narrow dirt bed, graded by `graded_track` at one constant grade from the
entrance of the track's drive, its second point, to its end (the first leg, the drive,
follows the land; a 24 m parabolic crest rounds the break at the entrance), and applied
by `Terrain` after a diorama's own ground, which hides every other road).

Road legs must connect to a real route vertex, stay below the grade and water
thresholds tested in `world/roads.rs`, and avoid cutting through site pads.
Leg endpoints take their level from the sited land, so a spur meets a building's
pad or a diorama's front edge exactly. Near tiles always stitch their edges
at 8 m spacing, so a narrow road in a deep cut or fill dips where it crosses a
tile edge; keep pits and steep relief back from the road (see the quarry rim).

## Fog and draw distance

`gt_atmos` runs a 24-minute day (`world/sky.rs` gives it the numbers). It places the sun and a full moon by
solar geometry, and hands shadow maps to whichever is above the horizon.
Exposure eases from EV 13 by day to EV 9 at night. Each day rolls a sky
(clear, humid, overcast, rain) with its own temperature curve and dew point.
Relative humidity (Magnus) therefore peaks late at night and at dawn, and
`Weather::fog` turns near-saturated air into fog. Days blend across midnight.
`gt_atmos`'s fog law (`FogLaw::tendency`; Roadside's numbers are `sky::FOG`) raises that tendency to at least 0.7 every night
(`night_fog`: it gathers 19:00-21:00 and lifts 07:30-09:30), whatever the day.

The ground fog is a custom render pass (`gt_atmos`'s, `AtmosPlugin::fog`; the game's fragment is
`ground_fog.wesl`, which imports the crate's WESL library `gt_atmos::plugin::fog`), not Bevy's
`FogVolume`. A single box cannot follow hills, and Bevy attenuates the sun's
in-scattering by the box's bounding radius, which turns a dense thin layer
black. The pass runs in `Core3d` after the main pass and before early
post-processing, in the main pass's render area (smaller under an upscaler, none today:
`Viewport::from_viewport_and_override`, and the shader maps pixels through
`view.main_pass_viewport`). It binds the view's own `MeshViewBindGroup` (lights, shadow
cascades, atmosphere transmittance), the view depth, the per-camera `GroundFog`
uniform, the fog field (`FogField`) and the overlay, the shroud mask (`FogOverlay`, painted by
`shroud.rs`). The library's `march_ground_fog` marches each pixel's ray from the camera to the
depth buffer:

- It jumps toward the local layer's ceiling (the Zone's or Harmont's) over
  rising ground.
- It drops through clear air to the local fog top.
- It crosses the soft top in short, per-pixel jittered steps (longer ones in
  Harmont's thin fog).
- Inside, it follows the fog's mean free path until the scene is hidden.
- Direct light (shadow, atmosphere, billow self-shadow, phase) is reused over
  3 m of ray in the Zone's fog and 10 m in Harmont's.
- The whole pass costs about 2 ms of GPU time at 1280x720 in the densest dawn
  view on an RTX 2060 (`render/ground_fog/elapsed_gpu`).

The fog field (`ground_fog/field.rs`) is a 513x513 `Rgba16Float` texture
covering the 4,096 m scenic square at 8 m. `prepare_landscape` fills it from the
distant tiles' vertices. It stores the surface height (water level where
flooded, split into coarse and remainder halves for precision), a fog
affinity and which side of the Perimeter the texel lies on (alpha: 0 in the
Zone, 1 on Harmont's side, blended over 60 m across `PERIMETER_X`). The
affinity is 0.6 on all low ground, falls to zero over 22-45 m of surface height
so the hills stay clear, and is higher over water and its banks (the marsh, the
coast and the lake basin), the quarry basin and the three dense woods
(`canopy::wood`). `sample_fog` (the library's) multiplies the layer by that place mask, frayed
by the drifting banks noise, so saturated air decides when fog forms and the
field decides where. In the Zone a second noise opens small clear patches,
and the layer's top lies between 1.25 and 2.6 m above the surface with
visibility inside of 1 to 5 two-metre ground tiles. On Harmont's side (the
town, the hangar yard, the Institute) the `GroundFog::settled` uniform gives a
thinner fog, 90-150 m visibility, densest on the ground and thinning upward,
whose top rises and falls between 1.5 and 8 m with a 210 m noise. The hangar
hall is a fog-free box. The density fades out above 140-520 m of camera height.

The same pass marches three cloud layers (`cloud_layer` in the library's `clouds`:
bases near 170, 450 and 1,050 m, each a slab with its own cell size, drift and
cover). `cloud_density` shapes value-noise cells into domes with billowed
edges. `light_cloud` takes two light probes toward the sun or moon
(`light_radiance`, the same atmosphere transmittance as the fog), a dual-lobe
phase and a sky ambient, and rain darkens it. `march_clouds` visits the slabs in
ray order with 18 steps each, fades clouds within 20-120 m of the camera and
beyond 7 km, and stops once the ray is opaque. The fragment composites both
marches in the order the ray meets them: clouds first looking down, the ground
fog first looking up. `gt_atmos::feed_ground_fog` (after `feed_zone_fog`, in `AtmosSystems::Fog`) feeds the cover in
`GroundFog::clouds`, 0.3 on a clear day up to 0.6 in rain
(`Weather::cloud`).
The two feeds are ordered after the game's `ViewPlacement` set (the focus
placement, after `OrbitCameraPlace`), so the mist and overview fade can use one
camera/focus sample.

The pass also draws the fog of war. Where the depth buffer meets unsurveyed
ground (`shroud_at`, in Roadside's fragment: the overlay at the hit, its edge wobbled), the ground
and the fog over it give way to opaque, drifting black smoke (`smoke_at`) under
the clouds. Drawing it here rather than in the terrain and water shaders keeps
it black from any height: Bevy's `render_sky` lays the atmosphere's aerial
perspective over the opaque scene first, which would lighten a black ground
into blue haze from a raised camera.

`update_distance_fog` derives a regional visibility from a periodic cloud field
and lowland height, shortened by humid air. It varies between 1,280 and 2,048 m
(10-16 terrain tiles) plus a clearance for camera height, and `CAMERA_FAR`
starts at 16 tiles. The squared falloff keeps nearby ground crisp and rolls
distant low ground into a cloud shelf. The terrain extension receives the
current fog ceiling, and `terrain.wesl` applies Bevy's distance-fog result
through a low-ground mask while automatic material fog stays disabled. Bird
bodies and procedural wings also set `fog_enabled = false`. `light_the_sky`
darkens the distance-fog color at night and removes its sun glow below the
horizon. Re-enabling classic fog on `TerrainMaterial` bypasses the height mask
and will wash the ridges.

## Sites, base, and static props

`world/sites.rs` is a registry, not a separate runtime entity per site type.
`LANDMARKS` lays out the Harmont map from `doc/`: Harmont on the hangar's side
of the Perimeter (+X), the Zone beyond it (-X), deepening toward the quarry.
Seen from above with +Z up, -X lies to the right, so the world reads like the
reference map (the code's compass, +X "east", shows on the left of such a view).
`cordon::in_zone` is the one test for which side a point is on.
Each placement references a `Kind`, then shares:

- one UHD scan and a light `low/` stand-in built from it,
- one scale and `Ground`: a level datum for buildings, or a `Relief` grid for
  dioramas that carry their own landscape. A building may also be `widened`
  along its model x (the Borscht is twice its scan's width); `Model::size`
  carries that stretch into the pose, footprint, pad and local relief lookups,
- one entrance axis (`Front`),
- one pillar-collider slice,
- one road junction,
- one foundation and vegetation/grove mask.

`tools/sample_landmark_ground.py` measures a scan into its pillars and, for a
diorama, its `Relief`: the top surface opened to drop buildings and posts, on a
64x64 grid. A diorama is anchored with the middle of its road-facing edge on the
land at its entrance; the terrain lies 0.12 m under its ground inside the
footprint, and outside it blends to the landform over a margin whose target is
the edge blurred more the farther out, so clefts don't streak across the land.

The scans together outgrow a 6 GB GPU (about 160 MB each). Every site preloads
and shows its `low/` stand-in; `stream_full_sites` wants the full scan from
`GpuScans` once any `StreamAnchor` is within `FULL_SCAN_RANGE` plus
`UPLOAD_LEAD` (40 m) of the footprint, and spawns its scene within
`FULL_SCAN_RANGE` once the scan is on the GPU. It swaps the stand-in out once
the instance is ready, and despawns the instance again past `FULL_SCAN_KEEP`,
or if the scan leaves the GPU (that is when the GPU frees it), and the
stand-in shows again.

In a procedural detail a building's scan is weathered (`world/weathering/masonry.rs`):
`Kind::masonry` gives each `Ground::Level` kind a `SiteLook` (plaster or concrete
walls, the datum as the floor) and a diorama none; the full scan's root carries
`MasonryScan(look)`, the stand-in its `Weatherable::Masonry(look)` tag from
`spawn_sites`, and a checkpoint `MasonryScan(CHECKPOINT_LOOK)`. Add a building kind
to `Kind::masonry`'s `match` and it is weathered; the test over `LANDMARKS` says a
`Level` kind with no look, or a diorama with one, is a defect.

Changing a placement can affect several subsystems at once:

```text
sites::LANDMARKS
  -> RoadNetwork::new
  -> terrain road grading
  -> visual road texture
  -> vegetation masks
  -> rendered model
  -> streamed collision tile
  -> road and placement tests
```

The base is different from the outlying sites. Its root is spawned at
`terrain::BASE`, and the hangar-local furniture uses coordinates relative to
that root. `base/props.rs` owns existing workshop props. `base/artifacts.rs`
owns the fourteen display pedestals, their spotlights, and idle animation.
The static anomaly field-notes poster is a wall-backed mesh in `base/props.rs`:
its copy lives in `ui/text.rs`, its original sketches and texture are baked by
`tools/bake_hangar_poster.py`, and its image is preloaded through `assets`.
It has no UI, camera or per-frame update. The stash locker (`zone/locker.rs`;
body, pillars and pose in `base/props.rs`) stands against the same south wall,
just west of the poster, outside the west walkway line, so the briefing and the
stash are one spot; the poster's wide warm lamp (`poster_lamp`) lights both.
Move the locker only with the clearance tests in `props.rs` and `base.rs`.
The static crawler, quarry truck, sedan, and train are in the level rear yard.

The hall shell's `CutawayMaterial` (`base/cutaway.rs`, `shaders/cutaway.wesl`;
its filters, `band`, `stripes` and `grating`, come from the surface library)
does two jobs: it cuts the roof for the tactical view, and it repaints the
scan. Fragments are sorted by their geometric normal and height above the
floor (`Cutaway::floor`). Floor fragments get the tiling steel plates from
`textures/hangar/` and procedural paint. Wall fragments keep the scan's
luminance under steel-grey paint. In the procedural detail the floor is the
baked plate set worn by live layers (`floor_surface`: per-plate tone, traffic
polish, groove dirt, oil, rust, rain at the door; `doc/world-reference.md`,
**The hangar floor**), and the walls are drawn by `wall_surface` from the
`painted_steel` set, seams, chips and rust, grimed by
`textures/hangar/shell_grime.ktx2`, a mask baked from the shell's own colour by
`tools/prepare_hangar_textures.py --shell-grime`. The paint is antialiased with
`fwidth`; a procedural shell runs one layer per fragment (the weights first, then
`wall_surface` or `deck_surface` only where theirs is above zero), so every derivative is
taken at the top of the fragment and the layers take none (`Screen`, `floor_paint`).
The car's bay comes from `parked_vehicle` as a uniform. The walkway lines,
grate and door band are shader constants in hall meters (+Z toward the door),
so moving the exhibit rows or the door means moving them too.

`RampCutMaterial` (`world/ramp_cut.rs`, `shaders/ramp_cut.wesl`) is the other
`ExtendedMaterial` that discards fragments: it hides a cut scan's stone (the
Quarry rim's, the Golden Sphere's crater, `quarry_ramp::CutScan`) above the haul
ramps' corridor, in the main pass and the shadow
pass (the extension's `AlphaMode::Mask` is what makes the shadow maps run the
shader), so the road is lit rather than shadowed by stone that is not drawn.
The shader's deferred-prepass variant is written but never exercised: the camera
is forward. Each cut scan has its own cut lattice (heights and the distance
past the corridor's edge, interpolated on the mesh's triangles) and bounds (`RampCuts`, one
`RampCut` extension per scan; the shader is the same), built once from `Terrain`
at entering the Zone. `cut_scan_stone`, an observer on the scan's
`WorldInstanceReady`, swaps the material for its scan's (`RampCutScan`) on every
stream-in of the full scan; the stand-in gets it at spawn. A new camera prepass (normals, motion
vectors) needs the shader's depth-only variant extended.

The hangar artifacts are display models only. Each of the fourteen tables
preloads its `artifacts/medium/` model. Six of them (`ARTIFACT_SCANS`) are
1536 px previews of a native 4K scan in `artifacts/uhd/`: `stream_full_artifacts`
asks `GpuScans` for the nearest such table's scan from 48 m, shows it over the
preview once resident within 8 m, and restores the preview after the player
leaves or the scan is evicted. The other eight models already carry their 4K
maps. The golden sphere's metallic/roughness override is applied to its model. The
Zone's gameplay artifacts (`src/zone/artifacts.rs`) are separate: they reuse
these medium models and scans (`ArtifactKind::{model, scan}`) at hand size.

## Golden Sphere

`GoldenSpherePlugin` (`world/golden_sphere.rs`, added by `WorldPlugin`) puts the
Golden Sphere, a 1 m mirror-gold ball, over a ferrofluid pool on its crater's
floor. The numbers are in `doc/world-reference.md`.

- **Placement.** `sites::golden_sphere_spot()` is a model-space constant of the
  core scan (a test pins it to the flattest floor near the painted glow, clear
  of the road). `pool_level` reads `Terrain::mesh_height_at` once per entry; the
  Sphere and the pool share that centre.
- **One clock.** `HoverClock` counts game seconds only while Running.
  `Hover::at(seconds)` gives the bob, the spin and the field the Sphere puts on
  the pool; `pose_golden_sphere` poses the Sphere from it and `pull_ferrofluid`
  hands the pool the field, the spin and the small rings.
- **The spikes are in the vertex shader.** The pool's mesh is a flat disc
  (`Ferrofluid::pool_mesh`, finer on stronger GPUs, its normals area-weighted
  since Bevy's angle-weighted ones vanish on cells that small); `ferrofluid.wesl` raises the
  crown and the creeping rings and tilts the normals. The shader is also the
  material's `prepass_vertex_shader`, so the shadow pass raises the same spikes.
- **`GpuTier` decides the rest** (cost on a 2060 at 1440p: the same frame on
  every tier away from the Sphere; at it, Strong 38 FPS, Exceptional 42). It
  is settled once at `PreStartup` from the
  card's size (`--gpu-tier` forces it) and read through `Option<Res<GpuTier>>`,
  with `Strong` where it is missing (tests). Modest GPUs get no live map: the
  Sphere's fragment shader traces stand-ins for the stalker (a capsule) and the
  vehicles (boxes) that `gather_stand_ins` hands it. Strong, Exceptional and Ultra ones
  get the probe: six cameras at the Sphere (`reflection.rs`), rendering cube
  faces that the Sphere and the pool sample, one face a frame (256 px on strong
  GPUs, 1024 px on Exceptional and Ultra ones), only while someone is within 15 m. The faces
  share the player's camera's exposure and sky light (`light_probe_faces`), or the
  shaded crater renders black in them. Exceptional and Ultra
  GPUs also stream the Sphere's UHD scan through `GpuScans` (`uhd.rs`) and swap
  it for the medium model while the stalker is near and the scan is resident.
- **The Sphere is alone on `SPHERE_LAYER`.** The player's camera sees it; the
  probe cameras do not, so the probe never renders the Sphere it is for. Its
  shadow comes from a medium-model twin on `SPHERE_SHADOW_LAYER`, which only
  the Sun sees, so the UHD scan never fills the cascades. See pitfall 28.

## Player, camera, and vehicle

### On-foot code path

`Player` holds movement speeds and derives the walker's rules from them
(`Player::walk_rules`: `STALKER_WALK` with those four speeds). `Locomotion`
wraps `gt_collision`'s `Walker` — planar and vertical velocity, grounded state,
derived `Gait`, posture, action owner and jump phase — read and written through
`Deref`, and adds what Roadside keeps: the pickup (`PickupState`) and the
smoothed presentation effort. `player/actions.rs` keeps the stalker's keys and
bodies: which key rolls each way, the postures' request, the crouch and roll
bodies, and the pickup's clock.
`player/effort.rs` computes immediate capability limits from the shared
footing/contact query, water and dressing bog marker, and normalized carried
capacity from `Inventory` (small slots / four, big item = full), with
`CarryLoad` the native fixture override. Raised supporting solids
override the wet ground beneath them; mud/water/bog do not stack. The
animation and footsteps share the stride scale, driven by accepted travel;
the stalker's extra spine lean and mud swing-foot lift leave stance anchors,
shared NPC clips and other action owners intact.
`MoveOrder` (`gt_path`'s `WaypointOrder` with its default rules) holds the
waypoints of a point-and-click order and its clicked stops: `issue_move_order` ray-casts the
click onto the rendered terrain (`orders::cast_to_ground`) and plans the route
with grid A* around collider pillars, deep water and ground too steep for the
mover (`find_path` in `player/path.rs` fills `gt_path`'s trip grid by each
mover's own `Mobility`: the stalker, the car and the carrier); where no such route joins a foot click's ends, `route` searches
once more over any slope for the stalker alone, as `move_player` has no slope
limit; a vehicle is routed to the reachable spot nearest the click instead
(`Reach::Nearest`) and stops there. With Shift held it plans from the last stop
and appends the leg (`MoveOrder::append`), and a route Shift starts on a standing
mover is held (`MoveOrder::hold`) until Shift is released. `replan_order`
pathfinds the leg to the next stop again from the mover's position when a stop
is reached or the mover stalls (`MoveOrder::wants_replan`), because scenery
colliders stream in only near the stalker; after a stall `drive_vehicle`'s
autopilot first reverses while `MoveOrder::backing_off` holds, passing no
waypoint meanwhile (the stalker walks on during their back-off and does).
Planning ignores a `Boom` that opens for the mover
(`Boom::opens_for`): the yard's always, the Institute's for a driven car with
an `InstitutePass`. `sync_order_markers` keeps one ground ring per stop,
spawning more from `OrderMarkerLook` as needed, and `route::draw_order_route`
draws a thin gizmo line (`RouteGizmos`) from the player through
`MoveOrder::waypoints`, keeping the draped line in `gt_path`'s `RouteLine` (laid over
`route::surface`, with Roadside's `ROUTE` numbers) until the waypoints change. `move_player` reads camera-relative WASD input (which cancels
an order), otherwise steers toward the order's next waypoint; it builds one
`WalkIntent` (that direction, the requested posture, run, jump, the roll key
pressed and the four roll keys' held state, the next waypoint), one `WalkLimits`
(`effort`'s scales and whether the leg may run, `Maimed`'s limp), poses the local
solids once into the walker's `Surroundings` (`walk_pillars`: solids the 90 kg
stalker knocks down left out, each marked a fence or not) with
`Terrain::mesh_height_at` and `water_depth_at`, and calls `Walker::step`, which:

1. resolves the posture (Ctrl, Left Alt, standing) that fits under the posed
   solids; a prone request or a soft leg ends a roll,
2. accelerates or brakes planar velocity every Update toward the selected pace,
   enforcing crawl, bog, injury and water speed limits immediately and limiting
   an order's step to its next waypoint,
3. resolves pillar collisions in bounded steps with `push_out` against
   climbable solids the stalker's 90 kg doesn't knock down, and with `fence_out`
   against `Unclimbable` ones,
4. rejects each step into disallowed deep water,
5. samples `Terrain::mesh_height_at`, raised to a pillar top the body stands
   on (`support_height`),
6. rejects a step that would raise the body into a ceiling; a valid jump
   takes priority over climbing and caps ascent at the first overhead contact,
7. climbs a blocking solid ahead (`climb_top`, 1.2 m/s) when standing and no
   airborne action owns the update, otherwise applies jump/gravity,
8. selects the derived gait including `CrouchIdle/CrouchWalk`, preserving
   prone, moving and airborne semantics. The landing clock is presentation only.
   Q/E/2/3 start a bounded left/right/forward/back roll (`Roll`), which
   travels at up to 7.5 m/s for 0.8 s relative to starting
   facing without turning the root, then resamples support/collision/water
   every substep and returns immediately
   when blocked. What a step did comes back as `Walked`: a roll started this
   frame cancels the order, and a step tracks the order's progress and eases
   the effort; the pickup's end test reads the pre-step grounded state. A later collection update can own a
   stationary reach (`PickupState`, the action `Busy`) and commit once at its
   contact clock.

The stalker scene is skinned in `player/animation.rs`. Its graph waits for the
loaded `Gltf` and resolves Crawl, Idle, Jump, Run, Walk, CrouchIdle, CrouchWalk,
JumpFall, JumpLand, Roll, RollBack, RollLeft, RollRight and Pickup by name, refreshing
the graph after a reload; absent names disable it with an error, not fallback
indices. Walk/run/crouch phase follows accepted body travel
and reverses on backward movement. The two-leg solver in `player/animation/feet.rs` (the maths and the leg
binding are `gt_anim`'s; the file keeps the plants)
holds stance feet on terrain or posed supports after clips and before death poses.
Stride anchors fade out before idle anchors are acquired. Pause and the initial
death handoff retain the last displayed planted pose without advancing clip or
blend clocks; a culled rig that loses planting eligibility discards that
snapshot. The authored death writer remains the last transform writer.
`ExclusiveAvatarPose` on the player yields that correction to native physical
recovery, which also takes control of the player's animation graph and releases
it after a supported get-up or lifecycle reset.

A dying body's motion (`Dying`, `player/animation/dying.rs`) is a pure curve per
`DeathMotion`, laid over the clip by `DeathPoseSystems` in `PostUpdate`
(`player/animation/death_rig.rs`). Bone names are a second asset contract: each
mortal model carries a `gt_anim::OverlayRig` (`death_rig(Rig)`) whose table
names its bones by role, and `every_role_resolves_on_each_rig` reads them from
the GLBs. `write_dying_poses` turns each `Dying` body's curve into a
`gt_anim::RolePose` on the body; the crate's `OverlaySystems::{Capture, Lay}`
hold and lay it (and give it back when the `RolePose` goes). A system writing a
character model's root transform in `PostUpdate` must run before `DeathPoseSystems`.
`player/death.rs` starts the motion on the body a `Died` names (`start_dying`,
`motion(cause)`), freezes its clips, times it on the `DeathClock` (which stops
under the pause menu, unlike game time) and writes one `DeathOutcome` at the
motion's beat; a respawn clears it. A system that moves a mortal NPC must skip
a body with `Dying` (filter `Without<Dying>`), or it walks on mid-death.

### Opt-in experimental avatar (separate app)

Native builds link Avian 0.8 for the local collision bridge; the separate
`experimental-ragdoll` feature enables the isolated lab entry point.
Only the explicit `--experimental-ragdoll` flag branches out of `main` before
normal plugins are installed. The isolated `player/ragdoll_experiment` app does
not create a `Player`, stock death, save, story, or Zone state. The control
module owns its own actor root, named animation graph, replay vehicle and
`Controlled → KnockedDown → Settling → GettingUp → Controlled` lifecycle.
`FixedUpdate` sweeps the fixture contact against posed game pillars;
`FixedPostUpdate` mirrors local rendered triangles and solids before the
120 Hz physics step and samples solved poses after it. `PostUpdate` after
animation but before transform propagation writes either interpolated physics
or a checked recovery; only one source owns bones at once. The recovery root
is the supported resting location, not the old impact point. The sandbox's
F7 mire scenario also reuses actual game footing and rendered grade, and R/F8
tear down transient simulation. See **Experimental ragdoll laboratory** in the
world reference and **Experimental avatar laboratory** in the controls.
The native stock app separately installs `RagdollCollisionPlugin` (A8),
which mirrors terrain and live game colliders only around the player and
explicitly tagged physical segments. Its warm region follows the ordinary
player but Avian's main schedule sets sleep until tagged segments are present,
including the extra scene transform propagation; controlled walking is still
the pillar-based gameplay controller. Segment markers keep
their collision source tiles streamed, and their predicted region is gathered
before each solver step.

### Selective playable recovery (native)

A9 installs `player::ragdoll::recovery` with the bridge. The scene-ready
observer resolves named bones and anatomical axes in bind pose; one actual
evaluated idle supplies the recovery endpoint. The `Knockdown` message is
consumed after animation and all ordinary pose overlays, before transforms
propagate. Active animation clips stop and the player's exclusive marker
prevents ordinary movement and bone writers. FixedPostUpdate samples solved
poses at 120 Hz. PostUpdate reconstructs the skinned pose from interpolated
bodies on a stable gameplay root tracking the pelvis. The rig (`gt_ragdoll`'s
`Ragdoll` on the crate's humanoid, bound by `player/ragdoll/rig.rs`) and the
placement helpers are reused by the sandbox. Supported recovery rebases the
root with the physical skin preserved, removes joints and bodies, and checks
the authored rise's support and volume samples; then it restores the idle
clip and ordinary movement. Obstruction returns to physical rest. The
`--stage-knockdown` playtest aid supplies the explicit messages and low ceiling;
A10 samples accepted player and ground-vehicle motion around each render
update; a relative swept contact or accepted hard landing sends the same
Knockdown message. Contact episodes are latched and no fixed tick can emit a
second one from the same render interval. Only a confirmed actual impact
stops its autonomous vehicle and holds it nearby until the body clears.
When that hull alone blocks recovery, a bounded, collision-checked retreat
along its existing lane can clear the reserve without moving the avatar.
Boarding, new rescue requests and the Chapter 1 full-empty lift respect
the physical owner until recovery releases it. Pause, load/respawn and
authored death preserve their existing authorities; save records a supported
logical standing point, not physical joints. The opt-in natural-impact aid supplies
ordinary mover/airborne startup conditions.

### Armored vehicle code path

`Driving` points from the player entity to the occupied vehicle. A click while
driving plans a route with the vehicle's footprint and ford depth; `autopilot`
in `drive_vehicle` steers toward the next waypoint and brakes in time to stop,
and any drive key takes back manual control. Vehicle simulation is bounded by
small substeps even at release speed:

1. ease throttle and steering,
2. sample terrain at four tire points,
3. fit the chassis plane from those contacts,
4. apply limited suspension travel,
5. enforce slope, water, border, and collision constraints,
6. update speed/sliding/fall,
7. roll each accepted wheel distance into wheel animation,
8. copy the vehicle translation to the driver.

Wheel children are discovered from stable GLB node names:

```text
WheelFrontRight
WheelFrontLeft
WheelRearRight
WheelRearLeft
```

Renaming these nodes breaks wheel attachment without changing the Rust types.

## Collision model

Collision is intentionally small and without physics. The pillar model and its
queries are `gt_collision`'s; `world/collision.rs` re-exports them under
Roadside's names (`Collider` is the crate's `Pillars`, `Body` its `Upright`)
and holds `STEP_HEIGHT`, `PILLARS` (the `PillarRules` with that step) and what
gives way. The queries are methods on `PILLARS` and take posed pillars, met in
the order given (`posed_pillars` turns collider/transform pairs into them):

- a `Collider` is a static slice of upright `Pillar` values,
- a `Pillar` has local `x`, `z`, radius, bottom, and top,
- `GlobalTransform` positions/scales the local pillar,
- `push_out` separates a walking body or vehicle swept point from pillar
  cylinders.

Pillars below `STEP_HEIGHT` can be stepped over. A pillar above the body can be
passed under. Crawling uses the smaller prone body.

Weight and climbing:

- a collider without a `Weight` is anchored; one with a `Weight` gives way to
  any heavier `Crusher` (stalker 90 kg, car and patrol 12 t). `orders.rs` and
  the vehicle skip such colliders when planning and colliding, and
  `crush::knock_down_light_solids` removes its `Collider` and `Weight` at the
  first touch, then fells a tree through `TreeBreak` or knocks a prop down
  with `FallingTree::knocked`,
- `crush::trample_plants` despawns the plants under a crusher's footprint and
  records their decimeter spots in `Trampled`, which `spawn_grown_plants`
  filters when tiles stream back,
- the stalker climbs a solid pressed into from within ~45° of its travel
  (`climb_top`) and stands on pillar tops under its footprint
  (`support_height`); `Unclimbable` solids are fenced at any height
  (`fence_out`).

Generated arrays live under `src/world/pillars/`. Use
`tools/trim_tree_base.py` to regenerate them after a mesh or pivot change:

```bash
blender -b --python-exit-code 1 --python tools/trim_tree_base.py -- \
  assets/models/example.glb - 0 src/world/pillars/example.rs
```

Use `--split-columns` for roofs, tunnels, and open bays where one x/z column
must be represented by multiple separated vertical intervals. Use `--fit T`
(with `--ground`/`--band` for a model standing on the land) to keep every disc
within T model units of the model, as the rocks do (`tools/pillar_fit.py`,
**Rocks** in `doc/world-reference.md`); a plain grid overshoots by about a
cell times the placed scale. The sites, Harmont, vehicles and props are fitted
afterwards by `tools/fit_collision_pillars.py` (**Collision** in
`doc/world-reference.md`).

`pillars/quarry_ramp.rs` is generated differently: `tools/plan_quarry_ramp.py`
bakes the quarry ramp's centerline (model units) from
`pillars/uhd_quarry_pit_ground.rs`. `sites::quarry_ramp()` places it with the
site's pose; `CutScan::Quarry.pillars()` (`world/quarry_ramp.rs`) is the quarry
scan's collision with the pillars in the ramps' cut corridor left out, filtered
once at first use. Regenerate
the path after changing the relief file, then rerun `cargo test`.

The Golden Sphere's crater road is baked the same way, from the core scan's relief
(`pillars/uhd_core_ground.rs`, `--scale 120`, a right-hand spiral): `pillars/golden_crater_ramp.rs`,
placed by `sites::crater_ramp()` under the core's pose after the quarry ramp's last
point, the Sphere's junction and the core's entrance. It is the second `Surface::Ramp`
track, the only road to the Sphere (the Chapter 4 route ends at the quarry).
`CutScan::Core.pillars()` clears the core scan's collision along it, and its first
leg, on the Quarry rim's floor, is in the quarry's cut corridor too: a cut scan's
corridor is every ramp leg that reaches its footprint. The core's corridor also takes
in the scan's dark backdrop, the near-black face its generation painted a Sphere on:
`tools/trace_crater_backdrop.py` traces its outline from the workspace scan into
`pillars/golden_crater_backdrop.rs` (model x, z), and `CutScan::past_cut_corridor`
takes the lesser of the road's distance and the signed distance past that outline.

The cordon walls' posts are not generated: `cordon::WALL_PILLAR` holds two hand-set
discs every 0.77 m along the wall, `WALL_DISC` sized to the baked box's half thickness
(`WALL_HALF_WIDTH`) and height (`WALL_TOP`) and `BAG_DISC` to the sandbag row's
reach and height (`BAG_REACH`, `BAG_TOP`). Resize them, the scenery clearance
(`FOOT_REACH`) and the crawl hole's checks together when `tools/bake_cordon_wall.py`
changes the box or the sandbags.

### Collision limitation

The solver (`gt_collision`'s, see the `Pillars` doc there) assumes upright pillars. Yaw is supported because pillar centers are
transformed, but arbitrary pitch/roll is not mathematically folded into
`bottom`/`top`. A strongly tilted solid should use a conservative upright
footprint or be decorative rather than blocking movement.

## Wildlife and mutants

All animals share the `Kind` registry. The unrigged scans use the `Rig` builder:

```text
GLB primitive
  -> mesh loaded once
  -> vertices assigned to procedural joints
  -> SkinnedMesh + inverse bindposes
  -> Wildlife motion
  -> pose_wildlife
  -> optional MotionSound
```

Static source meshes do not need baked walk clips. `Rig::build` weights the
vertices against species-specific feet, heads, wings, or grazing heads. The
rig samples the terrain under each foot and keeps the body and head off slopes.
Mutts instead keep the Tripo feral dog's authored skin and in-place walk
(`wildlife/feral_dog.rs`): the existing `Kind::Mutt` routes and AI spawn its
scene, bind the named clip to an `AnimationGraph`, and scale its playback to
accepted travel. Their graph participates in `gt_anim`'s visibility
freezing (`UnseenRigPlugin`); standing, downed and paused dogs hold their pose. A fallen dog's
frozen skin is grounded against the rendered terrain through its fall and sink.

`world/wildlife/mutants.rs` owns the gameplay temperaments:

- bovine: neutral; gives a close player room,
- fleshdeer: curious; turns, approaches, and inspects,
- mutt/chimera: aggressive; notices, chases, braces, lunges, impacts, then recovers.

`world/wildlife/machines.rs` owns the Zone's machines (mecha stag, claw drone,
disc walker): `launch_machines` sends a wave of six from the Zone's middle on
fresh entry and every 3 in-game hours (cap 36), kept
under one `MachineYard` root with the shared `WildlifeModels` resource.
After `RestoreProgress`, `reset_waves` consumes `SaveRestored`, clears
the old machine entities and resets the unsaved `Waves` resource to wave zero
due 3 hours after the restored `WorldClock`; `keep_wrecks` rebuilds saved scrap.
`march_machines` steers each east around the shared Mutt keep-outs, with `apply_travel`
and `MotionSound`, until the guns down it or it meets the wall or is boxed in and powers down
(`Downed`). The ordered machine steps march, judge the new pose with
`take_machines`, then apply ordinary stops with `power_down_machines` so
anomaly wrecks take precedence. `fell_downed` despawns a machine once it has sunk; one the guns
shot (`Downed::shot`) writes a `Blast` as it starts to fall, which
`gt_vfx` turns into particles and `audio/blasts.rs` into a boom.
`yard_mecha` adds one mecha stag on an ordinary wildlife `Route` in the hangar
yard, outside the guns' reach.

Mutant patrols are prechecked for dry/flat ground, road clearance, route
separation, and habitat bias, and stay in the Zone (`cordon::in_zone`), off the
Perimeter wall. `mutants::spawn_routes` reassigns two existing Mutts to an
already-checked Mutt circuit, one-third of a circuit apart, while preserving
site coverage and a Mutt near the Perimeter; the generated routes and other
species are unchanged. The pack shares one activity gate and patrol clock,
but each dog still senses, chases, strikes and flees independently.
`move_mutants` can send a `Died` message after a valid
strike. Harmont, the sanctuary near the hangar and an occupied vehicle prevent
the hostile loop from targeting the player there.

`LANDMARKS` also seed local wildlife coverage: a deterministic site index
chooses a ground-animal, mutant, or flight route; Harmont's sites only get
birds. Ground routes reject the
site pad and road, while birds orbit the site at a terrain-relative altitude.
Every original sky lane is expanded into a five-bird flock with staggered phase,
radius, and altitude; landing ravens keep the original dry perch circuit.
The cross-module test in `wildlife.rs` verifies that every site has a nearby
route rather than relying on accidental grid overlap.

Flying birds read the anomalies through `zone::senses::Senses` (which wraps
`AnomalyField`): `steer_clear` pushes a bird's next point out of any column
it would cross, and a hushed perch or bird keeps aloft and silent. A stable
per-creature home/phase/species hash gives about two thirds of Zone walking
animals and mutants anomaly sense, independent of visual tells. Sensing
mutants use `wary::MuttSenses` and keep-out fences fed to `step`; Mutts whine
and other mutants snort/balk. Ordinary walking animals use the same fences
on patrol. Each mover reuses system-local fence scratch across creatures;
ordinary pursuit and flight skip the fence read, and the field cuts distant
footprints by their bounds. Machines always avoid; birds and actual Mutt
discharge startles are unchanged. `take_mutants` (`victims.rs`) judges mutants and slotted Zone
ground walkers within 182 m (or an active pack) with the zone's own `effect`, `take_machines`
judges the marching machines with the hull rules (`hulls::machine_effect`);
each lays the body for good (`Downed::remains`, posed by
`zone::remains::Pose`), lays its record in the zone's `RemainsLog`, and
writes `WildlifeTaken`; the zone's `feed_on_wildlife` reads it back, so the
anomaly feeds and goes off without wildlife touching anomaly state. The log
is the one truth of what lies: `bodies.rs` (`keep_mutants`, `keep_wrecks`,
`keep_flies`, chained before `fell_downed`) reconciles the creatures with it
whenever it changes (a take, a cap, a load, a retry) or the wildlife spawns,
so saves and caps never touch entities directly.

Creature motion also writes `CreatureSound` messages. The audio plugin limits
voices, spatializes world positions, and emits footfall, call, growl, takeoff,
strike, alarm, and impact cues without tying the AI directly to an audio sink.

## Wind

`gt_atmos::Wind` is the day's breeze (`Weather::wind`) with gusts of 4-10 s in
about two of every three 24 s slots, veering it a little while they blow.
`Wind::strength` (about 0.1-0.3 in a breeze, near 1 in a gust) and
`Wind::seconds` (the flutter clock) drive every consumer:

- `canopy::update_canopy_motion` leans trees downwind and stirs them,
- `gt_atmos::bend_wind` (`AtmosSystems::Bend`) writes the wind, now and a frame ago, into one storage
  buffer (`WindBuffer`) shared by every plant material, read by `shaders/plant_wind.wesl`, a
  vertex shader: each vertex moves by its height above the instance's origin
  (the root), so roots stay put and tips bend furthest; a motion-vector prepass
  (dormant: no camera runs one today) bends them again with last frame's wind. It runs while paused too,
  so their motion settles,
- `plants::sway_full_plants` sways the nearest plant's full scan from its root
  (its scene keeps the scan's own materials),
- `gt_atmos::feed_ground_fog` drifts the fog with the wind and churns it in
  gusts,
- `player::animation::swing_coat` swings coat bones when the rig has them
  (`rig_stalker.py --coat`; the soldier rig has none),
- `audio::wind` sounds the gusts (`Wind::gust`) that fall in a spell (30-60 s
  every few minutes): puffs, the coat's slaps (on foot), whistles, rustles
  and creaks picked by `GustScheduler`; silent in a calm and between spells.

## UI and player-facing text

All display strings live in `src/ui/text.rs`. Do not put new player-visible
strings directly in systems.

Useful query relationships:

- the HUD reads `ZoneRun`,
- FPS reads Bevy's smoothed frame-time diagnostic,
- the position line reads the `Player` transform (the car carries it while driving),
- the vehicle prompt checks `gt_drive::Seat::can_enter` (`Seat` is the crate's, the car's is `CAR_SEAT`) (the car and the Institute
  carrier both carry a `Seat`; `interact_vehicle` boards the nearest open one);
  the same line shows F's stash-locker prompt within 2 m and a tip up to 4 m
  (`locker::Use::now`, `locker::tip`), after the vehicle prompt (an artifact
  table's readout and the hover tooltip have slots of their own),
- controls change with `Driving` and `AudioMode`, and stand aside while the
  map is open (`hide_hint_under_map`; the map's own hint line has that corner),
- pause UI follows `InGamePhase`, not the world lifetime,
- the weather line reads `WorldClock` and `Weather`,
- the free-camera banner reads `ViewRoam::roaming` (P toggles it in
  `aim_focus`, C always clears it to follow the stalker again),
- hover tooltips (`ui/tooltip.rs`) cast the pointer's ray and choose, in order,
  a `Describe`d entity (creatures, the car, exhibits), a site or building
  outline (`places::structure_on_ray`; the hall uses its cut-away box), then the
  named ground under it (`places::place_at`). Places outside the `Explored`
  survey grid show only their kind. The hall's own tooltip is withheld while
  the stalker stands inside its footprint (`places::inside_hall`, the table
  `tooltip::HIDDEN_WHILE_INSIDE`, today the hangar alone); things standing
  inside it keep theirs. With the map closed, the hover box stays on screen
  and clears the current frame's visible notice, prompt and controls-hint
  text, not the full-width bottom HUD column. If no clear placement exists,
  it hides for that frame; the notices and prompts stay unchanged. This
  protects against tooltip occlusion only: at 640×360 logical pixels the
  wrapped hint can still overlap the bottom HUD (tracked in `todo-new.md`). While
  the map is open the pointer on its
  frame is the map's, so the description steps aside there and stays off the
  frame (`tooltip_steps_aside`, `map::pointer_over_frame`); a pin's note and
  the map's hint line are the map's own and stay.
- the M map is `gt_map`'s full map as `ui/map.rs` configures it (`map_plugin`):
  `assets::UI_MAP`, the baked square sheet of the whole world
  (`tools/bake_world_map.py`: the painted map at `world::PAINTED_AT` and
  terrain-drawn ground around it), in a frame with the painted map's aspect; the
  crate places the stalker's marker (`MapAnchor`) and repaints a fog texture of
  one texel per survey cell only when the map opens or `Explored` changes; its
  `FullMapView` (zoom whole world to 4, 1 the painted map) scales and slides the
  whole sheet for the wheel zoom and the arrow keys (half the visible sheet a
  second, three times that with Shift, clamped to the sheet's edges;
  `MapArrows` stands down for a whole cut scene, its first frame included).
  `dress_map` hangs the game's own layers on the crate's nodes.
  the player's own pins, notes and pen are `gt_map`'s too (`MapPlugin::marks`,
  `MarkSettings` with Roadside's palette and caret): the crate reads the pointer
  (a pin dropped, moved or rubbed out, a stroke drawn with the left button in one
  of five swatches or rubbed out, the undo key) in `MapSystems::Input` and
  `Marks`, keeps them in `MapPins`/`MapStrokes`/`MapPen`/`MapDraft` (saved as
  `mark` and `stroke` lines by `save/progress.rs` through `to_lines(key)` and
  `from_lines(key, lines)`) and draws them (ink on its `MapInkLayer`, pins on its
  `MapPinLayer`, nine-copy notes in the frame wrapped to the inner width minus
  two 4 px margins and clamped in both axes, rebuilt only on a change or a zoom;
  one layout frame of resize lag after a new measurement). The crate clears no
  input, so `ui/map_input.rs` is the game's part: `hide_map_press` (after
  `MapSystems::Input`: the wheel and the clicks the map took are hidden from the
  camera and the orders), `capture_note_keys` (the digits held from the game
  until their release, 1-5 choosing the ink through `MapPen::choose`, every key
  a letter while a note is typed, fed to `MapDraft::edit` as `NoteKey`s),
  `show_map_hint` and `end_pen_stroke` (where the pause, the death and a cut
  scene take the screen; `gt_map::end_pen_stroke` cannot be named by a game),
- the locator ring (`ui/locator.rs`) is a world-space mesh, not a UI node: each
  frame `update_locator` lays its vertices on the rendered ground, read from a
  `MeshPatch` of the 2 m vertices under it (`Terrain::small_mesh_patch`), plus
  one `water_depth_at` per segment, around the `Player` (wider while `Driving`), widens it to
  a minimum size in screen pixels, and pulses it while the player's ground
  position stays put. Its material's `depth_bias` is relative to depth on the
  float depth buffer, so it shows over the road surface at every zoom.

## Audio

Audio is synthesized in Rust at startup; the game does not depend on audio
files. `Sounds` contains shared ambience, gait steps, jump/landing, vehicle
door, and engine handles. The helpers and the stock voices are `gt_synth`'s:
the WAV encoder (`audio/mod.rs`'s `encode_wav` is a wrapper at the game's
rate), `XorShift64`, `render`, `once` and `seamless`, the footsteps (a
`Footing` sounds as a stock `Surface`, `audio/footsteps.rs`), the step, door,
engine, ready chime and call voice, the blast, the bursts of fire, the rotor
loop and the wind's one-shots and `GustScheduler`. **One-shots are primed:** every one-shot clip starts with
`gt_synth::PRIME_SAMPLES` (512) silent samples (`primed(&bytes)`; the crate's own one-shots, `once` and Roadside's nuts,
`wing_rustle` and wind gusts), because `bevy_audio` makes the rodio player on the mixer and only then appends the
decoder, so the converter is set up on rodio's empty queue, which always reports 512 samples at 48 000 Hz whatever the output's rate, and the first 512 samples of a 22 050 Hz clip
play unconverted, too fast. Loops are not primed (`seamless`, `engine`, `rotor_loop`, the ambience stems: a lead would
break the loop and a loop hides the fast head). The prime goes once Bevy appends before the mixer add. Evidence: the template's `gt_synth` docs (`wav.rs`, `PRIME_SAMPLES`). The content is Roadside's:
creature calls (`effects.rs`), anomaly hums and cues, nut sounds and the
ambience stems, built on those helpers. So are all the playback rules.
`audio/clip_trace.rs` pins every clip's bytes and the scheduler's events
(`tests/fixtures/clip_trace.csv`).

Important paths:

- footsteps are distance-driven, not keypress-driven,
- teleport distances reset the step clock,
- door sounds follow actual `Driving` transitions,
- engine sound follows occupied vehicle load,
- the ambience is three loops (`stems.rs`: base, birds, insects), each a
  `Layer` whose gain `sync_ambience_stems` sets from `zone::senses::quiet` at
  the listener's ear, the daylight and the insects' place
  (`world::zone_depth_gain`: silent at the Perimeter and on its Harmont side,
  full 40 m inside the Zone), fading all three with `Indoors`,
- the wind (`wind.rs`) is not in the ambience and has no steady bed:
  `play_wind_gusts` (Running only) spawns `WindCue` one-shots from
  `GustScheduler` for each gust heard in a `spell`. `mix_wind_cues` boosts
  and limits their playback gains. Sounds finish while paused;
  `clear_outdoor_wind` drops them on death or going indoors,
- the anomalies' loops (`anomalies.rs`) are one `AnomalyVoice` per
  (anomaly or swarm, `Hum`) in hearing, spawned and despawned by
  `sync_anomaly_voices` as in `rotors.rs`; their one-shots (`AnomalyCue`)
  come from `AnomalyDischarged`, `Stir` changes and the tells' `Bubble` and
  `Torn`, and a bald discharge reuses the nut slam's clip unless a nut
  slammed there that frame,
- positional sounds are heard by the one `SpatialListener` on `Ears` (camera
  focus, camera rotation); `audio::listener()` is `gt_sound::ears`, which swaps
  the ear offsets because rodio 0.22 pans toward the far ear (`falloff.rs`
  tests pin both the direction and rodio's swap),
- `N` mutes live `AudioSink`/`SpatialAudioSink` values and pending playback
  settings,
- the menu's tick: a game's lists say `MenuMoved` when their focus really moves
  (the crate's dialogs and settings screen write it themselves; Roadside's own
  lists write it: `ui/inventory.rs`' `choose_thing`, `ui/map_input.rs`'
  `tick_pen_colour` for the map's swatches, keys 1-5 or a click; the swatches'
  hover is `make_swatch_hoverable` and `light_swatches`, on the crate's
  `Hoverable`/`HoverItem`: a clickable node with no cursor of its own wears
  `Hoverable`, the crate ticks on the pointer moving onto it and the game paints
  it while `HoverItem::is_over`), and the
  crate's `MenuSoundPlugin` plays `MenuSounds` (`gt_synth::menu_tick`, and
  `menu_confirm` for a choice taken, registered by `audio/menu.rs`'
  `load_menu_sounds`) on the `effects` channel, one cue at a time. The plugin's
  `MenuSoundSystems` set runs only while `AudioMode` is `Audible` (and
  `Settings` exist), so a game muted with N ticks nothing. Add a new list to
  the tick by writing `MenuMoved` on a real change of its choice, never in the
  frame it opens,
- one-shot sounds are despawned through `DespawnOnExit(AppState::InGame)`.

## Common coupling points and pitfalls

1. **Do not hardcode a ground height.**
   Use `Terrain::height_at` or, when matching visible geometry,
   `Terrain::mesh_height_at`. Grounding from one tile LOD can float on another.

2. **Do not treat `height_at` and `mesh_height_at` as interchangeable.**
   `height_at` is the source sample. `mesh_height_at` matches the rendered
   triangles and is the safer choice for objects, feet, wheels, and pads.

3. **Preload anything required by an `OnEnter` spawn.**
   A missing handle lets the splash look correct until a panic or missing-scene
   observer fires after state transition.

4. **Run the game from the repository root.**
   Use `cargo run` or `cargo run --release`; running `target/...` directly can
   make Bevy resolve its `assets/` root under the executable directory.

5. **One primitive is an explicit contract for helper paths.**
   `assets::load_single_primitive` assumes mesh 0, primitive 0, material 0.
   Use a `WorldAssetRoot` scene for multipart/multimaterial GLBs.

6. **Preserve glTF axes.**
   The game treats glTF `Y` as up. The stalker and many wildlife rigs are
   authored as local `+Z` forward. Measure forward direction in the imported
   GLB; do not infer it from the filename or the artist's Blender camera.

7. **A site move changes the road and terrain.**
   `RoadNetwork` consumes `sites::LANDMARKS` while `Terrain::new` builds. Moving
   a site can create a new grade, water crossing, seam, or vegetation conflict.
   Always run the road-continuity and site-pad tests.

8. **Avoid close or coincident road segments.**
   Crossing routes with different endpoint heights makes the nearest sampled
   leg win abruptly. Prefer a separate turnout/junction before merging back.

9. **Keep placement deterministic.**
   Terrain, trees, patrols, and scattered content use fixed seeds and route
   candidates. Do not use runtime randomness in generation unless the result
   is intentionally per-run.

10. **Collision and visuals must share a pose.**
    Ground a model, generate pillars from the installed runtime GLB, and spawn
    both using the same translation, rotation, and scale.

11. **Do not put solid tilted objects through the pillar solver.**
    A vertical pillar approximation may still be appropriate for a small
    visual tilt, but large roll/pitch values need an alternative collider.

12. **Use roots and child relationships consistently.**
    Add `WorldRoot` to top-level world entities, or use `ChildOf` under a root,
    so exiting the Zone despawns everything. Use `DespawnOnExit` for state-local
    one-shots where appropriate.

13. **Do not use a boolean resource for a top-level game state.**
    Extend the existing Bevy `States`/`SubStates` design. Pause/resume must not
    recreate the Zone.

14. **Transform order matters.**
    If a system changes a parent/child pose, arrange it before
    `TransformSystems::Propagate`. If a system consumes another system's
    component change, use `.chain()` or explicit ordering.

15. **Asset watching is not full hot reload.**
    `bevy/file_watcher` reloads file assets. Procedural terrain, masks, generated
    scenery, synthesized audio, and Rust component changes still need a restart
    or rebuild. Code hotpatching is limited to existing system bodies.

16. **Respect the physical lighting setup.**
    The game camera uses HDR exposure `EV100 13.0` by day (eased toward 9.0 at
    night), an atmospheric sun at raw sunlight, a stylized moon, and no
    artificial ambient fill outdoors. A material that looks correct at default
    Bevy exposure may be washed out or black here; check emissive and interior
    lights at night too.

17. **Keep fog height-aware.**
    Use `ground_fog.rs` for the low layer; its pass needs the camera depth
    texture bound (`TEXTURE_BINDING`) and the fog field resource. Anything that
    hangs from the hangar roof must be a `RoofFixture` so it hides with the
    cutaway instead of cutting through the view. The custom terrain and birds
    intentionally opt out of automatic Bevy distance fog; terrain applies that
    same falloff only through `terrain.wesl`'s height mask, while birds skip it
    entirely. Keep skyline and flyer exceptions in those explicit shader paths.

18. **Be conservative with always-on work.**
    Terrain/scenery are batched and streamed for a reason. Avoid an entity per
    grass blade, rock, tree, or distant plant. Add a `VisibilityRange` and
    streaming owner when the object is not always local.

19. **Keep WASM in mind.**
    New game code should not use `std::thread` or `std::net`; gate unavoidable
    platform behavior. Never enable hotpatching, file watching, or dynamic
    linking by default in release/WASM builds.

20. **Ship GLB textures precompiled.**
    Runtime GLBs embed BC7/BC5 KTX2 textures with baked mips
    (`tools/compress_glb_textures.py`, last pipeline step). A PNG/JPEG GLB still
    loads, but it decodes on the loader, gets CPU mips on the main thread, and
    takes four times the VRAM. BC formats need desktop-class GPUs (WebGPU with
    `texture-compression-bc`). Normal-mapped GLBs also ship with baked tangents,
    or Bevy generates them at every load (5–6 s per 1M-vertex scan): run
    `~/Projects/agentic/agentic-tooling/media/glb-bake-tangents/glb_bake_tangents.py <glb>...`
    after a re-export (it works on the compressed file, KTX2 images untouched).

21. **Keep heavy per-tile work off the main thread, and cap it per frame.**
    Build streamed meshes in an async task (see `plants::PendingPlants`) and
    hand results over a few per frame; a burst of new meshes also costs a
    long `allocate_and_free_meshes` on the render thread, which writes every
    mesh extracted that frame whatever `RenderAssetBytesPerFrame` says: pace
    meshes in the main world, as `gt_stream`'s `upload.rs` does for scans. Bevy's own
    per-entity work (`calculate_bounds`, material specialization, the
    hierarchy observers that fire on every despawned child) made a whole
    tile's plants cost 100+ ms to spawn and 20+ ms to despawn, so spawn and
    despawn in budgets (`PLANTS_PER_FRAME`, `UNLOADS_PER_FRAME`). GLB meshes
    keep their CPU copy, so `calculate_bounds` rescans every vertex for each
    new entity: give mass-spawned meshes a precomputed `Aabb` with
    `NoAutoAabb` (`plants::PlantLook`).

22. **Stream around every `StreamAnchor`, not the player.**
    The stalker and (while zoomed in) the camera focus are anchors; scenery,
    ground LODs and cordon walls stream around each. Fog layers follow the
    `ViewFocus`. Add both markers' implications when adding a streamed system.

23. **Do not change a widely shared material every frame.**
    `Assets::get_mut` on a material marks it changed, and Bevy re-extracts and
    re-specializes every mesh drawn with it. On the plants' materials that cut
    the frame rate from about 26 FPS to 7. Write only on a real change, or put
    per-frame values in a shared `ShaderBuffer` (`gt_atmos`'s `bend_wind`) or the
    view globals.

24. **Stream UHD scans and keep large meshes out of shared slabs.**
    Bevy grows a shared vertex slab 1.5x at a time, holding the old and the new
    buffer while it copies; at the default 512 MiB cap that spike ran a 6 GB
    card out of memory ("general mesh slab ... is invalid", then OutOfMemory).
    `world::mesh_allocator_settings` caps shared slabs at 128 MiB and gives a
    mesh's vertex data, and separately its index data, its own buffer when that
    allocation is 4 MiB or more. Every site and landmark scan has 16-50 MiB of
    vertices and 7-22 MiB of indices, and the single-primitive tree and plant
    scans 45-52 and 21-23 MiB, so each is exactly sized, never copied by a
    growth and freed when it unloads; the sub-4 MiB town, road and prop meshes
    (and most parts of the multipart plant scans) stay batched. Load dense
    scans only through `GpuScans` (want, pin, prefill within the live budget)
    rather than outright. A freed buffer goes back to wgpu's allocator, which
    holds video memory in blocks and returns a block to the driver only
    once it is empty. With wgpu's default 256 MiB blocks `nvidia-smi` dropped
    by a whole block now and then but mostly stayed level (in a drive away
    from the hangar, eight scans, about 1 GB, left and it went from 5439 to
    5427 MiB), and ~1.2 GB of the 2060 sat reserved but unused, enough for the
    next block to run the GPU out of memory; `main` now asks for 32-128 MiB
    blocks (`MemoryHints::Manual`), which lets frees reach the driver more
    often. Not smaller: `MemoryUsage` (8-64 MiB, host blocks 4-32 MiB) saved
    another ~0.1 GB but made most runs crawl at ~620 ms a frame with the GPU
    idle, the paced uploads allocating and freeing host staging blocks. The driver's usage behaves the
    same. So `GpuScans::apply_reading` counts a
    dropped scan's bytes as scan memory, not the rest of the game's, until a
    reading shows them freed or reused by a later load, and sizes the budget
    by the most the rest of the game has used this run: a scan that leaves
    never shrinks the budget (it did, which emptied the GPU of scans one per
    second). Bytes still held after `StreamRules::free_wait_seconds` stop holding room for
    new scans, but never make another scan leave, which would free nothing
    either. Only a reading after a new scan lands can show it reused them, so
    a wanted scan short of other room may try that room, one at a time
    (`try_stuck_room`); a try that does not reuse it pauses the next for
    `StreamRules::free_wait_seconds`. Without it, one burst of evictions lost that room,
    and the UHD close-ups with it, for the rest of the run.

25. **Mind the shroud when adding meshes or materials.**
    `shroud::cull_shrouded` drops any entity with an `Aabb` that stands wholly
    on unsurveyed ground from the views' visible lists. The ground and the
    water stay drawn (`shroud::Shroudable`'s exemptions): the fog pass finds
    unsurveyed ground through their depth and draws the smoke over it, so no
    material needs shroud code of its own. A new ground-like material belongs
    in those exemptions; `NoFrustumCulling` entities are never culled.

26. **Read a render-only mesh before it reaches the GPU.**
    A mesh marked `RenderAssetUsages::RENDER_WORLD` only has its vertex data
    moved out of the main world by render extract instead of cloned. After
    that, `Mesh::attributes()` (and `RenderMesh::byte_len`, which calls it)
    panics on the emptied mesh. UHD scans load `MAIN_WORLD` and turn render-only
    a few parts a frame (`gt_stream`'s `upload.rs`), so measure them on load
    (`gt_stream`'s `measure_models`) and check `Mesh::try_attributes()`
    first (`model_bytes`, its `residency.rs`). A part is sent whole: keep scan
    primitives under 8 MB (`tools/split_scan_meshes.py`).

27. **A scan's images are its materials' five core PBR maps.**
    `streaming::material_images` tracks base color, emissive,
    metallic-roughness, normal and occlusion, all this build reads. Enabling a
    `bevy/pbr_*_textures` feature (specular, clearcoat, anisotropy,
    transmission...) would bind images it does not track: they would go
    unmeasured, and the residency check would not wait for them.

28. **Look up the player's view by `PlayerCamera`, never `Camera3d`.**
    The Golden Sphere's probe adds six more `Camera3d`s (`ProbeFace`), inactive
    except while someone is near the Sphere. A system that took every
    `Camera3d` would work around the probe's cameras too, or lose its
    `single()`: `stream_wall_view` would draw the wall around them, and
    `pose_wildlife` would pose every creature instead of skipping the far
    ones. Both now filter `PlayerCamera`. The probe's cameras see render layer 0
    only; the Sphere sits alone on `SPHERE_LAYER` (1), which the player's
    camera sees, and casts no shadow: a medium-model twin on
    `SPHERE_SHADOW_LAYER` (2), seen by the Sun alone, casts it. A camera sees the Sphere only if its
    `RenderLayers` include 1; the default (layer 0) does not. Each active
    camera is a full view with its own light clustering and shadow cascades
    (the probe renders one face a frame: six a frame cost a 2060 25 FPS), so
    add cameras sparingly and wake them only when something can show in them.

29. **Scale effects to the GPU through `GpuTier`, not the live VRAM budget.**
    `GpuTier` is decided once at `PreStartup` from the card's size and its
    hardware ray tracing (capped by `--vram`, forced by `--gpu-tier`) and does not change in a session. The
    live budget falls whenever another program holds VRAM and would flip an
    effect between tiers. Read the tier through `Option<Res<GpuTier>>` and fall
    back to `TierLevel::default()`; build anything sized by it (the pool's
    grid, the probe's faces) at entering the Zone, after `settle_gpu_tier`.
    What may change mid-run goes through the GPU governor instead
    (`render/governor.rs`, on `gt_gpu`): a knob there must change without compiling a
    pipeline or reallocating more than one texture (the shadow cascades and
    map size do; filtering, MSAA or HDR would recompile every material), and
    is judged by GPU time against the frame budget, never by utilization,
    which vsync caps.

## Where new things go

The recipes below say where each piece of a new thing lives, and why it lives
there. Two rules decide most of it:

- **The owning plugin keeps the logic.** A thing's components, spawn and
  systems live in the module of the plugin that owns it (the Module map
  above), never in a shared registry. Other systems learn about it
  through components (`Collider`, `Describe`, `StreamAnchor`, `Crusher`) and
  messages (`Died`, `GunSound`, `CreatureSound`).
- **Shared tables keep the data.** Asset paths go in `src/assets/mod.rs`,
  player-facing text in `src/ui/text.rs`, generated collision in
  `src/world/pillars/`, measured numbers and behaviour in
  `doc/world-reference.md`. Source models stay in the assets workspace
  (`~/Projects/agentic/archive/RoadSide-Picnic`); only runtime files go in
  `assets/`.

## How to add a static site model

Use this path for factories, railway scenes, landmarks, and other fixed props
placed on the Harmont map.

1. Inspect the GLB from its JSON: one primitive (`load_single_primitive`
   takes mesh 0, primitive 0, material 0), Y-up bounds, forward axis, material
   and image slots. Keep the UHD scan's geometry and texture as supplied.
2. Compress its textures last with `tools/compress_glb_textures.py` into
   `assets/models/<landmarks|sites>/uhd/`.
3. Build its far stand-in in `low/` from the JPEG source: glTF Transform
   `simplify --ratio 0.02 --error 0.002`, `resize --width 1024 --height 1024`,
   then compress. Do not ground or recenter either file: both must share the
   scan's model space.
4. Measure collision, and for a diorama with its own ground the relief:

   ```bash
   python3 tools/sample_landmark_ground.py <scan>.glb \
     src/world/pillars/uhd_<name>.rs --cell C \
     [--relief src/world/pillars/uhd_<name>_ground.rs --opening O --scale S]
   ```

   Use a cell of about 1.5 m in model units (`1.5 / scale`, within 0.008-0.03).
   For a building, read the floor datum from its lowest walkable level (the
   printed `Y1%` is a first guess; a stray low part can sit below it).
5. Add a `model!` row to `MODELS` (UHD/low file, scale, `Ground`, half extents,
   top, front axis, collider slice) and a `Landmark` with its road junction to
   `LANDMARKS`, plus its hover copy at the same index in `ui::text::SITE_COPY`.
   That is all the UHD scan needs: `sites::uhd_files` lists every landmark's
   model, so the RAM fill reads it, and `stream_full_sites` wants it from
   `GpuScans`, which loads it through `assets::uhd`. Never load a streamed UHD
   scan with the `AssetServer` directly (only the always-shown ones, such as
   the stalker and the checkpoints, are preloaded); a streamed UHD file owned
   by another module goes in that module's `uhd_files()`, which
   `world::uhd_files` collects.
6. Run the site, road, scenery and wildlife tests. Inspect the placement in a
   release build from multiple angles, near (full scan) and far (stand-in).

If the new model is not a site, put its ownership in the nearest plugin rather
than stretching `sites.rs` into a universal object registry.

## How to add a new hangar prop

1. Put the prepared GLB under `assets/models/base/props/`.
2. Add its path to `src/assets/mod.rs` and the global preload list.
3. Add a `Prop` descriptor in `src/world/base/props.rs`.
4. Measure coordinates in the hangar frame:
   - translation relative to `BASE`,
   - yaw,
   - uniform scale,
   - collision pillars.
5. If it needs a light, reuse the prop's `spotlight` pattern.
6. Extend or add a route-clearance test (`props::colliders()` feeds it). The north door and diagonal armored
   vehicle route are both invariants.

A printed notice can instead use a baked image on a wall-backed mesh. The
anomaly poster's source and rebake command are in `ui/text.rs`; keep its image
preloaded and verify that the wall and approach stay clear.

## How to add an artifact or exhibit

1. Keep the full source GLB in the workspace's `models/artifacts/` without
   simplifying its geometry or resizing its texture maps. Ship it as the
   `medium/` model when it is light enough; a dense 4K scan goes to
   `assets/models/artifacts/uhd/` (`gltf-transform tangents --vertex-layout
   separate`, `tools/compress_glb_textures.py`, then
   `tools/split_scan_meshes.py`) and its path to `assets::ARTIFACT_SCANS`.
2. Add an `ArtifactModel` descriptor in `world/base/artifacts.rs`:
   - display name,
   - `scan`: its `ARTIFACT_SCANS` path, or `None` when the `medium/` model is
     the full source,
   - scale,
   - spin/bob/tilt,
   - spotlight palette.
3. Let the showcase assign a pedestal from `TABLE_Z`; do not position the
   artifact directly in world space unless it is outside the hangar display.
4. Ground centered-on-origin sources with
   `python3 tools/ground_full_asset.py <source.glb> <runtime.glb>`. Copy
   already-grounded dense PBR scans without changing their materials.
5. For a dense scan, create a 1536 px preview under `artifacts/medium/`, add
   it at the matching index in `assets::ARTIFACT_PREVIEWS`, and let the
   showcase stream the scan within 8 m through `GpuScans`. Never substitute
   the preview for the near-view artifact.
6. Keep the model's grounded origin at the tabletop and let `ArtifactIdle`
   animate from a stable `rest` transform.
7. To let it lie in the Zone, add its `ArtifactKind` (same index as
   `ARTIFACT_PREVIEWS`) with its tier, scan, size and tint in
   `zone/artifacts.rs`, add it to the broods of the anomalies that make it, and
   re-run `bake_artifacts` (append-only: existing rows are save IDs). Spawning,
   the 4K swap, pickup, the HUD line and the save follow from the table.
   Other loot reuses `zone/collect.rs`: a new `Hoard` (its save word), a
   baked table whose rows are IDs, and `Collectible { hoard, id }` on what is
   spawned.

## How to add a creature or mutant

1. Add the optimized, grounded GLB and canonical asset path.
2. Add the species to `wildlife::Kind::ALL` and its model/scale/yaw tuple.
3. For an unrigged scan, add measured foot/head/wing bones to `wildlife/rig.rs`.
   For an authored skin, spawn its scene and bind its own clip instead of
   overwriting its joint indices and weights with `Rig::build`.
4. Confirm the source's +Z-forward orientation and scale in `Kind::model`.
5. Add routes to normal wildlife, `mutants::routes`, or `flight_routes` (or,
   for a machine, add it to `machines::MODELS`: it marches instead).
6. For a mutant, select exactly one temperament:
   - `Neutral`,
   - `Curious`,
   - `Aggressive { notice, reach, sprint }`.
7. Keep AI decisions separate from rig/visual posing:
   - activity state changes in `mutants.rs`,
   - movement and gait in `movement.rs`,
   - bone transforms in `rig.rs`,
   - sound events in `mutants.rs`/`sound.rs`.
8. Add pure route checks and a focused encounter test. Do not use runtime
   randomness to make a test pass.

## How to add a terrain feature or road

1. Define the feature in the owning world module, not in the renderer.
2. Add the analytical height/hydrology/mask contribution in
   `terrain.rs`/`hydrology.rs`.
3. If it is a road, add route legs and any site junctions in `roads.rs`.
4. Update vegetation rejection and any material/shader weight.
5. Test the route with three lanes, including:
   - every connected leg,
   - maximum grade,
   - water depth,
   - site entrance,
   - route mask pixels.
6. Test terrain/chunk stitching and a release view at a tile boundary. A road
   that only works at analytic height samples can still crack visually at LOD
   edges.

## How to add a shader or material feature

The game's two surface materials (the terrain's `GroundLayers` and the hangar
shell's `Cutaway`) share `gt_surface`'s library, `gt_surface::plugin::{noise,filter,layers,wet}`
(`import gt_surface::plugin::filter::{band};`), and its key: their `detail`
(`gt_surface::SurfaceDetail`) is `#[bind_group_data(gt_surface::SurfaceKey)]`, so `specialize`
defines `SURFACE_PROCEDURAL` and `SURFACE_UNFILTERED` and a change of detail
specializes them again (`world/surface_sync.rs`). Put procedural code in
whole functions chosen at module level by `@if(SURFACE_PROCEDURAL) fn ...
@else fn ...` (a statement-level `@if` block is flattened and its `let`s
collide; the one exception is the block at the end of a fragment that picks the output,
`@if(PREPASS_PIPELINE) { ... } @else { ... }`, which declares nothing), take derivatives at the top of the fragment. A new library function is
added in the template, with the crate's `tests/library.wesl`, so its offline test
type-checks it; bump the pin to get it.
The weather's water reaches the terrain and the hangar shell as the
`surface_weather` uniform (`world/surface_sync.rs`; the shell's floor takes the
rain blown in at the door, its walls the rain on their outer faces, its apron the
rain on the concrete). A material
whose maps depend on the detail swaps them in its `set_detail` (`Cutaway`: the
floor's three plate bindings hold the baked `steel_plate` set or today's swatch,
`assets::hangar_floor_maps`; the wall bindings 110-115 load `painted_steel` and
the shell grime the first time a procedural detail asks), which the sync calls,
and `preload_game_assets` loads the procedural ones for a procedural start. The
shell's `floor_surface` and `wall_surface` (`cutaway.wesl`) are the model: a whole
classic function and a whole procedural one, and a classic and a procedural
`fragment` (the golden trace pins the classic text). The procedural one takes
every derivative first and runs a layer only where its weight is above zero, so
a layer takes none, reads maps with `textureSampleGrad` and turns a derivative
of a computed value into a read one pixel along. The apron is a third layer on
the floor: `deck_surface` lays the baked `concrete` set (`apron_concrete`) over
the plates past the door and skips the plates where it covers them whole
(classic's `apron_over` returns the deck untouched). The shell holds the set's three maps (bindings 130-133) only
in a procedural detail (`Cutaway::set_detail`, `preload_concrete`); a classic
shell binds the fallback image.

A model that ships as one atlas on a plain `StandardMaterial` (the cordon's box,
the site scans, the abandoned vehicles and the wrecks) gets its procedural look through a weathered
paint instead (`world/weathering.rs`): an extension of `StandardMaterial` that
implements `Weathering`, a shader that starts from `pbr_input_from_standard_material`
(the model's own colour, normal map, vertex colour and parallax stay) and imports
`package::shaders::weathering::common` (world-projected sets that only modulate
luminance, the footprint, `facing_wet`, `rain_streaks`, `foot_grime`,
`instance_seed`; `rain_streaks` and `biplanar_fbm` lay their noise on the world's own coordinates, never on one built from the pixel's normal: its lever is the position's size times the normal's turn), and a `Weatherable` tag on the meshes it draws. Spawn the mesh with
its `StandardMaterial`, the tag and `PlainPaint` (`weatherable(family, &paint)`); the
shared systems swap it to the family's material while the detail is procedural
and restore the plain paint in classic, so classic is today's pixels by construction
and costs nothing. Register the family with a `MaterialPlugin`, `add_family::<E>` and
`sync_weathering_weather::<E>` in `WeatheringPlugin` (and preload the sets it binds with the tier's
sampler, in `preload_game_assets`'s procedural list; tag the meshes where they spawn: `LookKit::draw` for dressing,
an observer on `WorldInstanceReady` for a scene, `tag_hull_meshes`), and add its variants to
`WEATHERING` in `tests/terrain_shader.rs` (never to the stock `MATERIALS`, whose
fixture is not edited). A family whose meshes differ by data (the buildings: which wall
set, where the floor lies) carries it in its tag (`Weatherable::Masonry(SiteLook)`) and
implements `Weathering::drawn_for`, and a scene's meshes are tagged and drawn from the
scene's `WorldInstanceReady` by the family's own observer (`weather_scan`), so a
streamed scan is never shown plain first. Take derivatives of the world position only, at the top; never
`dpdx` a computed value.

A look that belongs to one instance, not to a paint (a wreck's scorch or jelly), is a lane of
the family's material and a material per instance: the shared swap is not used (no
`Weatherable` tag, which would hand the mesh to the per-paint cache); the instance's
root carries a component with the lane (`WreckLook`, set from the
`WorldInstanceReady` observer that already knows the instance's state), one system
(`weather_wrecks`) draws its meshes through materials of its own and gives the plain paint back
in classic, and the meshes hold the only handles, so the instance going frees them. Its shader
module takes and returns the surface's fields by value (`wreck.wesl`), so the family's own
struct stays the family's.

The surface maps are baked, not photographed. `gt_surface::bake` (run by the ignored
test `bake_surface_maps` in `src/surface/mod.rs`, like the world dumps) writes each set as float
`.npy` arrays; `tools/encode_surface_maps.py` turns them into three KTX2 maps
a set (`<set>_albedo` sRGB, `<set>_normal` tangent normal, `<set>_surface`: R
AO, G roughness, B height, A the set's own channel; 2048 squared, full mip
chain, BC7; a `Recipe`'s `size`, 1024 for the mud) in `assets/textures/surface/`
(Git LFS). Ten sets so far: seven stock (the crate's `RECIPES`) and three of Roadside's own
(`src/surface/sets.rs`, `sets::ROADSIDE`, baked after the stock ones; nothing reads
them yet). The hangar floor reads `steel_plate`, the hangar
walls `painted_steel`, the hangar apron `concrete` (the helipad's maps are baked
from it, `tools/bake_helipad.py`) and the terrain `soil`, `grass`, `mud` and
`asphalt` (the crack decal keeps today's file):

| Set | Tile | Texel | A holds |
|---|---|---|---|
| `steel_plate` (hangar floor) | 3 m | 1.46 mm | the raised tread |
| `painted_steel` (hangar walls) | 2 m | 0.98 mm | the chip field |
| `concrete` (apron, helipad) | 4 m | 1.95 mm | the crack depth |
| `soil` (open ground, in place of `earth_*`) | 3 m | 1.46 mm | the stone share |
| `grass` (open ground, in place of `grass_*`) | 3 m | 1.46 mm | the moss |
| `mud` (the balds) | 3 m, 1024 px | 2.9 mm | the troughs' water film |
| `asphalt` (roads, streets, plaza) | 2 m | 0.98 mm | the polished aggregate tops |
| `plaster` (Roadside's; rendered walls) | 2 m | 0.98 mm | the crazing cracks (the top ranks, A above about 0.99), the mottle under them, spread evenly |
| `bitumen` (Roadside's; the scans' roofs) | 2 m, 1024 px | 1.95 mm | the blisters and splits |
| `rust` (Roadside's; vehicle metal) | 1.5 m | 0.73 mm | the flake field, spread evenly |

The three of Roadside's are courseless micro-detail made only of the crate's public `patterns` and
`torus` functions (`stones` for grains, flakes, pits and blisters: `Sample::worley` is private),
for a shader to modulate the model's own brightness by: a set's `albedo` is the mean the bake
normalises to, not a colour to be seen. Their golden trace is its own fixture,
`tests/fixtures/surface_bake_trace_roadside.csv` (`surface_bake_trace_roadside_matches_the_fixture`,
recorded at integration, after the bake), so the stock one stays byte for byte.

The terrain takes its six grass and earth maps by detail: `assets::ground_maps`
names the swatches in classic and the baked sets otherwise, `GroundLayers::draw_ground_at`
loads them and sets the detail (the same bindings 100-106 either way; classic
loads none of the new maps, procedural preloads them), and `sync_surface_detail`
calls `GroundLayers::set_detail` when the detail changes, which loads every map
that follows the detail (`DetailMaps`: grass, earth, the asphalt, and the mud in
bindings 126-128, none in classic) and loads nothing when procedural and
unfiltered switch. `terrain.wesl`'s `ground_scale()` (a
whole-function pair) gives the tiles, the warp (at most 1.3 m procedural: more
folds the maps) and the parallax slide (none procedural) for the variant, and `ground_gradient` has a procedural variant that flips the normal's
y (the baked sets are y up the texture, the swatches' normals are read as they
are). Mean albedo, G's scale and B's mean of a ground set are today's swatch's,
so the ground's tone, gloss and patches do not jump.

```bash
SURFACE_BAKE_DIR=$PWD/target/surface-bake cargo test --profile playtest bake_surface_maps -- --ignored --nocapture
python3 tools/encode_surface_maps.py target/surface-bake assets/textures/surface --sources <png dir>
```

A new set is one `Recipe`: the crate's stock `RECIPES`, or a `Recipe` of Roadside's
own passed to `write_set` in `bake_surface_maps`; the bake is deterministic (one seed)
and its tiles are seamless (tested in the crate).

1. Keep runtime image paths in `src/assets/mod.rs`.
2. Load file shaders through `AssetServer`.
3. Put world-space shader masks on the material resource, not in an entity
   transform that can drift with chunk origin.
4. Preserve sRGB for albedo and linear data for normal/AO/roughness/height maps.
5. Add an asset-preparation tool or script if texture channels are packed.
6. Rebuild/generate mipmaps where the renderer expects sampled data; file
   textures inside GLBs get them from `tools/compress_glb_textures.py`.
7. Validate in release mode; `cargo check` cannot compile a WESL shader at
   runtime or prove a texture channel is correct.
8. A vertex shader that moves geometry (the ferrofluid's spikes) must also be
   the material's `prepass_vertex_shader`, or the shadow pass draws the
   unmoved surface. In the shadow pass `view` is the light's, so a fade by
   distance (the ferrofluid's, by pixel size) is skipped there and shadows keep
   every spike. Where a camera runs a motion-vector prepass (none does today;
   one with a depth prepass must have `MotionVectorPrepass` too), also write
   `previous_world_position` from last frame's inputs
   (`get_previous_world_from_local` and last frame's uniforms, as the ferrofluid
   and `plant_wind.wesl` do) under `@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)`
   (the forward pass defines `MOTION_VECTOR_PREPASS` too), or the upscaler smears
   the moving surface.

## How to add a key

A key the player may rebind is an action: add a `GameAction` variant and one row of `TABLE` in `player/controls.rs`
(group, file name, label from `ui/text.rs`, today's key; a default may not be a key reserved for that action). Use `row` for
mode-specific movement and `concurrent` for actions that must not share a key with either mode. The latter
adds both movement groups as conflict scopes with `also_conflicts_with`, without changing its screen heading.
A swap is refused if more than one conflicting holder exists or the exchanged key is invalid. Then read it in the system with `Res<Actions<GameAction>>` (`just_pressed`, `pressed`). A system that
takes the press from the ones after it calls `actions.consume(..)` (it takes `ResMut`) in place of
`ButtonInput::clear_just_pressed`, and a key another reader takes raw (the digits) hides its press from the actions
bound to it with `controls::consume_key`. The actions are read in `PreUpdate` after `InputCapture`, so a note or a
cut scene that takes the keyboard hides the keys from them too. The cut scene
keeps the current Mute binding, after `SettingsSystems::Apply`. A cut scene entering after `PreUpdate`
resets the cached actions as well in `begin_cutscene`, before gameplay reads them. A system that reads a `KeyboardInput` event orders
itself `.after(SettingsSystems::Actions)`. A headless test app that runs a system reading actions adds
`controls::test_actions()`. Fixed keyboard and pointer controls must be reserved in `controls.rs`. The map and rescue menu own the digits;
`reserve_except` lets only forward roll use 2 and only back roll use 3.
Name it in `controls_hint` (`ui/text.rs`), which still spells the default keys.

## How to add gameplay events

Use Bevy messages for one-shot communication, matching the existing patterns:

- `Died { who, cause, at }`: sent by anomalies (`zone/anomalies.rs`, at once
  with `Cause::Anomaly { kind, index }`, or when a cobweb's `HeartFailure` runs
  out with `Cause::HeartFailure { index }`), mutant attacks (`Cause::Mutant`)
  and the Perimeter guns (`Cause::Gun`), with where the body was; read by the
  death splash (`ui/death.rs`), which stops the Zone (`InGamePhase::Dead`),
  waits out the death motion's beat and names who died or what took the
  stalker; and by `start_dying` (`player/death.rs`), which starts the motion. The cobweb's index is for the game's books only: the splash
  never shows it. The victim is the `Mortal` body's `Who`: a new body the Zone
  may kill gets `Mortal(Who)` and a `Stride` (its gait, for the rules that spare
  a body lying low or standing still), a `Who` variant and a title in
  `ui/text.rs`; the anomalies (`Companions`) and the guns
  (`scan::companion_target`) then judge it with no change.
- `DeathOutcome { who, cause, at, anomaly_index, position, yaw, pose }`
  (`player/death.rs`): a death once its motion has played to its beat, written
  once per death (by `report_deaths`; a death a respawn cuts short before its
  beat is undone and sends none), scripted ones included; the remains are made from it. `position` is where the hips
  rest, `pose` the `DeathMotion`.
- `AnomalyDischarged { index, kind, at }` (`zone/anomalies.rs`): an anomaly
  went off on something — a body or the galosh it took (`trigger_anomalies`),
  a nut a bald slammed (`fly_nuts`), a bolt striking (`cycle_anomalies`, one per
  pole). A cobweb's touch writes none. For wildlife and sound to react to.
- `Collected { hoard, id, at }` (`zone/collect.rs`): the stalker took a
  collectible (`collect_on_foot`); the HUD's "Taken" line reads it.
  `Claimed` (resource) is the saved set; `count_artifacts` and `hide_claimed`
  follow its changes, so a load in place needs no message.
- `PickupRefused { item, reason }` (`zone/collect.rs`): a collectible in reach
  did not fit what the stalker carries (`Inventory::check`: no room, hands
  full, too heavy alone); `show_taken_notice` says why. `Inventory` follows
  `Claimed`: set by a take, by a load, emptied by `drop_on_death` (`Died` for
  the stalker). A big thing needs a `Helper` (Kirill, Tender) or the galosh
  within 4 m. R's `carry_props` (`zone/carry.rs`) writes the same two
  messages for a dressing prop (`Hoard::Prop`, never claimed); a prop put
  down joins `PlacedProps` (resource, saved). `world/dressing/moved.rs`
  reconciles changed marks and reseats every mark on `SaveRestored`. R throws
  a cairn stone to the aim marker when it is more than 1 m away. A dry J
  stone throw uses the same placed-prop arc (`StoneThrown`,
  `moved::launch_thrown_stones`, `zone/thrown.rs` `Flight`).
- Ask where the anomalies reach through `zone::field`: `AnomalyField` (a
  `SystemParam`: `edge_distance`, `within`, `near`) over every anomaly, found
  or not, or the pure `footprint_offset` / `footprint_edge` that `effect`
  itself judges by. Do not write another distance check. Each anomaly's
  shape is its own `Footprint` (`zone/footprint.rs`: `anomaly.footprint()`,
  `edge`, `extent`, `outline`), baked per row; never read a kind's
  `radius()` for an anomaly that stands in the Zone.
- `Respawn`: sent by the death splash when it ends, by `apply_load` (a save
  loaded in place) and by Chapter 4 after Red's last words, read by `PlayerPlugin` (and by the guns, to clear
  `Trespasser`, the rescue helicopter, to let go, Chapter 1, to start over from
  the yard). A new reader must run in Update: a load writes it in
  `StateTransition`, before Update, and restores the save in PostUpdate.
- `LoadSave(Progress)`: load a save in place (`ui/saves.rs`; a death on Chapter
  4's walk sends it with the newest save, `ui/death.rs`). `SaveTo(Slot)`: write
  a slot.
- `SaveRestored`: written by `restore_progress` once a save is back. Dressing
  reads it in the same PostUpdate to settle the saved marks and cancel their
  flights. Other readers run on the next frame where a load must differ from a death's respawn: the rescue
  helicopter drops its whole errand (a death lets a car on the cable come
  home), Chapter 1 berths its galosh when the save's chapter is not done
  (a respawn leaves a finished chapter alone), and Chapter 4 ends its walk
  (`end_on_restore`) and sets Arthur at the door again (`keep_arthur`).
- A story stage is not a message: `Chapter` is a resource that systems read,
  and `enter_stage` acts once on each change. Add a stage to `Stage`, its rule
  to `next_stage` (with a test), and its objective and line to `ui/text.rs`.
  Chapter 4's `Walk` and `Leg` are the same pattern (`next_leg`, `enter_leg`);
  `LegBegan` is the one message, read by `cue_leg_scene` to play a leg's scene.
- `CreatureSound`: written by movement/AI, read by the audio plugin.
- `GunSound`: written when a Perimeter gun starts a burst, read by the audio plugin.
- `TreeBreak`: read by tree-fall systems.
- `ScanTraffic` (`gt_stream`'s `StreamTraffic`): written by `admit_models` and `note_resident_models` as UHD
  scans start loading, leave the GPU or land on it; read by `fill_frame_columns`
  (`src/frame_trace.rs`) for the `--trace-frames` CSV.

Rules:

- a component owns persistent state,
- a message is an event, not storage,
- a resource owns shared state/configuration,
- player-facing text belongs in `ui/text.rs`,
- state transitions belong in the existing `States`/`SubStates`.

## How to add a bush or weed species

Plants are imported models with three tiers, no collider and no hover text.
A new look for an existing habitat is one table row; a new habitat or
behaviour is a new `Kind`. (Trees are different: see the end.)

| What | Where | Why |
|---|---|---|
| Source scan | workspace `models/{bushes,weeds}/{medium,uhd}/` | pipeline input, never shipped |
| Full scan | `assets/models/plants/uhd/<name>.glb` | shown for the plant nearest the stalker within 8 m (`FULL_RANGE`); multipart allowed; streamed through `GpuScans`, so it costs VRAM only near the stalker |
| Near model | `assets/models/plants/medium/<name>.glb` | drawn within 30 m; one primitive (`load_single_primitive`), KTX2 textures; its material also paints the far mesh |
| Far mesh | `assets/models/plants/low/<name>.glb` | drawn 30-66 m; texture-free, 600-2,182 triangles budgeted from its in-game size (`tools/build_far_plant_lods.py`), so thousands of plants stay cheap |
| `plant!("<name>")` row | its kind's table in `src/assets/mod.rs` (`DRY_WEEDS`, `GLOWWEEDS`, `DAMP_WEEDS`, `SHRUBS`, `THORNBUSHES`; fix the array length) | the macro builds the three paths, and preload, the RAM fill and scan streaming iterate these tables, so no other file lists them; `plant!("<name>", None)` ships no scan |
| New kind (only if needed) | `src/world/plants.rs`: `Kind` and `Kind::ALL`, `size_and_roots`, `models`, `patch`, plus its weight in `grow_plant_layer` and in the shelterbelt weights | habitat rules (wetness, water depth, glow) are per kind |
| Plaque removal or glow | a branch on the file stem in `tools/prepare_plant_asset.py` | the bake fixes the asset once instead of the game at every load |
| Nothing for wind, trampling or collision | - | `PlantWind` bends every plant by its height above the root, `trample_plants` takes every `Plant`, plants never collide |

Build the tiers in this order:

1. glTF Transform `simplify`, `resize` and `tangents --vertex-layout separate`
   for `medium/` and `uhd/`.
2. `python3 tools/prepare_plant_asset.py in.glb out.glb` on each. It moves the
   root to y = 0, which the wind shader needs, and repairs zero tangents.
3. `python3 tools/compress_glb_textures.py` on `medium/` and `uhd/`, their last
   step (the far-mesh builder strips the KTX2 images Blender cannot read).
4. The far mesh, from the near model: `python3 tools/build_far_plant_lods.py <name>`
   (all species without a name; `--dry-run` prints the budgets). It reads the
   species' largest scale from `size_and_roots`/`THICKET_BUSH` and its table in
   `src/assets/mod.rs`, budgets 600 triangles or 1 per 8 px of its mean
   projected box at `NEAR` on a 1280x720 view, whichever is more (a multiple of the
   pixel rate for the species in `DENSER`, whose outline collapse erodes
   fastest: the shrub and the thornbush; add a species there only if its
   silhouette IoU against the near model rises), and runs
   `tools/build_far_lod.py` in headless Blender (`$BLENDER`), then
   `compress_glb_textures.py` (a no-op on these image-free meshes). Rerun it
   after changing a kind's size or a near model.

Adding a model to an existing kind reshuffles which variant every plant of
that kind shows (`PlantSite::new` picks by `hash * count`). A UHD plant scan is
70-110 MB on disk and about 1.65 times that on the GPU. Only the 3 nearest
species ask for theirs (`SCAN_SPECIES`), and each first upload is one long
frame (see Frame lifecycle above), so keep the species mix near busy spots
small.

Check with `cargo test world::plants`:

- `every_plant_model_ships_all_three_tiers`;
- `patches_respect_habitats_and_clearances`: at least 12 plants of each kind
  over six tiles;
- `denser_shelterbelt_keeps_a_clear_yard_and_favors_the_rear`: at least 45 of
  each kind in the belt;

and `cargo test world::tests::uhd_files` (each scan listed once, trees first).

Then update the species lists under Plants in `doc/world-reference.md`.

**A tree instead** goes in `src/world/canopy.rs` (`Species` and `MODELS`, with
named path constants in `src/assets/mod.rs`: its crown card in `trees/low/`, its
middle tier in `trees/medium/` and its scan in `trees/uhd/`, all in one frame).
Trees have trunk `Pillar`s and a
`Weight`, so they block, crush and fall (`tree_fall.rs`). Their close scans are
pinned, and they grow only in landmark groves and the dense woods. Follow the
Scenery section of `doc/world-reference.md`.

## How to add a gun

The only guns are the 12 Perimeter guns (`TurretPlugin`); nobody else carries
a weapon. A new Perimeter gun type plugs into `turrets/`. A gun anywhere else
reuses their message and damage contracts.

| What | Where | Why |
|---|---|---|
| Model, near and far | `assets/models/props/{medium,low}/`, path constants beside `GATLING_TURRET` in `src/assets/mod.rs`, preloaded with the vehicle scenes | the far model keeps 700 m views cheap |
| Named nodes `Base`, `Head`, `Barrels`, `Muzzle` | in the GLB | `attach_turret_parts` finds them by name: the head yaws about Y, the barrels spin about Z, tracers leave the muzzle; no bone math |
| `Gun` variant and its `models()` | `src/world/turrets.rs` | one enum for every type keeps placement and stats exhaustive |
| Ballistics: traverse, rounds per second, speed, spread, barrel spin, tracer size | the per-gun stats in `src/world/turrets/fire.rs` | balance changes touch one table |
| Placement | `stations()` in `turrets.rs` (`GUNS`, alternating types, stepping clear of the Institute gate) | positions derive from the wall and the gate, so the guns follow if either moves |
| Collider | `PILLARS` in `turrets.rs` (hand-measured) | the gun blocks walkers on the wall |
| Who it sees and locks onto | `src/world/turrets/scan.rs` (`creature_target`, `stalker_target`, `companion_target`, `Trespasser`); never anyone with an `InstitutePass` (`world/cordon.rs`) | detection is the laser's swept ground track, not a raycast, so fog and the sweep decide it |
| Hits | `fire.rs` writes `Died { who, cause: Cause::Gun, at }` for the stalker or Arthur and inserts `Downed::shot` on a creature (`wildlife/downed.rs`) | death and the fall stay with their owners |
| Sound | a clip per `Gun` in `src/audio/guns.rs`, played from `GunSound` | audio stays in `GameAudioPlugin`, and mute works for free |
| Hover text | `Place::Turret` and `TURRET` in `src/ui/text.rs` | localization |
| Pause | every turret system `run_if(in_state(InGamePhase::Running))` | pausing freezes the guns |

**A gun elsewhere** (a guard's rifle, a vehicle mount, a stalker weapon) goes
in its owner's plugin: guards in `world/guards.rs`, a stalker weapon in a new
`player/` module with its input next to `move_player`. Reuse the turrets'
pieces rather than copying them:

- write `Died` or insert `Downed` for hits;
- send `GunSound` for the shots;
- draw tracers from the shared pool (`TRACERS`: 64 in all, and a shot with no
  idle tracer is dropped, so raise it if a new gun fires often).

Check with `cargo test world::turrets` and `cargo test wildlife::downed`.
Update Perimeter guns in `doc/world-reference.md`.

## How to add a character type

Characters are rigged GLBs that share one clip set. Pick the case first:

- **An NPC** (guard, townsperson, scientist) is its own entity with its own
  marker. Copy the nearest of `world/guards.rs` (fixed posts and beats) or
  `world/townsfolk.rs` (roles walking routes: a `WalkRoute` and a `Body` on `gt_npc`, the pauses and the kerb the game's).
- **A companion** that the anomalies and the guns may kill (Arthur) is an NPC
  with `Mortal(Who)` and a `Stride`, not a second `Player`; Chapter 4's
  (`story/expedition/arthur.rs`) follows the stalker's recorded footstep trail
  (`Trail`) instead of pathfinding, so a line safe for Red is safe for him.
  A companion who goes in on Institute business also takes `InstitutePass`
  (Chapter 1's crew, `story/crew.rs`), and the guns leave them alone.
- **A playable type** is not a second `Player`. Well over a dozen systems take
  `Query<…, With<Player>>::single()`: the camera, orders, save, trespass and
  the vehicle. The save also holds one stalker position. Vary the one stalker
  instead.

| What | Where | Why |
|---|---|---|
| Rigged model | `tools/rig_stalker.py` (its header has the exact command per source: Tripo raw, T-pose, A-pose (`--a-pose`, arms fitted from the front silhouette by `tools/fit_held_out_arms.py`), `--armature`, `--weights-from`, player-only `--player-locomotion`), then `compress_glb_textures.py` | every rig keeps the five base names; the player-only option improves Walk/Run/Jump and adds CrouchIdle/CrouchWalk/JumpFall/JumpLand/Roll/RollBack/RollLeft/RollRight/Pickup without changing shared rigs. `--tavern` adds seven named actions and `--drape` puts seated cloth on the legs |
| Clip contract | `required_clip_names` in `src/player/animation.rs`; `IDLE_CLIP`/`WALK_CLIP` in `guards.rs` and `townsfolk.rs` | the player and tavern resolve names; guards, townsfolk and crew still use indices 1 and 4, so preserve those rigs' clip order |
| NPC model paths | `GUARDS` or `TOWNSFOLK`/`TOWNSFOLK_FAR` in `src/assets/mod.rs` (the far tier shares the near clips) | preload and the far swap iterate these tables |
| NPC role or post | `Role` and `WALKERS` in `townsfolk.rs`, or the posts and sentries in `guards.rs` | one table per population keeps placement deterministic |
| NPC marker | `#[derive(Component)] #[require(Unclimbable)]`, a `Collider` with a thin body pillar, a `Describe` | walkers can't climb people, and a person blocks without a generated pillar file |
| A rig that copies another's `AnimationPlayer` | mark the source seen in `gt_anim::SeenRigs` (`mark_seen`) while the copy is, between `UnseenRigSystems::Note` and `Freeze`, as `townsfolk::share_sight_with_leaders` does | `gt_anim::UnseenRigPlugin` (added by `RenderTuningPlugin`) freezes a rig none of whose own meshes is in view; any other rig needs nothing |
| NPC hover text | a `Place` variant (`world/places.rs`), its text in `ui/text.rs`, its arm in `describe` (`ui/tooltip.rs`) | the tooltip match is exhaustive, so the compiler finds the missing arm |
| NPC systems | preload in `Startup`, spawn in `OnEnter(AppState::InGame)`, walk and animate in `Update` with `run_if(in_state(InGamePhase::Running))`, all registered in `world/mod.rs` | pause freezes them; despawn on exit comes from the world's ownership |
| Playable look | `STALKER_MODEL` (`src/assets/mod.rs`) and `MODEL_SCALE` (`player/mod.rs`) | one model per stalker |
| Playable abilities | `Player` speeds, the `STANDING`/`PRONE` bodies and the `STALKER` crusher mass in `player/mod.rs`, which gait plays which clip in `clip()` (`animation.rs`), how long a gun needs to hit (`STALKER_HITS`, `turrets/fire.rs`) | a selectable type would be a component on the one stalker, set from a table, not a second entity |

Check with `cargo test player::tests` (crawl, climb, jump, respawn),
`cargo test world::guards` and `cargo test world::townsfolk`. Update Stalker model, Guards or Townsfolk in
`doc/world-reference.md`.

## How to add a building

Pick the kind by what the building is. Each kind already owns its grounding,
collision, level of detail and hover text:

| The building is | Kind | Where |
|---|---|---|
| A named place on the Harmont map, with its own hover copy and road junction | landmark or site | "How to add a static site model" above (`sites.rs`) |
| Another New Harmont house | town piece | `src/world/town.rs` |
| Part of the yard, the Perimeter or a gate | cordon | `src/world/cordon.rs` |
| Inside the hangar | hangar prop | "How to add a new hangar prop" above |
| Unnamed clutter (a shed, a wreck) | seeded scatter | the nearest of `marsh.rs`, `rocks.rs`, `railway.rs`; its model from `assets::zone::ZoneProp` |

A New Harmont house:

| What | Where | Why |
|---|---|---|
| Full model and far model | `assets/models/harmont/{uhd,medium}/harmont_<NN>.glb` | the near scan shows within 230 m and fades over 30 m, the medium beyond; houses are always loaded, not streamed |
| Collision | `src/world/pillars/harmont_<NN>.rs`, from `tools/sample_landmark_ground.py` (as in step 4 of the site recipe) | measured once from the model, never at load |
| `piece!(NN, half_x, half_z, height)` | `PIECES` in `town.rs` (fix the array length) | the macro builds both paths and includes the pillars, so one row registers the model |
| `Building::new(piece, x, z, yaw)` | `BUILDINGS` in `town.rs`: a yaw of 0, 90, 180 or 270, more than 2 m from its neighbours along one axis, facing its street | the layout is hand-placed like a real town; `half` swaps axes for 90 and 270 |
| Nothing for ground, roads or scatter | - | houses stand on the plaza pad (`pad_level`, through `sites::foundation`), and `town::clear_footprint` already keeps trees, rocks and plants off every house |
| Nothing for hover | - | every house is `Place::Town` with one shared copy (`text::TOWN`); a house that needs its own name and copy is a landmark |

Houses and landmarks are climbable. Mark a solid `Unclimbable` only if it is
a wall people must not cross, like the checkpoints and the Perimeter. Only the
hangar has a roof cutaway: `update_cutaway` queries `Hall`, and its half
extents are constants in `base/cutaway.rs`. A second cut-away building needs
that query widened, not a copy of the system. Fog of war needs nothing:
`cull_shrouded` hides any shrouded mesh by its bounds.

Ground rule: the plaza pad and landmark pads use `landform_height`, because
`Terrain` is built from them. Anything placed after the terrain exists (a
checkpoint, the hangar, scatter) samples `Terrain` (`height_at`,
`mesh_height_at`).

Check with `cargo test world::town` (streets, plaza, no overlaps, every piece
used) and `cargo test world::sites`. Look at the street in a playtest build,
near and far, and update New Harmont in `doc/world-reference.md`.

## How to add an environment quantity (pressure, radiation, …)

Weather is a pure function of the clock: `Atmos::weather(&clock)` derives the day
from a seeded hash and the hour from smooth curves, and only `WorldClock.hours`
is saved. A new quantity follows the same path, so it is deterministic, needs
no save change and freezes with the pause. A quantity of the day is a field on
`gt_atmos`'s climate, so it is a change in the template; a quantity of the place
is a Roadside function of `(Weather, position)`.

| What | Where | Why |
|---|---|---|
| The day's setting (a mean, a swing, a seeded offset) | a field on the climate's private `Day`, set where it rolls the day (per sky like `cloud`, or from a new salt with `lattice_hash`), in `gt_atmos`'s `climate.rs` (a template change) | days differ from each other but each day replays the same |
| The value at an hour | the climate's `Day::weather` | one formula per quantity, beside temperature and humidity |
| Midnight blend | the same `lerp` in `Climate::conditions`'s 22:00-02:00 blend | without it the value jumps at midnight |
| The current value | a field on `Weather`, documented with its unit | systems already read `Res<Weather>`; a new resource would duplicate the clock |
| HUD label and units | constants in `src/ui/text.rs` beside `SKY_*`, and an argument to `hud_weather` | localization; `update_hud_weather` (`src/ui/mod.rs`) passes it |
| Its effects | the consumer's own module: `ground_fog.rs` (fog), `gt_atmos::light_the_sky` (light), `turrets/scan.rs` (what the guns see), an anomaly in `src/zone/` | the quantity says nothing about its effects; each owner reads `Weather` |
| A quantity that varies by place, not only time | a pure function of `(Weather, position)` in the module that uses it, like `fog_tendency` | keeps `Weather` one value for the whole map |

Don't:

- add a resource that counts real time, as `Wind` does: it resets each run and
  isn't saved;
- add a boolean resource for a state: use a `States` enum (see `Shroud`);
- brighten the scene with ambient light: steer it with the clock, `HAZE` and
  the weather.

Check with `cargo test -p gt_atmos` in the template and `cargo test world::sky`
here. Add a test for the new curve, and extend `weather_changes_smoothly_across_midnight`
(in `gt_atmos`) to cover it.
Update Day/night and weather in `doc/world-reference.md` and §8.2 of
`arch-readme-detailed.md`.

## How to add to Chapter 4's walk

The walk is `Leg`s over a hazard table. Hazards are anomalies, so they are
permanent and save-keyed; a leg is a stage of `Walk`.

| What | Where | Why |
|---|---|---|
| A hazard | a `Row` (`Row::new(kind, x, z)`, then `.sleeper()`, `.linked(i)`, `.reaching(r)` or `.sends(trigger, through)`; the builders are private to `chapter_four.rs`, so make one `pub(super)` for a table elsewhere) in a table appended to `placements()` after the scatter's batch (`scatter::SCATTER`, which follows `crater_seal::SEAL`); never into `ROWS` or before it | an anomaly's index is the save's `found` key, so every row keeps its place (`old_indices_keep_their_rows`, `the_hand_placed_rows_never_move`); a row added to `ROWS` would shift the seal's and the scatter's |
| The two rules | the tests in `chapter_four.rs`: a close pair hides a third or is linked, `OPENINGS` (85% trapped), every hazard within 40 m of the route | a new hazard is held to the layout rules by tests, not by eye |
| Still passable | `the_walk_is_passable` and `the_marked_road_is_passable` (`player/orders.rs`) put a ring past every anomaly's reach and route the track and the marked road | a hazard must leave the walk open on foot |
| A leg | a variant of `Leg` (`legs.rs`: `GATES` for a route-metre gate, or a rule in `next_leg`; `hour`), its line in `CHAPTER_FOUR_OBJECTIVES` and `CHAPTER_FOUR_LINES` (indexed by `Leg as usize`), a scene in `shots::scene` | `enter_leg` acts once per leg on `LegBegan`; the HUD and the scenes read the same index |
| A thing Arthur must not follow Red into | a sleeper (it wakes 2 s after the first body is out of it) or a sent shimmer | the trail makes him step where Red stepped; only a delay or a drift can differ |

Check with `cargo test zone::chapter_four`, `cargo test story::expedition`
and `cargo test player::orders`. Update **Chapter 4** in
`doc/world-reference.md`.

## How to add a vehicle

Pick the kind first. Each copies a working template:

| The vehicle | Template | Where |
|---|---|---|
| Drivable on wheels | the armored car | `src/player/vehicle.rs` (`Vehicle`) |
| Drivable on tracks, or with its own errands | the Institute carrier | `src/player/vehicle/carrier.rs` |
| Driving a closed loop, stopping only for the stalker, their car and the carrier | the UN patrol | `src/player/vehicle/patrol.rs` |
| Driving Harmont's roads, yielding | Harmont traffic | `FLEET` and `Model` in `src/player/vehicle/traffic.rs` |
| Parked for good | the yard vehicles | `YARD_VEHICLES` in `src/world/base.rs` |
| Flying | the helicopters | `src/world/helicopters.rs` (rotors in `PostUpdate`, before propagation) |

The model comes first, for every kind:

| What | Where | Why |
|---|---|---|
| Named moving parts: `Chassis`, `WheelFrontLeft`/`Right` and `WheelRearLeft`/`Right` (tracked: `WheelL*`/`WheelR*` and `TrackLinkL`/`R`; flying: `Rotor`, `TailRotor`) | in the GLB, split by `tools/split_vehicle_wheels.py`, `tools/split_moving_parts.py` or `tools/prepare_vehicle_asset.py` (`split_vehicle_wheels.py`'s docstring gives the axes: +Z front, +Y up, wheels at their axle centres) | systems find the parts by name when the scene is ready: renaming one breaks it |
| Collision | `src/world/pillars/<name>.rs` from `tools/trim_tree_base.py` (`--only Body` measures just the body, not the rotors) | measured once; traffic's simple bodies are the one hand-written exception |
| Runtime file | `assets/models/vehicles/...`, path constant and preload in `src/assets/mod.rs` (`load_vehicle_scene`), `compress_glb_textures.py` last | |

A **drivable** vehicle then needs these pieces. Several systems match the
car's type exactly, so grep for `Vehicle` and `Carrier` to find each place:

| What | Where | Why |
|---|---|---|
| Marker with `#[require(Seat)]`, spawned in `OnEnter(AppState::InGame)` | its own module under `player/vehicle/` | `Seat` is the shared contract: `interact_vehicle` (F), the HUD prompt and the Golden Sphere's reflections take any `Seat` |
| Size, speeds, steering, ford depth, grip grade | a `gt_drive::Build` beside the marker (the car's is `CAR_BUILD` at the top of `vehicle.rs`: `DriveRules::STOCK` and the model's `Chassis`) | one place to tune |
| Tyre contact points | `Chassis::tires` (and the wheel travel, the crest probes) in the new `Build` | the car's are in `CAR_BUILD`; `gt_drive::sample` fits the four tyres |
| Mass | a `Crusher` constant, like `CAR` | it flattens plants and knocks down anything lighter (`world/crush.rs`); without a `Weight` it never moves when hit |
| Click-to-drive footprint | its arm in the router choice in `player/orders.rs` (`CAR` or `CARRIER_ROUTING`) | the A* grid depends on the hull's width and turning |
| Engine sound | its arm in `sync_engine` (`src/audio/mod.rs`) and an `engine_load` | the engine loop pitches with load |
| Saving | a field in `Progress` (`src/save/progress.rs`), optional like `carrier` | the save holds only poses; `take_snapshot` expects exactly one `Vehicle`, so a second wheeled car needs its own marker or a list |
| Rescue | `Recoverable` and a `Describe` on the entity (`world/rescue.rs`) | the helicopter lists every `Recoverable` on its 1-9 menu, named by its `Describe`, and winches it with `Slung` |
| Hover text | `Place` variant, text in `ui/text.rs`, arm in `ui/tooltip.rs` | localization; the compiler finds the missing arm |

An **ambient** vehicle needs a marker (with `#[require(Unclimbable)]` if
walkers must not climb it, as on traffic; the patrol has none), a route, and its own drive system in `PlayerPlugin`, gated on
`InGamePhase::Running`. Routes:

- patrol: `PATROL_TURNS` in `cordon.rs`, where the lane is also reserved from
  scenery;
- traffic: `roads.rs` routes 0-2, plus a `FLEET` row.

What it stops for is a query filter (`Others` in `traffic.rs`, `InTheWay` in
`patrol.rs`). Add the new marker to the other vehicles' filters too, or they
drive through it.

Keep clear: the hangar aisle, the parked car's bay route out of the hangar,
the yard's staging area and driveway, and the roads. A loose prop the stalker
can pick up in the hangar or yard is a row of the append-only
`world/base/props.rs::LOOSE_PROPS` (not a baked dressing row; ids from
`dressing::LOOSE_FIRST`), and the layout tests there hold it clear of those. Ground parked vehicles
with `Terrain::mesh_height_at`. Light beacons and lamps in physical units.
Compute tracks and routes once, at spawn or in a `LazyLock`.

Check with:

- `cargo test player::vehicle`;
- `cargo test world::base` (the bay route, yard vehicles grounded);
- `cargo test world::cordon` (the car through the checkpoint);
- `cargo test save`, `cargo test world::rescue` and `cargo test world::crush`.

Drive it in a playtest build: enter, exit on both sides, ford, a steep bank,
click-to-drive. Update its section in `doc/world-reference.md`.

## Development workflow

```bash
# Fastest normal iteration
cargo check

# Focused test
cargo test world::base::artifacts
cargo test world::wildlife::mutants
cargo test world::roads

# Full correctness gate
cargo fmt -- --check
cargo test
cargo clippy -- -D warnings

# Real graphics, animation, and framerate validation (rebuilds in ~35 s)
cargo run --profile playtest

# The shipping build (cross-crate thin LTO, one codegen unit; ~3.5 min)
cargo run --release
```

GLB validation, before `tools/compress_glb_textures.py` (a compressed GLB's
embedded KTX2 always reports `TEXTURE_INVALID_IMAGE_MIME_TYPE`, the one error
expected after it):

```bash
npx @gltf-transform/cli validate path/to/model.glb
```

Development-only asset watching:

```bash
cargo run --features bevy/file_watcher
```

Fast linking plus watching (the `dev` feature; `cargo dev` is the alias in
`.cargo/config.toml`):

```bash
cargo dev
```

Code hotpatching is a Dioxus/Subsecond development workflow, not a replacement
for builds:

```bash
dx serve --hotpatch --features bevy/hotpatching
```

It can patch logic inside existing system bodies. New components, resources,
messages, changed system signatures, and newly registered systems require a
normal Rust rebuild.

## Verification checklist

Before declaring a visual or gameplay feature complete:

- `cargo fmt -- --check`
- `cargo test`
- `cargo clippy -- -D warnings`
- `git diff --check`
- validate new GLBs
- verify generated collision from the same runtime GLB
- verify the model is preloaded
- verify the model roots and colliders despawn with their state
- inspect a release run from the repository root
- inspect near and distant views, including a terrain tile boundary if relevant
- verify pause behavior and N mute behavior if the feature affects motion/audio
- verify the feature with the shroud covered and lifted (V) if it adds meshes

## Troubleshooting map

| Symptom | First places to inspect |
|---|---|
| Splash stays loading | `PreloadedAssets`, `SplashPhase`, asset log, missing recursive dependency |
| Splash shows failure | first `Could not preload ...` log entry and its exact asset path |
| `Path not found` under `target/release/assets` | launched the binary directly; use `cargo run --release` from the repo root |
| Model is invisible | state spawn schedule, `WorldAssetRoot`, scene label, `VisibilityRange`, missing material, the shroud (press V), the GLB's own geometry (`glb-preview`) |
| `invalid glTF file: expected value at line 1 column 1`, `Invalid PNG signature` | Git LFS pointer files; `git lfs install && git lfs pull` |
| Model floats | grounded origin, `datum`, `mesh_height_at`, parent transform, scale |
| Collision does not match mesh | stale `world/pillars/*.rs`, different runtime GLB, mismatched yaw/scale |
| Site appears but terrain tilts through it | `sites::foundation`, pad radius, LOD stitching, road overlap |
| Road has a seam or sudden grade | route intersection, endpoint levels, tile edge, `RoadNetwork::sample`, broad-grade mask |
| Scenery fills a site/yard/road | `clear_footprint`, `reserve_scenery`, `base_mask`, `road_mask` |
| A tree or solid reappears after leaving range | expected if the source tree is reusable; tree-fall state must track "gone" separately |
| Mutant never notices the player | sanctuary/vehicle, dry traversable route, view range, temperament, `target` filtering |
| Mutant looks static | `Mutant` component, `move_mutants`, `Wildlife`, `Rig::build`, `pose_wildlife` schedule |
| Vehicle is stuck at bay | collider route test, wheel/chassis height, site/prop collision, blocked-wheel acceptance |
| Mute does not silence a cue | live sink plus pending `PlaybackSettings`; global volume alone is insufficient |
| Stutter in one area, with or without fog | a frame trace: `--trace-frames` (or agentic-tooling's `roadside-playtest-walk -f -g`), where the time gap before a `landed` row is a scan upload; `left the GPU` then `on the GPU` for the same scan in `game.log` (budget churn); the GPU's P-state (P3/P5 makes each upload 1-2 s); then `bevy-trace-summary` for the spans |
| Arthur stands still, or dies unseen | `Order::Wait`/`Down`, the trail caught up within `FOLLOW_GAP` (it is empty), `Spared`, a woken sleeper behind Red, a shimmer the trail sent (`Sends`) |
| Pause still moves content | missing `run_if(in_state(InGamePhase::Running))` on the gameplay system |
| Shader change did not apply | only file-backed assets hot reload; procedural material rebuild may need restart |
| A camera-driven system acts on the wrong view, or its `single()` fails | a `Camera3d` query; filter `PlayerCamera` (the Golden Sphere's probe adds six cameras) |
| The Golden Sphere shows no reflection of the stalker or the car | the `GPU: effects at the ... tier` log line (`--gpu-tier` forces it), `reflect_surroundings` (the player's camera within 300 m; someone within 15 m for every frame), the probe cameras' `is_active`, `SPHERE_LAYER` on the Sphere and not on the probe, `gather_stand_ins` on modest GPUs |

## Architecture rules to preserve

- Plugins own their components, resources, messages, and systems.
- Systems are functions, not trait objects.
- Use states for lifecycle/overlay changes.
- Spawn state-owned content in `OnEnter` and clean it in `OnExit`.
- Keep route, height, render, collision, and animation data in the same owning
  domain.
- Prefer precise ECS queries and `ChildOf` relationships over global scans or
  hidden mutable singletons.
- Never make a success-shaped fallback hide an invalid asset, state, or input.
- A visual-only feature still needs an ownership, preload, despawn, and
  performance story.
