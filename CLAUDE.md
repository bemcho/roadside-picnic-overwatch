# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Load the Bevy skill first

For any game development, debugging, or playtesting request in this checkout, load the
`bevy-game-dev` skill as the first action if it is not already loaded. The checkout
itself is the trigger: a request like "the ground still looks flat" need not mention
Bevy, Roadside-Picnic, or the skill by name.

If the skill is missing from discovery, read
`~/Projects/agentic/agentic-tooling/skills/bevy-game-dev/SKILL.md` if available.
If neither is available, continue with the project guidance below.

## Project Overview

**Roadside-Picnic** is a sci-fi game built in Rust with the [Bevy](https://bevyengine.org) game engine.
The setting is inspired by the Strugatsky brothers' novel *Roadside Picnic*: a mysterious, dangerous
area called **the Zone**, full of deadly **anomalies**, coveted **artifacts**, and the **stalkers**
who risk their lives to enter it and smuggle artifacts out.

Themes: exploration, survival, anomaly physics, artifact hunting, atmospheric dread.

The upper-right in-game HUD shows the smoothed frame rate and, under it, the
stalker's world position (X, Y, Z in meters; Y is up). The bottom-left hint
(`controls_hint` in `ui/text.rs`) names every key that has no prompt of its own:
add a new key there. It stands aside while the map is open (the map has a hint
line of its own under it).

## Controls

The core keys below are rebindable in Settings > Controls (`player/controls.rs`:
the walking and roll keys, Jump, F, H, G, R, U, J, I, O, M, P, C, N, T and the car's own
W/A/S/D and Space). Walking and driving have independent movement bindings; other
actions conflict with both movement groups. A clash swaps only if both resulting
bindings are valid, otherwise the binding is refused.
The hint still names the defaults. Stay fixed: the modifiers (Shift, Ctrl, Alt), the digits
(the map's swatches and the helicopter's menu), a map note's typed keys, Esc, Enter, Tab,
the arrows, Backspace, Delete, L, X, Z, V, K, F1–F3 and F5–F12, plus the left,
right and middle mouse buttons. The fixed keys and buttons are reserved,
with 2 reserved for everyone except forward roll and 3 for everyone except back roll.

- **Up/Down, Enter** (or the mouse) — on the hangar splash, once loading finishes,
  choose a save to load, a finished chapter to replay or a new game; **Del** deletes
  the save under the cursor (it asks first). The list wraps and ends with
  **Settings**, then **Quit**.
  Here and in the in-game save and load lists a question starts on **Yes**:
  **Left** is Yes, **Right** No, **Enter** answers, **Esc** says no. Up/Down,
  Del and row hover do nothing until the question closes. A splash that failed
  to load quits on **Enter** or **Esc**
- **Left click** — move the stalker there (pathfinding around obstacles and deep
  water; long trips run). While driving, click to drive there (as near as the
  vehicle can get, where it stops). With the map open the left button is the
  map's: a press on a pin moves it, anywhere else on the sheet draws with the
  pen.
- **Shift + left click** — add a waypoint after the orders already given; a pulsing
  ring marks each one until it is reached and a thin line traces the route. A
  route started with Shift-clicks waits until Shift is released
- **WASD** — steer directly (camera-relative) and cancel a click order; hold **Shift** to run
- Walk into a rock, building or other solid to **climb** onto it; the cordon walls,
  checkpoints, trees and guards can't be climbed
- **Space** — jump when standing, with immediate takeoff and no ordinary landing lock
- **Q / E / 2 / 3** — Roll left / right / forward / back relative to the stalker’s facing. Rolls start immediately. Tap for 2 m on firm ground without a load, or hold the same key to extend up to 6 m at two seconds. WASD steers during travel: input stays camera-relative and the roll keeps its starting facing, so steer lightly. No airborne roll is queued.
- **Left Alt** (hold) — crouch; release to stand when there is enough headroom.
  Ctrl takes precedence and still crawls prone.
- Stop within reach of an artifact on your feet to bend and take it; movement
  can interrupt before contact. The HUD names it and the count
  rises. They lie just outside the edge of the anomalies that bred them, within
  reach from outside: nuts still read where the edge is
- **G** — throw a nut toward the pointer (on foot or from the galosh's deck); the
  thing thrown itself stands on the ground where it will land (12 m at most;
  past that it shrinks, dims and pales; the nut, or the crispest model of the
  small thing J would throw, and it shows too while any small thing is
  carried, for J or a stone's R): an anomaly under it gives itself away;
  an artifact's `uhd/` scan is asked a metre ahead of showing (a wish, never a
  showing: it never makes a scan that shows leave, and once the aim stops
  asking a scan nobody else wants and that was never stamped shown is the
  first to leave), and it stops asking (and releases its model) when nothing
  is aimed
- **R** — on foot: take the loose prop at your feet (a stone, a boot, a gas
  mask; a lead canister or boards need a helper), or with none there put the
  last one taken down a step ahead, toward the pointer, to mark an anomaly; a
  stone is thrown instead, in an arc, to where the aim marker stands (12 m at most)
- **Ctrl** (hold) — crawl prone
- **F** — enter or exit the armored vehicle, the galosh while it stands, or the
  Institute carrier while it stands still; get out of a wreck the jelly sank or heat
  stuck with you aboard (in time); in Chapter 1, by the full empty, lift it; on foot within 2 m of the stash
  locker in the hangar, beside the field-notes poster (when no vehicle is at least as near),
  unload everything you carry into
  it (up to 64 things; the count of artifacts taken stays), or with empty hands
  take the last thing stored back if a slot is free (a tip names which, from 4 m); **W/S** to accelerate/reverse, **A/D** to steer, **Space** to brake
- **1–9** — by the rescue helicopter on its pad east of the hangar: send it to
  extract that item (for now the armored car) from the Zone
- **H** — out in the Zone on Institute business (not through the crawl hole):
  call the rescue helicopter to winch you up and fly you home, or, at the
  wheel of the car, to lift the car home with you in it; it follows you if
  you move
- **X** / **Z** — on Chapter 4's walk (F and H do nothing then): **X**, "Down!",
  drops Arthur prone for 4 s or until X again, and stops him if he has bolted
  for a hazard (within 1.5 s); **Z**, "Wait", holds him where he stands until Z
  again, and Red coming back within 2 m of him then cuts the trail so it
  restarts from Arthur
- **Mouse wheel** — zoom from over the shoulder out to the whole map; pitch steepens with zoom
- **Right mouse drag** — rotate the camera
- **Arrow keys / middle drag / screen edges** — roam the camera freely, except
  with the map open (then the arrows slide the map and the roam stands down) or
  the carried list open (the arrows choose in it; drag and edges still roam)
- **P** — toggle the free camera (hold the view where it is) and following the stalker
- **C** — find the stalker: the camera returns to following them from wherever it roams
- **Mouse pointer** — hover over a site, landmark, building, water, creature,
  the car or an exhibit for its description (unsurveyed places show only their kind;
  the hangar says nothing while you stand inside it);
  with the map closed, the hover box moves aside or hides for the frame
  rather than covering a notice, prompt or controls hint (this does not
  fix the HUD texts' own overlap at 640×360 logical pixels);
  while the map is open, only off its frame: the sheet takes the pointer there
- **T** (hold) — time-lapse the day/night cycle (40× speed)
- **Esc** — pause / resume. The pause list (Resume, Save, Load, Settings, Quit) is
  moved through with **Up/Down** and picked with **Enter** (or the mouse). **Quit**
  asks first, starting on **Cancel**: **Left/Right** choose, **Enter** answers,
  **Esc** goes back to the list. During a Chapter 1 or 4 cut scene, **Esc** or
  **Enter** skips it
- **Settings** (the pause list's, and the start screen's own row) — the settings
  screen, over the game and paused: **Display** (window mode, resolution, VSync),
  **Audio** (Master and Effects volume; the ambience beds follow Master alone),
  **Graphics** (the preset: Auto, Low, Medium and High, each capping the shadow
  ladder at once, Auto leaving the card's own limits). **Tab/Shift+Tab** switch
  tabs (the mouse lights and ticks every row, tab, arrow and Reset it moves onto), **Up/Down** move, **Left/Right** change a value, **Enter** picks **Apply**
  (a display change asks **Keep** within 10 s, else it reverts) or **Back**, and
  **Esc** closes the screen without resuming the game. While it is up the pause list
  (or the start screen's list) is hidden under it from the frame the screen opens and
  comes back, as it was, the row that opened it still lit, on the frame it closes. A
  volume change is live and
  stored at once (the settings pass right after the press writes `settings.txt`, so a
  game killed mid-edit keeps the stepped volume); **Back**/Esc puts the volumes back
  to what they were when the screen opened, or last applied, and only the preset,
  the bindings and the display wait for **Apply**. **N** does nothing while the
  screen is open: it is the game's quick mute.
- **I** — open / close the list of what the stalker carries (four small things and
  one big; the game goes on). A big thing (a death lamp, a full empty) is lifted
  only with a helper within 4 m (Kirill, Tender or the galosh); a full pocket
  leaves the artifact lying and says so. **Tab** or **Up/Down** (list open) choose
  a thing, **Shift+Tab** goes back; the open list holds the arrows from the camera
  (over the open map they stay the map's, and Tab chooses). **U** puts the choice
  down where you stand and **J** throws it (see below); list closed: the last one
  taken. You take a thing back by stepping away and walking onto it; the
  hangar's stash locker (**E**) is the other place to leave things; loose boots,
  gas masks and the like lie about the hangar floor, its lab table and the west
  yard (a lead canister or boards need a helper). Dying drops it all where you fall
- **J** — throw a small carried thing toward the pointer (on foot or from the
  galosh's deck; the list's choice, else the last one taken). It comes
  down at the aim marker (12 m at most), with a visible arc for collectibles
  and cairn stones. A big thing is too heavy (U sets it down). A landing in
  an anomaly reveals it. Deep water or an off-map landing sends the item
  back to its baked spot, where a collectible settles for 3 s before pickup.
- **M** — open / close the Harmont map, found anomalies pencilled on it
  roughly (a few metres off, size rounded); an anomaly is found only by the
  stalker's own act (dying in it, passing through it on foot or at the wheel
  of a moving vehicle, never the cobweb, or a nut, stone or other thing they
  threw or laid coming down in it), a Zone site's place shows only once they have been
  within 10 m of it; nothing else undiscovered shows, but the sheet's own
  painted annotations -- the Meat Grinder label, the lightning triangle,
  "THE QUARRY" and the Ridge's peaks and foothills -- are painted from the
  first frame. Over
  the open map: **mouse wheel** zooms it around the pointer (the whole world
  out to a quarter of the painted map's width; it opens at the painted map),
  the **arrow keys** slide it anywhere in the world (half the visible sheet a
  second, three times that with **Shift**; a cut scene takes the arrows and M
  until it ends; nothing slides while a pin's note is being typed, and a drag
  or stroke in flight stops when a note opens over it), and a **left drag** on
  the sheet draws a free stroke in the chosen colour: five swatches at the
  frame's bottom-left or keys **1–5** choose it (orange, sky blue, bluish green, yellow,
  reddish purple); the map captures digits **1–9** until their physical release,
  even after closing it. **Backspace** undoes the last stroke, and **right click**
  on a stroke rubs it out (a pin under the pointer goes first). **Right
  click** on clear paper drops your own pin and opens a one-line note (up to
  40 characters; the label flips left or wraps within the frame's margins,
  starting at the top if too tall to fit;
  **Enter** keeps, **Esc** drops the pin; every key, including 1–5, I, U, J,
  G, WASD, Q, N and M too, is a note letter while it is open, never a game
  key), right click on a pin rubs it out, and a left drag on one moves it. Up
  to 64 pins and 64 strokes, saved with the game, never revealing anything
- **A menu tick** — a short tick (and a soft ping for Enter or a click that picks) plays when
  the focus moves in any list: the splash, save, load and pause lists, the settings screen's
  rows and tabs, the carried list on I (Tab, Up, Down, Shift+Tab) and the map's colour swatches
  (keys 1-5 or a click). Only a real move ticks: a clamped step at the end of a row of buttons,
  the same swatch again or a lone carried thing say nothing, and nothing ticks as a menu opens.
  Esc or a "No" ticks too (the list's `Back`; closing the settings screen with Esc does not).
  Every clickable item (not yet the map's pins) lights under the pointer and ticks once when
  the pointer *moves* onto it: a list's rows and its Yes/No buttons take the list's one lit item, the settings
  screen's rows (and the arrow or Reset in one) take the selection, and the settings tabs,
  the arrows, the Resets, the save list's Delete button and the map's colour swatches (a
  ring) are lit while the pointer is over them, except the shown tab and the pen's own
  swatch, which are lit already and neither light nor tick. Nothing ticks for a menu drawn under a
  resting pointer, while the settings screen awaits a key, or while a question is asked of
  the rows under it.
  It plays on the Effects channel (Master and Effects volume apply) and is silent while **N** has
  muted the game
- **N** — mute / unmute game audio
- **O** — toggle the stalker's head lamp on and off (automatic night lighting
  is the default; the choice holds until the next press). Only a genuine
  key-down the game did not take for a note, a cut scene, a pause or a
  vehicle counts; the keyboard's repeat of a held key is not a press. The
  press is recorded in `PreUpdate` and applied in `Update`, and it toggles
  only when the frame is eligible before and after the state transition, so a
  frame that pauses, dies, loads or begins a cut scene drops it. Does nothing
  while paused, in a cut scene, dead, in a vehicle (the car, the galosh or the
  carrier), or while a map note is being typed
- **V** (or **F7**) — lift / restore the fog of war: reveal everything (for testing)
- **Anomalies and the eye** — the forces and the jelly are visible; only one in
  three of the cobwebs, ghosts, shadows and shimmers show anything (the rest
  are found by what they do). A nut, stone or thrown or put-down thing coming
  down in any anomaly, the stalker's death in it, or the stalker or their car
  coming into it (judged at their height, and only when their own step crosses
  the current footprint's edge: a jump over a low one, a shimmer drifting over
  a stalker standing still or stepping away, and the rescue flight home are
  no entry), traces its true outline over the ground for 6 s (then 2 s of
  fade); nothing is saved or
  pencilled by that, a load or a respawn clears the traces behind in the frame
  it arrives and counts the place it puts them as where they start, and stones
  put down with R or U lie outside the footprint and start no clock
- **K** — highlight every anomaly, and ring and name every artifact still lying in the Zone (for testing)
- **F5** — pause and open the save list (six slots; a used one asks before
  overwriting). The autosave also writes every minute, after danger (an
  anomaly passed close, the Perimeter crossed, a chapter finished) and on quitting
- **L** (paused) — open the load list: load a save in place, replay a chapter, start anew
- **F12** — save and quit during a native run launched with `--agent-playtest`
- Start with `cargo run --release -- --new` to begin afresh, or `-- --continue` to
  load the newest save, past the splash's load list
- `cargo run --release -- --vram <GB>` caps the video memory the game uses:
  normally it caps the driver's live budget (by default the game takes what
  the driver's budget allows); where the driver can't report VRAM, it is the
  card size the fallback budget assumes (6 GB without it). See **RAM and
  GPU** in `doc/world-reference.md`.
- `cargo run --release -- --gpu-tier <modest|strong|exceptional|ultra>` forces the
  effects tier (normally decided from the card's size, and on 6 GB+ cards
  whether it has hardware ray tracing) and pins the sun's shadows at its
  starting level; otherwise the GPU governor steps them with the GPU time
  each frame takes. The settings screen's graphics preset caps that level
  either way (Low, Medium, High; Auto leaves the pin and the card's own
  limits). See **RAM and GPU**.
- `cargo run --release -- --surfaces <classic|procedural|unfiltered>` forces how
  the ground and the hangar's surfaces are drawn (normally `classic` on Modest
  cards and the graphics preset Low, else `procedural`; `unfiltered` is the
  shimmer measurement's control). Procedural so far: the wet ground, the hangar floor
  (the baked `steel_plate` maps worn by live layers, `floor_surface` in
  `cutaway.wesl`; wet by the rain blown in at the door), the hangar walls (the
  `painted_steel` set, `wall_surface`), the apron (the shell's flat faces past
  the door, poured from the baked `concrete` set: `deck_surface` and `apron_concrete`; `apron_over`
  is the classic no-op) and the terrain
  (`soil` and `grass` in place of the earth and grass swatches, `mud` on the
  balds, `asphalt` on the roads; classic loads none of them; the bake and
  encoder commands are in `arch-readme.md`).
  `playtest/settings-4k.txt` is the 4K window for surface walks (`--settings`).
  See **RAM and GPU**. The procedural hangar walls also read `assets/textures/hangar/shell_grime.ktx2`, baked from the
  shell's own base colour (`python3 tools/prepare_hangar_textures.py
  --shell-grime assets/models/hangar/medium/hangar.glb
  assets/textures/hangar/shell_grime.ktx2`; rerun it if the shell's texture
  changes).
  The helipad's maps are rebaked from the `concrete` set's PNG sources:
  `python3 tools/bake_helipad.py
  ~/Projects/agentic/archive/RoadSide-Picnic/textures/surface assets/textures/helipad`
  (tests: `python3 -m unittest tools/test_bake_helipad.py`).
- `cargo run --release -- --gpu-quality <N>` is `gt_gpu`'s level pin: accepted
  (a bad value warns) but without effect here, as `--gpu-tier`'s pin replaces
  it, and without `--gpu-tier` nothing is pinned. Use `--gpu-tier`.
- `cargo run --release -- --allow-slow-gpu` (or `ROADSIDE_ALLOW_SLOW_GPU=1`)
  runs although the game would otherwise refuse to start: on a CPU renderer, or
  on an integrated GPU while the machine has an NVIDIA card Vulkan cannot use
  (`gt_gpu`'s check, set up by `render::gpu_check`; see **RAM and GPU**).
- `cargo run --release -- --target-fps <N>` sets the frame rate the GPU
  governor keeps the GPU's time within (normally the display's refresh, at
  most 60): 30 on a weak card spends its GPU on quality at 30 FPS.
- `cargo run --profile playtest -- --trace-frames <FILE>` writes one CSV row per
  in-game frame (time, camera height, scans admitted, evicted and landed on the
  GPU, GPU time, VRAM use, shadow level, the opaque pass's GPU time) for hunting
  hitches; TraceLab reads it. See **RAM and GPU**.
- `cargo run --profile playtest -- --dump-colliders <FILE>` enters the Zone on
  its own, sweeps a stream anchor over the whole map, writes every posed
  collider pillar to a CSV and quits, leaving the save alone. See **Collision**.
- `cargo run --profile playtest -- --continue --place <mutt|machine|machine-march|gun-lock|galosh> <x> <z>`
  (repeatable) and `--orders "x,z x,z ..."` are the playtest-only scene aid
  (`src/playtest_aid.rs`, native only, nothing without the flags): `mutt` and
  `machine` are put down at (x, z) and lured straight into the nearest anomaly
  (a lured machine bypasses ordinary keep-out steering)
  (it judges them, the remains log keeps the body; each logs a `Playtest aid:` line
  when placed and when its lure ends: taken by which anomaly and body kept, reached
  the centre alive, or downed; a placed Mutt has a spare spawn slot, so its body is a
  `carcass` like a Zone Mutt's), `machine-march` stages an ordinary eastbound
  machine at (x, z) using the shared anomaly avoidance (saves off), `gun-lock` is a Mutt standing
  still in a Perimeter gun's sight, `galosh` puts the real Chapter 1 galosh at
  (x, z) **standing** (keel on the ground, not at its flying altitude) and seats
  the stalker aboard as if F had been pressed (one `Playtest aid:` line; refused
  with a logged error before the story spawns it, or while the stalker is dying
  or in a cut scene; it cannot ride with `--orders`, which boarding drops, and it
  turns the run's saves off as `--survey-all` does), and `--orders` queues world
  waypoints for the stalker as if Shift-clicked, the first at once. Both fixtures
  that a load would undo wait for it (`add_after_the_load`, only in the Zone and
  only once `save::SavedProgress` is gone): the waypoints are planned from where
  the save puts the stalker, and the galosh is staged after the story re-berths
  it. A walk that boards in an unfinished Chapter 1 puts `chapter1 done` in its
  scratch save (`--extra 'chapter1 done|finished 1'`), or waits the boarding's
  Outbound cut scene out.
  The galosh-on-a-heat-patch walk is `--inputs 'sleep:12 shot:aboard key:f:0.2
  shot:stepped-off sleep:4 shot:after-heat'`: heat kills in 2.5 s, so the live
  stalker on the patch is shot at once after F (`stepped-off` may land 1-2 s
  after it, the capture taking frames) and the death is shot separately.
  `--carry-load 0|0.5|1` is a
  native playtest fixture overriding the real inventory's current load. Each
  small item contributes one quarter and a large item gives full load; normal
  gameplay reads current carried items. The fixture logs actual footstep
  sinks and action changes for measurement. `--survey-all` surveys every cell
  of the map, so a walk can judge the whole sheet by eye (its paper, its own
  painted marks, and the smoke left over the sites the stalker has not come
  near) without walking the Zone: it fills `Explored` (so the shroud lifts with
  it) and leaves `SitesFound` alone, so the site covers stay. Saves are off for
  the run (`save::SavesOff`, one `info!` line says so): no writer persists that
  survey or a staged galosh, not the autosave, an F5 slot or F12, though the run
  still loads.
  `walk.sh` passes them after `--`.

## Local avatar collision bridge (native)

The ordinary native game installs `player/ragdoll/collision.rs`: Avian mirrors
only the rendered surface and posed solid pillars near the stalker and tagged
physical avatar segments. No rigid body is attached while the stalker is controlled;
physical recovery uses tagged articulated segments during knockdowns.
The mirror keeps warm geometry while the Avian schedule (including extra transform propagation)
sleeps until physical segments are tagged.
Add `--trace-avatar-proxies` (native) to log `Avatar A8 collision:` once per
second with player position, floor/static/kinematic/segment counts and source
movement/removal counters. The web build excludes the native bridge.

## Playable avatar recovery (native)

The ordinary game supports physical knockdowns and safe front/back get-ups.
Start with `--stage-knockdown` using a scratch save; wait for
`Avatar A9: evaluated idle ready` in the game log. F1/F2/F3 trigger front,
rear and oblique staged impacts, F6 stages a low ceiling only after the
settled body fits, and F8 removes that ceiling. While down and rising, the
physical/recovery pose exclusively controls the body. The camera follows the
displaced gameplay root and controls return after a clear supported rise.
Moving ground vehicles can cause a knockdown during contact; fast falls
can trigger one on accepted landing. Ordinary traffic yielding and hopping
remain intact. A confirmed hard contact makes the involved autonomous
vehicle stop and keep yielding while the physical body stays nearby.
If that stopped hull alone prevents a supported rise, it can retreat up to
1.25 m along its existing lane, slowly and only across checked clear space.
The avatar stays at its real resting location and other obstructions still
prevent recovery.
While physical, boarding, Chapter 1's manual full-empty lift, and new rescue
requests are disabled.
Pause freezes the solver; load and respawn remove transient bodies. Fatal
events retain their existing authored death path. A physical-state save
records a nearby clear logical standing point, using the same save format.
For a scratch-save A10 fixture use `--stage-natural-impact`: F9 spawns a
traffic sedan at a moving starting condition on a temporary lane, driven by
ordinary yielding/braking; F10 starts the actor 4 m up and the ordinary
controller falls. F11 removes the staged sedan after ordinary control returns.
These fixtures emit no Knockdown message directly.

## Experimental avatar laboratory (native, opt-in)

```bash
cargo run --locked -j 2 --profile playtest --features experimental-ragdoll -- --experimental-ragdoll
```

This starts a separate labelled sandbox, without loading any save or installing
the normal game/player/death systems. The feature alone does not enter it.
The ordinary game uses the A8 collision bridge, A9 recovery and A10 native
impact producers. The laboratory retains its independent crossing and landing
fixtures. The sandbox uses the existing stalker and armored-car assets,
the actual terrain triangles and bounded local collision.

- **WASD**, **Shift**, **Space** — animation-led walk, run and ordinary hop
- **F1/F2/F3** — front, rear or oblique armored-car crossing
- **F4** — near-miss crossing (control)
- **F5** — 5 m hard landing
- **F6** — hard landing, then stage a real low ceiling only if clear of the settled body; the standing query rejects the rise
- **F7** — hard landing on a deterministic shallow mire slope selected from
  the actual baked bogs (its location and grade are logged)
- **F8** — isolated fatal-override fixture: discard transient physics and
  respawn the experimental actor; this does not exercise stock death
- **R** — reset to the original firm-ground scene (also clears the mire fixture)
- **Esc**, **Q** — pause, quit

Use the shared playtest lock and memory checks for rendering. A Linux run
can set `ROADSIDE_AVATAR_TIMING=/absolute/path/to/timing.csv` for opt-in process
CPU, fixed-step and body/proxy counters; unset it for normal sampling-free runs.

## World reference

`doc/world-reference.md` describes every system below in detail: behaviour,
measured numbers (ranges, sizes, speeds) and the asset pipeline commands that
rebuild its models. **Read the system's section there before changing it or its
assets, and update it in the same change.** Sections are bullets named as here.

| Section | Code |
|---|---|
| Tactical view (camera, zoom, cutaway, tooltips, fog of war, map, orders, locator ring) | `player/{camera,orders,path,route}.rs` (the trip search, the waypoint order and its route line: `gt_path`), `base/cutaway.rs`, `world/{shroud,places,site_covers}.rs`, `ui/{tooltip,map,map_input,locator}.rs`, `tools/{bake_site_covers,bake_world_map}.py` |
| Terrain, roads, ground LODs, terrain textures (the open ground's grass and earth: the swatches in `classic`, the baked `grass` and `soil` sets in `procedural`: `GroundLayers::draw_ground_at`, `assets::ground_maps`, `ground_scale`, `gt_surface`'s stock sets); Old roads (painted asphalt, the Zone's road kit) | `world/{terrain,roads,terrain_material,surface_sync}.rs` (`terrain.rs` keeps the height function, water, colours and `build_grid`'s vertex data; `gt_terrain`'s open ground draws the surface, the patches and the tile geometry), `shaders/terrain.wesl`, `src/surface/mod.rs` (the bake's entry), `tools/bake_road_kit.py` |
| Water | `world/{hydrology,water}.rs` |
| Day/night and weather; Wind; Sky & lighting | `world/sky.rs` (and `gt_atmos`), `world/mod.rs` |
| Ground fog and clouds (the pass, its library and the fog law are `gt_atmos`'s; Roadside keeps the field, the mist, the shroud and its fragment) | `world/ground_fog.rs`, `ground_fog/{field,trace}.rs`, `world/shroud.rs`, `shaders/ground_fog.wesl` (the fragment) |
| Scenery (trees, rocks, reeds, tile streaming), tree falls | `world/{scenery,canopy,tree_fall}.rs` |
| Plants (weeds, bushes, three LOD tiers; the wind's bend is `gt_atmos`'s) | `world/plants.rs`, `shaders/plant_wind.wesl` (the vertex entry and the anomalies' fold), `tools/build_far_plant_lods.py` |
| Vegetation (clusters at landmarks) | `world/trees.rs` |
| Cordons (yard, Perimeter, gates, crawl hole, belts); the weathered cordon concrete in a procedural detail (per-panel tone and stains, the baked `concrete` grain, the weather) and Weathered paints (`Weatherable`, `PlainPaint`, the swap-and-restore, `shaders/weathering/common.wesl`); the abandoned vehicles' paint and rust (`HullMetal`, the vehicle looks in `world/dressing/kit.rs` and the yard's in `world/base.rs`) | `world/cordon.rs`, `world/weathering.rs`, `world/weathering/{shared,cordon,masonry,hull}.rs`, `shaders/weathering/{common,cordon,masonry,hull}.wesl`, `world/surface_sync.rs` |
| Perimeter guns (laser scan, trespass, tracers, downed creatures) | `world/turrets.rs`, `turrets/{scan,fire,beam}.rs`, `wildlife/downed.rs`, `audio/guns.rs` |
| Sites (Harmont map, 32 scan placements, stand-ins, relief, Institute lights, Borscht windows; the buildings' weathered plaster, concrete and bitumen: `Masonry`) | `world/{sites,map,institute,borscht}.rs`, `world/weathering/masonry.rs`, `shaders/weathering/masonry.wesl` |
| Quarry ramp (haul road, `Surface::Ramp`, collision off the cut, scan cut, `tools/plan_quarry_ramp.py`); Golden Sphere's crater road (on through the Quarry rim) | `world/{quarry_ramp,ramp_cut}.rs`, `world/{roads,terrain,sites}.rs`, `shaders/ramp_cut.wesl`, `tools/trace_crater_backdrop.py`, generated `world/pillars/{quarry_ramp,golden_crater_ramp,golden_crater_backdrop}.rs` |
| Golden Sphere (hover, pool, ferrofluid, reflections and UHD scan per GPU tier) | `world/golden_sphere.rs`, `world/golden_sphere/{ferrofluid,mirror,reflection,uhd}.rs`, `shaders/{ferrofluid,golden_sphere}.wesl`, `tools/smooth_golden_sphere.py` |
| New Harmont; Railway (and the planned pylon line); Marsh props; Rocks | `world/{town,railway,pylons,marsh,rocks}.rs` |
| Guards; UN patrol; Harmont traffic; Institute carrier; Institute helicopters; Rescue helicopter (helipad, pad lights, extraction, rotor sound) | `world/{guards,helicopters,rescue}.rs`, `world/rescue/lights.rs`, `audio/rotors.rs`, `tools/bake_helipad.py`, `player/vehicle/{patrol,traffic,carrier,carrier_track,track_loop}.rs` |
| Townsfolk (New Harmont pedestrians, scientists at the Institute; their walk is `gt_npc`'s `WalkRoute`: the town's routes and pauses, the Institute door, the kerb hold and the body mirror are Roadside's) | `world/townsfolk.rs` |
| Wildlife; Mutants (and the Zone's machines, the yard's mecha stag, blasts; birds round anomaly columns, seeded walking-creature anomaly sense, Mutts' whine and bolt, other mutants' snort and keep-out, anomaly carcasses, machine wrecks and flies kept for good, their scorched and jelly looks) | `world/wildlife.rs`, `wildlife/{rig,feral_dog,movement,mutants,wary,victims,bodies,swarm,machines,downed,looks}.rs`, `zone/senses.rs`, `audio/blasts.rs`, `tools/prepare_zone_machine.py` |
| Artifact showcase; Base (hangar, props, yard vehicles) | `world/base.rs`, `base/{artifacts,props,cutaway}.rs` |
| Armored vehicle (the car's step, tyre fit, autopilot, hull test, seat and wheel pose are `gt_drive`'s; `vehicle.rs` keeps `CAR_BUILD`, the glue, the keys, the solids and the content); Galosh; Night lamps | `player/vehicle.rs`, `player/vehicle/galosh.rs`, `player/lamps.rs` |
| Anomalies (per-anomaly `Footprint` sizes and outlines; footprint queries: `AnomalyField`; `AnomalyDischarged`; the scatter bake and its appended rows; the maze's walls and their plugs, pinned; the saturation wave, its ghost classes, shimmer sizes and bolts); Nuts (landing sounds, the bald's slam); Marked road | `zone/{anomalies,field,footprint,footprint_bake,tells,tells/vapor,highlight,nuts,nuts/aim,markers,garage,bake,scatter,maze,saturation}.rs`, generated `zone/footprint/rows.rs`, `zone/maze/plugs.rs`, `audio/nuts.rs`, `tools/plot_scatter_overlay.py` |
| Zone dressing inputs (DressingLab's dumps: anomaly table, story routes, road graph, sites, cordon) | `zone/dump.rs`, `story/dump.rs`, `world/dump.rs` |
| Zone dressing (one tile index of baked models, particles and seeded environmental remains; tiers, grounding, colliders, bogs and `Mired`, stashes and `Hoard::Stash`, carried props: R, `heft`, `Hoard::Prop`, `PlacedProps`, regeneration) | `world/dressing.rs`, `world/dressing/{kit,bake,moved,particles}.rs`, `zone/{stash,carry}.rs`, generated `world/dressing/rows.rs`, `world/dressing/particles/rows.rs`, `zone/stash/rows.rs`, `zone/remains/{seeded,seeded_rows}.rs`, `shaders/leaf_fall.wesl` |
| Vehicles judged and wrecked (hull and occupant rules, `Fleet`, wreck log, placeholder, crumple, a crew stranded aboard a sunk or stuck wreck); Vehicle wreck deformation (squash, twist, sag, scorch; per-kind choice; the bends are `gt_vfx`'s, `zone/wreck.rs` keeps `choose`); the scorched and etched metal of a wreck in a procedural detail (`WreckLook`, `HullMetal::wreck`) | `zone/{hulls,wreckage,wreck}.rs`, `world/weathering/wreck.rs`, `shaders/weathering/wreck.wesl` |
| Zone artifacts (brood, tiers, the baked rows, glow, 4K swap; the reusable `Collectible` pickup and `Claimed`; the stalker's `Inventory`: slots, helpers, the death drop, U's drop and J's throw and where dropped things lie, the hangar stash locker (E), the list on I) | `zone/{artifacts,collect,inventory,dropped,thrown,locker,artifact_bake}.rs`, `ui/inventory.rs`, generated `zone/artifacts/rows.rs`, `tools/plot_scatter_overlay.py --artifacts` |
| Chapter 1 (stages, crew (Kirill walks on `gt_npc`: `StandOff`, `WalkRoute`), the full empty, clock hold, epilogue); Chapter 1 cut scenes (`CutScene`; `gt_cutscene`'s reel and letterbox, `story/cutscene.rs` the game's side; shots, the Borscht evening set, `Indoors`) | `story/{mod,crew,scene,hud,cutscene,shots,evening,borscht}.rs`, `world/indoors.rs`, `ui/text.rs`, `tools/place_borscht_hall.py` |
| Chapter 4 (legs, Arthur, the trail, orders, panic beats, death and saves, the two rules, the crater seal) | `story/expedition/`, `zone/{chapter_four,crater_seal}.rs` |
| Collision, crushing, climbing, `--dump-colliders`; the stalker's on-foot motion (`gt_collision`'s walker) | `world/{collision,crush}.rs` (pillar model and queries: `gt_collision`), `collider_dump.rs`, `player/ragdoll/collision.rs` (native local mirrors), `player/{mod,actions}.rs` (`STALKER_WALK`, the keys, the bodies, the pickup) |
| Audio (the one distance law, `Reach` and `gain`; footsteps by ground: `Footing`, `Underfoot`; ambience stems hushed by anomalies, the insects only in the Zone; anomaly voices, cues and fly buzz; the wind heard in rare spells: `spell`, `GustScheduler`; the listener's ear swap: `listener`; the clips on `gt_synth`: the `Footing` → `Surface` map in `audio/footsteps.rs`) | `audio/`, `audio/{ambience,stems,anomalies,wind,falloff,menu}.rs`, `world/footing.rs`, `zone/senses.rs` |
| Stalker model (rig, named clips, planted feet, death poses (the overlay that holds, lays and gives back a pose is `gt_anim`'s), the death clock, `DeathOutcome`, `Maimed`) | `player/animation.rs`, `player/animation/{feet,dying,death_rig}.rs`, `player/death.rs`, `tools/rig_stalker.py` |
| Zone models (the remains and ambient catalogue, stand-ins, tiers and budgets) | `assets/zone.rs`, `tools/{derive_zone_models,cut_scan_piece,build_zone_props,paint_zone_decals}.py` |
| Precompiled textures (KTX2, baked tangents) | `tools/compress_glb_textures.py` |
| RAM and GPU (UHD scans from RAM, on `gt_stream`, GPU scan budget, nearer-first prefill, `--vram`, `GpuTier` and `--gpu-tier`, `SurfaceDetail` and `--surfaces`, the GPU governor and `--target-fps`, the start-up GPU check and `--allow-slow-gpu`, CPU light clustering, unseen rigs, `--trace-frames`) | `assets/mod.rs` (`ram_fill`), `assets/gpu_scans.rs`, `gpu_scans/{streaming,vram,tier}.rs` (on `gt_stream`), `launch.rs`, `render/{mod,governor,surfaces}.rs` (on `gt_gpu`; unseen rigs on `gt_anim`), `frame_trace.rs` |
| Entering the Zone (curtain) | `ui/curtain.rs` |
| Saves (slots, format, the remains, claimed, wreck and damage lines, mark and stroke lines, the load and save menu, loading in place, autosave triggers) | `save/{mod,progress,slots,autosave}.rs`, `zone/remains.rs`, `ui/saves.rs` |
| Death splash (the beat, gray-out, titles by cause, `InGamePhase::Dead`, `Died`) | `ui/death.rs` |

Rules that hold everywhere:

- **Ground:** sample heights through the `Terrain` resource (`height_at`;
  `mesh_height_at` for the rendered surface, `water_depth_at` for traversal).
  Never hardcode ground heights.
- **Collision:** give every new solid model a `Collider` (upright `Pillar`s);
  mark fences `Unclimbable`. Regenerate `src/world/pillars/*.rs` with
  `tools/trim_tree_base.py` (rocks with `--fit`, see **Rocks**; relief and checkpoints:
  `tools/sample_landmark_ground.py`) whenever the source geometry changes, then
  fit the sites, Harmont, vehicles and props with `tools/fit_collision_pillars.py`
  (see **Collision**).
- **Imported models only:** no procedural plant or tree geometry.
- **GLB pipeline:** finish every new or re-exported runtime GLB with
  `python3 tools/compress_glb_textures.py <glb>...`, and run it last (Blender
  and glTF Transform cannot read the converted textures). Edit pipeline scripts
  and regenerate; never hand-edit a generated GLB. A `uhd/` scan then gets
  `python3 tools/split_scan_meshes.py <glb>...` (it reads compressed GLBs), so
  no primitive is over 8 MB and its upload spreads over frames.
- **Stand-ins** (`low/` site models): never ground or recenter them.
- **VRAM:** all scans at once outgrow a 6 GB GPU; dense scans stream in near a
  `StreamAnchor` and show light stand-ins elsewhere. Load streamed UHD scans
  only through `GpuScans` (`assets::uhd(path)`), never straight from the
  `AssetServer`.
- **Hangar:** never save the `parts/` kit over `medium/hangar.glb`; remeasure
  walls and pendant mounts in `base.rs` if its geometry changes; the walkway
  lines are shader constants, move them with the exhibit rows. Do not replace
  the primary showcase artifact with an LOD.
- **Keep clear:** the hangar's central aisle and the parked vehicle's bay route,
  the yard's staging area and driveway, the roads.
- **Lighting:** tune light and emissive values in physical units for the
  daytime exposure (EV 13); steer the look with the clock, `HAZE` and the
  weather rather than adding ambient light.
- **Map:** `map(px, py)` maps `doc/Roadside_map.jpg` to the world at 2.4 m per
  pixel; the M screen's sheet (`sheet_pixel`, `SHEET_SIZE`, `PAINTED_AT`) carries
  that image onto the whole world, baked by `tools/bake_world_map.py`. Harmont lies on +X of the Perimeter, the Zone on -X (`in_zone`).
  Mutants keep to the Zone; Harmont, the hangar yard and the occupied vehicle
  are safe.

## Build & Run Commands

```bash
# Development run (fast, unoptimized)
cargo run

# Development run with fast relinking and asset hot reload (the `dev` feature)
cargo dev

# Release build (playable framerates; the shipping build, ~3.5 min to rebuild the game)
cargo run --release

# Playtest build: release speed within a few percent, rebuilds in ~35 s
# (no cross-crate LTO, 16 codegen units; the binary lands in target/playtest/)
cargo run --profile playtest

# Type-check only (faster iteration than full builds)
cargo check

# Lint with project-wide defaults
cargo clippy -- -D warnings

# Format
cargo fmt

# Run tests
cargo test

# One module, or one exact test
cargo test world::base::artifacts -- --nocapture
cargo test world::base::artifacts::tests::idle_motion_bobs_and_turns_from_a_stable_rest_pose -- --exact --nocapture

# World dumps for the Julia tools (TerrainLab, RouteLab, DressingLab, MazeLab), no
# window needed: masks/ (TerrainLab's field.bin + meta.json, plus masks.bin and
# wetlands.bin), turrets.csv, routes.json, alignments.json (railway, pylon line,
# Perimeter and its ways in), anomalies.csv + zone.json, story_routes.json (both
# chapters, complete), roads.json, sites.csv, zone_props.csv and the posed
# dressing (dressing.csv, dressing_pillars.csv), the maze's spots, artifacts
# and plugs (maze_spots.csv, maze_artifacts.csv, maze_plugs.csv) in
# target/world-dump/ (or $WORLD_DUMP_DIR); see src/dump.rs
cargo test --release dump_ -- --ignored --nocapture
# The anomaly scatter (zone/bake.rs): its lattice and candidates into the same
# folder, and the appended rows into src/zone/scatter/rows.rs (append-only;
# the maze's walls from MazeLab's layout in <dump>/maze/, their plugs into
# src/zone/maze/plugs.rs, see zone/maze.rs); then draw them for review as
# scatter_overlay.png
cargo test --release bake_scatter -- --ignored --nocapture
python3 tools/plot_scatter_overlay.py --scale 2
# The colliders stream by tile, so they are dumped by the running game instead
cargo run --profile playtest -- --dump-colliders target/world-dump/colliders.csv

# Format check (CI-style)
cargo fmt -- --check

# Validate a changed GLB, before compress_glb_textures.py: the game's embedded
# KTX2 is not core glTF, so a compressed GLB always reports
# TEXTURE_INVALID_IMAGE_MIME_TYPE, IMAGE_UNRECOGNIZED_FORMAT and
# VALUE_NOT_IN_LIST for each 'image/ktx2' image, and only those are expected
npx @gltf-transform/cli validate path/to/model.glb

# Offline meshlet preprocessing of dense UHD scans (slow, opt-in feature)
cargo run --release --example meshletize --features meshlet_processor -- in.glb out.meshlet_mesh

# Update Bevy + plugins to latest compatible versions
cargo update
```

Run everything from the repository root so Bevy resolves `assets/`.

> **Always prefer `cargo check` during iterative edits.** It is several times faster than a full build.
> It cannot prove runtime WESL compilation, GLB loading, HUD layout, audio output or terrain
> LOD seams: visual, shader, asset, animation and audio changes need a `cargo run --profile playtest`
> (or `--release`) check.

### Hot reloading (development only)

Never enable these features in release, playtest or `wasm32` builds. Pass them on the command line rather than
adding them to the default features in `Cargo.toml`. `cargo dev` (an alias in `.cargo/config.toml`
for `cargo run --features dev`) turns on `bevy/dynamic_linking` and `bevy/file_watcher` together;
keep them out of the playtest build, whose FPS must match release and whose binary the playtest
scripts start without Cargo (a dynamically linked one would not find Bevy's library).

- **Assets:** the `file_watcher` feature makes the `AssetServer` watch `assets/` and reload textures,
  shaders, meshes, audio and scenes on save, with no restart. Run
  `cargo run --features bevy/file_watcher`. Only assets loaded from file paths reload; procedural
  terrain and synthesized audio are rebuilt only on restart. The WESL surface library is
  embedded from `gt_surface` (a git dependency): editing it does not hot-reload; change it in
  the template and bump the pin.
- **Rust code:** the `hotpatching` feature patches edits made inside existing system bodies (logic,
  math, constants) into the running game. It uses Dioxus Subsecond via the Dioxus CLI:
  `dx serve --hotpatch --features bevy/hotpatching`. New types, component or resource changes, system
  signature changes and newly registered systems still need a normal rebuild.
- **Fast rebuilds:** add `bevy/dynamic_linking` (for example,
  `cargo run --features bevy/dynamic_linking,bevy/file_watcher`) to cut incremental compile times.

## Architecture Conventions

This project follows idiomatic Bevy ECS. Read these before adding code:

- **Systems are functions, not structs.** Prefer plain functions over implementing `System` trait.
- **Group systems into plugins** via `Plugin` impls (`WorldPlugin`, `ZonePlugin`, `PlayerPlugin`, etc.).
  Each plugin owns its related components, resources, and systems.
- **States:** use Bevy `States` for top-level flow (`AppState::Loading` → `AppState::InGame`)
  and `SubStates` for gameplay overlays (`InGamePhase::Running`/`Paused`, toggled with Esc; `Dead` while
  the death splash runs; `CutScene::Off`/`Playing` while a story cut scene has the camera;
  `Expedition::Off`/`UnderWay` while Chapter 4's walk is on).
  Never use boolean resources for state. Pausing must never despawn the Zone.
- **Spawn objects in `OnEnter` schedules** rather than `Startup`, and despawn them in `OnExit`.
  `Startup` only loads handles (`preload_game_assets`, the plugins' `preload_*`/`load_*`
  systems). Preload every asset an `OnEnter(AppState::InGame)` path needs, or the splash
  turns Ready before that model or material exists.
- **Ordering:** systems that write local transforms of rendered children run in `PostUpdate`
  before `TransformSystems::Propagate`; use `.chain()` or explicit ordering when one system
  consumes another's changes.
- **Define components in the plugin's module** as `#[derive(Component)]` structs, with `#[require(...)]`
  for required components instead of bundling.
- **Queries:** keep systems lean and precise — filter with `With`/`Without`, use `Query` data access
  over `Commands` mutations when possible.
- **Messages** for one-shot communication (Bevy 0.20: `#[derive(Message)]`, `add_message`,
  `MessageWriter`/`MessageReader`; e.g. `Died`, `Respawn`, `CreatureSound`, `TreeBreak`). Avoid
  sending messages via resources. Scene-ready hooks are `On<WorldInstanceReady>` observers.
- **Assets:** runtime paths are constants in `src/assets/mod.rs`, loaded via `AssetServer`;
  startup handles are held in `PreloadedAssets`. `load_single_primitive` takes exactly mesh 0,
  primitive 0, material 0; use a `#Scene0` scene for multipart models.
- **Precalculate once.** Anything derivable from the assets or the fixed seeds is computed once — baked into the
  runtime files by the asset pipeline, or computed once and cached — never at every load, re-admission or frame
  (e.g. tangents are baked into normal-mapped GLBs). Where something must stay at runtime, say why in a comment.
- **Two kinds of artifact:** the hangar showcase (`world/base/artifacts.rs`) is decorative;
  the gameplay artifacts (`zone/artifacts.rs`, `ZoneArtifact`) lie in the Zone and are taken
  through `zone/collect.rs`. They share models and copy only. Don't conflate them.
- **Physics/collision:** if a physics plugin is added, declare it in Cargo.toml and keep its systems
  isolated from game logic where practical.
- **WASM support is a goal.** Keep the crate compatible with `wasm32-unknown-unknown` builds:
  no `std::thread`/`std::net` in game code, gate platform-specific code with `#[cfg(target_arch = "wasm32")]`.

### Module layout

`src/main.rs` composes Bevy with seven project plugins: `GameAudioPlugin`,
`WorldPlugin`, `PlayerPlugin`, `ZonePlugin`, `StoryPlugin`, `UiPlugin` and `SavePlugin`,
plus the template's `gt_settings` screen (through `ui::settings_plugin`) and
`gt_hud`'s keys condition.

```
src/
├── main.rs          # App entry point: default plugins + state setup
├── states.rs        # AppState + InGamePhase + CutScene + Expedition, pause toggle
├── save/            # seven save slots (files and timed/quit autosave via gt_save), their
│                    #   text format, loading in place, the danger autosave
├── frame_trace.rs   # --trace-frames columns; gt_playtest writes the CSV (native only)
├── collider_dump.rs # --dump-colliders: sweep the map, write every collider (native only)
├── playtest_aid.rs  # --place / --orders / --survey-all: stage creatures, waypoints and a full survey (native only)
├── dump.rs          # world dumps for the offline tools (ignored tests; tests only)
├── assets/          # asset path constants + startup preload handles
├── audio/           # synthesized ambience, effects, positional creature cues
├── player/          # stalker, animation, camera, orders/pathfinding, vehicle
├── render/          # renderer tuning (CPU light clustering, unseen rigs' animation)
├── surface/         # Roadside's side of the surfaces: the bake's
│                    #   entry, the pins of its shaders to `gt_surface`'s sets, the golden trace
├── zone/            # anomalies and their tells, nuts, the marked road, the Garage's
│                    #   spots, Chapter 4's hazards and the crater seal, the saved
│                    #   victim remains (remains.rs); the artifacts the
│                    #   anomalies breed (artifacts.rs, baked rows) and the
│                    #   reusable collectibles (collect.rs)
├── story/           # Chapter 1: stages, Kirill and Tender, the full empty, HUD lines;
│                    #   expedition/: Chapter 4's walk (legs, Arthur, the trail)
├── world/           # terrain, water, roads, scenery, base, sites, wildlife, weather, fog
│   └── pillars/     # generated collision and relief data (tools/trim_tree_base.py,
│                    #   tools/sample_landmark_ground.py) — regenerate, don't hand-edit
└── ui/              # splash, save menu, settings screen, curtain, death splash, HUD, tooltips;
                     #   ui/text.rs holds display strings
```

The world is rebuilt deterministically from fixed seeds and placements.
Ordinary gameplay uses its pillar queries; native avatar collision mirrors
use Avian 0.8 locally, and there is no networking. `save/` keeps the player's progress: the
`Explored` survey, the Zone sites come near (`sites` line), the clock, where the stalker, their car and (once taken)
the Institute carrier stand, the anomalies found, the artifacts taken, the map pins and pen strokes and the chapters finished, in
seven plain text slots (`saves/autosave.txt`, `save-1.txt` to `save-6.txt` under
`$XDG_DATA_HOME/roadside-picnic`, `~/.local/share/roadside-picnic`, `%APPDATA%`
or `~/Library/Application Support`), each written atomically by the template's
`gt_save` crate. The autosave writes every minute, after danger and on quitting
(a closed window too); the player saves from the
F5 list and loads from the splash's list or the pause menu (L), in place over
the running Zone. The web build keeps none. Playtests should set
`XDG_DATA_HOME` to a scratch folder so they neither load nor overwrite the
player's saves (`walk.sh` does, and enters with `--continue`); the settings
screen's own file (`settings.txt`, or `--settings FILE`) lives in the same data
folder, and a walk that keeps nothing writes none. See **Saves** in
`doc/world-reference.md`.

### Asset tiers

`assets/models/<kind>/` is split into `low/`, `medium/` and `uhd/`. Landmarks,
sites, both checkpoints and the stalker use their `uhd/` scans; the sites stream
theirs in near the view and show `low/` stand-ins built from the same scans
elsewhere. Other runtime paths in `src/assets/mod.rs` load `medium/`, with `uhd/`
used for close-up swaps (e.g. the 4K shrub GLBs in `plants.rs`, six showcase
artifacts' 4K scans within 8 m); trees show `low/` crown cards from afar.

`assets/` holds only files the game loads (every runtime path, `concat!`-built
ones included, is a string in the release binary). Unused tiers and pipeline
sources (reference boards, hangar parts, the old stalker, the soldier's
unrigged scans, eight unused artifact generations) are in
`~/Projects/agentic/archive/RoadSide-Picnic/archived/roadside-picnic-unused-assets-2026-11-22.zip`, with sha256 sums in its `MANIFEST.txt`, and in the Git LFS
history. Restore them from the repo root before re-running a pipeline that
needs them: `unzip -n <zip> 'assets/*' -d .`.

### Assets workspace

`~/Projects/agentic/archive/RoadSide-Picnic` is the **assets workspace**, or just **the
workspace**: whenever a request says "workspace", it means this folder. It holds
the Tripo generations (task records in `models/tripo-out/`, their concept and
preview images in `images/<name>-<id8>/`), every source model by category and
tier under `models/<kind>/{low,medium,uhd}/`, the reference boards and the
`archived/` zip above. Look there first for a source to build or texture an
asset from, and follow its `AGENTS.md` for where generated files go.

### Further reading

- `arch-readme.md` — runtime graph, per-frame schedule and frame lifecycle,
  coupling pitfalls, and recipes saying where each piece of new content goes and
  why ("Where new things go", then "How to add a static site model / hangar prop /
  artifact / creature / terrain feature / shader / gameplay event / bush or weed /
  gun / character type / building / environment quantity / Chapter 4 hazard or leg /
  vehicle"). Read the relevant recipe before adding such content, and keep it in
  sync with architectural changes.
- `arch-readme-detailed.md` — each subsystem's code paths end to end, with
  mermaid diagrams, constants and the why behind each design (cited to comments,
  tests and commits). Keep it in sync with the code paths it describes.
- `doc/world-reference.md` — every system's behaviour, numbers and asset
  pipelines (indexed under World reference above).
- `README.md` — per-OS system dependencies (ALSA etc.) and troubleshooting.
- `doc/` — the README's showcase video and GIF (`media/`), lore, map layout and landmark references (`harmont_zone_landmarks.csv`,
  `Roadside_map.jpg`).
- `todo-issues.md` — the work queue of defects in this repo's tooling (`tools/`,
  pipeline, build and playtest setup). Record any you find there, read it before
  using or changing that tooling, and delete an entry in the commit that fixes it.
  Game features and bugs go in `todo-new.md`; the items carried over from the
  old `doc/to-do.txt` are queued at the end of `todo-issues.md`; when an item
  added to `todo-new.md` covers one of them, delete it there in the same commit.
- `todo-new.md` — the work queue of game features and bugs, under high, medium
  and very low priority. Work it top down, and delete an item in the commit
  that finishes it.
- `todo-tripo3d.md` — the queue of paid Tripo generations waiting for credits.
  Once the credits run out (the studio credits reset on 2026-12-20), the game
  uses placeholders (reused, Blender or procedural models) and each wanted
  generation is queued there with its placeholder, prompt, recipe and credits.
- `agent-skills.json` pins the agent skills for this repo; install them with
  `python3 tools/setup_agent_skills.py` (`--source-dir` or
  `ROADSIDE_PICNIC_AGENTIC_TOOLING` for a local agentic-tooling checkout).
  The `tripo-*` skills are billable: confirm the credit plan before generating.

## Code Style

- **No `unwrap()` in game logic.** Use `Option`/`Result` handling, or `expect()` with a message
  only where failure is impossible by construction.
- `cargo clippy -- -D warnings` must pass before declaring a change done.
- Name ECS systems `verb_noun` (e.g. `move_player`, `detect_anomaly_collisions`).
- Prefer small focused systems over monolithic ones; split when a system exceeds ~60 lines.
- Keep systems generic-free unless truly needed; Bevy's typed queries are enough.
- `use` statements: `std` first, then external crates, then `crate` modules, then `super` modules.
- Comments: `//` for explanations of non-obvious logic; avoid commenting obvious code.
- All text shown to players must go through localization-ready constants/resources, never hardcoded strings.

## Dependencies

- **Bevy is the only engine.** Do not add another engine or framework.
- Plugin choices should be minimal and justified — each added crate increases compile time.
- Keep Cargo.toml organized with comments grouping `[dependencies]`.

**Template crates:** `gt_cutscene`, `gt_playtest`, `gt_gpu`, `gt_save`, `gt_sound`,
`gt_settings`, `gt_hud`, `gt_camera`, `gt_npc`, `gt_map`, `gt_collision`,
`gt_path`, `gt_stream`, `gt_terrain`, `gt_synth`, `gt_anim`, `gt_atmos`, `gt_surface`, `gt_vfx`, `gt_drive` and `gt_ragdoll` (native only) come from the rust-game-template repo, each in `Cargo.toml` as
`git = "https://github.com/bemcho/rust-game-template"` at one shared `rev`
(`Cargo.toml` is the one place the value lives; the template tags each pin
`roadside-pin-<date>[-n]`, so it stays reachable; now `roadside-pin-2026-12-11-4`).
The pin also carries `gt_anim`, `gt_atmos`, `gt_surface` and `gt_vfx` (in `[dependencies]`, not
native-only); Roadside has adopted all four, each proved bit for bit by a golden trace.
`gt_anim` owns the stalker's leg IK (`solve_two_link`, the joint turns), the stride curves and phase,
the bone roles (`BoneRole`, `RoleNames`), the leg binding and the unseen-rig freeze (`UnseenRigPlugin`,
`SeenRigs`); Roadside keeps its stances, reach and bone tables (`player/animation/`), who is seen
(`townsfolk.rs`) and the clips (`player/animation/anim_trace.rs` is the trace).
`gt_atmos` owns the clock, the sun and moon, the climate, the wind, the water on the
ground and the sky's light, with the sky's schedule (`AtmosPlugin`, `AtmosSystems::Sky`, `SkyCamera`);
Roadside keeps its numbers (`world/sky.rs`: `atmos()`), the sky's spawn, the T key's rate, the camera's
`SkyCamera` (taken off in the Borscht hall, `world/indoors.rs`) and every reader (`world/atmos_trace.rs` is the trace).
`gt_atmos` also owns the ground fog's and the clouds' law (`FogLaw`, spelled out in `world/sky.rs` as `FOG`: when the fog
gathers, how the sky lights it, how it drifts), the per-camera `GroundFog` uniform and its feed (`feed_ground_fog` in
`AtmosSystems::Fog`, from the weather, the wind, the exposure, `DenseFog` and the game's `ViewGround`), the render pass
(`AtmosPlugin::fog`: `FogPass`), its WESL library (`gt_atmos::plugin::fog::{types,noise,sample,light,layer,clouds}`, embedded
in the crate: a library edit needs a rebuild) and the plants' wind bend (`WindBuffer`, `AtmosSystems::Bend`,
`gt_atmos::plugin::fog::bend::bent`). Roadside keeps the fog field (`ground_fog/field.rs`, inserted as `FogField`), the
Zone mist and the shroud in its own fragment (`shaders/ground_fog.wesl`, which imports the library; the shroud's survey is the
crate's `FogOverlay`, the game's four lanes are the uniform's `extra`), `feed_zone_fog` (`ViewGround` and the mist's lanes), `in_ground_fog`, the
distance fog and the vertex entry of the plants; `world/ground_fog/trace.rs` and the fog rows of `tests/terrain_shader.rs`
(`fog_trace.csv`, `fog_shader_trace.csv`) are the golden traces.
The Update order for the two ground fog feeds is `OrbitCameraPlace` → `ViewPlacement` (where `place_ears`
must belong) → `feed_zone_fog` → `AtmosSystems::Fog`; both feeds still run only while Running, after the sky.
`gt_surface` owns the procedural surfaces' bake (noise, patterns, the seven stock sets, the `.npy` files), the WESL library
(`gt_surface::plugin::{noise,filter,layers,wet}`), `SurfaceDetail` and its `SurfaceKey`, and the wetness input
`SurfaceWater` with `water_stale`; Roadside keeps its materials and shaders, the maps and their encoder, the tier
policy (`render/surfaces.rs`) and `surface_water` (`world/surface_sync.rs`), which turns `gt_atmos`'s ground water into
the input; `src/surface/trace.rs` and `tests/terrain_shader.rs` hold the golden traces of the bake's files and the composed shaders.
`gt_vfx` owns the
blast's parts, kit and motion (`VfxPlugin`) and the bends that wreck a mesh (`squash`, `twist`, `sag`,
`scorch`, `Deformation`, `VertexData`); Roadside keeps who sets a blast off (`Blast`), its sound
(`audio/blasts.rs`), its order and gate (`VfxSystems` after `fell_downed`, before `pose_wildlife`, while
running), the ground (a clone of `Terrain`, its drawn surface), which bend each anomaly gives
(`zone/wreck.rs` `choose`) and the wreck lifecycle; `world/blast_trace.rs` and `zone/wreck_trace.rs` are
the golden traces.
`gt_drive` owns the wheeled body: the car's sub-step (`Wheeled::step`, `advance`: traction, steering by
wheelbase, the ford, the road, the grip grade, the slide and the fall), the four-tyre ground fit (`sample`), the
autopilot and its bend slowing (`autopilot`, `bend_limit` on a `Leg`), the hull test, the seat and its door spots and
the wheel pose (`pose_wheel`); it has no plugin and no system. Roadside keeps `CAR_BUILD` (its numbers and the model's
measure), `drive_vehicle` (keys, driver, order, camera, the solids that stop the hull), `interact_vehicle`, the lamps,
the content and the four other motors (carrier, galosh, traffic, patrol); `player/vehicle/drive_trace.rs` and
`seat_trace.rs` are the golden traces.
`gt_settings` owns the
settings file, the actions and their rebinding (Roadside declares its core actions in `player/controls.rs`: `GameAction`, `declare`, and `ControlsPlugin`, which reads `Actions` after `InputCapture`; the readers take `Actions<GameAction>`, `reserve` keeps the menus' keys off the actions and `Actions::consume` takes the place of `clear_just_pressed` for F), the window, the volume channels, the pointer's hover (`Hoverable`: a
clickable node with no cursor, `HoverItem`: which one the pointer is over,
`HoverPlugin`, `HoverSystems::Track`; Roadside's map swatches wear it), the settings screen
(`ui/settings.rs` declares Roadside's), the dialogs (`Dialog`, `DialogPlugin`: a
list of rows, the question a row asks, the cursor, the one menu key scheme and
the pointer) and the menu keys (`MenuKey`, `menu_keys`, `step`); the save and
load lists and the pause list with its quit question run on its dialogs
(`ui/saves.rs` and `ui/pause.rs` keep the rows, the words, the look and what a
choice does); `gt_save` gives the slot rows (`SlotRow`, `save_rows`,
`load_rows`) and the dates (`civil_date`); `gt_hud` answers whether a UI layer
holds the keys (`keys_on_world`, over `DialogSystems::Keys`,
`audio::toggle_mute` and `states::toggle_pause`) and keeps a floating panel off marked text
(`Floating`, `KeepClear`, `KeepClearPlugin`: the hover tooltip steps clear of the HUD's
notices and controls hint; `ui/tooltip.rs` keeps the layout and the words, `ui/mod.rs` the
gap and the open map's gate); `gt_camera` owns the orbit
camera's input (`player/camera.rs` keeps `ViewRoam`, `aim_view` and the floor it
writes); `gt_npc` steers the guards' beats, Arthur's trail, the townsfolk's routes
(`world/townsfolk.rs`: their `Npc` ignores each other and what is 3 m above or below
them, routes wait indefinitely even through intermittent blockage, a `Body` mirror
of every `Describe` and the stalker, a kerb `hold`, the pauses
and the Institute door rolled on `PointReached`) and Kirill (`story/crew.rs`: a
`StandOff` from Red in the Garage and Carry stages, a `WalkRoute` round the empty in
Lifting); Roadside keeps the motors, gaits and orders; `gt_map` owns the M map's
view, open state, wheel, arrow slide, fog of war and the survey grid, and the
player's own pins, notes and pen (`MapPlugin::marks`: the pointer's gestures, the
undo, the drawing, their save lines); `ui/map.rs` keeps the sheet and what is
drawn on it, `ui/map_input.rs` the note's and digits' keys and the presses it
hides from the game;
`gt_collision` owns the upright-pillar model and its queries, and the walker
(`Walker::step`, the stalker's motor: `move_player` builds the intent, the
limits and the posed pillars and calls it) (`world/collision.rs` keeps
`STEP_HEIGHT` as `PILLARS`, `Weight`/`Crusher`/`Unclimbable` and the pillar-file
tests; `player/{mod,actions}.rs` keep `STALKER_WALK`, the keys, the bodies and
the pickup); `gt_path` owns one mover's trip search and waypoint order, which
Roadside calls `MoveOrder` and runs on the crate's default rules
(`player/{path,orders}.rs` keep what fills the grid, which solids a route sees,
the click, the markers and the motors);
`gt_ragdoll` owns the stalker's ragdoll body: its parts and joints, the bounded
hit, rest, the get-up and its ground fit, on the crate's humanoid and default
rules (`player/ragdoll/` keeps the knockdown lifecycle, the collision mirror,
the impacts, where the stalker may stand and the vehicle back-off; the lab is
`player/ragdoll_experiment/`); `gt_stream` owns the books of big models on the GPU
(`GpuScans` is its `StreamedModels`, `ScanTraffic` its `StreamTraffic`), the live
VRAM budget, the held-back glTF loads, the paced upload, residency and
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
fire, the rotor loop, the wind's gust one-shots with their `GustScheduler` and the menu's `menu_tick` and
`menu_confirm`; Roadside keeps its creature, anomaly,
nut and ambience content, every playback rule and the `Footing` to `Surface` map (`audio/`), and
`audio/clip_trace.rs` is the golden trace of every clip and of the scheduler's events (the menu's two clips
are rows appended at the end of its fixture). Every one-shot clip leads with `gt_synth::primed`'s 512 silent samples
(`PRIME_SAMPLES`; the crate's one-shots carry it, Roadside primes its own: the nuts, `wing_rustle` and the wind's gusts),
so Bevy/rodio plays all of it at the right pitch; loops (`seamless`, `engine`, `rotor_loop`, the ambience stems) are never
primed.
`gt_settings` also says when a menu's focus moved (`MenuMoved`, from its dialogs and its settings screen) and plays it
(`MenuSounds`, `MenuSoundPlugin`, `MenuSoundSystems`): `audio/menu.rs` registers the two clips, puts the plugin on the
effects channel and holds `MenuSoundSystems` while `AudioMode` is `Muted`; the lists that do not use the crate's
key scheme write `MenuMoved` themselves (`ui/inventory.rs`' `choose_thing`, `ui/map_input.rs`' `tick_pen_colour`). `gt_sound` is `ears` and the distance law's curve (`gain_with_floor`; `audio/falloff.rs` keeps the `Reach` classes and the 1 m floor).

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

## Testing

- Unit-test pure logic (artifact pricing, inventory weight, anomaly damage formulas) with `#[cfg(test)]` mods.
- Integration smoke tests: spawn the `App` with plugins and step the schedule manually.
- No snapshot/golden tests for graphics.

## Git Workflow

- Commit messages in imperative mood, e.g. `add stalker movement system`.
- One logical change per commit.
- Do not commit `target/` or local asset dumps (see `.gitignore`).
