# Roadside-Picnic: detailed architecture

A deep companion to `arch-readme.md`. That file is the map: module layout, the
per-frame schedule in brief, pitfalls and the "How to add ..." recipes. This one
follows the code paths end to end, with diagrams, the constants that shape them
and, for each design, **why it is built that way**, citing the comment, test or
commit that says so. Where no source says why, the reason is marked
*(inferred)*.

| Read | For |
|---|---|
| `CLAUDE.md` | Controls, rules that hold everywhere, build commands, conventions |
| `arch-readme.md` | Module map, recipes, verification checklist, troubleshooting |
| **this file** | How each subsystem works inside, and why |
| `doc/world-reference.md` | Behaviour, measured numbers and asset pipelines per system |

References are `path:line` against the tree at the time of writing (the
`arch-detailed` branch, after `f53efef`). Line numbers drift; the function and
constant names do not, so search for the name when a line is off. All paths are
under `src/` unless they start with `assets/`, `tools/` or `doc/`.

**Contents**

1. Shape and principles
2. Boot, states and the loading screens
3. Memory: RAM fill, GPU scan budget, recovery, GPU tier
4. Saved progress
5. The ground: terrain, water, roads and the landscape
6. Things on the ground: scenery, vegetation, sites, collision, the Golden Sphere
7. The stalker, orders and vehicles
8. Time, weather, light and fog
9. Living things: wildlife, mutants, people, guns, helicopters
10. Audio, UI, the Zone loop and messages
11. Anatomy of one in-game frame
12. Invariants, observed inconsistencies and glossary

## 1. Shape and principles

### 1.1 The layers

About 90,000 lines of Rust in 160 files, more than half of the lines generated collision
data (`world/pillars/`). One crate, one Bevy app, no physics or networking
crate.

```mermaid
flowchart TD
    subgraph APP["main.rs: App composition"]
        ST["states.rs: AppState, SplashPhase, InGamePhase"]
    end
    subgraph PLUG["Project plugins"]
        AU["GameAudioPlugin: audio/"]
        WO["WorldPlugin: world/"]
        PL["PlayerPlugin: player/"]
        ZO["ZonePlugin: zone/"]
        UI["UiPlugin: ui/"]
        SA["SavePlugin: save/"]
    end
    subgraph INFRA["Asset infrastructure: assets/"]
        GS["GpuScansPlugin: VRAM budget, scan streaming, recovery"]
        RS["RamFillPlugin (gt_stream): ram:// source"]
        PA["PreloadedAssets, path constants"]
    end
    subgraph PURE["Pure, deterministic data"]
        TE["Terrain, RoadNetwork, Wetlands"]
        SI["sites::LANDMARKS, MODELS"]
        PI["world/pillars: generated colliders, reliefs, ramp paths"]
        WE["Atmos::weather clock"]
    end
    subgraph GPU["Custom render pieces"]
        MAT["Terrain, water, cutaway, ramp-cut, plant, ferrofluid, Sphere mirror materials"]
        FOG["Ground fog render node"]
        PRB["Golden Sphere probe: six cameras into cube faces"]
    end
    APP --> PLUG
    APP --> INFRA
    WO --> PURE
    PL --> PURE
    WO --> GPU
    WO --> GS
    PL --> WO
    UI --> WO
    UI --> PL
    AU --> WO
    AU --> PL
    SA --> WO
    SA --> PL
```

The world module is the centre: it owns the ground, everything on it and the
atmosphere, and the other plugins read its resources (`Terrain`, `Explored`,
`Wind`, `WorldClock`). The player module reads the world but the world only
reads the player through components (`Player`, `StreamAnchor`, `Crusher`) and
messages.

### 1.2 Principles, and why

| Principle | What it means here | Why |
|---|---|---|
| **The world is a function** | `Terrain`, roads, water, weather and placements are pure functions of fixed seeds and tables; nothing about them is saved | Every system, thread and test asks the same question and gets the same answer; the save stays a few lines (section 4) |
| **Precalculate once** | Bake what assets and seeds determine (collision pillars, reliefs, the pit roads, tangents, KTX2 textures); compute the rest once per run and cache it | User rule (CLAUDE.md); runtime exceptions are commented where they stand, e.g. the wall shear (`cordon.rs:1117-1118`) and the ramp cut image (`ramp_cut.rs:97-99`) |
| **Stream by distance, cap by frame** | `StreamAnchor` tiles, one chunk or tile per frame, fixed per-frame spawn and despawn budgets | Bevy's per-entity bookkeeping stalled whole tile rows: 180 ms frames, now 23 ms (commit `374be19`) |
| **VRAM is a budget, not a hope** | Dense scans only through `GpuScans`; stand-ins elsewhere; the live driver budget decides | All scans at once outgrow a 6 GB card; a 4 GB laptop is a target (section 3) |
| **Tier by the card, once** | `GpuTier` is decided at `Startup` from the card's size and never changes in a session | The live VRAM budget moves with other programs; an effect sized by it would flip tier mid-run (section 3.6) |
| **Keep model fidelity** | Native textures, error-bounded simplification, far LODs instead of degraded near models | User rule ("do not nerf models") |
| **Pause is an overlay** | `InGamePhase` sub-state; Running gates simulation, InGame gates streaming | Nothing despawns on pause; the view stays complete (`states.rs:28-31`) |
| **States, not booleans** | `AppState`, `SplashPhase`, `InGamePhase`, `Shroud`, enums for every mode | CLAUDE.md; run conditions stay declarative |
| **Collision is pillars** | Upright cylinders, `Weight`, `Crusher`, `Unclimbable` | Answers block, step, pass under, stand on, climb and crush directly. Native avatar collision uses a local Avian mirror (section 7.4) |
| **Messages are events** | `Respawn`, `TreeBreak`, `CreatureSound`, `GunSound`, `Blast`, `Saved` | "A message is an event, not storage" (`arch-readme.md`) |
| **Text in one place** | `ui/text.rs` | Localization later (`ui/text.rs:3-4`) |
| **WASM stays possible** | No threads or sockets in game code; native-only paths are `cfg`-gated | Project goal (CLAUDE.md); the RAM source and VRAM probe are native-only |

## 2. Boot, states and the loading screens

### 2.1 Composition order in `main`

`main` (`src/main.rs:31`) builds the app in an order that is itself a contract:

| Step | Code | Why this position |
|---|---|---|
| 1 | `assets::ram_fill()`, `gt_stream`'s `RamFillPlugin` (`main.rs`; its `build` registers the source) | Asset sources are built by `AssetPlugin`, so the `ram` source must exist before `DefaultPlugins` |
| 2 | `DefaultPlugins.set(RenderPlugin { memory_hints: MemoryHints::Manual { 32-128 MiB } }).set(WindowPlugin { primary_window: gt_settings::startup_window(GAME_ID, Window::default()) })` (`main.rs:45-59`) | The window the player kept (`settings.txt` or `--settings FILE`, read here because `WindowPlugin` builds the window from it); with no file, `Window::default()`: 1280x720, windowed, vsync. The memory hints: wgpu's default 256 MiB blocks left ~1.2 GB of a 6 GB card reserved but unused, and a dropped scan freed nothing while its block held anything else; `MemoryUsage` (8-64 MiB, host 4-32 MiB) made 5 of 8 runs crawl at ~620 ms a frame with the GPU idle (staging blocks allocated and freed by the paced uploads); 32-128 MiB ran 5 of 5 at speed, ~0.1 GB above it (comment at `main.rs:45-51`, measured on the RTX 2060) |
| 2a | `(ui::settings_plugin(std::env::args()), gt_hud::HudPlugin)` (`main.rs`) | `gt_settings` owns the settings file, the volumes and the screen (`ui/settings.rs` declares the `effects` channel and the presets); `gt_hud` keeps `WorldInput` from picking and input focus. Added before the project plugins so a walk's `--settings FILE` is read before anything plays |
| 3 | `insert_resource(LaunchOptions::from_env())` (`main.rs:51`) | Parsed once the log is up, so a bad `--vram` or `--gpu-tier` is reported |
| 4 | `GpuScansPlugin` (`main.rs:53`) | After the options (its fallback budget reads `--vram`, its fallback `GpuTier` reads `--gpu-tier` too) and after `DefaultPlugins` (it needs the render sub-app) |
| 4a | `render::RenderTuningPlugin` (`main.rs:55`) | After `DefaultPlugins`: its `finish` runs after `PbrPlugin`'s, which inserts the `GlobalClusterSettings` it switches to CPU clustering; its `build` adds `gt_anim::UnseenRigPlugin` (`SeenRigs` and the unseen-rig systems) and `ShadowGovernorPlugin` (after `LaunchOptions`, for `--gpu-tier`'s pin), which adds `gt_gpu::GpuGovernorPlugin` (it adds `RenderDiagnosticsPlugin`) and `start_shadows`, run after `GpuScansPlugin`'s `settle_gpu_tier` |
| 5 | `init_state::<AppState>`, `add_sub_state::<SplashPhase>`, `add_sub_state::<InGamePhase>` (`main.rs:56-58`) | States before any plugin that uses `in_state` |
| 6 | `PreloadedAssets` + `Startup: preload_game_assets` (`main.rs:59-60`) | The splash's readiness list |
| 7 | the seven project plugins (`main.rs`) | Audio, World, Player, Zone, Story, Ui, Save |
| 8 | `toggle_pause` in `Update` while `InGame` and `run_if(gt_hud::keys_on_world())`, plus the pause list and quit question in `ui/pause.rs` (both lists are `gt_settings` dialogs: `DialogSystems::Keys` carries the same condition) | App-wide keys, and never the ones a covering UI layer (the settings screen) has: the Esc that closes it does not resume. `toggle_mute` (N) carries it too |
| 9 | `FrameColumnsPlugin` and `gt_playtest`'s `AgentPlaytestPlugin` (native only, `main.rs`) | `AgentPlaytestPlugin` adds F12 only with `--agent-playtest`; `FrameColumnsPlugin` does nothing without `--trace-frames`, and otherwise reads `gt_stream`'s `StreamTraffic` (Roadside's `ScanTraffic`; and `GpuScans`' driver reading), `gt_gpu`'s `GpuFrameTime` and `GpuQuality`, and fills its columns in `Last` after `StreamSystems`, before `gt_playtest`'s `FrameTraceSystems` |

```mermaid
flowchart LR
    RAMSRC["RamFillPlugin"] --> DEF["DefaultPlugins + 32-128 MiB blocks"]
    DEF --> OPT["LaunchOptions"]
    OPT --> GPU["GpuScansPlugin"]
    GPU --> RT["RenderTuningPlugin"]
    RT --> ST["states + PreloadedAssets"]
    ST --> SIX["Audio, World, Player, Zone, Ui, Save"]
    SIX --> KEYS["toggle_pause, pause menu"]
```

### 2.2 The state machine

```mermaid
stateDiagram-v2
    [*] --> Loading
    state Loading {
        [*] --> SplashLoading
        SplashLoading --> SplashReady : handles loaded and RAM fill full
        SplashLoading --> SplashFailed : asset or RAM error
    }
    Loading --> InGame : any new key press in Ready
    state InGame {
        [*] --> Running
        Running --> Paused : Esc
        Paused --> Running : Esc
        Running --> Dead : Died
        Dead --> Running : after 4.5 s + up to 5 s headroom wait, Respawn or LoadSave
    }
    InGame --> [*] : AppExit (confirmed Quit, agent F12, window close, render failure)
```

| State | Declared | Set by |
|---|---|---|
| `AppState {Loading, InGame}` | `states.rs:11` | `continue_from_splash` (`ui/splash.rs:260`) |
| `SplashPhase {Loading, Ready, Failed}`, a sub-state of `Loading` | `states.rs:21` | `finish_loading` (`ui/splash.rs:217`) |
| `InGamePhase {Running, Paused, Dead}`, a sub-state of `InGame` | `states.rs:34` | `toggle_pause` (`states.rs`; Esc does nothing while `Dead`), `die` and `mourn` (`ui/death.rs`) |
| `CutScene {Off, Playing}`, a sub-state of `InGame` | `states.rs` | `cutscene::play` (from `cue_cutscene`, `story/mod.rs`); `end_on_message` sets it back on `gt_cutscene`'s `CutsceneEnded` (reel over, skipped, or stopped by `stop_on_respawn`) (`story/cutscene.rs`) |
| `Expedition {Off, UnderWay}`, a sub-state of `InGame` | `states.rs` | `enter_leg` (`UnderWay` on the briefing, `Off` on `Leg::Done`) and `end_on_restore` (any `SaveRestored` or `Respawn`) (`story/expedition/mod.rs`); section 10.3a |

**Why sub-states.** Pausing is an overlay: "world, player, and HUD stay spawned
while paused, so this is a sub-state rather than a top-level one"
(`states.rs:28-31`). The splash phases are a sub-state for the same rule: never
model state with boolean resources (`states.rs:9`, CLAUDE.md). Nothing ever sets
`AppState::Loading` again after boot, so the world is built exactly once per
run; `SplashPhase::Failed` is terminal.

Two consequences follow everywhere in the code:

- systems that **stream** (`PreUpdate`) run under `in_state(AppState::InGame)`
  and keep working while paused, so the view stays complete;
- systems that **simulate** (`Update`, `PostUpdate`) run under
  `in_state(InGamePhase::Running)`, so pause freezes motion without despawning
  anything. `Dead` freezes the Zone the same way while the death splash runs:
  the stalker's clips and the ferrofluid hold as in `Paused`, and the sounds
  gated on `Running` stop as they do in a pause.

### 2.3 Startup to the load list

1. `PreStartup` first settles `GpuTier`, configures the Ultra-only glTF
   sampler, then runs `preload_game_assets` (`assets/mod.rs:288`): the scenes, artifact previews,
     primitives, vehicle scenes, atlas, decals, map, terrain and hangar textures,
     splash image and shaders. `Startup` then runs:
   - every `WorldPlugin` preloader (`world/mod.rs:133-149`). `prepare_landscape`
     starts the whole distant landscape as one async asset (`server.add_async`,
     `landscape.rs:127-185`) and pushes its handle into `PreloadedAssets`, so the
     splash waits for it like any file;
   - `canopy::pin_tree_scans` pins the three tree scans in `GpuScans`
     (`canopy.rs:345-349`);
   - `prepare_saves` (`save/mod.rs`: moves a pre-slot `progress.txt` into the
     autosave slot) and `gt_stream`'s `start_ram_fill` (it reads `UhdFiles`, which `WorldPlugin::build` inserts).
2. `OnEnter(AppState::Loading)` spawns the hangar backdrop, titles and an idle
   stalker (`ui/splash.rs:33-36`); the splash is silent (no entity sounds yet).
3. Every Loading frame `finish_loading` (`ui/splash.rs:217`):
   - fails if `RamFill::failed()`;
   - stays pending while the RAM fill is not full (`:231`);
   - checks `get_load_states` of every handle; a failure of the asset **or of a
     recursive dependency** sets `Failed`, anything not `Loaded` on both axes
     keeps it pending (`:233-244`);
   - sets `Ready` only when nothing is pending **and the list is non-empty**
     (`:245`).
4. `OnEnter(SplashPhase::Ready)` shows "Choose a game" and plays the ready
   chime (`ui/splash.rs`, `audio/mod.rs:52`), and `offer_saves`
   (`ui/saves.rs`) opens the load list (`SaveMenu::Load`), or, with `--new`,
   `--continue` or `--dump-colliders`, enters the Zone at once (`--continue`
   first puts the newest save into `SavedProgress`). The web build keeps no
   saves and still enters on any key (`continue_from_splash`).

**Why the preload list is a contract.** The splash only knows what is in
`PreloadedAssets`. An asset an `OnEnter(InGame)` spawn needs but nobody
preloaded lets the splash report Ready too early; `spawn_world` even `expect`s
the landscape (`world/mod.rs:413-415`).

### 2.4 Key press to the first playable frame

1. `continue_from_splash` (`ui/splash.rs:260`) only runs in `Ready` and only
   accepts a key *just pressed* (`:264-265`), so a key held since before Ready
   does not skip the screen (test at `:343`).
2. `OnExit(Loading)` despawns everything tagged `DespawnOnExit(Loading)`.
3. `OnEnter(InGame)` runs the world, player, zone, ambience and HUD spawns,
   `estimate_scans` (`gpu_scans/streaming.rs`, every scan sized as its file
   length x `StreamRules::bytes_per_file_byte` 1.65 until measured) and `spawn_curtain` (`ui/curtain.rs`), a
   full-screen node at `GlobalZIndex(i32::MAX)`.
4. The curtain (`lift_curtain`, `ui/curtain.rs`) stays while any of these is
   busy:
   - **the pipeline backlog**: `gt_gpu`'s `PipelineBacklogPlugin`
     (added by `CurtainPlugin`; its render-world system writes
     `PipelineCache::waiting_pipelines().count()` into a shared atomic) gives
     the main world `PipelineBacklog::pending()`;
   - **`PlantsGrowing`** (`world/plants.rs:551`), true while a streamed tile
     still has plants to grow or spawn;
   - **`!GpuScans::settled()`**: a scan loading, or a pinned tree not yet on
     the GPU.
5. Once all have been idle for `WARM_UP.settle_s` 0.4 s, or the curtain has shown
   `WARM_UP.max_s` 12 s (`gt_gpu::WarmUp::step`), it despawns, calls
   `GpuScans::entered()` and logs `Entered the Zone`.

**Why a curtain.** It hides shader compilation, first-frame spawn hitches, the
trees' scan uploads and the plants filling in (`curtain.rs`'s module doc); the 12 s cap
means "never hold the player longer than this" (`WARM_UP`). `entered()` also
ends the cautious admission mode (section 3.3): only `lift_curtain` calls it.

## 3. Memory: RAM fill, GPU scan budget, recovery, GPU tier

The game shows ~30 photogrammetry scans of 16-50 MiB of vertices each. Together
they outgrow a 6 GB GPU, and the target laptop has 4 GB. Three layers keep
them flowing without a stall or an out-of-memory crash:

```mermaid
flowchart LR
    DISK["assets/ on disk"] -->|"behind the splash, once"| RAM["ram:// source<br/>RamDir, in-memory Dir"]
    RAM -->|"assets::uhd path<br/>held-back load"| GPUQ["GpuScans<br/>want, pin, prefill"]
    VK["VK_EXT_memory_budget<br/>every 1 s"] --> GPUQ
    GPUQ -->|"scene is Some"| CALLERS["sites, plants, trees<br/>show the full scan"]
    GPUQ -->|"scene is None"| STAND["low or medium stand-in stays"]
    ERR["render error"] --> REC["gt_stream recovery<br/>drop scans, squeeze budget"]
    REC --> GPUQ
```

### 3.1 The `ram://` source (native only)

| Step | Code | What happens |
|---|---|---|
| Register | `RamFillPlugin::build` (`gt_stream`, `plugin/ram/reader.rs`) | Makes a `Dir`, registers source `ram` backed by `RamOrDisk`, inserts `RamDir` |
| Measure | `start_ram_fill` → `RamFill::start` (`gt_stream`, `plugin/ram.rs`) → `measure_files` on the IO pool | Every file of `UhdFiles` is opened and seeked to its end; reads start only once every length is known |
| Read | `collect_ram_files` (Update while Loading) → `start_reads` | Up to `reads_in_flight` = 4 reads; each must pass `fits_in_ram(available, in_flight, len, headroom)` |
| Stop | `leave_rest_on_disk` | The first file that does not fit ends the fill; the rest is logged as left on disk |
| Insert | `read_file` | Exact-size `Vec`, `read_exact`, `Dir::insert_asset` without a copy |
| Done | `is_full()` | Logs `Read N UHD files (X GB) into RAM in S s`; the splash waits for it |
| Serve | `RamOrDisk::reader_for` (`reader.rs`) | RAM if the file is there, otherwise `assets/`; a RAM file takes its `.meta` from RAM too |

**Why.**

- **No file is opened during play.** UHD files are "read from `assets/` once
  behind the splash while the machine has RAM to spare, so later loads decode
  from memory" (`gt_stream`'s `plugin/ram.rs`).
- **4 GiB headroom** (`RamFillPlugin::headroom_bytes`). The game's RAM grows up to
  3.2 GiB after the fill (peak RSS 11.7 GiB after a fill that ended near
  8.5 GiB); less headroom would push a tight host into swap or the OOM killer.
- **Linux only checks `MemAvailable`** (`available_ram`). Linux kills a process that
  runs out of memory; Windows and macOS page out, so the fill reads everything
  there.
- **Four reads at once**, because each open file holds an 8 MiB read pipe
  (`reads_in_flight`).
- **Exact-size buffers**, because `read_to_end` could keep up to twice the
  file's size in RAM (`read_file`).
- **`RamOrDisk` falls back to disk**, so a `ram://` path loads whether or not
  the fill reached it (`reader.rs`).

**Fill order is gameplay order.** `UhdFiles` (`world/mod.rs:322-333`) lists
the trees, then the plants, then the sites nearest the hangar, and the fill
stops at the first file that does not fit. A missing file fails the whole
fill and with it the splash (`measure_files` uses `?`).

### 3.2 `GpuScans`: which scans may be on the GPU

`GpuScans` is `gt_stream`'s `StreamedModels` (`crates/gt_stream/src/plugin/models.rs`):
its `Ledger` (`ledger.rs`, std only) holds a budget and one `Scan` per file
(bytes, measured, pinned, last shown, wanted, speculative, waiting, resident),
and `StreamedModels` adds each admitted scan's handles. The numbers below are
`StreamRules` (`ledger.rs`), whose defaults are Roadside's; `assets/gpu_scans.rs`
pins them (`roadside_streaming_keeps_its_numbers`). Roadside keeps the plugin's
values and the death wiring (`assets/gpu_scans/streaming.rs`), the fallback's
numbers and the tier (`gpu_scans.rs`, `vram.rs`, `tier.rs`); the golden trace
`gpu_scans/trace.rs` (`tests/fixtures/stream_trace.csv`) pins the books'
answers. Method names that were Roadside's: `mourning` is `still_relocating`,
`respawned` `relocated`, `respawn_room` `relocation_room`, `shadow_room`,
`reserve_shadows` and `release_shadows` `extra_room`, `reserve_extra` and
`release_extra`. Callers never load a UHD scan themselves. They *ask* every frame and show what they are given:

| Call | Who | Meaning |
|---|---|---|
| `want(path, distance)` | `sites::stream_full_sites`, `plants::stream_full_plants`, `canopy::stream_close_trees`, `golden_sphere::stream_uhd_sphere` (Exceptional and Ultra GPUs only) | Says "I would show this scan"; `distance` is how far the nearest asking anchor is from where it would show; must be repeated every frame |
| `pin(path)` | `canopy::pin_tree_scans` once | Always keep it; the three tree scans |
| `prefill(path)` | `prefill_scans` | Nobody asked; load it while there is spare room |
| `scene()` | callers | `Some` only once the scan is resident on the GPU |

The life of one scan:

```mermaid
stateDiagram-v2
    [*] --> Off
    Off --> Loading : admitted in plan (Last)
    Loading --> Loaded : measure_models, LoadedWithDependencies
    Loaded --> Resident : render world has every mesh and image
    Resident --> Off : evicted, out of memory or made room
    Loading --> Loaded : load failed, 0 bytes, resident, no handles
    Loaded --> Off : evicted
```

1. **Plan** (`admit_models`, `gt_stream`'s `plugin.rs`, `Last` while InGame) calls
   `GpuScans::plan(now)` (`ledger.rs`):
   - `begin_plan` stamps `last_shown` for scans wanted at distance 0;
   - if resident bytes exceed the budget, `evict_over_budget` drops
     **one** scan (unwanted and resident only, unpinned before pinned, least
     recently shown first) and admits nothing that frame. One per
     plan because "the reading's numbers lag the GPU's frees";
   - otherwise `admit` walks `pending()`: pinned first, then
     the nearest ask, then prefills;
   - it clears `wanted` and `speculative`. That is why callers
     ask every frame.
2. **Admit** an `Off` scan:
   - a prefill loads only if `fits_prefill`, never evicts and never
     waits;
   - a pinned or wanted scan loads if it `fits`;
   - a wanted scan that does not fit calls `make_room`, which drops
     loaded, unpinned scans unshown for at least `StreamRules::keep_seconds` 120 s that are
     unwanted or wanted farther away (`making_way`), and failing that
     `try_stuck_room`;
   - still no room: the scan is marked `waiting`.

   `admit_models` sends `ScanTraffic::Left` for each scan it drops and
   `ScanTraffic::Loading` for each it admits, for the
   `--trace-frames` log.
3. **Load** (`StreamedModels::load`, `plugin/models.rs`) loads `assets::uhd(path)`, the plugin's `asset_path`,
   with `RenderAssetUsages::MAIN_WORLD` on meshes and materials (`held_back`),
   so nothing reaches the render world yet: Bevy's mesh allocator writes every
   mesh extracted in a frame at once, and a whole scan in one frame cost
   115-200 ms on the RTX 2060 (1.1-2.4 s at P3/P5).
4. **Measure** (`measure_models`, `plugin.rs`, Update). On the glTF's
   `LoadedWithDependencies` it finds the scene, collects the parts
   (`ModelParts`) and measures the real bytes (`model_bytes`,
   `plugin/residency.rs`), **in that frame, before extract moves the vertex data
   out**. It queues the parts on `UploadQueue` (`plugin/upload.rs`), and
   `release_parts`, chained after it, marks the oldest parts
   `RENDER_WORLD` only, up to `StreamRules::upload_bytes_per_frame` (12 MiB) a frame and at
   least one; extract then moves each out of the main world. Parts are whole
   primitives, so `tools/split_scan_meshes.py` keeps every scan primitive under
   8 MB. An evicted scan's unsent parts leave the queue (`admit_models`).
   Tests: `a_frame_takes_parts_in_order_while_they_fit`,
   `a_part_larger_than_the_budget_still_goes_alone`,
   `an_evicted_scan_leaves_the_queue`,
   `released_meshes_turn_render_only_a_budget_at_a_time`. A failed load becomes `Loaded` with 0
   bytes, resident and no handles, so `scene()` stays `None` and the caller
   keeps its lower tier (`fail`).
5. **Resident** is decided in the render world: `publish_residency`
   (`plugin/residency.rs`, `RenderSystems::PrepareResources`) moves a scan to
   `ready` once every mesh is in `RenderAssets<RenderMesh>` and every image in
   `RenderAssets<GpuImage>` (`settle`). Next frame
   `note_resident_models` (`First`) calls `mark_resident`, logs `UHD scan X on the GPU` and sends `ScanTraffic::Landed`. The two worlds talk through
   `ModelResidency(Arc<Mutex<Residency>>)` (`plugin/residency.rs`).
6. **Evict** (`unload`, `plugin/models.rs`) drops the strong handles, which
   frees the GPU copy; `drop_scan` (`ledger.rs`) books the bytes in
   `frees` once a live reading exists.
7. **Prefill** (`prefill_scans`, `gpu_scans/streaming.rs`, after `StreamSystems`)
   picks an `Off`, non-failed scan that fits with `StreamRules::headroom_gb` 0.5
   to spare, one at a time, and only while nothing is loading or waiting
   (`next_prefill`): first the one nearest the stream anchor among those its
   caller reported within `StreamRules::prefill_lead` (500 m; `GpuScans::near`, which
   `stream_full_sites` calls for every site not yet wanted), then the first of
   `UhdFiles`. Why: the fill order starts at the hangar, so away from it the
   spare room held scans the player was not heading for; nearest first makes
   that room a cache of the next sites, at no risk, as a prefill never evicts
   and leaves first.

**Why each scheduling slot.** `track_vram` and `note_resident_models`
run in `First`, so callers in `PreUpdate`/`Update` see this frame's residency;
`note_respawn_coming` runs in `Last` before `StreamSystems`, after deaths
and save restoration in Update/PostUpdate and every caller's `want`.
Any `Died` holds admissions and reserves 0.5 GiB, dropping unwanted
residents one per frame if over the reduced budget or if physical driver
headroom is below 0.6 GiB. A death's `Respawn` is not read while Dead:
on Running it has been applied, or a load has restored the save. The hold
lasts until that applied relocation, then for 3 real seconds (also for
ordinary loads and respawns). A new death starts the death hold again and
wins a mixed message batch. A bug safety net (`StreamRules::orphaned_relocation_seconds`, 10
real minutes of frames, each capped at one second, restarted every frame
the death splash is up, `GpuScans::still_relocating`) releases a death hold whose
applied respawn or load never arrived and warns once; a stall counts at most
one second and a genuine mourning never trips it. The reserve and admission hold expire together;
a budget shortage may still prevent admissions.
`admit_models` runs only in InGame (`StreamPlugin::run_in`), so no `ram://` load
starts before the fill is full.

### 3.3 The live budget

`track_vram` (`gt_stream`'s `plugin/vram.rs`) reads the driver once a second
(`READ_EVERY`, on `Time<Real>`; every 0.25 s, `READ_EVERY_RESERVED`, while an
extra reserve (Precision's shadow arrays) is held, so the growth the reserve covers is seen in
time):

1. `gt_stream::read_vram` reaches into wgpu's Vulkan HAL and calls
   `get_physical_device_memory_properties2` with
   `PhysicalDeviceMemoryBudgetPropertiesEXT` chained, only when
   `VK_EXT_memory_budget` and `VK_KHR_get_physical_device_properties2` are
   enabled. `heap_reading` (`budget.rs`) takes the largest device-local heap.
   Elsewhere (web, macOS) it is `None`.
2. `GpuScans::apply_reading` (`ledger.rs`):
   - keeps the last budget while any scan is still uploading. "While a scan
     uploads, the reading may already hold part of it, which would count as the
     rest of the game, and for good";
   - `rest = usage - resident scan bytes`, minus bytes still being freed;
   - `rest_peak = max(rest_peak, rest)`, a high-water mark, "so a scan leaving
     never shrinks it". The earlier behaviour emptied the GPU of
     scans one per second (commit `d8dde99`);
   - `budget = min(--vram cap, driver budget) - rest_peak - StreamRules::margin_gb 0.5 -
     squeeze` (`live_budget`, `budget.rs`).
3. Without a reading, the budget stays at the fallback `gt_stream::fallback_budget`
   = `vram - (GAME_VRAM_GB 2.4 + DESKTOP_GB 0.6 + margin_gb 0.5)`,
   2.5 GiB at the default 6 GB, and the game warns once
   `The driver cannot report VRAM; assuming N GB` (`track_vram`).

**Freed bytes that do not show.** wgpu keeps freed memory in its blocks until a
block empties, so a dropped scan may not lower the reading; a later load usually
reuses it, which only a reading after that load can show (`ledger.rs`). `try_stuck_room` therefore lets one wanted scan at a time load into
that "stuck" room; if the next reading shows no reuse (`judge_try`), the
next try waits `StreamRules::free_wait_seconds` 30 s. Without it, one burst of evictions lost
that room, and the close-ups with it, for the rest of the run.

**Entering mode.** Until the curtain lifts, every admission leaves 0.5 GiB free
(`ledger.rs`): the world's own uploads raise the rest of the
game from 1.8-2.0 GiB at the first reading to 2.4 GiB on the 2060, and the
budget shrinks with them.

### 3.4 Surviving a render error

Bevy quits on any render error by default. `gt_stream::recover_from_out_of_memory`
(`plugin/recovery.rs`) is installed by `GpuScansPlugin` as the `RenderErrorHandler` and called
from the render sub-app's extract step:

1. `RenderTrouble::recovers` accepts an `OutOfMemory`, or a validation
   error within `ECHO_SECONDS` 2 s of the last recovery, and refuses a fourth
   recovery within `TROUBLE_SECONDS` 60 s (`MAX_RECOVERIES` 3).
2. Refused: log, `AppExit::error()`, `StopRendering`.
3. Accepted: reset the render world's `TextureCache`, call
   `GpuScans::out_of_memory` (`ledger.rs`) which drops every non-`Off`
   scan and adds `StreamRules::oom_squeeze_gb` 0.5 to `squeeze`, unload them,
   return `Ignore`. Stand-ins show; scans return as the smaller budget
   allows.

**Why not Bevy's full `Recover`.** The terrain, roads and scenery meshes are
render-only, with no copy left in the main world to upload again
(`plugin/recovery.rs`). Scans can be dropped because they reload from RAM. The cap
exists because an error that keeps coming back makes the screen flash.

### 3.5 Keeping big meshes out of shared slabs

`world::mesh_allocator_settings` (`world/mod.rs:335-355`, inserted into the
render app at `world/mod.rs:124-126`) caps shared vertex/index slabs at 128 MiB
and gives every allocation of 4 MiB or more its own buffer. Bevy grows a shared
slab 1.5x at a time while holding the old buffer, which ran a 6 GB card out of
memory at the default 512 MiB cap, and with the old 32 MiB threshold a 4 GB
T1200 ran out of memory while streaming sites. A scan in its own buffer is never
copied by a growth and is freed exactly when it unloads.

### 3.6 The GPU tier

Effects that scale with the GPU (so far the Golden Sphere's, section 6.9) read
one `TierLevel`: `Modest`, `Strong`, `Exceptional` or `Ultra`. `GpuTier`
(`gpu_scans/tier.rs`) holds the level and a `settled` flag.

| Step | Code | What happens |
|---|---|---|
| Assume | `GpuScansPlugin::build` (`streaming.rs`) → `GpuTier::fallback` (`tier.rs`) | Before any reading: `--gpu-tier` if given, else the level of `--vram` (6 GB without it, `Strong`) |
| Settle | `settle_gpu_tier` (`vram.rs`, `PreStartup`) → `GpuTier::settle_with` (`tier.rs`) | The first call only: a forced tier wins; else the card's size from the driver's reading (`VramReading::card`, the largest device-local heap), capped by `--vram`, with the adapter's ray-query feature (`WgpuFeatures::EXPERIMENTAL_RAY_QUERY` on `RenderAdapter`); else the fallback stays. Logs `GPU: effects at the Strong tier` |
| Read | `GpuTier::level` | `OnEnter(InGame)` builds what the level sizes; `Update` systems pick their branch by `run_if` |
| Say | `log_gpu_card` (`gpu_scans/vram.rs`, `First`, after `StreamSystems`) | With the first reading (`GpuScans::first_reading`): `GPU: a N GB card, effects at the X tier` |

`tier_for` (`tier.rs`) maps a size to a level: under `STRONG_GB` 4.75 GiB is
Modest, from there to under `EXCEPTIONAL_GB` 15 GiB Strong, above Exceptional;
a card with hardware ray tracing is Exceptional from `EXCEPTIONAL_RT_GB` 5.75 GiB and Ultra from 15 GiB. A 16 GB card without ray queries remains Exceptional.

**Why.**

- **The card's size, not the budget.** "The live budget drops whenever another
  program holds VRAM, which would judge a 6 GB card as a 4 GB one; the card's
  size does not" (`tier.rs`). The scan budget follows the live reading
  because it must; a look that changes with it would flicker between tiers.
- **Once.** `settle_with` changes nothing after the first call, so the pool's
  grid and the probe's faces, sized at entry, never meet a different level
  (`the_tier_is_decided_once`).
- **Thresholds in reported GiB.** "Drivers report a little under the size
  sold" (`tier.rs`): a 5 GB card reports about 4.9 GiB, hence 4.75; a
  16 GB card, 15. The user chose the sizes (a 5 GB card is the first Strong
  one, a 16 GB card without ray queries is Exceptional and with them Ultra).
- **Ray tracing as the class marker.** Exceptional costs no more than Strong
  where it matters: on the 6 GB RTX 2060 at the Sphere, 42 FPS against 38
  (one probe face a frame, the Sphere's shadow from its medium model). Hardware
  ray queries roughly mark that card's class (`tier.rs`); a 6 GB card
  without them (a GTX 1660) stays Strong
  (`a_six_gb_rtx_card_runs_exceptional_effects`). It is a heuristic: slower
  cards report ray queries too (an RTX 3050 6 GB, an RX 6500 XT, an Arc A380),
  so `settle_gpu_tier` logs `--gpu-tier strong` as the way back when ray
  tracing decided.
- **`--vram` caps the tier too.** Someone who limits the game to leave room for
  other programs gets the effects of that smaller card (`--vram 4` on a 16 GB
  card is Modest; `--vram 6` on a 16 GB RTX card is Exceptional).
- **`--gpu-tier` is for testing.** It forces the level whatever the card, so
  the Exceptional or Ultra path can be run on a 6 GB card. A forced tier does not enlarge the driver budget.
- **PreStartup, before the asset loads.** `settle_gpu_tier` runs before `OnEnter(InGame)`
  builds anything the level sizes. It takes `RenderDevice` as an `Option`, so an
  app without one settles on the fallback. Before Startup preloads, Ultra sets
  DefaultGltfImageSampler to 16x and the retained vehicle/repeating preloads
  request 16x instead of 8x; lower tiers keep the existing settings.
- **What the tiers cost** (RTX 2060, 1440p, end of the gpu-optimal-usage
  branch):
  - Away from the Sphere the three original tiers draw the same frame: GPU 20-22 ms at
    the crater junction at full clocks, the CPU's main app 11-13 ms.
  - At the Sphere, on the real display: Strong 38 FPS, Exceptional 42.
  - Measuring note: the log (`LogDiagnosticsPlugin`) keeps one view's value
    per pass name, so summing its pass times is not valid at the Sphere on
    Strong and Exceptional, where the probe cameras run the same passes.
    `GpuFrameTime` (section 3.6a) sums every view's and is.

### 3.6a The GPU governor

The tier says where quality starts; the GPU's measured time moves it. Code:
the template crate `gt_gpu` (`GpuGovernorPlugin`: measuring, the budget, the
judging and the map size) and Roadside's `render/governor.rs`
(`ShadowGovernorPlugin`, added by `RenderTuningPlugin`: the ladder, the start,
the Precision ceiling and reserve). The thresholds and bars below are
`gt_gpu`'s (`governor.rs` there).

```mermaid
flowchart LR
    TS["RenderDiagnosticsPlugin<br/>pass timestamps"] --> STORE["DiagnosticsStore<br/>render/&lt;pass&gt;/elapsed_gpu"]
    STORE -->|"gt_gpu<br/>(Update)"| GFT["GpuFrameTime<br/>ms, fresh"]
    CPU["main app CPU time<br/>First..Last"] --> BUD["frame_budget_ms"]
    MON["Monitor refresh,<br/>PresentMode, --target-fps"] --> BUD
    GFT --> GOV["gt_gpu governor<br/>GpuQuality"]
    CAP["cap_shadows (PreUpdate)<br/>QualityCeiling"] --> GOV
    GOV -->|"QualityStepped"| RES["hold_precision_room<br/>(PostUpdate)"]
    BUD --> GOV
    GOV -->|"level changed"| MAP["gt_gpu sizes<br/>DirectionalLightShadowMap"]
    GOV -->|"level changed"| FIT["fit_view_to_zoom<br/>ShadowLevel::cascades_at"]
```

| Step | Code | What happens |
|---|---|---|
| Measure | `gt_gpu`'s `GpuFrameTime` (Update, `GovernorSystems`) | The newest frame's top-level `elapsed_gpu` spans summed, every view's (the Sphere's probes store one value each under the same name at the same instant); `fresh` once per reported frame |
| Budget | `gt_gpu::frame_budget_ms` | `--target-fps` if given; else the primary monitor's refresh interval under vsync, never shorter than 60 FPS's (60 FPS where unknown or without vsync), lengthened to the main app's CPU time up to twice it |
| Judge | `gt_gpu`'s governor (Update, `run_in` `InGamePhase::Running`, not with `--gpu-tier`'s `pin`) | 1 s windows of GPU time and of the whole frame (`Time<Real>` delta) / budget; 5 under 0.85 with frames on time (within `FRAME_ON_TIME` 1.1) step up, 2 over 1.0 step down; the second after a step is dropped; a failed level is barred 60 s, doubling to 8 min |
| Apply | `gt_gpu` (PostUpdate, on `resource_changed::<GpuQuality>`), `fit_view_to_zoom` (`player/camera.rs`) | The map size (the rung's `shadow_map_size`); the cascades from `LADDER[level].cascades_at(distance)` |
| Start | `start_shadows` (Startup) inserts `QualityStart` (`quality_start`), applied by `gt_gpu` in `PostStartup`; `grow_point_maps_on_ultra` (Startup) | `start_level`: Balanced on Modest and Strong, High on Exceptional, Extended on Ultra; Ultra sets 2048 px point maps instead of 1024. No start is Precision, so no reserve is owed at start |
| Ceiling | `quality_start`, `cap_shadows` (PreUpdate, any phase; writes `QualityCeiling` only on a change), `GpuScans::extra_room` | Extended (4 × 4096, reach 1.5) except Ultra, which may climb to Precision (4 × 8192, reach 2.0) only with live budget for growth of D32 arrays (256 MiB per layer, four layers per directional light), scans pending at the reading plus subsequent admissions and size growth, and margin |
| Reserve | `hold_precision_room` (PostUpdate, on `QualityStepped`), `GpuScans::reserve_extra`, `resident_budget`, `budget` | Reserve growth between readings in the step's frame before any scan admission in Last: twice the largest possible array, for a new array and another descriptor allocation (e.g. headlamp toggle). Include hidden shadow-enabled spots and at least one directional light (sun/moon handoff), e.g. six spots need 10 + 10 layers = 5 GiB. Sleeping probe cameras may retain expired arrays; the reserve does not bound all live allocations. Constrain even a stale scan budget by measured headroom; apply the reserve to prefill, eviction and stuck-free retries. A landing or eviction cannot credit room against an older reading. If the reserve fails (a scan measured larger since `cap_shadows` found the room), lower the ceiling to Extended and warn: `gt_gpu` steps back the next frame. |
| Memory pressure | `GpuScans::apply_reading`, `live_budget`, `cap_shadows`, `hold_precision_room`, `release_extra` | Driver usage includes retained arrays; the measured non-scan peak contracts the scan budget and the existing eviction path frees unwanted resident scans. Recheck growth room every frame at Precision, even without fresh timing or outside Running. If it no longer fits (including measured use plus margin exceeding the budget), lower the ceiling to Extended: `gt_gpu` steps down that frame and bars Precision for 60–480 s. Keep the reserve until a fresh live scan budget is applied after downgrade. More allocations before a reading can still cause an overshoot. |

**Why.**

- **GPU time, not utilization.** Under vsync (the game sets no present mode:
  `AutoVsync`) a frame that needs 20 ms waits for the next 16.7 ms refresh,
  and utilization reads 60% on a GPU with no time to spare. The timestamps
  say how long the GPU worked.
- **Only top-level spans.** Nested spans sit inside their parent; counting
  both would double them (`gt_gpu`'s `a_frame_sums_its_top_level_passes_gpu_time`).
  Passes Bevy does not time (the game's own fog and cut passes) are left out,
  one reason the up threshold is 85% and not 100%.
- **The CPU's frame lends the GPU its time.** With pipelined rendering the
  frame takes the longer of the CPU's and the GPU's; GPU work inside a
  CPU-bound frame costs nothing. Capped at twice the target, so a loading
  hitch never reads as headroom.
- **Headroom needs frames on time.** Shadows are not only GPU work: each
  cascade's casters are culled, extracted and queued on the render thread.
  The budget already stretches to the main app's CPU time, so frames later
  than it are held up by the render thread or presenting, which more shadows
  would only load further. A window with GPU headroom but late frames holds
  the level (`gt_gpu`'s `a_frame_late_for_another_reason_does_not_step_up`). Under the
  playtest X server (frames paced at about 30 ms) this keeps the default
  60 FPS budget at the starting level; `--target-fps 30` shows the climb.
- **Knobs without pipelines.** The cascades are uniforms and the map a
  texture in Bevy's per-frame cache, so a step costs one allocation; MSAA,
  filtering or HDR would specialize and compile every material's pipeline.
- **The tier stays.** The Sphere's effects spawn cameras and pipelines on
  entering the Zone; switching tier mid-run is the hitch the governor avoids.
- **Pinning for A/B.** `--gpu-tier` both forces the tier and stops the
  governor, so a forced run draws exactly the tier's starting look. Ultra only sharpens: its Sphere and anomaly effects are identical to Exceptional.

### 3.7 Constants

| Constant | Value | Where |
|---|---|---|
| `DEFAULT_VRAM_GB` | 6.0 | `launch.rs:10` |
| `RamFillPlugin::reads_in_flight` | 4 | `gt_stream` `plugin/ram.rs` (default) |
| `RamFillPlugin::headroom_bytes` | 4 GiB | `gt_stream` `plugin/ram.rs` (default) |
| `StreamRules::keep_seconds` | 120 | `gt_stream` `ledger.rs` (defaults; pinned by `gpu_scans.rs`) |
| `UPLOAD_LEAD` | 40 m | `gpu_scans.rs` |
| `StreamRules::margin_gb` | 0.5 | `gt_stream` `ledger.rs` |
| `DESKTOP_GB` / `GAME_VRAM_GB` | 0.6 / 2.4 | `gpu_scans.rs` |
| `StreamRules::bytes_per_file_byte` | 1.65 | `gt_stream` `ledger.rs` |
| `StreamRules::headroom_gb` | 0.5 | `gt_stream` `ledger.rs` |
| `StreamRules::prefill_lead` | 500 m | `gt_stream` `ledger.rs` |
| `StreamRules::free_wait_seconds` | 30 | `gt_stream` `ledger.rs` |
| `StreamRules::oom_squeeze_gb` | 0.5 | `gt_stream` `ledger.rs` |
| `READ_EVERY` / `READ_EVERY_RESERVED` | 1 s / 0.25 s | `gt_stream` `budget.rs` |
| `STRONG_GB` / `EXCEPTIONAL_GB` / `EXCEPTIONAL_RT_GB` | 4.75 / 15 / 5.75 GiB | `tier.rs` |
| `MAX_RECOVERIES` / `TROUBLE_SECONDS` / `ECHO_SECONDS` | 3 / 60 / 2 | `gt_stream` `plugin/recovery.rs` |
| `UP_BELOW` / `DOWN_ABOVE` (share of the frame budget) | 0.85 / 1.0 | `gt_gpu` `governor.rs` |
| `WINDOW_SECONDS` / `UP_WINDOWS` / `DOWN_WINDOWS` | 1 s / 5 / 2 | `gt_gpu` `governor.rs` |
| `FRAME_ON_TIME` (share of the frame budget) | 1.1 | `gt_gpu` `governor.rs` |
| `SETTLE_SECONDS` / `RETRY_SECONDS` / `RETRY_MAX_SECONDS` | 1 / 60 / 480 | `gt_gpu` `governor.rs` |
| `DEFAULT_TARGET_FPS` | 60 | `gt_gpu` `governor.rs` |

### 3.8 Invariants

- Load streamed UHD scans only through `GpuScans` and `assets::uhd`. The
  always-shown stalker and checkpoints are the exception and load from
  `assets/` (`player/mod.rs:236`, `cordon.rs:499`).
- Ask every frame before `Last`; show only while `scene()` is `Some`; despawn
  the instance when it turns `None` (that is when the GPU frees it).
- Never call `Mesh::attributes()` on a scan mesh after extract; use
  `try_attributes()` (`gt_stream`'s `plugin/residency.rs`).
- Only the five core PBR maps are tracked (`gt_stream`'s `material_images`). Enabling a
  `bevy/pbr_*_textures` feature would bind images the residency check never
  waits for.
- `GpuScans` uses `Time<Real>`, which does not pause; callers gated on
  `InGamePhase::Running` stop asking while paused, `stream_full_sites` (in
  `PreUpdate`) does not.
- On the web build there is no RAM source, no estimate and no prefill; `uhd()`
  returns the plain path (`assets/mod.rs:282-286`).
- The tier comes from the card's size, decided once; no effect reads the live
  budget to choose its look.

## 4. Saved progress

`SavePlugin` (`save/mod.rs`) keeps only the player's progress; the world itself
is rebuilt from fixed seeds every run, so nothing else needs saving. The menu
that loads, saves and deletes is `ui/saves.rs` (section 2.3 for the splash).

```mermaid
sequenceDiagram
    participant M as ui/saves.rs (menu)
    participant U as Update (InGame)
    participant P as StateTransition / PostUpdate
    participant L as Last (InGame)
    participant F as saves/*.txt
    M->>F: slots::list over gt_save's SaveSlots (newest saved first, unreadable last)
    M->>U: splash: SavedProgress, then AppState::InGame
    M->>U: in the Zone: LoadSave(Progress)
    P->>P: begin_load (PostUpdate): PendingLoad, InGamePhase::Running
    P->>U: apply_load (StateTransition, after the resume): Respawn, SavedProgress
    U->>U: every Respawn reader clears what the save replaces
    P->>P: restore_progress (PostUpdate): survey, clock, stalker, car, carrier, found, remains, Chapter, Finished
    M->>L: SaveTo(Player(n)) from the F5 list
    L->>L: request_danger_autosave: SaveTo(Autosave) after danger
    L->>L: gt_save request_autosave (OnAppExitSystems): SaveTo(Autosave) every 60 s, on AppExit
    L->>F: gt_save save: snapshot (take_snapshot), write slot.tmp, sync, rename over the slot
    L-->>U: Saved(slot) message, HUD notice
```

- **Slots**: `autosave.txt` and `save-1.txt` to `save-6.txt` in
  `<data>/roadside-picnic/saves/`, kept by the template's `gt_save`
  (`SavePlugin::new("roadside-picnic", ProgressCodec, snapshot, AppState::InGame)`
  with `autosave_every` 60 s, not `from_args`: the splash's menu reads `--new`
  and `--continue`). `gt_save::SaveSlots` lists (by file time) and deletes;
  `save/slots.rs` is Roadside's view: `list` decodes each file and sorts by
  the date written in it (ties in slot order), `newest`, and `migrate` (the
  old single `progress.txt` becomes the autosave; `Startup`, before `gt_save`
  first touches a slot). `ProgressCodec` (`save/progress.rs`) is the
  `SaveCodec` over `to_text` / `from_text`.
- **Format** (`save/progress.rs`): header `roadside-picnic progress 2`, then
  `saved <unix seconds>`, `hours`, `stalker x y z`, `car x y z yaw`, optional
  `carrier x z yaw`, `found`, any `remains <id> <kind> <anomaly> <of> <x> <z>
  <yaw> [shape...]` (the `RemainsLog` of `zone/remains.rs`, capped at 24
  victim groups, youngest ids kept; the `carcass` and `scrap` bodies of
  taken mutants and machines capped apart, per anomaly and in the Zone;
  seeded environmental hints are never serialized),
  `fallen <slot>...` (mutants taken for good), `chapter1 done|epilogue`, `chapter4 done` and `finished`,
  and `surveyed` as a 0/1 string. Remains lines are partitioned out before the
  ordered fields and read wherever they stand; a damaged one is dropped alone
  (a lost group of remains must not cost the save), so it never makes the slot
  unreadable, and a save without any writes back byte for byte. A v1 file (no `saved`, no `finished`) still
  reads, dated in the lists by its modification time (`slots::dated`), as
  does a v2 one from before Chapter 4 (no `chapter4 done`, so not done); a chapter that stands done is inserted into `finished` on reading. A wrong
  header, a non-finite number or a parse error, like a file that is not UTF-8
  or can't be read at all, makes the slot "Unreadable save" (`slots::decoded`),
  listed but not loadable; only a missing file leaves the slot out.
- **Why a load is a respawn**: "every `Respawn` reader (most run only in
  `InGamePhase::Running`) clears what the load replaces in the same frame";
  `begin_load` resumes first, and `restore_progress` runs after them in
  PostUpdate in `RestoreProgress`, "so the respawn's hangar spot never wins".
  Dressing reconciles saved props after that set and before transform
  propagation. `apply_load` runs in
  `StateTransition` after `StateTransitionSystems::EnterSchedules`: in the
  frame the game resumes, before its Update, so the old game runs no frame
  between choosing a load and its respawn (in PreUpdate, gated on Running, it
  waited a frame for the resume and let one through); `begin_load` runs in
  PostUpdate so a load written anywhere in Update is taken that frame. A new `Respawn`
  reader must run in Update. Anomalies found after the save are unfound
  (`restore_discoveries`, guarded by `Ref::is_added` against a find made
  that frame), and the map rubs out their pencil marks (`pencil_found`).
- **Why saving waits for a restore**: while `SavedProgress` or `PendingLoad`
  exists, `hold_autosave_while_loading` keeps `gt_save::AutosaveHold` on (no
  minute, no quit save), `request_danger_autosave` does not run, and
  `snapshot` declines any other `SaveTo`; an early save or quit would
  otherwise overwrite a slot with a fresh world. The hold is never used for
  death or a cut scene: the minute and the quit save still write then.
- **Why a dead car's save looks ahead**: the quit autosave runs in `Last`
  during the splash, before an ordinary `Respawn` replaces a wrecked car at
  the hangar. `take_snapshot` records that same yard pose and intact car
  condition without changing the live fleet or its `WreckLog`. A Chapter 4
  death with a retry save follows the walk-save policy instead; without one,
  the walk falls back to the ordinary respawn.
- **The danger autosave** (`save/autosave.rs`): `watch_danger` (Update,
  Running) sets `Autosave.pending` on a close pass (`close_pass`: within twice
  an anomaly's radius, then 30 m beyond it, a cluster once), a Perimeter
  crossing (`crossed`, by `in_zone`), neither while `Chapter::in_progress`,
  and on `Chapter::done` turning true. `request_danger_autosave` writes when
  `autosave_allowed` (not `Dead`, `CutScene::Off`); a write made while blocked
  leaves the trigger owed. A move of over 50 m in one frame
  (`TELEPORT_METERS`: a respawn, a load) starts the watch over. **Why by
  position, not by `Respawn`**: a load restores the stalker in PostUpdate,
  after the watch has looked at where they were, so a reset on the message
  saw the old spot and counted the restore as a crossing.
- **What the save does not record** settles on `SaveRestored`, written by
  `restore_progress`: `run_rescue` drops the helicopter's whole errand and
  flies home (`call_off`), and `berth_on_restore` (`story/mod.rs`) berths
  the chapter's galosh when the restored chapter is not done, and
  `end_on_restore` and `keep_arthur` (`story/expedition/`) end a walk under way
  and put Arthur at the door. A save with no carrier parks a taken one in its
  bay (`Carrier::park`).
- **Why a save made on Chapter 4's walk is the walk's start**
  (`save::on_the_walk`): the walk is lost if the game stops, and a death loads
  the newest save, so a save made under way must not be a half-walked state.
  It is written with Red at the Borscht's door, `chapter_four` false and the
  clock's hour kept; `restore_progress` sets `Walk::starting()` or
  `Walk::finished()` from the flag, never a leg. `chapter_start(4)` is the same
  place at 22:30 for a replay from the load list (section 10.3a).
- **Why a stalker saved at the wheel comes back on foot** (`Seat::beside`):
  "the stalker comes back standing beside what they drove".
- **Why write-then-rename**: "a crash never leaves half a file". `gt_save`
  syncs the new file to disk before the rename, so a power cut also leaves the
  old text or the new; the folder is not synced, so one just after saving may
  still bring back the old save.
- `--new` starts a new game without reading any save; the next autosave
  overwrites the autosave slot. Quitting from the splash never saves. The web
  build saves nothing (`Unsupported`).

## 5. The ground: terrain, water, roads and the landscape

### 5.1 `Terrain` is a function, not a mesh

`Terrain` (`world/terrain.rs`) holds the `roads: RoadNetwork` and one
cache, `ground: OpenGround` (below). Every height, depth, slope and mask is evaluated as pure math at
the moment it is asked for: "Pure math until `Terrain::build_grid` is called — insert as
a resource so any system can sample the ground" (`terrain.rs:97-98`);
"everything is deterministic — same seed" (`terrain.rs:6`, `SEED` =
`0x1972_2016` at `:64`). `init_resource::<Terrain>()` (`world/mod.rs:127`)
builds it at app build time on the main thread; only the road network costs
anything to construct (`Terrain::new`, `terrain.rs:105-109`).

**Why a function.** The same answer is needed by the async landscape build, the
streamed 2 m tiles, collision, pathfinding, wildlife routes, scenery scatter,
the ramp cut images and every test, on any thread, with no shared mutable state
but one write-once cache: `gt_terrain`'s `OpenGround` (`ground`, cut by
`RINGS`), which keeps the 2 m detail mesh's vertex heights of each playable
tile, a `OnceLock` per tile behind an `Arc` that every clone shares. A tile is
filled when `build_grid` builds its detail mesh (`OpenGround::tile` has the
heights at hand) or else on the first `mesh_patch` read
(about 10 ms a tile); a click's search reads tens of thousands of these
vertices, at about 2 µs a sample (precalculate once).
`Terrain` is `Clone`, so a worker gets its own copy (`landscape.rs:127`) or an
`Arc` (`scenery.rs:222-248`).

### 5.2 The height stack

```mermaid
flowchart TD
    Q["height_at x, z"] --> LH["land_height, terrain.rs:216"]
    LH --> S1["1 sited_height: landform + site foundations"]
    S1 --> S2["2 roads: lerp to road level by mask"]
    S2 --> S3["3 wetlands: min with lake bed, marsh mud, seabed"]
    S3 --> S4["4 diorama ground overrides, ramp re-applied"]
    S4 --> S5["5 hangar yard: lerp to hills at BASE"]
    S5 --> S6["6 minus the crawl hole"]
    LF["landform_height: hills, ridge mountains, bald hill, marsh dip, quarry benches"] --> S1
    FD["sites::foundation: level pads, blurred relief margins, train pad, town"] --> S1
```

`land_height` (`terrain.rs:216-242`), in order:

1. **`sited_height`** (`:514`): `landform_height` (`:524-552`, regional hills x
   lowland, the Zone's mountains, frontier relief, the bald hill gaussian, the
   marsh dip, the quarry's benches, lip and floor noise) lerped toward
   `sites::foundation` (`sites.rs:868`) by the foundation's weight.
2. **Roads**: `h = lerp(h, road.height, road.mask())` (`:221-224`).
3. **Wetlands**: `Wetlands::soil_height` takes the minimum with the lake bed,
   marsh mud and coast seabed (`:225`, `hydrology.rs:25-29`).
4. **Dioramas**: `sites::diorama_ground` overrides `h` outright inside a scan
   that carries its own ground, so roads and water vanish there; only a `Ramp`
   sample is applied again on top (`:226-233`). "A diorama's own ground hides
   every road but a ramp, which is cut into it (or built up on it)" (`:226-229`).
5. **Yard**: `lerp(h, hills(BASE), base_mask)` (`:236-239`).
6. **Crawl hole**: minus `cordon::hole_depth` (`:241`).

**Why roads are graded over `sited_height` and not `land_height`.** The road
levels are baked once, in `RoadNetwork::new`, from the landform plus the
foundations (`terrain.rs:105, 512-513`). A spur therefore meets a building pad
or a diorama's front edge exactly, and the road never sees the wetlands, the
dioramas or the yard, which come after it in the stack.

### 5.3 Which query to use

| Query | Where | Answers | Use it for |
|---|---|---|---|
| `height_at(x, z)` | `terrain.rs` | The analytic surface | Building other fields, scatter, tests |
| `mesh_height_at(at)` | `terrain.rs` | The rendered triangles: 2 m inside 1,792 m, 8 m or 16 m beyond, with the same anti-diagonal split as the index buffer (`[a, c, b, b, c, d]`, built in `gt_terrain`'s `OpenGround::tile`) and the same edge stitching (`Rings::vertex_height`, in `gt_terrain`) | Feet, wheels, clicks, the camera, pads, the cut images |
| `water_depth_at(x, z)` | `terrain.rs` | `Wetlands::depth(land_height)`, clamped at 0; 0 without the land's height where `Wetlands::deepest` is not positive (all but the pools, the lake and the coast) | Walking, driving, routes, scatter |
| `can_wade(from, to, depth)` | | Whether a move stays in shallow enough water | `move_player`, vehicles |
| `normal_at(x, z)` | `terrain.rs` | Central difference, e = 0.25 m | Slope tests, grounding |
| `mesh_patch(box)` → `MeshPatch` | `terrain.rs` | The 2 m vertices of a box, read from `OpenGround`'s fine-tile cache (`MeshPatch` wraps `GroundPatch`); `grade_at` is the slope of the triangle under a point, `height_at` the rendered height there (what `mesh_height_at` gives, where `covers`), `steep_rims` the steep triangles bordering gentle ones | The route planner's per-mover grade limits and its solids' ground; the locator ring |
| `small_mesh_patch(box, limit)` | `terrain.rs` | `mesh_patch`, unless the box holds more than `limit` vertices or leaves the detail tiles | The locator ring (4096 vertices) |
| `woodland_at`, `surface_weights_at` | `terrain.rs` | Masks from roads, base, quarry, ash and slope | Vegetation, terrain vertex colours |
| `road_mask` | | The road's blend at a point | Exposure, grading, clearances |

**Why `mesh_height_at` exists.** The movers stand on the rendered mesh, and
`height_at` between its vertices misses where a triangle spans a bank's foot,
by up to 4 m (`doc/world-reference.md:57-58`). The ramp cut follows it for the
same reason: `height_at` differs by up to 0.11 m on the bed and by metres on the
banks (`doc/world-reference.md:476-480`).

### 5.4 Tiles and LODs

```text
Playable world   3,440 m square (HALF_SIZE 1,720)          terrain.rs:15-17
Ground tile      128 m, 64 cells, 2 m spacing              terrain.rs:19-22
Playable tiles   -14..14 (TILE_RADIUS 14)                  terrain.rs:20
Scenic tiles     -16..16 at 8 m (DISTANT_SPACING)          terrain.rs:23, 27
Horizon tiles    512 m at 16 m, -9..9 minus the inner block terrain.rs:24-28
Detail radius    2 tiles around each anchor                landscape.rs:46
```

`build_grid(grid)` (`terrain.rs`) turns a `TerrainGrid`
(`detail`/`distant`/`horizon`) into a mesh. `gt_terrain`'s `OpenGround::tile`
does the geometry and `build_grid` adds the game's own vertex data:

1. `tile` samples a (cells+3)² halo, each sample the height and the vertex's
   `Wetlands`;
2. on a tile edge between coarse vertices the vertex comes back with a `Stitch`
   (the two coarser neighbours' heights and samples): `build_grid` lerps their
   water depth, marsh and flow the way the height is lerped;
3. normals from the halo; edge vertices of coarse tiles use 2 m differences, so
   every LOD agrees on the seam (both in the crate);
4. vertex colours `[exposed, wetness, ash, variation]` from
   `surface_weights_at`, "shader data, not a tint", with the vertex's own
   `Wetlands` even where it is stitched, then `into_mesh` and the colour
   attribute;
5. `u16` indices, so a grid may not exceed 255 cells a side.

**Why stitch.** "A shared lattice and normal halo make neighboring chunks meet
exactly" (`:321`); "intermediate land and water vertices share the straight
segments of the coarser tile" (`Rings::stitch`, in `gt_terrain`). The cost: near tiles stitch their edges
at 8 m, so a narrow road in a deep cut or fill dips where it crosses a tile
edge. Keep pits and steep relief back from roads.

### 5.5 Building and streaming the landscape

```mermaid
sequenceDiagram
    participant S as Startup
    participant P as AsyncComputeTaskPool
    participant A as Assets
    participant L as Splash
    participant W as OnEnter spawn_world
    participant U as PreUpdate
    S->>P: prepare_landscape spawns one task with a Terrain clone
    S->>A: add_async wraps it as a Landscape asset
    S->>L: handle pushed into PreloadedAssets
    P-->>A: scenic and horizon meshes, water, fog field, per-tile scenery
    L->>W: loaded, then a key press
    W->>W: upload meshes and the fog image
    W->>W: spawn tiles, GroundLod near=false, water children, reeds, stones, canopies
    loop every frame
        U->>U: stream_ground_detail
        U->>U: tiles past 2 revert to their 8 m mesh at once
        U->>U: the one nearest tile within 2 builds its 2 m mesh
    end
```

1. `prepare_landscape` (`landscape.rs:120`) spawns one sequential task
   (`:127`):
   - scenic tiles -16..16 at 8 m: `build_grid(distant)`, `fog.add_tile`
     (`:136`), and for the playable tiles `scenery::build_tile` (sites,
     reeds, stones) and `water::build_tile` (`:131-155`);
   - horizon tiles (`:157-175`).
2. `server.add_async(...)` (`:184`) wraps the task as a `Landscape` asset
   (`:108-115`); its handle goes into `PreloadedAssets` (`:185`), so the splash
   waits for it like a file (inferred: that is why it is an asset at all).
3. `spawn_world` (`world/mod.rs:405`) calls `landscape.upload`
   (`landscape.rs:190`), inserts `gt_atmos::FogField` (`world/mod.rs`, the fog field's texture) and
   `Scenery`, and spawns everything under one `WorldRoot` (`landscape.rs:206`).
   Ground tiles are `NotShadowCaster` while they show the distant mesh.
4. `stream_ground_detail` (`landscape.rs:50-88`) swaps **one** tile per frame
   to its 2 m mesh, nearest an anchor first, building it synchronously; tiles
   leaving the radius revert at once to their cached distant handles. "New
   ones switch one per frame, nearest an anchor first, since each mesh is built
   on this thread" (`:48-49`). That change took a walk's worst frame from 180 to
   23 ms on the RTX 2060 (commit `374be19`).

**Anchors.** `StreamAnchor` (`world/mod.rs:275`) is on the stalker (required by
`Player`) and on the camera's `Ears` while zoomed under `DETAIL_ZOOM` 250 m
(`player/camera.rs:35, 316-322`). `anchor_tiles`, `neighborhoods` and
`anchor_distance` (`world/mod.rs:283-318`) are the shared helpers every streamer
uses. `ViewFocus` is on `Ears` and is what the fog layers follow.

### 5.6 Water

`water::build_tile` (`water.rs:69`) clips each ground triangle against depth 0
and fan-triangulates the wet part, all at `WATER_LEVEL` -3.0
(`hydrology.rs:9`). The vertex colour carries `[depth, marsh, flow.x, flow.y]`
(`water.rs:110`), which `water.wesl` turns into three ripple layers, a depth
tint, foam and a Fresnel alpha (`water.wesl:27-43`). "Clip the flat surface
against the same triangles that draw the riverbed" (`water.rs:68`), so the shore
line is exactly the mesh's. There is no river: the water is the marsh pools, the
eastern lake basin and the sea beyond the map edges (`hydrology.rs:1-3`).

### 5.7 Roads

```mermaid
flowchart LR
    R["ROUTES, roads.rs:139"] --> T["tracks, roads.rs:279"]
    D["one drive per landmark"] --> T
    RB["railway bed, 48 m runs"] --> T
    RP["quarry_ramp and crater_ramp"] --> T
    T --> G["graded_track: land levels, or a ramp's constant grade + 24 m crest"]
    G --> N["RoadNetwork::new: one Leg per segment, binned per 128 m tile"]
    N --> H["Terrain height stack, step 2"]
    N --> M["surface_texture: RGBA8 world mask, 1.5 texels per m"]
    M --> SH["terrain.wesl: gravel, ruts, tar, old asphalt"]
    N --> F["leg_frame: R16Uint leg index + leg table"]
    F --> SH
```

- **`tracks()`** (`roads.rs:279-295`) gathers `ROUTES` (`:139-217`), a drive to
  each landmark's junction (except the Quarry's and the Golden Sphere's,
  `:285`), the railway bed (`:266`) and the two `Ramp` tracks (`:291-292`).
- **`graded_track`** (`:379-431`) takes the land's level at each vertex. A ramp
  instead falls at one constant grade from its entrance (its second point) to
  its last point, with a 24 m parabola (`CREST_LENGTH`, 1 m steps) rounding the
  break. Left sharp, "it launches a car at full throttle off the entrance"
  (`:373-378`).
- **`RoadNetwork::new`** (`:434-483`) makes one `Leg` per segment (start,
  direction, length, two levels, `Surface`, box padded by the shoulder) and
  files it in every 128 m tile its box touches. `sample_legs` (`:493-514`)
  picks the leg with the smallest `distance / shoulder`.
- **`Surface`** (`:73-87`): `Dirt`, `Asphalt` (the old broken roads), `Street`
  (New Harmont), `Ballast` (the rail bed), `Ramp` (a pit's haul road), each
  with its bed half-width and shoulder.
- **The mask** (`surface_texture`, `:545-561`) is one world-space `Rgba8Unorm`
  image over the network's bounds; town plaza texels are forced to tar
  (`:543-546`). "A world-space mask keeps the same road width across coarse and
  fine terrain tiles" (`:516-517`). `mask_grid` (`:518`) and `each_texel` (`:525`)
  give the mask and the leg frame one grid (`MASK_TEXELS_PER_METRE`, 1.5).
- **The leg frame** (`leg_frame`, `:568`) lays the Zone's old road kit along
  the roads. Every `Asphalt` leg is also listed in `asphalt` (`:319`), with its
  `route` distance from the start of its track (`:303`) and `id`, 1 + its row
  (`:305`; 0 is no leg). It returns an `R16Uint` image naming the nearest
  asphalt leg within its shoulder per mask texel, and an `Rgba32Float` table,
  2 x N texels: (start, direction) and (length, route). The shader compares the
  texel's leg with its route neighbours (`continues`: the next leg's route is
  this one's plus its length) so the strip's along coordinate runs on unbroken
  across a bend. Tests: `leg_frame_marks_asphalt_and_nothing_else`,
  `leg_route_distance_is_continuous_across_a_bend`,
  `leg_index_names_the_nearer_leg_at_a_fork`.

| Surface | R gravel | G ruts | B tar | A old asphalt |
|---|---|---|---|---|
| Dirt | `smoothstep(7.5, 4.6, d)` | `ruts(d)` | 0 | 0 |
| Ramp | `smoothstep(4.2, 2.8, d)` | `ruts(d)` | 0 | 0 |
| Asphalt / Street | `smoothstep(8.2, 6.2, d)` | 0 | `smoothstep(6.4, 5.4, d)` | B for Asphalt, 0 for Street |
| Ballast | `smoothstep(4.4, 2.6, d)` | 0 | 0 | 0 |

**Invariants.** A road leg must join a real route vertex, keep under the grade
and water limits tested in `roads.rs`, and avoid site pads. Crossing routes with
different end levels make the nearest leg win abruptly; prefer a turnout.

### 5.8 The terrain shader

`TerrainMaterial` is `ExtendedMaterial<StandardMaterial, GroundLayers>`
(`terrain_material.rs:27-74`). Bindings: grass maps 100/102/103 (101 the shared
sampler), earth 104-106, the road mask 107, its bounds 108, the fog settings
109, asphalt 110-113, rock 114-116, the old road kit's albedo, normal and
height 117-119, the leg index 120 (`u_int`), the leg table 121 (unfilterable
float) and the old road band 122 (`old_road_band`, `terrain_material.rs:130`:
where the band starts and ends in x, the strip's period and width). The base
material has `fog_enabled: false`
(`:96-97`): the shader applies distance fog itself.

```mermaid
flowchart TD
    V["vertex colour: exposed, wetness, ash, variation"] --> N["facet normal from dpdx, dpdy"]
    N --> ST["steep = smoothstep 0.3 to 0.42 of 1 - n.y, about 46 to 55 deg"]
    ST --> TW["triplanar weights, abs n to the 4th"]
    ST -->|"steep above 0"| RK["rock layer: 3 planes, stochastic, 3.5 m"]
    TW --> GE["grass and earth, warped and rotated UVs, height maps"]
    GE --> EX["exposed earth from biome and noise"]
    EX --> PX["shallow parallax"]
    PX --> AL["albedo: moss to stone by exposed"]
    RK --> AR["mix in rock by steep"]
    AL --> AR
    AR --> RM["ash, then road mask: gravel, ruts, tar"]
    RM --> OA["old asphalt: grain, cracks, 12-step relief march"]
    OA -->|"Zone, 20 to 35 m in"| OK["old road kit: leg frame, strip, staged wear"]
    OK --> WT
    OA --> WT["wetness, alpine tint, snow, variation"]
    WT --> PBR["roughness, AO, normals"]
    PBR --> LT["PBR lighting"]
    LT --> FG["distance fog times the low-ground mask"]
```

The fragment (`terrain.wesl:615-825`):

1. **Slope.** A facet normal from screen derivatives (`:626-628`) decides
   `steep` (`:630`); the projection normal blends toward the facet by `steep`
   but keeps the smooth heading (`:631-635`). Lighting keeps the smooth normal:
   "lit by the facets, the ground would show its triangles" (`:624-625`).
2. **Rock** (`rock_layer`, `:639-641`) only where steep, gated on the smooth
   slope: "a facet's own slope would be sharper but flips triangle by triangle
   on rough hillsides, a checkerboard of rock" (`:96-97`). Triplanar so quarry
   walls do not stretch (`:472`).
3. **Grass and earth** (`:642-673`) with patch-noise warp, two rotations, a
   parallax slide and a moss-to-stone mix by exposure. The maps, the tile
   sizes, the warp and the slide depend on the surface detail: classic samples
   the 128 px swatches at 2.3 m and 1.8 m a repeat (warp 1.9 m and 1.7 m, slide
   0.07 m); procedural samples the baked `grass` and `soil` sets (3 m, warp
   1.3 m for both (more than 2.67 m folds the maps: the value noise over 4 m
   cells has a slope of 0.375 m per metre), no slide, `ground_scale()`), whose normals have y up the
   texture, so `ground_gradient` flips it. Same bindings 100-106 either way:
   `GroundLayers::draw_ground_at` (`terrain_material.rs`) picks the six
   handles by `assets::ground_maps(detail)`, at build and again from
   `sync_surface_detail` when the preset moves the detail. Both sets take
   today's swatch's mean albedo, G scale and B mean (`sets.rs` `SOIL`, `GRASS`),
   so the patch blend (`earth_height - grass_height`), the gloss and the tone
   stay. The rest of the fragment (mud, roads, rain) reads `earth` as before; mud
   gets the soil's pebbles in its grain until its own set (`mud`) comes.
4. **Roads** (`:677-704`): the world mask at the fragment's xz; old asphalt is
   a stochastic grain, crack decals and a 12-step relief march. In the Zone
   `old_road_wear` (`terrain.wesl:243`) rises from 0 at 20 m inside the
   Perimeter to 1 at 35 m, and `old_road` (`:388`) paints the retired road
   kit there: `old_road_legs` (`:285`) picks the texel's leg or a route
   neighbour by the side of the bend's bisector a point lies on
   (`past_bend`, `:280`) and blends their frames within `OLD_ROAD_BEND` of it,
   `strip_uv` (`:336`) maps across and along the road into the strip (with
   explicit gradients, so the modulo seam keeps its mip), `kit_hit` (`:374`)
   takes one parallax step near the camera, and two-octave noise under the
   wear lets the kit in, low spots first. Its gaps show the bare ground;
   today's grain modulates it only under 16 mm per pixel. One parallax step
   instead of a march: it looked the same in the playtest for one fetch.
   Under `SURFACE_PROCEDURAL` the grain maps are the baked `asphalt` set
   (conditional consts `ASPHALT_TILE` 2 m and `GRAIN_DEPTH` 6.8 mm, kept equal to the
   recipe by a test; `asphalt_roughness` and `asphalt_polish` read its roughness
   and its A channel, `OldAsphalt.crack` and `.polish` carry what the rain needs),
   and the bald's mud is `mud_ground` (`mud` set, bindings 126-128, puddles by
   `surface_weather.y`; classic keeps its block as the function's other variant).
   `GroundLayers::set_detail` loads those sets' handles with the detail.
5. **Climate** (`:705-710`): wetness darkening, alpine tint from 32 to 100 m,
   snow above `112 + noise x 29 + (1 - n.y) x 72`.
6. **Surface** (`:751-792`): roughness, AO and normals mixed the same way;
   roads flatten the ground normal.
7. **Rain** (`wet_ground`, `:794-802`; the procedural detail only, classic
   returns the ground as it is): over all the dressing above, it returns at
   once when neither the wet lane nor the puddle lane of `surface_weather` is
   above 0 (puddles drain over four hours, the ground dries in three), or under
   the hangar's shell (`outside_hall`) or where `WetCover.taken` is 1 (snow,
   mud, the marsh, a heat patch, bolt glass). Otherwise `wet_surface` darkens
   and glosses by the porosity (soil 0.85, tar 0.4, rock 0.5), puddles stand on
   level ground in the hollows of `hollow_at` (never on a road, gravel or tar,
   or a bank) and ripple while it rains, the ripple's gradient tilting the
   normal. The forward pass reads the clock for the ripples from `globals`; the
   deferred prepass does not bind it there, so `wet_time` is 0 under
   `PREPASS_PIPELINE`. Right after it `wet_road` (procedural only) redoes the
   tar's share of the pixel by the road's rules: porosity 0.7, water in the tyre
   ruts (`road.g`) and decal cracks (`ROAD_BASIN_*`: the deepest fill first as the
   puddles rise), roughness 0.1 on the polished aggregate, ripples; it blends
   over the ground's result by the tar share, and leaves snow, mud and heat
   patches alone (`RoadWet.taken`).
8. **Fog** (`:809-821`): Bevy's `apply_fog` mixed in by
   `low_ground = 1 - smoothstep(fog_top - 0.7 x height, fog_top, p.y)`.
   `fog_top`/`fog_height` come from `follow_terrain_fog`
   (`ground_fog.rs:177-195`), written only on a change of 0.25 or more
   (`terrain_material.rs:177-194`).

**Why a masked distance fog.** It rolls the low ground into a cloud shelf while
the ridges stay crisp; re-enabling the material's own fog bypasses the mask and
washes the ridges out. `map_mean` reads each map's 1x1 mip, so "no per-map
constant has to be kept in step with the bake" (`gt_surface`'s `plugin/layers.wesl:31-33`).

### 5.9 The pit roads and the cut scans

The Quarry rim and the Golden Sphere's crater are photogrammetry dioramas whose
stone fills the pits. Their haul roads are cut into them without editing either
scan.

```mermaid
flowchart LR
    REL["sample_landmark_ground.py: 64x64 relief"] --> PY["plan_quarry_ramp.py: Dijkstra over cell, heading, run"]
    PY --> PF["pillars/quarry_ramp.rs, golden_crater_ramp.rs"]
    PF --> SR["sites::quarry_ramp, crater_ramp: posed polylines"]
    SR --> RT["Surface::Ramp tracks"]
    SR --> CD["CutScan corridors, once"]
    CD --> PIL["CutScan::pillars: collision minus the corridor"]
    CD --> CI["build_ramp_cut: Rg32Float lattice at OnEnter"]
    CI --> RC["RampCuts resource"]
    RC --> SI["stand-in material at spawn"]
    RC --> OBS["cut_scan_stone observer on each full-scan stream-in"]
    SI --> SH["ramp_cut.wesl: discard stone above the cut"]
    OBS --> SH
```

1. **Bake, offline.** `tools/plan_quarry_ramp.py` runs a Dijkstra over (cell,
   heading, distance bucket, steps since a turn), refuses grades above
   `--grade`, turns tighter than 9 m and clearances under the shoulder, rounds
   corners into 9.5 m arcs and resamples every 3 m
   (`plan_quarry_ramp.py:108, 127-128, 629-660`). The path is "baked here once,
   not searched at every load" (`:3-5`). The output is model-space
   `&[Vec2]` in `pillars/quarry_ramp.rs` and `golden_crater_ramp.rs`.
2. **Pose.** `sites::quarry_ramp()` (`sites.rs:789`) is the junction, the
   entrance, then the baked points; `crater_ramp()` (`:800`) starts where the
   quarry ramp ends, then the Sphere's junction and entrance, then the spiral.
3. **Road.** Both are `Surface::Ramp` tracks, re-applied over the diorama
   ground (`terrain.rs:230-232`).
4. **Collision.** `CORRIDORS` (`quarry_ramp.rs:31`) is every ramp leg within
   18 m of a scan's footprint; `PILLARS` (`:62`) drops the scan's pillars within
   9 m of a centerline or, in the core, inside its dark generated backdrop
   (`in_cut_corridor`, `:96`; the outline `BACKDROP`, `:52`, is traced once by
   `tools/trace_crater_backdrop.py` into `pillars/golden_crater_backdrop.rs`,
   because the face stood above the drawn ground as a black flat with a second,
   painted Sphere on it); `Landmark::solids`
   (`sites.rs:580-582`) serves those. "The collision and the cut share this
   rule" (`quarry_ramp.rs:93-95`).
5. **Cut image.** `prepare_ramp_cut` (OnEnter, `ramp_cut.rs:100`), chained
   before `spawn_sites` (`world/mod.rs:165`), builds a 0.5 m `Rg32Float` lattice
   per scan (`build_ramp_cut`, `:122-158`): red is `mesh_height_at - BURY`
   (0.1 m) near the corridor, else `UNCUT`; green is the signed distance past
   the corridor's edge. It is built at entry rather than baked because it
   "follow[s] `Terrain`" and a bake would need a re-run on every terrain change
   (`:97-99`).
6. **Material.** `RampCutMaterial` wraps the scan's own `StandardMaterial`. The
   stand-in gets it at spawn (`sites.rs:964-968`); the full scan gets it in
   `cut_scan_stone` (`ramp_cut.rs:185-208`), an observer on its
   `WorldInstanceReady`, on **every** stream-in, because "handles cached
   elsewhere would keep the scan's textures in video memory" (`:180-184`).
7. **Shader.** `ramp_cut.wesl:34-56` reads the lattice with `textureLoad`,
   interpolates on the ground mesh's own triangle split and discards where green
   < 0 and the fragment lies above red. `AlphaMode::Mask` makes the shadow pass
   run it too, "shadow maps run a fragment shader only for materials that may
   discard" (`ramp_cut.rs:72-76`), so the road is lit, not shadowed by stone that
   is not drawn.

**Limits.** Only the main and depth-only pipelines are supported; a normal or
motion-vector prepass (TAA) would need the shader extended
(`ramp_cut.wesl:6-8`). `TEXEL` must divide `SPACING` (compile-time assert,
`ramp_cut.rs:33-36`). The corridor statics derive from the baked path and the
site poses, not from `Terrain`.

### 5.10 Survey, fog of war and the map

```mermaid
flowchart LR
    P["stalker crosses a 32 m cell"] --> SV["survey_around_stalker: cells within 150 m"]
    SV --> EX["Explored, 108 x 108 bools"]
    EX --> PM["paint_shroud_mask: R8 image"]
    V["V or F7 key: Shroud Covered or Lifted"] --> PM
    PM --> FP["fog pass: shroud_at, smoke over unsurveyed ground"]
    EX --> CS["cull_shrouded: drop entities from view and cascade lists"]
    EX --> UI["map fog, tooltips, save"]
```

- `survey_around_stalker` (`places.rs:289-304`, Running) re-surveys when the
  stalker enters a new 32 m cell; `Explored` is `gt_map`'s `MapSurvey`, and its
  `reveal_around` marks cells within `SURVEY_RANGE` 150 m.
- Harmont is always surveyed: `see_harmont`, called by `new_survey` and
  `survey_from_cells`, marks every cell from the Perimeter wall's
  column (`PERIMETER_X` 700 m) east, so a new game and a save from before
  that rule both open with the home side clear and only the Zone shrouded.
- The native `--survey-all` playtest aid fills every cell (`MapSurvey::reveal_all`,
  `survey_all_cells` in `playtest_aid.rs`, PostUpdate after `RestoreProgress`, so
  a `--continue` or a load in place cannot undo it; `resource_exists_and_changed`
  is its one survey condition, because Bevy runs every `run_if` and
  `resource_changed` alone panics while the game is Loading and `Explored` does
  not exist yet). It writes only the survey: `SitesFound` stays, so the map's
  site covers do. The shroud, the map's fog and the tooltips all follow
  `Explored`, so one flag clears the whole Zone's smoke. The aid also inserts
  `save::SavesOff` (`gt_save`'s), which its one writer, `gt_save`'s `save`,
  checks, so no save file takes the fixture survey:
  neither the autosave's minute, danger or quit request, nor an F5 slot, nor
  F12. Loading is untouched (`src/save/mod.rs`).
- `paint_shroud_mask` (`shroud.rs:114-136`, InGame, also while paused) repaints
  the R8 mask only when `Explored` or the `Shroud` state changed.
- The fog pass draws the smoke (section 8.4). Drawing it there, after
  `render_sky`'s aerial perspective, keeps it black from any height
  (`shroud.rs:3-6`).
- `cull_shrouded` (`shroud.rs:163-193`, PostUpdate after visibility and light
  visibility checks) removes an entity from the views' and the sun cascades'
  visible lists when all five probe points of its `Aabb` (centre and four
  corners at `min(radius, 64) x 0.7`) are unsurveyed. Terrain and water are
  exempt, because their "depth tells the fog pass where to draw the smoke"
  (`:154-155`); `NoFrustumCulling` entities and entities without an `Aabb`
  are never culled. It cannot be skipped while the survey stands still:
  `check_visibility` refills the lists every frame. Measured 0.24-0.43 ms a
  frame (2026-11-30); a cached per-entity shroud marker would need updating on
  survey, spawn and movement to save that, so the filter stays.
- `map(px, py)` (`map.rs:16-21`) is `((705 - px) x 2.4, (383 - py) x 2.4)`:
  the image's right is world -X, so the Zone lies to the right of the
  Perimeter as on the reference map.
- `place_at` (`places.rs:84-124`) names the ground: hangar, checkpoints,
  sites, water, yard, town, then landforms; `structure_on_ray` (`:128`) tests
  site cylinders and the hall box.

## 6. Things on the ground: scenery, vegetation, sites, collision, the Golden Sphere

There is no plugin per module here: every system below is registered in
`WorldPlugin::build` (`world/mod.rs:111-265`); the `add_systems` calls inside the
files are all in tests.

### 6.1 What is always there and what streams

| Kind | Lifetime | Anchor | Code |
|---|---|---|---|
| Terrain tiles, water, reed and rock batches, tree crown cards and middle tiers | Whole run, spawned at entry | Range and frustum culling only | `landscape.rs:206-258`, `canopy.rs:402` |
| Site stand-ins (`low/`), town, railway, marsh and rock props, hangar | Whole run | Always drawn until a full scan hides a stand-in | `sites.rs:939`, `town.rs`, `railway.rs`, `marsh.rs`, `rocks.rs`, `base.rs:132` |
| Tree trunk, rock, site and town colliders; vegetation clusters; plants | Per 128 m tile, 3x3 around each anchor | `StreamAnchor` | `scenery.rs:217-283` |
| Ground 2 m meshes | Radius 2 tiles | `StreamAnchor` | `landscape.rs:50-88` |
| Cordon wall drawn chunks | Within 800 m | `PlayerCamera` | `cordon.rs:882` |
| Cordon wall collision posts | 2 tiles | `StreamAnchor` | `cordon.rs:906` |
| Full site scans | 150 m reach, kept to +60 m | `StreamAnchor` | `sites.rs:1010` |
| Full tree scans | 16 m load, 21 m drop | `PlayerCamera` | `canopy.rs:426` |
| Full plant scans | nearest within 8 m, asked within 40 m | `Player` | `plants.rs:671` |
| Full artifact scans (six tables) | nearest scan table within 8 m, asked within 48 m | `Player` | `base/artifacts.rs:363` |
| The Golden Sphere's UHD scan (Exceptional and Ultra GPUs only) | 40 m shown, asked within 80 m | `StreamAnchor` | `golden_sphere/uhd.rs:65` |

**Why visuals are global and collision is local.** "Solid pillars are installed
only near the player" (`scenery.rs:1-3`); nothing else touches a collider. The
visual batches are cheap to keep (one entity per batch) and must be visible from
the tactical camera's 4.6 km zoom, so they are left to culling. The table also
shows that the streamers do **not** share one anchor; check which one a new
streamer should follow.

### 6.2 Tile streaming

```mermaid
sequenceDiagram
    participant B as prepare_landscape task
    participant E as OnEnter spawn_world
    participant S as stream_scenery
    participant U as unload_stale_tiles
    participant W as plant worker task
    participant G as spawn_grown_plants
    B->>E: Sites per tile, reed and rock meshes
    E->>E: insert Scenery, spawn reeds, rocks, crown cards
    loop every PreUpdate frame
        S->>S: anchor tiles, radius 1
        S->>U: tiles that left get Unloading, their plant task dropped
        S->>W: one nearest missing tile: colliders now, PendingPlants task
        U->>U: despawn up to 300 children, then the tile
        W-->>G: finish_growing_plants swaps Pending for GrownPlants
        G->>G: up to 150 plants nearest an anchor, skip Trampled
    end
```

1. **Layout, once.** In the landscape task, `scenery::build_tile`
   (`scenery.rs:184`) works out each playable tile's canopies (belt trees plus
   tree spots), rock sites and undergrowth (`:186-201`). The result lives in
   `Scenery.sites` for the whole run (`Scenery`, `:78`).
2. **`stream_scenery`** (`:217`, PreUpdate, InGame) marks tiles outside every
   anchor's 3x3 `Unloading` and strips their `PendingPlants`/`GrownPlants`
   (dropping a task cancels it, `:232-241`), then spawns **one** missing tile,
   nearest first (`:242-245`). Its children are spawned immediately by
   `spawn_tile_objects` (`:283`): rock colliders, tree trunks (`Collider`,
   `Weight`, `StandingTree`), vegetation clusters (`trees::spawn_trees`), site
   colliders (`sites::spawn_solids`, `sites.rs:1084`) and town colliders. It
   hands workers one shared `Arc<Terrain>` (`:222-248`).
3. **`unload_stale_tiles`** (`:263`) despawns 300 children a frame from the
   tail, then the tile (`UNLOADS_PER_FRAME`, `:207`).
4. **Plants** grow on the async pool, "grown on a worker thread so streaming
   never stalls a frame" (`plants.rs:517`). `finish_growing_plants` (`:562`)
   polls; `spawn_grown_plants` (`:582`) spawns `PLANTS_PER_FRAME` 150 a frame,
   nearest an anchor first, skipping trampled spots; `note_growing_plants`
   (`:557`) publishes `PlantsGrowing` for the curtain.

**Why the caps.** "A tile holds thousands of plants, so a crossing that loaded
or unloaded a whole row at once stalled the frame" (`scenery.rs:213-216`), in
Bevy's per-entity material and visibility bookkeeping (`plants.rs:51-52`): 100+
ms to spawn a tile's plants, 20+ ms to despawn them. With the caps a walk's
worst frame fell from 180 to 23 ms and a drive's from 160 to 41 ms (commit
`374be19`).

### 6.3 Plants

```text
near entity   medium/ mesh, textured     0-30 m (+6 m fade)
far child     low/ mesh, same material   30-66 m (+10 m fade) + 75 m strategy reach
full scan     uhd/ scene via GpuScans    the one nearest plant within 8 m
```

- `prepare_plant_looks` (`plants.rs:187`, OnEnter) makes one `PlantMaterial`
  per model (`ExtendedMaterial<StandardMaterial, PlantWind>`, `:105`) and
  measures every mesh's `Aabb` once (`:196, 212-213`). `spawn_plants`
  (`:612`) inserts `Aabb` + `NoAutoAabb` (`:646-650`), because the meshes "keep
  their CPU copy, so Bevy would rescan every vertex for each new plant"
  (`:134-135`).
- **Instancing.** "Plants sharing a model are drawn as one GPU instance batch"
  (`:611`); rocks and marsh props use the same trick.
- **Wind** (`gt_atmos::bend_wind`, `AtmosSystems::Bend`) writes two `vec4`s, the wind now and a
  frame ago, into the crate's `WindBuffer`, a `ShaderBuffer` every plant material shares (binding 100,
  `:114`); it runs while paused too, so the plants' motion settles. The
  material's `prepass_vertex_shader` is `plant_wind.wesl` as well: a
  motion-vector prepass (dormant: none runs today) bends each vertex again with last frame's wind
  for `previous_world_position`, so the upscaler does not smear the sway. `plant_wind.wesl` moves
  each vertex by its height above the instance origin (`flex`, line 24), so
  roots stay put and tips bend most. **Why a buffer:** "rewriting it each frame
  leaves the materials unchanged, where changing a material would re-specialize
  every plant drawn with it" (`:107-109`), which once cut 26 FPS to 7.
- **Full scan** (`stream_full_plants`, `:671`; `want_plant_scans`, `:718`)
  asks `GpuScans` for the `SCAN_SPECIES` (3) species nearest the stalker
  within 40 m (each at its nearest plant's distance - 8; every species in
  reach filled the scan budget by the hangar and thrashed it), spawns the nearest
  one's scene hidden as a child of its tile, and `reveal_full_plant` (`:748`)
  swaps it in. `sway_full_plants` (`:242`) rotates that scene about its root,
  since it keeps the scan's own materials.

### 6.4 Trees

- **Three species, pinned.** `pin_tree_scans` (`canopy.rs:366`) pins Small,
  Birch and Dead so "they load first, the entry curtain waits for them, and no
  other scan makes them leave the GPU" (`:364-365`).
- **Three tiers.** Each species has a crown card (`trees/low/`, ~500
  triangles), a middle tier (`trees/medium/`, 38k triangles, simplified from
  the scan by `tools/slim_dense_model.py`) and the full scan (`trees/uhd/`,
  1.9M). The cards show from 25-30 m out (`card_range`, `:429`); the middle tier is a
  `MiddleTier` child of the card (`:353`, `middle_range` `:438`) shown inside
  that, and casting shadows there. Both are preloaded, so they never stream.
- **Crown cards** are global `Mesh3d` entities with `CanopyVisual`
  (`:300, 402-425`). `update_canopy_motion` (`:554`, every canopy every frame)
  toggles shadows with 48/55 m hysteresis and leans and stirs the crown with the
  `Wind`; the middle tier and the scan, as children, sway along.
- **Close scans** (`stream_close_trees`, `:491`) are wanted within 16 m of the
  camera, spawned hidden as a child of the tree, crossfaded in by
  `reveal_close_tree` (`:542`), which moves the middle tier's start out to the
  scan's fade (`show_middle_from`, `:448`), and dropped past 21 m or when the
  scan leaves the GPU (`:510-518`), which starts the middle tier at the tree
  again. As a child the scan sways and falls with the tree.
- **Weight.** `ForestTree::weight` is `density x scale^3` (`:256`); the test
  `the_stalker_fells_no_tree_and_a_car_fells_every_one` (`:587`) pins every
  tree between 90 kg and 12 t.

**A tree falls** (`tree_fall.rs`):

1. a `TreeBreak` comes from `pick_tree_to_break` (`:54`, every 9-23 s, a tree
   7-52 m away inside the camera's forward cone, falling away from the hangar)
   or from `knock_down_light_solids` (a heavier crusher touched it);
2. `break_selected_trees` (`:104`) finds the crown card by exact translation
   (`:118-127`), swaps `CanopyVisual` for `FallingTree`, **removes the tree from
   `Scenery.sites`** so it never respawns when the tile streams back (`:132`,
   test `a_fallen_tree_falls_and_stays_gone_across_chunk_reload`, `:224`) and
   despawns the trunk collider;
3. `animate_falling_trees` (`:188`) swings it down over 1.65 s, settles 0.9 s,
   sinks 0.55 s and despawns it.

### 6.5 Collision

```mermaid
flowchart TD
    A["move_player: target from velocity"] --> B["solids the stalker cannot crush"]
    B --> C["push_out over climbable solids"]
    C --> D["fence_out over Unclimbable solids"]
    D --> E{"can_wade?"}
    E -- "no" --> F["stay put"]
    E -- "yes" --> G["ground at mesh_height_at"]
    G --> H["support_height: stand on a pillar top"]
    H --> I{"pressing into a taller pillar?"}
    I -- "yes" --> J["climb_top: rise 1.2 m/s, Gait Climb"]
    I -- "no" --> K["fall or land"]
    L["PostUpdate knock_down_light_solids"] -. "lighter than the crusher" .-> M["remove Collider and Weight, TreeBreak or FallingTree"]
```

| Type | Where | Meaning |
|---|---|---|
| `Pillar { x, z, radius, bottom, top }` | `gt_collision` | Upright cylinder in the collider's local space; x/z/radius scale with the transform's x/z, bottom/top with y |
| `Collider(&'static [Pillar])` | `gt_collision::Pillars` | A static slice posed by `GlobalTransform` through `Collider::posed` (`posed_pillars` for several), which every query below and `--dump-colliders` read it by; `lift_booms` swaps the slice (`cordon.rs`) |
| `Body { radius, height }` | `gt_collision::Upright` | Stalker 0.35 x 1.8 standing, 0.35 x 0.5 prone |
| `PILLARS`, `STEP_HEIGHT` | `world/collision.rs` | The `PillarRules` every query is a method of, with the 0.4 m step |
| `Weight(f32)` | `world/collision.rs` | Kilograms; a collider without it is anchored |
| `Crusher { mass, half_size }` | `world/collision.rs` | `blocked_by(weight)`: blocked by no weight or a weight at or above the mass; `reaches`: oriented box vs circle |
| `Unclimbable` | `world/collision.rs` | `fence_out` blocks it at any height unless the body fits under its bottom |

The queries are `gt_collision`'s. They take posed pillars and meet them in the
order given, so the game's selectors (`walk_pillars`, the walker's one slice of
blocking and fence-marked pillars; `supporting_solids`, `other_colliders`)
decide which colliders a query sees.

- `push_out` ignores a pillar whose top is within a step of the feet or whose
  bottom is above the head, otherwise pushes the point out to
  `radius x scale.x + body.radius`.
- `fence_out` ignores a fence only when the body fits under it; that is how a
  prone stalker crawls through the cordon's hole (its pillar bottom is -0.05 m,
  `cordon.rs`).
- `support_height` (`support` carries a tag, for footsteps) and `climb_top` (a
  pillar ahead within ~45 deg of travel) let the stalker stand on and climb
  solids.
- `fits`, `obstruction` and `ceiling` answer for posture, rolling and rising.
- Vehicles use a yaw-rotated hull box against pillar discs (`gt_drive::hull_blocked`,
  fed posed pillars by `vehicle.rs`' `hull_blocked`); route planning grows pillars by the mover's radius
  (section 7.3).

**Crushing** (`crush.rs`): `trample_plants` (`:39`) despawns plants under a
crusher's footprint within 2 m vertically and records them in `Trampled` to the
decimetre, "so a streamed tile grows back without them" (`:19-27`).
`knock_down_light_solids` (`:73`) removes `Collider` and `Weight` on first
touch, so nothing is knocked twice (`:88`), then sends `TreeBreak` for a tree or
inserts `FallingTree::knocked` (`tree_fall.rs:164`): slender props (over 3x as
tall as wide) topple, squat ones only sink.

**Why pillars instead of a physics crate.** The world is static except for a
handful of movers; upright cylinders answer the only questions asked (block,
step over, pass under, stand on, climb, crush) with no simulation step,
determinism issues or extra compile time (`collision.rs:1-3`, CLAUDE.md). The
limit is that pitch and roll are not folded into `bottom`/`top`: a strongly
tilted solid needs a conservative upright footprint.

**Generated data.** `src/world/pillars/` holds 71 generated files (~50k lines,
`// Generated by tools/... do not edit`): `tools/trim_tree_base.py` samples a
joined mesh into pillars (`--split-columns` for roofs and open bays;
`--fit` clips the discs to the model, `tools/pillar_fit.py`, for the rocks);
`tools/sample_landmark_ground.py` bins a scan into columns split at vertical
gaps and, for a diorama, opens its top surface into a 64x64 relief; its
`--from-pillars ... --fit` clips an existing file's discs to the scan the same
way (`tools/fit_collision_pillars.py` runs it over every non-rock file);
`tools/plan_quarry_ramp.py` bakes the pit roads.

### 6.6 Sites

`sites.rs` is a registry, not an entity type per site:

- `Kind` (24 variants, `:31`) indexes `MODELS` (`:233`); a `Model` (`:123`)
  holds the UHD and `low/` paths, scale, `widen`, `Ground`, half extents, top,
  `Front` and the pillar slice (`include!`d by the `model!` macro, `:205`).
- `Ground::Level(datum)` for buildings, `Ground::Relief(&Relief)` for dioramas
  that carry their own land (`:67-103`, a 64x64 bilinear grid with a blurred
  margin).
- `LANDMARKS: [Landmark; 32]` (`:711`) place them by map pixel with a road
  junction; `Landmark::pose` (`:638-642`) turns each toward its road.
- The same placements feed the terrain (`foundation`, `diorama_ground`),
  vegetation clearance (`clear_footprint`, `grove`) and the road drives.

```text
sites::LANDMARKS
  -> RoadNetwork::new (drives, junction levels)
  -> Terrain height stack (pads, reliefs)
  -> road mask texture
  -> vegetation masks
  -> stand-in + full scan
  -> streamed collider tile
  -> road, pad and placement tests
```

The full-scan swap:

```mermaid
stateDiagram-v2
    [*] --> StandIn : spawn_sites
    StandIn --> Wanted : an anchor within reach plus 40 m
    Wanted --> StandIn : anchor moves away
    Wanted --> Spawning : within reach and scene on the GPU
    Spawning --> Full : WorldInstanceReady, stand-in hidden
    Full --> Full : within reach plus 60 m, want at distance 0
    Full --> StandIn : past reach plus 60 m or scan evicted
```

`stream_full_sites` (`sites.rs:1010`, PreUpdate, InGame) with `reach = radius +
FULL_SCAN_RANGE 150`:

- asks `scans.want(path, distance)` from 40 m before reach, and at distance 0
  while shown so the scan counts as on screen (`:1028-1033`);
- spawns a hidden `FullSite` + `WorldAssetRoot` child once `scene()` is `Some`,
  with `RampCutScan` and the `cut_scan_stone` observer for the two cut scans
  (`:1035-1047`); `reveal_full_site` (`:1067`) shows it and hides the stand-in;
- despawns it past `reach + FULL_SCAN_KEEP 60` or when the scan is gone,
  because "dropping the instance releases its hold on the scan's GPU copy, which
  an evicted scan frees only then" (`:1049-1050`).

In a procedural detail a building's scan is also weathered: `stream_full_sites` puts
`MasonryScan(look)` (`Kind::masonry`, from the kind's `Ground::Level` datum and
wall set) on the `FullSite`, and the global observer `weather_scan`
(`world/weathering/masonry.rs`, `WeatheringPlugin`) runs on the same
`WorldInstanceReady` as `reveal_full_site`: it tags every mesh under the root
`Weatherable::Masonry(look)` + `PlainPaint` and draws it through `PaintShop::settle`
that frame, so the reveal never shows the scan plain. The look rides in the tag, so
`PaintCache` (keyed by the scan's source material) gives each kind its own
`Masonry` material and a second placement or a re-stream makes none. The stand-ins
are tagged in `spawn_sites` (their material is one per kind) and drawn by
`weather_new_paint` on the next `Update`. The material holds ids only, so a scan that
streams out frees its textures. Classic tags the meshes and swaps nothing.

Sites sharing one scan spawn their own instances; `want` keeps the smallest
distance (`StreamedModels::want`). Site colliders belong to the tile holding the
site's centre (`sites.rs:1086`).

**Stand-ins are never grounded or recentred**: both files must share the scan's
model space, or the swap jumps.

### 6.7 Cordons

- `prepare_cordon` (`cordon.rs:523`) cuts the yard wall, Harmont's three map
  edges (the Zone's edges have none: the Zone mist, section 8.4) and the
  two Perimeter runs into ~7.4 m panels filed per tile (`wall_chunks`, `:808`).
- `stream_wall_view` (`:882`) builds **one** drawn chunk per frame within
  `VIEW_TILES` 7 of the player's camera, nearest first; `spawn_wall_chunk` (`:965`) shears
  the baked box, razor wire and sandbags onto the ground (`WallModel::batch`,
  `:1119`). "The shear depends on each panel's ground, so it stays at runtime"
  (`:1117-1118`): the documented exception to "precalculate once", since baked
  tangents would not follow sheared faces. A chunk costs up to ~4 ms; drawn to
  800 m (`:837-839`).
- `stream_wall_solids` (`:906`) spawns `Collider + Unclimbable` posts every
  0.77 m within 2 tiles of an anchor (`WALL_PILLAR`, the 3x taller
  `PERIMETER_PILLAR`, or `HOLE_PILLAR` over the crawl hole).
- `show_with_wall` (`:949`) hides anything `OnWall` (the guns) whose chunk is
  not drawn.
- **Weathered concrete** (procedural detail only). `wall_chunks` numbers every
  panel (`Panel::index`); `WallModel::batch` on the box (`WallModel::weathered`)
  also writes `ATTRIBUTE_UV_1` = (panel number, `y * rise`: height above the
  panel's foot), a Perimeter panel's number carrying `TALL_PANEL_FLAG`. The box
  chunk spawns with `Weatherable::Cordon` and its `PlainPaint`; `weather_new_paint`
  and `follow_surface_detail` (`world/weathering/shared.rs`) swap it to
  `CordonMaterial` (`shaders/weathering/cordon.wesl`) in a procedural detail and
  back in classic. See `doc/world-reference.md` *Cordons* and *Weathered paints*.
- **Abandoned vehicles' hulls** (procedural detail only). `LookKit::draw`
  (`world/dressing/kit.rs`) tags both tiers of a vehicle look
  (`ZoneProp::is_vehicle`) with `Weatherable::Hull` and its `PlainPaint`; the yard's
  four vehicles (scenes) get the same from `tag_hull_meshes` on `WorldInstanceReady`.
  `weather_new_paint` and `follow_surface_detail` swap them to `HullMaterial`
  (`shaders/weathering/hull.wesl`), one extended material per look's paint. See
  `doc/world-reference.md` *Hull metal*.
- **Booms** (`lift_booms`, `:665`) open for an `InstitutePass` holder within
  40 m (the Institute gate) or the stalker (the yard gate, or leaving the Zone),
  and swap their collider to an empty slice once lifted past 0.7. The lowered
  arm starts below ground "so nobody crawls under it" (`:180`).

### 6.8 The hangar

- **Cutaway** (`base/cutaway.rs`, `cutaway.wesl`). `update_cutaway` (`:107`)
  cuts the roof at hall height + 6.5 m when the camera is within 120 m and the
  focus or eye is over the hall, hides `RoofFixture`s, and writes the material
  only on a change (`:145-151`). The shader discards above the cut, sorts
  fragments by normal into floor and wall, paints plates, walkway lines, the
  car's bay, the door band and grate on the floor (`floor_surface`, one call
  site; a classic and a procedural function) and steel-grey paint on the
  walls (`wall_surface`, below). A classic shell's `fragment` computes both for
  every pixel (cheap, and its text is pinned by the golden trace); the
  procedural `fragment` (its `@if` twin) runs one layer per pixel: it takes
  every derivative first (`Screen`, `floor_paint`, `wall_kick`), then calls
  `wall_surface` where `on_wall > 0` and `deck_surface` where `on_floor > 0`,
  so the layers take none and branch freely.
  The procedural floor reads the baked `steel_plate` maps through the same
  three plate bindings (`Cutaway::set_detail` swaps them with the detail),
  hashes each plate's cell for tone, wear and newness, and layers polish
  (`car_tracks`, `walkway_lane`), groove dirt, oil (`oil_spots`), rust, the
  worn paint and the rain at the door (`wet_surface`) over the map. The
  function takes no derivative: its maps are `textureSampleGrad` with the
  fragment's `p_dx`, `p_dy`, the tread normal's turn is the map read one pixel
  along x and y, and the antialiased marks (`band`, `stripes`, `grating`) arrive
  in a `FloorPaint` from the top of the fragment. The walls are one call,
  `wall_surface(local, normal, lit_normal, screen, kick) -> Wall`, with a classic
  `@else` twin (a different signature, the old code verbatim); `with_wall_detail` and `wall_occlusion` are single, classic-only
  functions now (the procedural fragment does not call them: `wall_surface` is the whole wall), so classic's arithmetic is untouched. Procedurally it samples the
  `painted_steel` maps (bindings 110-113, one repeating sampler, wall meters
  `(along, -y) / 2` so the map's up is the wall's up) and the shell grime
  (114-115, the shell's own `in.uv` through `shell_uv`), builds panel seams
  (`line_cover`, `groove`), the chip cover (`chip_chance` above the baked
  field `a`, edges by the field's turn over a pixel (two extra reads), averaged to the share when wider than
  the 5 cm chips, `CHIP_GRAIN`), primer ring, bare steel and rust, the paint-layer edge normal (the
  surface gradient of the cover's turn, from the field's), rust streaks
  (`rust_streaks`) and the outer faces' rain (`wet_surface`). Why not
  stochastic tiling: it would blend the chip field and lose the edges the
  threshold makes. Why the mask is baked: the scan's blotches are chart-sized
  lumps of colour; its blur keeps the panels' slow shading only. The mask
  comes from `prepare_hangar_textures.py --shell-grime` (the runtime GLB's
  base colour is a BC7 KTX2, which the tool decodes through a DDS header).
  Only the main and deferred passes cut: "shadows still
  use the whole shell, keeping the hall dim" (`cutaway.rs:2-3`).
- **Apron** (`cutaway.wesl`, procedural detail only). The floor's layers are a
  `FloorSurface` (colour, roughness, metallic, normal, AO); one call,
  `apron_over(plates, ...)`, returns them unchanged in classic; in a
  procedural detail `deck_surface` takes its place and mixes in `apron_concrete`
  for the fragments past `APRON_Z` (14.25 m, the door) by a pixel-wide edge
  (and leaves the plates out where the apron covers them whole). `apron_concrete` reads
  the baked `concrete` set (albedo, normal, surface R AO, G roughness, B height,
  A cracks; bindings 130-133, `textureSampleGrad` with the fragment's own
  derivatives, so it may sit in a branch) laid as 4 m slabs: each slab starts
  at its own hashed offset into the (torus) tile, so the repeat never lines up
  and the join falls under a joint, a groove 18 mm wide every 4 m (`groove`,
  `line_cover`; x at -2 + 4n, z from the door). Cracks are the baked field
  where a macro `fbm` lets them show (`CRACK_GATE`), leaning the normal by the
  field's slope; the car's wheel tracks (`apron_tracks`, from `bay_pose`) rub
  the slabs dark and smooth; `apron_oil` leaves a few clustered drips by the
  door (one per 1.1 m cell at most); dirt tints the front wall's foot off the
  door. Rain: the concrete is porous (`wet_surface`, porosity 1), puddles stand
  in the hollows (`hollow_at`, world position, so they carry on from the
  terrain's) and fill the joints first, and ripple while it rains
  (`apron_time` is 0 in the deferred prepass, like the terrain's `wet_time`).
  `Cutaway::set_detail` loads the three maps for `Procedural`/`Unfiltered` and
  drops them in classic (`sync_surface_detail` calls it); `preload_concrete`
  (Startup) holds them for the splash in a procedural detail.
- **Props** (`base/props.rs:14`): hangar-local position, yaw, scale and
  hand-measured pillars. The anomaly field-notes poster is a static, lit
  wall-backed mesh: its copy comes from `ui/text.rs`, baked with original
  sketches by `tools/bake_hangar_poster.py` into a preloaded image, with no
  per-frame UI or camera.
- **Artifact showcase** (`base/artifacts.rs`): 14 pedestals at `TABLE_Z` with a
  collider, spotlight and `Describe`; `stream_full_artifacts` (`:363`) asks
  `GpuScans` for the nearest table's 4K scan (`ARTIFACT_SCANS`: blackspark,
  bracelet, empty, full empty, pins and needles, soso, whose previews are
  1536 px) and shows it over the preview once resident within 8 m;
  `animate_artifacts` (`:452`) poses both tiers from `ArtifactIdle`. The other
  eight tables have no scan: their `medium/` models already carry native 4K
  maps, and the workspace's `uhd/` files of those names are other generations.

### 6.9 The Golden Sphere

Unlike the rest of this section, the Sphere has its own plugin,
`GoldenSpherePlugin` (`golden_sphere.rs:115`, added in `WorldPlugin::build`). It
owns a `GoldenSphere` entity with a mesh child (the medium preview model), a
`FerrofluidPool` disc under it and, on Strong, Exceptional and Ultra GPUs, six probe
cameras. The numbers are in `doc/world-reference.md`.

```mermaid
flowchart LR
    CLK["HoverClock<br/>Running only"] --> HOV["Hover::at(t)<br/>height, spin, tilt, field"]
    HOV --> POSE["pose_golden_sphere"]
    HOV --> PULL["pull_ferrofluid<br/>field, rings, probe centre"]
    PULL --> VS["ferrofluid.wesl vertex<br/>crown + three rings"]
    TIER["GpuTier"] --> GRID["pool grid<br/>2 / 1 / 0.5 cm"]
    TIER -->|"Strong, Exceptional, Ultra"| PROBE["six probe cameras<br/>256 / 1024 px faces"]
    TIER -->|"Modest"| SI["gather_stand_ins<br/>capsule + boxes"]
    TIER -->|"Exceptional, Ultra"| UHD["stream_uhd_sphere<br/>GpuScans"]
    PROBE -->|"cube faces"| MIR["golden_sphere.wesl<br/>the Sphere's mirror"]
    PROBE -->|"cube faces + Sphere ray"| FF["ferrofluid.wesl fragment<br/>the pool's mirror"]
    SI --> MIR
    UHD -->|"mesh + gold"| MIR
```

**One clock, one pose.** `Hover::at(seconds)` (`:70`) is a pure function of the
seconds the Sphere has hovered: its height (`HOVER` 2.25 m less `BOB` 0.15 m
times a cosine over `BOB_SECONDS` 7, so it starts at its lowest, 2.1 m), its
turn (`SPIN` 0.3 rad/s), its lean (`WOBBLE_DEGREES` 4, circling in
`WOBBLE_SECONDS` 23) and the field it puts on the pool. The field is a magnet's
cube law, scaled to 1 at the lowest point and `WEAKEST_FIELD` 1/3 at the
highest (`:72-77`). `HoverClock` (`:92`) counts `time.delta_secs()` in
`pose_golden_sphere`, which runs only while Running: "virtual time runs on
through the pause" (`:89-90`), so a clock taken from `Time<Virtual>`'s elapsed
time would jump on resume (`the_sphere_holds_still_while_paused`). The pose and
the pool's uniforms both come from the same `Hover`, so the spikes and the
Sphere cannot drift apart.

**Placement.** `golden_sphere_spot()` (`sites.rs:802`) turns the model-space
constant `SPHERE_POOL` (`:799`) through the core scan's pose. It was found once
(no tool is kept for it): the flattest floor within 20 m of the painted glow,
the pool's rim 3 m clear of the road's bed. The test
`the_golden_sphere_hovers_over_the_flattest_floor_clear_of_the_road` repeats that
search on a 0.5 m grid and fails if the floor at the constant rises more than
1 cm more across the pool than at the flattest spot it finds. Nothing is
searched at run time (precalculate once). `pool_level`
(`:156`) takes the highest `Terrain::mesh_height_at` over the disc plus `LIFT`
5 mm, "so the floor never shows through it", and `Ferrofluid::pool_mesh` bends
the disc's outer `RIM` 0.4 m down to the floor under it
(`ferrofluid.rs:144`, a smoothstep of `floor(at).min(0.0)`), so the pool meets
the ground with no lip. `POOL_SOLID` (`:107`) is one `Pillar` from 0.1 m under
the liquid to the Sphere's top (3.4 m), with `Unclimbable`: the stalker walks
round the pool and cannot pass under the Sphere. The glow painted in the core
scan's texture is still there, 14.7 m from the Sphere (an open follow-up).

**The spikes are made in the vertex shader.** The CPU builds a flat disc once and
sends four `vec4` uniforms (`field`, `shape`, `rings`, `flow`; `ferrofluid.rs:44`)
that change each frame; `pull_ferrofluid` (`:273`) writes only the ones that
move and leaves the six bound faces alone (`:282`). In `ferrofluid.wesl`:

- `crown` (`:187`) is a hexagonal lattice (`nearest_spike`, `:149`) turned by the
  Sphere's spin, each spike a concave cone (`cone`, `:171`) of foot radius half
  the 0.45 m spacing. Its height is the tallest spike's times a Gaussian of
  0.35 m sigma about the middle, gated by `smoothstep(CALM 0.15, RISEN 0.3,
  pull)` where `pull` is the field times that Gaussian: "like real ferrofluid,
  spikes stand only where the field passes a threshold", so the crown grows as
  the Sphere sinks (0.44 m out at the highest, 0.68 m at the lowest). The
  tallest spike is `SHORTEST_TALLEST` 1.0 m to `TALLEST` 1.4 m by the field
  (`Ferrofluid::under`, `ferrofluid.rs:81`), 0.2 m clear of the lowest Sphere's
  underside
  (test `the_central_spikes_stand_1_4_m_under_the_lowest_sphere_and_1_m_under_the_highest`).
- `small_ring` (`:201`) draws three rings of 12 small spikes, each ring's
  progress (0 to 1) in `rings.xyz`, staggered by a third. It returns at once
  for a point farther than `SMALL_FOOT` 0.09 m from the ring's radius, which
  keeps three rings cheap per vertex. A spike rises over the first 15% of its
  way in and sinks into the crown over the last 30%, and pulses on `rings.w`, the
  game seconds modulo `PULSE_WRAP` 60: each spike pulses `PULSES` 20 plus up to
  19 whole times in those 60 s, so the wrap never jumps.
- The slope of each cone is returned with its height, so the vertex stage tilts
  the normal analytically (`:256`) instead of recomputing normals.
- The shadow pass runs the same vertex function (`prepass_vertex_shader`,
  `ferrofluid.rs:187`; the `PREPASS_PIPELINE` branches). There `view` is the
  light's, so the fade by pixel size is skipped and `seen` stays 1: shadows keep
  every spike. `enable_prepass` is true (`ferrofluid.rs:230`): in a camera's
  motion-vector prepass (dormant: none runs today; a depth prepass without
  motion vectors would tear the pool) the vertex stage raises last frame's spikes too
  (`previous_field`, `previous_rings`, bindings 112-113) for
  `previous_world_position`. `pull_ferrofluid` keeps last frame's values
  (`Ferrofluid::follow`), and `hold_ferrofluid` (`golden_sphere.rs:339`) matches
  them while paused, so the still spikes report no motion.
- In the main view, `seen` (`:241`) is `smoothstep(3 px, 8 px, spacing in pixels)`
  from the pool's middle, so far spikes settle into smooth liquid instead of
  sparkling.
- The grid is the cost: `pool_mesh(level, ...)` steps 2 cm, 1 cm or 5 mm, so
  roughly 18 thousand, 71 thousand or 283 thousand vertices, each running the
  crown and the rings. The test holds the mean edge to 1.2 steps.
- The normals are area-weighted (`compute_area_weighted_normals`): Bevy 0.20's
  angle-weighted `compute_smooth_normals` drops a corner when its edges'
  squared lengths multiply to under `f32::EPSILON` (1.2e-7), true of every
  corner on the 1 cm and 5 mm grids. Every normal there was zero, and the
  liquid mirrored nothing. `the_pools_liquid_faces_up_on_every_tier` guards it.

**Reflections by tier.** `reflect_surroundings` (`golden_sphere.rs:296`) and
`gather_stand_ins` (`:322`) feed the two mirrors each frame.

| Tier | The Sphere shows | The pool shows | Per frame |
|---|---|---|---|
| Modest | up to three stand-ins ray-traced in its fragment shader: the stalker as a capsule, the car and carrier as boxes, within `REACH` 15 m (`mirror.rs:113`) | plain PBR, no Sphere | a few uniforms |
| Strong | the probe's cube faces (256 px), one face a frame while someone is within 15 m | the Sphere, traced analytically, and the faces; gold shows in the black metal | one extra view |
| Exceptional / Ultra | the probe at 1024 px, one face a frame, and the UHD scan within 40 m | as Strong, at 1024 px | one extra view |

The reasons, where the code gives them:

- **Modest has no probe.** `spawn_reflection_probe` (`reflection.rs:70`) returns
  at once, so the pool has no faces to bind and `probe.w` stays 0, which the
  fragment shader tests (`ferrofluid.wesl:280`). The stand-ins cost a few
  uniforms and give the stalker and the car a plausible shape and paint: the
  paints are the models' mean linear albedo, measured once with PIL
  (`mirror.rs:20-26`), and the light is the Sun's illuminance and direction plus
  `SKY` 20% of it (`golden_sphere.wesl:36-37`), faded out as the Sun sets
  (`stand_in_light`): the `Sun` keeps its daytime illuminance at night (only its
  shadows go), and the night's EV 9 would otherwise light the stand-ins brighter
  than at noon. A card under 5 GB is the 4 GB laptop
  the project targets (section 3), where a view a frame is *(inferred)* too
  much.
- **The faces are a cube map kept in six images.** `new_target_texture` with
  `Rgba16Float`: the probe renders HDR light, which the player's camera tonemaps
  once, later *(inferred)*. Hence `Tonemapping::None`, `DebandDither::Disabled`,
  `Msaa::Off`, and the player's camera's `Exposure`, copied each frame by
  `steer_reflection_probe`: the player's exposure follows the clock and the
  clouds (EV 9 at night to 13 by day, `gt_atmos`), and faces baked at a fixed
  EV 13 would mirror the night up to 16 times too dark. The cameras have no `Atmosphere` or fog, are
  cleared to `Color::NONE`, and so leave alpha 0 where nothing was drawn: the
  shaders mix the faces over the lit surface by that alpha, and the environment
  map's sky stays where the probe saw sky. The faces also carry the player's
  `EnvironmentMapLight`, copied once by `light_probe_faces` when Bevy has made it
  (its maps are refiltered from the sky on the GPU every frame, so one copy
  stays current): without it the shaded crater, lit by the sky alone, rendered
  black in the faces, and the Sphere's shaded half mirrored black.
- **`FACES` (`:29`) and both shaders' `probe_sample` agree.** The camera for face
  *n* looks along `FACES[n].0` with that up; each shader picks the face from the
  ray's largest axis and the same up, and the twin functions in
  `golden_sphere.wesl:43` and `ferrofluid.wesl:77` must stay identical. Changing
  one of the three breaks reflections without any error.
- **The cameras are cheap to keep and wake on demand.** They exist, inactive
  (`is_active: false`, `order` -10 to -5, so before the main view), and
  `steer_reflection_probe` (`:137`) moves them to the Sphere and
  `faces_to_render` picks the ones to wake by the `Watch`: none on Modest or
  `Unseen` (the player's camera past `SEEN`, 300 m, the Sphere's
  `detail_range`); while `Close` (the stalker or a vehicle within 15 m) face
  `frame % 6` on both tiers (all six a frame on Exceptional cost a 2060 from
  42 to 17 FPS: each face is a full view with its own sun cascades); while
  `Resting` one face every `RESTING_EVERY` (10) frames. A sleeping face keeps its last
  image, so the resting refresh keeps the cube at most two seconds old: the
  time of day (and the T time-lapse) and a stalker who walked off never linger
  in a Sphere seen from afar, and a car parked beside it costs nothing while
  the player is elsewhere. `ClusterConfig::Single` is the comment at `:123-126`:
  clustering a view at the default grid cost tens of milliseconds of CPU a
  frame under Bevy's GPU clustering, and `None` crashes it; with CPU
  clustering (`render::use_cpu_clustering`) one cluster still keeps six
  more views' light assignment at next to nothing.
- **The faces live as long as the run, the cameras as long as the Zone.** The
  `ReflectionProbe` resource keeps the images; the cameras have
  `DespawnOnExit(InGame)` and are made again on each entry
  (`re_entering_the_zone_keeps_six_probe_cameras`).
- **The pool traces the Sphere itself.** The probe is at the Sphere's centre, so
  it cannot see the Sphere. `mirrored` (`ferrofluid.wesl:124`) tests the pool's
  reflection ray against a sphere at `probe.xyz` of radius `probe.w` (the centre
  is rewritten each frame in `pull_ferrofluid`); on a hit it reflects once more
  at the Sphere, samples the faces and tints with `GOLD`; on a miss it samples
  the faces along the ray. The result is mixed over the lit surface with a
  Schlick fresnel from the metal's base colour.

**Render layers.** The Sphere's mesh child alone is on `SPHERE_LAYER` (1,
`reflection.rs:21`): "out of its own probe's sight" (`golden_sphere.rs:197`). The
player's camera (`player/mod.rs:271`) sees layers 0 and 1; the probe cameras
see 0 only, so the probe renders the crater, the pool and the stalker but never
the Sphere from inside. The shown Sphere is a `NotShadowCaster`; a twin of its
medium model on `SPHERE_SHADOW_LAYER` (2, `reflection.rs:26`), with a plain
material, casts its shadow, and the Sun sees layers 0 and 2. No camera draws
layer 2. Bevy culls a directional light's casters by the light's layers, not
the camera's, and builds cascades for every active camera, so the UHD scan's
1.97 M triangles filled every camera's cascades, the probe faces' included
(they sit inside it). This is the reason camera lookups must filter `PlayerCamera`
(`pose_wildlife`, `stream_wall_view` did not; section 12.1).

**The UHD scan (Exceptional and Ultra GPUs).** `uhd.rs` keeps the medium mesh and paint in
`SphereSkin` and swaps them on the Sphere's child. `stream_uhd_sphere` (`:65`)
measures the distance to the nearest `StreamAnchor`, calls
`scans.want(GOLDEN_SPHERE_UHD, distance - UHD_RANGE)` from `UPLOAD_LEAD` short
of 40 m (and at 0 or less while it is shown, so it counts as on screen), and
`sphere_detail` (`:30`) picks `Uhd` only for an Exceptional or Ultra card, within 40 m,
with the scan resident (`scene()` is `Some`). It reads the mesh and gold from
the loaded glTF by handle without loading anything (`uhd_parts`, `:124`: "`GpuScans`
alone loads scans"), and writes the Sphere's material only when the detail
changes. The scan is centred and 0.98 m across, so the child's scale becomes
`SOURCE_DIAMETER / UHD_DIAMETER`; the medium model returns when the anchors leave
40 m or the scan is evicted, and the hold on its GPU copy is dropped with it. The
file (`GOLDEN_SPHERE_UHD`, with the generated scan's four knobs laid back onto
the ball by `tools/smooth_golden_sphere.py`, 1.97 M triangles, one 8192 px BC7 KTX2 texture, 70 MB,
138 MB measured on the GPU) is listed only on Exceptional and Ultra GPUs, last in
`UhdFiles` (`list_uhd_sphere`): the list is built with the plugin, before the
tier is known, so after PreStartup settles it, a `PreStartup` system ordered after
`settle_gpu_tier` appends it, before `gt_stream`'s `Startup` fill reads the list. Last, because `prefill_scans` takes the first file
that fits: the scans every tier shows come first.

**What it costs.** Measured beside the Sphere on the 6 GB RTX 2060 (playtest
build, Xephyr): Modest 34 FPS, Strong 27 to 28, Exceptional (forced with
`--gpu-tier exceptional`) 10. The trace puts the cause on the CPU, not the GPU:
Bevy 0.20's GPU light clustering took 30 to 44 ms of CPU per camera view per
frame, and every probe face that renders is a view (it also gets its own four sun
cascades). The game now clusters lights on the CPU (`render/mod.rs`, 0.2 ms a
frame) and Strong measures 26 to 28 at full clocks; the numbers are in
`~/Projects/agentic/roadside-picnic-overwatch/reviews/2026-11-27-gpu-usage-findings.md`.

Bone animation was the next CPU cost: `animate_targets` evaluated every bone
of every rig each frame, 1.7 ms on a Zone walk, though the guards and
townsfolk were out of sight. It skips a bone only when its player lacks an
`AnimationGraphHandle`, so `gt_anim::UnseenRigPlugin` takes that handle away while none
of the rig's skinned meshes is in a view: `note_seen_rigs` (`UnseenRigSystems::Note`, PostUpdate, after
`CheckVisibility` and `CheckLightVisibility`, so a rig whose shadow shows still
counts) reads each mesh's first joint's `AnimatedBy`, then
`townsfolk::share_sight_with_leaders` marks the near rig a seen far model
copies (between the two sets), then `freeze_unseen_rigs` (`UnseenRigSystems::Freeze`) swaps the handle into `UnseenRig` and back.
The change takes effect at the next frame's animation, so a rig entering view
holds its last pose for one frame. A player no skinned mesh maps to always
runs. 0.10 ms after (2026-11-30).

### 6.10 Invariants

- Tile entities and `WorldRoot` stay at the origin: `trample_plants` and
  `stream_full_plants` treat local transforms as world positions.
- A tree break matches its crown card by exact float equality; never move a
  crown card's translation.
- `spawn_world` is chained after `prepare_canopy_materials`, `spawn_sites` after
  `prepare_ramp_cut`; `spawn_grown_plants` needs `PlantLooks` from OnEnter.
- Plant, tree and artifact full-scan streaming run only while Running; tile,
  wall and site streaming also while paused.
- The hangar's wall pillars and pendant mounts, the walkway shader constants and
  `TABLE_Z`, and the cordon discs and `tools/bake_cordon_wall.py` change
  together.

### 6.11 The Zone model catalogue

`assets::zone` (`src/assets/zone.rs`) is data, not a system: it answers
"what do I spawn for a boot, a boxcar, a pylon?" for the streams that place
the anomaly remains and the ambient dressing, so none of them hardcodes a
path or a scale.

```mermaid
flowchart LR
    P[ZoneProp] -->|model| M[ZoneModel near, far, scale, yaw, origin]
    M -->|Derived / Blender / Tripo| F[models/zone/medium + low]
    M -->|Reuse / Bend| R[an existing runtime model at its yard scale]
    F --> L[zone::preload in preload_game_assets]
```

- **One frame for every own file.** Each `models/zone/` file is one primitive
  with one material, identity node, grounded, centered, length along +Z, so it
  loads with `load_single_primitive`, instances, and its far tier (no texture)
  draws with the near material (`zone::far_mesh`), the same scheme as the
  plants' far tiers (6.3). Tests `made_models_*` read the GLBs and hold these,
  and the budgets, so a regenerated file cannot drift.
- **Every prop has a model.** Each one has its own file or reuses a runtime
  model; the last stand-in (the sedan for the station wagon) went when the
  wagon's Tripo generation was made (`Origin::Tripo`), and with it the
  awaiting machinery (`Origin::AwaitingTripo`, `ZoneProp::awaited`,
  `planned!`). A later paid model joins as `Tripo` with its own file;
  `Origin::has_own_file` decides what `zone::preload` loads.
- **Made once, offline.** Cutting, slimming, baking and far tiers happen in
  `tools/derive_zone_models.py` (steps `warehouse`, `rolling-stock`, `props`,
  `tripo`; with `cut_scan_piece.py`,
  `build_zone_props.py`, `slim_dense_model.py`, `build_far_lod.py`,
  `compress_glb_textures.py` last); the game only loads the results
  (precalculate once).
- **Preloaded, not streamed.** The made models are light (about 74 MB of VRAM
  all told) and none is a landmark, so they preload with the game's assets
  rather than going through `GpuScans`.

### 6.12 The Zone's dressing

`world::dressing` streams what DressingLab placed (design 8). The path:

```mermaid
flowchart LR
  D[dump_ tests] --> J[DressingLab dressing.csv]
  J --> B[bake_dressing ignored test]
  B --> R[dressing/rows.rs ROWS TILES BOGS]
  B --> S[zone/stash/rows.rs append-only]
  B --> P[dressing/particles/rows.rs]
  R --> U[tile_index: union, grounded seeded poses once at Zone entry]
  P --> U
  D --> G[bake_seeded_remains.py + collider sweep]
  G --> H[zone/remains/seeded_rows.rs]
  H --> U
  U --> T[stream_dressing per 128 m tile]
  T --> E[LeafKit shared mesh or Swarm::FOREVER]
  T --> Q[SeededId + catalogue meshes, no Collider or Carryable]
  T --> I[spawn_row: pose, tiers, Collider, Describe]
  R --> F[Terrain::footing_at mud] --> M[mire_in_bogs: Mired]
  S --> L[spawn_stashes: Collectible Hoard::Stash]
```

Why baked: the rows are fixed data, so parsing and checking them on every
entry would break "precalculate once", and the web build reads no files;
the generated Rust is type-checked and digest-pinned (`tests.rs`). Why a
stream of its own and not `scenery`: the dressing's tiles are sparse, its
items are instanced single-primitive meshes rather than scene trees, and its tier bands differ by size (`Reach`). `KitInputs`
builds every used look once on `OnEnter(InGame)` from files
`preload_dressing` put in `PreloadedAssets` (the dead grove alone is a
`Scene0`); grounding and tooltips read the looks' const pillars, not the
meshes. Colliders spawn with their tile, since the collision check poses
every pillar of every collider. `tile_index` joins the model ranges,
particle spots and cached seeded poses without changing model row IDs.
Even a particle-only or seeded-only tile streams, with one admission per
frame across the union. `particles::prepare_leaves` builds one static lit
mesh and extended material. `leaf_fall.wesl` moves its vertices and normals
using one shared, fixed-size wind buffer updated by `flutter_leaves` after
`blow_wind`; pause holds the running wind clock and settles motion
vectors. No mesh updates. A fly row uses `Swarm::FOREVER` and the wildlife
`dress_swarms` / `buzz_swarms` systems plus the existing audio voice
selector, without a carcass or persistent remains. The 109 seeded
environmental groups (225 pieces) use the same kit/stream and separate
immutable row/slot identities, at most six extra pieces per admitted tile.
Their poses are cached on entry: the loader and respawn only reconcile
saved victims and movable props; seeded IDs never enter `RemainsLog` or
`Hoard`. `wildlife/bodies.rs` still reconciles actual victim records
separately. Hierarchical tile despawn removes models, seeded pieces,
both particle effects and the flies' children. The stashes' loot spawns
once with the Zone (not streamed), so `hide_claimed` sees it when a save loads in place.

## 7. The stalker, orders and vehicles

### 7.1 One chain for everything the player controls

`PlayerPlugin::build` (`player/mod.rs`) puts the player's frame in
**one `.chain()` of 14 systems** in `Update`, under `InGamePhase::Running`:

```mermaid
flowchart LR
    A["issue_move_order"] --> B["replan_order"]
    B --> C["respawn_player"] --> D["interact_vehicle"] --> E["move_player"]
    E --> F["drive_vehicle"] --> G["steer_carrier"] --> H["pose_wheels"]
    H --> I["sync_spotlight"] --> J["sync_order_markers"]
    J --> K["animate_stalker"] --> L["pose_stalker_body"] --> M["swing_coat"]
```

Read the chain as orders, then motion, then the markers and the body pose that
follow them. Any reordering changes one frame of lag somewhere, which is why it
is one chain and not a set of `.after()` pairs.

The camera is `gt_camera`'s rig, wired by `camera::add_camera` in the same
`Update`: `OrbitCameraMouse` (the right drag and the wheel) → `aim_focus` →
`OrbitCameraPan` (the arrows, the middle drag and the window's edge, behind the
closed map) → `settle_roam` (`OrbitCameraAdjust`) → `aim_view`, which runs after
`move_player`, `drive_vehicle`, `steer_carrier` and `fly_galosh` and after the
adjust hook → `OrbitCameraPlace` (the crate's shown view, then `floor_under_eye`
in `OrbitCameraFloor`, then the placement) → `place_ears` → `fit_view_to_zoom`.
The drags and the roam run before `issue_move_order`, so the stalker walks and
steers by this frame's view; the aim runs after they move, so the view is on
them the same frame. `OrbitCameraSystems` is held with `InGamePhase::Running`;
`OrbitCameraMouse`, `OrbitCameraPan` and `OrbitCameraPlace` also with
`CutScene::Off`, so a cut scene leaves the camera where it is. The crate's
cursor system runs after the rig and outside its conditions, so a held rig frees
the cursor.

Outside the chain:

| System | Gate | Order | Why |
|---|---|---|---|
| `drive_patrol`, `drive_traffic`, `flash_beacons` | Running | free group, unordered | AI vehicles do not read the player's input |
| `drive_carrier` | Running | `.after(steer_carrier)` | The carrier's autopilot yields to a frame the stalker steered |
| `run_carrier_tracks` | Running | `.after(drive_carrier)` | Tracks scroll from the frame's final speed |
| `draw_order_route` | InGame | | The route line stays visible under the pause menu |
| `add_camera`'s rig (`gt_camera`), `aim_focus`, `settle_roam`, `aim_view`, `floor_under_eye`, `place_ears` | Running, and the input and placement sets `CutScene::Off` | the sets above, and the aim `.after(move_player, drive_vehicle, steer_carrier, fly_galosh)` | The view reads the stalker's move of this frame; the rig's own cursor system frees the cursor whenever the rig is held |
| `despawn_player` | OnExit(InGame) | | Despawns Player, Camera, `Ears` and the Patrol only |

### 7.2 Core types

| Type | Where | Holds |
|---|---|---|
| `Player` | `player/mod.rs` | Requires `Locomotion`, `MoveOrder`, `StreamAnchor`; walk 1.8, run 4.5, crawl 0.7 m/s, jump 3.65 m/s up; crouch 1.0 m/s (`actions.rs`); `walk_rules` puts those four speeds on `STALKER_WALK` |
| `Locomotion` | | `gt_collision`'s `Walker`, read and written through `Deref`: velocity, derived `Gait`, `Posture`, exclusive `WalkAction` owner, actual grounded/vertical state and cosmetic `JumpPose`; plus the pickup (`PickupState`, action `Busy`) and the eased effort |
| `MoveOrder` | `gt_path::WaypointOrder`, re-exported by `player/orders.rs` | Waypoints, stops, pass flags, stall tracker, on the default `WaypointRules`; `give`, `append`, `hold`/`release` (Shift), `wants_replan`, `replace_leg`, `steer`, `track_progress`, `Turning{InPlace, Reversing}` |
| `Mobility` | `player/path.rs:29` | Per-mover radius, deepest water and steepest grade |
| `Driving(Entity)` | | On the stalker while seated; the vehicle entity |
| `Seat` | | `can_enter`, the door point |
| `Vehicle`, `Carrier` | `player/vehicle.rs`, `vehicle/carrier.rs` | Separate types: the carrier is **not** a `Vehicle` |
| `OrbitCamera` | `player/camera.rs` | Zoom, yaw, pitch, focus, `roaming` |
| `Ears` | `camera.rs:130-133` | `SpatialListener` from `audio::listener()`, `ViewFocus`, and `StreamAnchor` only while zoom < 250 m |

| Mobility | Radius | Max water | Max grade | Notes |
|---|---|---|---|---|
| `ON_FOOT` | 0.35 m | 1.05 m | 1.0 (45 deg) | Slope-blind retry allowed |
| `BY_CAR` | 1.7 m | 0.60 m | 0.66 | |
| `CARRIER_ROUTING` | 2.3 m | 1.5 m | 1.0 | Hull height 3.92 m |

**One `MoveOrder` for every mover.** The stalker carries it whether on foot or
seated, and `drive_vehicle`/`steer_carrier` read it through `Driving`. A flip of
`Driving` cancels the order (`sync_order_markers`), so a route planned for feet
is never driven.

### 7.3 A click, end to end

```mermaid
sequenceDiagram
    participant M as Mouse
    participant I as issue_move_order
    participant C as cast_to_ground
    participant R as route
    participant P as find_path (fills gt_path's TripGrid)
    participant O as MoveOrder
    participant D as move_player or drive_vehicle
    participant RP as replan_order
    M->>I: left click, Shift for a waypoint
    I->>C: viewport ray, last frame's camera
    C-->>I: ground point: march, then 24 bisections on mesh_height_at, 12 km reach
    I->>R: from, to, driving?
    R->>R: pick Mobility, pass, obstacle filter
    R->>P: margin 28 m, then 84 m
    P-->>R: smoothed waypoints or None
    R->>P: on foot only: grade infinity retry
    R-->>O: give, or append with Shift
    loop each frame
        D->>O: steer, track_progress
        O-->>RP: reached a stop, or stalled
        RP->>P: replan the next leg
    end
```

1. **Hit.** `cast_to_ground` (`orders.rs:368`) marches the ray in steps of half
   its clearance (0.25-64 m), then bisects 24 times against `mesh_height_at`.
   The same function serves the tooltip.
2. **Route.** `route` (`orders.rs:266`) picks the `Mobility`, whether the mover
   holds an Institute pass, and which colliders block it. A collider is skipped
   when the mover could crush it (`Weight` under its mass), when it is the
   mover's own hull, or when it is a boom that would open for this mover.
3. **Search.** `find_path` (`path.rs:50`) hands the trip to `gt_path`'s
   `TripRules::find` (`TRIPS`), which tries a box of the two ends padded by
   28 m, then by 84 m, calling `fill` on a fresh grid for each:
   - picks a cell of `max(0.5, sqrt(area / 260,000))` m, so a long trip stays
     under about 260k cells;
   - reads the ground each pillar is reached from off one `mesh_patch` of the
     box plus `GROUND_SLACK` (8 m), not nine `mesh_height_at` calls a pillar;
   - Roadside's `rasterize` marks the box: a cell is blocked by grade (from `MeshPatch`), water
     deeper than the limit, or a pillar grown by the mover's radius; steep rims
     are marked but **not grown**;
   - the crate then moves a blocked start or goal to the nearest free cell
     within 48 rings;
   - runs 8-connected A* with an octile heuristic and no corner cutting;
   - string-pulls the result.
4. **Fallback.** For the stalker only, a failed search retries with grade
   infinity: "a steeper wall is a scramble, taken only when no gentler way joins
   the trip" (`orders.rs:38-40`). The stalker can scramble; a car cannot. A vehicle
   is searched with `Reach::Nearest`: when A* exhausts the reachable cells
   without the goal, `search` returns the path to the one nearest it (octile
   distance, the cheapest of equals), from the wider of the two searches, so the
   vehicle drives as near as it can get and stops; `replace_leg` moves the stop
   to that end. Only when it can get no nearer than its start is there no order.
5. **Order.** `give` replaces the order; Shift `append`s it and `hold`s it until
   Shift is released.
6. **Replan.** `replan_order` re-runs a leg when the mover reaches a stop or
   stalls (`WaypointOrder::wants_replan`), "now that the scenery colliders around
   it have streamed in" (`orders.rs:241-242`): a far leg was planned without
   them.

**Why a grid A* and not a navmesh.** The ground is a height function, obstacles
are upright pillars, and every mover has a different radius, grade and water
limit. A per-request raster over a bounded box needs no baked data that would
have to follow terrain edits, and the cell size adapts to the trip.

**Why the wide second box.** It covers a winding road's laps: "the crater's
spiral reaches 44 m past its floor" (`path.rs:11-14`).

**Why rims are not grown.** "Growing it too would close a road cut only a
little wider than a vehicle (the crater's deep laps leave 6.1 m of passable
ground for the carrier's 4.6 m)" (`path.rs:160-162`).

### 7.4 On foot

`move_player` (`player/mod.rs`) each frame:

1. Cut scenes and dying bodies suppress controller ownership (`Walker::hold`:
   no velocity, no roll, `Overridden`). WASD (camera-relative) cancels a click
   order; Shift runs when standing. It then builds the frame's `WalkIntent`
   (direction, requested posture, run, jump, the roll key and the four roll
   keys' held state, the next waypoint of an order), the `WalkLimits` (below)
   and the posed pillars (`walk_pillars`: one slice, in the query's order, each
   marked a fence or not, solids the 90 kg stalker knocks down left out) with
   the terrain height and water depth closures, and calls `Walker::step`.
2. Query `player/effort.rs` capabilities from actual `contact_under`
   supporting surface, water, bog and current carried capacity; prefer the
   strongest surface penalty (not stacked). Load comes from the shared
   `Inventory` resource (small slots divided by four, or full if any big item
   is carried); only the native `CarryLoad` fixture overrides it. The walker
   caps run/jump/roll by those scales and the rules pick the pace, preserving
   injury and prone restrictions.
   Full load scales run continuously on firm ground; the bog remains no-run. Capabilities
   apply immediately, unlike the smoothed stride/pitch and pose feedback.
3. The walker resolves the requested posture (Ctrl, Left Alt, standing)
   against posed-solid headroom, then steers planar velocity every Update:
   accelerate at up to 150 m/s² and brake or reverse at up to 600 m/s², capped
   to the selected pace and, for an order, the distance to its next waypoint.
4. It sweeps in steps at most half the body's radius, using `push_out` then
   `fence_out` at each step (section 6.5), so a long frame cannot cross a pillar.
5. `can_wade` refuses steps into water deeper than 1.05 m (0.28 m crawling),
   unless they move out of deeper water.
6. Ground at `mesh_height_at`, raised by `support_height` onto a pillar top.
7. Before raising the body, it rejects uphill displacement into a roof and caps
   vertical motion at the first overhead surface. Takeoff owns its Update
   ahead of standing climb; `climb_top` otherwise lifts the stalker at up to
   1.2 m/s (scaled by effort) onto a climbable solid ahead.
8. Snap down when within 0.5 m of the ground, else fall. `JumpPose` follows
   rising/falling state and a 0.2 s landing presentation without locking input.
9. Q/E/2/3 select left/right/forward/back relative to current facing
   and cancel the route, preserving facing throughout the
   roll. Its clock and collision sweep remain authoritative; subsequent
   steering bends travel but does not change the selected clip.
10. The step's result comes back as `Walked`: a roll started this frame
   cancels the order, and a step tracks the order's progress and eases the
   effort. A collection update can own a stationary reach (`PickupState`);
   `move_player` ends it when the body was airborne before the step (the
   pre-step grounded state), is not standing, is asked to move, or has jump or
   roll pressed, and labels a grounded body with a pickup `Busy`.
11. The walker sets the derived gait for the animation (`animate_stalker`,
   `pose_stalker_body`, `swing_coat`). A stationary crouch is still, but neither
   crouch gait is prone.

The player's `Gltf` is preloaded as a whole; after its scene is ready,
`prepare_stalker_animations` resolves fourteen required player clips by name and
builds the graph, refreshing it after a reload; a missing name disables the
graph and foot correction with an error rather than using another index.
The animator samples the accepted root displacement after `move_player`,
advances walk/run/crouch cycles by 1.5/2.7/0.9 m of travel, modestly shortened by the shared effort stride scale, and reverses the phase for
backward travel. A large teleport does not become a stride. After
`AnimationSystems`, `pose_effort_spine` adds bounded forward lean to the
stalker-only spine and preserves its raw clip rotation for paused/culled
frames; then `plant_stalker_feet` follows each stance ankle's contact
on terrain or the posed, possibly moving, supporting collider. Its two-bone
solve (`gt_anim::solve_leg` and `turn_joints`, with Roadside's 18 cm reach) limits correction and reach, and adds a phase-bounded 7 cm maximum
mud lift to the swing foot without changing stance anchors. A stop fades stride anchors across the clip
blend before replanting from settled idle; a new stride likewise waits for its
blend before acquiring anchors. It stands aside for prone, crawl, jump, climb,
driving, sling, a pitched body, `ExclusiveAvatarPose`, or an unseen rig whose
graph has been lent away. While paused it reapplies the last displayed planted
pose; on death it hands that pose to capture once before the authored writer.
If a culled rig loses planting eligibility, it discards that snapshot,
including on the death frame, so the live body pose is captured instead.
The displayed-pose record reads after the death writer, and player clip and
blend clocks do not advance while paused or unseen. Native physical recovery
claims the exclusive marker and animation graph until the supported rise,
fatal handoff or lifecycle reset.

A body with `Dying` is posed after all of that, in `PostUpdate`
(`DeathPoseSystems`, after `AnimationSystems`, before transform propagation):
`write_dying_poses` puts `pose(motion, t)` on the body as a `gt_anim::RolePose`
(and takes it off when `Dying` goes); `gt_anim`'s `capture_held` holds the model's
transform and each role bone's turn, with its parent's turn in the model, the
first frame the pose is there; `lay_roots` and `lay_bones` then write
`held * pose` each frame, so nothing accumulates and the paused clip underneath
cannot overwrite it; when the `RolePose` is removed they write the held pose back
(the root's scale too, which no other system resets). The order is the
chain's: `write_dying_poses`, a sync point, `OverlaySystems::Capture`, then
`Lay`, so a death is held and posed in the frame it starts. A role's turn is in model axes, conjugated into the bone through
its parent's held turn, which is why the A-posed soldier rig and the T-posed
humanoid rig share one curve (`player/animation/death_rig.rs`).

```mermaid
flowchart LR
    D["Died { who, cause, at }"] --> S["start_dying: Dying { motion(cause), t0 = DeathClock, at, yaw } + Unreported(outcome)"]
    D --> U["die: Fallen, InGamePhase::Dead"]
    S --> F["freeze_dying_clips (On Add Dying)"]
    S --> P["DeathPoseSystems: write_dying_poses, then gt_anim Capture and Lay: held * pose(motion, DeathClock - t0)"]
    S --> R["report_deaths: age >= beat -> DeathOutcome, once"]
    U --> M["mourn: drain, titles and MOURNING count from the beat; up to 5 s for GPU headroom"]
    M --> RS["Respawn"] --> C["recover_the_dead: remove Dying, Maimed, a held outcome; thaw clips"]
```

The death clock is a resource of its own (`DeathClock`, ticked in `PreUpdate`
outside `InGamePhase::Paused`) because game time runs on under the pause menu:
the world clock and the anomalies' cycles read it, and a dying NPC must hold
still there. The splash waits for the motion's beat (`DeathMotion::beat`) before
it drains (`ui/death.rs`, `DeathSplash::beat`): with a 1.4 s drain starting at
once, a grinder's 2.4 s wringing would play under gray. A soft leg (`Maimed`,
from a witch's jelly) halves `walk_speed` and blocks run and jump in
`move_player`, and `limp_maimed` (in `DeathPoseSystems`, before the capture)
wobbles the left shin over the clip; `cure_in_yard` and a respawn clear it.

#### Separate A12 sandbox (native flag and feature only)

`main` branches before stock plugin construction to
`player/ragdoll_experiment::run` only for the explicit supported flag. The
sandbox loads the unchanged stalker GLB and named clips and instantiates an
isolated root and a deterministic crossing fixture based on the car's
`HullModel`/contact fit. No normal `Player`, `Died`, `SavePlugin` or stock
scene is registered. Native stock builds link Avian for A8 local source
mirrors, A9 recovery and A10 native impact adapters; the headless A7 example remains independent.

```mermaid
flowchart LR
  U["Update: immediate intent + accepted travel"] --> F["FixedUpdate: swept relative fixture contact"]
  F --> G["FixedPostUpdate: bounded floor and pillar mirrors"]
  G --> P["Avian: 120 Hz, six substeps"]
  P --> S["sample solved poses and settling"]
  S --> W["PostUpdate: after AnimationSystems; before TransformSystems"]
  W --> B{"pose owner"}
  B --> A["Controlled: named animation"]
  B --> R["KnockedDown/Settling: interpolated physical bones"]
  B --> K["GettingUp: checked face-up/down pose keys"]
  K -->|"support or clearance fails"| R
```

The game floor mesh itself supplies triangles to the sandbox's rendered and
physics tiles; terrain preview colors come from the game footing rather than
a duplicate height or surface model. Nearby game pillars mirror by source
entity/index, including the kinematic moving car that retreats after contact,
and release stale proxies outside a padded sweep. Environment layers exclude
mutual environment contact. F6 stages a low ceiling only once the settled
body’s envelope is clear, so the actual standing query determines obstruction. F7 moves the fixture to a shallow, sloped baked
mire selected deterministically; it does not load the Zone's other scenery,
anomalies or gameplay systems. Recovery starts from the physical pelvis
location, checks support and a standing reserve, then validates proposed pose
samples against terrain and solid envelopes; rejected samples restore the
last clear pose and re-enter physics. Reset/fatal-override discards all bodies
and joints and returns to the firm fixture. Camera position/aim follow a
smoothed stable focus, not the tumbling bones' rotation. A9 shares the rig
and recovery placement queries; the lab's automatic fixture contacts stay
in its own app.

#### Native A8 collision bridge

`main` installs `player::ragdoll::RagdollCollisionPlugin` alongside the
other native plugins. The ordinary player and sources remain under their
current gameplay controllers. The warm patch contains the 3×3 local
16 m terrain tiles; its triangles are built by the terrain's detail-grid
method. Before the solver prepares, gather the padded sweep of every
`RagdollCollisionRegion` segment over 0.25 s (the component requires a
60 m/s speed cap). Each tagged segment retains a stream anchor, so body
proxies remain sourced from the actual scenery, dressing and wall colliders
after the camera or player moves away. The source streamer retains neighboring
128 m tiles, beyond the 15 m maximum predicted sweep plus 2.5 m margin.
Source mirrors are keyed by gameplay entity and pillar index; prune absent
or out-of-range sources, update changed geometry/poses in place, and use
kinematic bodies for real moving vehicles. Native physics runs at 120 Hz with
six substeps only when tagged rigid bodies exist in Running. Its main
schedule sets sleep when no tagged segments exist, bypassing redundant
full-scene transform propagation. Environment shapes exclude mutual collision. The fixed schedule gathers before Avian Prepare,
while the warm ordinary-player region updates after ordinary transform
propagation. A9 owns the physical segments during game knockdowns.

#### Native A9 playable pose ownership

`ragdoll/recovery.rs` binds the normal scene's rig before animation,
caches a raw evaluated idle once, and consumes `Knockdown` after
`DeathPoseSystems` but before remembering the displayed feet and before
transform propagation. The message only starts while running, on foot and
without competing story/death ownership. Stop the animator's active clips;
`ExclusiveAvatarPose` suppresses movement, clip choice, pitch, coat, feet,
effort and pickup overlays. FixedPostUpdate samples solver poses and measures
rest. The interpolated skin uses the existing hierarchy and a stable player
root; no camera follows a rigid body's orientation. The body, its rest window,
the get-up facing and its ground fit are `gt_ragdoll`'s; `ragdoll/rig.rs` only
resolves the crate's humanoid and tags the playable segments for the bridge.

```mermaid
flowchart LR
  C["Controlled: evaluated clip + overlays"] -->|Knockdown| K["KnockedDown: interpolated solved skin"]
  K -->|low speed| S["Settling: accumulate measured rest"]
  S -->|movement| K
  S -->|supported clear standing reserve| U["GettingUp: rebased authored rise"]
  U -->|blocked sample| K
  U -->|clear completion| C
```

The rise checks the current supported resting location and samples an
authored face-up/down pose key path on a yaw-only root. Nearby live game
colliders are collected once per update using cached source bounds; sample
checks reuse that snapshot. Bodies and joints are explicitly destroyed on
rise, re-created at the last clear pose on rejection, and discarded if a
competing death or scene transition takes ownership. Recovery resumes the
same evaluated idle endpoint. F1/F2/F3 and F6/F8 are available only in the
normal app with `--stage-knockdown`; A10 adds actual impact
producers and complete lifecycle verification.

### 7.5 Driving

```mermaid
flowchart TD
    I["W/S, A/D, Space, or the autopilot"] --> SS["substeps = ceil dt times max 40, predicted travel over 0.25 m"]
    SS --> ST["gt_drive Wheeled::step per substep"]
    ST --> T["four tire contacts: heights, traction, grade"]
    T --> H{"hull blocked or too steep?"}
    H -- "no" --> MV["move and pose"]
    H -- "yes" --> FB["straight step without the turn"]
    FB --> H2{"still blocked?"}
    H2 -- "yes" --> STOP["stop"]
    H2 -- "no" --> MV
    MV --> W["pose_wheels, sync_spotlight"]
```

- **Substeps.** `drive_vehicle` calls `gt_drive`'s `Wheeled::advance`, which
  runs `ceil(dt x max(40, predicted / 0.25))` substeps, so no step moves more
  than 0.25 m: "bound travel per sweep even at the higher top speed and when
  sliding". The numbers are `CAR_BUILD`'s (`DriveRules::STOCK`); the ground is
  a `Ground` of closures over `Terrain` (`with_car_ground`).
- **Contact.** `Wheeled::step` samples four tire points on `mesh_height_at`
  (`gt_drive::sample`), derives pitch, roll and traction, and refuses a step
  whose hull overlaps a pillar (`hull_blocked`, which `drive_vehicle` reaches
  through the `collides` closure). If the turn is what blocks it, a straight
  step is tried, so the car slides along a wall instead of sticking.
- **Autopilot.** `gt_drive::autopilot` reads a `Leg` that Roadside's thin
  `autopilot` wrapper fills after asking `MoveOrder::steer` (look-ahead with
  1.7 m slack; arriving clears the order):
  - throttle drops when the stop is within the stopping distance `v^2 / 16`;
  - steering is the heading error times 2.2, clamped;
  - **bend braking** (`bend_limit`): a turn of over 0.35 rad within 8 m, seen 5
    m ahead, caps speed at `sqrt(bend^2 + 16 x room)`, with a bend speed of 8
    m/s for the car and 5 for the carrier. "At 8 m/s it turns an 8.7 m circle
    (the crater road's bends are 9.5-15 m), at its 24 m/s top speed 24 m"
    (`CAR_BEND_SPEED`).
  - **Back-off.** `track_progress` calls a stall when speed stays under 0.15 of
    the intended speed for 0.8 s; the vehicle then reverses (throttle -1) up to
    6 m and retries the leg: a car pressed nose-first against a rock cannot turn
    onto it in place, and needs more than its own length of room to swing
    round. An order may spend 18 m of back-off in all, three full back-offs
    (`gt_path`'s default `WaypointRules`).
- **Camera.** The camera does not swing behind the car under the autopilot, so
  a tactical view stays put.

**Enter and exit** (`interact_vehicle`, F): enter takes the nearest `can_enter`
seat within 1.65 m. Exit tries the right side, then the left, the tail and the
nose, and needs the car on the ground. Respawning while seated parks the car.

### 7.6 The camera

The input, the zoom pitch, the pans, the cursor grab, the follow lag and the
ground clearance are `gt_camera`'s, set on the camera by `stalker_orbit`,
`stalker_controls` and `stalker_view`; the crate's `arch-readme.md` has its
settings. Roadside's own half:

- `aim_focus` (after the mouse and the map's keys, before the pans, behind the
  closed map): the orbit's focus starts at the roam point or the stalker's feet,
  and P/C work here — P holds the view where it stands (`ViewRoam::free_focus`,
  the HUD's free-camera banner reads it), C returns to the stalker. `ViewRoam::aimed`
  records the point the pans started from, so `settle_roam` (in
  `OrbitCameraAdjust`) can tell their move from the stalker's: a focus that
  left the aim becomes the new roam point (the crate's `focus_bounds` already
  clamped it to `TERRAIN_HALF_SIZE`).
- `aim_view` (after the stalker's move): the focus is the roam point at
  `mesh_height_at + 1.6`, or the stalker + 1.6 (2.1 seated); the lag is
  `Lag { focus_rate: [22; 3], max_lag: 1.4, distance_rate: 14 }` on foot and
  `[12, 7, 12]` seated.
- `floor_under_eye` (`OrbitCameraFloor`): the terrain under `OrbitView::eye()`,
  over its rendered surface; the view's clearance (0.5 m) lifts the eye.
- `place_ears` (after the placement): `Ears` at `OrbitView::focus()` with the
  camera's rotation.
- `hold_arrows_for_inventory` takes the arrows out of the camera's `PanKeys`
  while the carried list is open (the list has them then), and gives them back
  when it closes; the middle drag and the edge pan still roam meanwhile, as
  before. The pans' run condition `map_closed` stops them whole while the M map
  is open, which owns the arrows
  (`gt_map`'s slide), and they are ordered after the map's own key
  systems (`ui::MapArrows`) so both read the open state the M toggle just
  settled: the opening frame slides the map, the closing one roams the camera.
  `MapArrows` itself stands down for a whole cut scene
  (`in_state(CutScene::Off)`), its first frame and the pause-and-resume frame
  within it included: there the scene's own `PreUpdate` swallow has not run, so
  a held M or arrow could reopen and slide the map
  `OnEnter(CutScene::Playing)` had just closed.
- `fit_view_to_zoom`: far plane `max(CAMERA_FAR, 2.5 d + 800)`, sun shadow
  distance `clamp(2.5 d, 150, 3000)`.

**Golden trace.** `src/player/camera_trace.rs` (test only) drives `add_camera`'s
rig and Roadside's aim
through the input plugin's own resources — wheel lines and pixels, a right drag
with its press frame, a middle drag, both buttons at once, Shift on a right
drag, arrows with the pointer in the window's edge, the map open and closed, a
cut scene, a pause, P, C, a seated turn and a reset — with Red walking a fixed
line under the camera, and records one row a frame (the orbit, the roam, the
cursor, the placed camera and the ears) into
`tests/fixtures/camera_trace.csv`: `record_camera_trace` writes it,
`camera_trace_matches_the_fixture` reads it. The `gt_camera` swap reproduces
it, save the one difference the design accepts: on the 30 frames a cut scene
holds the rig (`CURSOR_FREED_FRAMES`, 237 to 266) the cursor is free, where the
old code kept the right button's grab.

**Why the ears are at the focus.** "Hears the Zone from the camera's focus, not
from the raised camera itself" (`Ears` in `camera.rs`): zoomed out to the map,
the camera is kilometres up.

### 7.7 The Institute carrier

```mermaid
stateDiagram-v2
    [*] --> Parked
    Parked --> Out : 150 s
    Out --> Away
    Away --> Pivot : 90 s
    Pivot --> Home
    Home --> Pivot2
    Pivot2 --> Backing
    Backing --> Parked : 1.5 s
    Parked --> Taken : stalker boards
    Away --> Taken : stalker boards
    Taken --> Taken : permanent
```

- `steer_carrier` (in the chain) drives it when `Taken`; `drive_carrier` (after
  it) runs the `Leg` machine otherwise. Cruise 7 m/s, 3 m/s in the yard (75 m)
  and on bends; `Footing` keeps the tracks on the ground.
- While driven: look-ahead 10 m forward and 3 m astern, turn rate 0.6 rad/s;
  fallbacks full step, straight step, turn in place, stop.
- `run_carrier_tracks` scrolls the `TrackLinkL/R` nodes.
- `Taken` is saved (section 4): once the stalker takes it, it stays where they
  leave it.

### 7.8 Patrol and traffic

- **UN patrol** (`vehicle/patrol.rs`) drives a fixed loop (`on_loop`, closed-form arcs and straights) at 7 m/s,
  4 m/s on bends, ignoring traffic and pedestrians.
- **Harmont traffic** (`vehicle/traffic.rs`): cars keep 2.5 m right of the road
  centre, round corners on 9 m Bezier arcs, and stop when something is
  `in_the_way` (0-11 m ahead, under 3 m to the side). Two cars blocking each
  other yield to the lower `Entity` id, so they never deadlock.
- `flash_beacons` animates the light bars.

**GLB node-name contracts.** `pose_wheels` finds `WheelFrontRight`,
`WheelFrontLeft` and the rear wheels by name; the carrier's `WheelL*`/`WheelR*`
and `TrackLinkL/R`. A re-export that renames a node silently freezes it.

### 7.9 Invariants and pitfalls

- A stop must equal a waypoint exactly; `track_progress` compares them.
- The click ray uses last frame's camera transform (the chain runs before
  propagation).
- `find_path` is synchronous: a click can run up to four searches (two boxes,
  then the slope-blind pair) in one frame. Near the crater that is 14-67 ms
  once the tiles under it are sampled, 46-129 ms before (`time_click_orders`,
  an ignored release test that prints each click's cost and a fingerprint of
  its waypoints).
- Most player queries use `.single()`: there is one stalker, one camera, one
  `Ears`.
- The free group (`drive_patrol`, `drive_traffic`, `flash_beacons`) is unordered
  against the chain; nothing in the chain reads their output in the same frame.

#### Native A10 movement impact and lifecycle

`ragdoll/impact.rs` captures actor/root and hull transforms in PreUpdate;
PostUpdate runs the relative sweep before the existing `receive_requests`
handoff. The accepted pair displacement uses one render dt regardless of
the number of fixed updates. Pose the ordinary hull's local collision
pillars with both transforms, solve horizontal swept entry, check vertical
overlap and closing/hull approach speed. The earliest valid source emits
one event; its contact latch remains until the hull clears the avatar. A confirmed pose handoff stops the involved
autonomous mover and holds its ordinary lane motion near the physical avatar.
Uninvolved traffic and player-driven vehicles retain their controls.
If the actual settled stand is blocked, `ragdoll/clearance.rs` checks whether
that held source is the sole obstruction and previews a reverse lane step.
The ordinary traffic, patrol or carrier route state and posed hull change
only after a continuous local collision check accepts the step. The maneuver
has a fixed 1.25 m route budget and leaves the physical actor untouched.
Transitions from airborne to grounded use actual vertical drop and the
pre-contact motion. Neither detector changes stock movement.

A shared Respawn cursor in recovery consumes reset before the fixed
physics sets or in PostUpdate if the frame has no fixed tick. The reset
invalidates the pending knockdown and clears the old physical rig;
existing save restoration selects the actual logical root. Dying removes
physical segments but leaves the displayed silhouette for the authored
death systems; save while physically down selects a nearby clear standing
point with the same persistent schema and does not rely on movable hulls
for support. Render visibility only suspends
animation graphs, never the physical simulation. The optional
`--stage-natural-impact` helper creates a starting traffic/airborne setup
without directly emitting an impact.


## 8. Time, weather, light and fog

### 8.1 The atmosphere chain

`gt_atmos`'s `AtmosSystems::Sky` set (`advance_clock`, `blow_wind`,
`light_the_sky`, chained) runs under Running, after `sky::set_clock_rate`
(the T key). `WorldPlugin` runs one `Update` chain under Running after the set:

```mermaid
flowchart LR
    R["set_clock_rate"] --> C["advance_clock"] --> W["blow_wind"] --> L["light_the_sky"]
    L --> PL["sway_full_plants"] --> SV["survey_around_stalker"] --> OR["offer_rescue"]
    OR --> TF["follow_terrain_fog"] --> DF["update_distance_fog"] --> CU["update_cutaway"]
    OR --> MP["move_player"] --> OC["OrbitCameraPlace"] --> VP["ViewPlacement"] --> GF["feed_zone_fog"] --> FF["AtmosSystems::Fog (feed_ground_fog)"]
    L --> GF
```

`AtmosSystems::Bend` (the crate's `bend_wind`) runs after the sky too, but paused as well. The fog's feed
(`AtmosSystems::Fog`, `feed_zone_fog` before it)
must follow `light_the_sky`: it reads the exposure the sky just set, so the fog
is lit for the same frame as everything else. The feeds also follow
`ViewPlacement` (the set for `place_ears`, after the ordinary orbit placement);
the focus-derived ground and mist parameters must use the same camera
placement as the overview fade. `light_the_sky` lights only the
cameras marked `SkyCamera`: the player's camera has it, `world/indoors.rs` takes
it off in an interior and gives it back on leaving.

### 8.2 Weather is a function of the clock

- `WorldClock` holds hours. `Atmos::weather(&clock)` is rebuilt **every frame** as a
  pure function of the day number and the hour, so the save only stores hours
  (section 4) and a reload shows the same sky.
- The first day is forced `Humid`; a new run starts at 06:15, so the first
  thing the player sees is a foggy dawn.
- Humidity follows the Magnus formula from the day's temperature and dew point;
  fog density is `smoothstep(0.84, 0.995, humidity)`.
- Two days blend across midnight, so the weather never jumps.
- **Wind** (`gt_atmos::blow_wind`): `velocity = veer.rotate(weather.wind) x (1 + 2.5 x
  gust)`, with the gust and veer redrawn in 24 s slots and eased between them.
  `Wind` feeds the plants' `ShaderBuffer`, the crowns, the stalker's coat, the
  fog drift and the clouds.

**Why pure.** Nothing about the weather needs to be stored or simulated, so it
can't drift or desynchronise between systems, and time-lapse (T, 40x) is free.

### 8.3 `light_the_sky`

- The sun runs along a latitude of 50 deg. `RAW_SUNLIGHT` scales by elevation,
  cloud cover and haze. The moon is `sky.rs`'s `MOON_LUX` 1,800, much brighter than a real
  moon, so that nights stay playable.
- Only one shadow-casting directional light at a time: the sun by day, the moon
  by night.
- Exposure: `EV = lerp(9, 13, day) - cloud x day`. Light and emissive values are
  tuned for EV 13 in physical units, never by adding ambient light (CLAUDE.md).

### 8.4 Ground fog and clouds: a custom render pass

```mermaid
flowchart TD
    subgraph MAIN["Main world"]
        GF["gt_atmos::GroundFog component on the camera: 17 vec4"]
        FF["FogField: 513 x 513 Rgba16Float, 8 m texels"]
        SM["FogOverlay (the shroud's mask): R8"]
    end
    subgraph RENDER["Render world"]
        EX["ExtractComponentPlugin, UniformComponentPlugin"]
        ER["ExtractResourcePlugin for the field and the mask"]
        IP["init_pipeline, RenderStartup"]
        SP["specialize_pipelines, Prepare"]
        DR["gt_atmos draw_ground_fog node"]
    end
    GF --> EX
    FF --> ER
    SM --> ER
    EX --> DR
    ER --> DR
    IP --> SP --> DR
    DR --> POS["Core3d: after MainPass and render_sky, before EarlyPostProcess"]
```

- **Where it sits.** The crate's `draw_ground_fog` (`AtmosPlugin::fog`; `gt_atmos/src/plugin/fog.rs`) runs in `Core3d` after the main pass
  (opaque, `render_sky`, transparents) and before `EarlyPostProcess`, so bloom
  and tonemapping see the fog like any other light.
- **Bindings.** Group 0 is the view's own mesh-view bind group, so the fog is
  lit by the sun and moon through the view's lights. Group 1
  (the library's `types` module): 0 the `GroundFog` uniform, 1 the depth texture
  (multisampled or not), 2-3 the fog field and its sampler, 4-5 the overlay (the shroud mask)
  and its sampler.
- **Draw.** One fullscreen triangle, blend `One, OneMinusSrcAlpha`
  (premultiplied), GPU span `ground_fog`, in the main pass's render area
  (`Viewport::from_viewport_and_override`, smaller under an
  upscaler's `MainPassResolutionOverride`; none runs today); the shader maps pixels to NDC through
  `view.main_pass_viewport`, so the fog meets the depth it reads.
- **Failure mode.** If an extracted resource is missing the node returns
  without drawing: no panic, no fog.

The WGSL: the library (`gt_atmos::plugin::fog`, items 1-2) and Roadside's fragment (`ground_fog.wesl`, items 3-5):

1. **`march_ground_fog`**, up to 96 steps: jump to the fog ceiling, drop to the
   local fog top, take short steps through the layer with a jittered first step,
   `sample_fog` from the field, and re-light every 3 m in the Zone or 10 m in
   Harmont.
2. **`march_clouds`**: three layers at 170, 450 and 1,050 m, 18 steps each.
3. **`march_mist`**: the Zone mist that replaces the wall on the Zone's map
   edges, 16 jittered steps over the ray's span through three boxes (west,
   north, south), clipped to a ceiling `zone_mist` measures once from the
   terrain. `mist_edge` frays the band with ground-fixed noise,
   `clear_of_view` keeps the focus and the way to it clear, and the light is
   computed once per ray (sky plus unshadowed sun or moon). It composites in
   front of the ground fog and the shroud's smoke.
4. **Shroud**: unsurveyed ground (`shroud_at`, a +-9 m wobble on the mask) mixes
   toward smoke.
5. **Composite**: fog and clouds are ordered by the ray's direction (`ray.y`),
   so looking down shows fog over the clouds' shadow and looking up the reverse.

**The fog field** (`FogField`, built in the landscape task): 513^2 texels
of 8 m over 4,096 m. Each texel stores the ground height as a coarse step plus a
remainder, since a half float alone has too little precision at hundreds of
metres; an affinity of 0.6 pulls fog into hollows; alpha marks Harmont, where
the fog thins and the light step is coarser.

**Why a custom pass instead of Bevy's volumetric fog (inferred).** The fog has to follow
the ground (pooling in the marsh, thin on ridges), carry the fog-of-war smoke
and clouds in the same march, and cost one fullscreen triangle at a map-scale
zoom. Bevy's fog volumes are boxes tied to lights and don't know the terrain.

**Distance fog** (`update_distance_fog`) sets the camera's `DistanceFog`; the
terrain applies it itself under its low-ground mask (section 5.8), and
`follow_terrain_fog` keeps that mask's `fog_top` 6 m above the focus ground.

## 9. Living things: wildlife, mutants, people, guns, helicopters

### 9.1 Where they run

| Group | Schedule, gate | Order |
|---|---|---|
| `reset_waves` (after `RestoreProgress`, before `launch_machines`) -> `(launch_machines, move_wildlife, (move_mutants -> take_mutants -> (march_machines -> take_machines -> power_down_machines) -> keep_* -> fell_downed), dress_swarms -> buzz_swarms)` -> `pose_wildlife` -> `(fly_helicopters -> run_rescue -> spin_rotors)` | PostUpdate, Running, before `TransformSystems::Propagate` | chain (`world/mod.rs`); a newly taken mutant is downed before the fall, a machine is marched, then judged by the anomalies (`take_machines`), then stopped at the wall or when boxed in (`power_down_machines`) so a wreck an anomaly made wins over an ordinary stop (`machine_steps`, `world/wildlife.rs`), and `launch_machines` waits for `SavedProgress` to be gone; the blasts (`gt_vfx`'s `VfxSystems`: `set_off_blasts -> give_off_wisps -> burn_blasts`, a set ordered `.after(fell_downed).before(pose_wildlife)` in `world/mod.rs` and gated on `Running`) read this frame's `Blast` messages from `fell_downed` |
| `animate_dogs` -> Bevy `AnimationSystems` -> `pose_dogs` -> `ground_fallen_dogs` | PostUpdate, InGame, before transform propagation | After mutant movement and downing: playback follows accepted travel; living and frozen fallen skins are grounded after the clip is evaluated |
| `mark_trespassers -> aim_turrets -> fire_turrets -> fly_tracers -> (draw_beams, pose_turret_parts)` | Update, Running | chain (`turrets.rs:84-95`) |
| `move_guards` (`guards::add_guards`, after `NpcSystems`) -> `animate_guards` (`WorldPlugin`); townsfolk `mirror_bodies -> hold_at_kerbs` (before `NpcSystems`) and `note_points -> show -> move_townsfolk` (after) `-> animate -> follow_near_animators`; `lift_booms`; `notice_crawl_hole` | Update, Running (`NpcSystems` and `guards::GuardSystems` both) | the guards' motor and clips run after `gt_npc` steered their beats this frame (`world/mod.rs`, `guards.rs`) |

Creatures run in `PostUpdate`, after the stalker has moved in `Update`, so they
react to this frame's position, and before transform propagation, so their
pose is drawn this frame. Mutant movement, anomaly casualties and falling are
ordered with deferred insertions applied between them; the other motion systems
remain independent, except the machines' own three steps (march, judge, power down), which are ordered. A machine sent by
`launch_machines` this frame joins the march next frame (its spawn is a command).

**The guards on `gt_npc`.** Each guard spawns with a `WalkRoute` over its beat
(`Route::new(ends, Ends::BackAndForth)` with a rest at each end from `rests(i)`,
the same `lattice_hash` per guard and per end as before, started resting at the
first end with `pause`), an `Npc { arrival: Some(0.005), stop_gap: 0.0,
..Npc::new(1.2, 1.2) }` (it reaches each end to within 5 mm, never waits) and a
`Body` of its collider's radius. `Guard` keeps only `watch`. `move_guards`
takes `NpcMove::velocity × dt` at `mesh_height_at` and turns toward `toward`
while `NpcState::Walking`, else to watch; `animate_guards` and
`attach_guard_animator` read `NpcState::Walking` for the walk clip.

**The guards' golden trace.** `src/world/guard_trace.rs` (test only) spawns the
real guards through `spawn_guards` and runs `add_guards`' walking for 3600
frames, recording where each guard stands and whether it moved on every tenth
frame and on every frame it starts or stops walking
(`tests/fixtures/guard_trace.csv`, written by `record_guard_trace` and read by
`guard_trace_matches_the_fixture`). The comparison is the design's allowance for
the swap: the same number of stands in order, each stand's spot within 1 cm of
the old one's, its length within 2 frames, the k-th stand's first and last frame
within k frames (k counts the beat ends reached before it), and every frame
within 1 cm of the guard's beat. The crate takes a point the frame after a step
lands on it, so a rest is a frame or two longer; a 0.005 m `arrival` keeps the
guards reaching the very ends of their beats.

### 9.2 Wildlife rigs

- `Kind` has 16 species (13 creatures and 3 machines); for the unrigged scans,
  `Rig::build` (`wildlife/rig.rs`) takes the two
  strongest bone influences per vertex from the skinned scan, computes skinned
  bounds once and writes the inverse bind poses as `translation(-pivot)`.
- Motion is procedural: `pose_wildlife` swings legs from gait phase and clamps
  each foot to 1.12x the leg length; it skips creatures beyond their draw
  distance + 27 m from the player's camera (`PlayerCamera`; with the Golden
  Sphere's six probe cameras a plain `Camera3d` `single()` would fail and skip
  nothing).
- Routes are prechecked against the terrain and water when the creature spawns,
  not each frame.

**Why procedural rigs (inferred).** Most scans come unrigged or with a bare skeleton;
a handful of bones posed from the gait covers them without clip assets. The
Mutt is the exception: `wildlife/feral_dog.rs` spawns its authored 21-joint
glTF scene and named walk clip, without passing its weights through `Rig::build`.
One shared graph plays at accepted ground speed, pauses on a stop, death or
pause, and is lent to `UnseenRig` when no view sees it. A measured floor
offset and local terrain tilt ground the scene; its one walk is also sped up
for a sprint, not replaced by a run clip. Its physical target bounds do not
depend on the import scale. On falling, its frozen skinned surface is sampled
against the rendered ground; the resulting height is reused once it lies still.

### 9.3 Mutants

`spawn_routes` assigns two of the existing Mutts to the already-validated
circuit near (5.83, -243.45), with starts one-third of a circuit apart. It
retains the other species, site coverage, a Mutt near the Perimeter and ten of
the twelve original Mutt circuits. A `PackPatrol` advances one shared clock
while any standing packmate is within `ROAM` of the stalker; otherwise the
standing dogs hold their positions and clock together. Each dog keeps its own
slot, temperament and encounter decisions, steering back to the moving slot
after chasing or fleeing. A sunk dog returns to that slot, not its old starting
point.

`Mutant::decide` (`wildlife/mutants.rs:107`) runs a small `Activity` machine
(`:41-51`) per mutant, leashed to its home route:

```mermaid
stateDiagram-v2
    [*] --> Patrol
    Patrol --> Patrol : Neutral, stalker within 5 m, back away
    Patrol --> Inspect : Curious, within 18 m, 7.5 s
    Inspect --> Recover : time up or past 22 m
    Patrol --> Chase : Aggressive, within notice, 8 s
    Chase --> Attack : within reach and facing the stalker
    Chase --> Recover : time up or past notice plus 8 m
    Attack --> Recover : windup 0.52 s plus lunge 0.38 s
    Recover --> Patrol : 6 or 12 s, back within 13 m of home
    Patrol --> Flee : Mutt, AnomalyDischarged within 40 m, one yelp
    Chase --> Flee : Mutt, AnomalyDischarged within 40 m
    Flee --> Recover : 4 s at its sprint, away from the blast
```

**Mutts and the anomalies** (`wary.rs`). At spawn, `Wildlife` fixes its
sensing flag from a salted lattice hash of home cell, route phase and species;
roughly two thirds of Zone walking animals and mutants sense, including
packmates individually. No visible-signature or runtime-random dependency.
Birds retain their avoidance; machines always read the fences.
Before `decide`, a sensing mutant reads
`MuttSenses::sense`: `whining` (inside any whine radius) and one `Fence` per
anomaly within 16 m. `startle` may switch it to `Flee` first, and only when
it is not already fleeing, so several discharges give one yelp, even for
an oblivious Mutt. Sensing Mutts whine; other mutants snort and balk. After
`decide`, `walk_warily` caps travel at the walk while whining (not in
`Attack` or `Flee`), and `step` gets the fences unless `lured()` (`Chase` or
`Attack`): a candidate step is rejected when `deeper` (it lands farther inside
a keep-out than the creature stands now). Ground walkers share the fences
on patrol; pursuit or flight from a predator bypasses the fence read.
Each mover retains its own scratch buffer, clears it before reading a new
creature, and rejects distant footprints by their live bounds. Fences keep
the footprint outline and linked pole in creature-relative coordinates,
so no field query runs per candidate. **Why a separate
`Flee`:** the plan asked for a Mutt-only state; the fleshdeer's evasion is a
different path, and `Flee` takes priority over everything in `decide`.

**Mutants as victims** (`victims.rs`). The zone's `bodies()` in
`anomalies.rs` stays stalker and companions only (other streams edit it);
`take_mutants` judges mutants and slotted Zone ground walkers within
182 m or an active pack through `Senses::takes`, which runs the
same `effect` on a living, upright body; `take_machines` judges the
marching machines with `Senses::wrecks_machine`, the hull rule for a closed,
crewed, standing ground hull. The zone side, `feed_on_wildlife`
(`zone/senses.rs`, Update after `trigger_anomalies`), applies the meal one
frame later: grinder `calm_until`, sleeper `wake`, and `AnomalyDischarged`.
**Why the takes write the log themselves** (not `feed_on_wildlife` a frame
later): the body and its record must appear together. `keep_mutants` raises
any body taken for good whose slot the log does not name fallen (a load from
before its fall); a body with no record yet for one frame would be raised
the moment anything else changed the log. Laying synchronously and binding
`Lies(id)` in the same command batch, with the keep systems chained after,
leaves no such frame. **Why mutants are named by slot**: the living entity
is the body (one per mutant, so a load can never show it lying and walking);
its place in `spawn_routes` is fixed by the terrain and sites, so a save
names it without entity ids. Ground walkers have distinct slots (ground list
index + 1000; herd list index + 2000). Anomaly victims never refill; a
pre-fall load restores their seed, and no creature death pencils the map
or triggers a footprint reveal. Machines come in waves and are not kept
between runs, so a wreck is respawned from its record (`spawn_wreck`).
**Why the looks swap handles** (`looks.rs`, `dress_bodies`): a species' meshes
share one material, so a scorched or jellied body cannot be tinted in place.
The system swaps each mesh's handle for a copy made once per source material
(a `Local` cache keyed by source and look) and keeps the originals in
`Dressed` to put back when the body rises; per-body clones would grow with
the 48-carcass cap, and a per-frame tint would repeat what is fixed.

| Temperament | Behaviour | Numbers |
|---|---|---|
| `Neutral` | Backs away from a stalker within 5 m | |
| `Curious` | Walks up to 4.2 m and looks | notices at 18 m, follows to 22 m |
| `Aggressive` (mutt) | Chases, braces, lunges | notice 22 m, reach 1.76 m, sprint 5.3 m/s (`:71-73`) |
| `Aggressive` (chimera) | | notice 27 m, reach 2.45 m, sprint 6.1 m/s (`:80-82`) |

- **The dodge.** The mutant tracks the stalker while it braces (`WINDUP` 0.52
  s), then commits to one direction "so the strike can be dodged"
  (`mutants.rs:180`). The hit lands at `IMPACT` (windup + 0.58 of the 0.38 s
  lunge, `:23`) and only if the stalker's feet are between 0.9 m below and 0.58
  m above the mutant (`:328`): sidestep or jump.
- **Where they may go.** A mutant never leaves `LEASH` 37 m of its home
  (`:20`), keeps out of `SANCTUARY` 40 m around the hangar (`:19, 250`), and
  stays in the Zone; Harmont, the yard and an occupied vehicle are safe.
- A hit writes `Died` (section 10.4).

### 9.3a Machines

`wildlife/machines.rs`. The rigs and their meshes are built once in
`spawn_wildlife` and kept as the `WildlifeModels` resource, because machines
spawn long after the Zone opens.

```mermaid
flowchart LR
    CL["WorldClock hours"] --> LA["launch_machines: Waves::due, every 3 h, first on entry, six per wave"]
    LA -->|"wave(n): lattice_hash kind, start, heading, speed"| SP["spawn_seen under MachineYard + Machine"]
    SP --> MA["march_machines: shared keep-out, eastward legs, apply_travel, MotionSound"]
    MA --> TK["take_machines: anomaly judges the new pose"]
    TK --> PD["power_down_machines: wall or boxed in, only if not already Downed"]
    PD -->|"x >= PERIMETER_X - 4 or boxed in"| DW["Downed (powers down)"]
    TK -->|"taken"| DW
    GUN["fire_turrets"] -->|"hit"| DW
    DW --> FD["fell_downed: fall, lie, sink, despawn"]
    FD -->|"Downed::shot, first frame"| BL["Blast message"]
    BL --> SO["gt_vfx set_off_blasts: flash + particles under a BlastRoot"]
    SO --> BU["gt_vfx burn_blasts: age, swap stage materials, despawn at 9.5 s"]
    BL --> BOOM["audio/blasts.rs: play_blast_sounds"]
```

- **Why a shot machine blows up and one at the wall does not.** The guns'
  hit inserts `Downed::shot`; a machine that powers down at the wall gets
  `Downed::new`. `fell_downed` writes the `Blast` once, while the fall has not
  come to rest.
- **Why entity particles from one `BlastKit`.** Bevy 0.20 has no built-in
  particle system and the project adds no crates for one. About 70 parts per
  blast share two meshes and a handful of materials (`gt_vfx`'s kit, made at
  `Startup`), so a blast adds no assets; a fireball or smoke puff
  changes look by swapping to the next stage's material as it ages. The parts
  are rolled from the blast's position with `gt_vfx`'s copy of `lattice_hash`, deterministic like
  everything else in the world.
- **Why glow is lit black with additive blending.** An unlit material shows
  its black base colour alone; a lit, black, matte one with an emissive adds
  only the glow to what is behind it.
- **The yard's mecha stag.** `yard_mecha` gives one `Mechastag` an ordinary
  wildlife `Route` in the hangar yard, so `move_wildlife` walks it like a
  deer. It has no `Machine` marker and stands in Harmont, so neither the
  waves nor the guns touch it.

- **Why the wave number seeds them.** Every run sends the same machines in the
  same order: placements stay deterministic, as everywhere else in the world.
- **Why it waits for `SavedProgress`.** The restore jumps the clock on the
  first in-game frame; a wave sent before it would be followed at once by a
  second.
- **Why `reset_waves` clears the machines.** A load in place (the pause
  menu's L, the splash list, a respawn after death) writes `SaveRestored`
  after `RestoreProgress`; the marchers belong to the timeline being left, so
  `reset_waves` despawns them, resets the unsaved `Waves` resource to wave
  zero due `WAVE_HOURS` after the restored clock (a fresh entry launches at
  once, a restore waits three game hours) and `keep_wrecks` rebuilds the saved
  scrap from the remains log. It runs before `launch_machines`, so the new
  timeline can never be launched into from the old one.
- **Why march, judge, power down.** An anomaly takes a machine from the pose it
  just moved to; had the wall stop come first, `take_machines`' `Without<Downed>`
  would skip a machine the anomaly should have taken. The order is the only
  thing that keeps a wreck an anomaly made from becoming an ordinary stop.
- **Why eastward legs.** Machines share the Mutts' `wary` keep-outs, read
  the actual footprints and steer in half-meter legs with a 4 m look-ahead.
  The seeded heading breaks ties; travel never turns west. A boxed-in or
  sideways-stalled machine powers down. They still walk water beds like dry
  ground and head to the guns' stretch, tested against `guarded_span`.
- **Why `MOST` 36.** Six machines every 3 real minutes (every 4.5 s holding
  T) means roughly six waves can march at once. Only the ones within 450 m
  show; the distant ones still simulate and can leave scrap.
- `preload_wildlife` preloads each creature's whole `Gltf` too: the machines'
  texture is an external KTX2 shared by three files, and a material's
  dependency state does not wait for it.

### 9.4 Perimeter guns

"The beam is the only eye the gun has" (`turrets.rs:8-10`): a gun sees only what
its laser scan touches.

```mermaid
flowchart LR
    MT["mark_trespassers: Trespasser on whoever crosses, cleared on Respawn or leaving via the hole"] --> AT["aim_turrets: sweep +-60 deg, swept-arc touches, 450 m"]
    AT --> FT["fire_turrets: spin 1 s, within 3 deg, 0.6 s bursts, 0.35 s pause"]
    FT --> HIT{"hit after 0.3 s creature or 0.5 s stalker, plus flight"}
    HIT -- "stalker or Arthur" --> RS["Died { who, Cause::Gun, feet }"]
    HIT -- "creature" --> DW["Downed: 0.6 s fall, 8 s down, 2.5 s fade, reborn at 45 s"]
    FT --> GS["GunSound"]
    FT --> TR["tracers from a pool of 64"]
```

- 12 guns stand on the Perimeter wall (`OnWall`, hidden with their chunk).
- A `Target` carries `who: Option<Who>`: `Some` for the stalker and for Arthur
  (`companion_target`, any `Mortal` on foot in the Zone, lower when crawling or
  prone), `None` for a creature, which a hit only `Downed`s. A hit on someone
  writes `Died { who, cause: Cause::Gun, at: feet }` (`shot_dead`) after `STALKER_HITS` 0.5 s of fire.
- `touches` tests the whole arc the beam swept this frame, so a fast sweep can't
  skip over a target between frames.
- In the ground fog (`ground_fog::in_ground_fog`, from the fog tendency and the
  ground's height, mirroring `sample_fog`'s inputs on the CPU) a touched body is
  seen on 60% of the passes (`Turret::sees`): one `lattice_hash` roll per pass,
  the misses kept in `Turret::unseen` until `forget_missed` sees the beam leave
  them, so a slow pass does not reroll every frame.
- The beam's `LaserMaterial` (`turrets/beam.rs`) widens a sub-pixel beam to
  1.5 px in its vertex stage and fades it by the same factor in its fragment
  stage, instead of turning on TAA or SMAA for the whole view.

### 9.5 Townsfolk and helicopters

- **Townsfolk** (`world/townsfolk.rs`): 15 walkers in New Harmont on `gt_npc`.
  Each is a `Pedestrian` (the town's facts: its `Layout` of route, crossings and
  door, its pace, seed and pauses) with a `WalkRoute` (`WhenBlocked::WaitOn`), an
  `Npc` (`ignores` the pedestrian tag, `way_height` 3 m, `stop_gap` 0.7 m so the
  stop stays 1.2 m from a centre, `stuck_s: f32::MAX` so intermittent blockage
  never ends the route) and a `Body`. The crate waits for what stands
  in the corridor ahead (a person beside the sidewalk no longer stops them).
  `mirror_bodies` gives every `Describe` and the stalker a `Body`;
  `hold_at_kerbs` holds a walker at the ring street's kerb while a vehicle is
  within 90 m (`WalkRoute::hold`); `note_points` reads `PointReached` and rolls
  the corner pauses and the door (`pause`, 30-90 s `Inside`, hidden by
  `show_townsfolk`); `move_townsfolk` is the motor. A pause stands from the frame
  it is rolled, so the step `gt_npc` took past the corner is not taken. Far
  walkers share one painted material; `follow_near_animators` animates only the
  near ones. `world/townsfolk_trace.rs` pins all of it to 5 cm and 2 frames.
- **Helicopters** (`world/helicopters.rs`): `Landed -> SpinUp (8 s) -> Climb ->
  Cruise -> Descend -> SpinDown -> Landed (120 s)`, two of them staggered by 20
  and 110 s, with a look-ahead altitude so they clear the ridges. Each keeps
  its own cruise altitude and destination (`dest`, the pad unless sent).
- **Rescue helicopter** (`world/rescue.rs`): the same flight model built
  `Helicopter::on_call` (no survey route, it waits on its pad forever) and sent
  with `fly_to(dest)`: a destination off its pad ends the `Descend` in `Hover`
  instead of `SpinDown`, and `fly_to` from `Hover` climbs again (never down:
  `Climb` keeps a hover that is already higher). `offer_rescue` (Update, after
  `survey_around_stalker`) rebuilds `RescueMenu` every frame from the stalker
  (on foot or at a `Recoverable` car's wheel, near the pad, `Has<Trespasser>`)
  and the `Recoverable` things in the Zone, and starts a `Mission` on 1-9 or
  H: H at the wheel starts a crewed car mission (`Mission::crewed`). `run_rescue` runs between
  `fly_helicopters` and `spin_rotors`, so the load and the cable follow the
  helicopter's pose of the same frame: `Outbound -> Lowering -> Lifting ->
  Carrying -> SettingDown -> Reeling -> Returning` for a car, `Outbound ->
  Lowering -> Lifting -> Returning` for the stalker. At the lift it inserts
  `Slung`, which `move_player`, `issue_move_order`, `interact_vehicle`,
  `drive_vehicle` and the guns' stalker query filter out, so nothing else
  writes the load's transform; it is removed at the set-down. A `Respawn`, the
  load being driven before the lift, or the stalker leaving the Zone ends the
  mission and sends it home.
  Until the lift, a mission after the stalker or their car (`follows`) calls
  `Step::follow` every frame: once they are 3 m off the helicopter's `dest`,
  `Helicopter::retarget` moves it there (turning in flight, sliding a hover
  over within 60 m, climbing away from a hover farther off, which resets the
  mission to `Outbound`). `Mission::regroup` swaps a crewed car mission for
  "the stalker, `then` the car" when they step out before the lift, and back
  when they get in again. A crewed car carries its driver (`carry_crew`:
  `Slung` from the lift to the set-down, the driver's transform on the car's);
  after the stalker is aboard, `go_for_the_car` turns the mission into a car
  mission with the stalker as `rider`, kept at the cabin by `carry_rider` and
  let out at `landing_spot` once it lands. Save keeps a driver of a slung car
  beside it at `drop_spot`. The cable is one unit cylinder scaled to the paid
  out length under the hook.

### 9.6 Pitfalls

- `Kind` and the townsfolk `Role` index tables by discriminant (`calls[kind as
  usize]`, `CREATURE_COPY`, `TOWNSFOLK`): keep the enum order and the tables in
  step.
- The human NPCs' idle/walk clip indices 1 and 4 are hard-coded. The dog's
  graph looks up its single clip by name; its preload uses index 0.
- A procedurally posed creature beyond 152 m may keep a stale pose (it is not posed out there),
  which is invisible at that range but shows if the draw distance grows.
- `GunSound` is registered twice (audio and turrets); `add_message` ignores the
  second, so it is harmless.
- A new system that moves the stalker or a vehicle must skip one the rescue
  helicopter holds (`Without<Slung>`), or it fights `run_rescue` over the
  transform; a new kind of thing it may fetch needs `Recoverable` and a
  `Describe` (its menu line is the tooltip's title).

## 10. Audio, UI, the Zone loop and messages

### 10.1 Audio: synthesized at startup, played in `Last`

"Game audio, synthesized once and played through the system's default output"
(`audio/mod.rs:1`); "no audio files, everything is generated"
(`audio/ambience.rs:1`). Cargo enables only Bevy's `wav` decoder
(`Cargo.toml:14`), so the clips are 16-bit mono WAV bytes. The encoder, the noise
(`XorShift64`), the render helpers and the stock voices are `gt_synth`'s;
`audio/mod.rs`'s `encode_wav` wraps `gt_synth::encode_wav` at the game's rate for
the content's clips. One-shots are primed: `gt_synth::primed` puts 512 silent samples (1 024 bytes) before the data so
rodio's converter, set up on rodio's empty queue (always 512 samples at 48 000 Hz, whatever the output's rate), spends them and plays every audible sample at the right
pitch; Roadside primes the nuts (`audio/nuts.rs`: dry, clink, plop, slam), `wing_rustle` (`effects.rs`) and the wind's gusts
(`wind.rs`), the crate primes the rest; loops are never primed. `audio/clip_trace.rs` records every clip's length and hash
and the gust scheduler's events (`tests/fixtures/clip_trace.csv`) and pins them; it was re-recorded once on purpose for the
prime (124 one-shot rows: `bytes` + 1 024 and a new hash; the loops and the 589 gust events byte-identical).

```mermaid
flowchart TD
    subgraph STARTUP["Startup"]
        LS["load_sounds: ambience stems (150 s base, 150 s birds, 12 s insects), steps per footing and gait, jump, doors, engine"]
        LC["load_creature_sounds: 26 clips"]
        LG["load_gun_sounds: gatling, naval"]
        LR["load_rotor_sound, load_blast_sound"]
        LW["load_wind_sounds: 8 puffs, 8 coat slaps, 21 whistles, 8 rustles, 5 creaks"]
        LM["load_menu_sounds: menu_tick, menu_confirm -> MenuSounds"]
    end
    subgraph LAST["Last, after Bevy's audio in PostUpdate"]
        TM["toggle_mute, no state gate"] --> GROUP["InGame only, unordered among themselves"]
        GROUP --> PA["play_actions: steps and landings by footing_under, jump, doors"]
        GROUP --> SE["sync_engine"]
        GROUP --> SS["sync_ambience_stems: birds and insects hushed by zone::senses::quiet at the ear; the insects only in the Zone"]
        GROUP --> PC["play_creature_sounds"]
        GROUP --> PG["play_gun_sounds"]
        GROUP --> SR["sync_rotor_sounds"]
        GROUP --> PB["play_blast_sounds"]
        GROUP --> AV["sync_anomaly_voices, play_discharges, play_whirls, play_tells"]
        GROUP --> WI["clear_outdoor_wind; play_wind_gusts (Running only); mix_wind_cues"]
    end
    LW --> WI
    LM --> MC["Update: gt_settings' play_menu_cue (MenuSoundSystems), gated by AudioMode and Settings"]
    LR --> SR
    LR --> PB
    LS --> PA
    LS --> SE
    LC --> PC
    LG --> PG
    PC --> SINK["Bevy creates SpatialAudioSink next PostUpdate, heard by Ears"]
    PG --> SINK
```

| Path | How |
|---|---|
| Ambience | Three stems (`synth_ambience_stems`): base (drone, moans, pings) and birds, 150 s each at 22,050 Hz from one seeded `XorShift64` in the old layer order (the removed wind's draws are skipped, so each layer is unchanged), 0.5 s edge fades, times `MIX_GAIN` 7.4689 (the gain the old mix's normalization to RMS 0.19 gave, with the wind in it, so every layer keeps its loudness; now RMS 0.13), `tanh` soft clip; insects, a 12 s loop of whole buzz cycles at RMS 0.02 (a soft bed under the base). Each looped from `OnEnter(InGame)` as a `Layer`; `sync_ambience_stems` (`stems.rs`) eases the birds and insects (1 s time constant) to `zone::senses::quiet` at the listener's ear, the insects times `WorldClock::daylight` and `world::zone_depth_gain` (0 at the Perimeter and on its Harmont side, 1 from 40 m inside the Zone: the insects, and so their cicada-like rasp, are silent over the hangar yard and Harmont, while the drone plays everywhere); it runs while paused, as the old loop played on |
| Hangar hum, ready chime | 8 s loop on `OnEnter(Loading)`, two notes on `OnEnter(SplashPhase::Ready)`; both `DespawnOnExit(Loading)` |
| Footsteps | `StepClock::advance` (`audio/mod.rs:179`) counts planar travel: a step every 0.64 m walking, 1.20 running, 0.39 crawling; pitch cycles 0.93/1.06/0.98/1.11; smoothed effort shortens stride up to 10% (matching animation) and lowers pitch up to 12%; over 1.5 m in one frame counts as a teleport and resets. The clips are `gt_synth::footstep(footsteps::surface(footing), tread)`; `surface` maps each `Footing` to its stock `Surface` (`every_footing_has_its_stock_surface`). Each step plays the clip for `footing_under` (`world/footing.rs`): the solid's `Underfoot` tag when the feet are 8 cm or more above the ground, else `Terrain::footing_at`; a landing plays the running clip at 0.86 speed |
| Engine | `sync_engine` (`:269`): speed `0.82 + 0.95 load`, volume `0.30 + 0.45 load`; paused with the game |
| Creatures | `CreatureSound` cues, sorted by (priority, distance), at most 20 voices and 11 of them steps, each alive 2.4 s (`audio/creatures.rs:9-10, 156-172`) |
| Distance law | `audio/falloff.rs`: `Reach` (per sound class, metres) and the pure `gain(distance, reach)` (`gt_sound::gain_with_floor(distance, reach, 1.0)`: inverse distance past a floor of reach/8 and at least 1 m, smoothstep cut over the last 30%), with `distance(ears, at)` from the `Ears` and `engine_scale(reach)` as the `SpatialScale` so rodio only pans. `listener()` (the `Ears`' `SpatialListener`) is `gt_sound::ears(0.85)`, its ear offsets swapped because rodio 0.22 pans toward the far ear; tests pin the direction and the swap |
| Guns | `GunSound` at each burst (the clips are `gt_synth::burst` with `Burst::LIGHT` and `Burst::HEAVY`); heard to 650 m by `falloff::gain(_, Reach::Gun)` (`audio/guns.rs`, `audio/falloff.rs`) |
| Rotors | `sync_rotor_sounds` (`audio/rotors.rs`): one looping spatial voice per `Helicopter` whose `rotor()` is above 0, moved onto it each frame; speed `0.35 + 0.65 r`, volume `r^0.7`; despawned when the rotor rests; paused with the game. The 2 s loop (`gt_synth::rotor_loop`) holds whole blade passes (11/s) and pre-warms its filters, so it repeats without a click |
| Blasts | `play_blast_sounds` (`audio/blasts.rs`) on each `Blast`: a 2.6 s boom (`gt_synth::boom`), `Reach::Blast` (full within 112 m, gone by 900 m) |
| Menu | `load_menu_sounds` (`audio/menu.rs`) hands `gt_synth::menu_tick` (35 ms) and `menu_confirm` (0.22 s) to the crate as `MenuSounds`; `add_menu_sounds` adds `MenuSoundPlugin::on_channel(EFFECTS)`, whose `play_menu_cue` runs in `Update` (not in `Last`), spawns one `MenuCue` on the effects channel (Master and Effects apply; a new cue cuts the old, the last move of a frame wins, nothing plays before the set's first run). The writers of `MenuMoved`: `gt_settings`' dialogs (splash, save, load and pause lists: `Step`, `Hover`, `Confirm`, `Back`; the pointer moving onto a row or an answer button, on `PointerMove`, never on a resting pointer) and settings screen (`Step`, `Tab`, and `Hover` for the pointer on a row, a tab, an arrow or a Reset; the tabs, arrows, Resets and the dialogs' delete button wear `gt_settings::Hoverable` and are lit while `HoverItem` says the pointer is over them), and Roadside's two shims, `ui/inventory.rs`' `choose_thing` (the list on I) and `ui/map_input.rs`' `tick_pen_colour` (the map's swatches; their hover is `make_swatch_hoverable` and `light_swatches`). Each writes only on a real move, never as a menu opens |
| Wind | `audio/wind.rs`: `load_wind_sounds` builds the `PUFFS`, `FLAPS`, `WHISTLES`, `RUSTLES` and `CREAKS` banks (`gt_synth`'s, through `GustBank::default().voices(family)`) once (an RBJ `Biquad`; whistles and creaks retune every 32 samples; rustles are random grains through a band, bunched at a rhythm; each variant normalized to peak 1). There is no steady bed: a looping band of noise sounded like water. `spell(Wind::seconds)` gates which gusts are heard (30-60 s of a 90 s slot in 60% of slots, from `lattice_hash`, eased over 4 s); `heard` = `gust x spell`; the weather's gust is untouched so the plants keep bending. Outdoors in Running, `play_wind_gusts` asks `gt_synth::GustScheduler::advance(heard, dt, exposed)`: a new generator per heard gust (seed from the gust count), each family's countdown drained at `GustBank::rate(family, gust)`, a variant drawn by `Odds { gust, weight }` excluding the last. The coat is exposed on foot or on the open galosh deck. `the_loudest_gust_leaves_the_mix_its_headroom` checks the scheduler's conservative input levels offline at four alignments. `mix_wind_cues` boosts them by 30% and limits their combined peak gain to 0.30. Sounds finish during pause; `clear_outdoor_wind` drops them on death or entering `Indoors`, where `sync_ambience_stems` also fades all three outdoor loops |
| Anomalies | `audio/anomalies.rs`: `load_anomaly_sounds` builds 9 seamless loops (`gt_synth::seamless` pre-runs each closure's filters over the loop, and every tone runs whole cycles) and 5 one-shots once. `sync_anomaly_voices` asks `zone::senses::Senses::around(ear, CULL 25)` and keeps one `AnomalyVoice { source, hum }` per audible pair (`loudness(hum, stir, across, class)`: `Hum::carries` scales each voice's base reach by the anomaly's `SizeClass::sound_reach` over its kind's main voice's base, so 3 m for xs to 25 m for xxl), moving, gaining and pitching it each frame and despawning it when silent or not Running. `play_discharges` (every anomaly cue goes through `cue(.., (across, class), ..)`, the law's `Reach::Within(class reach)` from the anomaly's edge; bolt crack once per index per frame; bald slam via `NutSounds.slam` unless a `NutLanded { on: Bald }` within twice `LARGEST_BALD` (63 m) the same frame, since `fly_nuts` writes both together), `play_whirls` (ghost `stir == Active && was != Active`: gust plus a sparrow `Wings` cue), `play_tells` (`Bubble::bursts(before, now)`, `Added<Torn>`, `DryGrass` stride on a heat patch). **Why voices despawn rather than pause:** it makes pause and cull the same path, testable without an audio device |

**Why `Last`.** Bevy turns an `AudioPlayer` into a sink in `PostUpdate`.
Running after that lets `toggle_mute` reach this frame's new sinks, and lets the
spawners read the new `AudioMode` in the same frame (inferred from the chain at
`audio/mod.rs:54-67`).

**Mute (N)** (`toggle_mute`, `:142`): flips `AudioMode`, mutes live sinks
through the sink API (so their gain is untouched), sets `PlaybackSettings.muted`
on entities without a sink yet, and every later spawn goes through
`AudioMode::settings`. Creature and gun cues are dropped while muted. The menu cue
is not among those spawns: it is held by a `run_if` on the crate's
`MenuSoundSystems` (`audio/menu.rs`), not by a muted `PlaybackSettings`.

**Volumes (`gt_settings`).** Every sound carries its volume where the crate
finds it. `on_channel(playback, EFFECTS)` makes the playback volume a
`BaseVolume` and puts the sound on the declared `effects` channel: the ready
chime, steps and doors, creatures, guns, blasts, nut landings and pouch, and
the anomalies' one-shots (`cue`). `manual(...)` does the same times
the channel's gain now, with `ManualVolume` so the crate leaves the sink to the
game, for the loops the game re-sets every frame: the engine, the rotors and
the anomaly hums on `effects` (`now.gain * gain(EFFECTS)`), the stems and the
wind on `ambience`, which is never declared so the crate plays it at master
(the stems write `layer.gain * gain(AMBIENCE)`, `mix_wind_cues` the same). A
`Volumes` system parameter reads `gt_settings::Settings`, 1.0 without it (the
tests, and any build without the plugin). `report_unvolumed_sounds`, last in
the `Last` chain after every spawner, logs an ERROR for an `AudioPlayer` with
neither marker: it would play at full volume whatever the player chose, and a
walk fails on a logged ERROR. `assert_volumed` pins the same rule in the
spawning tests. The crate never writes `muted`: N stays the game's own.

**Why steps follow distance.** A key held against a wall would otherwise tap
forever; a respawn would play a burst. The test name says it:
`steps_follow_distance_instead_of_keys_and_do_not_play_on_teleport`
(`audio/mod.rs:335`).

**Why audio reads support when a step lands.** The movement effort query
checks the present supporting surface before steering; audio uses the same
stalker-support filter and samples the accepted end pose only when a step
lands. The collider scan is skipped on terrain-level feet;
`Terrain::footing_at` mirrors the terrain shader's layer order (water, road
mask, paving, steep rock, wetness, exposed earth) on the CPU, so what is heard
matches what is drawn. The 24 clips are synthesized once with the rest of the
sounds.

**Why the voice limits.** Fight cues must survive a herd's footsteps: steps
sort last and have their own budget (test
`a_busy_encounter_keeps_fight_cues_and_discards_muted_events`,
`audio/creatures.rs:208`).

**Open tension.** Re-synthesizing every launch costs 382-456 ms of the first
frame; the precalculate-once inventory lists it as not baked yet.

### 10.2 The HUD, tooltip, map and locator

`UiPlugin` (`ui/mod.rs:80-120`):

| System | Schedule, gate | Writes |
|---|---|---|
| `spawn_hud`, `spawn_locator`, `dress_map` | OnEnter(InGame) | HUD nodes, the ring mesh, the game's layers on `gt_map`'s full map |
| `toggle_map` -> `update_map` -> `fly_map_birds` | Update, Running | Map open state, marker and birds |
| `update_hud_stats`, `update_hud_weather` | Update, Running | Zone counters, clock and weather line |
| `update_fps`, `update_hud_position` | Update, InGame (also paused) | Upper-right FPS and X/Y/Z |
| `update_vehicle_prompt`, `hide_hint_under_map`, `update_rescue_panel`, `update_artifact_readout`, `update_free_camera_banner`, `show_saved_notice`, `show_taken_notice`, `layout_bottom_hud`, `update_tooltip`, `update_locator` | PostUpdate, InGame | Prompts, readouts, the controls hint's visibility, tooltip panel, ring vertices |
| `gt_hud::KeepClearPlugin`'s `keep_floating_clear` (in `KeepClearSystems`, held while the map is open) | PostUpdate, InGame, UI PostLayout after text shaping and visibility propagation, before clipping | Tooltip (`Floating`) panel and text global UI transforms and inherited visibility, off the `KeepClear` HUD text |
| `spawn_pause_menu`, `spawn_confirmation` | OnEnter(`PausePage`), gone with `DespawnOnExit` | The pause list or the quit question |
| `DialogSystems::{Keys, Input, Draw}` -> `act_on_pause` | Update, Paused (the keys only with no covering layer: `gt_hud::keys_on_world`; the dialog with the highest `z` has the keys and the pointer, the save list's 20 over the pause list's 16) | The crate lights and picks the row; `act_on_pause` (between `Input` and `Draw`) says what a `DialogChosen` does: `PauseItem::Settings` sends `gt_settings::OpenSettings` (`ui/settings.rs`) between Load and Quit; `PauseLit` keeps the list's row across the quit question and resets on leaving the pause |
| `gt_settings`' dialog panel hiding (`DialogPanel`, `PostUpdate`) | PostUpdate, before `VisibilitySystems::VisibilityPropagate` | Hides a dialog's panel (heading, hint and buttons) while `gt_settings::SettingsOpen` is up, keeping the root's dim, for the pause list and the save menu (`MenuRoot`), whether it is over the start screen or the pause; each comes back as it was, the row still lit. In `PostUpdate` because `gt_settings` inserts and removes `SettingsOpen` with `Commands` in `Update`: a reader in `Update` sees the screen a frame late, and the list would show around the freshly drawn panel for that frame |

Every displayed string lives in `ui/text.rs`: "Kept in one place so they can
move into a localization table later" (`ui/text.rs:3-4`).

**The tooltip** (`ui/tooltip.rs:71`), every 0.08 s while Running and no camera
drag is held:

```mermaid
flowchart TD
    R["viewport_to_world ray"] --> G["cast_to_ground: reach = hit + 0.5 m"]
    G --> T["nearest Describe sphere before reach"]
    G --> S["structure_on_ray: site and town cylinders, checkpoints, hall box"]
    T --> P{"described thing?"}
    P -- "yes" --> X["describe: kind and entry from text.rs"]
    P -- "no" --> Q{"structure?"}
    Q -- "yes" --> X
    Q -- "no" --> W["place_at ground: hall, checkpoint, site, water, yard, town, landform"]
    W --> X
    X --> E{"Explored at that point?"}
    E -- "yes" --> F["title and description"]
    E -- "no" --> U["Unexplored kind and a generic line"]
```

"A described thing first (even inside a building's outline), then the nearest
building or site, then named ground" (`tooltip.rs:148-149`). "Places outside
the surveyed land show only what kind of place they are" (`:3`). The chosen
place is then passed through `tooltip_wanted`: the hall's own balloon hides
while the stalker stands inside its footprint (`places::inside_hall`; the
table `HIDDEN_WHILE_INSIDE`, today the hangar alone), while things inside it
(exhibits, the locker, the car) keep theirs and another building's is never
hidden.
The open map
is not the world: `tooltip_steps_aside` hides the panel while the map is open
and the pointer lies on its frame (`map::pointer_over_frame` over the frame's
laid-out `ComputedNode` size and `UiGlobalTransform` centre, so the frame the
map opens is right and no stale `RelativeCursorPosition` is read; it is the
previous frame's layout, because UI layout runs after `VisibilityPropagate` and
the panel must hide before it: a resize with the map open tests one old
rectangle for one frame). Off the
frame, on the dark bands round it, the world is described as before; a pin's
note and the map's hint line are the map's own writing and are untouched.
The bottom-centre HUD is one absolute `BottomHud` flex column
(`ColumnReverse`) containing four relative `BottomHudBox` text nodes, from
bottom to top: vehicle prompt, rescue panel, Saved, Taken. The notice systems
retain their independent timers and text; `layout_bottom_hud` follows the
four text/timer systems and runs before both visibility propagation and UI
preparation. Empty prompts and hidden notices use `Display::None`: the box
and its margin disappear from layout. The column's bottom is
max(14% of the window height, 136 px); the six-line 16 px controls hint
with a 12 px bottom margin tops out at 127.2 px when unwrapped, so it
stays clear at the reference sizes. At 640×360 logical pixels (200% scaling
at 720p), the wrapped hint can overlap the rescue menu or notices despite
the tooltip hiding; responsive hint reservation is tracked in `todo-new.md`. Responsive top margins on the lower boxes preserve the
one-entry composition, with at least 8 px between boxes. At 720p the
reference bottom offsets (all boxes showing) are 136, 170.4, 244.8 and
280.8 px; the first two rise 35.2 and 33.6 px from the old positions to
clear the hint. At 1080p the offsets remain 151.2, 205.2, 367.2 and
421.2 px. Only the all-four-visible reference composition preserves the
old positions (subject to hint clearance); a hidden box collapses the space
above it downwards, and a lone box sits at the column bottom. Extra lines,
including width-wrapped text, grow the flex layout rather than colliding
with a fixed slot. The regression tests use real Bevy UI layout and text
measurement (not offset arithmetic) for the nine-entry menu and four-line
Taken notice, window bounds, one-entry reference positions, lone rescue and
Saved boxes and hidden-box collapse at 720p and 1080p, plus automatic text
wrapping in narrow notice boxes.
With the map closed, `gt_hud`'s `KeepClearPlugin` (`gap` 8 logical pixels; the tooltip is its `Floating`
panel, the bottom HUD boxes and the controls hint its `KeepClear` text) clamps the balloon's
current physical-pixel bounds to the window and tests the shaped glyph
bounds (including shadows) of each visible bottom HUD box and the controls
hint. If it overlaps, the nearest clear placement is chosen deterministically,
preferring an 8 logical-pixel gap, including beside or between boxes. If no
placement fits, the panel and its three text children are hidden for that
frame through inherited visibility; the picker's desired visibility stays
unchanged and propagation retries the next frame. The correction runs in
PostLayout after Bevy's text system and before clipping, using this frame's
Layout and VisibilityPropagate results. It translates the panel and its
children together, leaving the Node's pointer position unchanged; Bevy
recomputes the uncorrected global transforms each frame, so placement does
not oscillate at rest. This correction prevents only tooltip occlusion; it
does not resolve overlaps among the HUD texts themselves. The map's pointer
and hint-line behaviour is unchanged.

**The map** (M, `ui/map.rs`): a UI overlay over the baked world sheet
(`textures/ui/roadside_map_world.png`: 1440 px square, the painted
`doc/Roadside_map.jpg` carried at `PAINTED_AT` and the rest drawn from the
terrain dump by `tools/bake_world_map.py`) with a
108 x 108 fog image, one texel per 32 m survey cell, "redrawn only when the map
opens or the survey grows"; opaque because "the UI blends in linear light" and
any transparency shows the paper. Opening it does not pause the game. The map is
`gt_map`'s full map, configured by `map_plugin` (`ui/map.rs`): everything lies on
one sheet node in the crate's clipping `FullMapFrame`; its `FullMapView` is the
zoom (`ZOOM_MIN` 0.53, the whole world, to 4; 1 is the painted map filling the
frame) and the centre as a share of the sheet, which the crate turns into the
sheet's size and offset, so zoom keeps the fog, pencil loops, birds and pins
aligned. The game dresses the crate's nodes (`dress_map`: `FullMapChrome`,
`SheetLayer`, `MapAnchor`). The crate's slide, in `Update` inside
`ui::MapArrows` right after the M toggle and the crate's open or close, is where
the arrows become the map's: with the map open and no note being typed
(`hold_slide`) it slides the view half the visible sheet a second (three times
that with Shift, clamped to the sheet's edges, the frame's delta capped at
0.1 s), writing the view only when it moves. It takes no key -- nothing else reads an
arrow's `just_pressed` while the map is open in `Running` -- so the map never
touches `ButtonInput`. A left drag on the sheet no longer slides it; it draws
with the pen (`gt_map`'s `marks`, below). The camera's roam stands down behind the open map
(`gt_map::map_closed`, `OrbitCameraPan`'s run condition) and is ordered after the
same `MapArrows`, so the same held arrow never does both, and the toggle, the
slide and the roam agree on the open state in every frame. The player's pins,
notes and pen are `gt_map`'s (`MapPlugin::marks`, `MarkSettings` from
`map_plugin`); the crate's `follow_marks` (drags and the stroke in flight, on the
view as the pointer last saw it), its wheel zoom and its `press_marks` run in that
order in `MapSystems::Input` in `PreUpdate`, after `InputSystems` and after
`UiSystems::Focus` (where `bevy_ui` writes this frame's `RelativeCursorPosition`,
which the map reads the pointer through; the focus system itself only depends on
`InputSystems`, so the order is acyclic). The crate reads the presses and the
wheel and clears none. With the pointer over the open map the map takes them, and
`map_input::hide_map_press`, after `MapSystems::Input`, hides them from the game's
inputs; `capture_note_keys`, chained right after it, takes every key while a pin's
note is open, including the keys of the frame the click opened it, and calls
`MapDraft::edit` (with `NoteKey`s) only when a press arrives, so an idle open
note marks nothing changed and the pins are not rebuilt every frame. A note being
typed holds the pointer as it holds the keys: a left press neither starts a stroke
nor takes a pin until the note is kept or dropped, and a drag or stroke already in
flight is dropped where the click opens the note. A drag or pen held still writes
nothing. The player's pins are `MapPins` (`gt_map::Pins`, saved as `mark` lines
by `save/progress.rs` through `to_lines("mark")`). The player's pen is `MapPen`
with `MapStrokes` (`gt_map::Strokes`, saved as `stroke` lines): a left press on
the sheet (not on a pin or a swatch) starts a stroke - only while the button is
still down in that frame, so a press and release delivered together start
nothing - in the colour of one of five Okabe-Ito swatches at the frame's
bottom-left or keys 1–5 (`MapPen`, default orange, kept across the map's open and
close and not saved); `capture_note_keys` consumes digits 1–9 while the map is
open, selecting colours (`MapPen::choose`) only for 1–5 and only outside a draft
(otherwise all digits type into the note), and tracks the physical digit releases
in `KeyboardInput` so repeats remain consumed after map closure until release.
Rolls and rescue commands never see a captured hold. The pen adds a point only
after 4 screen pixels of movement, simplifies the release to 1.5 screen pixels
(Ramer-Douglas-Peucker in world metres), caps at 64 strokes, 256 points a stroke
and 4096 in all, and draws the strokes as rounded bars in the crate's
`MapInkLayer` of the sheet (between the fog and the birds), positioned by sheet
share so the slide and the zoom move them with it, rebuilt only when a stroke,
the zoom or the frame's size changes (`draw_strokes`). Every end of a stroke --
the release, the map closing, a note opening, the pointer leaving the sheet or
the window, the window losing focus (`CursorLeft`/`WindowFocused`: Bevy sends no
release for a button let go outside), a rub-out, a cap, the pause menu, the death
splash and a cut scene -- ends it in the crate (the last three through
`map_input::end_pen_stroke`, which writes `gt_map::end_pen_stroke` out because a
game cannot name that system), and a held button never resumes one. The player's
notes wrap within the inner frame width minus two 4 px margins (minimum one em).
They are placed right of the pin, left if needed, or clamped in both axes; an
over-tall note is top-aligned and clipped. Before UI layout in PostUpdate, the
crate's `place_notes` uses the previous measurements to update each existing
copy's persistent `UiTransform` (placement plus immutable keyline offset) only
when different. Layout itself uses that transform, so idle placement marks nothing
changed. Panning repositions the labels; a resize lags by one layout frame, with
rewrap placement settling after measurement. Off-frame notes are hidden. They are
lifted one global UI layer above the map overlay, so the palette's swatches at the
frame's bottom-left can never hide them; the swatches stay clickable (a left press
on one is taken before a pin or the pen) and are only crossed by the note's glyphs
and keyline. A right click within 8 screen pixels of a stroke rubs it out (a pin
under the pointer wins), and Backspace (`MarkSettings::undo`) undoes the last
stroke while the map is open and no note is
open. Each painted Zone site (icon and name) wears a smoke `MapSiteCover`
node, sized from the baked `SITE_COVERS` rectangles
(`tools/bake_site_covers.py` -> `world/site_covers.rs`; two rows where one box
would cut a neighbouring label, as for the Golden Sphere, the Marsh and the
Railway, whose upper and lower words are split so the Ridge's contour band
beside the upper one stays clear), until `SitesFound` lists the site
(`places::find_sites`, `cover_sites`); it is saved as the `sites` line. Only
the sites' own icons and names are covered: the base map's own marks stay
painted from the first frame (user ruling 2026-12-05), so the script also holds
the "Meat Grinder" label and the lightning triangle at the quarry rim, the
"THE QUARRY" lettering and the Ridge's peaks and foothills in `AUTHORED_MARKS`,
fails to bake
a cover over any of their ink (it prints each box's ink, each cover's hidden
count and its distance to the nearest stroke), and writes the same rectangles
into `site_covers.rs` for the test-only guard
`no_site_cover_hides_an_authored_base_map_mark` (`world/sites.rs`). Each painted
site's name and icon is measured too (`LETTERING`, and `SITE_LETTERING` in the
generated file): a cover must hide every dark lettering pixel of it
(`every_painted_site_label_lies_inside_its_cover`), which is how the Marsh's
trimmed cover leaking the end of "Swamp" was caught -- the site now holds two
tight boxes beside the wide one, over the "mp" (892-917, 517-534) and over the
"p"'s descender (907-911, 533-539), because one box covering both would come
within 2 px of the foothill hachure at x 919-942, y 528-536. The covers are
square-cornered: a 6 px corner is a dozen map pixels and would uncover the
letters at a tight box's corners. The Ridge's drawing is not
measured by eye: the script takes the jpg's ink (grey below 200 -- the faint
strokes go down to 190 -- with the red route left out), dilates it 1 px, labels
the 8-connected components and keeps **everything inside the drawing's region
as art by default**, dropping only the sheet's own printing (the one border,
road, swamp-outline and crater network longer than 300 px, plus the railway as
its own long thin line -- a hachure near a bold line is its own short, thick
component at one pixel) by those rules, cutting the printed matter out by
position -- the Marsh's label area and icon, the marsh's reed symbols above
that label, the compass, the legend, the crater rings and THE QUARRY's
lettering -- and cutting each painted site's label by its own ink components
-- its glyphs with their one-pixel anti-aliased rim, 1,503 pixels subtracted
from the region's ink and so not among the 11,416 art pixels; it fails when a rectangle
leaves art outside it (printing the
uncovered count and nearest box), when a cover hides any of it, and when a
cover comes within 4 px of it. No mountain ink coincides with a glyph: inside the
Ridge region and outside the print exclusions exactly three pixels lie on a
glyph's rim beyond a box (the "p" of "Swamp" at x 917), `LETTERING_RIM_PIXELS`
pins them, and any other label ink beyond a box there -- a stroke that joined a glyph, or a moved label -- stops the bake -- so
the lettering-wins box and the 10-pixel loss cap are gone, and the Ridge's
contour band beside the Railway's upper word counts as art. A mark holds
several rectangles where
its art runs past a cover's ground: the peaks' and foothills' drawing reaches
the drawing's last stroke at y 698 and west to x 730 along the swamp's bold
line, so it is eight boxes
tiling that ground
round the Railway's two covers, the Marsh's three and the compass rose, and
`the_cover_probes_a_review_showed_are_caught` pins the ten covers the reviews
showed earlier guards miss (the old Railway cover 858-977 by 340-386 among
them) while
`every_ridge_rectangle_reaches_the_edge_it_protects` pins each rectangle's four
edges, so narrowing any single box fails. That protected ground also holds some
swamp reeds and railway-side drawing the contract's wording does not name: they
are protected conservatively and no cover is forced to move for them.

**The locator ring** (`ui/locator.rs`) is a world-space mesh, not a UI node: 96
segments laid every frame on the rendered ground, read from a `MeshPatch` of the
2 m vertices under the ring (`Ground`, `locator.rs:157`; point by point through
`mesh_height_at` for a far zoom's ring over 4096 vertices), each segment raised
by one `water_depth_at` at its middle. Every vertex through `mesh_height_at`
cost 0.6 ms a frame, the patch 0.09 ms. Never under 34
px across, with a depth bias that puts it over the road and stones but behind
the stalker (`locator.rs:1-4, 32-34`). It pulses once the stalker stands still.

### 10.3 The Zone: anomalies, nuts and Chapter 1

`ZonePlugin` (`zone/mod.rs`) spawns, on entry under a `ZoneRoot`, every anomaly in `anomalies::placements` (a
fixed table: nine on open ground, the Garage's three, the bald past the
27th marker, then Chapter 4's 27 `ROWS` and the crater seal's bald (section
10.3a), then the scatter's 46 rows, indices 41-86, chosen offline by the
`bake_scatter` test from rules of where each kind forms, and the maze's 66
wall rows, indices 87-152, laid by MazeLab and appended by the same bake
(`maze.rs`; their dead-grove plugs are dressing rows), and the saturation wave's 620 rows, indices 153-772 (`saturation.rs`: four sizes of merry ghost, shimmers 0.5-2.5 times, bolt pairs, jellies, heat patches and balds over the whole Zone; `Anomaly::variety` carries a row's size to its tell, whirl or drift and sounds): `scatter.rs`, and
**Anomalies** in `doc/world-reference.md`), the derelict excavator (`chapter_four::spawn_excavator`) and the marked
road's 27 poles (`markers.rs`), and after the anomalies the 81 baked artifacts
(`artifacts::spawn_artifacts`, below). It then runs one
chain in `Running`, ending in `collect_on_foot`:

```mermaid
flowchart LR
    RD["restore_discoveries<br/>(save's found list -> Found)"] --> DR["dress_anomalies<br/>(Added&lt;Anomaly&gt;: code-built tell)"]
    DR --> CY["cycle_anomalies<br/>(grinder rest, ghost, bolts)"]
    CY --> DS["drift_shimmers"] --> TR["trigger_anomalies<br/>effect(kind, phase, victim)"]
    TR --> SH["stop_hearts<br/>(HeartFailure timer -> Died)"]
    SH --> TN["throw_nut (G)"] --> FN["fly_nuts<br/>(a nut landing in any kind inserts Found)"]
    FN --> FK["find_killer<br/>(the stalker's Died -> Found)"] --> FP["find_passage<br/>(the path travelled -> Found)"] --> RF["record_found<br/>(Discoveries)"] --> PF["pencil_found<br/>(ui/map.rs: rough marks)"]
```

`find_killer`, `find_passage` and `record_found` are one `record_finds()`
chain, so a death or a passage is on the list the frame it happens. `throw_carried` and `find_by_landing` (the J
throw, U, R) come later in the chain: their `Found` is recorded the next frame.

Why it is built this way:

- **One pure rule.** What an anomaly does is `effect(kind, radius, Phase,
  Victim)` returning `None`, `Kill`, `Touch` or `Scorch`, so each kind's
  behaviour is a unit test with no world (`anomalies.rs` tests). The systems only
  gather the victims (the stalker on foot; aboard the galosh, the galosh, not
  living; Arthur, a `Mortal` companion) and act on the result.
- **Found is a component.** Only the stalker's own acts insert it: a nut
  landing in it (any kind, not only the ones that react), a thing they threw
  or laid coming down in it (`Landed`, `find_by_landing`), their death in it
  (`find_killer`, which matches `Cause::Anomaly` only: a cobweb's heart failure
  finds nothing, the stalker dies elsewhere) or their passage through it
  (`find_passage`: the stalker's own place on foot, or the hull of the vehicle
  they drive while it is under way, including the final braking step. After
  movement, `AnomalyField::swept` checks the segment from last frame's place.
  It tests the closest approach to each circular footprint and capsule lobe
  and also samples shaped footprints every quarter of their inner radius.
  The cobweb is left out, `passage_finds`, and a step over
  `PASSAGE_JUMP` 12 m, a respawn or load, or a change of ride joins no
  segment); not the obvious kinds at the start, nor any other body's death
  or passage. `record_finds` runs
  `find_killer` and `find_passage` before `record_found`, so a death is on
  the list the frame it happens and a Chapter 4 retry keeps it. `record_found` reacts
  to `Added<Found>` once: the save's `Discoveries`. No stakes and no hover
  text: the stalker's own nuts and the map's pencil marks (`ui/map.rs`) are
  all he has. Click orders do not steer round found anomalies either (the
  user's ruling, 2026-12-01: he steers by memory and his pencilled map);
  `orders::Routing` plans round solids, deep water and grades only.
- **Tells are code-built** (`tells.rs`): meshes and materials made once per
  anomaly, animated by small systems (flames at night, fluff on `Wind`,
  cobweb threads near the stalker, the shadow from the `Sun` transform, the
  heat and grinder `Haze` in `waver_haze`). Nothing is drawn on the ground:
  each tell is the phenomenon itself. The `Haze` is refracting air
  (`specular_transmission` 1, roughness 0 so Bevy takes the single-fetch
  path, reflectance 0 so it never glints); on a `GpuTier` Modest card it is a
  faint alpha veil instead, so no screen copy is made for it.
- **One in three pale anomalies keeps a tell** (`tells::shows_tell`): a
  per-row filter in `dress_anomalies` and `weathered::dress_weathered` (and
  nowhere else: physics, `Footprint` and sounds do not read the tell's
  children, save a hidden cobweb's bare `Thread` transforms that
  `tear_threads` and the crackle need). `row_hash` of the index, rows 0-40
  exempt; counts pinned by `a_third_of_the_four_pale_kinds_keep_their_tell`.
- **An interaction reveals the limits** (`reveal.rs`): the sites that insert
  `Found` for the stalker's own act (`nuts::fly_nuts`, `thrown::{throw_carried,
  find_by_landing}`, `anomalies::find_killer`) insert `Reveal` with it, and
  `reveal_entered` traces a footprint crossed by the same height-aware
  swept path used for map discovery, from the stalker on foot or the
  driven hull, including a final braking step. It checks the previous
  overlap and the start against the current footprint so a drifting
  shimmer sweeping a stationary or retreating stalker starts nothing. It removes every `Reveal` on `LoadSave`, `Respawn`
  and `SaveRestored`. The plugin chains entry/clearing, ageing and drawing
  in PostUpdate after `TransformSystems::Propagate`: all Update producers
  and reset writers (including the save menu and death splash) have run, as
  has `restore_progress` (before propagation), so the reset frame's trace
  cannot reach Last's gizmo preparation. The next eligible sample after a
  load or respawn request is a baseline, not a step; `SaveRestored` takes
  the baseline at the actual restored position. `age_reveals` runs its clock
  (6 s hold, 2 s fade, only while `Running` and out of a cut scene) and
  `draw_reveals` traces
  `footprint_outline` as a `RevealGizmos` linestrip. Nothing reads it but the
  drawing.
- **A reset drops what the old game left moving** (`nuts/pouch.rs`,
  `clear_probes_on_reset`): a load or a respawn takes every nut out of the air
  before `fly_nuts` runs, so nothing the replaced game threw can come down in
  an anomaly once the stalker is home; a load also clears the resting ones
  (`SaveRestored`), while a death keeps them as the stalker's line in.
- **K highlights every anomaly** (`highlight.rs`), a testing aid like V's shroud:
  gizmo outlines at the near plane through `footprint_outline` (the one
  helper every footprint shape goes through) and projected UI names.
- **Artifacts are a baked table** (`artifacts.rs`, design 9). Where each lies
  is chosen offline by the ignored `bake_artifacts` test (`artifact_bake.rs`:
  each anomaly's `brood` picked by tier, a spot in the nest band
  `footprint_edge` +0.2..+0.7 m, outside on legal ground clear of the colliders dump)
  and appended to `artifacts/rows.rs`; a row is the save's ID, so the table
  only grows (digest test). Rows 168 on (`ArtifactRow::sited`) lie by the
  Zone's sites, buildings, wrecks and stashes (`sited`/`lie_by`: nearest legal
  spot on rings round each place, 8 m apart, with standing room); the first
  bake only appended them. The brood, tiers and band are `cfg(test)`: the
  game reads only the rows ("precalculate once"). Each artifact is a parent
  with `Collectible`, `ZoneArtifact { kind, body }` and `Describe`, over its
  medium model (the showcase's preloaded handle) and an additive emissive
  halo; `stream_artifact_scan` swaps in the nearest scanned kind's 4K scan
  through `GpuScans` as the showcase does.
- **Collectibles hide, never despawn** (`collect.rs`). `collect_on_foot`
  selects an unclaimed `Collectible` within 1 m of the standing, stationary
  stalker on foot (not `Driving`, `Dying` or `Slung`). The independent
  `PickupState` clock is interrupted by movement or action takeover. At
  0.4 s it revalidates range and capacity before committing once into
  `Claimed` and writing `Collected`;
  `hide_claimed` and `count_artifacts` run on `Claimed` changes in any
  `InGame` phase, so a save loaded in place (`restore_progress` sets
  `Claimed`) shows again what was taken after it, and the HUD count can't
  drift from the save. Pickup needs no key: F keeps the vehicle, carrier and
  full-empty uses. The save keeps `claimed <hoard> <id>...` lines; stash loot
  (design 8) adds a `Hoard`.
- **Carrying is a second set beside the claims** (`zone/inventory.rs`).
  `Claimed` is what was taken from the world; `Inventory` is what is still in
  the stalker's hands (4 small slots, 1 big, derived from the thing:
  `Weight::of`). `collect_on_foot` asks `Inventory::check(item, helped)`
  at selection and again through `Inventory::take` at contact: refused
  things stay lying and unclaimed, and
  `PickupRefused` is written once per thing (a `Local` remembers it until the
  stalker steps away). `helped` is any `Helper` (Kirill and Tender `#[require]`
  it) or `Galosh` within `HELPER_REACH` of the feet, the same helpers Chapter
  1's lift uses, no new system. `drop_on_death` reads `Died` for the stalker
  in any `InGame` phase and lets go of every carried thing through
  `dropped::lay_down`, as U does for one (`DropItem`, sent by
  `ui/inventory.rs`, read by `drop_carried`): `Claimed::release` plus a row in
  the `Dropped` resource. `place_dropped` moves each `Collectible` entity to
  its dropped spot (grounded) or back to its `Home` (the baked transform
  `note_homes` keeps), so a load in place needs no entity bookkeeping; the
  save's `dropped` lines restore `Dropped`. J (`ThrowItem`, `zone/thrown.rs`)
  takes the same `lay_down` path at the aim marker's landing point, with a
  cosmetic `Flight` arc on the entity that `place_dropped` skips. `Grace` holds a just-dropped
  thing out of `collect_on_foot` until the stalker steps out of its reach once;
  a thing a wet or off-map throw sent home is held for `RETURN_SETTLE_SECONDS`
  (`Grace::settle`, ticked by `collect_on_foot`) instead, since it lies at its
  baked spot, not in `Dropped`. R's stone throw reuses `Flight` and `fly_thrown`:
  `carry_props` writes `StoneThrown`, `world/dressing/moved.rs`
  `launch_thrown_stones` flies the drawn placed stone (collider off until
  `solidify_landed_stones`).
  The list (`ui/inventory.rs`) is `InventoryView`, a sub-state of
  `InGame` apart from `InGamePhase` so the game runs on under it;
  `toggle_pause` ignores an Esc while it is open, and
  `hold_arrows_for_inventory` keeps it the arrows. The save's `carried` line
  restores through `FromIterator<Collectible>`, which re-checks the slots.
  The hangar's stash (`zone/locker.rs`) holds a second list, `Stored` (64 at
  most, the `stashed` line); F at the locker moves things between it and
  `Inventory` without touching `Claimed`. The locker stands by the field-notes
  poster (south wall, west of it). What F will do there, `locker::Use::now`
  (one pure rule over `Inventory` and `Stored`), is the HUD's prompt line within
  `REACH` and its tip up to `TIP_RANGE` (`locker::tip`: the band and the
  grounded-and-free check); `update_vehicle_prompt` ranks it below the lift and
  the vehicle prompt and hides it in a cut scene. It shares the screen with a
  table's artifact readout and the hover tooltip (their own slots), as the
  tables stand within 5 m of the locker.
- **Props carried as markers are a third hoard** (`zone/carry.rs`,
  `world/dressing/moved.rs`). A dressing row's index is its `Hoard::Prop`
  id, so the `carried` line, `Weight::of`, the slot and helper rules and the
  HUD's taken and refusal lines needed no new path; the const `dressing::heft`
  table says which rows move and how heavy they are. A prop is never
  in `Claimed`: it is carried (`Inventory`), placed
  (`PlacedProps`, oldest first, capped at 64 so saves stay small, the
  oldest going home) or stashed (`Stored`, the hangar locker), and a row is
  "moved" when it is in any of the three (`is_moved` also consults `Stored`). The baked entity is hidden and its collider lifted while
  moved, not despawned, because tiles stream and a load in place can move a
  prop home again. Placed props are separate entities (`Carryable {
  placed: true }`) under the dressing root, because a carried prop may be
  put down in a tile far from its own. Each mark keeps its entity and any
  flight while its row, position and yaw match. A save restore places the
  saved marks on the ground that frame. `drop_on_death` places carried props on the drop ring instead of
  releasing them, so where they fell is saved.
  The hangar's loose props (`world/base/props.rs::LOOSE_PROPS`) are carryable
  rows too, with ids from `dressing::LOOSE_FIRST` (0xFF00) up: `baked_row(id)`,
  `carryable`, `baked_spot` and `resolve_prop` answer for them, so they ride
  the carried, stashed, placed and dropped paths and the save lines unchanged
  and need no table of their own in the save. A const table, not baked rows,
  because a DressingLab rebake must not renumber what saves hold.
  `dressing::spawn_loose_props` lays them once; a big one's pillars come
  from `loose_pillars` (`row_pillars`), lifted while it is away.
  Row indices are not stable across a DressingLab rebake (unlike the
  append-only stash table), so the save writes each prop's baked spot
  beside its id and `world::resolve_prop` finds the row lying there on
  load (a linear scan only when the id no longer matches); a prop whose
  spot is empty is dropped alone.

`StoryPlugin` (`story/`) plays Chapter 1 over this. `Chapter { stage, since, entered }`
is a resource; `advance_chapter` gathers `Facts` (aboard, positions, a `LiftEmpty` from
`claim_lift`, Kirill arrived, homing, the shimmer clear, seconds in the stage)
and asks the pure `next_stage`. `claim_lift` takes F by the full empty off the
input before `interact_vehicle` so the nearby galosh cannot board the stalker.
The query excludes `ExclusiveAvatarPose`, preserving the current story stage
until a fresh F after physical recovery. The hangar's stash locker,
`zone/locker.rs::use_locker`, takes F the same way only when it is strictly
nearer than the nearest enterable `Seat::distance`.
`enter_stage` acts once per change and keeps
the stage it acted on in `Chapter`, so a restart clears it (the clock skipped
on to the next 10:00 on boarding, `WorldClock::skip_to`, so the run is by day
as in the novel; `Galosh::fly_home` on the return, the `WorldClock` released 5 h 10 min on at the end, and on to
19:30 if the run came home by day, `until_evening`, since the epilogue is
"that evening");
`hold_clock` holds the clock while the run is under way and the stalker
within 60 m of the galosh. The chain runs `.after(fly_galosh)`, the end of
the player chain, so a boarding, exit or respawn that frame is already seen. `cross_shimmer` replaces the nearest shimmer's
`Drift` with a one-way `Drift::crossing` over the road by marker 17, from
where it is, so it never jumps and never crosses again; the stage waits
until `Drift::past(25 m)`. Kirill and Tender (`crew.rs`) are townsfolk rigs
with their own idle/walk graph; `steer_crew` (before `NpcSystems`) gives Kirill the stage's walk, a
`StandOff` from Red in Garage and Carry or a `WalkRoute` round the empty in
Lifting, and `move_crew` steps him on foot (`note_route_end` sets
`Walker::arrived`), and `note_crew_seats` (Update, before it) notes who rides the
deck from the stage alone; in `PostUpdate` `seat_crew` poses them on the deck
and `carry_full_empty` places the empty (floor, between the two, deck, gone).
Both are `Mortal` with a `Stride` and a `death_rig` (a `gt_anim::OverlayRig`), and all three systems
skip a body with `Dying`; `trigger_anomalies` exempts Kirill alone from the
Garage's cobweb (`authored_touch`, `GARAGE_COBWEB` row 10), whose touch is
the story's.
A `Respawn` restarts the chapter unless it is done; the save keeps only
`chapter1 done`, or `chapter1 epilogue` while the `Epilogue` resource exists.
`cue_cutscene` inserts it with the epilogue's reel (in the same `Update` chain,
so the `Last` writers see it) and `close_epilogue` (`story/cutscene.rs`)
removes it on the epilogue's `CutsceneEnded`, whatever the outcome, unless
another showing of the epilogue takes over. Loading an owed save
restores `Chapter::home` (`Done`, not yet entered), so `enter_stage` opens the
epilogue again, but not while the `EntryCurtain` is up, so every card is seen;
until then `take_snapshot` still writes it as owed
(`Chapter::epilogue_ahead`). Its clock release is a no-op, since the restored clock is not
held. The epilogue's saves are not held back (`AutosaveHold`): a game closed
mid-reel would then fall back to a mid-chapter save and restart the chapter.

**Cut scenes.** `enter_stage` writes `StageBegan(stage)` when it acts, so a
restored finished chapter (which sets `entered`) replays none unless its
epilogue is owed. `cue_cutscene` reads
it, gathers a `shots::Cast` through the `Casting` system param (stalker,
galosh, Kirill, the nearest crawling shimmer, the crossing, marker 1, the
bald, the Borscht, all grounded on `Terrain`) and calls the pure
`shots::scene(stage, &cast)`, then `cutscene::play`, which puts the named
shots in `Takes` and sets `CutScene::Playing`; an empty scene plays nothing.
The reel itself is the template's `gt_cutscene`: `send_takes` hands it the
scene (`PlayCutscene`) in the next `PreUpdate`, and in `PostUpdate`
(`CutsceneSystems::Control`, then `Roll`) it eases the camera along the shot,
draws the letterbox and writes `CutsceneEnded`. The game's `Shot` wraps the
reel's with `drain` and `indoors`. For the bald it
also writes `ThrowNut`; for the epilogue it surveys the Borscht, so the fog of
war does not hide it. `CutScene` is a state, not a flag, because three
plugins gate on it: the camera's input sets (`OrbitCameraMouse`,
`OrbitCameraPan`), `aim_focus` and its placement (`OrbitCameraPlace`, with
`aim_view` and `place_ears`) run only while `Off`, so the reel and then `film`
alone write the camera and `ViewFocus` transforms; `UiPlugin` hides and shows `UiRoot` on its
transitions; the story panel hides on entry and `update_story_hud` waits for
`Off`. `swallow_input` runs in `PreUpdate` after `InputSystems` and resets
every pressed key but F12, N, F5 (and all mouse buttons), so the game's
`ButtonInput` readers, `toggle_pause` included, never see them; the
`KeyboardInput` messages themselves stay in their stream, for whatever reads
them raw. Such a reader must also ask `ButtonInput` whether the game still owns
the key: the head lamp's **O** toggles only on a non-repeat key-down message
*and* `ButtonInput::just_pressed` in the same frame, so a press a note or a
scene swallowed, and an OS repeat that re-inserts one into a key the reset
released while it was held, both do nothing. That toggle has two phases so a
press counts only on a frame it is allowed both before and after
`StateTransition`: `player::lamps::capture_head_lamp_press` is a `PreUpdate`
system after `InputSystems` and the `InputCapture` set (`capture_note_keys` and
`swallow_input`) that records the press in a `HeadLampPress` flag, and
`player::lamps::toggle_head_lamp` is an `Update` system before
`interact_vehicle` with no run condition that takes the flag every frame before
anything can return and acts only if the frame still allows it (running, no
note, no scene, no seat). A press on the frame a pause, a death or a scene
begins is recorded and dropped; one on the frame one ends is never recorded.
The capture reads the messages to the end every frame in every phase, so an
unread press cannot wait for a later read. `MapDraft::typing` is asked by name
too, so the note rule stands even if that ordering is ever changed. The
lighting (`light_night_lamps`) stays in the `Update` chain and reads only the
mode; it no longer reads keys. Esc or Enter just
pressed makes `swallow_input` write `SkipCutscene` first. A scene begins a
frame after it is cued (the transition runs after `PreUpdate`), so
`begin_cutscene` takes that frame's input too, or a click there would give an
order the scene never cancels.
`swallow_input`, `film` and `CutsceneSystems::Roll` run only in
`InGamePhase::Running`: a scene holds while paused, and Esc still resumes a
game paused the frame a scene was cued (swallowing it while paused would lock
the pause). `play` uses `set_if_different`, because re-entering `Playing`
would run `OnExit` and drop the new scene, and `end_on_message` leaves the
state alone when the ended scene was replaced or another waits in `Takes`.
`stop_on_respawn` writes `StopCutscene` and `SkipCutscene`, the skip for a
scene handed to the reel that same frame (the reel applies stop, play, then
skip). An open map closes on entry (`close_map`). On exit `end_cutscene`
writes `StopCutscene`, removes `Takes`, restores `post_saturation` and
`exposure`, takes `Indoors` off the camera, and `OrbitCamera::recall` snaps
the follow camera back.

**The Borscht evening.** The epilogue's reel is `evening::shots(cast)`; the
same file holds every person's `Beat`s, the cobweb's threads and the light
curve, all on the reel's clock (`CutscenePlaying::elapsed`: the finished
shots' seconds plus the current shot's age), so a shot and the beat it films change on the
same second (`each_part_of_the_evening_begins_on_a_cut`). `borscht.rs` builds
the set: `raise_evening` reads `StageBegan(Done)` on its own reader and spawns
an `EveningRoot` 60 m under the Borscht with `Propagate(RenderLayers::layer(3))`
(the hall, a black box, bulbs, window spots and panes, the threads, the
people), plus a street root on layer 0 (Red and Guta, a door lamp);
`dress_set` asks `GpuScans` for the hall each frame (`estimate` from its file
size, `want(.., 0.0)`) and adds its scene once resident; `follow_beats` places
and faces everyone (the rigs face +Z), `light_the_set` sets the lamps, the
pane glow and the threads' visibility, `animate_regulars` cross-fades to the
beat's clip (a graph built by clip name from the `Gltf` in
`attach_regular_animator`); `strike_evening` runs `OnExit(CutScene::Playing)`
and `OnExit(AppState::InGame)`. These run in `PostUpdate` after
`CutsceneSystems::Roll` and before the animation systems, so the beats read
this frame's clock. A shot built with `.inside(INDOORS)` makes
`film` skip the terrain clamp and the `ViewFocus`, and insert
`world::Indoors { layer, ev100 }` on the camera; its observers
(`world/indoors.rs`) stash the camera's layers and fogs in `Outdoors`, switch
the layers, set the exposure and clear the fogs in place, and give everything
back on removal. The fogs stay on the camera because the fog pass's
pipelines are specialised to the view's bind group layout: removing
`DistanceFog` mid-scene drew `ground_fog_pipeline` against a layout without
it and failed validation. `light_the_sky` lights only the `SkyCamera`
camera (`world/indoors.rs` takes the marker off and gives it back);
`feed_zone_fog` and `update_distance_fog` filter `Without<Indoors>` (the crate's feed reads `SkyCamera`, off indoors).

The collectible spheres are not the hangar showcase (section 6.8): don't
conflate them. `ZoneRun.artifacts_collected` is still never incremented.

### 10.3a Chapter 4: the last walk

`ExpeditionPlugin` (`story/expedition/`, added by `StoryPlugin`) plays the
novel's last expedition beside Chapter 1, not through it. Its hazards are
anomalies, so they live in `zone/` (`chapter_four.rs`, `crater_seal.rs`); the
story module reads them as data and the zone never imports a `Leg` (`Row`
carries no leg: a leg is a range of route metres).

```mermaid
flowchart TD
    subgraph LEGS["Legs: advance_walk gathers WalkFacts, next_leg decides, enter_leg acts once"]
        W["Waiting<br/>Chapter 1 done, Arthur 1.5 m past the Borscht's door"] -->|"Red within 3 m of the door"| ST["Staging, 23:00<br/>briefing, Expedition::UnderWay"]
        ST -->|"scene over, 1 s in"| BR["Breach, 23:30"]
        BR -->|"past 586 m"| SU["Suburbs, 01:00"]
        SU -->|"past 1250 m"| EM["Embankment, 03:30"]
        EM -->|"past 1500 m"| MA["Marsh, 04:30<br/>dawn card"]
        MA -->|"past 1770 m"| RI["Ridge, 08:00<br/>two panic beats"]
        RI -->|"past 2371 m"| RM["Rim, 11:00<br/>Red within 25 m of the ramp grinder: sacrifice"]
        RM -->|"scene over and Arthur gone"| SP["Sphere<br/>clock released"]
        SP -->|"within 6 m of the pool"| DN["Done<br/>last words, Finished gains 4,<br/>Expedition::Off, then Respawn at 08:00"]
    end
    subgraph FOLLOW["Each Running frame: Arthur follows Red through gt_npc"]
        direction LR
        OA["order_arthur<br/>X: Down 4 s, Z: Wait,<br/>Red within 2 m of a waiting Arthur: a fresh Follow"] --> TR[("Follow<br/>Red's xz and TrailMark<br/>every 0.5 m")]
        RT["mark_red_trail"] --> TR
        TR --> MV["move_arthur<br/>a bolt, else NpcMove: on the trail,<br/>10 m behind, at most 4 m/s"]
        SA["startle_arthur<br/>a beat's spot on the Ridge"] --> MV
        ST2["steer_arthur<br/>hold on Wait, Down or a bolt;<br/>walk = run = pace(gait ahead)"] --> TR
    end
    subgraph LOSS["A death on the walk"]
        direction LR
        D(["Died { who, cause, at }"]) --> DIE["die: Fallen,<br/>InGamePhase::Dead"] --> MO["mourn at 4.5 s<br/>up to 5 s headroom wait, walk_retry"]
        MO -->|"UnderWay and a newest save"| LS(["LoadSave(retry(newest, found, explored))"])
        MO -->|"otherwise"| RS(["Respawn"])
        LS --> AL["apply_load: Respawn, SavedProgress"] --> RP["restore_progress:<br/>Walk starting or finished, clock, Red at the door"] --> SR(["SaveRestored"])
        AL --> RS
        RS --> EO["end_on_restore: Expedition::Off, trail cut;<br/>a bare Respawn: Walk starting"]
        RS --> KA["keep_arthur: a fresh Arthur at the door"]
        SR --> EO
        SR --> KA
    end
    RI -.->|"an unheeded bolt, a sleeper, a linked bolt, the guns"| D
    EO -.->|"the walk starts over"| W
```

**Why a sub-state beside Chapter 1, and why a state.** The design weighed
generalising `Chapter` into one machine over both chapters' stages against a
second machine and took the second: Chapter 1's stage logic, its 12-entry text
arrays and its save flag are tested and stay untouched, and the HUD, the clock
hold and the cut-scene player are reused through small generalisations
(`hud::told`, `hold_clock`'s `Walk::under_way` check, `WalkScene`). `Expedition`
(`Off`/`UnderWay`, `states.rs`) is a state because plugins that know nothing of
the story read it: the death splash, the save and the danger autosave, click
orders, and the vehicle and rescue keys (the comment on the enum says so, "other
plugins read it instead of the story"); a `bool` on `Walk` would make each of
them import `story::expedition`, and the project never models state with a
boolean resource. It begins in `enter_leg(Staging)` and ends in
`enter_leg(Done)` or `end_on_restore`, never by a timer. (Commits `14dc45b`,
`7b1f6fa`.)

**Two groups around `gt_npc`** (`ExpeditionPlugin::build`, all in `Running`).
First, chained: `end_on_restore`, so a load or a respawn clears `UnderWay` and
drops Arthur's follow before the walk reads anything (a load puts Red at the
door, so the walk re-enters `Staging` within a frame; a respawn with no save to
load also sets `Walk::starting()`); `advance_walk` (the pure `next_leg` over
`WalkFacts`: Red's position, Arthur's if he is there, whether Chapter 1 is done,
whether the leg's scene is over); `enter_leg` (once per leg, keyed by
`Walk::entered`, so a restored save never replays a scene: `Walk::finished()`
sets `entered`); `keep_arthur`. Then `arthur::add_arthur`'s two sets,
`ArthurOrders` before `NpcSystems` and `ArthurMotion` after it: `keep_follow`
(a `Follow` only while `Walk::followed`), `order_arthur`, `startle_arthur`,
`steer_arthur` (the hold, the pace of the gait ahead) and `mark_red_trail`
(Red's `TrailMark` from his gait) before the crate steers and records the
crate's trail; `move_arthur` after it, so his motor reads this frame's
`NpcMove` and state. Then `cue_leg_scene` (reads `LegBegan`, written by
`enter_leg` the same frame) and `cue_sacrifice`, after `move_arthur`.
`NpcSystems` itself is held with `Running` and ordered before
`player::PlayerMotion` (`move_player`), so the crate reads Red's
`GlobalTransform` and mark from the frame before his move.
`animate_arthur` and `draw_trail` run in any `InGame` phase, so a pause keeps
his pose and the trail its line; `pose_arthur` writes his local transforms in
`PostUpdate` before `Propagate`, as every rendered child does.

**Legs are gates on route metres.** `route_metres` projects Red onto the track's
segments and takes the nearest within `OFF_TRACK` 40 m; `GATES` lists the metres
a leg opens at (586, 1250, 1500, 1770, 2371). It projects onto segments, not
onto the nearest waypoint, because the track's waypoints lie 15 to 60 m apart,
too coarse for a gate (`each_leg_opens_past_its_route_metres`, which also checks
that Red well off the track opens nothing). The Rim opens at 2371 m, not 2391 m:
the track ends there, and a gate at its last point could never fire.
`scene_over` is `CutScene::Off` and more than `SCENE_START` 1 s into the leg,
because a scene cued on entering starts a frame later. Rim to Sphere needs
`scene_over` and Arthur gone: the first version needed only the scene and
advanced 1 s after Red reached the rim, before the proximity-cued sacrifice
could play (commit `493cbf5`). `hour(leg)` sets the clock by `skip_to` and
`enter_leg` holds it, so the night wears on between legs and stands still within
one; Chapter 1's `hold_clock` stands aside while `Walk::under_way`, since it
released the clock every frame and undid each leg's hold. It asks the `Walk`
resource, not the `Expedition` state: `enter_leg` holds the clock and sets
`UnderWay` in the same frame, the state only turns at the next
`StateTransition`, and an unordered `hold_clock` reading `Off` in between
released the briefing's hold for the whole Staging leg.

**Arthur follows a recorded trail, not a path.** `gt_npc`'s `Follow`
(`keep_follow`: `Follow::new(red, FOLLOW_GAP 10).keep_to_trail().with_max_trail(f32::MAX)`)
exists only while `Walk::followed` (Staging to Rim, while Arthur walks behind
Red), so the Sphere leg, with Arthur gone, grows no trail nobody spends. The
crate records Red's xz every `STEP` 0.5 m with the `TrailMark` beside it —
Red's gait, written by `mark_red_trail` before the crate reads his
`GlobalTransform`, so a point and its mark come from the same frame.
`Trail::walk` moves Arthur along the polyline by at most `pace(gait) * dt`,
never off it, and only while more than `FOLLOW_GAP` 10 m of it lies ahead,
spending the points it passes; the gait is the one Red had at the point he heads
for (`Gait::from_mark` then `follow_gait`), his speed Red's for it capped at
`CATCH_UP` 4 m/s, so a running Red (4.5) draws away and Arthur never catches up
by cheating. No pathfinding is the point: the trail is ground Red's body stood
on, so a line safe for Red is safe for Arthur with no search of his own, and the
player sees exactly what he will walk (`draw_trail`, a gizmo line rebuilt only
when the trail gains or spends a point). `move_arthur` grounds him on
`mesh_height_at` or the top of whatever solid Red climbed (`support_height`).
`Order::Wait` and the cut are the recovery for a hazard that woke or drifted
onto the old trail: both orders hold him (`Follow::hold`, which keeps the trail
growing and his stuck clock stopped), and `order_arthur` inserts a fresh
`Follow` while he waits and Red is within `CUT_REACH` 2 m, so it starts again
from where Red stands. He has no stuck end (`Npc::stuck_s = f32::MAX`) and no
trail limit (`with_max_trail(f32::MAX)`), the design's "no behaviour change".
(`arthur_walks_red_s_trail_in_the_world`, commit `5dfd21b`.)

**Arthur's golden trace.** `src/story/expedition/arthur_trace.rs` (test only)
runs `add_arthur`'s systems around `gt_npc`'s steering over a scripted walk —
every gait, Wait and the cut, Down, and a heeded bolt at the first panic beat —
and records Arthur's place and gait every frame
(`tests/fixtures/arthur_trace.csv`, written by `record_arthur_trace` and read
by `arthur_trace_matches_the_fixture`). The comparison is the design's
allowance: Arthur within 1 cm every frame, and the same gait, save one way
round: where the old Arthur showed a walking gait while stepping under 1 mm (a
rounding error short of the gap), the crate counts him caught up and he stands
`Idle`. Red's move is the script system after `move_arthur`, in
`PlayerMotion`, so the trail records where he stood the frame before — the
order the crate keeps.

**The panic beats are certain death unless heeded.** At each of `PANIC_BEATS`
(two, on the Ridge; spots on the track, marks 1.5 m inside a hazard) Arthur
bolts at `PANIC_SPEED` 4.5 m/s. `Panic { toward, heed_until }` lets an X within
`HEED_SECONDS` 1.5 s clear it (a run of 6.75 m); past that he no longer hears
it, runs to his mark and stands frozen there. A frozen Arthur has no recovery: a
run that ended with him walking back could outlive a 2.5 s scorch or a strike's
cycle, and the design's "dies without a Down in the first 1.5 s" needs a sure
death. The beats are laid so the hazard begins 6.75 to 7.25 m along the run,
just past a heeded stop
(`each_panic_beat_meets_its_hazard_just_past_a_heeded_stop`, commit `39096d2`).
`PANIC_BEATS` is data in `zone/chapter_four.rs` that Arthur consumes, so the
zone does not depend on the story.

**Anomalies judge every mortal body.** `trigger_anomalies` builds `Body`s from
the stalker and from `Companions` (`Mortal`, `Stride`, `Transform`, without
`Spared`) and runs the pure `effect` rule on each (it gained the anomaly's own
`radius`: `effect(kind, radius, phase, victim)`, and no other change); a
body's `moving` is `Gait::is_moving` for both, so lying still (`Prone`, as
"Down!" leaves Arthur) is not moving and a shimmer spares it;
`Died { who, cause: Cause::Anomaly { kind, index }, at }` is the first death
of the frame only, written with an `AnomalyDischarged` for the same anomaly.
The judge reads who rides what in the same frame it changes: `judge_bodies`
orders it after `interact_vehicle` (boarding and leaving, whose deferred
`Driving` Bevy applies at the sync point on that edge) and after the crew's
`note_crew_seats` and `move_crew`, so a body the stage just seated is spared
and one who just stepped off the deck to walk is judged on foot that frame;
the passengers' marker is `ChapterGaloshRider`.
The footprint geometry is shared (`zone/field.rs`: `footprint_offset`,
`footprint_edge`): `effect`'s inside test, the victims' offsets and the
sleepers' crossing all come from it, and `AnomalyField` serves the same rule
to other systems. The edge itself is the anomaly's own `Footprint`
(`zone/footprint.rs`): a radius and four seeded harmonics baked per row
(`footprint_bake.rs`, `footprint/rows.rs`, append-only like the scatter,
since the save keys by row), so sizes vary per anomaly (balds ×3-7) and
outlines are irregular (balds stay round) without any runtime cost beyond a
few cosines. Per-victim state moved
off the anomaly onto the body (`Scorched` and `HeartFailure` are components of
the body). The deliberate differences between Red and Arthur are three data-only
behaviours, none of them in `effect`: a `Sleep` component that the phase reads
as `dormant` (so `wake` holds at `Crossing` while a living body is inside and
arms 2 s after the last is out, and Red crosses safely however slowly; a
respawn puts every sleeper back to `Dormant`), a `Link` that turns the victim's offset into `segment_offset` along the
lightning pair, and a `Sends` that swaps a resting shimmer's `Drift` for
`Drift::crossing` once Red passes its trigger (`send_shimmers`; a respawn
restores it, so a load or a death resets it). A nut's `show` spends a sleeper
(`wake(.., discharged)`), so nuts still protect. (Commits `628d4bc`, `b36472b`.)
The guns do the same through `companion_target`: Arthur is a `Target` with `who:
Some(Who::Arthur)` anywhere in the Zone on foot (commit `532669f`).

**Vehicle wreck deformation is pure math over cloned vertex data.**
`gt_vfx` (plan `2026-12-01-zone-vehicle-wrecks`, task 1, moved there by
`2026-12-09-vfx-from-roadside`; run by `wreckage.rs` since task 3) holds the four primitives of design 4
(`squash`, `twist`, `sag`, `scorch`), `Deformation` and `VertexData`; `zone/wreck.rs` keeps
`choose(kind, &Encounter)` (an exhaustive match over
`AnomalyKind`, so a new kind must decide) and `Encounter`, and `zone/wreck_trace.rs` is the golden
trace that proves the move. Every deformation
is a function of one point and a `progress` from 0 to 1 (the gravity plane
descends, the twist angle and sag depth grow linearly, the scorch fades in), so
the animation and the final wreck are the same call. Normals and tangents are
not recomputed from triangles (the vehicle GLBs carry baked tangents, and the
source's hard edges and splits would be lost): they follow the surface through
the deformation's Jacobian, taken by central differences (`PROBE` = 1 cm) and
applied as the cofactor matrix, which stays finite where a pancaked hull
collapses to 12% of its height. A vertex whose neighbourhood the deformation
leaves alone is returned bit for bit, positions, normals and tangents, which is
what lets a static wreck share its untouched parts and lets a test assert
"unchanged outside the footprint" with `==`. `deformed_mesh(&Mesh, ..)` takes
the shared source by reference and returns a clone, so two vehicles of one
model never write through the loaded asset (`gt_vfx`'s test
`two_copies_of_one_source_mesh_leave_it_as_loaded`). The mesh's own
transform under the vehicle root is passed as `to_bounds`, because a child mesh's
vertices are not in hull space (wheels sit at their axle centres). The same seed
bends the same way, so a save keeps the encounter, never vertices. Cost, for
the later tasks: about seven evaluations of the deformation per vertex.

**A hull and its crew are judged apart; a wreck is a record, a placeholder and
a bent copy.** `zone/hulls.rs` holds two pure rules: `hull_effect(kind, hull,
phase, inside, (crewed, moving))` (what the anomaly does to the car, carrier
or galosh: `None`, `Wreck` or `Flip`, never a damage the hull drives on
with, so every taken hull is a saved wreck)
and `occupant_effect(kind, radius, phase, victim, hull)` (what it does to a
rider at the seat height, behind the hull's protection: a closed hull is a
Faraday cage, the galosh's open deck is not). `anomalies::bodies` judges a
stalker who rides any vehicle with the occupant rule (`Body::ride`), so a
wrecked hull never kills by itself and the shimmer's kill on a moving galosh
crew is the plain on-foot rule at deck height. The on-foot rule's `Maim`
(the jelly's soft leg) and `Shove` (the ghost rolling someone lying flat)
become `None` for a rider: a whirl meeting a crewed galosh is the hull's
`Flip`, which sets its crew down with the wreck. `judge_hulls` runs before
`trigger_anomalies` in the zone chain, remembers which anomalies act on which
vehicle (a `Local` map, so one trigger is judged once), skips the frame of a
load or respawn, and writes `HullStruck`; it discharges the anomaly itself
only when no crewed occupant's death will (lightning keeps its own strike
cycle).

**A sunk or stuck crew gets out themselves.** `strands_crew` (the jelly,
heat) marks a wreck that keeps its crew aboard: `wreck_hulls` inserts
`Stranded(kind)` on the placeholder instead of setting the driver down, and
the stalker stays `Driving` it. `bodies` reads `Has<Stranded>` from `Rides`
and judges such a rider as someone standing where the hull stands
(`ride: None`, at the hull's origin, not moving), so the on-foot rule's
jelly immersion (`Immersed`, `Maimed`, death at 3 s) or heat scorch (2.5 s)
applies unchanged, with the ordinary `Died { cause: Cause::Anomaly }`. The
placeholder has no `Seat`, so `interact_vehicle` ignores F there;
`escape_wrecks`, chained after `wreck_hulls`, takes the key
(`clear_just_pressed`, so nothing seats them again), steps the stalker out at
`clear_exit`'s door spot (measured from the stowed `Seat`) and removes
`Stranded`. `Driven` and the carrier's steering query filter
`Without<Wrecked>`, so a stranded crew's keys move nothing, and the HUD's
vehicle prompt shows the kind's warning from `ui/text.rs` while
`Stranded` is on what they drive. Tests:
`a_driver_staying_in_a_sunk_car_dies_at_three_seconds`,
`a_driver_getting_out_of_a_sunk_car_in_time_lives`.

`zone/wreckage.rs` turns `Wreck`/`Flip` hits into wrecks. Order matters and is
in one chain: `wreck_hulls` (log the `WreckRecord`, remember the vehicle's
pose in `FreshWrecks`, set the driver down while the `Seat` is still there to
measure doors from), then, in every in-game phase (a load lands paused or
dead), `replace_wrecked_car` (a `Respawn` with no `SavedProgress` standing by
is a hangar respawn: the placeholder is re-parked and the car's `Condition`
cleared; a load's `Respawn` coincides with `SavedProgress`, inserted in
`StateTransition`, so it never replaces), `sync_fleet` (stow or give back
`Seat`, `Collider`, `Recoverable` and visibility by `Fleet`), `sync_wrecks`
(one `Wreck` per record, compared whole, so a different save's wreck under
the same id is swapped), `build_wrecks` and `crumple_wrecks`. The car is never
despawned: re-parking the one placeholder keeps exactly one `Vehicle` (the
saves' `cars.single()`), with its wheels, lamps and observers intact (test
`one_car_and_one_wreck_through_saves_deaths_and_loads`).

The wreck entity instantiates the vehicle's own scene (`HullModel::of`); its
`WorldInstanceReady` observer (`bend_wreck`) lists the mesh entities with
their placement in hull space (root scale times the local chain), takes the
hull's bounds from their vertices and picks the `Deformation`.
`build_wrecks` bends `BEND_BUDGET` = 20k vertices a frame (about 5 ms), slice by slice
(`MeshBend`: pass 0 the final shape, then one pass per keyframe), so the
carrier's 168k-vertex body spreads over frames instead of stalling one (a
whole-mesh pass measured about 0.26 ms per 1000 vertices). Each mesh's final shape is
keyed by (source mesh, the bend's `Debug` text) in `WreckShapes`, which holds
only `AssetId`s and revives a live one with `get_strong_handle`, so identical
wrecks share a mesh and a dropped one is rebuilt rather than leaked. A fresh
wreck also gets a crumpling copy of each mesh with morph targets: one for the
linear bends (squash, sag), 6 to 8 (`TWIST_KEYFRAMES`) for the twist, as many
as keep vertices x targets x 9 within 2048² (`keyframes`); a mesh too big for
the minimum (the carrier body, 168k vertices) gets none and its wreck lands
already bent, as does a loaded one. Hat weights (`keyframe_weights`) blend
two neighbouring keyframes. The GPU blends the
targets every frame; the CPU computes nothing per frame but the weights. At
the end `freeze` swaps in the shared final shape, drops the targets,
`NoFrustumCulling` and the stale `Aabb`.

The same observer (`bend_wreck`) sets the wreck's look: `wreck_look(record, deformation,
ground)` turns a `Scorch` (lightning, heat) or a `Sag` (jelly) into the lane of
`HullMetal::wreck` (x the look, y the scorch's amount or the sag, z a number from the seed,
w the ground under the hull) and puts it on the model as `WreckLook`; the other bends set none.
`world/weathering/wreck.rs`'s `weather_wrecks` (in `Update`, when the surface detail changes or a
look arrives) draws each mesh below that model through a `HullMetal` material of that wreck's
own (one per source paint, the plain handle kept in `PlainPaint`) in a procedural detail and
puts the plain paint back in classic. Nothing here touches a vertex, a vertex colour or a morph
target, so `wreck_trace` and the crumple are as before; the scorch's own vertex colour is what
the shader reads its burn from (`shaders/weathering/wreck.wesl`).

**A death on the walk loads the newest save.** `die` stores `Fallen(who)` and
stops the Zone; the splash names who and, with `Expedition::UnderWay`, says "The
walk is lost."; at 4.5 s `mourn` is ready to wake, but waits up to another
5 virtual seconds for 0.6 GiB free in the last driver reading (no reading
does not delay it). It then asks `walk_retry`. On the walk with a save
(`NewestSave`, `slots::newest` over `SaveSlots`, a resource so a test can stand one in) and with
`Discoveries` and `Explored` present it writes `LoadSave(retry(newest, found,
explored))`, otherwise `Respawn` as ever. `retry` keeps what the fatal try found
and surveyed (the union of the two `found` lists and survey grids) over the
save's own state, so the anomaly that killed and every one the fatal try
passed through stay marked (by design a retry keeps what the failed walk
learned: all of `Discoveries`). The load is the ordinary one (section 4:
`apply_load` writes `Respawn`, `restore_progress` writes `SaveRestored`);
`restore_progress` sets `Walk::starting()` or `Walk::finished()` from the save's
`chapter_four`, `end_on_restore` clears `UnderWay` and `keep_arthur` puts Arthur
back at the door on the same message, so the walk starts over from the briefing.
A save made while `UnderWay` (any slot, the autosave included) is passed through
`on_the_walk`: Red at the door, `chapter_four` false, the clock's hour kept, so
the newest save is never a half-walked state and the minute's autosave cannot
make one; the danger autosave, whose `under_way` test covers `Expedition`,
counts no pass or crossing on the walk. The last words play with the walk done
and `Expedition` already `Off`, before their close sends Red home; a save then
(the minute's, or quitting) reads the `WalkScene(Leg::Done)` resource and is
passed through `woken_after_the_walk` (Red at `spawn_transform`, the clock
skipped to `MORNING`), what the scene's end leaves, so a load never stands Red
on the crater floor (`a_save_during_the_last_words_wakes_red_at_the_hangar`).
(`a_death_on_the_walk_loads_the_newest_save_keeping_its_killer`,
`a_save_mid_walk_puts_red_at_the_borscht_door`, commit `6a994c4`.)

**The sacrifice and the end.** `cue_sacrifice` (Rim, Arthur not `Spared`, Red
within `SACRIFICE_REACH` 25 m of `ramp_grinder()`) inserts `Spared`, bolts
Arthur at the grinder and plays the reel: the 25 m ring lies across the only way
down, so the scene always comes before Red can reach the grinder. The kill is
the story's, so there is no `Died`: Arthur is `Spared` until the scene ends.
Inside the grinder's ring `reach_grinder` writes the scripted cue
`Sacrifice { victim, index, motion }` and `take_sacrifice` starts his
`DeathMotion::Grinder` on the `DeathClock` (`begin_dying`, holding his
`DeathOutcome` as `Unreported` for `report_deaths` at the 2.4 s beat), writes
the grinder's `AnomalyDischarged` and rests it. On `OnExit(CutScene::Playing)`,
so a skip runs it too, `end_sacrifice` runs before the close: an outcome still
held is written; if he never reached the ring, the discharge and an outcome at
the grinder's centre are; with a `Respawn` in flight (the scene cut by a death
or a load, which undoes the walk) nothing is. `close_walk_scene` then despawns
him and sets the grinder's `calm_until` to `now + GRINDER_REST` (600 s). A
`WalkScene(Leg)` resource, set when a walk scene starts, tells that close from
Chapter 1's scenes; a death or load that cuts a playing sacrifice also runs it,
before the restore puts Arthur back. At `Done` `enter_leg` inserts 4 into
`Finished` and sets `Expedition::Off`; the last words play; their close writes
`Respawn` and skips the clock to `MORNING` 8:00. The permanent grinder, awake
again after its rest, would otherwise trap a walker in the crater, which stays
reachable by car *(from the design spec, outside the repo; no comment says so)*.

**The seal is found, not drawn.** The crater's slope is gentle in one place
only, and the walkable-ground test settles it: from 24 starts 160 m round the
pool, a foot path (`ON_FOOT`, 45 degrees) must pass within `RAMP_GRINDER_RADIUS`
4.8 m of the ramp grinder (`the_sphere_is_reached_only_past_the_ramp_grinder`,
`player/orders.rs`). The one leak the excavator and the lap's cliffs leave is
closed by one hidden bald (`crater_seal::SEAL`); the test fails without it, and
a scree of rocks was dropped when measurement showed the cliff already sealed
that side. Found anomalies steer no click order, so the player walks the
line themself (`a_foot_order_walks_straight_through_a_found_bald`). (Commit
`53e8c10`; the found-anomaly keep-outs were removed with the per-anomaly
footprints.)

| Constant | Value | Where | Why |
|---|---|---|---|
| `STEP`, `FOLLOW_GAP` | 0.5 m, 10 m | `gt_npc`'s `Trail`, `arthur.rs` | ten steps behind, a point every half metre |
| `CATCH_UP` | 4 m/s | `arthur.rs` | no catch-up beyond it, so a running Red (4.5) draws away |
| `CUT_REACH`, `DOWN_SECONDS` | 2 m, 4 s | `arthur.rs` | the trail restarts only when Red comes back; "Down!" is short |
| `HEED_SECONDS`, `PANIC_SPEED`, `PANIC_REACH` | 1.5 s, 4.5 m/s, 3 m | `arthur.rs` | 6.75 m of run the player can stop; the beat fires within 3 m of its spot |
| `AT_DOOR`, `AT_SPHERE`, `OFF_TRACK`, `SCENE_START` | 3 m, 6 m, 40 m, 1 s | `legs.rs`, `mod.rs` | gates and scene timing |
| `SACRIFICE_REACH`, `MORNING` | 25 m, 8:00 | `mod.rs` | the scene before the grinder; the morning after |
| `WAKE_DELAY`, `SEND_REACH` | 2 s, 4 m | `anomalies.rs` | the one ten steps behind arrives about then; the shimmer is sent as Red passes |
| `RAMP_GRINDER_RADIUS`, `GRINDER_REST` | 4.8 m, 600 s | `anomalies.rs` | the grinder spans the 9 m bed; a rest long enough to walk down |

### 10.4 Messages

"A message is an event, not storage" (`arch-readme.md`). Registered in
production (test-only `add_message` calls left out):

| Message | Declared | Registered by | Writers | Readers |
|---|---|---|---|---|
| `Died { who, cause, at }` | `player/mod.rs` | `PlayerPlugin` | `trigger_anomalies` (`Cause::Anomaly { kind, index }`), `stop_hearts` (`Cause::HeartFailure { index }`; `zone/anomalies.rs`; the body's own `Who`), `fire_turrets` (`turrets/fire.rs`; the target's `who`, `Cause::Gun`), `move_mutants` (`wildlife/mutants.rs`; `Who::Stalker`, `Cause::Mutant`) | `die` (`ui/death.rs`): stores `Fallen { who, cause }`, sets `InGamePhase::Dead`; `start_dying` (`player/death.rs`): `Dying` on the body |
| `DeathOutcome { who, cause, at, anomaly_index, position, yaw, pose }` | `player/death.rs` | `PlayerPlugin` | `report_deaths` at the motion's beat; `end_sacrifice` (`story/expedition/sacrifice.rs`) for Arthur's, as the rim scene ends | `record_deaths` (`zone/remains.rs`): one `RemainsRecord` per death that leaves any (`remains_of`), before the splash's retry or load |
| `Sacrifice { victim, index, motion }` | `story/expedition/sacrifice.rs` | `ExpeditionPlugin` | `reach_grinder`, Arthur spared inside the ramp grinder's ring on the Rim | `take_sacrifice`: `begin_dying`, `AnomalyDischarged`, the grinder's rest |
| `Collected { hoard, id, at }` | `zone/collect.rs` | `ZonePlugin` | `collect_on_foot` | `show_taken_notice` (`ui/mod.rs`): "Taken: <title>" for 3 s |
| `PickupRefused { item, reason }` | `zone/collect.rs` | `ZonePlugin` | `collect_on_foot` (once per thing it turns away) | `show_taken_notice`: why it stays (`text::pickup_refused`) |
| `AnomalyDischarged { index, kind, at }` | `zone/anomalies.rs` | `ZonePlugin` | `trigger_anomalies` (a body or galosh taken), `fly_nuts` (a bald's slam), `cycle_anomalies` (each pole as a bolt strikes) | none yet (wildlife and sound, plans 04-05) |
| `Respawn` | `player/mod.rs` | `PlayerPlugin` | `mourn` (`ui/death.rs`), when the death splash ends off the walk (or on it with no save); `apply_load` (`save/mod.rs`), a save loaded in place; `close_walk_scene` (`story/expedition/mod.rs`), after the last words | `respawn_player` (`player/mod.rs`), `mark_trespassers` (`turrets/scan.rs`), `run_rescue` (`world/rescue.rs`), `restart_on_respawn` (`story/mod.rs`), `mend_cobwebs` and `send_shimmers` (`zone/`), `stop_on_respawn` (`story/cutscene.rs`) |
| `SaveRestored` | `save/mod.rs` | `SavePlugin` | `restore_progress` | `run_rescue` (`world/rescue.rs`), `berth_on_restore` (`story/mod.rs`), `end_on_restore` and `keep_arthur` (`story/expedition/`) |
| `StageBegan` | `story/mod.rs` | `StoryPlugin` | `enter_stage`, once per stage change | `cue_cutscene` (`story/mod.rs`), `raise_evening` (`story/borscht.rs`) |
| `LegBegan` | `story/expedition/mod.rs` | `ExpeditionPlugin` | `enter_leg`, once per leg change | `cue_leg_scene` (plays the leg's scene; the Rim's waits for `cue_sacrifice`) |
| `ThrowNut` | `zone/nuts.rs` | `ZonePlugin` | `cue_cutscene` (the bald's scene) | `throw_asked_nuts` (`zone/nuts.rs`) |
| `NutLanded` | `zone/nuts.rs` | `ZonePlugin` and `GameAudioPlugin` | `fly_nuts`, as a nut comes to rest (`Landing::Ground`, `Water`, `Bald`) | `play_nut_sounds` (`audio/nuts.rs`) |
| `CreatureSound` | `wildlife/sound.rs:18-23` | `GameAudioPlugin` (`audio/mod.rs:41`) | `move_wildlife` (`wildlife/movement.rs:323`), `move_mutants`, via `MotionSound::emit` (`sound.rs:48`) | `play_creature_sounds` (`audio/creatures.rs:129`) |
| `GunSound` | `turrets/fire.rs:30-34` | Audio (`audio/mod.rs:42`) and turrets (`turrets.rs:82`) | `fire_turrets` | `play_gun_sounds` (`audio/guns.rs:47`) |
| `TreeBreak` | `tree_fall.rs:46-52` | `WorldPlugin` (`world/mod.rs:131`) | `pick_tree_to_break` (`tree_fall.rs:54`), `knock_down_light_solids` (`crush.rs:73`) | `break_selected_trees` (`tree_fall.rs:104`) |
| `Saved` | `gt_save` | `gt_save::SavePlugin` | `gt_save`'s `save` | `show_saved_notice` (`ui/mod.rs`) |
| `SaveFailed` | `gt_save` | `gt_save::SavePlugin` | `gt_save`'s `save` | `report_failed_saves` (`save/mod.rs`) |
| `SaveTo` | `gt_save` | `gt_save::SavePlugin` | `gt_save`'s `request_autosave`, `request_danger_autosave`, the F5 list (`ui/saves.rs`) | `gt_save`'s `save` |
| `LoadSave` | `save/mod.rs` | `SavePlugin` | the load list in the Zone (`ui/saves.rs`); `mourn`, a death on Chapter 4's walk, with the newest save | `begin_load` |
| `ScanTraffic` | `gpu_scans/streaming.rs` | `GpuScansPlugin` | `admit_models` (`Loading`, `Left`), `note_resident_models` (`Landed`), both `gt_stream`'s | `fill_frame_columns` (`frame_trace.rs`, only with `--trace-frames`) |
| `AppExit` (Bevy) | | Bevy | `ui::saves::quit` (the pause list's question, the start screen's Quit row, the failed splash), opt-in F12 (`gt_playtest`'s `AgentPlaytestPlugin`), GPU recovery (`gt_stream`'s `plugin/recovery.rs`, `recover_from_out_of_memory`) | `gt_save`'s `request_autosave` (in `OnAppExitSystems`) |

```mermaid
flowchart LR
    TA["trigger_anomalies"] --> MD(["Died { who, cause, at }"])
    FT["fire_turrets"] --> MD
    MU["move_mutants"] --> MD
    MD --> DS["die, then mourn: InGamePhase::Dead, 4.5 s + up to 5 s headroom wait"]
    DS --> MR(["Respawn"])
    DS -->|"on Chapter 4's walk"| ML(["LoadSave"])
    ML --> BL["begin_load, apply_load: Respawn, then restore_progress"]
    BL --> SV(["SaveRestored"])
    SV --> EX["end_on_restore, keep_arthur"]
    MR --> RP["respawn_player"]
    MR --> MT["mark_trespassers"]
    WL["move_wildlife"] --> MC(["CreatureSound"])
    MU --> MC
    MC --> PC["play_creature_sounds"]
    FT --> MG(["GunSound"])
    MG --> PG["play_gun_sounds"]
    KD["knock_down_light_solids"] --> TB(["TreeBreak"])
    PT["pick_tree_to_break"] --> TB
    TB --> BT["break_selected_trees"]
    SP["gt_save save"] --> PS(["Saved"])
    PS --> SN["show_saved_notice"]
    AS["admit_models"] --> ST(["ScanTraffic"])
    NR["note_resident_models"] --> ST
    ST --> TF["fill_frame_columns"]
    Q["Confirmed Quit or agent F12"] --> AX(["AppExit"])
    AX --> SD["gt_save request_autosave"]
```

**Timing.** Messages live two frames, so a reader must run within one frame of
the write:

- wildlife writes `CreatureSound` in `PostUpdate`; audio reads it in `Last` of
  the same frame;
- `TreeBreak` is written and read in one `PostUpdate` chain;
- `move_mutants` writes `Respawn` in `PostUpdate`; `respawn_player` reads it in
  the next frame's `Update`;
- `Saved` is written in `Last` and read in the next `PostUpdate`;
- `ScanTraffic` is written in `First` and `Last` and read by
  `fill_frame_columns` in `Last` after `StreamSystems`, so each frame's row holds that frame's traffic.

**Lopsided registration.** `CreatureSound` is registered only by the audio
plugin, `Respawn` only by the player plugin, while other plugins write them. An
app built without `GameAudioPlugin` or `PlayerPlugin` would leave those writers
without a `Messages<T>`; plugin tests register them themselves.

## 11. Anatomy of one in-game frame

Every project system that runs in `AppState::InGame`, by schedule. "R" means
gated on `InGamePhase::Running` (frozen while paused); "G" means gated on
`AppState::InGame` only (keeps running while paused).

```mermaid
flowchart TD
    subgraph FIRST["First"]
        F1["G: track_vram, note_resident_models, log_gpu_card"]
    end
    subgraph PRE["PreUpdate: streaming, G"]
        P1["stream_scenery -> unload_stale_tiles -> finish_growing_plants -> spawn_grown_plants -> note_growing_plants"]
        P2["stream_ground_detail"]
        P3["stream_wall_view -> stream_wall_solids -> show_with_wall"]
        P4["stream_full_sites"]
    end
    subgraph UPD["Update: input and simulation"]
        U1["R: player chain, 17 systems"]
        U2["R: atmosphere chain, clock to cutaway"]
        U3["R: turrets chain"]
        U4["R: guards, townsfolk, booms, crawl hole"]
        U5["R: patrol, traffic, carrier"]
        U6["R: wake_sleepers, send_shimmers, trigger_anomalies, map, HUD stats"]
        U6c["R: Chapter 4 chain: end_on_restore, advance_walk, enter_leg, keep_arthur, orders, trail, move_arthur, scene cues"]
        U6b["R: Golden Sphere chain: pose, pull ferrofluid, reflect, stand-ins (modest) or UHD stream (Exceptional, Ultra)"]
        U7["G: paint_shroud_mask, lift_curtain, restore_progress, HUD fps and position, pause, quit"]
        U8["always: measure_models, release_parts, mipmap_filtered_textures, grab_cursor"]
    end
    subgraph POST["PostUpdate"]
        Q1["R: wildlife -> pose -> helicopters, before Propagate"]
        Q1b["G: pose_arthur, before Propagate"]
        Q2["R: trample -> knock down -> full plants -> artifacts -> trees fall -> crowns -> close trees, before Propagate"]
        Q3["Bevy: transform propagation, visibility, light visibility"]
        Q4["G: cull_shrouded, after visibility"]
        Q5["G: tooltip, locator, prompts, readouts"]
        Q6["Bevy: audio sinks created"]
    end
    subgraph LAST["Last"]
        L1["toggle_mute -> G: actions, engine, creatures, guns"]
        L2["G: note_respawn_coming -> admit_models -> prefill_scans; fill_frame_columns after StreamSystems (--trace-frames only)"]
        L3["gt_save save when asked"]
    end
    subgraph RW["Render world"]
        R1["Extract: fog uniform, fog field, shroud mask, scan handles"]
        R2["Prepare: specialize fog pipelines, publish_residency"]
        R3["Core3d: main pass, sky, transparents, ground fog, post-process"]
        R3b["Probe cameras, order -10 to -5, before the main view: awake faces only (Strong, Exceptional, Ultra)"]
        R4["publish_pipeline_backlog"]
    end
    FIRST --> PRE --> UPD --> POST --> LAST --> RW
```

### 11.1 Why this split

- **First: read the GPU's state.** The budget and the residency back-channel
  from the render world are read before anything decides what to stream, so a
  frame plans against the freshest numbers.
- **PreUpdate: streaming.** Tiles, ground detail, walls and site scans are
  settled before the game moves. Streaming runs while paused (G), so a paused
  view that the camera roams over still fills in.
- **Update: the frame's decisions.** Input, orders, motion, the camera, the sky
  and every Running simulation. The player chain ends with the camera and the
  body pose, so what follows sees the frame's final stalker.
- **PostUpdate before Propagate: things that react to the stalker.** Creatures,
  crushing and tree falls read where the stalker and vehicles ended up and write
  local transforms that must be propagated this frame (CLAUDE.md "Ordering").
- **PostUpdate after visibility: culling by the survey.** `cull_shrouded` must
  run after Bevy fills the visible lists, or it would have nothing to remove.
- **Last: consumers.** Audio needs Bevy's freshly created sinks; scan admission
  needs every `want` made this frame; the save needs the frame's final state and
  `AppExit`.
- **Golden Sphere chain, in Update.** It reads where the stalker and the car
  are but is not ordered against the player's chain, so it may see last
  frame's position: harmless at the 15 m reach of its mirror. Its probe
  cameras are the only cameras in the Zone besides the player's, and run
  before the main view (orders -10 to -5).
- **Render world, a frame behind.** Native builds render pipelined: the
  render world draws frame N on its own thread while the main world runs
  frame N+1, and extract (the arrow above) waits for the render thread. A long
  render frame, such as a UHD scan's upload in `allocate_and_free_meshes`,
  therefore delays the next main frame, which is how it reaches `Time<Real>`
  and the `--trace-frames` CSV (diagram: `arch-readme.md` "Frame lifecycle").
  Bevy's extraction copies the fog, shroud and scan state;
  two project systems publish back to the main world through atomics or shared
  resources (the pipeline backlog for the curtain, the scan residency for
  `GpuScans`).

### 11.2 Paused frame

While paused only the G and ungated systems run: streaming, the shroud mask,
the curtain, the HUD's FPS and position, `draw_order_route`, the UI's
PostUpdate prompts, scan admission, the frame trace and the save. Nothing simulates, nothing is
despawned, and `Time<Virtual>` is not paused: the ambience and sounds already
playing continue, the engine pauses and creature voices are dropped, as are
the wind's loop and one-shots (`Wind` stops with the game).

## 12. Invariants, observed inconsistencies and glossary

### 12.1 Invariants that cross modules

| Invariant | Breaks if ignored |
|---|---|
| Sample ground through `Terrain` (`height_at`, `mesh_height_at`, `water_depth_at`); never hardcode a height | Feet float or sink; the ramp cut and the movers disagree |
| Movers, clicks, pads and the cut follow `mesh_height_at`, not `height_at` | Up to 4 m error on banks |
| Every solid has a `Collider`; fences are `Unclimbable`; regenerate `world/pillars/` from the tools | Walk-through models; climbable walls |
| A site's placement, road drive, foundation, clearance masks, stand-in, full scan and collider move together | Floating sites, roads into walls, vegetation inside buildings |
| Stand-ins are never grounded or recentred | The full-scan swap jumps |
| UHD scans load only through `GpuScans` (`assets::uhd`) | VRAM overrun on 6 GB cards |
| Everything an `OnEnter(InGame)` spawn needs is in `PreloadedAssets` | The splash reports Ready early; `spawn_world` panics on the landscape |
| Per-frame streaming caps stay in place | Frame stalls of 100+ ms |
| Tile roots and `WorldRoot` stay at the origin | Trampling and plant streaming compare the wrong positions |
| Crown-card translations never move | `break_selected_trees` misses the tree (exact float match) |
| Index-by-discriminant tables match their enums (`SITE_COPY` 24, `CREATURE_COPY` 13, `ARTIFACT_COPY` 14, creature `calls`) | Panics on hover, wrong sounds |
| Every sound goes through `AudioMode::settings` | It plays while muted |
| Player-facing strings live in `ui/text.rs` | Localization breaks |
| GLB node names (`Wheel*`, `TrackLink*`) survive re-exports | Wheels or tracks freeze |
| `compress_glb_textures.py` runs last on every runtime GLB | Uncompressed textures, missing tangents |
| A system that wants the player's view queries `PlayerCamera`, never `Camera3d` | The Golden Sphere's six probe cameras make `single()` fail, or stream the wall and pose creatures around themselves |
| Only the Sphere is on `SPHERE_LAYER`; the probe cameras see layer 0 only | The probe renders the Sphere from inside, or the player's camera loses it |
| `FACES` (`reflection.rs`) and the two `probe_sample` twins (`golden_sphere.wesl`, `ferrofluid.wesl`) change together | Reflections show the wrong side of the world, with no error |
| Effects scale with `GpuTier` (the card's size, decided once at `Startup`), never with the live VRAM budget | An effect flips tier when another program takes VRAM; a pool or probe sized at entry meets another level |

### 12.2 Observed inconsistencies

Found while writing this document; none was fixed here. Each is small; listed
so the next change in the area can fix it.

**Code.**

1. `ZoneRun.artifacts_collected` (`zone/mod.rs:17`) is never incremented: there
   is no pickup yet, and the HUD always shows "Artifacts: 0".
2. `CreatureSound` is registered only by `GameAudioPlugin` and `Respawn` only by
   `PlayerPlugin`, while other plugins write them (section 10.4).
3. `gt_synth::Burst::firing` (0.6, for `LIGHT` and `HEAVY`) duplicates `BURST` (`turrets/fire.rs:21`);
   change them together or derive one from the other.
4. `roads::SWAMP` and `hydrology::SWAMP` share a name for different things.
5. `despawn_world` leaves `Explored`, `RampCuts` and the `FogOverlay` (the shroud's mask) in place.
   Harmless today because `InGame` is entered once per run.
6. With no audio device, gun-sound entities never get a sink and so are not
   despawned until the run ends (creature voices expire by timer; steps check
   for a sink).
7. `update_hud_stats` writes its `Text` every frame; the other HUD systems write
   only on a change.
8. *(hypothesis, not verified)* `trigger_anomalies` writes `Died` and counts
   the trigger every frame the stalker stands in a killing anomaly until the
   phase turns `Dead` on the next transition, so one death could be counted
   twice.
9. The fog's wind offset accumulates without wrapping; over a very long session
    its float precision falls and the drift could start to step *(inferred)*.
10. Audio is re-synthesized at every launch (382-456 ms of the first frame), an
    open item against "precalculate once".

**Comments and docs.**

11. `sites.rs:859-861`: doc lines that belong to the next item.
12. `tools/plan_quarry_ramp.py:3-6` may describe the core relief as it was
    before the crater road.
13. The test `m_mutes_newly_queued_sounds_...` (`audio/mod.rs:357`) is named for
    the old M key; mute is N.
14. The pause backdrop's comment says "Dimmed" but the node has no
    `BackgroundColor` (`ui/mod.rs:555-563`).
15. The locator's `dt <= 0.0 // paused` guard (`ui/locator.rs:56`) never sees a
    pause, since nothing pauses `Time<Virtual>`; it only guards the first frame.
16. `doc/world-reference.md:705` and `:744` describe the pedestrians differently.
17. The ground fog's `clouds.y` field does not match its doc comment.

### 12.3 Glossary

| Term | Meaning |
|---|---|
| **Anchor** | An entity with `StreamAnchor` (the stalker; the camera's `Ears` under 250 m zoom) that tile streaming follows |
| **Cut scan** | The Quarry rim and Golden Sphere crater scans, whose stone is discarded above the ramp cut lattice |
| **Diorama** | A site scan that carries its own ground (`Ground::Relief`), overriding the terrain |
| **Ears** | The listener and view-focus entity at the camera's focus |
| **Expedition** | The sub-state (`Off`, `UnderWay`) that other plugins read while Chapter 4's walk is on, instead of the story |
| **Explored** | The 108 x 108 survey grid of 32 m cells |
| **Full scan** | A site's, plant's, tree's or artifact's `uhd/` model, streamed near and swapped for its stand-in |
| **GpuScans** | The resource that admits UHD scans to the GPU within a budget |
| **GpuTier** | The session's GPU level (`Modest`, `Strong`, `Exceptional`, `Ultra`), decided once from the card's size and its ray tracing; forced by `--gpu-tier` |
| **Leg** | A road segment (`roads.rs`), a carrier route phase (`carrier.rs`) or a stage of Chapter 4's walk (`expedition::Leg`); context tells which |
| **Mobility** | A mover's radius, deepest water and steepest grade for route planning |
| **Mortal** | A body the anomalies and the guns may kill (`Mortal(Who)`: the stalker, or Arthur); its gait for them is `Stride` |
| **Pillar** | An upright collision cylinder in a model's local space |
| **Probe** | The Golden Sphere's six inactive cameras at its centre (`ProbeFace`), rendering the cube faces its mirrors sample |
| **Ramp** | `Surface::Ramp`, a pit's haul road at a constant grade |
| **Relief** | A 64 x 64 height grid sampled from a diorama scan |
| **Shroud** | The fog of war over unsurveyed ground (V or F7 lifts it) |
| **Sphere layer** | `SPHERE_LAYER` (1): the render layer only the Golden Sphere is on, seen by the player's camera, not by the probe; its shadow twin is on `SPHERE_SHADOW_LAYER` (2), seen by the Sun alone |
| **Stand-in** | A site's `low/` model, drawn everywhere the full scan is not; also the capsule or box the Golden Sphere's mirror traces for the stalker or a vehicle on modest GPUs |
| **Tile** | A 128 m square of terrain, the unit of scenery and collider streaming |
| **Trail** | Red's recorded ground positions and gaits on Chapter 4's walk, every 0.5 m, that Arthur follows 10 m behind |
| **The workspace** | `~/Projects/agentic/archive/RoadSide-Picnic`, the asset sources |
| **The Zone** | Everything on the -X side of the Perimeter (`in_zone`) |

