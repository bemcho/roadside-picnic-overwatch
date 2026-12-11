# World reference

Per-system reference for Roadside-Picnic: what each system does, its measured
numbers, and the asset pipeline that rebuilds its models. `CLAUDE.md` indexes
this file and keeps the rules; read the section for a system before changing
it, and update it in the same change.

## Tactical view

The game plays from a strategy-scale camera (`src/player/camera.rs`): zoom runs
6 m to 4.6 km, the far plane, sun shadow cascades and distance fog follow the
zoom, and the low cotton fog thins out above ~140 m so the map overview stays
readable. The camera's `ViewFocus` (the audio listener `Ears`) also becomes a
`StreamAnchor` while zoomed under 250 m, so roaming streams collision, plants,
ground LODs and walls around the view as well as around the stalker.
`detail_range` adds `STRATEGY_REACH` (75 m) to every detail range for the raised
camera. The hangar's roof and upper walls are cut away (`base/cutaway.rs`,
`shaders/cutaway.wesl`) while the camera or its focus is over the hall and the
camera is within 120 m of its focus (`CUT_ZOOM`); zoomed out further, the
hall shows whole.
The hangar's pendant lamps and cords (`RoofFixture`) hide with the roof.
Hover descriptions (`ui/tooltip.rs`) pick, in order, a `Describe`d entity
(creatures, the car, exhibits), a site/building outline, then the named ground
(`world/places.rs`: water from the hydrology profiles, quarry, bald hill, yard).
The hall's own balloon is withheld while the stalker stands inside its
horizontal footprint (`places::inside_hall`; X 821–859 m, Z -134–-92 m,
inclusive, matching the cutaway bounds rather than literal enclosure; it
includes some ground beyond the doorway and roof edge, with no height test).
`ui/tooltip.rs` uses the table `HIDDEN_WHILE_INSIDE`, today the hangar alone.
The things inside it (the exhibits, the locker, the car, the loose props)
keep their tooltips, another building's is never hidden by the rule, and from
outside the hall names itself as before. The rule is a table, so a building
added to it hides its own balloon from inside.
With the map closed, the hover box (`gt_hud`'s `Floating` panel, over the
`KeepClear` HUD text) is clamped to the window and stays
at the pointer when it clears the visible prompt, notice and controls-hint
text (including shadows). Otherwise it moves to the nearest clear position,
preferring an 8 logical-pixel gap where room allows. It can fit beside or
between notices without moving them. If no on-screen position clears all
that text, the hover box is hidden for that frame and tries again on the
next; it returns to the pointer when there is room. This protects only
against tooltip occlusion: the HUD texts themselves can still overlap at
640×360 logical pixels. Anomalies have none, found or not: the stalker reads
them from their tells and his map. While the map is open, the pointer on its frame is the map's: the
description steps aside there (`tooltip_steps_aside`, over the frame's own
laid-out rectangle, `map::pointer_over_frame`) and off the frame, on the dark
bands round it, the world shows as it always did. A pin's own note and the
map's hint line are the map's writing, not this panel's, and stay.
The stalker surveys an `Explored` grid within 150 m as they travel.
Harmont, the stalker's home side of the Perimeter (from the wall's 32 m
column east), is surveyed from the start and in every loaded save, so only
the Zone begins unsurveyed. The native playtest aid's `--survey-all` fills every
cell of that grid, so a walk can judge the map's whole sheet by eye; the shroud
lifts with it, and the map's site covers, which follow `SitesFound`, stay. It
also turns saving off for the run (`save::SavesOff`): no save file — the
autosave, an F5 slot or F12 — records the fixture survey, though the run still
loads the save it started from.
Unsurveyed ground lies under a shroud (fog of war, `world/shroud.rs`): the
ground fog pass, drawn after the sky, covers it and the fog over it with
opaque, slowly drifting black smoke from a mask texture of that grid (one
texel per 32 m cell, its edges softened and wobbled), so nothing of it shows
from any height (the clouds still float over it), and `cull_shrouded`
drops every other entity standing wholly on it from the cameras' and the sun's
visible lists after Bevy's own culling, so it costs no draws or shadow passes.
Bevy refills those lists every frame, so the filter runs every frame too: 0.24-0.43
ms on a Zone walk and in the hangar yard (most entities stand on surveyed ground
and cost one cell read).
Esc pauses the game: a list (`ui/pause.rs`, a `gt_settings` dialog in Roadside's look) of Resume, Save, Load, Settings and Quit (no Save or
Load on the web, which keeps no saves), moved through with Up/Down and picked with Enter or
a click. Settings opens the settings screen (`ui/settings.rs`, through `gt_settings`) over the
paused game: Display, Audio (Master and Effects) and Graphics, its volumes live and written at
once while the display, the preset and the bindings wait for Apply (its Controls tab lists the core actions of `player/controls.rs` in three groups, On foot, View and In a vehicle; foot and vehicle movement can share keys, but all other actions conflict with both groups, and a swap is allowed only when the resulting bindings are valid; fixed menu, modifier, Chapter 4 order and testing keys, digits, and the three main mouse buttons are reserved and cannot be bound, except that 2 remains available only for forward roll and 3 only for back roll); Esc closes it to the pause
list without resuming. While it is up the pause list's words and buttons, and the start screen's
list when it is opened from there, are hidden under it from the frame the screen opens and come
back as they were, the row that opened it still lit, on the frame it closes; the pause's dim
behind stays. Quit asks first, starting on Cancel (Left/Right, then Enter; or a click: the primary button's, as in the settings screen, and the pause list takes it in `Update`, a frame after the press; the save and load lists too take only the primary button, and the pause list holds still under them), and its
Quit autosaves and exits. Cancel or Esc there returns to the list. Every dialog of
Roadside's own (the save and load lists, the pause list and its question) is a `gt_settings` dialog with the one menu key scheme, and the one with the highest `z` has the keys and the pointer (the save list's 20 over the pause list's 16); the map keeps its own. Native automated walks
can use F12 to autosave and exit when launched with `--agent-playtest`.
V (or F7) lifts the shroud for testing. The bottom-left controls hint (`ui/text.rs::controls_hint`) names every key without a prompt of its own, by mode: on foot adds G, R, I (U, J), driving drops them, Chapter 4's walk adds X and Z; a new key goes there. It stands aside while the map is open (`hide_hint_under_map`), whose own hint line (`text::MAP_HINT`) takes that corner, and returns the frame the map closes; only the map moves it, so the pause menu, a cut scene and the splash keep their own behaviour. The centre-aligned vehicle prompt, rescue panel, Saved and Taken notices (`ui/mod.rs`) share one bottom-centre flex column, in that bottom-to-top order. `layout_bottom_hud` runs after the text/timer systems and before visibility propagation and UI preparation; blank prompts and expired notices use `Display::None`, so neither their text nor their margins occupy a slot. The controls hint stays bottom-left: the column begins at max(14% of the window height, 136 px), above the unwrapped six-line Chapter 4 hint (12 px + 6 × 16 × 1.2 = 127.2 px from the bottom) at the reference sizes. At 640×360 logical pixels (200% scaling at 720p), the eight-line wrapped on-foot hint can overlap the rescue menu and notices; the fixed reservation is a known limitation tracked in `todo-new.md`. Gaps are at least 8 px, with responsive margins preserving the previous one-entry composition when all four boxes show. At 1280×720 the reference bottoms measured upwards from the window edge are 136/170.4/244.8/280.8 px (vehicle/rescue move up by 35.2/33.6 px to clear the hint; Saved/Taken keep their old positions); at 1920×1080 they are 151.2/205.2/367.2/421.2 px, unchanged. Positions equal the old fixed offsets only in that all-four-visible reference composition (subject to the 720p hint clearance); an absent box moves the boxes above it down to close the gap, and a box shown alone sits at the column bottom (136 px at 720p, 151.2 px at 1080p). Any additional lines, including lines wrapped to fit the box width, push all visible boxes above them upwards, including a nine-entry rescue menu (ten lines with its title) alongside both notices. The notice texts and independent timers (2.5 s Saved, 3 s Taken) are unchanged. Layout regression tests inspect the actual Bevy text-node rectangles at both window sizes, including a four-line Taken notice, a rescue menu or Saved notice alone, and notices wrapped by a narrow box width; they require clearance and window bounds. M opens the Harmont map (`ui/map.rs`):
the world map sheet (`textures/ui/roadside_map_world.png`, see below) with the stalker's
marker, opaque near-black smoke over unsurveyed cells and a few birds wheeling over it.
Only the stalker's own acts find an anomaly for the map (see below; a death in it, a thing they threw or laid coming down in it, or their passage through it: `find_passage` tests the path travelled since the last frame against every `Footprint` through `AnomalyField::swept`, on foot or in the hull of a vehicle they drive while it is under way, including autopilot, click orders and the final braking step, but not in a parked car, a wreck, one slung under the helicopter, or the cobweb's footprint, and not across a jump such as a load; the passage is not an anomaly going off, so `Anomalies triggered` ignores it); every `Found` anomaly is pencilled on it by hand (`pencil_found`, `MapPencil`): a
wobbly graphite loop (one 64 px image drawn once, `pencil_loop`, turned per anomaly)
missing the true centre by a fixed per-anomaly 3-8 m (`pencil_mark`, `lattice_hash`
of its index, so the same across loads), sized to its reach rounded loosely to 5 m
(×0.8-1.3, never the exact footprint; 16 px at least), with the kind's name
(`text::ANOMALY_NAMES`). The marks lie under the fog, so ones on unsurveyed
ground stay hidden; they are redrawn as the map opens or a find changes, and
a load that unfinds one rubs it out. They follow `Found`/`Discoveries` (the
`found` line). **What finds an anomaly** (`Found`, which only the map and the
save read; no tell, hover or order depends on it): the stalker's own death in
it (`anomalies::find_killer` reads `Died` for `Who::Stalker` with a
`Cause::Anomaly` index; a cobweb's `Cause::HeartFailure` finds nothing, for
the stalker dies elsewhere and the game never tells the cobweb's part, test
`the_stalkers_death_in_an_anomaly_finds_it`; `anomalies::record_finds` runs
it before `record_found` in the Running chain, so the killer is on the
`Discoveries` list the frame of the death and a Chapter 4 retry keeps it, test
`the_killer_reaches_the_discoveries_and_survives_a_retry`), a nut they threw
(G, `nuts.rs`: it finds any kind it lands in, reacting or not, test
`a_nut_finds_every_kind_it_lands_in_and_none_it_misses`), a thing they threw (J, or R with a stone, `thrown.rs`), or laid
down (U, or R's put-down, `carry.rs`/`dropped.rs` through the `Landed` message
and `thrown::find_by_landing`) that comes down in it, or their own passage
through it (`anomalies::find_passage`: the path travelled since the last
frame, on foot or in the hull of a vehicle they drive while it moves, the
cobweb excepted, test `a_driven_moving_hull_finds_it_and_a_parked_wrecked_or_slung_one_does_not`).
The path has to enter the anomaly's vertical reach. The galosh at cruising
height can pass above a low anomaly without discovering it.
Walking close, without entering, finds none,
and neither do the `obvious()` kinds at the start, a Mutt's or machine's
death, a wrecked car (`hulls.rs`), a ghost's shove or a crew member's or
Arthur's death (tests `the_stalkers_death_in_an_anomaly_finds_it`,
`a_crew_members_or_other_death_finds_nothing`,
`nothing_is_found_at_the_start_or_by_walking_close`,
`a_drop_inside_an_anomaly_finds_it`, `a_prop_put_down_in_an_anomaly_finds_it`,
`a_landing_in_an_anomaly_marks_it_found_and_discharges`). **Sites:** the
painted map shows every site, so each Zone site's painted icon and name wear
a smudge of smoke (`MapSiteCover`, one node per row of `world::SITE_COVERS`,
under the pencil and fog layers, lifted by `cover_sites`; the rectangles in
map pixels were measured once from `doc/Roadside_map.jpg` by
`tools/bake_site_covers.py`, which writes `src/world/site_covers.rs`; a site
the map paints nothing for has no row and no cover; the Golden Sphere has two
rows, its icon and its name, and the Marsh three (its wide patch, the end of
its name, and the "p"'s descender) and the Railway two (its upper and lower
words, split so the Ridge's contour band beside the upper one stays clear); the test
`every_site_cover_names_a_zone_site_and_lies_on_the_map` keeps the index keys
honest) until the stalker has
come within `SITE_REACH` = 10 m of the edge of the circle of radius
`half_meters().max_element()` round the site's model (`world::SitesFound`,
`places::find_sites`, index among the landmarks; `sites::zone_spots`, worked
out once). A Chapter 4 retry keeps the sites the fatal try came near
(`save::retry`).
**The base map's own marks stay** (user ruling 2026-12-05): a cover hides a
site's icon and name, never the map's own art, so the "Meat Grinder" label and
the yellow lightning triangle at the quarry rim (Chapter 4's annotations, which
name two anomalies and sit with the red story route), the lettering "THE
QUARRY" and the Ridge's painted peaks and foothills are painted from the first
frame. The bake script holds their rectangles in `AUTHORED_MARKS`, derives the
Ridge's mountain art from the jpg itself (the ink below grey 200 with the red
story route left out, dilated 1 px and labelled, 17,125 ink pixels in its five
region boxes); everything inside the drawing's region is art by default, less
the sheet's printing -- the one connected
border/road/swamp-outline/crater network longer than 300 px, and the railway as
its own long thin line -- dropped by those rules (3,085), the printed matter cut
out by position -- the Marsh's label area and its icon, the marsh's reed symbols
above that label, the compass and its N, the legend frame, the crater rings and
THE QUARRY's lettering (1,121) -- and each painted site's label, which is not
art: its own ink components, glyphs with a one-pixel anti-aliased rim (1,503),
leave **11,416 art pixels**, and the script refuses to write a table whose
rectangles leave a
pixel of that art outside them or whose covers hide one or come within 4 px of
one (it prints the art's size, the uncovered count with the nearest box, and
each cover's hidden count and margin). The labels are cut by their own ink components, not by a
box drawn round a letter: exactly three pixels of the whole map lie on a glyph's rim beyond a
measured box (the "p" of "Swamp" at x 917) and `LETTERING_RIM_PIXELS` pins them, so any other
label ink beyond its boxes -- a stroke that joined a glyph, or a moved label -- stops the bake;
no mountain ink coincides with a glyph and there is no lettering-wins box and no loss cap.
The same rectangles and the measured lettering boxes go into
`src/world/site_covers.rs` (test only) so the gate catches a hand-added cover
that smokes one of the marks over
(`no_site_cover_hides_an_authored_base_map_mark`) or a cover trimmed so the end
of a painted name shows (`every_painted_site_label_lies_inside_its_cover`).
The Ridge's drawing runs from the "Hills / Ridge" label down to the drawing's
last strokes at y 698 and from the swamp's bold boundary line west to x 730 (the
region's west edge steps 862, 843, 820, 730 along that line, so no straight edge
cuts a stroke; the north box keeps its old x 862 edge), so that mark is eight
rectangles that tile its
ground round the Railway's two covers (885-960 by 340-365 over "Railway" and
858-977 by 365-386 over "Embankment"; the split frees the Ridge's contour band
beside the upper word, whose strokes run down past it to (980, 357) and hold a
rectangle of their own, 966-981 by 340-365), the Marsh's three (the wide one
over the icon
and name and two tight ones over the "mp" and its descender: one box would
either leak the name or smoke the foothill hachure at x 919-942, y 528-536,
whose nearest stroke stands 2 px from the "p") and the compass rose's top-left
corner, every box keeping a 6 px guard beyond the art on its west and south
edges. That protected drawing's ground also holds some swamp reeds and
railway-side drawing the contract's wording ("the peaks, the hill body and the
foothills") does not name: they are protected conservatively, off every cover,
and no cover is forced to move for them.
`the_cover_probes_a_review_showed_are_caught` pins the ten cover probes and
`every_ridge_rectangle_reaches_the_edge_it_protects` each rectangle's four
edges (so narrowing any one of them fails), while `bake_site_covers.py
--self-test` replays all 23 probes on the jpg. The fog
of war still hides whatever the stalker has not surveyed: these marks are
painted, not revealed.
Harmont's sites and the hangar are never covered. Tests
`a_zone_site_shows_within_ten_metres_of_its_edge`,
`harmont_and_the_hangar_are_never_covered`,
`an_old_save_shows_the_sites_in_its_surveyed_cells`. Tests
`a_pencil_mark_is_a_guide_not_a_guarantee`,
`found_anomalies_are_pencilled_and_rubbed_out_when_unfound`. Passage tests
(`zone/anomalies.rs`, `zone/field.rs`):
`a_path_across_a_small_anomaly_between_two_frames_finds_it`,
`a_driven_moving_hull_finds_it_and_a_parked_wrecked_or_slung_one_does_not`,
`the_cobweb_is_left_out_of_the_passage`,
`creatures_and_the_crew_passing_find_nothing`,
`a_jump_a_respawn_or_a_change_of_ride_is_not_travel`.
Only what the stalker has found is on the map: the pencil follows `Found`, the
site covers follow `SitesFound`, the fog follows `Explored`, and K's highlights and artifact rings are world gizmos
the map never reads.
**The sheet** (`world/map.rs`, `tools/bake_world_map.py`): the painted map covers
only 3.2 x 1.7 km of the 3.44 km square world (the audit: all 32 sites, the
Chapter 1 and 4 routes and the crater road lie inside the painted frame; beyond
it lie the northern and southern 0.9 km of the world, ~306 of the 732 scatter
anomalies, the Perimeter and the railway on to the world's edge, and the
strips 105 m wide at the east and west edges). The sheet is one baked 1440 x
1440 px image (RGBA8 in VRAM: 8.3 MB, no mips; PNG 2.4 MB in LFS) at the painted
scale of 2.4 m per pixel, the world origin at its middle (`SHEET_SIZE`; `sheet_pixel`
and `sheet_world` convert, `map`/`map_pixel` still speak painted-image pixels,
carried over by `PAINTED_AT` = (15, 337)). The painted image lies on it untouched
(the script asserts it); outside the image's rectangle the script draws the
ground from the game's own terrain dump in the paper's ink: contours every 10 m
(a stronger line every 50 m), a faint hill wash, water, roads, the railway's double line
and the Perimeter wall's bar carried on to the edge, and a ruled border at the
world's edge. Rebake after a terrain change: `cargo test --release dump_masks
-- --ignored`, then `python3 tools/bake_world_map.py`. The fog texture is 108 x 108
(one texel per 32 m survey cell over the sheet); the survey (`Explored`) and the
saves already spanned the whole world, so old saves load and show what they
showed. The birds circle over the painted part, the site covers' baked boxes
(painted pixels) are offset by `PAINTED_AT` when their nodes are spawned.
The frame, view, open state, wheel, arrow slide and fog are `gt_map`'s,
configured in `ui/map.rs` (`map_plugin`); `dress_map` hangs the game's own
layers on its nodes. The wheel zooms the map around the pointer (`MapView`, a
centre as a share of the sheet; zoom 1.0, the default view, is the painted map
filling the frame as before; out to `ZOOM_MIN` = 768/1440 = 0.53, the whole
world fitting the frame's height, the narrower sheet then centred on the dark
frame; in to `ZOOM_MAX` 4, a quarter of the painted map's width; 1.3x a notch)
and the four arrows slide it anywhere on the sheet; a left drag on the sheet no
longer slides the view, it draws with the pen (see the pins paragraph). The
arrows slide it (the crate's `KeySlide::arrows`): half of the visible sheet a second, three times that
with Shift, a diagonal covered at a straight slide's speed across the frame (its
two axes normalised first, so a corner is not 1.4x faster), at every zoom and
clamped to the sheet's edges, so an axis the
sheet already fills does not slide at all (the whole world in view slides
nowhere). The frame's delta is capped at 0.1 s, so a
one-second hitch cannot throw the view across the world, and a step that would
not move the view writes nothing, so an idle map redraws nothing. The slide runs
in `Update` in `MapArrows`, right after the M toggle and the crate's open or
close (`add_map_keys`), so the toggle, the slide and the camera's roam all
read the open state settled in their own frame: the frame the map opens slides,
the frame it closes roams, and no frame does both or neither. The set stands
down for a whole cut scene (`MapArrows.run_if(in_state(CutScene::Off))`,
`ui/map.rs`), the frame a scene begins included, and the pause-and-resume frame
within one too: `begin_cutscene` takes the entry frame's input, but not the
frame a pause resumes, where the scene's `PreUpdate` swallow has not run either,
so a held M or arrow could otherwise reopen and slide the map that
`OnEnter(CutScene::Playing)` had just asked to close. It does
nothing while a note is being typed (the keyboard is the note's). It takes no key at
all: nothing else reads an arrow's `just_pressed` while the map is open in
`Running` (the roam reads the hold and is gated; the save and load menus open
only outside `Running`), so the map never touches `ButtonInput` and a press
meant for a menu cannot be swallowed. The
camera's own roam stands down behind the open map
(`gt_map::map_closed`, the `OrbitCameraPan` run condition in
`add_camera`) and is ordered
after the same `MapArrows`, so a held arrow
slides the map and never also pans the camera; the roam's own keys (P, C), the
middle drag and the edge panning wait with it, and closing the map with an
arrow still held roams from where the last slide stopped. The hint line under the map
names it (`text::MAP_HINT`, "M: close | wheel: zoom | arrows: pan | 1-5: ink | drag: draw | Bksp: undo | RMB: pin/erase",
90 glyphs, about 864 px of the frame's 1030 px at 1280 x 720 at the 9.6 px a glyph the earlier line measured); it is the map's
own, and the HUD's controls hint stands aside under the open map, so the two
never print over each other. The whole map is one sheet
inside the crate's clipping frame (`FullMapFrame`), which the crate sizes and
slides, so the marker, fog, pencil loops, birds and pins stay aligned; the loops
scale with it (16 px at least), text and pins keep their size. While the pointer
is over the open map it owns the wheel and the clicks (`gt_map`'s `MapSystems::Input`:
its `follow_marks`, its wheel zoom, then its `press_marks`, in `PreUpdate` after
`InputSystems` and after `UiSystems::Focus`; the crate clears nothing, so
`map_input::hide_map_press` hides what the map took, after the set): the camera does not
zoom and the click gives no order; while no note is open, the map consumes
top-row digits 1–9 in the same pass: 1–5 select the pen, and none reaches
the stalker's rolls or the rescue menu. Captured digits stay consumed until
their physical `KeyboardInput` release, even after the map closes; OS repeat
presses cannot start a roll or a rescue command. A release the window
never delivered (Bevy skips its synthesized releases when focus returns in
the same batch) is forgiven by the next non-repeat press of that digit, which
starts a new hold and belongs to the game once the map is closed. With a note open,
`map_input::capture_note_keys`
(chained right after it) takes every key press for the note and clears them with
`reset_all`, so the game sees none of them, and the pointer is the note's too:
a drag or a stroke already in flight stops when a note opens over it (it is
dropped where the click opens it, not paused, so keeping the note with the
button still down - or keeping or cancelling it in that same frame - hands back
neither a drag nor a half-drawn stroke), and a press starts none until the note
is kept or dropped. The player's own pins (`gt_map`'s `marks`: `MapPins`,
at most `PIN_CAP` = 64): right click on the sheet (not in the black bars either side of it when zoomed out: `on_sheet`
drops, hits and clamps a drag to the sheet) drops a
pin (gt_map's `look.rs` `pin_image`: a sky-blue cross on a near-black diamond plate, the diamond so
shape as well as hue says pin) and opens a one-line note (up to `gt_map::NOTE_CHARS` =
40 characters; Enter keeps, Esc drops the pin, Backspace; the keyboard is the
note's while it is open, so every key types or does nothing (I, U, J, G, M, WASD,
Q, N: none opens the list, drops, throws, boards or closes the map), and Esc cancels
the box and does not pause; the capture runs after the click handler, so keys that
reach the game in the very frame the click opens the note are the note's too); right click on a pin rubs it out, a left drag on one
moves it (the left button's release is read from the button events, since hiding
the press from the game also clears `pressed`; that is what had stopped every drag
after one frame). A note is 17 px (`NOTE_SIZE`) bright near-white fill
(`NOTE_FILL`) over a thick near-black keyline (`KEYLINE`, eight offset copies of
the text, since a `TextShadow` draws one; all nine copies share one layout and
are shifted onto their offsets by `UiTransform`, which does not affect wrapping,
so a long note wraps on the same word in its outline as in its fill). Notes
are measured against the visible inner frame (maximum width = frame width
minus two 4 px `NOTE_EDGE` margins, with a one-em minimum for tiny frames),
wrapping on words or characters. Before UI layout in PostUpdate, the crate's `place_notes`
uses the preceding layout's frame and label sizes and `note_origin` to position
all nine copies to the right of their pin if they fit, otherwise to its left
or clamped in both axes. A note at the bottom lifts above the pin; if its
wrapped height exceeds the frame, it starts at the top and the excess is
clipped. Each copy's persistent `UiTransform` is the placement plus its
immutable keyline offset, updated only when different; Bevy's layout builds
the global transform from it. Panning and resizing reposition existing labels
without rewriting idle transforms; a resize lags by one layout frame, and a
changed wrap settles on the frame following its measurement. Off-frame pins
hide their notes. A note lies one layer
above the whole map overlay (the overlay's own 10 plus
one), so the palette's swatches in the frame's bottom-left corner - chrome at
the overlay's layer - can never hide it; a left press on a swatch is still the
swatch's (`swatch_at` runs before a pin or the pen), and a note is glyphs with a
keyline, not an opaque plate, so a swatch under one is still seen and clicked.
The crate's `draw_pins` redraws only
when the map opens or the pins or the open note box change, and nothing else
marks them on an idle frame: `capture_note_keys` takes the draft mutably only
when a key press arrives (its `reset_all` stays unconditional while a note is open, and it drains the
`KeyboardInput` queue even while the map is closed to catch digit releases) and a drag held
still writes neither the view nor the pin, so an idle open map rebuilds nothing.
A found anomaly's pencilled name (13 px, `PENCIL_NAME`) wears
the same two tones, but it is drawn in the pencil layer under the fog, so it
shows over surveyed paper only and the smoke hides it elsewhere, where notes and
pins lie above the fog and read there. The map's own marks and names share one
colour-blind-safe palette, defined once in `ui/map.rs` after Okabe and Ito's set
(the keyline, the note fill, and the pin's sky blue `PIN_FILL`); a test measures
the pair at a sampled pale stretch of the paper and at the fog: one of a mark's
two tones stands at least 7:1 off each under the ordinary eye and under
protanopia, deuteranopia and tritanopia
(`a_note_and_a_pin_read_on_the_paper_and_the_fog_for_every_colour_vision`, with
Machado, Oliveira and Fernandes' 2009 matrices), it asserts the polarity too
(the fill bright, the keyline near-black, so the old dark ink on a pale halo
fails it), and another pins why one tone alone cannot do it
(`one_tone_cannot_read_over_both_so_a_mark_wears_a_fill_and_a_keyline`). That is
the promise at those samples, not at every tone the painted map carries: a
background midway between the two tones on the contrast-ratio scale is the
worst case, where neither tone reaches beyond the square root of the
fill/keyline contrast, so it reads 4.21-4.22:1 for a note and 2.83-3.07:1 for a
pin (a review's measurement over the whole painted map), against 17.7-17.9 (a
note) and 8.0-9.5 (a pin) for the pair itself. Pins may stand on unsurveyed
ground (they lie over the fog) and reveal nothing. They are saved (see Saves,
`mark` lines) and a load in place restores them; a full map says so in the hint
line. The player's own pen (`gt_map`'s `marks`: `MapPen`, `MapStrokes`): a left
press on the sheet (not on a pin, a swatch or the black bars: any of those takes
the click) starts a stroke in the pen's colour - only a press whose button is
still down in that frame, so a press and release delivered together start
nothing - a drag draws it, and the release
keeps it. Five swatches at the frame's bottom-left (`SWATCH` 24 px, 6 px apart)
or the keys 1–5 in the same order choose the colour, one of Okabe and Ito's bright set (`MarkSettings::inks`:
orange #E69F00, sky blue #56B4E9, bluish green #009E73, yellow #F0E442, reddish
purple #CC79A7); the chosen one wears a 2 px near-white border and a 2 px
keyline ring, and the choice is a resource (`gt_map::MapPen`) kept across the
map's open and close and not saved. The pen adds a point only when the pointer
has moved `PEN_SPACING` = 4 logical px on screen (converted to metres through the
view at the current zoom), simplifies the stroke on release to `PEN_SIMPLIFY` =
1.5 px at the release zoom (Ramer-Douglas-Peucker over the world metres), drops
a stroke of fewer than two points, and stops at the caps: 64 strokes
(`gt_map::STROKE_CAP`), 256 points a stroke and 4096 in all, a stroke
that reaches a cap ending there (the button must be released and pressed
again). Strokes are polylines in the world's metres, so zoom, slide and the
sheet's own extension keep them aligned: they are drawn as children of the
sheet's ink layer (`gt_map::MapInkLayer`, between the fog and the birds), one rounded bar a
segment, `stroke_px(zoom)` 3.2 logical px thick at the painted map and 4 at
`ZOOM_MAX` - about half the marker the pen first drew; the display scale
multiplies it, so the bar is about 5 to 6 physical px at the walk's 1.5x - each
with a 1 logical px near-black keyline, the smallest that always draws: the UI
rounds each border edge to a whole physical pixel, so a half-pixel keyline would
come and go with where the bar sits. The fill is what the two keylines leave of
the bar, a whole pixel at the painted map and 2 at the closest zoom, and the law
keeps the bar at or above 3 px down to `ZOOM_MIN` so the keyline never eats the
fill whole; the fill is what reads over the fog, the keyline what reads over the
paper, measured by
`the_pens_five_colours_are_distinct_and_read_on_its_keyline` (every pair at
least ΔE76 15 apart under the ordinary eye and the three dichromacies; each fill
at least 5:1 off the keyline and 4.5:1 off the fog; the keyline 8.48:1 off the
sampled paper). A segment shorter than a pixel on screen is skipped, so the
caps can ask for at most one node a segment (at most 4096 - 16 = 4080: 16 is
the fewest strokes that can hold 4096 points at 256 a stroke), and in
practice fewer. `draw_strokes` rebuilds only when a stroke changes, the map
opens or the zoom or the frame's size changes, never on a slide or an idle
frame; the stroke being drawn is shown live, rebuilt as it grows. A right click
within `STROKE_REACH` = 8 px of a stroke rubs it out (`stroke_near`, a
point-to-segment distance in screen pixels; a pin within its 11 px wins), and
Backspace undoes the last stroke while the map is open and no note is open (a
note owns Backspace, and no other system reads it). The gesture is one small
state machine (`gt_map::Pen`): every end - the release, the map closing, a
note opening, the pointer leaving the sheet, the pointer leaving the window or
the window losing focus (`CursorLeft` and `WindowFocused`, since Bevy
synthesizes no release for a button let go outside it), a pin or stroke rubbed
out, the caps, the pause menu, the death splash and a cut scene (`end_pen` in
`Update` right after the M toggle, `map_input::end_pen_stroke` on the `OnEnter`s) - commits
the stroke if two points survive and drops it otherwise, and a held button never
resumes it. Strokes reveal nothing and give no order; they are saved (see
Saves, `stroke` lines) and a load in place restores them. The pins' and the pen's logic and gesture tests are
`gt_map`'s; Roadside's tests are in `ui/map.rs`, `ui/map_input.rs` (the keys and
the hidden presses) and `ui/map_trace.rs` (the golden trace of all of it).
K (`zone/highlight.rs`, state `Highlight`, like V's `Shroud`) highlights every
anomaly, found or not, for testing: its true footprint (a linked bolt's whole
gap included, `footprint_outline`) as a glowing gizmo line 0.15 m over the
ground and its kind's name over it (UI text projected each frame). The lines
sit at the near plane (`depth_bias` -1), so the fog pass marches nothing in
front of them and they show through hills and weather; only the shroud hides
them while the camera itself hangs over unsurveyed ground. It finds and saves
nothing (test `k_highlights_every_anomaly_and_k_again_clears_them`) and goes
off on leaving the game. It also marks every artifact still lying in the Zone
(`ZoneArtifact`; not one in `Claimed`, nor the hangar showcase): a 0.9 m ring on the
ground in green-cyan (`ARTIFACT_GLOW`, apart from the anomalies' magenta) and its
title (`ARTIFACT_COPY`) over it in matching colour; one taken while K is on loses
its ring and name, and K again clears both kinds. Names read where they crowd: an artifact's name sits just below its ring (an anomaly's floats 2.5 m over it), and any boxes that still overlap on screen are stacked into rows by `stack_rows` (priority order: anomalies first, then artifacts, each by entity; a later one steps down whole rows, so the layout is deterministic and does not flicker under small camera moves; tests `overlapping_labels_are_separated_and_clear_ones_stay`, `stacking_is_stable_under_a_small_camera_move`). The labels carry no `TextShadow`: its dark offset copy read as a second faint text under each name. The map's pencil marks and the
natural tells are untouched.
Point-and-click orders (`player/orders.rs`) use grid A* over collider pillars,
deep water and ground too steep (`player/path.rs`); the search and the order that
follows its waypoints are the template crate `gt_path`'s, the grid's fill Roadside's.
The vehicle follows them with an autopilot
in `drive_vehicle`. Each mover is routed by its own `Mobility`: the stalker (water
to 1.05 m, ground to 45°, a 1.0 grade: `move_player` lets them walk up anything,
so this is the routing's own limit), the car (1.7 m clear of solids, water to
0.6 m, ground to its tire grip, `MAX_GRIP_GRADE` 0.66) and the wider Institute
carrier (`CARRIER_ROUTING`: 2.3 m clear, water to 1.5 m, ground to the 1.0 grade
its tracks climb, `MAX_CLIMB`, over what it knocks down), so the carrier is never
sent through a gap only the car fits. The grade holds both ways (past grip the car
slides down, and a route down a wall is no route back), and for the whole body:
a cell is blocked where the rendered triangle under its centre is steeper than
the mover goes, or where the body's radius reaches such a triangle (measured
exactly from the rims of steep ground, not grown by the half-cell slack pillars
get, which would close the crater's deepest laps to the carrier). So into a pit
orders take the road graded down its walls. Where no such route joins a foot
click's ends (6 of 200 random 20-250 m trips in the Zone), the stalker alone
searches once more over any slope (`route`): `move_player` has no slope limit,
so a click they could always walk must not fail. The car and the carrier are
not given a route over ground they can't take: they drive to the reachable spot
nearest the click and stop there (`Reach::Nearest`: the cell the failed wider
search reached nearest the goal, octile distance, the cheapest of equals; no
order if that is where they stand, `a_car_click_beyond_its_grip_stops_short`,
`a_walled_in_goal_is_refused_or_neared`). A trip that needs it runs up to four
searches instead of two (a west hills trip with no graded way: 15 ms). The
slope, and the ground each pillar is reached from, come from the 2 m detail
mesh's vertices (`Terrain::mesh_patch`), which each 128 m playable tile samples
once a session: when its detail mesh streams in (`build_grid` keeps them) or
else the first time a search reads it: the movers stand on that mesh, and `height_at` between its
vertices misses where a triangle spans a bank's foot (4 m higher than `height_at`
4.3 m off the crater road's centreline). The search keeps to
the trip's box and 28 m around it (0.5 m cells, coarser past 260k cells); when
no way lies in there it searches once more 84 m around it, for a road that winds
out of the box (the crater's spiral). A pillar blocks if `push_out` would stop
the mover on any ground it touches the pillar from (the pillar's foot and eight
points a reach around it), so on a slope a stone just over the ground at its
foot still blocks a mover coming up from below. Deep water is tested per cell
with `water_depth_at`, which skips the land's height wherever no water can be
(all but the marsh, the lake and the coast). A click costs 4 ms across open
ground and 14-67 ms near the crater (release build, the ignored test
`time_click_orders`: from the Golden Sphere's junction 18 ms, from the Quarry
rim's 59 ms, the carrier 62 ms, from the road in from the hangar 67 ms), and
46-129 ms where no tile under the search has been sampled yet; it was
0.2-0.6 s while every cell sampled the land for its water and every search
the vertices again. What is left is the A* itself (two searches of up to
260k cells where the 28 m box fails) and the per-cell checks. A mover standing in a solid's
reach (pressed into it, or up on stone it climbed when it stalled) sets off from
the nearest free cell, as a click on a solid ends at one. Shift-clicks append legs pathfound from the last stop
(`MoveOrder::append`); a route started with Shift-clicks while the mover stands
still is held until Shift is released (appending to a moving order never stops it).
Scenery colliders stream in only near the stalker, so a far leg is planned
without them: `replan_order` pathfinds the leg to the next stop again from where
the mover stands each time a stop is reached, and when the mover stalls (no
progress for 0.8 s). After a stall the mover backs away 6 m first (stopping
sooner if it backs into something, and after 4 s at most): the car reverses at
full throttle, swinging its nose toward the new leg, since it cannot turn in
place against a rock. A mover reversing away passes no waypoint
(`MoveOrder::steer`), so a new leg that turns off right beside the obstacle
keeps its turn rather than heading straight back into it; the stalker, who
walks on toward the new leg during their back-off, takes a waypoint beside
them as any other. The attempts share 18 m of back-off travel: three full
6 m ones, or, as a car's heading turns with the distance it travels (about
0.19 rad a meter at full lock), proportionally more shorter ones where less room
is left behind it: 18 with 1 m, at most 60 (each charged at least 0.3 m). The
stalker turns on the spot, so each of their attempts costs the full 6 m. A
stall with the travel spent drops the order. The autopilot also brakes, at the
8 m/s² it plans its stop at the target with, to a bend speed before each bend in
the route (turns adding up to 20° within 8 m of path; `gt_drive::bend_limit`): 8 m/s for
the car, which turns an 8.7 m circle there and no tighter than 24 m at its top
speed, and 5 m/s for the carrier (8.3 m at its 0.6 rad/s). The stop
rings pulse (1.4 s, swelling 25%). A thin line (`player/route.rs`: a gizmo group 2 px wide with a
small depth bias, in the rings' colour; the line itself is laid by `gt_path::RouteLine`) traces the exact route from the stalker, or
the car they drive, through every pathfound waypoint still ahead to the last ring:
points every 2 m (at most 64 steps a leg) laid on the ground, or on the water where
the stalker wades. It shrinks as waypoints are reached and goes with the order (WASD,
arrival, a stall, boarding or leaving the car). The draped line through the waypoints
is rebuilt only when they change; only the leg to the next one is laid each frame.
Routes pass through the yard gate's boom, and a car
with an `InstitutePass` through the Institute gate's; each lifts as it arrives. A yellow ring (`ui/locator.rs`) lies on the ground around
the stalker, or the car they drive, at every zoom: its vertices follow the
rendered terrain (or the water when wading), it never shrinks under 34 px wide,
and each frame it reads the ground from the 2 m mesh vertices under it, sampled
once into a `MeshPatch` (0.09 ms a frame on a Zone walk, 0.6 ms when every
vertex called `mesh_height_at`; a far zoom's ring wider than 4096 vertices
samples point by point),
a relative depth bias keeps it over the road surface and stones, and it pulses while
the stalker stands still.

## Procedural content

- **Terrain** (`src/world/terrain.rs`) is a deterministic 3.44 km square built in
  128 m chunks: rolling hills, the Zone's ridge mountains, the quarry basin,
  marsh hollow and bald hill (`landform_height`). The graded road network
  (`src/world/roads.rs`) follows the Harmont map: Harmont's streets, the highway
  from the Perimeter gate past the factories and the Garage, the railway tracks,
  the Chapter 4 track through the breach, the marsh road and the quarry, where it
  ends: the way on to the Golden Sphere is the quarry's haul ramp and then the
  Sphere's own. Roads
  are graded over the sited land (pads and dioramas), then paved. Each route
  is dirt, old asphalt (`Surface::Asphalt`: the highway, Harmont's main road,
  the Institute and Plague roads), New Harmont's smooth streets
  (`Surface::Street`) or, for the two pits' haul roads alone (the quarry's and
  the Golden Sphere's), a ramp
  (`Surface::Ramp`: dirt with a 4.5 m half-width bed and a 9 m shoulder,
  `RAMP_HALF_WIDTH`, `RAMP_SHOULDER`, narrower than the 8.5 m roads). A ramp
  is graded at one constant grade from the entrance of its drive to
  its last point's level (the drive before the entrance follows the land, and
  a short crest rounds the break there), instead of following the land at
  every corner, and it
  overrides a diorama's own ground, which hides every other road, so the quarry's pit
  and the Golden Sphere's crater follow it inside its corridor (see **Quarry ramp**);
  the road mask texture holds gravel (R), tire ruts (G),
  asphalt (B) and the old, broken share of that asphalt (A, `Surface::Asphalt`
  only: New Harmont's streets and plaza keep A = 0), and `terrain.wesl` paints
  smooth weathered tar from B and the old asphalt (see Old roads) from A;
  inside the Zone that asphalt gives way to the retired road kit.
  The same network keeps vegetation off the lanes and paints a world-space
  gravel and tire-rut mask independent of terrain LOD. Heights are sampled
  through the `Terrain` resource (`Terrain::height_at`) — never hardcode ground heights
  in other plugins. `Terrain::mesh_height_at` tracks the rendered surface near
  the player. Ground tiles swap from 2 m to 8 m sampling at distance, with
  stitched edges across both resolutions; within 2 tiles of an anchor they
  switch to the 2 m mesh one per frame, nearest first, and back at once. Larger 16 m horizon tiles keep the
  coastal water, lake basin and rolling country visible beyond the traversal
  limit without nearby collision or plant detail.
  `tools/prepare_terrain_textures.py` extracts tiling albedo,
  normal, and packed AO/roughness/height maps from `terrain_texture_image_2.webp`
  (moss) and `terrain_texture_1.webp` (bare ground); those source sheets are not
  checked in, only the extracted maps in `assets/textures/terrain`. The shader blends irregular
  patches over the terrain masks, uses the heights for shallow parallax, and adds
  snow on high, gentler slopes. Under the procedural surface detail the open
  ground's grass and earth maps are the baked `grass` and `soil` sets instead
  (see *Surface maps*): 3 m tiles in place of the swatches' 2.3 m and 1.8 m,
  the patch noise's warp 1.3 m (`GroundScale`, `ground_scale()`
  in `terrain.wesl`, a pair of whole functions chosen by `SURFACE_PROCEDURAL`;
  the swatches' 1.9 m and 1.7 m). The warp is value noise over 4 m cells, so it
  stretches the maps by at most 1 / (1 - 0.375 k) for k metres of warp: under
  twofold at 1.3 m, and a fold (mirrored patches, streaks) from 2.67 m, which
  is why the first procedural values, 2.5 m and 2.8 m, smeared the soil. There is
  no parallax slide (the swatches' height slides 0.07 m): the sets' pebbles and
  blades are real size, and a slide read from a 1.5 mm height field changes from
  pixel to pixel and drops mips along the view, a smear that follows the camera. Their normals read
  y up the texture (`ground_gradient`'s procedural variant flips y, as the rock and
  asphalt do). Everything else about the ground, the blend by `exposed`, the
  slide, the road, mud and rain, is the same; classic keeps the swatches and
  loads none of the new maps (`assets::ground_maps`,
  `GroundLayers::draw_ground_at`, which `sync_surface_detail` calls again on a
  preset change). Steep ground (the cut banks and fill faces of
  the haul ramps, pit walls, the Zone's western scarps) is dressed in rock:
  `tools/prepare_rock_textures.py` takes a 320 px fractured patch of the
  `rock-17m` scan's 4K base colour (assets workspace,
  `models/rocks/uhd/rock-17m.glb`), flattens its lighting, makes it tile,
  grades its mean to the cut scans' grey-brown stone (linear 0.057, 0.048, 0.036)
  and writes `textures/terrain/rock_{albedo,normal,surface}.ktx2` (BC7; source
  PNGs in the workspace's `textures/rock/`). The shader blends it in by the
  smooth vertex normal's slope, from 46 to 55 degrees (the banks lean past 55
  degrees to their rims; a facet's own slope flips triangle by triangle on rough
  hillsides, a checkerboard of rock), sampled triplanar and stochastic at 3.5 m
  a repeat. On steep ground the projection follows the triangle's own tilt
  (from screen derivatives) rather than the vertex normal, averaged over 4 m,
  which leans far less than a bank's 2 m faces, so the ground's maps no longer
  streak down the banks; lighting keeps the smooth vertex normal. Below 46
  degrees the shader is as before. A survey of the 2 m mesh outside the cut
  scans finds 0.29% of its facets above 45 degrees, 0.06% above 60.
- **Water** (`src/world/{hydrology,water}.rs`): the Harmont map has no river.
  The Zone's water is the marsh (`hydrology::SWAMP`): shallow pools between
  drier hummocks; the lake and the sea lie beyond the map's edges. Use
  `Terrain::water_depth_at` for traversal. Walk and drive through the
  shallows; deep water stops you. `water_depth_at` skips the land's height
  where `Wetlands::deepest` (the deepest water any ground there could hold)
  is not positive, so it is cheap everywhere but the pools, the lake and the
  coast.
- **Day/night and weather** (`gt_atmos`; `src/world/sky.rs` gives it this game's numbers, spawns the sun, the moon and the atmosphere, and sets the T key's rate): a 24-minute day (hold T to
  time-lapse) moves the sun and a full moon (a second, dim `DirectionalLight` with
  its own disk) by solar geometry; whichever is up casts shadows, and exposure
  eases from EV 13 by day to EV 9 at night. Every week (days 7w to 7w+6 of the
  clock) brings one spell of bad weather (`bad_weather`), overcast or rain
  (45%) each day: two or three days most weeks, four or five now and then, and
  about one week in twenty the whole week. Shorter spells keep off a week's
  first and last days and a whole bad week never follows another, so at least
  two bad days come every week and no spell runs past seven. The other days
  are clear (60%) or humid; the first day is always humid. Temperature follows the sun (coldest at 05:00); relative humidity
  comes from the day's dew point (Magnus), so it peaks late at night and at dawn,
  or stays high on humid and rainy days. The HUD shows time, temperature,
  humidity and sky. *Ground water* (`Atmos::ground_water`, `GroundWater`):
  what the surfaces draw of the rain. A rain day starts at midnight; `wet`
  rises over its first 0.5 h and, once the rain stops, is `ground_wetness`
  (which is unchanged: the Zone's tells read it); `puddles` fill over 2 h of
  rain and drain over 4 h after it (the ramps are `gt_atmos`'s,
  `Ramp { rise_h, drain_h }` and `level`); `raining` is 1 while the sky
  is rain (rain days are on or off for now). A rain day that follows another
  starts wet and full. `world/surface_sync.rs` writes them as `surface_weather`
  (wet, puddles, raining) on the terrain and the hangar shell's materials in
  `InGame`, paused too, only in `Procedural`/`Unfiltered`, when a lane moved by
  more than 1/512 or should be exactly dry (0) or full (1) and is not (the shell's
  floor reads them for the rain blown in at the door, its apron for the rain on
  the concrete).
- **Ground fog and clouds** (`src/world/ground_fog.rs`, `ground_fog/field.rs`,
  `assets/shaders/ground_fog.wesl`; the render pass, its WESL library, the fog law and the
  uniform's feed are `gt_atmos`'s, see `arch-readme.md`): a custom render pass (after the main pass)
  raymarches a thin layer that follows the terrain or open water. Its top sits
  between half the armored car's height and its roof (1.25–2.6 m), and visibility
  inside ranges 1–5 two-metre ground tiles, so a crawling stalker disappears while
  a standing one shows chest-up. The fog field texture, built from the distant
  terrain tiles while the landscape loads, stores the surface height, how
  readily fog gathers and which side of the Perimeter each spot lies on. In the
  Zone it gathers on all low ground and thickest over water and its banks (the
  marsh, the coast and the lake), in the quarry basin and in the three dense
  woods; the hills (over 22-45 m) stay clear, and small clear patches, 10-30 m
  across, drift through it. Saturated air (`Weather::fog`) brings it, and every
  night does whatever the weather (`night_fog`: it gathers from 19:00 to 21:00
  and lifts from 07:30 to 09:30, so dawn is foggy). Harmont, the hangar yard
  and the Institute get a thinner fog of their own: 90-150 m visibility to 2%
  contrast (a house 50 m away still shows at about a quarter of its contrast),
  densest on the ground and thinning upward, its top rising and falling
  between 1.5 and 8 m; the two blend over 60 m across the Perimeter. Drifting
  banks fray its edges, and billows and wind break it up. Over burning fluff
  (not heat patches: their clouds are separate puffs) the fog turns to dense vapor (`dense_over_sources`, up to
  four patches at a time; see **Pillars of vapor** under Anomalies). Under an upscaler
  the pass draws into the main pass's smaller render area
  (`MainPassResolutionOverride`) and maps pixels by that area, so the fog stays
  on the ground it covers (dormant: no upscaler runs today; DLSS was tried and
  dropped).
  The sun and moon light it through the atmosphere with shadows and forward
  scattering. The hangar hall stays clear, and the fog thins out above ~140 m of
  camera height. The same pass marches three layers of cumulus whose bases lie
  near 170 m, 450 m and 1,050 m: noise cells that drift with the wind, lit by
  the sun through the atmosphere and darkened by rain. Their cover follows the
  day's `Weather::cloud`, from a few puffs on clear days to the most on rainy
  ones, and they blend with the ground fog in the order the ray meets them.
  Bevy's distance fog adds the regional 10–16-tile cloud shelf
  over far low ground (shorter in humid air); the terrain shader masks it to low
  ground, and birds disable classic fog.
  The same pass draws the **Zone mist** in place of a wall on the Zone's map
  edges (the west edge, and the north and south edges as far as the
  Perimeter, thinning out over 250 m past it): a bank that gathers from 420 m
  inside the edge (cubed, so only the last ~200 m are thick), fills everything
  past the edge out to the horizon terrain (4.7 km), rises 70-160 m above the
  ground and drifts with the wind in wisps. Its fringes wander up to 150 m in
  and out, fixed to the ground, so no straight line shows from above. 40 m
  visibility where densest; lit by the sky and an unshadowed sun or moon. The
  view keeps a clear pocket: none within 45 m of the focus (fading by 90 m),
  nor between the camera and the focus (up to 250 m), so walking to the edge
  never blinds the player while the bank wraps round. It fades with the far
  world (1.4-2 km, farther from a higher camera) and keeps 30% in the
  overview, where the Zone ends in a sea of mist. Both ground-fog feeds are
  ordered after `ViewPlacement` (the focus placement after `OrbitCameraPlace`),
  with `feed_zone_fog` first: the mist and overview fade must describe the
  same frame's camera and focus. 16 jittered samples, only
  over the ray's span through the three boxes that hold it; the ceiling is
  measured once from the terrain (`zone_mist`). The player stops at the old
  limit (`TERRAIN_HALF_SIZE - EDGE_MARGIN`) inside it.
- **Scenery** (`src/world/scenery.rs`): textured rock outcrops and reeds are drawn
  in chunk batches. Every tree is an imported model: saplings, birches and dead
  trees grow around the hangar, in the named
  landmark groves and in three dense woods
  (`canopy::WOODS`); open country has no trees. Each tree has three tiers,
  all in one frame. From 25-30 m out it shows its crown cards
  (`trees/low/`): one ~500-triangle primitive of simplified textured wood
  and, for living trees, cutout crown faces baked from the supplied models.
  Inside that, a middle tier (`trees/medium/`, 38k triangles, 2048 px maps)
  takes over, a child mesh that casts shadows. Within 8 m of the
  camera a tree swaps to its full scan (`trees/uhd/`, ~1.9M triangles). The
  middle tier and the scan are child entities that crossfade by
  `VisibilityRange` and sway with the tree. In the densest wood the middle
  tier adds about 0.3 ms per frame (measured 2026-11-30, playtest build,
  RTX 2060 on Xvfb: frame p50 36.6-36.9 ms against main's 36.3-36.7).
  Rebuild a middle tier from the workspace's scan with
  `python3 tools/slim_dense_model.py <workspace>/models/trees/uhd/<tree>.glb assets/models/trees/medium/<tree>.glb --ratio 0.02 --error 0.01 --max-texture 2048`
  then `python3 tools/compress_glb_textures.py` on it (2% kept the leaves'
  shape at 3x zoom in renders; 1% lost it).
  `stream_close_trees` wants a tree's scan from `GpuScans` as the camera nears
  (16 m from the tree's middle) and shows it once it is on the GPU (the three
  are pinned there behind the entry curtain). It drops the instance 5 m
  further out, or if the scan leaves the GPU.
  `src/world/canopy.rs` fits the roots and trunks, limits
  shadows to nearby trees, and sways some living trees without moving their
  colliders. Individual trees can randomly snap and fall while in view
  (`src/world/tree_fall.rs`, `TreeBreak` message); their
  collision goes away immediately and they don't respawn during the run.
  Colliders and undergrowth stream in a 3×3 chunk neighborhood: one new
  tile spawns per frame, nearest an anchor first, and a tile that leaves
  is marked `Unloading` and despawned 300 children per frame
  (`scenery::unload_stale_tiles`), so crossings don't stall a frame.
  Camera frusta and distance ranges cull scenery detail independently of
  collision and leave the terrain skyline visible.
- **Wind** (`gt_atmos`, `Wind`): the day's breeze with gusts of
  4–10 s that come and go. It leans and stirs the trees, bends the imported weeds and
  bushes in `shaders/plant_wind.wesl` (each vertex by its height above the
  instance's root; `gt_atmos`'s `bent`, its buffer `WindBuffer`), sways the nearest plant's full scan from the root, drifts and churns the ground fog,
  and swings the coat of a rig built with coat bones (the soldier has none).
  It is heard only in its gusts, and of those only the ones that fall in a
  spell (`audio/wind.rs`, see Audio): silent in a calm and between spells, so
  the wind sounds rarely, though the plants bend with every gust.
- **Plants** (`src/world/plants.rs`): dry weeds (dry grass, dandelion,
  ragweed) favor dry ground, shrubs (shrub, bramble, dog rose, elder, juniper,
  wormwood) favor woodland, thornbushes the uplands, and damp weeds (hogweed,
  burdock, henbane, thistle) and emissive glowweed favor damp ground. There is
  no procedural plant geometry: every plant is an imported model with three
  tiers in one frame (`assets::PlantModel`): a light, texture-free far mesh
  (`plants/low/`, 600–2,182 triangles, budgeted from each species' largest
  in-game size by `tools/build_far_plant_lods.py`: 600 for the weeds, 1 per
  8 px of the bush's mean projected box at 30 m on a 1280x720 view, so the
  big bushes reach 960, and two and three times that for the shrub and the
  thornbush (`DENSER`), whose leaves and twigs collapse decimation erodes first: their
  silhouette IoU against the near model rose from 0.66 and 0.39 to 0.78 and
  0.60 at 30 m (the thornbush scores 0.62 against itself turned 6°); built by `tools/build_far_lod.py`) drawn
  with the near model's material out to 66 m (plus the camera's reach), the
  textured `medium/` model within 30 m of the camera, and the full `uhd/` scan
  for the plant nearest the stalker within 8 m (henbane and ragweed have no
  textured scan). `stream_full_plants` asks `GpuScans` for the scans of the three
  species nearest the stalker within 40 m (`UPLOAD_LEAD`, `SCAN_SPECIES`) and
  shows one only once it is on the GPU (asking for every species in reach, a
  dozen by the hangar at 70-140 MB each, filled the scan budget there: scans
  left and came back as the stalker walked, each upload then a 120-200 ms frame); the
  plant's own model stays until then, and shows again if the scan leaves the
  GPU. The multipart UHD scans differ in shape from their medium
  models, so their swap shows. Plants sharing a model draw as one GPU
  instance batch. Each dry-weed seed grows a patch of up to 5 plants, other
  weeds and bushes up to 15 (a third of that in the belts, full patches in
  the crawl hole's thicket); sites
  are computed on a worker thread as chunks stream in, and at most
  `PLANTS_PER_FRAME` (150) plants spawn per frame, nearest tile first, each
  given its model's precomputed bounds (`Aabb` + `NoAutoAabb`). Plants have
  no collision or shadows. They draw in a camera's depth prepass where one
  runs, bent by this frame's wind and, for their motion vectors, by last
  frame's, so an upscaler does not smear them; the wind keeps updating while
  paused, so their motion settles. Dormant: no camera runs a prepass today
  (DLSS was tried and dropped).
  The rear and sides of the hangar form a dense
  shelterbelt; the central yard and roads stay clear.
- **Vegetation** (`src/world/trees.rs`): four extracted, textured vegetation clusters
  (`assets/models/vegetation/medium/*.glb`) are scattered only around landmarks, on a jittered grid,
  weighted by `Terrain::woodland_at` (off-road, outside the quarry, sparse above
  the treeline and on the bald hill). Rebuild them from the packed source with
  `tools/prepare_vegetation_asset.py <source.glb> assets/models/vegetation/medium assets/textures/fauna`
  (run in headless Blender after `--`). It reuses the saved albedo, normal and
  roughness PNGs (`textures/fauna` is in the asset archive, see Asset tiers); `--boards <image_3> <image_2> <image_1> <image_0>` rebuilds
  512 px maps by combining swatches and close-ups from the reference sheets.
  The forest uses
  separate birch/petrified bark, and plants share the mud material at their bases.
  Texture cards, material balls and miniature LOD previews are excluded, and
  each extracted cluster is centered with its lowest point at ground level.
  Regenerate each collision pillar file with `tools/trim_tree_base.py` whenever
  the source geometry changes.
- **Cordons** (`src/world/cordon.rs`): the enclosed hangar yard has a level
  staging area. Its north gap holds the checkpoint, turned so its own barrier
  lies on the wall line, and a 12 m lane beside it that a striped yard boom
  (`Gate::Yard`) closes; it lifts for the stalker and their car.
  The Perimeter wall (`PERIMETER_X`) runs the map's length between Harmont and
  the Zone at three times the panel's height (`PERIMETER_RISE`); `in_zone`
  tells the sides apart. Its one gate is the Institute's on the highway,
  narrowed to the road and closed by a red-and-white boom (`Boom`) that lifts
  for a body carrying an `InstitutePass` (the stalkers' car, on Institute
  papers, and the Institute's carrier) and lowers once it has passed
  (`Gate::Institute`). It also lets the stalker out of the Zone on foot,
  however they got in (`Boom::letting_out`): it lifts once they come near from
  the Zone's side and stays up until they are 40 m away; coming in on foot it
  stays down. Click orders route a stalker walking out through it. A second
  checkpoint guards it. The
  old breach on the Chapter 4 track is walled up. The only other way through
  is the crawl hole (`CRAWL_HOLE`, z -316), dug under the walled-up breach
  where the Harmont map draws the "Illegal Breach" gap (map px y 506 to 518)
  and its dashed route crosses the wall, 11 m south of the old track's end so
  the thicket can grow over it: the ground is dug a metre under the wall
  (`hole_depth`, applied in `land_height`), and over it the wall's pillars
  start just below ground, so only a crawling stalker fits under. A dense
  bush thicket (`thicket`) lines both sides of the wall 45 m either way of
  it, and its tooltip shows only within 8 m. Its shrubs and thornbushes grow
  1 to 2.5 m tall (`plants::THICKET_BUSH`, sized by where each bush stands),
  tall enough to hide a stalker crawling to the hole. A belt of weeds and bushes
  (`PERIMETER_BELT`) lines both sides of the Perimeter, clear of the patrol
  track and the gate; along the patrolled stretch it grows thicker, mostly
  bushes (`bushy`), with trees on both sides (`tree_belt`,
  `canopy::belt_trees`). A separate continuous wall marks Harmont's three map
  edges, meeting the Perimeter's ends in corners; the Zone's edges have no wall
  (the Zone mist, under **Ground fog and clouds**, hides them). The panels
  follow the rendered terrain and stay above the water. The wall is drawn out
  to 800 m from the camera (`WALL_SHOWN`, fading over the next 50 m): its
  chunks stream in the terrain tiles within reach of each camera
  (`stream_wall_view`), one chunk per frame, nearest first (a chunk takes up to
  ~4 ms to build); the full drawn wall costs about 1 FPS against the old 400 m
  reach. Its collision posts stream separately, in the tiles around a
  `StreamAnchor` (`stream_wall_solids`). Anything that stands on the wall
  carries `OnWall` and is hidden while its tile's wall chunk is not drawn
  (`show_with_wall`), so nothing hangs in the air past the wall's end.
  Keep the staging area and driveway clear; the tree and bush shelterbelt is
  concentrated behind the hangar and along the sides.
  The wall repeats one baked box thousands of times: an 84-vertex box
  (`site-cordon-wall-box.glb`: scan colour and normal map, baked tangents, no
  bottom), a depth map (`textures/cordon/wall_depth.ktx2`, linear BC4) and a
  razor-wire strip (`site-cordon-wall-wire.glb`, cut-out and double-sided), all
  baked from the UHD scan by `tools/bake_cordon_wall.py` (Blender 4.5, about 3
  minutes; its docstring has the options and the measurements it prints):

  ```bash
  "$BLENDER" -b --factory-startup --python-exit-code 1 --python tools/bake_cordon_wall.py -- \
    ~/Projects/agentic/archive/RoadSide-Picnic/models/sites/uhd/site-cordon-wall.glb \
    assets/models/sites/medium assets/textures/cordon
  ```

  A third GLB, `site-cordon-wall-sandbags.glb` (`bake_cordon_wall.py --only
  sandbags` bakes just it, in about 25 s, leaving the others untouched), lays a row
  of sandbags along the foot of both faces: the scan has only one block of bags
  (two wide, four layers) at its left end, so one module of it is baked (colour
  and tangent normal, 740 x 632 px) and repeated seven times along the panel and
  mirrored on the back, 696 triangles in all (each side's row is closed by a flat
  cap at both ends, so its end seen end-on at a gate or a corner is solid);
  `BAG_REACH` and `BAG_TOP` are its measured reach (0.1989 from the line, 1.47 m)
  and height (0.0532, 0.39 m). `WallModel::batch` shears it onto the ground like
  the others, but it lies on the ground (`BAG_SINK`, 2 cm) instead of standing 9 cm
  in it, and it rises with its panel, so the Perimeter's bags are three times as
  high. A negative corner lap shortens only the box: both runs' rows run on to the
  outer corner (`WallModel::insets`), so no cap is left with a bare foot.

  The box is 0.147 model units either side of its line (`WALL_HALF_THICKNESS`,
  1.09 m at `WALL_HEIGHT_SCALE` 7.4: a wall 2.2 m thick and 3.04 m high, the
  Perimeter three times that high) and its top is `WALL_TOP`; remeasure both
  when the bake changes. `WallModel::batch` stretches each copy along its run,
  shears it onto the ground and shears its tangents with it, so the box's
  relief mapping (`ParallaxMappingMethod::Relief`, `PARALLAX_DEPTH_SCALE`) does
  not swim on sloped ground. Panels in a run meet end to end; where two runs
  meet in a corner (`end_lap`) the earlier one laps `CORNER_LAP` (the half
  thickness) past the other's line and the later one stops that far short, so the
  outer corner closes and no two faces share a plane. A gate's or the checkpoint
  gap's end, and a run ending against the middle of another, stops where it is. A post every 0.77 m fences the wall so a body
  stops at its visible face: a disc of 1.15 m radius up to the box's top
  (`WALL_DISC`) and one of 1.53 m up to the sandbags' top, which lies on the ground
  (`BAG_DISC`, 0.39 m, 1.16 m on the Perimeter); both fence at any height, so a
  stalker cannot step onto the bags. The crawl hole's floor reaches 2 m either
  side of the wall's line (`HOLE_FLOOR.x`), wider than the wall, and a crawler
  passes under the bags' discs as under the wall's.
  Scenery keeps `FOOT_REACH` (the sandbags' front) plus its clearance from the
  wall's line.
  *The weathered cordon* (a procedural detail only; classic keeps today's
  `StandardMaterial` and swaps nothing): 1,266 identical panels of one atlas
  repeat the same stains every 7.4 m, so the concrete box is drawn through
  `CordonConcrete` (`world/weathering/cordon.rs`, `shaders/weathering/cordon.wesl`,
  an `ExtendedMaterial` over the box's own material, which keeps its atlas colour,
  normal map and relief parallax: the shader starts from
  `pbr_input_from_standard_material`). The wire, the sandbags, the booms and the
  checkpoints keep their plain paint. `WallModel::batch` writes the box's second
  UV lane once, where the chunk is built (`WallModel::weathered`; the wire's and
  the bags' batches have none): x the panel's number (`Panel::index`, 0 to 1,265
  in `wall_chunks` order, plus `TALL_PANEL_FLAG` 4096 for a Perimeter panel, which
  the shader reads for the wall's top: `WALL_TOP` 3.037 m, three times that), y the
  vertex's height up from the panel's foot in meters (`y * rise`, 0 at the foot);
  positions, normals, tangents and UV0 are what they were (a test). Each panel
  gets a tone of its own (plus or minus 6 %), water stains hanging from the top
  edge in columns 0.45 m wide (45 % of the columns, 0.25 to 2.2 m long, faded
  under blotches of low noise), grime within 0.6 m of the foot (darker, more
  where damp), moss on the face that looks west (the Zone's, on the Perimeter;
  on the other walls it is simply their west face), and the baked `concrete` set
  (4 m tile, the hangar apron's maps) projected on the world on its two dominant
  planes (`biplanar_grad`): it only lightens and darkens the box's colour by its
  luminance ratio (`modulate`, 0.3 of it), leans the normal a little (`whiteout`,
  0.35), and mixes its roughness in 35 %, all faded by `shows(0.02 m, w)` so none of
  it is sampled past about 30 m. Rain (`surface_weather`, as the terrain's)
  darkens it as porous (porosity 1) and glosses the faces that look up
  (`facing_wet`), with rain streaks down the vertical faces while it falls
  (`rain_streaks`, faded an octave early; see *Rain streaks*). The chunks' distance fade
  (`VisibilityRange`) is the stock shader's discard, which the custom fragment
  repeats (`fade_with_distance`). `CordonConcrete` binds `surface_weather` at 100
  and the three `concrete` maps at 101-104, loaded by `base::concrete_maps` (the
  same handles the hangar's apron holds, preloaded by `preload_concrete`).
  Both checkpoints use
  the UHD scan; re-measure `src/world/pillars/uhd_checkpoint.rs` with
  `tools/sample_landmark_ground.py`. The old 2,875-triangle panel is in the
  assets archive zip.
- **Sites** (`src/world/sites.rs`): the Harmont map from `doc/` (map, layout
  notes and landmark CSV) as one registry of 32 placements of the UHD landmark
  and site scans. `src/world/map.rs` lays `doc/Roadside_map.jpg` over the world
  at 2.4 m per pixel (`map(px, py)`: x = (705 - px) * 2.4, z = (383 - py) * 2.4)
  and holds the map's railway line, so placements can be checked against the
  image. Harmont lies on the hangar's side of the Perimeter (+X): New
  Harmont, the Institute on the Perimeter, the Plague Quarter, the Borscht (the
  stalkers' red-roofed tavern, stretched to twice its scan's width with
  `Model::widened`) and the Old Borscht (Ernest's gutted first bar), the school,
  houses and cemetery. The Zone lies beyond it (-X),
  deepening toward the quarry: abandoned suburbs, the factories, highway,
  Garage, railway with a locomotive and the derailed train, the marsh and
  witches' jelly flats, the ridge, the crater, the quarry rim and the Golden
  Sphere. Seen from above with +Z up, -X lies to the right, so the world reads
  like the reference map (the code's +X "east" shows on the left of that view).
  Buildings stand on level pads at their measured floor datum; dioramas with
  their own landscape carry a `Relief` grid the terrain follows, anchored with
  the middle of their road-facing edge on the land at the entrance. Measure a
  scan's collision and relief with `tools/sample_landmark_ground.py` (see its
  docstring). All scans at once outgrow a 6 GB GPU, so each site shows a light
  stand-in from `low/` and shows its full UHD scene within 150 m of its
  footprint around any `StreamAnchor`: `stream_full_sites` wants the scan from
  `GpuScans` 40 m before that (`UPLOAD_LEAD`) and shows it once it is on the
  GPU, then drops it 60 m past the range, or if the scan leaves the GPU, and
  the stand-in shows again. The Institute is lit like the hangar
  (`src/world/institute.rs`): the hangar's pendant fixture (`base::LampKit`,
  same housing, lens and `PENDANT_POWER` spot) hangs on brackets 0.55 m out
  from the front and back façades at 4.6 m (four each, away from the porches),
  two hang under each porch canopy (3 m), and a fixture-less floodlight 14 m
  over each roof helipad lights the pads. Their positions are in the scan's
  model units, measured from `uhd/institute.glb` and posed with
  `sites::institute_pose`; none casts shadows. The Institute's Tripo scan came without
  UVs or textures: `tools/prepare_institute_asset.py` (headless Blender) paints
  it with one atlas from its concept image in the workspace (window bays on the
  front and back, precast panels on the sides and roof), then builds its
  stand-in as below. Build a stand-in from the JPEG source
  with glTF Transform `simplify --ratio 0.02 --error 0.002` and `resize --width
  1024 --height 1024`, then compress; never ground or recenter it.
  The Borscht's four front windows (`src/world/borscht.rs`) glow warm from
  dusk: an additive pane (`AlphaMode::Add`, 700 nits of lamplight with
  `emissive_exposure_weight` 1, so the evening exposure scales it) just over
  each window's glass, in model units measured from an orthographic Blender
  render of `tavern-harmont.glb`'s +Z side (the workspace's JPEG copy) and a
  raycast for the glass's depth, posed with `sites::borscht_pose`. Their glow
  is `1 - daylight` (`light_borscht_windows`, touching the shared material
  only when it moves).
  *The weathered buildings* (a procedural detail only; classic keeps each scan's
  `StandardMaterial` and swaps nothing): the 14 `Ground::Level` kinds (Institute,
  the two Borschts, the evacuated houses, the school, the cemetery, the Old and the
  Brick factory, the silos, both substations, the Garage, the motor pool and the
  roundhouse's locomotive) and both checkpoints are drawn through `Masonry`
  (`world/weathering/masonry.rs`, `shaders/weathering/masonry.wesl`), an
  `ExtendedMaterial` over the scan's own material, which keeps its atlas colour (the
  Institute's metallic-roughness map too) and starts from
  `pbr_input_from_standard_material`. The dioramas (`Ground::Relief`) are ground, not
  buildings, and are never swapped (`Kind::masonry` is `None` for them; a test).
  The scans already carry their bricks, courses and windows, so the new sets are
  courseless and only lighten and darken the colour the scan has (`modulate`, 0.35 of
  the luminance ratio), lean its normal (`whiteout`, 0.5) and mix their roughness in
  35 %, all faded by `shows(0.02 m, w)` (none sampled past about 30 m). **Walls
  versus roof is decided by facing and height, per fragment:** a face is roof by
  `smoothstep(0.55, 0.8, n.y)` times `smoothstep(1, 2 m, height above the floor)`, so a
  scan's pad and its steps keep the wall set and the two sets meet in a ramp, not a
  step. The wall set is `plaster` (2 m tile) for the Institute, the Borschts, the
  houses, the school and the cemetery, and `concrete` (4 m, the hangar apron's maps)
  for the rest and the checkpoints; the Old and the Brick factory use `concrete` (no
  `fired_clay`); the roofs take `bitumen` (2 m). Each set is sampled only where it
  holds a share of the face above 0.02. The floor is the kind's `Ground::Level`
  datum in the scan's own units; the shader takes it through the mesh's transform
  (`instance_floor`: `get_world_from_local(instance_index) * (0, datum, 0, 1)`, so
  one material serves every placement of a kind; it assumes the scene's nodes carry
  no rotation about a horizontal axis, and the checkpoints' floor is `CHECKPOINT_DATUM`).
  Layers on top: a tone of its own per building (plus or minus 3 %, from the hashed
  translation of the mesh's instance: the four evacuated houses differ), dirt in
  columns 0.35 m wide down vertical faces (stretched 1:10 noise from 0.6 m above the
  floor; a scan has no top edge in its data to hang them from, so they are not under
  the roof edge), grime within 0.6 m of the foot (darker, and a hair greener the
  damper), moss on faces that look up in the damp, and the weather (`facing_wet`,
  porosity concrete 1, plaster 0.8, bitumen 0.3, with rain streaks while it falls).
  A kind's `SiteLook` (walls, floor) is part of the mesh's `Weatherable::Masonry` tag,
  so each kind gets its own material (`PaintCache`, keyed by the scan's source
  material: two placements and a re-stream share it). A full scan's root carries
  `MasonryScan(look)`; the global observer `weather_scan` (on `WorldInstanceReady`)
  tags every mesh under it and draws it through the shop that frame; a stand-in is
  tagged where `spawn_sites` spawns it, one material per kind; the checkpoints carry
  `MasonryScan(CHECKPOINT_LOOK)` from `spawn_checkpoints`. `Masonry` binds
  `surface_weather` at 100, `site` (x the floor, y 1 for plaster) at 101, the wall set
  at 102-105 (the sampler at 103) and `bitumen` at 106-108 (the same sampler);
  a procedural start preloads plaster and bitumen with the tier's sampler
  (`preload_game_assets`) and concrete by `preload_concrete`.
- **Quarry ramp** (`src/world/{quarry_ramp,ramp_cut}.rs`, `roads.rs`, `terrain.rs`,
  `sites.rs`, `assets/shaders/ramp_cut.wesl`, `tools/plan_quarry_ramp.py`): a haul
  road winds down the Quarry rim diorama's pit (48 m deep) to its floor, walkable
  and drivable by the stalker, the car and the carrier.
  - *Path:* `python3 tools/plan_quarry_ramp.py src/world/pillars/uhd_quarry_pit_ground.rs
    src/world/pillars/quarry_ramp.rs` (about a second; `python3 -m unittest
    tools/test_plan_quarry_ramp.py`) searches a 32x32 grid over the footprint (8
    headings, turns of at most 45 degrees, at least 11 m between turns) for the
    path from the front edge's middle down to the floor that keeps closest to the
    relief at a constant grade (a fill costs its square over 9 m, a cut twice that;
    each turn costs), rounds the corners into 9.5 m arcs and writes the centerline
    in model units: 83 points, 244 m, grade 0.198, at most 6.8 m of fill and 2.2 m
    of cut against the smoothed relief, runs at least 22.7 m apart. The tool
    refuses a road steeper than `--grade` or turning tighter than 9 m. The file is
    generated: regenerate it, never edit it.
  - *Other pits:* those numbers are the tool's defaults (a `Site`). `--scale 1` with
    `--centre`, `--half`, `--grid`, `--entrance`, `--heading`, `--end` and
    `--avoid` (see the tool's docstring) plans a road in any relief in metres: to
    a point instead of the floor, keeping every baked point 9 m (`--shoulder`)
    clear of the no-go boxes. A node of the grid is put on `--end`, and an entrance
    inside the box snaps to a node, so neither end has a kink. The tool prints the
    closest approach of separate runs and of the road to a box, and a run other
    than the quarry's writes its options and numbers into the file's header.
    `--turn left|right` makes the road turn only that way (a spiral) and
    `--min-separation M` keeps its separate runs M m apart in the search, not
    only in the report; a road with many corners keeps to `--grade` as baked (the
    search allows for the length its arcs remove).
    `test_quarry_ramp_regenerates_unchanged` keeps the quarry's file byte for byte.
  - *Track:* `sites::quarry_ramp()` is the junction, the entrance and the baked
    points under the site's pose, so the quarry's 60 m drive is the ramp track's
    head (`Surface::Ramp` throughout: one nearest-leg choice, so no step in the
    road or the terrain where a drive and a ramp would meet). The drive leaves
    the main dirt road at the ramp's width: at the junction the main road's 8.5 m
    half-width (gravel to 7.5 m) gives way to the ramp's 4.5 m bed (gravel to
    4.2 m) with no taper, a visible step in the road's edge (playtested, kept).
    The drive follows the land to the entrance; from there
    the ramp falls 48 m over 251 m (0.191) to the floor. A parabolic crest, 24 m long and centred on the
    entrance (`graded_track`, points every 1 m), rounds the 0.27 grade change (radius about 89 m, so a car
    stays on the ground up to about 29 m/s; the sharp break launched the armored car at 21 m/s). The terrain
    applies a ramp after the diorama's ground (`lerp(h, ramp.height, ramp.mask())`),
    cutting and filling the pit's relief inside the corridor.
  - *Collision:* both cut scans (`quarry_ramp::CutScan`: the Quarry rim's and the
    Golden Sphere's crater, `landmark-core`) drop the pillars whose centres lie in
    their cut corridor. A scan's corridor is every ramp leg whose box comes within
    two shoulders (18 m: the leg's own and the cut image's) of its footprint box
    (so the quarry's takes in the crater road's first leg, 23 m of it in the box
    around the scan, on the pit's floor). The core's corridor also takes in the
    scan's dark backdrop (see *Cut and collision* under the crater road).
    `CutScan::pillars()` keeps 1,658 of the
    quarry's 3,186 pillars (the crater road's leg clears none more) and 1,653 of the
    core's 4,034 (2,381 dropped, 59%), the one rule `CutScan::in_cut_corridor` shares
    with the cut's texels (within 9 m of a centerline, or inside the core's
    backdrop); filtered once at first use
    from the same points. `Landmark::solids` serves it, so the stalker, the car,
    the carrier and the router meet no invisible wall on either road, its banks or
    the rest of the cut. Tests run per scan: `no_{quarry,core}_pillar_stands_on_the_ramp`,
    `kept_{quarry,core}_pillars_leave_only_a_small_lip_in_the_cut`,
    `{quarry,core}_pillars_off_the_ramp_are_kept` (at most 55% and 60%),
    `the_widest_mover_walks_the_{quarry,crater}_ramp_unpushed` and
    `the_quarry_corridor_covers_the_crater_roads_first_leg`.
    The centre rule leaves a sub-metre lip (pillar radius 0.9 m): dropped pillars
    reach up to 0.9 m past the 9 m edge (quarry 135, core 311), stone there without
    its own pillar, and kept pillars bulge up to 0.9 m into the cut (quarry 133,
    core 269), at least 3.6 m off the 4.5 m bed. The tests above bound that lip
    at 1 m and keep it off the bed by the carrier's 2.3 m reach.
  - *Cut:* the scans are untouched. `RampCutMaterial` (`ramp_cut.rs`,
    `ExtendedMaterial<StandardMaterial, RampCut>`) draws the stand-in and every
    streamed full scan of both cut scans, each through its own image and bounds
    (`RampCuts`, one `RampCut` per `CutScan`; the shader is shared and unchanged;
    `RampCutScan(scan)` marks a full scan, and `cut_scan_stone` swaps the material on each
    stream-in; it is not cached, which would pin the scan's textures in VRAM) and
    discards the fragments above a cut surface over the corridor, in the main
    pass and the shadow maps' depth pass (its `AlphaMode::Mask` makes the
    shadow pass run the shader; the shader's deferred-prepass variant is
    written but never exercised, the camera is forward), so the road is
    neither covered nor shadowed by the stone removed over it. Each image
    (`build_ramp_cut`, built once at entering the Zone over the scan's footprint
    box and a 9 m shoulder) is an Rg32Float lattice of points 0.5 m apart (the
    quarry's 222x254, 441 KiB, 108 ms, the core's 273x253, 540 KiB, 155 ms, in
    the playtest build). Red holds the ground drawn at the point (the 2 m render
    mesh, `Terrain::mesh_height_at`, not `height_at`, which differs by up to
    0.11 m on the bed and by metres, tens of metres in the crater, on the banks)
    less `BURY` (0.1 m), or `1.0e6` more than 1 m past the corridor. Green holds
    how far the point lies past the corridor's edge, 9 m from a centerline
    (`CutScan::past_cut_corridor`, negative inside). The shader interpolates
    both linearly over each half of a lattice cell, split along its
    anti-diagonal as the mesh's triangles are, and cuts a fragment when green
    is negative and the fragment lies above red. The lattice lies on the
    world's 0.5 m grid, so the mesh's 2 m grid lines run along cell edges and its
    diagonals through cell corners: the mesh is linear on each half cell and the
    cut lies exactly `BURY` under the drawn ground (an unaligned image left
    the core's cut 0.098 m above the mesh on a crater bank). The corridor's edge,
    where green crosses 0, runs straight within each half cell, so the cut's
    outline on the stone follows the ground smoothly; nearest-read texels of
    each cell's lowest corner had stepped it in 0.5 m teeth, on the banks by
    metres a tooth. Stone left above the drawn ground, even by centimeters, shows
    through it as dark slivers; `the_{quarry,core}_cut_lies_below_the_ground_that_is_drawn`
    keep it below (on a 0.37 m grid, through a copy of the shader's
    interpolation, the cut lies 0.1 m under the mesh to 5 mm in both scans),
    `the_{quarry,core}_cut_ends_at_the_corridors_edge` that a point is cut
    exactly when it lies in the corridor whose pillars are dropped (to 5 cm of
    the edge), and `the_quarry_cut_follows_its_ramp_and_the_crater_roads_first_leg`
    and `the_core_cut_follows_the_crater_ramp` check the road in each scan is cut.
    Limits: the main and depth-only (shadow) pipelines are exercised, the
    deferred prepass variant is written but never run, and a normal or
    motion-vector prepass is not supported (the camera runs none); the lattice
    follows the 2 m near mesh, so the far 8 m ground tiles may leave slivers at
    a distance.
  - *Driving and orders:* the stalker running, a car at 7-10 m/s and the
    carrier at 4.5 m/s (its turn rate of 0.6 rad/s makes a 9.5 m arc a 5.7 m/s
    limit) drive or walk from the junction to the floor and back by the keys,
    without a block, a sinking or a lift off the mesh; a car at full throttle
    (23-25 m/s) stays on the ground over the crest (0.02-0.07 m above the mesh
    from the junction to 23 m past the entrance; it left the road only at the
    first bend, driven straight on). Orders take the ramp, not the pit's front
    wall (`a_click_order_reaches_the_pit_floor`). The ramp's north loop runs out of
    the trip's box and 28 m for a vehicle's width, so the car's and the carrier's
    orders from the entrance to the floor take the wider search (0.23-0.29 s a
    click, against 0.06 s for the stalker).
  - *Golden Sphere's crater* (`sites::crater_ramp()`, `sites::cut_scan(CutScan::Core)`, `roads.rs`;
    generated `world/pillars/golden_crater_ramp.rs`): the only road to the Golden
    Sphere, a second `Surface::Ramp` track that runs on from the end of the quarry's
    ramp and spirals down inside the Sphere's crater scan (`landmark-core`) to its
    floor. Since Chapter 4 it is also the only way down on foot: a grinder at the head
    of its last lap spans the bed and a hidden bald seals the one slope beside it (see
    **Chapter 4**, *The crater seal*). The Chapter 4 route ends at `QUARRY`; no other
    route or drive comes nearer to the Sphere than that junction, 226 m away
    (`the_only_road_to_the_golden_sphere_runs_through_the_quarry_rim`). The Sphere has
    no dirt drive of its own: `tracks()` leaves out the drive of `GOLDEN_SPHERE` as it
    does the quarry's. The Sphere itself is a painted golden glow on the crater's
    lowest wall (a 44 degree incline, no geometry of its own, about 0.6 m across), at
    model (-0.0172, -0.0138) of the core, world (-1229.3, 86.1). The real Sphere
    hovers over a pool on the floor 14.7 m from that glow (see **Golden Sphere**);
    the glow is still painted in the scan, and "the Sphere" in the road's checks
    below means this glow (`sites::SPHERE_SMUDGE`). The cut hides it with the
    backdrop it is painted on (see *Cut and collision*).
    - *Track:* the quarry ramp's last point (-1063.6, 101.7), at -48.6 m on the Quarry
      rim's floor, `GOLDEN_SPHERE` (-1152, 84), the core's `entrance()` (-1161.8, 84)
      and the baked points under the core's pose, the first on the front edge
      (-1168.8, 84). `graded_track` treats the track's first leg as its drive and the
      second point as the crest, so the drive is the 90 m from the quarry ramp's end to
      the junction: one straight grade between the sited land at its two ends (-48.6 m
      and -36.8 m, 0.13 up), with no step at the quarry ramp's end
      (`the_crater_ramp_continues_the_quarry_ramps_level`). The 24 m crest lies at the
      junction (a 0.30 grade change; `the_ramp_crest_is_rounded` checks both ramps), and
      from there the ramp falls at one grade, 0.170, over 398 m to the last point's
      level (-104.4 m). The junction lies on the saddle between the quarry's and the
      core's ground blends: the drive cuts up to 8.7 m and fills up to 4.3 m against the
      land, and the land rises 3.4 m from the junction to the entrance, so the road
      lies 4.9 m below the land at the entrance and 6.8 m at the front edge, a cutting
      before the crater. The drive's leg to the entrance has no corner of its own: the
      kinks are 11.3 degrees at the junction and 3.3 degrees at the first baked point
      (a 7 m leg, then 3 m ones), by the circle through three points 254 m and 86 m;
      `the_crater_ramp_bends_no_tighter_than_9_m` holds every corner of the track
      to 9 m and `the_connector_meets_the_spiral_in_line` the last kink to 10 degrees, so
      none is rounded.
    - *Path:* `python3 tools/plan_quarry_ramp.py src/world/pillars/uhd_core_ground.rs
      src/world/pillars/golden_crater_ramp.rs` with the options in the file's header
      (`--scale 120`, entrance at the front edge's middle, `--turn right`,
      `--min-separation 18`, `--end` on the floor beside the Sphere, grade at most 0.19):
      a right-hand spiral of 128 points and 381 m, laps at least 20.6 m apart, corners of 9.5 m.
      An `--avoid` box 1 m around the Sphere and the road's 9 m shoulder keep every leg 12 m or
      more from the Sphere; the road ends on the floor 13 m from it, at (-1229.3, 73.1). The
      search box (`--centre`, `--half`) keeps the centerline 6.7 m or more off the tile edges.
      The file is generated: regenerate it, never edit it.
    - *Cut and fill:* deep by design, the road makes its way through the crater's walls
      (nothing caps it). Against the land the ramp cuts up to 49 m through the high west
      rim (at world (-1263, 121), 215 m along the track) and fills up to 25 m on the east
      edge (at (-1259, 32), 316 m along), over the scan's hole there; the quarry's
      cut and fill tests do not apply. The crater ramp overrides the core's ground as
      the quarry's does its own (the core's ground blend is not a limit).
    - *Cut and collision:* the core scan is a cut scan like the quarry's (see
      *Collision* and *Cut* above): its stone is discarded above the drawn ground
      along the spiral, and its pillars there are dropped. The terrain draws the
      banks: the ramp's mask falls from 1 at the bed's 4.5 m to 0 at 9 m, so a 49 m
      cut stands as a terrain wall over those 4.5 m, meeting the scan's uncut stone at
      the corridor's edge. In the game that edge is a vertical seam on the deep
      west banks: the scan stone stands to 9 m from the centerline and is cut flush
      there, above the steep terrain wall, which the terrain shader dresses in
      rock (see *Terrain*; it was dirt streaked down the bank). The seam is kept:
      fading the cut out past 9 m would hide stone whose pillars still block
      (only those inside the corridor are dropped) and open the scan's hollow
      shell behind its face. On the floor the cut's edge on the Sphere's wall
      follows the ground in a smooth curve beside the road's end. The cut also
      takes in the scan's backdrop: the smooth, near-black face at the crater's
      foot (907 m2, 40 corners) that carries the generation's own painted Sphere.
      Where it stood above the drawn ground it showed as a black, bottle-shaped flat
      beside the real Sphere, and the Sphere and the pool mirrored it as a dull
      dark patch. `tools/trace_crater_backdrop.py` traces it once from the
      workspace scan, which keeps the source JPEG texture (the runtime copy's is
      KTX2), into `src/world/pillars/golden_crater_backdrop.rs` (model x, z):
      every 0.5 m column whose top is dark (luminance under 0.16) and smooth,
      joined to the painted Sphere, with the empty and dark cells up to 2 m into
      the scan's hole beside it, where the face's edge hangs down as a skirt.
      `CutScan::past_cut_corridor` for the core is the lesser of the road's
      distance and the signed distance past that outline, so the cut and the
      dropped pillars cover it alike and the terrain shows there instead:
      ```
      python3 tools/trace_crater_backdrop.py \
          ~/Projects/agentic/archive/RoadSide-Picnic/models/landmarks/uhd/landmark-core.glb \
          src/world/pillars/golden_crater_backdrop.rs
      ```
      Click orders reach the crater's
      floor through both scans' cleared collision along the 799 m of road
      (`click_orders_reach_the_crater_floor`; see *Driving and orders*).
    - *Checks:* `the_crater_ramp_starts_at_the_quarry_ramps_end`,
      `the_crater_cut_takes_in_the_painted_backdrop`, `past_polygon_is_a_signed_distance`,
      `the_crater_ramp_ends_beside_the_sphere` (ground below -95 m, 5.1 to 15 m from the
      Sphere's centre, not under the bed), `the_crater_ramp_laps_keep_apart` (18 m),
      `the_crater_ramp_keeps_clear_of_other_tracks` (18 m, after its first 30 m),
      `a_ramp_is_graded_evenly` and `every_track_joins_the_network_back_to_the_gate`
      (both ramps), `the_crater_ramp_keeps_off_the_sphere` (every leg 10 m or more from
      the Sphere's centre) and `the_crater_ramp_grade_stays_drivable` (the render mesh
      along the centerline and 1.8 m either side; where a deep cut crosses a tile edge,
      the 8 m edge stitch pulls the 2 m mesh up to 0.17 m off the road, so a bake must
      keep its centerline off the 128 m tile edges x = -1280 and z = 128, model z =
      -0.437 and x = -0.367).
    - *Driving and orders:* driven from the quarry's junction to the floor (799 m)
      and back by the keys: the stalker running (4.5 m/s, 176 s down) and walking
      (1.8 m/s, no slowdown on the grade), a car at 8 m/s (103 s each way) and the
      carrier at 4.5 m/s (189 s each way) keep within 1.1 m of the centerline,
      without a block, a sinking or a lift off the mesh (the carrier's hull rides up
      to 0.25 m over its tracks' tilt). A car at full throttle (24 m/s) from the
      Quarry rim's floor over its ramp's end (the grade turning from -0.19 to +0.13)
      and the junction's crest lifts 0.05 m for one frame at the sag and nowhere else.
      The bends are 9.5-15 m (the baked corners' tightest arcs are 9.5 m), tighter
      than the 16.7 m the carrier turns at its 10 m/s top speed: driven flat out, it climbs the lowest
      laps' banks and stalls there once; it holds them below 6.8 m/s (driven at 4.5).
      Click orders keep to ground each mover can climb, so the car's and the
      carrier's follow the spiral road down (the stalker's cut across where the
      ground is no steeper than 45°), and all three reach the floor from either
      junction (`click_orders_reach_the_crater_floor` checks all three movers
      through `route` from both junctions, the road in from the hangar and the rim:
      clear of the scans' stone and on ground no steeper than each climbs, where
      slope-blind routes took the walls, up to a 1.64 grade;
      `a_car_ordered_down_the_crater_road_arrives` drives the car's order; once the ramp
      grinder and the seal's bald are found, a foot order no longer walks down, and the
      car's and the carrier's still do, grinders ignoring vehicles). The
      trip's box with 28 m around it leaves out the spiral's outer laps, so these
      orders take the wider second search (84 m): a click costs 14-67 ms near
      the crater (18 ms from the Golden Sphere's junction and 46-62 ms from
      the Quarry rim's, both scans streamed in; 0.2-0.6 s before the detail
      heights were sampled once, see Tactical view). By click
      (release-speed playtest build): the stalker takes 81 s from the Golden Sphere's junction (a 365 m route) and 129 s
      from the Quarry rim's (582 m, planned before the core streams in); the car
      32 s (380 m) and 63 s (770 m), on the ground all the way (at most 0.06 m off
      the mesh, 3.5 m off the centreline at the first bend), slowing for the bends
      to its 8 m/s bend speed and 24 m/s between them; the carrier 49 s and 88 s at
      its 5 m/s bend speed, holding the bends, with one stall on the lowest lap
      at (-1225, 91) from the Quarry rim's junction, where the route's last
      hairpin brings the hull's corners (3.9 m out) against the bank past the
      2.3 m it is routed by; one back-off clears it. The floor's click point is too
      near the Sphere's wall for the carrier, so its route ends at the nearest
      cell it fits, 2-4 m away. Before the autopilot slowed for bends the car took
      the first bend at 21 m/s, ran 6 m wide and flew 30 m down to a wall between
      laps. On the main thread the crater costs at most
      0.7 ms a frame more than the Quarry rim (7.7 against 7.0 ms); the core's cut
      scan reaches the GPU behind the splash, with no hitch in the game.
- **Golden Sphere** (`src/world/golden_sphere.rs`,
  `golden_sphere/{ferrofluid,mirror,reflection,uhd}.rs`,
  `assets/shaders/{ferrofluid,golden_sphere}.wesl`, `sites.rs`, `assets/gpu_scans/tier.rs`):
  the artifact itself, a 1 m mirror-gold ball that hovers and turns over a 3 m pool
  of black ferrofluid on the floor of its crater. How much of the world it mirrors
  follows the GPU's tier (see **RAM and GPU**).
  - *Sphere:* the medium preview model (`ARTIFACT_PREVIEWS[1]`) scaled to 1 m
    (`SPHERE_DIAMETER`) with its paint made a polished mirror (metallic 1, roughness
    0.075, reflectance 1). Its centre hovers 2.25 m over the pool and bobs 0.15 m
    either way (2.1 to 2.4 m, so its underside is 1.6 to 1.9 m up) over a 7 s period,
    lowest at the start. It turns 0.3 rad/s (a turn in 21 s) about an axis that leans
    4 degrees, the lean circling once in 23 s. One clock, `HoverClock`, drives
    Sphere and pool; it counts game seconds only while `InGamePhase::Running`, so
    a pause holds both still and resuming carries on from where they stopped
    (virtual time runs on through the pause).
  - *Field:* the pool's spikes follow the Sphere's pull, a magnet's cube law
    scaled to 1 with the Sphere lowest and 1/3 with it highest (`Hover::field`).
  - *Pool:* at `sites::golden_sphere_spot()`, a model-space constant of the core
    scan (0.074467, 0.067451), 14.7 m from the painted glow: the flattest floor
    within 20 m of it with the pool's rim 3 m clear of the road's bed (the floor
    rises at most 0.26 m across the pool, a 5 degree slope). The test
    `the_golden_sphere_hovers_over_the_flattest_floor_clear_of_the_road` searches
    that area on a 0.5 m grid and holds the constant within 1 cm of the flattest
    spread. There is no search tool: the constant was found once and the test pins
    it. The liquid's level is the highest `Terrain::mesh_height_at` over a 17 x 17
    grid of samples across the 1.5 m radius (`SPHERE_POOL_RADIUS`) plus 5 mm, read
    when the Zone is entered, so the floor never shows through it; the disc's outer
    0.4 m bends down to the floor along a smoothstep. The pool has a `Collider`
    (`POOL_SOLID`, a pillar of the same radius from 0.1 m under the liquid to 3.4 m
    over it) and is `Unclimbable`: the stalker walks around it and cannot pass
    under the Sphere. Black metal as polished as the Sphere: linear 0.15, 0.15,
    0.165, metallic 1, roughness 0.075. The disc's grid is 2 cm on modest GPUs,
    1 cm on strong and 5 mm on Exceptional and Ultra ones. Its normals are area-weighted:
    Bevy's angle-weighted `compute_smooth_normals` skips corners whose edges'
    squared lengths multiply to under `f32::EPSILON`, which zeroed every normal
    on the 1 cm and 5 mm grids, so the liquid mirrored nothing and read flat
    black. It draws in a camera's depth prepass where one runs, raising this
    frame's spikes and, for their motion vectors, last frame's
    (`previous_field`, `previous_rings`), so an upscaler does not smear them;
    while paused both match (`hold_ferrofluid`), so the spikes report no motion.
    Dormant: no camera runs a prepass today (DLSS was tried and dropped). A
    camera given a depth prepass must also get `MotionVectorPrepass`: without
    it the prepass draws every spike while the main pass fades far ones, and
    the pool tears.
  - *Ferrofluid* (`ferrofluid.wesl`, vertex stage; the fragment stage is standard
    PBR): the flat disc is raised in the shader by a crown of spikes on a hexagonal
    lattice 0.45 m apart, concave cones with rounded tips whose feet touch, turning
    with the Sphere. The tallest spike is 1.0 m with the Sphere highest and 1.4 m with
    it lowest, 0.2 m clear of the Sphere; the others fall off with a Gaussian of 0.35
    m sigma about the middle. Spikes stand only where the field times that Gaussian
    passes 0.15 and in full over 0.3 (as in a real ferrofluid), so the crown reaches
    0.44 m out with the Sphere highest and 0.68 m with it lowest. Three rings of 12
    small spikes (feet 9 cm in radius) creep in from 1.2 m to 0.55 m from the middle,
    9 s a ring, staggered by a third; each spike rises from the liquid over the first
    15% of its way and sinks into the crown over the last 30%. Each pulses between 20
    and 40 cm at its own phase and rate, 20 to 39 whole pulses in the 60 s the pulse
    clock takes before it wraps, so the wrap never shows. The shadow pass runs the
    same vertex shader (`prepass_vertex_shader`), so every spike casts its shadow; in
    the main view spikes fade to smooth liquid as their spacing on screen falls from 8
    px to 3 px, judged from the pool's middle. `pull_ferrofluid` writes only the
    field, the rings and the probe's centre into the pool's material each frame.
  - *Modest GPUs* (`mirror.rs`, `golden_sphere.wesl`): no live map. The Sphere's
    fragment shader traces its reflection ray against up to three stand-ins within
    15 m of it (`REACH`, measured from a body's centre less the half diagonal of its
    footprint): the stalker as a capsule 0.3 m in radius and 1.8 m tall (0.5 m while
    crawling or prone), left out while driving, and the car and the Institute carrier
    as boxes of their hulls (`Seat::half_hull`), turned with them. Each is lit by the
    Sun (direction and illuminance read from the `Sun` each frame) plus the sky at
    20% of the Sun's, both fading out as the Sun sinks from 0.1 to -0.05 of
    height in its direction (`stand_in_light`: the `Sun` keeps its illuminance
    after dark, only its shadows go), in the model's measured paint (the mean linear albedo of its
    base-colour texture: stalker 0.0448, 0.0526, 0.0526; car 0.0598, 0.0359, 0.0266;
    carrier 0.0636, 0.0494, 0.0409), tinted by the gold. The pool does not mirror the
    Sphere here.
  - *Strong GPUs* (`reflection.rs`): a live reflection probe. Six cameras at the
    Sphere's centre (90 degrees, near 0.05 m, far 300 m) render the scene into the
    six faces of a cube, 256 x 256 `Rgba16Float` images, only while the player's
    camera is within 300 m of the Sphere (`SEEN`, its `detail_range`): one face a
    frame in turn while the stalker or a vehicle is within 15 m of it, otherwise
    one face every 10 frames (`RESTING_EVERY`; the whole cube in two seconds), so
    the light and a departed stalker never linger in it. Beyond 300 m the cameras
    sleep, so a car parked by the Sphere costs nothing. The Sphere samples
    the face its reflection ray points at, and the liquid traces the Sphere
    analytically (a ray-sphere test against its centre and 0.5 m radius, the
    centre updated each frame) and bounces the ray into the faces, tinted gold, so
    the gold shows in the black metal; elsewhere it samples the faces along its own
    reflection. The cameras are cleared transparent, so where they drew nothing
    (sky) the environment map's sky stays. They copy the player's camera's
    `Exposure` each frame (EV 9 at night to 13 by day, less under cloud) and share
    its sky light (`light_probe_faces` copies the player's `EnvironmentMapLight`
    once, when Bevy has made it; Bevy refilters its maps from the sky every frame).
    Without it the shaded crater, lit by the sky alone, rendered black in the faces
    and the Sphere's shaded half mirrored black. HDR, no tonemapping or deband and no MSAA, no atmosphere or fog, and
    `ClusterConfig::Single` (one cluster for the whole view).
  - *Exceptional and Ultra GPUs:* the faces are 1024 x 1024, rendered one a frame in turn
    with someone within 15 m and one every 10 frames otherwise, as on Strong
    (each face is a full view with its own sun cascades, about 7 ms on a 2060:
    all six a frame held 17 FPS, one a frame 42), and the Sphere's UHD scan replaces the medium
    model. The scan (`models/artifacts/uhd/artifact-golden-sphere.glb`, from the
    workspace's `models/artifacts/uhd/` with its knobs smoothed off, 1.97 M triangles, one 8192 x 8192 BC7 KTX2
    gold texture, 70 MB on disk, 138 MB on the GPU measured) is streamed through
    `GpuScans` (`stream_uhd_sphere`): wanted once the nearest `StreamAnchor` is
    within 80 m (`UHD_RANGE`, 40 m, plus `UPLOAD_LEAD`, 40 m), and swapped in (mesh
    and gold, rescaled to 1 m from its 0.98 m, centred diameter) within 40 m once
    `scene()` is resident. The medium model comes back when the anchors pass 40 m
    or the scan is evicted. Only Exceptional and Ultra GPUs list it, last in `UhdFiles`
    (`list_uhd_sphere`, at `Startup` once the tier is settled and before the RAM
    fill starts), so the RAM fill and the prefill take it after every scan all
    tiers show, and other tiers never read its 70 MB. The generated scan carries
    four knobs the medium model lacks (two 6 cm bosses with a square socket, two
    3 cm domed screw heads), which the mirror showed as door knobs.
    `tools/smooth_golden_sphere.py` fits the ball (least squares, again without
    the knobs), finds each knob as a cluster of points more than 2% proud of its
    median radius, and lays everything within the knob's reach plus 7 mm (socket
    and foot fillet included) onto the ball with outward normals, fading over the
    next 7 mm; the raised seams (under 1%), UVs and texture stay. 49,103 of
    1,002,049 vertices move; afterwards nothing stands more than 0.71% proud:
    ```
    python3 tools/smooth_golden_sphere.py \
        ~/Projects/agentic/archive/RoadSide-Picnic/models/artifacts/uhd/artifact-golden-sphere.glb \
        assets/models/artifacts/uhd/artifact-golden-sphere.glb
    python3 tools/compress_glb_textures.py assets/models/artifacts/uhd/artifact-golden-sphere.glb
    ```
    Tests: `python3 -m unittest tools/test_smooth_golden_sphere.py`.
  - *Bounds:* the pool's `Aabb` is the disc's raised to the tallest spike (1.4 m,
    `Ferrofluid::bounds`) with `NoAutoAabb`, since only the vertex shader raises
    the spikes: with Bevy's own box the main view, the shadow cascades and the
    probe's side faces (which look level from 2.25 m and never see the disc)
    would cull the spikes. `NoFrustumCulling` would not do: the fog of war culls
    by `Aabb`.
  - *Render layers:* only the Sphere's mesh is on `SPHERE_LAYER` (1). The player's
    camera sees layers 0 and 1; the probe cameras see layer 0 only, so the probe
    never sees the Sphere it renders for. The Sphere's shadow comes from a twin
    of its medium model (4,852 triangles) on `SPHERE_SHADOW_LAYER` (2), which no
    camera draws and only the Sun sees (layers 0 and 2); the shown Sphere is a
    `NotShadowCaster`. Bevy gives every active camera its own sun cascades, and
    the UHD scan's 1.97 M triangles in all of them, the probe faces' included,
    cost a 2060 from 10 to 17 FPS with every face rendering.
    The pool is on layer 0 and shows in the probe. Anything that looks for the
    player's view must filter `PlayerCamera`, not `Camera3d`: the probe adds six
    more cameras. `pose_wildlife` and `stream_wall_view` did take every `Camera3d`.
  - *Measured* on the 6 GB RTX 2060 (playtest build in Xephyr, beside the Sphere):
    modest 34 FPS, strong 27-28 FPS, exceptional (forced, `--gpu-tier exceptional`)
    10 FPS, all with Bevy's GPU light clustering, which cost 30-44 ms of CPU per
    camera view per frame. With CPU clustering (`render::use_cpu_clustering`, see
    **RAM and GPU**) Strong measures 26-28 FPS at full clocks (findings in
    `~/Projects/agentic/roadside-picnic-overwatch/reviews/2026-11-27-gpu-usage-findings.md`).
    On the real display (1440p, at the Sphere, 2026-11-28): Strong 38 FPS;
    Exceptional with the shadow twin and one face a frame 42 FPS; 2-6 FPS less
    in ground fog or at the widest zoom.
  - *Checks:* `the_spikes_stand_tallest_when_the_sphere_sinks_lowest`,
    `the_field_falls_as_the_sphere_rises`, `the_sphere_turns_at_a_steady_rate`,
    `the_sphere_holds_still_while_paused` (`golden_sphere.rs`);
    `the_pool_mesh_is_a_disc_dense_enough_for_its_spikes`,
    `the_pools_liquid_faces_up_on_every_tier`,
    `the_pools_rim_bends_down_to_the_floor`,
    `the_central_spikes_stand_1_4_m_under_the_lowest_sphere_and_1_m_under_the_highest`,
    `the_small_spikes_creep_inward_ring_after_ring`,
    `the_small_spikes_pulse_on_a_clock_that_wraps_without_a_jump` (`ferrofluid.rs`);
    `only_what_is_within_reach_shows_in_the_sphere`,
    `a_driving_stalker_shows_only_as_the_car`, `a_crawling_stalker_is_a_low_capsule`
    (`mirror.rs`); `the_probe_renders_one_face_a_frame_on_strong_cards`,
    `the_probe_renders_every_face_on_exceptional_cards`,
    `the_probe_rests_when_nobody_is_near_or_on_modest_cards`,
    `re_entering_the_zone_keeps_six_probe_cameras`,
    `the_faces_share_the_players_sky_light` (`reflection.rs`);
    `the_uhd_sphere_shows_only_on_exceptional_cards_near_and_resident`,
    `an_evicted_uhd_sphere_falls_back_to_medium` (`uhd.rs`).
  - *Painted Sphere:* the golden smudge painted into the core scan's 8K texture
    (model (-0.0172, -0.0138)), 14.7 m from the real Sphere, no longer shows: the
    crater's cut hides the dark backdrop it is painted on (see **Quarry ramp**,
    *Cut and collision*), with the texture untouched.
- **New Harmont** (`src/world/town.rs`): buildings cut from the Harmont town
  scan (`assets/models/harmont/`) line a street grid around a paved downtown
  plaza on one level town pad; each shows its full scan near the view and a
  light version farther out.
- **Railway** (`src/world/railway.rs`): the old line from south to north
  (`map::RAILWAY`) is laid from the railway embankment scan
  (`assets/models/railway/`): sleeper ladders end to end along the graded bed,
  two rails on top and wreckage beside the line. `tools/align_kit_piece.py`
  squares up each kit piece (+Z along the line, grounded at y = 0).
  The **planned pylon line** (`src/world/pylons.rs`, `PYLON_LINE`, no towers
  yet) is frozen beside it: straight from the Perimeter wall, square to it,
  into the northern abandoned substation (`landmark-substation` by the
  locomotive, map pixel 910.5, 145.5), towers every 250 m. `PylonLine::choose`
  is the rule it came from (of the lines into the Zone's two abandoned
  substations, fewest towers on water, roads or within 10 m of a site, then
  least cable over sites, then the longer); test
  `the_frozen_line_is_the_rule_s_choice`. The anomaly scatter's fluff and
  DressingLab (`alignments.json`) read this one alignment; moving it means
  re-baking both.
- **Old roads** (`src/world/roads.rs`, `terrain_material.rs`, `assets/shaders/terrain.wesl`):
  every `Surface::Asphalt` leg (the highway, Harmont's main road, the Institute
  and Plague roads) is painted by the terrain shader; there are no road meshes.
  Where the mask's alpha is set, the shader paints four maps baked from one
  photo by `tools/prepare_asphalt_textures.py` (`assets/textures/terrain/asphalt_{albedo,normal,surface,crack}.ktx2`,
  bindings 110-113: 184 px native crops, BC7 with mip chains) over the tar.
  The mips are the distance versions; there is no second set (classic: the
  procedural detail reads the baked `asphalt` set, `assets/textures/surface/asphalt_{albedo,normal,surface}.ktx2`,
  in the same bindings 110-112: a 2 m tile (`ASPHALT_TILE`) at 1 mm a texel,
  binder, three sizes of aggregate (stones of 1.5 to 26 mm, packed close, from
  near-black to pale, so a pixel of 8 or 16 mm still sees the coarse ones) with polished tops (surface A, which the
  rain turns to mirrors at roughness 0.1, `wet_road`), a 6.8 mm relief
  (`GRAIN_DEPTH`), roughness stored as roughness and widened by the normals'
  lost length (Toksvig, read from one plain tap of the normal map, not from the
  blended normal, whose length follows the lattice); beyond the march
  (`RELIEF_NEAR`) the single step reads the grain's height as it is; the relief march and the crack decals, `asphalt_crack`,
  and the Zone's road kit strip are unchanged. In the rain `wet_road` replaces
  the ground's wet model on the tar: strong darkening (porosity 0.7), water
  standing first in the tyre ruts (the road mask's green) and the decal cracks,
  deepest first, as the `puddles` rise, rings while it rains). Rebuild the maps
  from the photo kept in the assets workspace (needs Pillow, numpy and the `ctt`
  CLI; the PNGs they are encoded from go to `--sources`):

  ```bash
  python3 tools/prepare_asphalt_textures.py \
    ~/Projects/agentic/archive/RoadSide-Picnic/textures/asphalt/image_5b974df1.jpg \
    assets/textures/terrain --sources ~/Projects/agentic/archive/RoadSide-Picnic/textures/asphalt
  ```

  - *Grain:* tiled every `ASPHALT_TILE` (1.2 m). Each lattice point of the
    tiling gets a hashed offset into the map and the four around a pixel blend
    bilinearly, rescaled to the map's average (`map_mean`) so that neither a
    lattice nor contrast dips show.
  - *Cracks:* one decal at most per `CRACK_CELL` (8 m) cell, in `CRACK_SHARE`
    (50%) of the cells, hashed to a random turn, size (60-100% of
    `CRACK_SIZE`, 4 m) and offset inside the cell. `crack_decals_fit_inside_their_cells`
    keeps `CRACK_SIZE * sqrt(2) / 2 + CRACK_JITTER / 2` within half a cell, so
    no decal is cut at a straight edge. A crack darkens the grain
    (`CRACK_DARKEST`, 0.2), blends its normal toward the decal's and fades out
    between 0.08 and 0.25 m per pixel and toward the road's edge.
  - *Normals:* the maps' green runs up the texture, against the rows (+z), so
    the shader flips it; a decal's tilt is also turned back by its angle into
    world XZ.
  - *Relief:* under 0.02 m per pixel (`RELIEF_NEAR`: only the closest zoom
    levels) a 12-step ray march through the grain (1 cm) and crack (3 cm) depths shifts
    where the maps are read, so stones and cracks show depth; farther out one
    step on the grain height.
  - *The Zone's old road:* from `OLD_ROAD_FROM` (20 m) inside the Perimeter
    (x < `PERIMETER_X` - 20) the asphalt degrades over 15 m into the retired
    road kit (`OLD_ROAD_FULL`, 35 m), only on `Surface::Asphalt` legs and only
    as a texture. The kit (18 scanned slabs, once `old_road.rs`) is baked top
    down by `tools/bake_road_kit.py` into one road-aligned strip,
    17.87 m across and 60.28 m along (`OLD_ROAD_WIDTH`, `OLD_ROAD_PERIOD`),
    at its native 61 px/m (1092 x 3684 px, the ends blended so copies tile):
    `assets/textures/terrain/old_road_{albedo,normal,height}.ktx2` (BC7 sRGB,
    BC5, BC4; bindings 117-119). Gaps between the slabs (albedo alpha 0, a
    fifth of the strip) are potholes: they show the bare ground, shaded down
    toward their floor.
    - *Frame:* `RoadNetwork::leg_frame` gives the shader an R16Uint image on
      the mask grid naming the nearest asphalt leg (binding 120) and a table
      of each leg's start, direction, length and distance along its route
      (binding 121). The shader takes that leg or the route neighbour on whose
      side of the bend's bisector the point lies, so the strip runs on
      unbroken along a route; within `OLD_ROAD_BEND` (1.5 m) either side of
      the bisector, measured across it rather than from the legs (past a
      bend's vertex both legs are equally far), the two frames blend.
    - *Wear:* in the band a two-octave noise (`OLD_ROAD_PATCH`, 3 m) lets kit
      patches in where it lies under the wear, low spots of the kit (potholes,
      cracks) first, the slabs last; today's crack decals fade out as the kit
      comes in. The band's ends and the strip's size reach the shader as one
      uniform (binding 122).
    - *Close up:* under 16 mm per pixel (`OLD_ROAD_TEXEL`, the kit's own texel)
      today's photo grain modulates the kit's colour and normal, and under
      0.05 m per pixel (`OLD_ROAD_NEAR`) one parallax step through the kit's
      height (`OLD_ROAD_RELIEF`, 0.12 m of the bake's 1.16 m) shifts where it
      is read. Farther out the strip's mips alone.

    Rebake (headless Blender, about 2.5 min with OptiX; the straightened
    pieces from the unused-assets zip, their JPEG originals from the
    workspace; the PNGs go to `--sources`):

    ```bash
    "$BLENDER" -b --factory-startup --python-exit-code 1 --python tools/bake_road_kit.py -- \
      ~/Projects/agentic/archive/RoadSide-Picnic/archived/roadside-picnic-unused-assets-2026-11-22.zip \
      ~/Projects/agentic/archive/RoadSide-Picnic/models/road/uhd assets/textures/terrain \
      --sources ~/Projects/agentic/archive/RoadSide-Picnic/textures/old-road
    ```

    It prints the strip's width and period; copy them into
    `OLD_ROAD_WIDTH` and `OLD_ROAD_PERIOD` in `terrain_material.rs`, which
    hands them to the shader. The printed depth is the height map's range;
    the shader's relief depth (`OLD_ROAD_RELIEF`) is set by hand. Its helpers are tested by
    `python3 -m pytest tools/test_bake_road_kit.py -q`.
- **Marsh props** (`src/world/marsh.rs`): dead trees, stumps, logs, fungus,
  moss, rocks, mounds and debris from the swamp kit (`assets/models/swamp/`)
  are scattered over the marsh; trees, stumps, logs and mounds may stand in
  shallow pools, the rest keep to the hummocks. Props too tall to step over
  carry a collider.
- **Rocks** (`src/world/rocks.rs`): seven big textured rocks
  (`assets/models/rocks/`, 2–17 m) stand on the shoulders of the country roads
  (`roads::country_roads`) and, in open country, as groups of crags with
  boulders around them, mostly on high ground. Each shows its `medium/` model
  near the view and a `low/` copy farther out, to a range that grows with its
  size. Their colliders (`world/pillars/rock_*.rs`) come from
  `tools/trim_tree_base.py ... --cell 0.2 --fit T --ground SINK --band B`; the
  stalker can climb them. A plain 0.2 grid kept a body up to 3.8 m off a 15-17 m
  rock (each 0.12 disc on a column the stone only grazes reaches 1.1-1.3 cells
  past it), so `--fit` (`tools/pillar_fit.py`) clips every disc to stand at
  most `T` off the model's plan outline, then patches the stone the clipped
  discs leave bare; T is 0.3 m over the largest scale the rock is placed at
  (`size * JITTER.1`; 0.27 m for 4, 7, 15 and 17 m, 0.15 m for the 2 m one).
  `--ground` (the rock's `sink`) and `--band` (1.8 m over its size) clip the
  discs a walking body meets to the stone's section in that band and start the
  patches outside it at the band's top, so a body walks up to a round
  boulder's foot instead of stopping under its widest part, and still meets
  the bulge higher up. Each file's second line keeps its options. Measured
  2026-12-03 with ColliderLab's fit (`colliderfit.jl`, at the nominal scale):
  every rock is within 0.14-0.29 m of its stone (was 0.42-3.83 m; 0.18-0.34 m
  at the largest scale) and covers 0-7% of its footprint where the stone is not (was 20-58%); stone higher than
  a step stays within 0.28 m of a pillar. They have 262 pillars in all (was
  148), about +4,600 placed (+3% of the world's 139,600). `rocks::tests::
  every_rock_collider_hugs_its_stone` pins it: no disc more than 0.36 m past
  the model at the largest scale, the tallest pillar at the stone's top.
- **Guards** (`src/world/guards.rs`): UN soldiers
  (`assets/models/soldiers/medium/`, rigged by `tools/rig_stalker.py`;
  `--walk-arms` sets the walk clip's arm swing, `--armature` keeps a Tripo
  rig's own skeleton): two at each gate (the hangar yard's and the Institute's)
  pace a short beat beside the opening (the yard's whole gap, checkpoint and
  lane), and five sentries walk short beats beside the two checkpoints. Each
  idles watching at either end of its beat: a `WalkRoute` (`gt_npc`) that
  rests 3-9 s at each end, chosen per guard and per end, walking at 1.2 m/s
  and reaching every end to within 5 mm (`Npc::arrival`), its motor
  (`move_guards`) ordered after the crate's steering.
- **Townsfolk** (`src/world/townsfolk.rs`): fifteen New Harmont pedestrians
  (`assets/models/townsfolk/medium/`: a scientist, a factory worker and a
  construction worker, rigged like the guards; Idle is clip 1, Walk clip 4).
  Ten workers and a scientist walk the sidewalks round the town's four blocks,
  7 m out from each street's middle line (the lanes keep 2.5 m, the paving
  8.5 m), both ways round; four scientists walk from the plaza along the
  avenue's north sidewalk, across the ring street, up the town side of the
  Institute road and its drive to a door 6 m past the Institute's
  `entrance()`, where they vanish inside (hidden, collider removed) for
  30–90 s and then walk back. Paces are 1.2–1.4 m/s with the walk clip at
  pace / 1.8; at about a third of the corners they stand 2–8 s. They walk on
  `gt_npc`'s `WalkRoute`: they wait for what stands in a corridor ahead (the
  stalker or anything described, 1.6 m ahead of a person, as before; a person
  beside the sidewalk no longer stops them), never for each other, nor for what
  flies 3 m above or below. Entities with a `Body` already (such as guards)
  bypass the `Describe` mirror: the head-on stopping distance for a guard is
  1.37 m rather than 1.7 m, and oncoming NPCs may pass on the right instead of waiting.
  Routes wait indefinitely, even through intermittent blockages. They hold
  at the ring street's kerb (`WalkRoute::hold`) until no vehicle (anything described wider
  than 1.5 m, on the ground) is within 90 m. Routes and start points are
  fixed tables; meshes fade out 150 m beyond the strategy reach, like the
  guards'. Asset rebuild: `tools/rig_stalker.py`'s docstring (the scans are
  simplified at a sub-millimetre error to ~100k triangles, 4096 px textures
  kept; the scientist's gesturing arms get `--joints` and `--hang-arms`).
  Traffic stops for pedestrians in its way (`Others` in `traffic.rs`).
- **UN patrol** (`src/player/vehicle/patrol.rs`): four white armored cars
  (`UN_VEHICLE`, the stalkers' car repainted with a UN marking in its roof
  atlas; the flank plates are separate quads with `textures/decals/un_flank.png`)
  lap a loop beside the Perimeter wall on Harmont's side, a quarter lap apart,
  from 50 m south of the hangar to beyond the Institute
  (`cordon::PATROL_TURNS`), and halt while the stalker, their car or another
  patrol is in their way.
- **Harmont traffic** (`src/player/vehicle/traffic.rs`): a street sweeper up
  and down New Harmont's plaza avenue, two sedans and the fire engine (7 m,
  7 m/s) round the town's ring street, and two sedans, the ambulance (4.4 m,
  8.5 m/s) and a black panel van (4.8 m, 7.5 m/s) between the Institute and the
  Borscht (`roads::traffic_routes`), a quarter or half lap apart. They keep
  right, turn round at dead ends, slow for bends and stop for the stalker,
  their car, a patrol or each other; faster cars queue behind slower ones. The
  models are Tripo scans split into a chassis and four wheel nodes by
  `tools/split_vehicle_wheels.py` (its docstring has the commands); the wheels
  roll and the front pair steers. The ambulance, fire engine and van come out of
  one scan that fused them with a fourth car (a militia sedan, not used):
  `tools/extract_fused_vehicles.py` gives each welded shell to the nearest
  vehicle's footprint box, so where they touched each part stays whole and no
  hole is cut; they keep every source triangle (3,985 / 6,115 / 3,870) and
  the native 4096² atlas. Every vehicle's UVs span the whole atlas, so the
  three share it: it is one external file,
  `models/vehicles/medium/textures/vintage_emergency_vehicles_3d_model_basecolor.ktx2`
  (`TRAFFIC_EMERGENCY_ATLAS`, BC7, ~22 MB of VRAM once), which each GLB names
  by URI (`compress_glb_textures.py --external-images`, the three in one run)
  and the asset server loads once. The ambulance's two roof beacons and
  the fire engine's one flash in turn (emissive spheres, 30,000 nits, 1.5 Hz).
- **Institute carrier** (`src/player/vehicle/carrier.rs`): the International
  Institute's tracked carrier (`INSTITUTE_CARRIER`, 7 m long) waits 150 s in
  its bay on the hangar's east side (hangar-local (3.2, -12), clear of the
  central aisle, the exhibit rows and the stalkers' car), then drives out of
  the door, through the yard's boom and the Institute gate (its
  `InstitutePass` lifts both) and down the highway about 300 m into the Zone
  (`roads::expedition_route`), keeping 3 m right of the road's middle. It
  waits 90 s, pivots on its tracks (0.35 rad/s, the two sides counter-rolling),
  drives home, pivots on the apron and backs into its bay at 1.5 m/s. It
  keeps to 3 m/s within 75 m of the hangar and on bends and cruises at 7 m/s;
  it stops for the stalker, their car, a patrol or traffic, and they stop for
  it. On the hall's floor it stands level; outside it settles on the rendered
  ground by its first and last road wheels. Road wheels, return rollers, sprocket
  and idler are `WheelL*` /
  `WheelR*` nodes cut by `tools/split_moving_parts.py` (its docstring has the
  commands); the split model is slimmed with `tools/slim_dense_model.py`
  (1.8M to 288k triangles with the belts cut out, maps capped at 2048 px; see
  Perimeter guns) and finished with `tools/compress_glb_textures.py`.
  The belts run with the wheels: the script cuts each belt out of `Hull` and keeps
  one scanned link per side (`TrackLinkL`, `TrackLinkR`, 758 and 809 triangles) plus
  each belt's mid-line loop, mid-plane x, link count (77 a side) and the roll
  radii of its sprocket and idler, written to
  `src/player/vehicle/carrier_track.rs` by `--track-out`. At spawn the carrier
  hides those two template nodes and spawns that many copies of each beside
  them (`CarrierLink`, about 121k triangles in all, drawn instanced and casting
  shadows). `run_carrier_tracks` places every copy from its two pins on the loop
  (`track_loop.rs`), shifted by the same `Carrier::tracks` the wheels roll with
  (meters over `SCALE`), after both `drive_carrier` and `steer_carrier`, so belts
  and wheels turn together: backwards when it backs up, against each other as it
  pivots. The road wheels roll at their rim radius (0.049, the return rollers
  0.019), but the belt wraps the sprocket (front) and idler (rear) and turns
  rigidly with them, so those two roll at the belt's wrap radius, the mean
  distance from the hub to the loop over the 120 degrees straight out from it
  (`track_loop.wrap_radius`): 0.0471 and 0.0540 on the left, 0.0451 and 0.0537
  on the right (model units), not the 0.044 both rolled at before, so the links
  do not slide on them. The lower run travels toward -Z going forward; links nod up to
  about 4 degrees where the scanned belt dips under each road wheel. Change the
  loops and radii by regenerating `carrier_track.rs`, never by hand.
  The stalker can take it with F whenever it stands still (in its bay, waiting
  out in the Zone, or where they left it): its expedition stops for the rest of
  the run and it drives on its tracks (W/S up to 10 m/s ahead and 3 m/s astern
  at 3 m/s², braking at 8 m/s²; A/D turn it at 0.6 rad/s, on the spot when it
  stands, the other way backing up), or to a clicked point by the car's
  autopilot, along routes planned for its own size. It weighs 18 t (`Crusher`, footprint 3.6 × 7 m), so it flattens
  plants and knocks down what is lighter. Off road it does more than the car:
  it fords swamp pools up to 1.5 m deep (the car 0.6 m), climbs grades up to
  1.0 (45°), and rides over rocks, logs and other solids up to 1 m high, each
  quarter of its tracks resting on the highest one under it (`Footing`);
  taller ones, more than 0.5 m above its tracks' line under the hull, stop it,
  though it can still turn in place. As with the car, a step whose turn would
  swing a corner into a solid goes straight instead, if that is free, so nosed
  against a rock it still backs out at full lock. Deep water and climbs slow it, to 40% at
  its fording depth or steepest grade. Four lamps (two headlamps on the upper
  glacis, 50 m; two shadow-casting floods on the cab roof, 180 m) burn while
  it is out on an expedition or driven, as the car's do while driven
  (`Lamp`, `mount_spotlights`). Its engine plays the car's engine sound. F puts the stalker down
  beside it (`Seat`, shared with the car). Once taken it is saved where they
  left it (a `carrier x z yaw` line in the save) and stands there again on the
  next start; saved at its wheel, they come back beside it.
- **Institute helicopters** (`src/world/helicopters.rs`): two helicopters
  (`INSTITUTE_HELICOPTER`, `MILITARY_HELICOPTER`) rest on pads on the
  Institute roof's two wings (`sites::institute_helipads`, model units
  (±0.255, 0.70, -0.10)). Each spins its rotor up over 8 s, climbs at 4 m/s to
  two storeys (7 m) over the Institute's top (`sites::institute_top`), and
  flies three passes back and forth across the Zone between 120 m and 950 m
  west of the Perimeter, 160 m apart, at 32 m/s, turning at 0.3 rad/s; each
  sortie picks a different stretch (`lattice_hash` of the sortie number). It
  stays at least 25 m over the ground, looking 10 s ahead, banks up to 0.35 rad
  into turns and dips its nose with speed. Home, it slows over its pad, slides
  in, sets down at up to 2.5 m/s, spins down and rests 120 s; the second starts
  90 s after the first. The `Rotor` node spins about +Y and `TailRotor` about
  +X (`tools/split_moving_parts.py`); both are slimmed with
  `tools/slim_dense_model.py` (the Institute's from 2M to 295k triangles, maps
  capped at 2048 px) and finished with `tools/compress_glb_textures.py`.
- **Rescue helicopter** (`src/world/rescue.rs`): the hangar's own heavy
  lifter stands on a helipad in the yard, east of the hangar: a 26 m square of
  steel plates centred at `BASE + (35, 18)` (`PAD`), between the hangar's east
  wall and the yard's, clear of the driveway to the gate and of the row of
  parked machines. The slab's top lies 3 cm over the highest ground under it
  and its bottom under the lowest, so no edge shows a gap; it is metal
  underfoot (`Terrain::footing_at`) and its own tooltip (`Place::Helipad`).
  Its maps, `textures/helipad/pad_{albedo,normal,surface}.png`, are the
  `concrete` set's tile (4 m, from its source PNGs) filtered to the pad's 12.7
  mm texel in linear light (normals averaged and renormalized) and tiled 6.5
  times over 2048 px, with worn paint baked on (a white border, a yellow
  touchdown ring and a white H, matte, chipped by seeded wear); the surface map
  keeps the concrete's AO and roughness and has no metal (the pad's material
  multiplies it): `python3 tools/bake_helipad.py
  ~/Projects/agentic/archive/RoadSide-Picnic/textures/surface
  assets/textures/helipad`. The pad stays a `StandardMaterial` until the scan
  overlay takes it.
  The helicopter (`RESCUE_HELICOPTER`, 22 m per model unit: a 19 m fuselage
  under a 21 m rotor) faces north on the pad. It flies with the Institute
  helicopters' model (`Helicopter::on_call`): no survey, it waits on its pad
  until sent, cruises 45 m over the pad and stops in a `Hover` 22 m over the
  ground at its destination. Standing within 16 m of it while it rests, on
  foot, the stalker sees its menu (**Extract from the Zone**): what of theirs
  is out in the Zone (`Recoverable` and `in_zone`; for now the armored car),
  numbered for keys 1-9. Selecting a listed item takes precedence over rolling. Out in the Zone on Institute business (on foot or at
  the wheel of their car, and not a `Trespasser` who came in through the crawl
  hole), **H** calls it to fly them out. Called from the car's wheel, it lifts
  the car with the stalker in it and sets both down by the pad; if they step
  out before the lift, it winches them aboard first, then lifts the car and
  lets them out off the pad once it lands (back in before the lift, it takes
  the car with them again). Until the lift it heads for wherever the stalker
  or their car is now: in flight it turns toward them, hovering it slides over
  to them within 60 m at up to 8 m/s, and farther off it climbs and flies
  after them (`Helicopter::retarget`). Over a car it pays its winch cable out at 3 m/s from its belly
  (a dark 5 cm cable) to the roof, lifts the car to hang 6 m under it, carries
  it home and sets it down 28 m north of the pad (`drop_spot`), unlocked.
  Over the stalker it lowers the cable to the ground until they stand within
  8 m under it, winches them
  up and aboard (hidden, riding at the cabin) and sets them down off the pad's
  south edge (`landing_spot`). While it holds something (`Slung`), the
  stalker's own movement, orders, F and the car's driving leave it alone and
  the guns do not see the stalker; the save keeps it where the helicopter
  takes it. It turns back if the stalker drives the car off before it lifts
  (one fetched from the menu), takes the wheel of another vehicle or leaves the
  Zone while it comes for them, or dies (a
  respawn lets them go). The HUD's line over the vehicle prompt shows the
  menu, the call or the errand (flying out, winching, flying home, setting
  down). Its collision is the Body's alone, `--cell 0.04` (116 pillars); the
  model's split, slim and pillars recipe is in `tools/split_moving_parts.py`
  (`--model rescue_heli`, 1.9M triangles slimmed to 322k, maps capped at
  2048 px).
  *Pad lights* (`src/world/rescue/lights.rs`): 32 lamps ring the slab 0.45 m
  in from its edge, green studs (emissive 20k) with an amber beacon at each
  corner flashing 0.8 times a second (60k while lit, one shared material
  switched only when it flips), and a warm shadowless spotlight 16 m over the
  middle (the hangar pendants' power per m² at that height) floods the
  plates. They burn day and night; the night's lower exposure makes them
  glow.
  *Rotor sound* (`src/audio/rotors.rs`): every `Helicopter` (the Institute's
  too) carries a synthesized 2 s loop (`gt_synth::rotor_loop`), blade slap at 11 passes a second over
  rotor wash, a turbine whine and the tail rotor, while its rotor turns. It
  follows the helicopter, rises in pitch (0.35 to 1 times) and swells as the
  rotor spins up, and stops when it rests; its loudness follows the distance law
  (`Reach::Rotor`, gone by 400 m, see *Distance law* under Audio).
- **Perimeter guns** (`src/world/turrets.rs`, `turrets/{scan,fire,beam}.rs`): twelve
  automatic guns stand on top of the Perimeter wall (`cordon::perimeter_top`,
  about 9 m up), alternating a gatling and a naval mount, evenly spread
  (about 78 m apart) from `REACH_PAST` (50 map tiles, 120 m) south of the
  hangar, z ≈ -233, to as far past the Institute, z ≈ 630 (`guarded_span`).
  The one that would land in the Institute gate steps to `GATE_CLEAR` (12 m)
  from its middle. Each has a `Collider`, is `Unclimbable` and describes itself
  (`Place::Turret`). The full model shows within 150 m of the camera, the light
  `low/` one out to 700 m, as do the beam and spot. A gun and its effects
  (beam, spot and muzzle flash, under one holder) are `OnWall`: they hide
  while the wall under them is not drawn.
  *Scan:* the head sweeps ±60° about the Zone's heading (-X) with a 26 s
  period while the beam's reach nods between 60 and 400 m with a 37 s period,
  a Lissajous scan from a per-gun phase. The beam is a military laser's 532 nm
  green (`LASER`), blended with 30% of the scene showing through
  (`LASER_SHOW_THROUGH`): radius 3.5 cm, `BEAM_GLOW` 5,800 (about 0.6 after the
  EV 13 exposure, as bright to the eye as the old red at 18,000), from the
  `Muzzle` down to where it meets the ground, one terrain sample per gun per
  frame, with a 0.28 m spot there (`SPOT_GLOW` 19,000). The beam's material
  (`turrets/beam.rs`, `shaders/laser_beam.wesl`) keeps it at least 1.5 px wide
  on screen (`LEAST_PIXELS`), fading it by the share of that width it really
  covers, and softens its edge, so a far beam reads as a faint smooth line
  rather than broken dashes.
  *Detection is the beam:* a body is caught within 1 m (plus its radius) of the
  beam's ground track, between the muzzle and the end (swept since the last
  frame, so a fast sweep does not skip it), where the beam passes between its
  feet and its height: the stalker 1.8 m standing, 0.5 m crawling or prone, a
  creature 0.6 × its size. From 10 m up the beam clears a standing stalker
  until the last ~17% of its reach and a crawler until the last ~5%.
  *Fog:* a creature or Arthur standing in the ground fog (`ground_fog::in_ground_fog`: the
  fog tendency, the weather's or the night's, at least 0.35, on ground low
  enough for the fog to settle half, below about 32 m) is seen on only 60% of
  the beam's passes over it (`SEEN_IN_FOG`): one roll per pass, a miss
  remembered until the beam leaves the body. A locked one walking into
  the fog is kept. The trespassing stalker is different: covered by that
  fog they are not a target at all (`scan::hidden_by_fog`, applied to the
  target list each frame): no beam finds them, no gun engages them, and a
  gun that had them locked lets them go the frame they step into it (the barrels spin down and
  the scan resumes, as for any lost target). They are a target again the
  frame they leave it. A burst already fired kills no one: only a locked
  target's `hits` do. The rule follows the fog pass's inputs, not its drifting
  banks and clear patches, which live only on the GPU. Tests
  `the_fog_hides_the_trespassing_stalker_but_not_a_creature_or_arthur` and
  `a_gun_keeps_the_stalker_locked_in_clear_air_and_lets_them_go_in_the_fog`.
  *Targets:* ground creatures (wildlife and mutants, not birds) in the Zone,
  and the stalker only as a `Trespasser`: crossing from Harmont into the Zone
  on foot within 10 m of the crawl hole marks them; the Institute gate, the
  car (`Driving`) or a restored save do not; Harmont's side or a `Respawn`
  clears it. Cars, the carrier, patrols and anyone in Harmont are never targets.
  Arthur, on Chapter 4's walk, is a target anywhere in the Zone on foot
  (`companion_target`: the crawl hole is the only way in; 0.5 m high crawling or
  prone, 1.8 m else, as Red): the same 0.5 s of fire, and the hit writes
  a `Died` for `Who::Arthur`, so he must crawl the beams as Red does.
  *Engagement:* a locked head turns after its target (gatling 1.4 rad/s, naval
  0.9), the beam ending at its feet; the barrels spin up over 1 s, then, aimed
  within 3°, fire 0.6 s bursts every 0.95 s: pooled tracers (64 in all, 2.6 m
  streaks; gatling 14/s at 450 m/s, spread 0.6°; naval 6/s at 380 m/s, 1.6×
  bigger), a flickering muzzle flash with a 14 m point light, and a positional
  burst sound (`GunSound`, `src/audio/guns.rs`, heard to 650 m). After 0.3 s of
  fire on a creature (0.5 s on the stalker) plus the rounds' flight time, a
  creature is `Downed` (`wildlife/downed.rs`: it stops, tips onto its side away
  from the gun over 0.6 s, lies 8 s, sinks over 2.5 s and returns to the start
  of its route 45 s after the hit) and the stalker respawns. *Line of fire:*
  while the stalker (on foot, or the crewed vehicle's hull, taken as a circle
  of its larger half extent), or Arthur, other than the target, stands within
  their radius (0.35 m on foot) of the muzzle-to-target segment on the ground, at a height the
  segment passes between their feet and their head (`fire::Body::blocks`; the
  segment runs to the target's middle, so one behind the target is clear), the gun
  holds fire: the barrels keep spinning and the lock holds, but the burst clock,
  tracers and hit wait, and it fires again once clear. A target that is the stalker is
  never his own blocker. Only the target's `hits` ever kill, so a tracer already in
  flight cannot kill a body that stepped in after it left (tracers are looks).
  The scan beam ends at the target's feet; the nominal tracer and body-block
  line instead ends at its middle, with the tracers' intentional spread about
  that line. Only the bodies described above block fire; environmental cover
  (terrain, walls and scenery) is not tested as an obstruction.
  Because the segment falls from the muzzle (about 11 m up) to the target's
  middle, on flat ground with a Mutt target a standing stalker (1.8 m)
  reaches it over approximately the last 12% of the line. Uneven terrain
  changes where the segment intersects a body; a crawler (0.5 m) reaches
  it only where the ground itself rises into the rounds; a crewed
  hull (2.44 m from its 3.5 cm clearance) over the longest stretch.
  Tests `a_body_on_the_line_of_fire_blocks_it_beside_or_behind_the_target_does_not`,
  `a_gun_holds_fire_while_blocked_and_fires_again_once_clear`,
  `on_a_gun_s_line_only_a_body_the_rounds_come_down_to_blocks_it` (the rule on a
  gun's real line) and the full-app proofs
  `a_gun_brings_a_creature_down_with_a_standing_body_on_the_line_or_two_metres_off_it`
  and `a_body_the_rounds_come_down_to_holds_the_fire_until_it_steps_two_metres_aside`.
  `the_full_app_draws_the_beam_to_the_feet_and_tracers_from_the_muzzle_to_the_middle`
  checks the respective effect geometry, and
  `a_creature_outside_the_scan_sector_or_beyond_its_reach_is_never_engaged`
  checks that an unacquired target clearly outside the scan's nominal ±60° sector or beyond
  its nominal maximum reach is not engaged (the scan's detection margin at the
  boundary is not exercised).
  A gun lets go of a
  target that leaves the Zone, falls, goes beyond 450 m or 75° off the Zone's
  heading; the barrels spin down over 1.6 s and the scan resumes from where the
  gun points.
  *Assets:* `assets/models/props/{medium,low}/{gatling,naval}_turret.glb`
  (`GATLING_TURRET`, `NAVAL_TURRET` and the `_FAR` tiers): glTF +Y up,
  barrels along +Z at rest, about one unit long (scaled 3.5, to read from the tactical camera), base at y = 0 and
  centred on the yaw axis; top-level nodes `Base` (static) and `Head` (yaws
  about its local +Y), under it `Barrels` (spin about local +Z) and an empty
  `Muzzle` at the barrel tips, whose rest position the game reads. They are
  split into these nodes by `tools/split_moving_parts.py` (its docstring has
  the commands). The near tier is then slimmed with `tools/slim_dense_model.py`
  (1.9M to about 290k triangles, maps capped at 2048 px): gltfpack simplifies
  within 0.1 % of the extent while weighing the normals, since glTF Transform's
  position-only simplify crumples the shading of these Tripo panels. Each
  Tripo model at full density cost about 150 MB of VRAM, enough with the
  townsfolk to exhaust a 6 GB card at 2560x1440. Finish with
  `tools/compress_glb_textures.py`.
- **Wildlife** (`src/world/wildlife.rs`): the optimized versions of the
  textured sources in `assets/models/{animals,birds}/medium/` share mesh handles
  and preserve the original PBR maps: about 2% of each ~1.9 M-triangle scan
  (38-40k triangles; the birds ~15k) with 2048 px colour, metallic-roughness
  and normal maps. Rebuild one from the workspace's `models/animals/uhd/`
  scan with glTF Transform `simplify --ratio 0.02 --error 0.009`, `resize
  --width 2048 --height 2048`, and `tangents` (all with `--vertex-layout
  separate`), ground and repair tangent seams with
  `tools/prepare_plant_asset.py`, then compress. The frostwolf was
  regenerated on 2026-12-01 (Tripo v3.1 text-to-model, detailed geometry and
  PBR textures, task `e6dcc410`; its first scan had been sliced flat along
  the back with no head). It faces +X like the hexadeer, so its model yaw is
  -90 degrees, and its scale of 2.1 stands it about 1 m at the shoulder and
  2.06 m from nose to tail. Its four foot bones and the head bone are measured
  on the scan's walking stance, so the paws are not mirrored.
  `src/world/wildlife/rig.rs` skins the static meshes with shared per-species
  rig weights measured in +Z-forward model space. Walking and running feet
  follow the terrain, and flyers flap or glide. Near the hangar, the raven
  lands, walks, and takes off again while the frostwolf occasionally chases
  and lunges at the hexadeer. The chameleon stays on its modeled perch.
  Every named site and landmark receives a deterministic local fauna route:
  ground creatures, mutants, and flying birds rotate by site index in the Zone;
  Harmont's sites only get birds. Walkers
  stay outside the site's pad and road. Each base flight route fans into a
  five-bird flock with staggered phase, radius, and altitude while preserving
  landing routes and terrain clearance. A herd of ground animals
  (`perimeter_herd`: hexadeer, frostwolves and chameleons, two every 150 m)
  grazes 100 to 400 m west of the Perimeter along the guns' stretch, shown
  from 450 m (others 100 m) so they can be seen from the wall; the Perimeter
  guns shoot them, and a gun-downed creature stops moving and posing
  until it returns (a machine does not return; see Mutants). Zone frostwolves
  and hexadeer can also be taken by lethal anomalies: their carcasses persist
  under the remains caps and their fallen slots never return, even after the
  corpses sink or the game is saved and loaded. Wildlife has no collision.
  *Birds and the anomalies* (`movement.rs`, `zone/senses.rs`): a flying bird
  whose next point lies within `BIRD_MARGIN` 3 m of an anomaly's footprint,
  and no more than its reach plus 3 m above it (`AnomalyField::near`), is
  pushed out across the ground to that margin (`steer_clear`), so a low flock
  slides round a bald's invisible 25 m column; one above it flies straight
  over. A landing raven whose perch circuit lies where the birds are hushed
  (below) keeps to the air, and no bird calls inside the birds' hush.
- **Artifact showcase** (`src/world/base/artifacts.rs`): all 14 supplied
  artifacts sit on individual lit pedestals in two seven-table rows inside the
  hangar. The west row stays outside the aisle and the east row hugs the wall,
  leaving the armored vehicle's diagonal bay route clear. Every artifact keeps
  a stable rest transform and idly spins, bobs, and sways; display-table
  colliders remain static. When the player approaches a table, the HUD resolves
  its `ArtifactDisplay` index through `ui::text::ARTIFACT_COPY` and shows the
  localized name and lore; the readout hides away from range and while paused.
  Beside the west row, a 5.25 × 3.5 m field-notes poster is backed against the
  south wall, facing into the hall and lit by a warm spotlight (`poster_lamp`
  in `base/props.rs`, a wide cone: inner 0.7 rad, outer 1.1 rad, range 8 m, so
  its light also reaches the stash locker standing just west of the poster).
  Its original
  ink sketches and typewritten look, sound and behaviour of all ten anomalies
  are baked into one image on a static mesh. Every row's SOUND cell gives the
  hush radius `zone::senses::hush` makes, measured from the anomaly's edge,
  naming the birds as well for the grinder, the bald and a bolt (30 m in its
  1.5 s warning and the 5 s after a strike), and the grinder hushes on while
  it settles; the subtitle keeps the insects to the Zone. The four pale
  kinds (cobweb, merry ghost, shadow, crawling shimmer) open their LOOK with
  "Some", because `tells::shows_tell` hides two rows in three, and the footer
  warns that some anomalies give no sign before something falls in. The frame
  sits within the wall's existing collision clearance, and the aisle, exhibits
  and vehicle route stay open. The copy is
  `ui::text::ANOMALY_POSTER`; after editing it, run
  `python3 tools/bake_hangar_poster.py` (Pillow and Liberation Mono) and
  `python3 tools/bake_hangar_poster.py --check`. A JPEG comment fingerprints
  the copy so the Rust tests catch a stale image; the bake check also compares
  the rendered image, and `python3 tools/test_bake_hangar_poster.py` wraps
  every cell by the baker's own 775 px rule and fails one that would overrun
  its card. The preloaded 2400 × 1600 sRGB JPEG gets clamped
  anisotropic sampling and a mip chain once on load. With a free GPU slot,
  `cargo test world::base::poster_visual::capture_hangar_poster_without_a_window
  -- --ignored --nocapture` captures the real poster, shell and exhibit rows,
  close and in context, under `target/poster-visual/`, without launching the
  full game.
  The golden sphere retains its textured gold albedo
  but receives a fully metallic, low-roughness runtime material so its surface
  reflects the hangar light probe and spotlights. Every display shows its
  `assets/models/artifacts/medium/` model. The eight Tripo artifacts (death
  lamp to wriggling magnet) are ~5k-triangle models with their native 4096 px
  map and have no closer tier; the workspace's `uhd/` files of the same names
  are other generations (the sponge there is a coral ball), never shown. The
  other six (blackspark, bracelet, empty, full empty, pins and needles, soso)
  show 1536 px previews of dense PBR scans (1.86-1.99 M triangles, 4096 px
  colour, normal and metallic-roughness maps). Their scans
  (`assets::ARTIFACT_SCANS`, `assets/models/artifacts/uhd/`, 93-99 MB each)
  stream through `GpuScans`: the nearest scan table asks for its scan from
  48 m (8 m plus `UPLOAD_LEAD`), the scan shows over the hidden preview once
  resident within 8 m, and the preview comes back when the player walks off or
  the scan is evicted. They are listed in `UhdFiles` after the sites, so the RAM
  fill and the GPU prefill take them last. Rebuild them from the workspace
  sources, which are grounded already:

      W=~/Projects/agentic/archive/RoadSide-Picnic/models/artifacts/uhd
      for n in blackspark bracelet empty fullempty pinsneedles soso; do
        npx @gltf-transform/cli tangents $W/$n.glb \
          assets/models/artifacts/uhd/$n.glb --vertex-layout separate
      done
      python3 tools/compress_glb_textures.py assets/models/artifacts/uhd/*.glb
      python3 tools/split_scan_meshes.py assets/models/artifacts/uhd/*.glb

  (skip `artifact-golden-sphere.glb`, the Golden Sphere's smoothed scan, in
  the last two lines when rebuilding only these). Centered sources are
  grounded by `tools/ground_full_asset.py`. Do not replace the primary
  showcase artifact with an LOD.
- **Mutants** (`src/world/wildlife/mutants.rs`): bovines, chimeras, fleshdeer,
  and mutts occupy dry, biome-weighted patrol pockets across the Zone. Bovines
  give the stalker room; fleshdeer investigate up close; mutts and chimeras
  pursue on foot, brace before lunging, and retreat to their patrols. Site-local
  mutant patrols use the same pad, water, road, spacing, and leash checks. A landed
  strike respawns the stalker. Mutants keep to the Zone: Harmont, the cordoned
  hangar yard and the occupied vehicle are safe.
  *Mutts and the anomalies* (`wary.rs`, `zone/senses.rs` `mutt_sense`):
  about two in three Zone walking animals and mutants sense anomalies.
  `Wildlife::senses_anomalies` is fixed at spawn by a salted lattice hash of
  its home cell, route phase and species, independent of visible tells;
  packmates roll individually, and a load or return retains the same seed.
  Sensing Mutts whine (`Cue::Whine`) at once and every 2 to 4 s
  (`whine_gap`, seeded by home) inside a cue radius (grinder 15 m, bald 10,
  bolt 12, jelly 6, heat 8, ghost 10, from the footprint edge; an unwoken
  sleeper gives none). Other sensing mutants snort (`Cue::Snort`) on the
  same clock and balk/look when blocked. All sensing mutants slow to their
  species' walk unless striking or bolting. On patrol, return or bolt,
  `step` rejects steps deeper inside the keep-out (grinder 6 m, bald 4,
  bolt 5, jelly 2, heat 3, ghost 4); one inside may step out or along.
  Ordinary Zone frostwolves and hexadeer use the same fences on patrol.
  Each movement system reuses its own fence scratch storage, cleared before
  a read, with distant footprints rejected by their live bounds. Ordinary
  hunters and fleeing prey skip the fence read on those overriding paths.
  The oblivious third receive neither premonition cue nor keep-out.
  A chase, strike or flight from a predator can override avoidance; the
  existing placement lure walks straight in regardless of the seed.
  An actual `AnomalyDischarged` within `FRIGHT` 40 m sends any Mutt bolting
  at its sprint for `BOLT` 4 s with one yelp (`Cue::Yelp`); this reaction
  is not premonition. Birds still steer clear; machines always read the
  avoidance fences, never the animal split.
  *Taken by the anomalies* (`victims.rs`): every standing solitary mutant
  or slotted Zone walking animal within `ROAM` 182 m of the stalker, and
  every member of an active Mutt pack, is judged as a living body by `effect`
  (`Senses::takes`): moving if its pace is above 0.05; a cobweb's touch and a
  heat patch's scorch leave it be. One taken lies there for good
  (`Downed::remains`), posed as its anomaly leaves it (`zone::remains::Pose::of`,
  the hull rules' per-kind outcome): a bald presses it to `FLAT` 0.22 of its
  height and 1.3 times as long instead of tipping it, a jelly holds it rolled
  and lowers it 0.12 m per unit of model scale from its normal fall contact,
  leaving its upper side above the jelly skin. A grinder rolls and narrows
  the body, while the articulated joints twist about its length. The
  species' procedural rigs counter-rotate the shoulders and hindquarters;
  the native Mutt uses its spine and two rear limb roots. A bolt or heat
  fells a victim (`Scorched`), and any other kind fells it on its side.
  *Looks* (`wildlife/looks.rs`, `dress_bodies`, last in `mutant_steps`): a
  `Scorched` body swaps its meshes' materials for a shared soot copy. Soot
  cuts linear luminance by 0.65, multiplies emissive by 0.3, raises roughness
  to at least 0.9 and removes metallic. A `HalfSunk` body keeps its material
  textures and gains `ColloidMaterial`, whose fragment shader tints and
  smooths the immersed side. A local plane fitted to the rendered terrain
  puts the wetting line 0.14 m above ground; the effect blends in over the
  0.04 m below that line. The native Mutt settles using its skinned height
  so that fur projects above the heaving dome and the underside stays wet.
  Machine wrecks use the same material paths (a
  heat patch scorches machines, `zone/senses.rs`). A wet material is made
  once per source material per body. `Dressed` keeps the original handles
  for restoration, and a body awaiting its scene is retried next frame. A flattened
  Mutt does not take the generic side-fall lift; its own skin is grounded
  below. A `Swarm` of 12 flies (`swarm.rs`, `Swarm::FOREVER`, shared speck
  mesh, circling within 0.6 m, 0.2 to 0.8 m up) hangs over it for as long as
  it lies, shown only while the daylight is above `FLY_DAYLIGHT` 0.25.
  `WildlifeTaken { index, kind, species, at }` tells the Zone
  (`feed_on_wildlife`): a grinder lies spent `GRINDER_REST`, a woken sleeper
  sleeps again, and it writes `AnomalyDischarged` (which startles the Mutts
  near it). The anomaly is not marked found or briefly revealed; the carcass is its
  tell, and K's outlines are unchanged. *The bodies kept* (`bodies.rs`, design ruling
  2026-12-02): every take lays a `CreatureBody` in the remains log
  (`RemainsLog::lay`, see **Saves**), naming the creature by its `MutantSlot`
  (its place in `spawn_routes`, or ground/herd route index plus 1000/2000) and marking it `fallen` for good. At most
  `CARCASSES_PER_ANOMALY` 3 carcasses lie in one anomaly and `CARCASS_CAP` 48
  in the Zone; past either the oldest sinks out (`Downed::sink_out`, 2.5 s)
  with its flies and the mutant stays fallen. `keep_mutants`, `keep_wrecks`
  and `keep_flies` (chained after the takes) keep the creatures in step with
  the log whenever it changes or the wildlife spawns afresh: a kept body lies
  at its record (`Downed::laid`, no fall replayed; `Lies(id)` binds it), one
  let go sinks out, a fallen mutant with no body kept is hidden for good
  (`Downed::gone`), and a load from before its fall raises it on its route
  (`downed::rise`). So after a load or a retry each mutant is either alive or
  lying, never both. The seeded environmental birds, skeletons and other
  hints described under **Anomalies** are static catalogue models, not
  slotted wildlife or machine victims: no feed, fallen slot, flies, or
  retained-body record. *Refill*: the mutants are a fixed set spawned once per
  entry to the Zone (a few dozen patrols from `spawn_routes`: five set
  pieces, one per third landmark in the Zone and a 4 by 9 grid, where a
  route fits); nothing respawns an anomaly victim,
  including the slotted ground walkers: fallen creatures are lasting losses.
  Ordinary non-remains knockdowns return in 45 s. The sensing majority and
  local 182 m judgment limit natural attrition; no new refill is introduced. The machines' waves (below) refill at 6 per 3
  in-game hours, never more than `MOST` 36 marching, and their wrecks do not
  count toward it. A mutant is judged as a person would be (`Senses::takes`),
  but the jelly, which only softens a person's leg (`Effect::Maim`), takes an
  animal outright: it has no one to walk it out. Headless tests lure a Mutt
  and a machine into a bald, a jelly and a grinder (`wildlife/placed.rs`) and
  check the body each leaves, flattened, half sunk or wrung, and its save and
  load. A grinder that has fed lies spent 600 s: a second creature lured into
  it in that time is spared.
  The bovine, chimera and fleshdeer use the shared wildlife rig, with
  species-specific foot and head weights. Their GLBs in
  `assets/models/mutants/medium/` use the wildlife pipeline above
  (37.8-39.9k triangles with 2048 px maps).
  *Mutt presentation* (`wildlife/feral_dog.rs`): the existing twelve Mutts
  and their temperament use the rigged Tripo feral dog. At spawn,
  `mutants::spawn_routes` reassigns two of them to the already-validated
  circuit centered at (5.830, -243.451), one-third of a circuit apart. Their
  initial X/Z positions are approximately (-3.161, -243.737), (10.669,
  -248.931) and (9.982, -237.684), at least 11 m apart. Ten original Mutt
  circuits remain occupied; other species, site coverage and a Mutt by the
  Perimeter are retained. The route generator and individual encounter AI are
  unchanged. The three share one activity decision and patrol clock: if any
  standing member is within `ROAM` of the stalker, standing packmates remain
  active and can be taken by anomalies; otherwise they hold their positions and
  clock. After a chase or bolt a dog steers back to its own moving slot, while a
  sunk dog returns there after sinking out of sight rather than at its original
  starting point.
  `models/mutants/medium/feral_dog.glb` has 4,086 triangles, one 2048 px
  base-colour map, 21 joints and one in-place `preset:quadruped:walk` clip.
  The source faces +X; scale 1 and yaw -90° make it face the wildlife's +Z.
  Its 2.6 s clip has three 0.8667 s gait cycles. Four planted-paw tracks
  travel 0.21-0.28 m during contacts lasting 0.23-0.48 s; their
  duration-weighted mean is about 0.72 m/s at native speed. Walking at
  1.25 m/s plays it at 1.74× and sprinting at 5.3 m/s at 7.36×. Front and
  rear contact speeds differ (about 0.91-0.96 versus 0.56-0.64 m/s), so this
  calibration cannot make every foot slide-free. On a level, straight path,
  120 Hz clip-time samples of toe vertices measured 4.1-8.0 cm of world-space
  travel during selected walk contacts and 4.0-8.0 cm during sprint contacts.
  A smooth phase-locked body shift (at most 2.8 cm) reduces these samples to
  2.1-5.9 cm and 2.4-5.6 cm respectively; it does not lock the paws. Contacts
  use the front 20% of rest-sole vertices below 45 mm, a low-height threshold
  and backward motion. The model's lowest point varies from 3 to 37 mm below
  its rest floor during the clip; a measured,
  interpolated lift, a 0.03 rad forward lean about the rear contact and a
  terrain tilt keep the paws near the sampled ground. On a level floor, 60 Hz
  offline sampling put the lowest point 6-13 mm above the floor with a neutral
  carrier and -0.4 to 17 mm with synchronized sprint rocking. A second
  phase-matched lift keeps the warning brace near ground while retaining its
  pitch; sampled intermediate braces leave the lowest point 8-29 mm above the
  floor. Lunging uses the mutant's body pose; stopping, downing and pausing
  hold the clip. Its target cylinder, independent of visual scale, is 0.90 m
  radius and 1.15 m high; sampled walk, sprint, brace and strike poses on a
  23.4° slope fit inside it. Mutant movement, anomaly detection and the fall
  run in that order, with the downed insertion applied before the fall.
  `gt_anim`'s unseen-rig freeze (`UnseenRigPlugin`) freezes its unseen skeleton. On death the dog keeps its
  frozen bones. A grinder bends the native spine and rear limb roots before
  `ground_fallen_dogs` captures the skinned surface. The grounding uses a
  small directly sampled patch of the rendered terrain, and keeps its lowest
  vertex about 10 mm above that terrain throughout tipping or crushing. The
  measured height is reused while the body lies and sinks. The full skin was
  checked at intermediate and final falls on the 23.4° slope, in four headings
  and two clip poses. `DOG_GROUND_BENCH=1 cargo test --profile playtest
  bevy_loads_the_dogs_original_animated_skin_without_a_renderer -- --nocapture`
  also times the snapshot and fall calculations on the current CPU. A
  scratch-save playtest in the Zone confirmed all three dogs on the
  shared patrol and the pursuit transition. Paw drift was measured
  offline; the sped-up walk is not a separate sprint clip.
  Rebuild from the workspace source without re-rigging, then compress last:

  ```bash
  gltf-transform resize \
    ~/Projects/agentic/archive/RoadSide-Picnic/models/mutants/medium/feral_dog.glb \
    assets/models/mutants/medium/feral_dog.glb \
    --width 2048 --height 2048 --vertex-layout separate
  python3 tools/compress_glb_textures.py assets/models/mutants/medium/feral_dog.glb
  ```
  *Machines* (`src/world/wildlife/machines.rs`): a mecha stag (`Mechastag`, 2.3 m
  to the antler tips), a claw drone (`Clawdrone`, 2.0 m, two clawed feet) and a
  disc walker (`Discdrone`, 2.6 m, a flat disc on two thin legs). A wave of
  `WAVE_SIZE` 6 sets out from the middle of the Zone (`ZONE_MIDDLE`, halfway
  from the map's west edge to the Perimeter, x ≈ -510, z 0) on entering a
  new Zone, then every `WAVE_HOURS` 3 in-game hours (3 real minutes; the T
  time-lapse runs them 40 times faster). On every save restoration (startup,
  load in place or respawn from save), `SaveRestored` clears the old marchers
  and resets the runtime `Waves` resource to wave zero due three game hours
  after the restored clock. The player sees no marching waves until then;
  the saved scrap is rebuilt from the remains log. Neither the deadline nor
  the marching machines are saved.
  The cap `MOST` is 36 marching (about six waves at once; wrecks do not count).
  The wave number and index fix each machine (`lattice_hash`): its kind,
  its rolled start within `SCATTER` 28 m of the middle, its preferred heading
  within `STRAY` ±0.17 rad of due east and speed, 1.1 to 1.5 m/s. A start
  covered by the central maze or wet ground searches east up to 120 m, with
  small lateral offsets, for clear dry ground. They walk over water beds,
  slopes and ruins alike, but share the Mutts' live `wariness` / `deeper`
  keep-out (the actual footprint, including linked bolts and its edge margin).
  Each half-meter leg looks 4 m ahead (1 m in a narrow passage), choosing
  the safe direction closest to the seeded east heading. It must stay inside the guns' z span and cannot
  travel west; no safe direction, or 6 m of nearly sideways travel, powers it
  down rather than looping. A dormant sleeper is unsensed. On this baked
  table 683 of 773 anomalies (88.4%) are sensed initially; 687 if all four
  sleepers are awake. This checkout uses the Mutt's kind/stir gate, not a
  separate per-machine probability: both machines and Mutts call the same
  `wariness` function and its `zone::senses::mutt_sense` predicate, so the
  machines remain fully wary: the two-thirds split is for walking animals
  and mutants only, never machines.
  Only machines within 450 m show
  (`spawn_seen`); distant ones still march and are judged, so simulation
  cost is not bounded by the number visible.
  The march aims for the wall inside the guns' stretch, so the Perimeter guns
  shoot them on the way; one that reaches the wall (`WALL_STOP`, 4 m short of
  `PERIMETER_X`, about 15 minutes' walk) powers down there. Either way it
  falls as a `Downed` creature does, sinks and is despawned instead of
  returning. An anomaly on the way judges each marching machine as a hull
  (`Senses::wrecks_machine`, `zone::hulls::machine_effect`: a closed, heavy
  ground hull like the carrier, its engine its crew, its feet on the ground
  at every step): a bald, a jelly, an active grinder, a whirling ghost, a
  bolt as it strikes and heat take it; a cobweb, fluff, a shadow and the
  shimmer let it walk on. A sleeper that wakes under a machine may still take
  it; marching updates the pose (including travel before a failed replan)
  before hull judgement, and an ordinary power-down is committed only after
  judgement so a same-frame anomaly take wins. The native `--place machine`
  lure deliberately bypasses avoidance, while `--place machine-march` stages
  an ordinary eastbound walker (saves off); both wait for save restoration.
  One taken (`take_machines`) stays there for good as
  scrap, posed by the same `Pose` as a carcass, and smoulders
  (`gt_vfx::Smoulder`): every 7 to 19 s, fixed by its remains id, three
  sparks hop and a puff of smoke rises from the blast kit. Its record is
  laid in the remains log; `SCRAP_PER_ANOMALY` 2 lie in one anomaly and
  `SCRAP_CAP` 24 in the Zone, the oldest sinking out and despawning past
  either. A load puts back the kept wrecks (`machines::spawn_wreck`), even
  before the next wave. One the guns shoot (`Downed::shot`) blows up as it falls
  (`gt_vfx`'s blast, set off by a `Blast` message): a flash light (fading in
  0.7 s), 16 fireballs that swell and cool from white to deep orange, 28
  sparks that arc and streak, 9 tumbling metal shards that bounce and settle,
  and 14 smoke puffs that rise and thin for up to 9.5 s; all of it is
  deterministic per blast and shares one `BlastKit` of meshes and materials.
  The boom (`gt_synth::boom`, played by `src/audio/blasts.rs`; a falling thump, roar and crackle) is full
  within 120 m and fades out by 900 m. One that powers down at the wall does
  not blow up.
  One mecha stag (`yard_mecha`) paces the hangar yard instead: a 10 by 5 m
  loop centred 30 m from the helipad (`BASE + (40, -12)`), clear of the pad, the parked machines and
  the driveway. Being in Harmont, the guns never see it. They show from 450 m (as the Perimeter herd), hum servo calls
  and step like the other walkers, and their tooltip names them a Machine
  (`text::KIND_MACHINE`). A log line notes each wave.
  *Machine models:* the sources (Tripo generations, from the user's downloads)
  are in the workspace's `models/mutants/uhd/{mechastag,clawdrone,discdrone}.glb`,
  the prepared ones in `models/mutants/medium/`. The stag carries a 4K base
  colour; the drones came without UVs or textures and wear the stag's, unwrapped
  by Smart UV Project, so all three share one texture
  (`assets/models/mutants/medium/textures/zone_machine_basecolor.ktx2`). Rebuild:

  ```bash
  npx @gltf-transform/cli simplify uhd/mechastag.glb stag-s.glb --ratio 0.075 --error 0.001
  blender -b --factory-startup --python-exit-code 1 -P tools/prepare_zone_machine.py -- \
      stag-s.glb stag-p.glb --yaw -90
  blender ... -P tools/prepare_zone_machine.py -- uhd/clawdrone.glb claw-p.glb \
      --yaw 180 --texture-from stag-s.glb
  blender ... -P tools/prepare_zone_machine.py -- uhd/discdrone.glb disc-p.glb \
      --yaw 0 --texture-from stag-s.glb
  npx @gltf-transform/cli resize X-p.glb assets/models/mutants/medium/<name>.glb \
      --width 2048 --height 2048          # each of the three
  python3 tools/compress_glb_textures.py --external-images \
      assets/models/mutants/medium/textures assets/models/mutants/medium/{mechastag,clawdrone,discdrone}.glb
  ```

  The tool turns each to face +Z, scales its tallest side to 1 and stands it on
  y = 0 (the stag: 60k triangles, the drones keep their 26k and 42k). The rig's
  feet and hips in `rig.rs` are measured on the prepared models; the drones'
  "hips" are their knees. The stag's atlas is mostly light grey plates, so it
  reads pale in full sun. `preload_wildlife` also preloads each creature's
  whole `Gltf`: a material's dependencies do not take in an external texture,
  and without it the machines showed white for their first seconds.
- **Base** (`src/world/base.rs`): the imported steel hangar
  (`assets/models/hangar/medium/hangar.glb`) sits on a levelled pad at `terrain::BASE`.
  The north (+Z) door stays open for the vehicle, and runs and respawns start at
  `SPAWN` inside. Rebuild the runtime GLB with glTF Transform `simplify --ratio
  0.045 --error 0.0014`, then `resize --width 2048 --height 2048` (use
  `--vertex-layout separate` for both), bake `tangents`, then run
  `tools/prepare_hangar_asset.py` to level the slab and apron. If the geometry
  changes, remeasure the walls and pendant mounts in `base.rs`. The runtime
  GLB is the arched hall shell, one primitive about 0.9 × 0.58 × 1.0 units
  (×38 m); the hangar's `parts/` kit is a different model, so never save it
  over `medium/hangar.glb`. The shell's material (`base/cutaway.rs`,
  `shaders/cutaway.wesl`) repaints it as an industrial hall: steel floor
  plates (`textures/hangar/`, cut from the reference board by
  `tools/prepare_hangar_floor.py`; in the procedural detail the baked
  `steel_plate` set, see **Procedural surfaces**, worn by live layers) with yellow walkway lines beside the
  exhibit rows, the parked car's bay, a trench grate and hazard band at the
  door, and steel-grey walls with a hazard band at their foot. The walkway
  lines are shader constants: move them with the exhibit rows. A stronger
  local light probe and broad warm pendants keep the interior readable without
  changing outdoor lighting. Prop and artifact spotlights add focused task and
  exhibit light on top of that soft fill. The hall's own hover balloon is
  hidden while the stalker stands within its horizontal footprint (`places::inside_hall`) and
  shows from outside as before; the things inside it keep their tooltips.
  The stash locker (`zone/locker.rs`, `Locker`): a pale enamelled steel cabinet with dark door pulls
  (a placeholder; the Tripo model is queued in `todo-tripo3d.md`) against the
  south wall just west of the field-notes poster (see **Artifact showcase**), hangar
  frame (-9.6, -17.4) facing the hall, so the briefing and the place to leave
  things are one spot. It stands west of the west row's walkway line
  (x = -5.4 in `shaders/cutaway.wesl`), 0.475 m from the poster's edge, with
  three collider posts and a hover line (`Place::Locker`, "Stash locker"). The
  poster's lamp reaches its face. The route-clearance test
  (`player_spawn_and_vehicle_route_clear_the_furnished_hangar`) covers its
  collider and walks from the car's bay to the poster's reading spot and the
  locker's front; `props.rs`'s tests check that its posts meet no prop, table
  or wall pillar, that it stands beside the poster out of the aisle, and that
  the lamp reaches it. A stalker a few steps off gets a one-line tip, then F's
  prompt in reach: see **Inventory** for what F and the tip say there.
  **Loose props** (`world::base::LOOSE_PROPS`, `src/world/base/props.rs`;
  user request 2026-12-05): 28 Zone-model props lie on the hangar floor
  (west strip, between the artifact tables, along the back wall, two on the
  lab table), and in the yard west of the hangar, taken with R, thrown with J
  and put down with U exactly as a Zone prop. The two on the lab table stand
  on its rendered plank top, not inside it: `TABLE_TOP` is the table's own
  0.03 m slab lift plus the model's 0.50 plank top at its 1.81 scale (0.935 m
  above the floor; its collision pillars stop at 0.51 model units, above the
  planks), so their bases rest on the planks. 24 are small (boots, boot
  pairs, gas masks, ceramic containers, ampoule bundles: stepped through,
  no collider) and 4 big (two lead canisters, two boards: a helper is needed,
  the HUD refusal line applies; `loose_pillars` gives them a post and a low
  slab). The budget is at most 40 small and 6 big, each one mesh instance
  spawned once by `dressing::spawn_loose_props` (OnEnter InGame) and nothing
  per frame at rest. They keep clear of the central aisle (hangar x -2 to 7),
  the parked car's route and the carrier's bay, the locker's front, the
  stalker's start, and in the yard of the driveway, the helipad and the
  parked machines (tests in `props.rs`). The table is append-only const data,
  NOT baked rows, so a DressingLab rebake renumbers none: ids are
  `dressing::LOOSE_FIRST` (0xFF00) plus the index, and `carryable`,
  `baked_spot`, `resolve_prop` and `baked_row` answer for them. They need
  no save line of their own: carried, stashed and placed props already ride
  the `carried`, `stashed` and `placed` lines (a loose prop is found by id
  and spot, never renumbered), and `PlacedProps` caps what lies elsewhere at
  64. A taken one hides (its pillars go) and a put-down one is redrawn solid
  (`moved.rs`).
  The workshop and tool rack, jack, map board, lab bench, table, and toilet
  use the hangar-local poses and collision in `src/world/base/props.rs`.
  Each prop also has a short-range warm spotlight without a shadow map.
  Rebuild their GLBs in `assets/models/props/medium/` with glTF Transform `simplify
  --ratio 0.012 --error 0.0035`, `resize --width 1024 --height 1024`, and
  `tangents` (all with `--vertex-layout separate`), then ground them and repair
  tangent seams with `tools/prepare_plant_asset.py`. Keep the central aisle
  and the parked vehicle's path through the bay clear. The crawler, quarry
  vehicle, sedan, and freight train are grounded in a separated line behind
  the hangar's south wall, inside the level cordon yard and off the front gate
  route. Each yard vehicle has static collision sampled from its prepared GLB.
- **Armored vehicle** (`src/player/vehicle.rs`; the car's step, four-tyre fit, autopilot and
  wheel pose are `gt_drive`'s, Roadside's numbers are `CAR_BUILD`; golden trace
  `player/vehicle/drive_trace.rs`): parked in the hangar, driveable with
  independent wheel pivots and two lamps that turn on while occupied: a dipped
  beam at the grille and a roof searchlight that throws a longer, wider spot.
  The chassis and suspension sample the rendered terrain under the wheels.
  Forward speed rises from 16 m/s off-road to 24 m/s on the center of a graded
  road, then blends back down near the shoulder and retains the ford water cap.
  Throttle and steering ease in, steering gets gentler at speed, and the chase
  camera damps vehicle movement and zoom without delaying mouse orbit.
  When throttle is held while blocked, the tires spin without moving the hull.
  A step whose turn would swing a corner into a solid or up a bank goes
  straight instead, if that is free, so a car nosed against a rock can still
  back out at full lock.
  Slopes beyond tire grip cause downhill sliding; the car and stalker fall at 9.81 m/s².
  F lets the stalker out on the first clear door spot (left, right, back, front,
  0.9 m from the hull) within 1.2 m of the hull's height. On a bank too steep
  for any (`gt_drive::exit_position`), they bail out onto the roof (`roof_spot`: over the
  middle of the footprint, on the car collider's highest pillar there), so the
  stuck car stays a shelter: F there gets them back in, since entry
  (`gt_drive::Seat::distance`) reaches from 1.2 m below the hull up to 0.6 m above its
  roof, within 1.65 m of its footprint. With the roof blocked too, they step
  out on the clear door spot nearest the hull's height, so a car stuck there
  never traps its driver. Only solids or the map's edge on all four sides and
  the roof keep the stalker in: the roof has no water check, so a car stalled
  in a deep ford lets them out onto its roof. Tests:
  `a_car_stuck_on_a_steep_bank_still_lets_the_stalker_out`,
  `a_stalker_bailing_out_on_a_steep_bank_can_climb_back_in`,
  `a_stalker_on_the_roof_can_get_in`.
  `tools/prepare_vehicle_asset.py` bakes the GLB's 3072 × 2048 PBR atlases from
  four texture sheets, with matte paint, dark trim, louver and lamp details,
  and subtle procedural wear.
  The vehicle uses mipmaps and anisotropic filtering to keep angled armor sharp.
  Regenerate `src/world/pillars/armored_vehicle.rs` with `tools/trim_tree_base.py`
  after mesh changes. In the Zone the anomalies take it for good: a bald
  crushes it and its crew, the jelly sinks it (out with F within 3 s), a
  whirl throws it on its roof (`OVERTURNED_CAR` pillars), a bolt kills its
  engine and tyres, heat under it standing bursts them (see **Vehicles
  judged and wrecked**).
- **Galosh** (`src/player/vehicle/galosh.rs`): the Institute's open hover
  platform (калоша) from Chapter 1, a Tripo model (`assets::GALOSH`, task
  `galosh-4f98cba4` in the workspace's `models/tripo-out/`, 4K textures,
  compressed with `tools/compress_glb_textures.py`) scaled 7× to a 7 by 2 m
  hull, bow along the entity's +Z. It is boarded and left with F like the car
  (`Seat`, deck at `DECK` 1.25 m), but only while it stands (`seat.open`):
  settled at 0.6 m and still. Under way it climbs at 1.2 m/s to `CRUISE`
  (5 m, Red's "five meters, no higher") before moving, cruises at 6 m/s,
  turns at 0.7 rad/s and settles back when idle. A click flies it straight
  (`HOVER_ROUTING`: over solids, water and any grade); found anomalies do
  not steer it; WASD steers it and cancels the order; Space stops
  it and drops the order, so it settles. Its course
  recorder (курсограф) keeps a point every 5 m while the stalker is aboard;
  `fly_home` flies that course back, point by point within 3 m, ahead of any
  click or key. Metal underfoot, unclimbable, `InstitutePass` for the
  Perimeter boom. Hull collision is four 1 m pillars along its keel. Tests:
  `the_course_recorder_flies_the_way_back_in_reverse`,
  `it_turns_toward_its_target_before_flying_ahead`. In the Zone a bald,
  or a grinder with its crew, wrecks it, and a whirl throws it over with
  its crew; it hovers over the jelly and heat, and a bolt or the shimmer
  takes its open-deck crew, not the hull (see **Vehicles judged and
  wrecked**).
- **Night lamps** (`src/player/lamps.rs`): once the daylight drops below 0.3
  (`WorldClock::daylight`, from about half an hour after sunset) the stalker
  wears a head lamp, a warm 2·10⁶ lm spot at brow height looking 3 m ahead
  wherever they face (on foot: boarding any vehicle — the car, the galosh or
  the carrier — hides the stalker and the lamp with them), and the galosh
  lights a 4·10⁷ lm searchlight over its bow while it is flown or flies itself
  home. Both cast shadows. The car keeps its own lamps, lit whenever it is
  driven (`sync_spotlight`). The **O** key toggles the stalker's head lamp by
  hand: automatic night lighting is the default, and a fresh key-down flips it
  to a manual on or off that holds through day and night until the next one.
  A press counts only on a frame that allows it both before and after the
  state transition, in two phases. `capture_head_lamp_press` in `PreUpdate`
  (after `InputSystems` and after the `InputCapture` set: the two systems that
  take the keyboard first, `ui::map_input::capture_note_keys` for a map note and
  `cutscene::swallow_input` for a scene) records a press the frame allows
  before `StateTransition` in a `HeadLampPress` flag, and
  `toggle_head_lamp` in `Update` (before `interact_vehicle`, with no run
  condition) takes that record every frame before anything can return and
  acts on it only if the frame still allows it then. The flag is written and
  reset in the same frame, so a press never waits for a later one: a frame
  that pauses, dies, loads or begins a cut scene drops it, a press at the wheel
  is refused (it runs before the F that leaves the seat, so F+O when getting out
  does nothing; F+O when getting in still toggles, the stalker being on foot
  when it reads), and a frame that ends a pause, a death or a scene never recorded
  it. One press needs both halves in the same frame: `ButtonInput::just_pressed`,
  which says the game still owns the key (the capture systems clear it while a
  note or a scene has the keyboard), and a non-repeat `KeyboardInput` message,
  which says the window sent a real key-down (an OS repeat re-inserts a press
  into a key that a note or a scene cleared while it was held). The messages
  are read to the end every frame, in `capture_head_lamp_press`, in every
  phase, even when it then records none of them: a press made while paused,
  loading or dead never waits to act later, two real presses in one frame
  toggle once, and nothing is left for a later frame. The toggle does nothing
  while paused, in a cut scene, dead, in a vehicle, or while a map note is
  being typed. Lighting is separate: `light_night_lamps` stays in the
  `Update` chain (after the vehicle interaction and movement), only reads the
  mode, and shows the choice on the same frame the toggle made it, so the F
  that leaves a seat and an O on the same frame still see the seat. Nothing
  about the choice goes into a save: a new game or a load from the splash
  spawns the lamp fresh at automatic (a load in place from the pause menu,
  which keeps the running stalker, keeps its current choice). Tests
  `automatic_lamp_follows_the_dark`, `a_press_flips_the_lamp`,
  `a_manual_choice_holds_across_dusk_and_dawn`,
  `only_a_fresh_key_down_is_a_toggle`,
  `no_toggle_while_a_note_a_scene_or_the_wheel_has_the_keys`,
  `the_bow_lamp_shines_only_in_the_dark_and_in_flight`,
  `the_toggle_press_flips_the_head_lamp_in_the_world`,
  `the_toggle_does_nothing_at_the_wheel`,
  `a_press_on_the_resume_frame_is_refused` (through the real `StateTransition`
  schedule, for `Paused` and `Dead`),
  `a_press_on_the_frame_a_scene_begins_is_refused` (the scene cued in `Update`
  and entered in the next frame's transition),
  `a_press_the_transition_drops_never_acts_later` (a pause begun on the
  press's own frame),
  `two_genuine_presses_in_one_frame_toggle_once`,
  `a_repeat_alone_does_not_toggle_the_lamp` and
  `a_refused_frame_leaves_no_press_for_a_later_one`, plus, through the real
  note and keyboard path in `ui/map_input.rs`,
  `a_genuine_key_down_switches_the_head_lamp`,
  `typing_o_into_a_note_leaves_the_head_lamp_alone`,
  `a_held_o_repeating_after_the_note_closes_does_not_switch_the_lamp` and
  `o_and_enter_in_one_frame_leave_the_head_lamp_alone`, and, through the
  scene's own reset in `story/cutscene.rs`,
  `a_swallowed_press_never_switches_the_head_lamp` (a repeat that really
  re-inserts `just_pressed` after the scene ends).
- **Anomalies** (`src/zone/{anomalies,field,tells}.rs`): the novel's ten kinds
  (`AnomalyKind`; what each does to a vehicle and its crew: **Vehicles
  judged and wrecked**), in a fixed table (`placements`): nine on open ground in the
  Zone, the Garage's witch's jelly pit, silver cobweb and shadow, and a
  mosquito bald 45% of the way from the 27th marker to the Garage, then Chapter 4's 27
  hazards and the crater seal's bald, then the scatter's 46 (indices 41-86, below)
  and the maze's 66 wall rows (indices 87-152, **The maze** below),
  appended so the first 13 keep their indices (see
  **Chapter 4**: sleepers, linked bolts, a grinder spanning the crater road, a shimmer
  that is sent). **What the eye sees is gated** (`tells::shows_tell`): the
  forces (bald, grinder, heat patch, burning fluff, lightning bolt) and every
  witch's jelly (nothing else gives it away) keep their tell as it is; of
  the scatter rows of the four pale kinds (cobweb, merry ghost, shadow,
  crawling shimmer) a stable hash of the row index keeps one in three
  (65 of 197: ghosts 39 of 124, shimmers 25 of 70, cobwebs 1 of 3) and the
  other 132 have no mesh, particle or effect at all (no ghost leaves
  either; a hidden cobweb keeps bare, invisible thread transforms so a body
  brushing it still tears them with the crackle; a kept cobweb attaches its
  shared mesh and material to each thread child, not the anomaly root, so the
  threads can appear and tear independently; a hidden shimmer still drifts).
  Rows 0-40 (the story's) all keep theirs. Overall 641 of the 773 rows show a
  tell (83%), 132 none. Physics, footprint and sounds do
  not change, and K still outlines every anomaly. **An interaction shows
  the limits** (`zone/reveal.rs`, component `Reveal`): when the stalker's
  own act finds an anomaly (a nut, stone or other thing thrown or laid
  coming down in it, a nut flying over a reacting one, their death in it) or
  the stalker or the car they drive comes into its footprint (judged at
  their height along the whole step, so even a fast crossing is caught.
  For a vehicle, the path follows the driven hull up to its final braking
  step. A jump over a low anomaly or a slung rescue flight is no entry, and
  the step must start outside the current footprint so a drifting shimmer
  sweeping over the stalker does nothing), the true
  `Footprint` outline (`footprint_outline`, a linked bolt's whole gap) is
  traced 0.15 m over the ground in a bright cyan-white gizmo line 4 px wide
  (so it stays readable at every zoom; the outline itself is never
  enlarged), held 6 s and faded over 2 s; a new interaction restarts it,
  hidden kinds and visible ones alike. Stones put down with R or U lie
  outside a footprint and restart nothing, so a ring of them round a large
  anomaly outlasts the trace: the duration is a ruling to confirm with the
  player. A load in place, a death's respawn and the save going back into the
  Zone clear the traces of the save they left in the frame the message
  lands: in PostUpdate after Update's writers and after save restoration and
  transform propagation, before drawing and Last's gizmo preparation. The
  place they are put is where the stalker starts, not a step. It is not saved,
  pencils nothing (`Found` alone does) and a creature's death or K starts none. Otherwise each is
  invisible or near so until the stalker's own act finds it (`Found`, which
  only pencils it on the map); one pure rule (`effect`) says what it
  does to a victim (offset, height, moving, prone, living), tested without a
  world. Radius and reach (m): bald 4.5 / 25 (it kills anything under it,
  the galosh too); meat grinder 3 / 3 (kills the living, then lies spent
  600 s); witch's jelly 1.6 / 0.6 (a leg in it goes soft, `Effect::Maim`:
  `Maimed` halves the stalker's walk, stops running and jumping and wobbles the
  left shin 0.2 rad, until a respawn or load or the hangar yard, `cure_in_yard`;
  it kills a body lying in it, one standing in it 3 s, `JELLY_IMMERSION` counted
  in `Immersed` and wearing off as fast once clear, and the galosh); burning fluff 10 / 3 (harmless to a
  suited stalker); silver cobweb 1 / 3 (a touch starts `HeartFailure`: the
  stalker drops dead 180 s later, wherever they are, every other anomaly
  still taking them meanwhile; dying of anything else clears it,
  `heal_on_respawn`); merry ghost 3.5 / 3
  (a scatter row's by its own size, 0.5-4 times that, `Anomaly::variety`; active 14 s of every 45; it kills a body standing in it and throws one lying
  low 2-4 m straight out, clear of its whirl when that is in reach, alive:
  `Effect::Shove`, `shove`, `Shoved`, landed on the ground by `throw_shoved`); shadow 1.5 (harmless); lightning 4 / 12 (a bolt
  every 9 s after 1.5 s of sparks; prone bodies are spared); heat patch
  12 / 3 (scorches after 2.5 s); crawling shimmer 6 / 8 (a scatter row's 0.5-2.5 times that, its footprint,
  refraction sphere and lethal reach scaling together; takes only what
  moves: walking, running, crawling or climbing; a body standing or lying
  still, the stalker prone or Arthur down, is spared, `Gait::is_moving`, test
  `a_shimmer_spares_a_body_lying_still`); the ramp grinder reaches 4.8. Every `Mortal` body is a victim, judged on
  its own: the stalker on foot (aboard the galosh, the galosh is: not living, moving
  while under way; the car and the carrier are safe) and Arthur on Chapter 4's walk
  (`Stride` is his gait). Heat-patch exposure (`Scorched`) and a cobweb's
  `HeartFailure` are per body, and the first death in a frame is the only one. A
  body marked `Spared` (Arthur while the sacrifice plays) is left be. A kill writes
  `Died { who, cause: Cause::Anomaly { kind, index }, at }`, and a cobweb's heart
  failure `Cause::HeartFailure { index }` (the cobweb's row: the game's books
  only, never shown; the splash reads as any other death, test
  `a_heart_stopped_by_a_cobweb_reads_like_any_other_death`). An anomaly going off
  writes `AnomalyDischarged { index, kind, at }`: a body or the galosh taken, a
  nut slammed by a bald, each pole of a bolt as it strikes (test
  `simultaneous_discharges_keep_their_sources`); a cobweb's touch writes none.
  The footprint is one rule (`zone/field.rs`): `footprint_offset` measures on the
  ground plane from the centre, or along a linked bolt's segment, and
  `footprint_edge` gives the signed distance to the edge (negative inside; above
  the reach never inside). `effect`, `trigger_anomalies` and `wake_sleepers`
  judge by it, and `AnomalyField` (`edge_distance`, `within`, `near`) asks it of
  every anomaly, found or not, read live (a linear scan). **Each anomaly
  has its own footprint** (`zone/footprint.rs`, `Footprint { radius, shape }`):
  a radial profile r(θ) = radius·(1 + Σ k=2..5 a_k cos(kθ + φ_k)), θ from +X
  toward +Z, so no form but the bald's is a regular disc. `edge(offset)` is
  the signed distance (|offset| − r(θ)), `reach_toward`, `extent` (farthest
  reach) and `outline(n)` (points for drawing). Every reader takes it: the
  field, `effect`, wake-ups, the shove, nuts, the hulls, the wreck squash,
  the K highlight and map pencil (`footprint_outline`), the jelly skin and
  heat pockets (kept inside the outline), the dumps. Sizes and shapes are baked
  (`zone/footprint_bake.rs`, `cargo test bake_footprints -- --ignored
  --nocapture`) into `zone/footprint/rows.rs`, one per row in save order,
  append-only and digest-pinned (`the_committed_footprints_never_change`).
  Scatter rows (41+) draw a seeded factor of the kind's radius: balds ×3-7
  (13.5-31.5 m, `LARGEST_BALD`), round, reach still 25 m; lightning
  ×0.8-1.25; jelly, heat, fluff, ghost, grinder ×0.6-1.6; cobweb and tyre
  shadow as authored and round. Non-round outlines wobble 15-35% in all
  (smooth, never under half the radius). Where growth would newly break a
  clearance the base disc kept (playable dry Zone ground off the yard, roads
  but for grinders, sites but for jellies, 8 m off routes and openings, the
  corridor to every other row, the routes' pass width), the factor shrinks
  to the largest that fits (binary search): balds 43 and 46 sit at a road's
  edge and stay ×1.0, fluffs 64-67, ghost 75 and heat 82 shrink too. Story
  rows 0-40 keep their authored reach: their outlines wobble 15-22% inside
  the authored disc (`extent` ≤ it), turned so Chapter 4's panic marks stay
  0.5 m inside; balds, cobweb, shadow and the ramp grinder stay discs. A
  linked bolt's gap is still the segment between its poles (positions are
  frozen with the rows).
  Tells are code-built (`tells.rs`) and are the phenomenon itself: no
  symbols are drawn on the ground (the bald's glossy star,
  the grinder's tar candles and the heat patch's ash disc are gone, user
  ruling 2026-12-01), and finding one marks nothing in the world (no
  stakes, no hover text): the stalker has his nuts, which lie where they
  fall (up to `MAX_NUTS` 60, the oldest picked up, gone with the Zone on
  leaving the game; not saved), and his map's pencil marks. Each kind's
  signature:

  | Kind | Look | Sound | Behaviour |
  |---|---|---|---|
  | Bald | weeds, grass and reeds pressed outwards; metal scraps squashed thin | thrum and hiss | yanks a nut down, slams it flat and leaves a mud impact; crushes anything under its 25 m reach; its thrum is heard 3 to 15 m from its edge by its size |
  | Grinder | stems bent into a spiral, wrung sheet metal; a slow twisting column of bent air, 3.5 m, still while spent; carcasses and flies of what it took | creaks as it settles after feeding; a hush in the ambience armed or spent | lets a nut pass; wrings the living, then lies spent 600 s |
  | Witch's jelly | a dark lumpy skin heaving (0.09 m, ±40% every 4.5 s), three bubbles swelling and bursting (3.7 s), cold blue flames at night (outside 05:30-20:30) | fizz, bubbles popping | swallows a nut; softens a leg |
  | Burning fluff | 18 white tufts drifting on the `Wind`; pillars of vapor rising from the patch (see below) | silent | burns the unsuited |
  | Silver cobweb | threads that show after 1.5 s within 6 m in the dim | a dry crackle when torn | the heart stops later |
  | Merry ghost | dead leaves circle and tumble in its dust devil over a heap of planks; calm after | a rising whistle (a bigger one's lower: pitch / sqrt(size)), a gust as it whirls (louder the bigger; the birds flush) | flings a nut up; shoves or kills while it plays |
  | Shadow | a tyre whose shadow falls toward the sun | silent | harmless |
  | Green lightning | lilac sparks for 1.5 s, then a bolt; scorched glassy streaks across a linked pair's gap | a buzz rising to the crack and thunder | strikes every 9 s, a nut too; the prone are spared |
  | Heat patch | dry, brown, cracked soil; 2-6 pockets of heat haze rising 1.4 m and thinning every 6.5 s, inside its own outline; pillars of vapor on one patch in three, 1-4 small pet clouds hovering at 2 m on the other two (see below), no fog cover; steam after rain | a whine; heat-dried grass crackling underfoot | a nut glows; scorches after 2.5 s |
  | Crawling shimmer | a refracting lump of air drifting ±45 m, by its row's size and pace (below) | ticks like a clock, as fast as it drifts | takes whatever moves |

  **Environmental remains** (`zone/remains/seeded.rs`, generated
  `seeded_rows.rs`): an independent, immutable hint catalogue, not part of
  a phenomenon's procedural tell or its saved victims. Of the 773 rows,
  **109 carry 225 pieces**. The kind chooses a recipe; fixed row/slot hashes
  choose admission (15% candidates for ordinary kinds; all candidates for rare
  kinds), bearing and yaw. A group is omitted if its whole recipe cannot fit.
  `tools/bake_seeded_remains.py` bakes once from the save-order world dump
  (including linked bolt segments), terrain masks and completed collider
  sweep. Regenerate from a single revision in an exclusively owned build checkout (or the serialized build
  queue):

  ```sh
  export WORLD_DUMP_DIR="$PWD/target/world-dump"
  export CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_BUILD_DIR="$PWD/target"
  mkdir -p "$WORLD_DUMP_DIR"
  cargo test --release dump_ -- --ignored
  cargo run --profile playtest -- --dump-colliders "$WORLD_DUMP_DIR/colliders.csv"
  python3 tools/bake_seeded_remains.py "$WORLD_DUMP_DIR" "$WORLD_DUMP_DIR/colliders.csv"
  ```

  The generator reads the dump's `anomalies.csv`, `masks/{meta.json,field.bin,masks.bin}`,
  `dressing_pillars.csv` and the specified complete collider sweep. Its
  generated header records the source revisions and a 64-bit FNV-1a digest
  of the canonical anomaly CSV data lines (one LF after each row, no
  header or comments). The live placement test recomputes the same text and
  digest, so a changed or appended anomaly requires a rebake. The generator
  refuses a world dump whose files name different revisions and a collider
  sweep of another revision than the dump (the game writes that revision
  from `git rev-parse HEAD` in its working directory, so run the sweep from
  the checkout the dump came from). Bake from a clean checkout: a dirty one is
  named `SHA-dirty`, which refuses a sweep taken after an untracked file
  appeared and cannot tell two dirty states apart.

  | Kind | Rows | Pieces per group |
  |---|---:|---|
  | Mosquito bald | 45 | Flattened bird, partial skeleton |
  | Meat grinder | 2 | Six candle figures, existing relative pattern |
  | Witch's jelly | 4 | Softened boot, lead canister |
  | Burning fluff | 6 | Rubber suit, metal scrap (wire placeholder) |
  | Silver cobweb | 1 | Ampoules, ceramic container (valuables placeholder) |
  | Merry ghost | 20 | Papers and boards, cracked mask |
  | Shadow | 1 | Boot pair |
  | Green lightning | 9 | Fern scorch decal on ground, boot pair |
  | Heat patch | 13 | Burst bottles, bird carcass |
  | Crawling shimmer | 8 | Metal scrap, cracked mask at home footprint |

  Placement targets 2–4 m radially from the footprint rim; the actual
  distance to the owning footprint is 1–4 m (linked bolt segments can
  shorten it), except for the two cases below. Each piece is at least 1 m
  off every other footprint, away from roads, deep
  water, woods, the hangar yard and static collider pillars (1.1 m bake
  buffer). Rare kinds may lie in a site's clearance mask, but not on its
  solids. The live placement regression checks the Zone/yard and terrain
  masks, actual linked footprint edges and posed site, scenery, rock and
  dressing pillars (1.1 m clearance with 1 cm tolerance for dump rounding,
  without streaming the world).
  The bake rejects steep or wet terrain using a conservative four-by-four
  sample neighborhood. The only permitted overlaps with the owning
  anomaly are:

  | Exception | Placement |
  |---|---|
  | Heat patch's bird carcass | Inside at 65% of the directional radius; bottles outside |
  | Grinder's candle figures | May be inside, but the six-piece historical pattern must stay together and off roads; both baked groups are outside |

  The 2026-12-01 removal of procedural ground marks remains in force.
  The grinder's old six offsets and turns (row index, 1.9 rad step, hash
  salt 41) are used as an actual environmental prop cluster, not a second
  tell. All seven grinders sit on roads: the two groups that pass clearance
  translate together onto their verges, preserving their pattern; the other
  five have no clear group within 10 m. No seeded hint has a collider or
  a collectible ID. The scorch is an atlas quad tilted to local ground,
  0.08 m up. At Zone entry each baked row samples `Terrain::mesh_height_at`
  once for its pose and joins the same 128 m tile index as models and
  particles, including tiles with neither of those. The
  existing dressing stream admits at most one tile per frame, within two
  tiles of an anchor: at most six additional pieces, twelve mesh entities
  (near/far tiers), plus the shared tile parent if new. A single anchor's
  densest 5×5 neighborhood is centred on tile (-1, -1) and holds 33 pieces
  (59 mesh entities, regression-tested from the rows); their shared
  models follow the small-prop catalogue budgets, and no new GLB is loaded.
  Position and identity are unaffected by death, load, or tile admission,
  and never use the victim log or its 24-group cap. See **Zone models** and
  **Saves**.

  Walking creatures independently sense the grinder, bald, bolt, jelly,
  heat and ghost in roughly two cases out of three (per creature, not per
  pack or per anomaly). Their footprints' keep-outs beyond the edge are
  respectively 6, 4, 5, 2, 3 and 4 m. The other kinds have no such keep-out.
  A sensing mutant whines (Mutt) or snorts (other species); an oblivious
  victim leaves its body without pencilling or briefly revealing the
  anomaly. See **Mutts and the anomalies**. Machines retain all six
  keep-outs and birds still steer around anomaly columns.

  **Pillars of vapor** (`zone/tells/vapor.rs`): burning fluff and one heat
  patch in three each stand up to 3 (Modest), 5 (Strong) or 7 (Exceptional or Ultra) soft,
  widening columns of vapor (one shared mesh and material, alpha-blended,
  fading at foot and top, leaning with the wind, kept inside the footprint
  and hidden while the patch is calm). `plumes(radius, humidity, cap)` says
  how many show and how tall and wide: `count = round(radius / 6 * (0.5 + 1.5
  humidity))` (at least 1), `height = (3 + 0.6 radius) * (0.6 + 0.8 humidity)`
  m, `width = (0.5 + 0.1 radius) * (0.7 + 0.6 humidity)` m at the foot, with
  `humidity` from `Weather` (0-1); a 12 m patch shows 1 pillar of 6 m in
  dry air and 4 of 14 m in saturated air. A heat patch covers no fog (user
  ruling 2026-12-05); only burning fluff does: `feed_vapor_fog` hands the 4
  fluff patches nearest the camera (within 900 m, not calm) to the fog pass
  (`VaporFog`, the crate's `DenseFog`; the `sources` and `source_look` uniform fields, `VAPOR_SOURCES`),
  and the library's `dense_over_sources` replaces the fog over the
  footprint with dense vapor (3 m visibility, up to 7 m high, curl-noised),
  fading into the ordinary fog from 0.45 of the patch's radius out to its
  rim, so no clean line shows. Its strength is 0 in clear air and grows with
  the fog tendency (from 0.15, full by 0.5) and the patch's size; the march
  only reaches up for it while some source is on. No budget beyond
  the tier's cap is spent on pillars.

  **Small clouds** (heat patches only): the other two in three heat patches
  stand no pillar; they carry a `Cloud` marker and 1 to 4 small pet clouds
  instead (`zone/tells/vapor/clouds.rs`). The pick is `keeps_pillars`: among
  the heat rows in row order (baked and hand-placed alike, the table's
  `Anomaly::index`) the rows ranked `% 3 == 2` keep their pillars, so
  appended rows never move an earlier pick. That is the plain rows' rank
  (`influence::plain_rows`), on purpose: a plain patch has no soil look, so
  it keeps its pillars and is never only a cloud; the clouded ones keep
  the cracked soil. Everything else of a heat patch is unchanged (haze,
  whine, steam after rain, effect, K, the nut's reveal). GPU cost, measured 2026-12-05 on the RTX 2060 with the
  tier forced (`--gpu-tier modest` and `strong`, standing 12 m from the 18.6 m four-cloud patch, row 122, while
  other jobs compiled): `gpu_ms` median 12.2 and p95 15.3 ms on both tiers, inside the 16.7 ms budget, so the
  clouds need no thinner shells on the Modest tier (a weaker card than the proxy is unmeasured). The count comes from
  the patch's radius (`cloud_count`, the real heat rows run 7.3 to 19.2 m):
  1 under 10 m, 2 under 13 m, 3 under 16 m, 4 above. Each cloud is a child of
  the patch, a soft puff about 4.7 m wide and 2.4 m tall (the mesh scaled 3x; one shared mesh of five overlapping
  lobes, each three nested shells of vertex alpha 0.17, and one shared
  alpha-blended `StandardMaterial`; no per-cloud clone), hovering 2 m over
  the ground under it (`Terrain::height_at`, so it follows slopes) with a
  0.25 m bob (`cloud_lift`). `drift_clouds` moves it every frame (beyond 300 m of the camera a cloud is
  hidden and not moved: its pose depends only on time, so it resumes cleanly) in a lazy
  loop about its own home bearing (`cloud_offset`, periods of about 55 and 75
  s), pushed downwind by up to 3 m, and holds it inside the patch's outline
  (`Footprint::reach_toward`) with 2.4 m to spare, so no cloud ever leaves
  the patch whatever the wind. A cloud does not shy from the stalker. The
  patch's calm hides them as it hides pillars. They are ordinary lit
  geometry: the ground fog pass fogs them with the scene by depth, the sun
  and moon light them, and a faint warm emissive (the heat's glow) keeps
  them from going black at night. No fog source is spent on them.

  **Plain rows** (a harder Zone, user ruling 2026-12-03): every third row of
  a kind (`index % 3 == 2` counted among that kind's rows, baked and
  hand-placed, in row order; `influence::plain_rows`) is baked into the
  ground influence mask with nothing: no mud, no soil, no glass streaks, no
  pressed or folded plants. A linked pair of bolts is plain together, as its
  first pole is. Only the look goes: the effect, sounds, air tells (haze,
  vapor, fluff, the bald's scrap), the nut's reveal, K, artifacts and
  carcasses are the kind's own. Pinned (rows below 151; later rows are
  appended after them and never move a pick): balds 12, 17, 23, 35, 38, 42,
  45, 48, 89, 93, 98, 102, 108, 113, 123, 127, 132, 135, 139, 144; grinders
  39, 53; heat patches 82, 85, 88, 96, 106, 111, 117, 121, 129, 141, 147,
  150; bolts 33, 34, 80, 81.

  `zone/influence.rs` bakes the fixed placements into one 1720 x 1720
  RGBA8 image at load (one texel per 2 m, 11.3 MiB): R/G encode outward
  direction, or a linked bolt's fixed transverse axis; B tapers the effect
  by distance to the footprint edge; A gives the kind, read without
  filtering. `plant_wind.wesl` bends both plant LODs from
  their roots; plants in the mask keep these LODs instead of swapping in a
  full scan with unbent materials. Batched reeds read the same cells when
  built. Folded plants have expanded frustum bounds but still crossfade
  from the root. `terrain.wesl` blends strengths by kind: a bald's ground
  becomes its own dark, wet, churned olive-black mud (kind 1: silt of albedo
  about 0.04, toned by two broad value noises, one turned against the earth
  map, so the earth map's 1.8 m tiles add only grain and do not repeat as
  scales; small black standing puddles, 2-5 % of it, where a finer turned
  noise meets the broad noises' hollows; roughness 0.6 and 0.08 in the
  puddles; the sky's reflection cut through `specular_occlusion` to a quarter
  at grazing angles (0.85 from above), so the matte mud does not mirror the
  sky like ice, and to 0.25-0.95 in the murky puddles; the normal pulled
  toward the mesh's; all feathered out by the B taper so a 13.5 m or a 31.5 m
  disc fades into the surrounding ground), dry heat patches' baked soil and glaze streaks
  along linked bolts; a heat patch or bolt overlapping a bald paints over the
  mud. Procedural detail (`SURFACE_PROCEDURAL`, `terrain.wesl` `mud_ground`,
  bindings 126-128): the baked `mud` set (3 m tile, 1024 squared, 2.9 mm a
  texel: clods in two warped layers (14 and 7 cm cells, each shifted by a smooth
  noise of up to 4 and 2.4 cm so no lattice shows), crumbs, smeared ridges and broad ruts; A the troughs' water
  film) sets the colour (times the broad tone noise), roughness and normal in
  place of the earth map's grain, sampled by `stochastic_turned` (each 3 m
  lattice point turns the maps by its own angle, the normal's xy turned back) with
  the highlight's widening (Toksvig) from one plain tap of the normal map; the puddle share is no longer 2-5 % but
  grows with the weather's `puddles` (`surface_weather.y`): the hollow depth
  under which water stands climbs from `MUD_PUDDLE_DRY` 0.25 (today's 2 %) to
  `MUD_PUDDLE_FULL` 0.39 (a quarter of the mud, the hollows' 25th percentile),
  the maps' height joining the noises in the hollows, the troughs' film
  thickens with it, the puddles flatten the normal and ripple while it rains
  (`mud_normal`). Classic keeps the old block word for word (`mud_ground`'s
  other variant) and binds the default image in 126-128.
  `cargo test --release --test terrain_shader -- --ignored` compiles
  `terrain.wesl` offline the way Bevy's shader cache does (WESL imports resolved
  from the cargo registry's Bevy sources, shader defs as features) and validates
  it with naga, for the forward, forward + `DISTANCE_FOG` and deferred-prepass
  variants; it cannot see a def Bevy adds at runtime, so a shader change still
  gets one playtest. The texture does not alter
  collision or what is found.

  `tells/weathered.rs` reuses meshes across ghosts and heat patches: each
  playing ghost lifts twelve dead leaves, and each wet heat patch lifts
  three wisps. `Weather::ground_wetness` follows rain and fades over the
  first three game hours after a rainy day; high humidity alone is not
  rainwater. The grounded `MetalScrap` is a painted Blender-baked sheet
  (100 near triangles, 50 far); a grinder twists its silhouette, while
  a bald presses the same debris to 8% height. These are isolated pieces,
  not an outline or a change to the ground collision mesh.

  The heat and grinder air (`Haze`, `waver_haze`) is a lumpy mesh with a
  wandering outline (`air_lump`, `twisted_column`, laid out from the
  anomaly's own `radius`) in one shared material: `specular_transmission` 1,
  `ior` 1.12, `thickness` 0.8, roughness 0 (Bevy then takes its single-fetch
  path, no blur taps) and reflectance 0 (no glint, only the bend). On a
  Modest `GpuTier` it is a faint alpha veil instead (alpha 0.06), so no
  screen copy is made for it. Tests
  `bald_heat_and_grinder_mark_nothing_on_the_ground`,
  `on_a_modest_gpu_the_air_is_a_faint_alpha_haze`,
  `the_other_tells_are_unchanged`. The shimmer is a transmissive sphere (the
  `PlayerCamera` carries `ScreenSpaceTransmission`; without it Bevy 0.20
  draws a transmissive material opaque black). The shimmer drifts
  ±45 m over 150 s along a line parallel to the marked road, 38 m off it
  (`Drift`; test `the_shimmer_keeps_off_the_marked_road_until_it_is_sent`),
  until Chapter 1 sends it across once (`Drift::crossing`). No route steers
  round a found anomaly (`orders::Routing` plans round solids, deep water and
  grades only): the stalker keeps clear by memory and his pencilled map, so a
  click across a known bald walks straight into it (test
  `a_foot_order_walks_straight_through_a_found_bald`). Found
  indices are saved (`found` line, `Discoveries`). New rows are baked offline,
  never at load (`src/zone/bake.rs`, `cargo test --release bake_scatter --
  --ignored`): a jittered 8 m lattice (±3.2 m, `lattice_hash`) over the Zone
  inside the edge mist's 200 m band and 10 m off the Perimeter wall, each spot
  excluded (yard, water, 15 m either side of the marked road, Chapter 4's
  track and its quarry and crater ramps, 30 m around rows 0-40) or scored for
  the kinds whose rule it meets (jelly: 0.4 m below its 6 m ring on ground
  under a 35% grade, preferring sites and road shoulders; grinder: within 6 m
  of a road, on ground under 35%, where the free width between footprints and
  banks over 35% is under 14 m (every such spot is on the railway's bed); bald
  and ghost: grade under 5% in the open, the ghost within 40 m of a site;
  lightning: `Wetlands` wetness over 0.5 within 25 m of the railway or metal,
  paired 8–14 m; heat: grade under 8%, dry, 40 m from water; fluff: 4–20 m
  off the railway or the pylon line; cobwebs by hand). It reads the ground
  through `world::dump::Ground`, the cells `dump_masks` writes, and writes
  `scatter_lattice.csv` (every spot, its verdict and, when legal, its measured
  features), `scatter_candidates.csv` (kind, spot, score, lightning partner)
  and `scatter.json` (every row, the routes and the sites' footprints) beside
  the world dumps; `python3 tools/plot_scatter_overlay.py [--scale 2]` draws
  them over the hillshaded ground as `scatter_overlay.png`. The 2026-12-01
  bake: 105 640 spots, 101 523 legal (water 883, routes 1 720, rows 823,
  outside 691); candidates jelly 4 129, grinder 113, bald 8 487, ghost 558,
  heat 17 420, fluff 2 184 and lightning none.
  **Selection** (`select`, `QUOTA`): the batch appends 46 rows, indices
  41-86 (`src/zone/scatter.rs`, generated `scatter/rows.rs`, sorted by kind,
  then west to east): bald 10 (41-50), grinder 4 (51-54), jelly 8 (55-62),
  fluff 6 (63-68), cobweb 3 (69-71), ghost 4 (72-75), lightning 3 linked
  pairs (76-81), heat 5 (82-86). Kinds choose in order of
  scarce ground (cobweb, lightning, grinder, ghost, fluff, jelly, heat,
  bald), each best score first (ties by a hash of the spot), on the 0.1 m
  grid the table is written at. A row joins only if: it is on legal ground;
  its reach keeps 5 m (`ROUTE_BED`) from every marked route's middle line
  (a bolt's middle too); it lies 20 m from any row and 60 m from one of its
  kind, rows 0-40 included, but for its own bolt partner; the batch spreads
  each kind 200 m apart (`SPREAD`; not lightning or the cobwebs); and the
  batch covers at most a quarter of the 3 m corridor round any site's
  footprint (`CORRIDOR`, `CORRIDOR_SHUT`, sampled every 2 m), so no row
  shuts the only way in. A kind that cannot fill its quota fails the bake
  (`Shortage`); a bake whose rows do not begin with the committed table
  refuses to write (the save keys anomalies by index: a later bake only
  appends). **Lightning** finds no spot by its rule: the marsh's wet ground
  lies at least 63 m from the railway and 132 m from metal. It falls back
  (controller ruling, 2026-12-01; thresholds unchanged) to legal spots with
  wetness over 0.5 ranked by `wetness + 1 - nearest(railway, metal) / 25`, in
  pairs: the three pairs lie on the marsh's east rim, 66-96 m from the
  railway and 294-359 m from metal (wetness 0.50-0.60). The **cobwebs** are
  hand-picked dim interiors: the most-roofed walkable cell, reached on foot
  from outside, of the old factory's hall (150.5, 236.5), the plague
  quarter's house (415.7, 78.7) and the brick factory's shed (29.1, 305.0),
  found in the 2026-11-30 colliders dump (a pillar more than 2 m over the
  ground overhead, none at body height). `placements()` appends the batch
  after the seal (`scatter::rows`: its baked footprint, always on watch, a
  bolt's `link` its partner's index); tests pin rows 0-40
  (`the_hand_placed_rows_never_move`) and the batch
  (`the_committed_rows_never_move`), and a saved find in the batch is found
  again on loading. Each row takes its sounds from its kind; the sparse
  environmental remains are baked separately, as described above. One gap is left: the fluff at index 65 and the heat
  patch at 85, by the railway south of the level crossing and some 290 m off
  Chapter 4's walk, leave 5.5 m between their edges.
  **The maze** (`src/zone/maze.rs`, generated `zone/maze/plugs.rs`; user
  ruling 2026-12-02): rows 87-152, 35 mosquito balds and 31 heat patches,
  round and sized by design (7.3-31.5 m; `ScatterRow::sized`, the footprint
  bake keeps them round), lie in four walls across the open fields north to
  south, east to west: breach (x 533, 19 rows), suburbs (x 264, 13), factory
  (x 97, 12) and railway (x -510, 15), plus seven single heat trips, five on
  the marked road and two on Chapter 4's track. Each joint between two rows
  is closed by a plug of dead groves (74 plugs, 544 m; DressingLab's
  `maze_plug`, forced, flush end to end; colliders `PLUG_HALF` 1.4 m deep),
  and each wall keeps two gaps (14 m and 12 m): one some 70 m off the marked
  road, one some 30 m off Chapter 4's track, on opposite sides. Only heat
  lies on a road (a moving vehicle crosses heat unharmed, **Vehicles judged
  and wrecked**): where a wall crosses a road one heat patch spans it between
  the marker poles (3 m clear), so the car keeps its road while on foot the
  road's line is tripped. The walls end in the Zone's wooded belts (z about
  +-430), so the outermost ways run round their ends. The Golden Sphere
  keeps its one entry past the ramp grinder; no wall touches the crater
  road. MazeLab lays the walls from `MazeLab/layouts/zone-walls.toml`
  (`mazelab.jl --layout`, on the bake's own spots, `dump_maze_spots`) and
  writes `maze_rows.csv` and `maze_plugs.csv`; copied to `<dump>/maze/`,
  `bake_scatter` appends the rows (each must suit its kind by the bake's
  rule on open ground, `maze::suits`; a wall may cross a marked route and
  stand close to another row) and writes the plug table. The rows keep
  clear of the baked artifacts as the artifact bake asks (25 m from a loose
  one, 1 m from a bred one; `dump_maze_artifacts`): artifact ids are
  saved, so a wall row gives way, never an artifact. Measured on the
  game's own 2 m grid (`maze::pins`, terrain, footprints and plugs; rocks,
  buildings and trees stream and are not in it), before -> after:
  Perimeter-Garage 3 ways, 1.029 -> 1.138, Perimeter-Quarry 4 -> 3 ways, 1.017 -> 1.091, Garage-Quarry
  4 ways, 1.002 -> 1.164 (distinct ways, best way / straight line); the marked road's
  longest untripped stretch 813 -> 123 m, Chapter 4's track's 925 -> 508 m; no
  ground sealed off the Perimeter (8 m² of grid slivers). Tests
  pin these (`the_walls_leave_two_ways_between_the_key_places_and_none_straight`,
  `the_marked_road_and_chapter_four_s_track_are_tripped`,
  `the_walls_seal_no_ground`), the rows (`the_maze_rows_never_move`) and the
  route tests walk the marked road and Chapter 4 round the rows and plugs
  (`player/orders.rs`). The rows breed no artifacts yet: that needs
  `bake_artifacts` on a fresh `--dump-colliders`.
  **The saturation** (`src/zone/saturation.rs`, tests only; rows 153-772,
  620 rows appended by `bake_scatter` after the maze's, `.sized` by design;
  2026-12-03, todo items "Saturate the whole Zone", "More merry ghosts, four
  different kinds", "More green lightnings" and "Crawling shimmers of
  different sizes and speeds", one bake). Random-sequential fill of the bake's
  legal lattice spots, a kind after another from the scarcest ground:
  lightning 5 pairs (10 rows), merry ghost 120, crawling shimmer 70, witch's
  jelly 60, heat patch 100, mosquito bald 260 (grinders, fluff and cobwebs
  keep to the first batch: their ground is road or interior). Each row's worst
  outline (mean radius x 1.35, a bald's 1.0) keeps 6 m (12 m of its own kind)
  from every other footprint, 5 + 4 m from every marked route (so the
  crater road and the marked road keep their beds: the Golden Sphere's one
  entry is untouched), clear of every site and its 3 m corridor, off water,
  roads (road mask under 0.5 over the whole disc, sampled every 4 m), the
  yard, the mist's band and the baked artifacts (25 m from a loose one, 1 m
  from a bred one), and off the **lanes**: the ways the maze's pins find
  between the Perimeter, the Garage and the Quarry on the game's own grid
  (`pins::Grid::way_paths`), widened 10 m either side. **Ghosts** need no
  site (the first batch's 40 m rule is dropped), only flat open sunlit
  ground, in four classes round-robin, 30 each: radius 1.75, 3.5, 7 and 14 m
  (0.5, 1, 2, 4 times the usual), `whirl_pace` = 1 / size, so the spin runs
  2, 1, 0.5 and 0.25 times the usual (small and quick to big and slow); the
  dust devil is `variety` times as wide and tall, its planks strewn as wide,
  the whistle `1 / sqrt(variety)` times the pitch and the gust `0.9 *
  sqrt(variety)` (0.7-1.6) as loud; the whirl's timing (14 s of 45) and the
  fling rule are the usual. **Shimmers** run 0.5-2.5 times 6 m, log-uniform;
  `drift_pace(variety)` is 3 at 0.5, 1 at 1 and 0.5 at 2.5 (log-linear
  between), the swing period 150 s / pace along a seeded line
  (`shimmer_line`, by the row's place), the sphere and its height
  `variety` times as large, the tick's playback speed the pace; the swing
  stays 30 m off every marked route; the open ground's and Chapter 4's sent
  shimmer keep variety 1 (rows under 41 are the story's). **Lightning** pairs
  (user ruling 2026-12-04, replacing the wet-ground fallback for the new
  pairs only; the first batch's three stay) stand on or beside a road, both
  poles on a road's shoulder reach (at most 11 m from its middle, the
  railway bed's 6 m counting too, never the marked road's or a story
  route's bed) and within `LIGHTNING_REACH` 25 m of the bake's metal (the
  substations, the rolling stock, the derailed train), 8-14 m apart with the
  bolt's middle the spot nearest metal and over a road, 30 m from any other
  bolt; the bolt's footprint may cover a road (it arcs over it). Such
  ground is scarce: five pairs fit (of eight wanted). The book names no
  places for the green lightning, so these follow the bake's rule alone.
  Jellies, heat patches and balds are sized as the first batch's kinds
  (jelly and heat 0.6-1.6 times, bald 3-7 times). The footprint bake wobbles
  them like any scatter row (a bald round) and found nothing to shrink.
  Density over the 675 ha of the bake's window: 153 rows (0.23 per ha) ->
  773 (1.15 per ha, 5.0 times), 1.6% -> about 8.7% of the ground under a footprint;
  every 500 m cell of the Zone's interior now holds 9-46 rows (before 0-30,
  most of them on the way to the Sphere); MazeLab on the 773: 4 ways each
  between the Perimeter, the Garage and the Quarry, directness 1.13 / 1.09 /
  1.15, the Sphere 1 way, 14 sealed pockets of 400 m2 or more (16 before), 83%
  of the walkable 598 ha in one open field (anomalies take 61 ha), the
  marked road's longest untripped stretch 91 m, Chapter 4's track 380 m
  (509 before: the bolts trip more of it). Pinned in
  `saturation.rs` (counts, the wave's digest, ghost classes and paces,
  shimmer sizes, paces and swings, bolts linked and spread, no row in a
  forbidden zone or overlapping another, density at least 4 times) beside
  the maze's pins, run with the wave counted as walls. The new rows breed no
  artifacts yet (that needs `bake_artifacts` on a fresh `--dump-colliders`;
  the artifact table and its digest are unchanged, and the one test tying
  artifacts to anomalies reads only rows that breed). Regenerate: `dump_`
  tests, `bake_scatter`, `bake_footprints`, a new dump, MazeLab, DressingLab
  (`--iterations 400000`: coverage 0.94; 120 000 left it at 0.88, 20 000 at 0.85) and
  `bake_dressing` (1 357 rows in 290 tiles, 10 stashes kept).
- **Zone dressing inputs** (`src/zone/dump.rs`, `src/story/dump.rs`,
  `src/world/dump.rs`; design 8, plan `2026-12-01-zone-ambient-saturation`,
  task 1): what DressingLab (`~/Projects/Hobby/julia-projects/DressingLab`)
  places the Zone's ambient items from, written by the ignored `dump_` tests
  beside the other world dumps. `anomalies.csv` is `placements()` row by row
  (index, kind, centre, radius, reach, `obvious`, `kept_out`, linked
  partner, then `extent_m` and the harmonics `a2,p2..a5,p5` of its outline),
  so it grows with the anomaly table; `zone.json` is the window
  the Zone's bakes cover (inside the 200 m edge mist, `zone::bake`).
  `story_routes.json` holds both chapters' complete routes leg by leg, which
  `routes.json` (vehicles only) does not: Chapter 1 by galosh from the yard
  to the Perimeter gate, marked to the 27th marker, unmarked to the Garage's
  landing, then on foot to the full empty; Chapter 4 on foot from the
  Borscht's door to the crawl hole, along the track to the quarry, down its
  haul road and down the crater's to the Sphere's pool. `roads.json` is every
  graded path (`roads::tracks`: routes, site drives, the railway bed, both
  ramps) with its surface and widths, the road and trail graph; `sites.csv`
  every site's kind, middle, footprint radius, entrance and junction;
  `alignments.json` adds the Perimeter wall and its two ways in (the
  Institute gate for the car, the crawl hole on foot); `zone_props.csv` the
  Zone model catalogue's files and sizes. `masks/meta.json` now also carries
  the stalker's wading depth (1.05 m), the car's ford depth (0.6 m) and grip
  grade (0.66) and the 128 m tile size, so approach corridors are walked and
  dressing is counted per tile the game's way. For MazeLab
  (`~/Projects/Hobby/julia-projects/MazeLab`, is the Zone a maze with
  several ways through) it also carries the standing body (`body_radius`
  0.35 m, `body_height` 1.8 m) and `step_height` (0.4 m), and `dump_dressing`
  writes the baked dressing rows as the game poses them: `dressing.csv` (row,
  look, x, z, yaw, scale, solid, unclimbable) and `dressing_pillars.csv`, each
  solid row's posed collider pillars in the `--dump-colliders` columns (model
  `dressing:<look>`, collider = row). The dressing streams by tile like the
  colliders, so a `--dump-colliders` file older than the dressing misses it;
  MazeLab reads both.
- **Zone dressing** (`src/world/dressing.rs`, `dressing/{kit,bake,particles}.rs`,
  generated `dressing/rows.rs` and `dressing/particles/rows.rs`; `src/zone/stash.rs`, generated
  `zone/stash/rows.rs`; design 8, plan `2026-12-01-zone-ambient-saturation`,
  task 3): the Zone's ambient items as DressingLab placed them, baked into
  Rust tables, never parsed at runtime (fixed data; no file system on the
  web; type-checked against `ZoneProp`/`ZoneDecal`; `DIGEST`, FNV-1a over
  the rows, fails a test on a hand edit). The rows are sorted by 128 m
  tile; at Zone entry `tile_index` joins their ranges with particle spots
  and cached seeded remains poses. `DressingPlugin` streams that union
  around every `StreamAnchor` within 2 tiles (one tile spawned a frame,
  nearest first; tiles leaving are despawned whole), each model item grounded on the lowest `mesh_height_at` under its
  collider's footprint corners plus its baked rise (quarry machines sunk
  0.8 m, searchlights on the tower roof at 8.76 m, wall marks at 1.6 m;
  any other row's rise is the 8 m dump grid's error and dropped). Tiers by size
  (`Reach`, meters past the 75 m tactical reach, 10 m fades): small gear,
  remains and nuts 20/60, cars, poles, weeds and marks 45/130, wagons,
  towers, pylons, machines and bogs 90/175, glassy trees 45/175 (their 38k
  middle tier, then the canopy's 496-triangle crown card); a look with a far
  file swaps to it at the first distance. Far tiers and the small items
  cast no shadows (the junction's 61 trail nuts and gear otherwise cost
  FPS for shadows nobody sees). Solid looks carry their generated
  pillars (`pillars/zone_*.rs`, `tools/sample_landmark_ground.py --cell C
  --spacing C/4`); pylons, towers, sensor poles, glassy trees, bogs and the
  dead grove are `Unclimbable`; metal underfoot on cars, stock and towers.
  The maze's plugs (`maze_plugs.csv`, **The maze** under Anomalies) are
  dressed by DressingLab's forced `maze_plug` item: dead groves end to end
  along each plug, flush with its ends, past the caps (152 rows in the
  2026-12-02 bake of 1 207).
  In a procedural detail the ten vehicle looks draw as weathered paint and rust
  (`LookKit::draw` tags both tiers; see *Weathered paints*, *Hull metal*).
  Every look but weeds and nuts has a tooltip (`Place::Dressing(Sight)`,
  `text::DRESSING_COPY`). Glassy trees are the dead tree with a clear-coated
  glass paint, nuts of old trails rusted dull, marks the decal atlas's
  arrow and danger cells (no drawn outline marks an anomaly: the tells are
  remains, gear, wrecks and carcasses). **Particles:** 40 leaf falls and 7 fly swarms stream under the same tile
  parents, including tiles that have no models; no collider, tooltip or
  saved prop ID. Leaf patches are ten lit ochre quads, looping down from
  3.1 m to 0.3 m over rendered ground with bounded horizontal `Wind`
  drift and tumbling. One shared mesh (60 vertices, 20 triangles) and
  one double-sided material, no texture or shadows; one entity and one
  mesh instance per row at the small reach. The static mesh stores scatter,
  phase and corner offsets; `shaders/leaf_fall.wesl` computes motion and
  normals in the vertex shader. One shared 32-byte wind/time buffer is
  updated in place, never the mesh. Like plants, the updater runs while
  paused to settle motion vectors, but the running-only wind clock holds
  both time and velocity still. No individual leaf entities.
  Fly rows attach the existing `Swarm::FOREVER` to a grounded entity
  (daytime only, twelve shared ico specks and the same spatial buzz as
  carcasses). Per fly row: 13 entities, 12 mesh instances, 960 triangles.
  The busiest particle tiles (3,-3 and 1,-8) each add 14 entities, 13
  mesh instances (at most 13 primary-pass draws before batching), 980
  triangles. No new GPU-tier setting; both effects stop moving on pause.
  The particle table is extracted from the saturation CSV (seed 1,
  120000 iterations, source 590351485d38); the pinned model table's later
  400000-iteration bake retained only skip counts, not particle coordinates.
  A combined rebake from the same CSV will synchronize their sources.
  The particle digest pins kind and coordinate bits. The bake rejects and
  counts anchors outside the playable map/Zone, in water deeper than 1.05 m,
  at cordons, or inside posed static site/train/dressing pillars at effect
  height; the pinned import is tested against the current world by the
  same rule. This does not check each drifting particle, procedural
  scenery or moving/streamed-only colliders.
  The model row IDs are unchanged. Only the remaining 16 crows and 4
  living dead rows warn once on entering; a look whose file fails to load is an
  `error!` naming the file, and its rows do not spawn. **Bogs:** each mud
  or oil bog row is a disc in `BOGS` (0.42 of the stand's footprint);
  inside it `footing_at` is mud (muddy steps) and the stalker is `Mired`:
  half the walking pace, no running (the controller's shared effort policy,
  not a second multiplier on top of mud or water). A raised solid such as a
  metal wagon overrides the bog underneath it. **Stashes:** six hollow stumps in
  the woods off the walks, each with a heap of nuts and a flask (the lead
  canister stands in), a `Collectible` of `Hoard::Stash` taken on foot,
  saved as `claimed stash N`; N is the row of the append-only stash table,
  so a rebake keeps the IDs saves hold. Nuts to throw stay unlimited.
  **Carried props** (`zone/carry.rs`, `dressing/moved.rs`; user ruling
  2026-12-02): R takes a loose prop to mark an anomaly the eye misses, as in
  life. Carryable is the const table `dressing::heft`: small are the boot,
  boot pair, softened boot, gas mask (and cracked), ceramic container,
  ampoule bundle and cairn stone (30 cm); big, needing a helper, are the
  lead canister (lead: two people), papers and boards (1.1 m) and metal
  scrap (1 m). Remains, carcasses, burst glass, the rubber suit and all
  fixed dressing (vehicles, stock, poles, towers, stumps, trees, plugs)
  never move. Spawned carryable rows carry `Carryable { row, placed }`. R on
  foot takes the nearest unmoved prop within 1.5 m (`CARRY_REACH`, across
  and up) into the `Inventory` as `Collectible { hoard: Hoard::Prop, id:
  row }`, under the artifacts' slot and helper rules and HUD lines (taken,
  `pickup_refused`); with none in reach it puts the last prop taken down
  1 m ahead of the feet toward the pointer's ground point (the way the
  stalker faces without one), turned that way, as `PlacedProps` (oldest
  first, at most `MAX_PLACED` 64: past it the oldest goes back to its baked
  row). A cairn stone is the exception: with the pointer more than 1 m
  away R throws it, and it lies where the aim marker stands
  (`aim::landing_point`, held to the nuts' `RANGE` of 12 m, on the drawn
  ground); the marker shows for it as for a nut (see the aim marker, Nuts).
  The throw frees the slot and records the mark at once. `Landed` marks an
  anomaly at the spot as `Found` without triggering it. R and J both send a
  placed stone along the same arc (`StoneThrown`, from the hand at 1.5 m
  up; `launch_thrown_stones` in
  `world/dressing/moved.rs`, chained after `draw_placed_props`, puts a
  `Flight` on the drawn stone, which `thrown::fly_thrown` flies in 0.8 s,
  1.5 m high, with the clink or splash as it lands); the stone is not solid
  in the air (its collider goes and `solidify_landed_stones` gives it back
  when the flight ends), and R does not take a stone in the air
  (`Without<Flight>`). A stone put down a step ahead does not fly. A placed prop is taken again with R. While a row is carried, placed
  or stashed, `hide_moved_rows` hides its baked entity and lifts its collider
  (the cairn stone's). `draw_placed_props` reconciles the marks under the
  dressing root after gameplay and save restoration, grounding new marks
  through `Row::pose` with no rise. A change to another mark leaves a flying
  stone and its landing sound intact. A loaded save settles its stones at
  their saved positions without replaying flights or landing sounds. The map
  and the hints do not show them.
  **Regenerate** (after any change to the anomalies, roads, sites or
  catalogue): (1) `WORLD_DUMP_DIR=<dir> cargo test --release dump_ --
  --ignored`; (2) in `~/Projects/Hobby/julia-projects`, `julia -t auto
  --project=DressingLab DressingLab/bin/dressinglab.jl --dump <dir> --out
  <dir>/dressing --seed 1` and check its `report.md` (coverage at least 0.9,
  no short item without a reason); (3) `WORLD_DUMP_DIR=<dir> cargo test
  --release bake_dressing -- --ignored --nocapture` (it clears any row
  within 1 m of a baked artifact, which DressingLab does not know, and
  drops/counts invalid particle anchors as above); (4)
  `cargo test --release -- dressing stash` (digest, zone, tiles, caps,
  artifacts clear, out of every anomaly, bogs). **Footprints:** DressingLab
  reads each anomaly's baked outline from `anomalies.csv` (`extent_m`, the
  harmonics `a2`..`p5`) and keeps every row out of the true irregular
  shape, as before by the item's own radius; a bald's own tells and
  pancakes (`inside_kinds`) lie inside by design, and a tell ring starts
  past the outline's extent. Rebake after any change to the footprints.
- **Vehicles judged and wrecked** (`src/zone/{hulls,wreckage}.rs`; the wrecks' metal: `world/weathering/wreck.rs`; design 4,
  plan `2026-12-01-zone-vehicle-wrecks`, tasks 2-3). The stalker's car, the
  galosh and the carrier he has taken are judged as hulls, apart from whoever
  rides them (`hull_effect`, `occupant_effect`, pure, every kind against every
  hull in a table test). Whatever an anomaly does to a hull at all, it does
  for good: every taken hull is a saved wreck. Hull (car, carrier, galosh):
  a bald wrecks any hull, standing or under way, crewed or empty (nothing
  survives a thousand g); a grinder wrecks one only with a living crew and
  not while spent; the jelly sinks a ground hull (the galosh hovers over
  it); an active ghost throws the car and the galosh over (`Flip`, a wreck
  on its roof) and disables the carrier where it stands; a striking bolt
  kills a closed hull's engine and tyres (the open galosh is left alone);
  a ground hull that stops on a heat patch has its tyres burst (driven
  across, nothing); the shimmer, fluff, cobweb and shadow leave hulls alone.
  The table:

  | Kind | Car | Carrier | Galosh | Crew (car, carrier / galosh) |
  |---|---|---|---|---|
  | Bald | wreck | wreck | wreck | dies / dies |
  | Grinder (crewed, not spent) | wreck | wreck | wreck | dies / dies |
  | Jelly | sunk, crew aboard | sunk, crew aboard | none | drowns in 3 s unless out (F) / safe |
  | Ghost (active) | flipped | wreck | flipped | safe, set down / dies |
  | Lightning (striking) | wreck | wreck | none | safe (Faraday), set down / dies |
  | Heat (stopped on it) | wreck, crew aboard | wreck, crew aboard | none | scorched unless out (F) / safe, moving or stopped |
  | Shimmer | none | none | none | safe / dies if moving |
  | Fluff, cobweb, shadow | none | none | none | safe / safe |

  Occupant, judged at the seat (car 1.0 m, carrier 1.6 m, galosh deck
  1.25 m): a bald or grinder kills as on foot whatever the hull; heat
  spares a moving vehicle's crew. The galosh's deck hovers over the scalding
  ground, so it spares the stalker and Chapter 1's seated Kirill and Tender
  whether it moves or stops. Anyone stepping off onto the patch can scorch.
  The judge reads who rides what in the frame it changes: boarding or
  leaving the galosh, and a companion the stage seats or lets off the deck
  to walk, are judged on that very frame (`judge_bodies` orders the judge
  after `interact_vehicle` and the crew's seat and walk).
  The Chapter 1 companions keep their usual reactions to other anomalies.
  The cobweb never reaches the stalker aboard a vehicle; behind a
  closed hull (the car's Faraday cage) nothing else does; the open galosh's
  crew is judged as on foot (heat excepted), so the shimmer still takes a
  moving galosh's crew and spares a still one. A rider is never maimed or shoved: the
  jelly's soft leg and the ghost's roll are for people on foot, and a whirl
  that meets a crewed galosh turns the hull over with its crew instead. A
  wrecked hull does not by itself kill, except that a wreck that strands its
  crew (`strands_crew`: the jelly, heat) keeps them aboard (`Stranded` on the
  placeholder, the stalker still `Driving` it) and `bodies` then judges them
  as someone standing where the hull stands: the jelly's 3 s immersion
  (`Maimed` meanwhile) or the heat's 2.5 s scorch kills them aboard
  (`Cause::Anomaly`), unless F (`escape_wrecks`, which takes the key) sets
  them down at a door spot, on foot in whatever the anomaly still does
  there. The HUD's vehicle prompt warns them meanwhile ("The jelly has the
  wheels. Get out! (F)"; heat: "The tyres have burst and the floor is
  scalding. Get out! (F)"). A wreck goes nowhere with its crew aboard
  (`drive_vehicle` and `steer_carrier` skip `Wrecked`). Each
  trigger is judged once (`judge_hulls`, `HullStruck`), and discharges the
  anomaly unless a crewed occupant's own death does; a wreck or flip marks the
  anomaly found. The UN patrol and Harmont traffic never enter the Zone and
  are not judged. `Fleet` (resource) keeps whether each hull is wrecked
  (`Condition`). Neither the judge nor the anomalies read the story: the
  Garage's jelly (row 9) and the bald barring its way (row 12) take the car
  at every stage of Chapter 1 (test
  `the_garage_jelly_and_barring_bald_take_the_car_at_every_stage`).
  A wreck (`wreck_hulls`) logs a `WreckRecord` (hull, anomaly kind and row,
  seed, where it lay and faced, the anomaly's center) in `WreckLog` (16 kept,
  oldest dropped) and, unless it strands them, sets the driver down: at the
  first door spot clear of other solids and 1 m past the anomaly's radius,
  else thrown out the far side just past that reach, on the ground. The vehicle becomes a hidden
  placeholder (`Wrecked`; its `Seat`, `Collider` and `Recoverable` stowed,
  `sync_fleet`), the one `Vehicle` stays. A separate wreck entity
  (`sync_wrecks`, under the `ZoneRoot`, one per record, the vehicle's own scene
  and collider; an overturned car or galosh lies on its top, resting on its
  middle (the galosh's stern fin sunk in the ground, `middle_top`), on its
  model's overturned pillars, `HullModel::overturned`; the carrier is never
  overturned)
  bends each mesh once to its final shape (`build_wrecks`, 20k vertices a
  frame, slice by slice), shared through `WreckShapes` by identical bends and never written
  into the source mesh. A fresh wreck falls from where the vehicle was and
  crumples by morph targets (`crumple_wrecks`: bald 0.6 s, grinder 1.5 s,
  jelly 4 s, ghost 1 s); a bolt's or heat's wreck takes its soot-blotched
  vertex colours as soon as its mesh is built (morph targets cannot carry
  colours), and the ghost twists the carrier's upper hull while its tracks
  remain grounded. Squash and sag move each vertex along a line,
  so one target, the final shape, weighted by progress is the whole motion;
  the twist turns vertices on arcs, so it gets 6 to 8 keyframe targets
  blended pairwise, as many as Bevy's 2048² morph limit allows; a mesh too big
  for 6 (the carrier body) lands already wrung. Then the
  mesh swaps to the shared final shape and drops its targets; a loaded wreck
  appears in it directly. A hangar respawn after a death re-parks a wrecked
  car in the yard, whole (`replace_wrecked_car`), without removing its wreck.
  A save during that death splash records the same replacement; it keeps the
  wreck log and the other vehicles' damage; an intact car follows its usual
  save rules, including rescue.
  A load's respawn does not replace the car described by the save.
  The chapter galosh comes back whole wherever the chapter berths it again
  (a death or a restore mid-chapter); a carrier stays wrecked until a load or
  a chapter replay. Saves: `wreck` lines (one per record) and `damage` lines
  (one per wrecked hull), read before the ordered fields like `remains`, a
  bad line dropped with a warning; a save without them reads and writes back
  byte for byte. Not yet: glass and shards, wheels torn off, the wreck's
  tooltip, scorch on a live hull, the patrol's next-day wrecks.
- **Vehicle wreck deformation** (`gt_vfx`'s bends; `src/zone/wreck.rs` keeps `choose` and `Encounter`; design 4, plan
  `2026-12-01-zone-vehicle-wrecks`, task 1, run by `wreckage.rs`): the bends that wreck a hull's own mesh, in the vehicle's local space
  (+Z front, +Y up), with no ECS and no shared asset written. Four per-point
  primitives (`gt_vfx`'s, moved from Roadside bit for bit, proved by `zone/wreck_trace.rs`): `squash` (everything above a descending gravity plane is pressed
  to 12% of its height inside the footprint, easing back to full over 2.5 m
  past the edge, the hook; takes the point's signed distance from the footprint
  edge, not design 4's bool `inside`), `twist` (about an axis, none at its
  origin, `turns` full turns `len` along, held beyond), `sag` (a wheel's
  neighbourhood sinks, fading over 3 m, so the hull lists) and `scorch` (a
  per-vertex colour, blotches 0.6 m across, soot at worst 0.1). `wreck::choose(kind,
  &Encounter)` (Roadside's) picks one per `AnomalyKind` (no catch-all arm): bald squash,
  grinder twist of 1.0-1.5 turns from the seed, with the end farther from the anomaly held, jelly sag of 0.5 m,
  lightning and heat scorch (0.7-1.0 and 0.4-0.8), and ghost twist of
  0.10-0.16 turns, either way from the seed, about the vertical axis from the
  grounded base to the roof. A ghost's overturned car and galosh bypass that
  bend; the remaining kinds pick `None`. `Deformation::apply(p, progress)` runs it from 0 to 1,
  so an animation is the same call with a growing progress. `VertexData`
  (positions, normals, baked tangents, scorch colours) `deformed(..)` rewrites
  normals and tangents through a finite-difference Jacobian (cofactor form, so
  a pancaked hull keeps finite normals), leaves vertices a deformation does not
  reach bit-for-bit as they were, and takes the mesh's transform under the
  vehicle root; `deformed_mesh(&Mesh, ..)` returns a clone, never touching the
  shared GLB mesh. The armored car, carrier, patrol, sedan and helicopter GLBs
  carry baked tangents and no vertex colours (the galosh has no tangents).
  In a procedural detail a scorched or sunk wreck's metal also shows what
  happened (*Wreck states* under *Weathered paints*, *Surface detail*): none of
  the bends, colours or morph targets change, only the material.
- **Zone artifacts** (`src/zone/{artifacts,collect,artifact_bake}.rs`; design
  9): 246 artifacts lie in the Zone (156 born of the anomalies, 12 loose, 78 by human leftovers; the seven placeholder
  spheres are gone). Each anomaly kind breeds a few of the 14 kinds (`brood`:
  bald empty, spinning ring, full empty; grinder bracelet, wriggling magnet,
  death lamp; jelly sponge, lobster eyes; fluff pins & needles, black spark;
  cobweb itcher, death lamp; ghost white ring, spinning ring; shadow lobster
  eyes, black spark; lightning so-so, pins & needles, wriggling magnet; heat
  black spark, bracelet; the shimmer none), picked by tier (common 6,
  uncommon 3, rare 1; the Golden Sphere is never scattered). Every anomaly
  row breeds one but the Garage's four (9-12), the crater seal (40) and the
  shimmers; a wide one (bald, lightning, heat, fluff) a second by a hash. A
  born artifact lies just outside its anomaly's edge (`footprint_edge` between
  +0.2 and +0.7 m, a bolt's with its link), within the 1 m pickup reach of a
  spot on the edge, so taking one never means stepping in; nuts still read
  where the edge is. Twelve common ones (empty, so-so, bracelet, white
  ring) lie loose in the open, 25 m from any anomaly, 150 m apart.
  **By human leftovers:** 78 more (rows 168-245, `ArtifactRow::sited`, appended
  after the committed ones, which keep their ids and places) lie by the Zone's
  sites (two each), ruined buildings (watchtower, warehouse, hydraulic lift),
  cars and wrecks, stalkers' stashes and gear (papers, table clutter, a rubber
  suit): `artifact_bake::sited` takes each kind's places in a hash's order (up
  to 6 buildings, 14 wrecks, 8 stashes, 6 gear) and lays the artifact on the
  nearest legal spot of rings round the place (`lie_by`: 24 bearings, 1 m
  steps, 16 m deep). Kinds: the common six (empty, so-so, bracelet, white ring,
  sponge, pins & needles) and two uncommon (black spark, spinning ring), by
  `pick` on the spot's hash. The rules are the born ones' (outside every
  footprint by 1 m, off the routes by 8 m, clear of dumped colliders, 2 m
  apart) plus 8 m from each other and standing room (`standing_room`: 3 of 8
  points 0.8 m round it are legal ground, so a stalker can stand within the
  1 m reach; `no_sited_artifact_lies_in_a_dumped_collider` checks the colliders
  only when `WORLD_DUMP_DIR` holds a fresh `colliders.csv`, else it prints
  SKIPPED, which only shows with `--nocapture`: run
  `WORLD_DUMP_DIR=<dump dir> cargo test --release no_sited_artifact_lies_in_a_dumped_collider -- --nocapture`
  after a `--dump-colliders` and look for no SKIPPED line). The first bake only appends: the committed rows are not
  rebaked; a later bake keeps the sited rows where they lie. The maze's walls
  will append after them the same way. Every spot
  is playable dry Zone ground off the roads (the railway's bed is open), 8 m
  from the marked routes (15 m for loose ones), under a 0.6 grade, 1 m
  outside every other footprint, 2 m apart, outside sites for loose ones, and
  clear of every static collider pillar in the `--dump-colliders` dump (a
  0.35 m body, 0-1.8 m up). Placement is baked: `cargo test --release
  bake_artifacts -- --ignored --nocapture` (needs `colliders.csv` in the dump
  folder) rebakes `src/zone/artifacts/rows.rs` in place (a row is the
  artifact's save ID: each keeps its kind and the anomaly that bred it,
  `each_artifact_id_keeps_its_kind_and_source`; a born one whose anomaly's
  footprint changed moves to the new edge, `artifact_bake::rebake`; a digest
  test pins the rows; the per-anomaly footprints moved 45 of 81) and writes
  `artifacts.json`; `python3 tools/plot_scatter_overlay.py --artifacts --scale
  2` draws them (diamonds by tier, a tick to the anomaly) as
  `artifacts_overlay.png`. A slot with no legal spot breeds nothing (the bake
  prints these barren slots: 21 of them, mostly balds and jellies on the
  lanes or hemmed in by colliders). Rows: 18 empty, 10 bracelet, 10 pins &
  needles, 7 so-so, 7 spinning ring, 6 wriggling magnet, 5 sponge, 5 white
  ring, 4 black spark, 4 lobster eyes, 3 itcher, 1 death lamp, 1 full empty;
  by source 18 bald, 10 fluff, 10 lightning, 9 jelly, 8 heat, 5 grinder, 5
  ghost, 4 cobweb, 12 loose (rows 0-80 at the first bake; the 21 barren slots
  and the 45 moved of 81 are that bake's too). All 168 rows before the sited
  ones: 44 empty, 34 bracelet, 20 spinning ring, 18 black spark, 10 pins &
  needles, 9 full empty, 7 so-so, 7 wriggling magnet, 6 sponge, 5 white ring,
  4 lobster eyes, 3 itcher, 1 death lamp. The 78 rows by human leftovers
  (168-245, by anomaly `sited` 78) are 19 white ring, 13 sponge, 13 bracelet,
  12 empty, 10 pins & needles, 7 so-so, 3 black spark and 1 spinning ring, so
  the 246 rows total 56 empty, 47 bracelet, 24 white ring, 21 spinning ring,
  21 black spark, 20 pins & needles, 19 sponge, 14 so-so, 9 full empty, 7
  wriggling magnet, 4 lobster eyes, 3 itcher and 1 death lamp.
  `spawn_artifacts` (OnEnter, after `spawn_anomalies`, under `ZoneRoot`) lays
  each kind's medium model (`ARTIFACT_PREVIEWS`, the showcase's preloaded
  handle) on `mesh_height_at`, hand-sized (0.18-0.45 m), turned by its row,
  with an additive emissive halo (3 000 nits, exposure-weighted
  (`emissive_exposure_weight` 1.0; the default 0.0 would read 3000 times
  white), a material per kind, no light: about a third of white at EV 13,
  plain at night), fading out 30-40 m past the
  tactical reach (`detail_range(30, 10)`); no collider. Within 8 m of an
  artifact of a scanned kind (black spark, bracelet, empty, full empty, pins
  & needles, so-so) its 4K scan is wanted through `GpuScans` (lead
  `UPLOAD_LEAD`, the nearest only) and shown over the medium model once
  resident (`stream_artifact_scan`). The tooltip names it "Artifact" with its
  `ARTIFACT_COPY` entry. Taking one: stop on foot within 1.0 m across and
  1.5 m up (`collect::collect_on_foot`, after `move_player` and
  `trigger_anomalies`; F keeps its other uses). An authored reach begins while
  standing and grounded. At 0.4 s it rechecks the target, reach, and inventory
  capacity before the single claim. Movement, jump, roll, boarding, rescue,
  injury shove or target loss can cancel before contact; the 0.4 s recovery
  is cosmetic and cancellable afterwards. A reusable `Collectible { hoard,
  id }` mechanism: the claim joins `Claimed` (saved), writes `Collected`, the
  model hides (`hide_claimed`, never despawned, so a load in place puts it
  back), the HUD shows "Taken: <title>" for 3 s, and `ZoneRun.artifacts_collected`
  is set from `Claimed` (`count_artifacts`). Taking one from the edge is
  not being inside the anomaly.
  **Inventory** (`zone/inventory.rs`, `ui/inventory.rs`): `Claimed` records what
  was taken from the world, `Inventory` (resource, in the order taken) what is
  carried now: 4 small slots (`SMALL_SLOTS`) and 1 big (`BIG_SLOTS`). A thing's
  `Weight::of` is `Big` for the death lamp, the full empty and the Golden
  Sphere (`ArtifactKind::weight`), `Small` for every other artifact and for
  stash loot. `collect_on_foot` takes a thing only if `Inventory::check` allows
  it: a small one needs a free small slot (`Refusal::NoRoom`), a big one the
  free big slot (`HandsFull`) and a `Helper` or the galosh within
  `HELPER_REACH` (4 m) of the stalker's feet (`NeedsHelper`; Chapter 1's
  Kirill and Tender carry `Helper`, the galosh is found by its `Galosh`). A
  refused thing stays lying, unclaimed and shown, and `PickupRefused` makes the
  HUD's notice line say why (`text::pickup_refused`), once per thing, not every
  frame the stalker stands over it. R puts a prop down (**Carried props**
  under Zone dressing); **U** lets go of anything (`zone/dropped.rs`): with the
  list closed the last thing taken, with it open the thing chosen by
  **Up/Down** or **Tab/Shift+Tab**
  (small ones first, then the big; the chosen row is lit). `DropItem` is read
  by `drop_carried` on foot only (not at the wheel): a carried thing leaves
  its slot (a big one needs no helper) and `lay_down` lays it at the stalker's
  feet: a prop is placed (`PlacedProps`), anything else is the SAME row on the
  ground again: its claim is undone (`Claimed::release`, so `hide_claimed`
  shows it and the HUD's artifact count falls: it counts what is taken, not
  found) and `Dropped` (resource, at most `MAX_DROPPED` = 32, past it the
  oldest goes back to its baked spot) records where it lies;
  `place_dropped` moves the entity there, grounded through `Terrain`, or back
  to its `Home` (its baked transform, noted as it appears) when `Dropped` does
  not list it (a load of a save without the line, a taken-back thing). `Laid`
  makes the HUD say "Put down: <title>". A thing just dropped is not taken
  back until the stalker has stepped out of its reach once (`Grace`, in
  `collect_on_foot`; the pickup reach rule is unchanged), so standing still
  never re-takes it; walking onto it again takes it (claim, slot, and
  `Dropped::lift`).
  **J throws** a small thing (`zone/thrown.rs`): `ui/inventory.rs` writes
  `ThrowItem` (the same choice as U, `picked_thing`), `aim_throws` pairs it
  with the pointer's ground point (on foot or on the galosh's deck, as G;
  none, no throw) and `throw_carried` frees the slot, lands it at
  `aim::landing_point` (12 m at most, the nuts' `RANGE`) and settles the row
  through `lay_down` at once, so a save made in flight is right. `Grace`
  holds dropped collectibles. A collectible or cairn stone flies a 0.8 s
  arc (`Flight`, 1.5 m high, from the hand at 1.5 m up; `place_dropped`
  skips a thing in flight). A cairn stone uses the placed-prop flight above;
  other small loose props are placed directly. `NutLanded` (the
  nut's clink, `audio/nuts.rs`, `audio/anomalies.rs`: sound only) is written
  as it lands. `Thrown` makes the HUD say "Threw: <title>". A big thing is
  refused (`ThrowRefused`, "too heavy to throw; U sets it down"), stays
  carried. A landing inside an anomaly's footprint (`nuts::lies_within`, the
  nut's own test) marks it `Found`, writes `AnomalyDischarged` for a bald (as
  a nut's slam does) and the thing lies in it with none of a nut's effects.
  A landing in water deeper than 0.05 m (a nut's splash depth) or past
  `TERRAIN_HALF_SIZE` leaves no record: the claim is released and the thing
  is at its baked spot again, with the sound written at once (`NutLanded`:
  `Water` for a wet landing, a plain `Ground` clink for a dry off-map one;
  and `Grace::settle` leaves a returned collectible untaken for
  `RETURN_SETTLE_SECONDS` (3 s, `dropped.rs`), so a stalker standing within 1 m of its baked spot does not
  take it straight back; once it has settled the ordinary pickup applies),
  and a jelly under the water marked `Found`: `nuts::landing_on` is the shared
  rule for what a nut or a thrown thing lands on (ground, water, bald) and
  for the sound; a thrown thing also marks any kind it lies in `Found`. A thing in
  flight is not for `collect_on_foot` (`Without<Flight>`), and a save loaded in
  place clears every `Flight` (`clear_flights`). No save line is added (`dropped`, `placed`). Selling or handing things to anyone is out of scope (queued).
  **The hangar stash** (`zone/locker.rs`): F on foot within 2 m of the locker's
  middle (grounded and free to act, not in a roll; not driving, not `Slung`, not Chapter 4's walk) unloads every carried
  thing into `Stored`, the small ones in the order taken, then the big one (no
  helper needed to set a thing down), up to 64 things; at the cap the rest stays
  carried and the HUD says the stash is full. With nothing carried F takes the
  last thing stored back through `Inventory::take(item, true)`: a big thing
  needs no helper, only a free slot; with none free the existing refusal line
  says why and nothing moves. With things carried and stored, F unloads, it
  never swaps; with neither, F does nothing. `Claimed` is never touched, so
  the HUD's artifact count keeps counting what is stored. An artifact or stash
  loot entity stays hidden because it stays claimed (`hide_claimed`); a prop
  (never claimed) stays hidden because `carry::is_moved` also consults `Stored`
  (`hide_moved_rows`, and R cannot take it again from its baked spot). Unloading
  never stores a thing twice. A vehicle seat the stalker can enter that is at
  least as near as the locker keeps F: `use_locker` runs `.before(interact_vehicle)` and
  clears `just_pressed(F)` only when the locker is the nearest target, and
  `.before(PickupSystems)` so `collect_on_foot` never reads that F as a takeover. The
  messages `Unloaded`, `Retrieved` and `LockerFull` give the HUD lines
  ("Stashed: ...", "Took from the stash: ...", the full line; when an unload
  stops at the cap the one line says both: "Stashed: ... The stash is full ..."); a refused take
  reuses `PickupRefused` (not reachable today with empty hands, kept for a carry limit). Saved in the `stashed` line (see **Saves**).
  **The locker's prompt and tip** (`update_vehicle_prompt` in `ui/mod.rs`, the
  prompt line at the bottom of the screen, the one the vehicle prompt uses):
  what F does there is `locker::Use::now`, by what is true now: `Stash` with
  anything carried while the stash has room ("F: put carried items in the
  stash"), `Retrieve` with empty hands and something stored ("F: retrieve the
  last item from the stash"), nothing otherwise (no line, not even with the
  stash full and the hands full: F then only says the stash is full). Within
  `REACH` (2 m) of the locker's middle that is F's prompt, as before. Past it and
  within `locker::TIP_RANGE` (4 m), `locker::tip` gives the same use as a tip,
  one line from `ui/text.rs` ("Step up to the stash locker: F puts what you
  carry in the stash" / "... F takes back the last thing stored"), only for a
  stalker on foot who is grounded and free to act (not in the air, a roll, a
  takeoff, driving, `Slung`, in physical recovery, on Chapter 4's walk), with
  the game running and no cut scene. It is the lowest of the prompts: the
  chapter's lift, F in reach, and "Press F to enter vehicle" come first. It
  does not clash with the artifact tables' readout or the hover line because
  each has its own slot: the tip is the prompt line (bottom, centered), the
  readout a panel at the top (within 3.2 m of a table, and table 0 of the west
  row is only 5 m from the locker, so both can show on the way from the poster),
  the tooltip a box at the pointer; the locker's hover text says the same in
  general terms. Pure tests: `zone/locker.rs` (`Use::now`, the tip's band,
  edges and states) and `ui/mod.rs` (the line by distance, and its yielding to
  a cut scene, the pause and a jump but not to a table's readout).
  On `Died` for the stalker (`drop_on_death`) every carried thing is laid
  down the same way: a prop is placed on the drop ring, anything else is
  un-claimed and recorded in `Dropped` on that ring (one on the spot, several
  on a 0.6 m ring), so a save keeps it there. I opens the list (`InventoryView::Open`, sub-state of
  `InGame`, so the game does not pause): a panel at the right, four small
  rows and one big, each the carried thing's title or "-", the footer naming
  Up/Down or Tab, U and J. While it is open the arrows
  choose in it and do not roam the camera (`hold_arrows_for_inventory` takes
  them out of the camera's controls; the middle drag and
  the screen edges still do); over the open map they stay the map's and only
  Tab chooses. I or Esc closes it
  (`toggle_pause` leaves Esc to it), and a pause, death or cut scene shuts it. Artifacts do not regrow yet (queued very low:
  after an emission).
- **Nuts** (`src/zone/nuts.rs`; J throws any small carried thing on the
  same aim and range, see **Zone artifacts**, `zone/thrown.rs`): G throws a nut toward the pointer on a
  ballistic lob (flight 0.45–1.3 s, at most 12 m), on foot or from the
  galosh's deck, not from the car. Over an anomaly it gives it away and marks
  it `Found`: a bald yanks it down hard, an active ghost flings it up,
  lightning strikes at it, a cobweb thread tears, the jelly swallows it on
  landing, a heat patch makes it glow; a grinder lets it pass but makes it
  unrecoverable. Walk back over a resting nut on foot to return it to the
  pouch, unless it reacted to a bald, ghost or bolt, or lay inside any
  anomaly's true footprint. A moving footprint can cut off recovery after
  landing. The pouch carries at most 60 nuts. Throwing spends one, an empty
  throw only clicks, and a stash adds up to five. A brief HUD readout shows
  the count when it changes. The save keeps
  `nuts N` (older saves start full); loading clears loose probes from the
  replaced session, not the saved bald impacts, and a death's respawn drops
  the ones still in the air (a laid probe stays, the stalker's line in). The
  60 loose-probe limit is
  separate; exceeding it drops the oldest. To read from the
  tactical camera a nut (3.5 cm) carries a 30 cm off-white rag. It uses
  reflected light, not an emissive glint; only a heat patch still makes
  the probe glow. A single shared mesh holds the metal and bandage, with
  prebuilt bends that follow the wind without allocating new meshes.
  Settled probes magnify to aim for an 11-pixel rag at tactical zoom,
  limited to 6× so they do not intrude into the whole-map view. In flight
  a 1.8 m streak trails the nut.
  The aim marker (`nuts/aim.rs`, formerly the aim ring and side miniature):
  while a throw is possible (on foot or on the
  galosh's deck, a nut in the pouch or any small thing carried (`has_ammo`; a big thing alone shows none), the pointer over the ground, the game
  running, no cut scene, the map closed) the thing that would be thrown
  itself stands on the ground at the nut's landing point: the pointer's
  ground point held to 12 m along the line from the stalker, on the rendered
  ground (`mesh_height_at`, where the nut comes down). No ring and no centre
  dot are drawn; what the pointer will do is read off the model's position.
  Its size follows the old ring's size law (`size_reference`), kept as the
  size reference: the old radius was about 24 screen pixels (from the pixels
  one metre spans at the landing point), clamped to 0.3-8 m, and the marker
  is half of the side miniature that law sized, which was one radius across
  (about 12 px at the default camera, growing no further on the whole map).
  Past the range (`is_held`: the pointer more than 12 m off, so the landing is
  held at the limit) it shrinks to 70% (`HELD_TIGHTEN`), its alpha drops from
  0.55 to 0.275 (`PREVIEW_ALPHA`, `HELD_ALPHA`) and its own paint is
  multiplied by a pale, darker tint (`HELD_PALE`), so the marker still says
  the landing is clamped. One reused entity (`AimPreview`, its model a child
  replaced when what it shows changes, so a fresh `Aabb` comes with it;
  `AimLook` is built once in `prepare_aim_look`): the nut's own hex mesh
  (`NutLook::heap`, laid flat) while the pouch has a nut (G; so J's or R's
  thing shows only with an empty pouch), else the real model of the small
  thing J would throw, fitted to one unit and scaled to the marker: an
  artifact's scene, a prop's kit mesh and paint (`DressingKit::prop_mesh`),
  the stash loot's flask (the lead canister), else a sphere tinted by hoard
  (artifact, stash, prop). The artifact's crispest tier: where the medium
  preview is a smaller copy of a native 4K scan (`ArtifactKind::scan`, the six
  of `ARTIFACT_SCANS`), the marker asks `GpuScans` for that `uhd/` scan
  (`want` at `AIM_SCAN_AHEAD` 1 m ahead of showing; the one thing it shows is
  the only one asked for, and nothing is asked while nothing is aimed) and
  shows it once resident, the medium
  preview meanwhile and again when it leaves; the other kinds' medium previews
  already carry their native 4K maps (the Golden Sphere's `uhd/` file is the
  anomaly's hero scan, listed only on Exceptional and Ultra GPUs, not the artifact's
  preview). The ask is a wish ahead, not a showing: a positive distance is
  never stamped as shown (`begin_plan`), so it never makes a scan that shows
  leave (one wanted at 0 m or shown within `StreamRules::keep_seconds`, or a pin), and it
  takes spare room or, nearer than another ask, room from an eligible scan
  wanted further from showing than its own 1 m (`making_way`: unpinned, not
  shown for `StreamRules::keep_seconds`) -- the normal queue discipline, so a site's
  prefetch wanted at 5 m may give way to it. While the aim goes on asking, its
  scan queues among the wanted by distance; once the aim stops asking it asks
  for the scan no more, and a scan nothing else wants and nothing ever stamped
  as showing is then the first to leave (another world artifact or a hangar
  display can ask for the same scan at 0 m, which stamps it shown and keeps
  it; the aim's own ask is always ahead of showing, so it never stamps its own
  scan). When
  the marker is not drawn (paused, dead, a cut scene, the map open -- the frame
  its toggle opens or shuts it, as the marker's chain is ordered after
  `ui::MapArrows`) or nothing can be thrown (no ammo, driving, the pointer off
  the ground) it is hidden and what it shows is cleared, so the model
  child, its scene handle and its ghost materials are released rather than
  held by an invisible marker; the aim no longer asks for the scan, which
  stays only as an evictable scan in `GpuScans`: the aim never stamps it
  shown, so once nobody asks for it, it is the first to leave when another scan
  needs the room (it stays cached while there is no pressure).
  Every mesh of a scene gets a translucent copy of its own paint on
  `WorldInstanceReady` (`ghost_scene`); a mesh that brings no material of its
  own or one not in the assets takes a neutral translucent paint instead, and
  no part of the marker casts a shadow. Every model's base
  stands on the ground plus a 2 cm lift, or over a pond on the sampled ground height plus the
  water depth (an estimate of the water surface, not the rendered plane) plus that
  lift (`rest_height`); the landing point itself stays on the ground. The height is
  sampled at the marker's centre and does not account for its footprint
  crossing a slope or shoreline. Artifact scenes are normalized by their
  longest side, not necessarily one unit tall. It follows the list's
  choice, else the last one taken (`ui::thing_to_throw`); none for a big thing.
  The marker allocates nothing per frame while its model is
  unchanged, and adds no gizmo lines. Its look is a function of the range
  alone: it marks nothing in the world, never changes over a hidden anomaly,
  water or jelly, and shows no arc.
  Landing sends `NutLanded` (`Landing::Ground`, `Water` over 5 cm of water or
  the jelly, `Bald`): `audio/nuts.rs` plays a synthesized clink and bounce
  (heard to 45 m), a plop, or for a bald a crack, a deep pressure thump and
  the nut's crunch (heard to the bald's class reach past its edge, 3–25 m).
  A bald presses the nut flat and throws
  eight mud clods into the air (up to about 0.6 m high). They fall within
  0.75 s; a crater stays on the terrain, not a circle marking the full
  footprint. The terrain mesh cannot be cut, so depth is mesh and shading
  (`impact.rs`: `crater()`, `feather()`, `PROFILE`), all in the bald's dark
  olive-brown mud (`MUD`, linear 0.062/0.059/0.038, a shade darker than the
  bald's ground): a flat basin floor on the ground with a darker glossy
  puddle (r 0.28 m, roughness 0.15, reflectance 0.12), a steep near-black
  wall, about 0.7 m across at its top, rising 0.1 m to an uneven heaped crest
  about 0.95 m across whose top is a wet band (`CREST`, roughness 0.5, its own
  mesh over the same vertex buffer), an outer slope that meets the ground at
  0.82 m, five flung clods lying out to 1.15 m, and a separate alpha-blended
  dark feather
  fading out at 1.35 m. The low crest lets the usual camera pitch see into
  the hole.
  Crater, crest and feather meshes are built once and shared; each impact is
  one entity with three children. Overlapping craters float 18-35 mm above the
  ground by `id % 8` (`layer_lift`), so they do not z-fight. On a slope the
  crater is tilted to the ground normal (`mud_pose`). The solid-clearance
  test still uses the 0.62 m rim reach, not the feather.
  The impact uses the hit point or the nearest tested clear patch
  within 0.85 m when a solid covers it. If no such ground is clear, the slam
  still sounds and flattens the nut. Up to 24 marks per bald and 60 in all
  persist under `ZoneRoot` and in optional `bald_impact <id> <bald> <x> <z>`
  save records, evicting the oldest first. The proof tests cover duration,
  the single root and caps; old saves load with no marks. The story throws one
  too (`ThrowNut { from, to }`, the bald's cut scene).
- **Marked road** (`src/zone/markers.rs`, `roads::CHAPTER_ONE`): the road
  from the yard over the Perimeter gate to the Garage (`chapter_one_road`, the
  first route of `roads.rs`). From the Perimeter gate it carries 27 numbered
  iron poles (2.6 m, red disc, the last one larger) on the right shoulder
  9.5 m off its line, evenly spaced so the last stands 122 m short of the
  Garage (test `the_last_marker_stands_122_m_short_of_the_garage`).
  The Garage's spots (`zone/garage.rs`) are in its scan's model units, placed
  by its pose: the canisters at the bay's mouth, the full empty 2 m from
  them, the jelly pit, the tyre and the galosh's landing on the old road past
  the apron. The cobweb's five threads (`cobweb_threads`) run from the pile's
  top front edge (1 m up, 0.75 m toward the empty) up and out to the eave
  at 3.4 m, over the spot in front of the pile. A body with `Brushes`
  (Kirill) tears every thread passing within 0.45 m of it between its feet
  and 1.9 m up (`tear_threads`; 4 of 5 for one standing 1 m out, none at the
  empty); torn ones hide until a `Respawn` (`mend_cobwebs`).
- **Zone models** (`src/assets/zone.rs`, paths in `src/assets/mod.rs`,
  `tools/{derive_zone_models,cut_scan_piece,build_zone_props,paint_zone_decals}.py`): the catalogue of every
  model the anomaly remains, the vehicle wrecks and the ambient dressing
  spawn (spec 07, `doc/Research-Ambient.txt`). `ZoneProp::model()` gives the
  model to spawn now as `ZoneModel { near, far, scale, yaw, origin }`
  (meters per model unit; the yaw faces it +Z). Every prop has its own file
  (`Origin::{Derived, Blender, Tripo}`, `Origin::has_own_file`) or reuses a
  runtime model (`Reuse`, `Bend`). Files of its own live in
  `assets/models/zone/{medium,low}/`: one primitive and one material each,
  identity node, grounded at y = 0, centered on the footprint, length along
  +Z, so they load with `load_single_primitive` and instance; the far tier has
  no texture and draws with the near material (`zone::far_mesh`).
  `assets::preload_game_assets` preloads them (`zone::preload`); reused models
  are preloaded by their owners. Budgets (tests `made_models_*`): small props
  near ≤ 3,000 triangles with one ≤ 1024 px texture, far ≤ 600; rolling
  stock, pylons, the watchtower and the lift near ≤ 12,000 (≤ 2048 px), far
  ≤ 1,500; the station wagon near ≤ 48,000 (≤ 2048 px), far ≤ 2,000; the
  warehouse near ≤ 60,000, far ≤ 6,000. No zone model is a
  landmark, so none has a `uhd/` tier. The 225 seeded environmental remains
  share these small-prop tiers and the existing scorch atlas through
  `DressingKit`; no additional asset files. Wire and cobweb valuables
  have catalogue placeholders queued in `todo-tripo3d.md`. The sources and uncompressed tiers
  are in the assets workspace's `models/zone/`.
  - Warehouse: the Tripo shed (open steel frame, gantry, crates) the game
    once loaded, restored from the workspace's grounded medium model by
    `python3 tools/derive_zone_models.py warehouse` (tangents baked, 4 zero
    tangents fixed; far tier collapsed to 6,000). Its collider
    `src/world/pillars/warehouse.rs` was generated from this file and fits
    it (test `the_warehouse_collider_fits_its_restored_model`); at 30 m per
    unit it is about 29 m square and 11 m tall.
  - Rolling stock: `python3 tools/derive_zone_models.py rolling-stock` cuts
    four pieces out of the UHD train scan (`vehicle-train.glb`, 1.9 M
    triangles; `tools/cut_scan_piece.py` keeps the faces inside a box and
    scales the piece to its width in meters), slims each to under 12,000
    triangles with its 8K map at 2048 px (`tools/slim_dense_model.py`) and
    collapses a 1,500-triangle far tier. In meters (scale 1): boxcar
    3.0 x 3.2 x 7.2 m (across, up, along), rusted tanker 2.9 x 4.8 x 4.9 m,
    small tank wagon 2.8 x 4.4 x 4.1 m, twisted bogie wreck
    2.9 x 2.3 x 5.8 m. The four share one map,
    `models/zone/medium/textures/rolling_stock.ktx2` (BC7, 4.6 MB file,
    ~5.6 MB on the GPU, loaded once); the four tiers' geometry is ~2 MB.
    The scan's wheelsets are not measured gauge-true: they sit under the
    1.435 m track of `railway.rs` by eye, not to the centimeter.
  - Station wagon: a paid Tripo generation (2026-12-01, task 9e11c65f, Set
    recipe: v3.1, extreme texture, detailed geometry; 1.93 M triangles, one
    8K map, 64 MB), a VAZ-2102-like 1970s estate with faded paint, rust and
    glassless windows. The source is the workspace's
    `models/zone/uhd/station_wagon.glb` (the task's model as downloaded);
    `python3 tools/derive_zone_models.py tripo` turns it lengthwise along +Z
    (`cut_scan_piece.py --turn -90`, its bonnet faced +X) and scales it to
    1.66 m across the mirrors, which puts it at the real car's
    1.66 x 1.52 x 4.04 m (across, up, along), then slims it within a 0.5 %
    error bound (2 cm) to 46,567 triangles with its map at 2048 px, and
    collapses a 1,996-triangle far tier (`build_far_lod.py --weld`: the
    slimmed scan imports as islands split at every seam, which collapsing
    never crosses, so unwelded it stalls at 5.6k). The bound is set by
    renders: 1 % (34k) rags the tyres and tears a door seam, 2 % (28k)
    opens holes in the roof, so the budget follows the model rather than
    the 12k of the rigs. GPU cost about 7 MB (2048 px BC7 with mips 5.6 MB,
    geometry ~1.5 MB). The yard's sedan (`Sedan`, scale 6) is a third
    longer than a real car; the wagon is true to size.
  - Blender props: `python3 tools/derive_zone_models.py props` runs
    `tools/build_zone_props.py` in headless Blender (about 20 s a prop,
    mostly the AO bake), then collapses the far tiers (the budget, or half a
    near tier already under it) and installs them. Each prop is put together
    from primitives in meters, each part with a procedural paint (two tones
    by noise, dirt toward the ground); paints and AO against a ground plane
    (reaching a tenth of the prop's size, so a mast's struts are not
    shadowed by the whole plane) bake into one 1024 px base-color map
    (roughness 0.85, not metallic). Shapes are deliberately plain
    placeholders, each a function in the script. Near triangles (far):
    candle figure 2,018 (600), boot 276 (138), boot pair 552 (276),
    softened boot 276 (138), gas mask and cracked mask 612 (306), rubber
    suit 1,568 (599), ceramic container 458 (228), lead canister 500 (250),
    ampoule bundle 620 (310), burst bottles 456 (228), papers and boards
    1,344 (600), human skeleton 1,400 (600), partial skeleton 716 (358),
    dog skeleton 1,072 (536), bird carcass and flattened bird 246 (123),
    table clutter 1,292 (600), searchlight 538 (269), acoustic pole 252
    (126), motion pole 312 (156); hydraulic lift 596 (198), pylon 5,192
    (1,500), toppled pylon 5,240 (1,500), watchtower 1,076 (358), flatbed
    1,176 (392). Sizes in meters (across x up x along): candle figure
    0.6 x 1.56 x 0.84 (hunched), human skeleton 0.68 x 0.16 x 1.92, rubber
    suit 1.06 x 0.10 x 1.89, pylon 5.9 x 27.1 x 11.2 (crossarms along Z),
    toppled pylon 11.2 x 5.2 x 30, watchtower 3.9 x 8.76 x 3.9, searchlight
    0.84 x 0.94 x 0.94 (lens toward +Z), flatbed 2.96 x 1.35 x 14.5 (13.4 m
    deck, wheels on the 1.435 m gauge). The searchlight stands on the
    watchtower's roof plinth at `zone::WATCHTOWER_LAMP_MOUNT` (0, 8.76, 0).
    GPU cost about 1.4 MB a prop (1024 px BC7 with mips; geometry under
    0.3 MB), ~39 MB for all 26 (36.4 MB textures, 2.3 MB geometry). With
    the warehouse (~20 MB), the rolling stock (~7.6 MB) and the station
    wagon (~7 MB), the made zone models hold ~74 MB of VRAM from the
    preload on.
  - Decal atlas `textures/zone/decals.ktx2` (`ZONE_DECALS`): 2048 px, a 4 x 4
    grid of 512 px cells (`ZoneDecal::uv`, v down), 11 used, each shape on a
    transparent ground; painted by `python3 tools/paint_zone_decals.py
    assets/textures/zone/decals.ktx2 --png <workspace>/textures/zone/decals.png`
    (Pillow and NumPy, seeded; ctt BC7 sRGB, 0.8 MB). Transparent texels
    carry the mean ink so mips do not darken the edges.
  - The mapping, by spec 07's rows (status of this branch):

    | Item | Model |
    |---|---|
    | Pressed silhouette, star stain, fern scorch, ash outline, bitumen smear, iridescent puddle, stump cavity, painted symbols | decal cells (`ZoneDecal`) of `ZONE_DECALS` (made), on flat meshes the remains stream builds in Rust |
    | Black candle figure, boots (one, pair, softened), gas mask (whole, cracked), torn rubber suit, ceramic container, lead canister, ampoules, burst bottles, papers and boards | `ZoneProp` of the same name (made in Blender) |
    | Human skeleton (lying, partial), dog skeleton, bird carcass, flattened bird | `HumanSkeleton`, `PartialSkeleton`, `DogSkeleton`, `BirdCarcass`, `FlattenedBird` (made in Blender) |
    | Crushed or rolled sedan, pressed helicopter, twisted quarry truck, wrecked crawler, galosh | `Sedan`, `Helicopter`, `QuarryTruck`, `Crawler`, `Galosh`: the runtime models at their yard scales, bent once by design 4 |
    | Station wagon | `StationWagon` (made, a Tripo generation) |
    | Wrecked Institute drones | `Discdrone`, `Clawdrone` (the machines, reused) |
    | Boxcar, tanker, tank wagon, bogie wreck, flatbed | `Boxcar`, `Tanker`, `TankWagon`, `BogieWreck` (made, cut from the train scan), `Flatbed` (made in Blender); rails twisted by grinders bend `railway.rs`'s rail pieces |
    | Warehouse, hydraulic lift, belongings on tables | `Warehouse` (made), `HydraulicLift`, `TableClutter` (made in Blender) |
    | Lattice pylon standing and toppled; cables | `Pylon`, `ToppledPylon` (made in Blender); cables are catenaries built in Rust |
    | Watchtower and its searchlight; acoustic and motion poles | `Watchtower`, `Searchlight` (a separate head to sweep, mounted at `WATCHTOWER_LAMP_MOUNT`), `AcousticPole`, `MotionPole` (made in Blender) |
    | Hollow-stump stash, stone cairns | `HollowStump` (the marsh kit's `swamp_76`), `CairnStone` (`rock-2m` at 0.3 m) |
    | Old nut trails | the nut mesh of `zone/nuts.rs`, laid in chains |
    | Vitreous trees; pale weeds; mud and oil bogs; dead groves; slime ditches | material variants of `tree_dead`/`tree_birch` and the weed species; `mud_bog`, `dead_forest`, `slime_ditch` as they are |
    | Pine | generated by Tripo (task 79e2c12a); its scan and middle tier wait in the workspace's `models/trees/{uhd,medium}/pine.glb` for the tree pipeline (crown cards, colliders, `canopy.rs`); `tree_dead` stands in until then |
    | Feral dog; crows; living dead | the rigged Tripo feral dog on the existing `Mutt` routes; `raven`; a townsfolk rig with a desiccated material |
    | Leaves in mid-air, insects | static Rust mesh with vertex-shader leaf motion; shared wildlife swarms |
- **Chapter 1** (`src/story/`): the novel's first run, for the full empty.
  `Chapter` moves through `Stage`s on a pure rule (`next_stage`, tested):
  Briefing (Kirill and Tender wait beside the galosh at `BERTH`, 805, -75 in
  the yard) → Outbound once the stalker boards (the clock moves on to the
  next 10:00, `WorldClock::skip_to`, since the novel's run sets off "out at
  ten" by day; then the `WorldClock` stops while
  the run is under way and the stalker within 60 m of the galosh, so one
  who walks off has the day back) →
  Shimmer within 15 m of marker 16 (the shimmer is sent across the road by
  marker 17 and passes in about a minute; moving into it kills) → Markers →
  Unmarked at the 27th marker (nuts) → Bald within 15 m of the barring
  bald, aboard (`barring_bald`; the galosh stops in 4.5 m) → Landing within
  40 m of the Garage's landing (from Unmarked too) → Garage once the stalker is off (Kirill follows two paces
  behind on `gt_npc`'s `StandOff`, backing off when Red walks into him; Tender stays aboard) → Lifting on F within 2 m of the full empty
  while in ordinary control,
  on foot (`claim_lift` takes that F before the galosh's boarding reads it,
  so a galosh parked beside the empty does not take the stalker aboard)
  (Kirill steps round the empty on a `WalkRoute` at 0.7 m/s, 1 m wide of it on his own side,
  his walk clip slowed to match, then backs in by the canisters through the
  cobweb's threads, which the game never remarks on) → Carry (the empty rides between them;
  Kirill keeps 1.4 m off Red's elbow) → Return on boarding, 2 s or more
  into Carry (the course
  recorder flies the way back) → Done once home: the clock jumps 5 h 10 min
  and, if that is still day, on to 19:30 ("That evening at the Borscht",
  `until_evening`), and the epilogue runs as a cut scene: decontamination and
  the bonus on cards, then the evening inside the Borscht (below). The crew are the townsfolk's rigged
  scientist and factory-worker models (1.84×, idle and walk clips) with
  tooltips and no collider. Kirill's stand-off reads Red's previous-frame
  position (one frame of lag); the golden crew trace measured 0.140 m within
  its 0.15 m tolerance, not an equivalence bound for close crossings.
  The full empty is `ARTIFACT_PREVIEWS[11]`, true to
  the novel at scale 1 (its discs 46 cm apart); the canisters are a Tripo
  model (`assets::CANISTERS`, task `canisters-f6e031e0`) at 1.6×. The HUD
  panel (`story/hud.rs`) shows the chapter's title, the objective and, for
  9 s after each stage begins, Red's line (all in `ui/text.rs`); it hides
  during cut scenes and goes once the chapter is done. Kirill and Tender are
  `Mortal` (`Who::Kirill`, `Who::Tender`, with a `Stride` `move_crew` keeps and a
  `gt_anim::OverlayRig` from `death_rig(Rig::Stalker)` on their models), so the
  anomalies judge them as anyone: one taking
  either plays their death motion, the splash names them ("KIRILL IS GONE") and
  the respawn restarts the chapter with both whole. Only Kirill's brush with the
  Garage's cobweb (`GARAGE_COBWEB`, placement row 10, over the canisters) is
  the story's and starts no heart failure; his walk round the full empty keeps
  clear of the jelly pit (`kirill_s_way_round_the_empty_keeps_out_of_the_jelly_pit`).
  Dying restarts the chapter from the yard;
  the save keeps only whether it is done (`chapter1 done`), so a save made
  mid-run puts the stalker back at the hangar spawn. A save written between
  the epilogue's cue and its reel's end (the `Epilogue` resource) says
  `chapter1 epilogue` instead, and loading it plays the epilogue again from
  its first card (`Chapter::home`), once the entry curtain has lifted (a save
  written before then still owes it); a skip or the reel's end makes the next
  save `chapter1 done`. Saves written mid-epilogue before this look like any
  `chapter1 done` and load as finished (replay Chapter 1 from the load list).
  The story's systems
  run after the player chain (`.after(fly_galosh)`), so a boarding, exit
  or respawn is seen the frame it happens.
- **Chapter 1 cut scenes** (`src/story/{cutscene,shots,evening,borscht}.rs`, `src/world/indoors.rs`): `enter_stage`
  writes `StageBegan` once per stage change (a restored finished chapter
  raises none unless its epilogue is owed), and
  `cue_cutscene` plays that stage's scene (`shots::scene`, a pure function of
  the stage and a `Cast` of who stands where) through the template's
  `gt_cutscene` (reel, marks, letterbox; `cutscene.rs` is the game's side). Shots are in-engine over the
  running world: the camera eases (smoothstep) between two eye and two look
  `Mark`s, each a point or an offset kept on a moving entity, at least 0.4 m
  above the ground; a shot can be a black card with its caption centred, and
  can drain the colour (`ColorGrading` saturation 1 → 0, exposure to -0.8,
  easing at 1.2/s; cards fade at 4/s). Outbound: behind the galosh, then up
  over the wall toward the Zone (10.5 s). Shimmer: from the galosh to the
  road, then pushing in on the shimmer over the weeds (10.5 s). Bald: Red
  throws a nut that drops like a stone, over his shoulder, then from the
  side (7.5 s). Garage: low over the jelly pit, then close on the full empty
  (9.5 s). Lifting: silent, from beside the canisters, on Kirill as the
  threads part on him (6 s), then 3 s where they were. Done, the epilogue
  (`evening.rs`, 135 s, captions `text::BORSCHT_EVENING`, our own short
  lines): two cards (11 s); the afternoon (11-44 s: Red on a bar stool
  buying, Ernest wiping and pouring, a veteran stalker drinking in a booth,
  "a hole into the future", Ernest's long look while the window sun fades);
  the evening (44-80 s: Dick steers Gutalin in, Gutalin preaches at the
  window table and falls asleep, Dick's hint about the Metropole buyer,
  Ernest calls Dick to the telephone); the news (80-113 s: Dick at the
  phone, "Kirill Panov died" as the colour drains, Red drinks to him, 8 s of
  silver threads strung across the room from Creon, Red sends Creon home to
  Malta, 3 s of black for the fight); the street (113-135 s, drained 0.4:
  Red walks out under a door lamp, 30,000 lm at 2.8 m, as the camera holds
  EV 9 at night; Guta's two lines; black). The epilogue surveys the Borscht
  (`Explored`), since Red spends the evening there.
  The hall is a set (`borscht.rs`) raised on `StageBegan(Done)` 60 m under
  the Borscht's ground on render layer 3 (`SET_LAYER`, put on every
  descendant by `HierarchyPropagatePlugin::<RenderLayers>`), struck on the
  reel's end or skip: the hall scan (`models/borscht/uhd/hall.glb`, 300,879
  triangles, native 8K texture, 97 MB on the GPU, prefilled into spare
  room on the flight home and wanted through `GpuScans` behind the cards), an unlit black 40 m box past its open sides,
  six bare bulbs (1800 lm, warm; one casts shadows: every shadowed point
  light adds six views with buffers sized to the whole world's meshes, and
  six of them ran a 6 GB card out of memory), four window spots (9000 lm,
  the afternoon sun) and pane glows. `evening::light` fades the sun out and
  the bulbs from 30% to full between 38 and 52 s. Interior shots
  (`Shot::inside`) put `world::Indoors` on the camera: only layer 3 (the
  sun, the moon and the town stay out, as Bevy keeps a view's lights to its
  layers), EV 5, no terrain clamp, the `ViewFocus` left outdoors so Harmont
  keeps streaming, and the fogs kept on but cleared (`feed_ground_fog` and
  `update_distance_fog` skip an `Indoors` camera; `indoors.rs` independently
  takes off `SkyCamera` so `light_the_sky` skips it, and gives it back on exit; a
  view that lost its `DistanceFog` mid-scene failed pipeline validation).
  The eight people (`models/borscht/medium/*.glb`, Tripo models rigged by
  `tools/rig_stalker.py --a-pose --tavern --drape`, 1.62-2.00 m at 1.84×;
  `--a-pose` fits their held-out arms from the front silhouette
  (`tools/fit_held_out_arms.py`, each side on its own); long hair below
  the neck (Guta's) gets a `hair` bone under the head that every clip keeps
  hanging, so it falls over her back in Asleep; `--drape`
  hands aprons, coat tails and scarf ends below the hips to the thighs and,
  past the knees, the shins, so they lie on the lap when seated) follow `Beat`s on
  the reel's clock (`CutscenePlaying::elapsed`): a place in the hall or in the street
  (meters from the Borscht's middle toward its junction), a rise (0.27 m on
  a stool), a facing and a clip looked up by name (Sit, SitTalk, SitDrink,
  Asleep, Wipe, Pour, Lean, Idle, Walk; a `--tavern` rig's clip indices
  differ from the townsfolk's). Hall marks are set-local meters: x along the
  window wall (-Z), z toward the bar, floor 0; the measured seats and spots
  are constants in `evening.rs`. Every part begins on a cut (tested). While a scene
  plays (`CutScene::Playing`, a sub-state of `InGame`) the follow camera
  stands aside, the stalker's order is cancelled and every key and click is
  swallowed in `PreUpdate` but F12, F5 and the current Mute binding
  (N by default, or a rebound key or button). The swallow runs after settings
  apply changes and before actions read them. On entry, after the actions have
  already sampled the keyboard, `begin_cutscene` also resets the action snapshot
  (both held keys and edges). F5 opens no save list during
  a scene: press it again after; Esc or Enter skips; the HUD and
  the story panel hide behind 11% and 15% letterbox bars, captions in the
  lower one. The `ViewFocus` follows the shot's look point, so the place
  streams in (the epilogue's cards cover the Borscht's). A `Respawn` ends a
  scene; on its end the colour returns and the camera snaps back to the
  stalker (`OrbitCamera::recall`). Rolling pauses with the game.
- **Chapter 4** (`src/story/expedition/{mod,legs,arthur,trail,shots}.rs`,
  `src/zone/{chapter_four,crater_seal}.rs`): the novel's last expedition, played by night
  and on foot. Red takes Arthur Burbridge, the Vulture's son, from the Borscht under the
  Perimeter, through the suburbs, over the rails, along the marsh and the ridge and down the
  crater road to the Golden Sphere, where Arthur runs ahead into the meat grinder. It opens
  once Chapter 1 is done and runs beside Chapter 1's machinery, not through it: `Walk { leg,
  since, entered }` is its resource and `Leg` its stages, and `Expedition::{Off, UnderWay}`
  (`states.rs`, a sub-state of `InGame`) is what the other plugins read, so none of them
  needs the story. `UnderWay` runs from the briefing's start to Red's reaching the Sphere
  (and ends on any `SaveRestored`). While it does, a death of Red's or Arthur's loads the
  newest save, a save puts Red back at the Borscht's door, foot orders ignore found
  anomalies, the danger autosave stays quiet, the clock is held leg by leg, and F and H do
  nothing (the HUD says "The walk is on foot." for 3 s). Mutants still hunt only Red. The
  HUD panel (`story/hud.rs`) speaks for Chapter 1 until it is done and then for Chapter 4:
  its title, a line per leg and Red's own line for 9 s after each leg begins
  (`CHAPTER_FOUR_*` in `ui/text.rs`), which "Down! (X)" replaces while Arthur bolts.
  - *Legs* (`legs.rs`): `next_leg` is a pure rule, tested like Chapter 1's `next_stage`;
    `advance_walk` gathers its facts and `enter_leg` acts once per leg (writes `LegBegan`,
    sets and holds the clock, flips `Expedition`). The route metres are along
    `chapter_four_track()` (`roads::CHAPTER_FOUR`, the Borscht's lane to the quarry, 2391
    m), by Red's nearest point on it within 40 m (`route_metres`, `OFF_TRACK`); a gate opens
    the next leg once Red is past its metres (`GATES`). Each leg sets the clock to its hour
    on entering (`hour`, by `WorldClock::skip_to`, so the night wears on between legs and
    stands still within one) and holds it. Waiting: Arthur stands in the street 1.5 m past
    the Borscht's door (`borscht_door()`, 16 m out of the Borscht's middle toward its
    junction), from the end of Chapter 1 → Staging within 3 m of the door (`AT_DOOR`; 23:00,
    the briefing) → Breach once its scene is over (23:30; the Perimeter's breach lies at 426
    m, the crawl hole and the gun belt) → Suburbs past 586 m (01:00; the south suburbs' fork
    at 782 m) → Embankment past 1250 m (03:30; the rail crossing at 1301 m) → Marsh past
    1500 m (04:30, the dawn card; the shore at 1591 m) → Ridge past 1770 m (08:00; the pass
    at 2054 m) → Rim past 2371 m (11:00; 20 m short of the track's end, since a gate at 2391
    m could never fire) → Sphere once the sacrifice is over and Arthur is gone (the clock
    released) → Done within 6 m of the Sphere's pool (`AT_SPHERE`). The Rim runs on past the
    track's end along the quarry and crater ramps. A scene a leg opens with has 1 s to start
    before the leg counts it over (`SCENE_START`). Chapter 1's `hold_clock` stands aside
    while `Walk::under_way`: it would release the clock every frame. It asks `Walk`, not
    `Expedition`, which turns `UnderWay` a frame after the briefing holds the clock and let
    that frame release it (test `the_briefing_keeps_its_clock_held_whatever_runs_after_it`). Tests
    `each_leg_opens_past_its_route_metres`,
    `the_rim_opens_the_way_down_once_the_sacrifice_is_over`,
    `the_sphere_ends_the_walk_within_6_m`.
  - *Arthur* (`arthur.rs`, `arthur/look.rs`): the construction worker's rigged townsfolk
    model (`TOWNSFOLK[2]`, 1.84×; Kirill and Tender wear the other two) with its Crawl,
    Idle, Run and Walk clips cross-faded by his `Stride` (the crawl clip is authored
    upright, so the body is tipped 82° face-down while he lies or crawls, as the stalker's).
    He carries `Mortal(Who::Arthur)`, a `Collider` of the townsfolk's body
    (`TOWNSFOLK_BODY`), `Brushes` (he tears cobwebs as Kirill does) and a tooltip
    (`Place::Arthur`, which names X and Z). `keep_arthur` keeps him in the world from the
    end of Chapter 1 until the sacrifice (the leg Waiting to Rim; on the Rim a missing
    Arthur is the grinder's, so only a reload brings him back, and a sacrifice skipped
    in its first second cues no second one) and puts him back at the
    door on every `SaveRestored`, so he does not loiter at the Borscht through Chapter 1's
    evening scenes. He does no pathfinding and no climbing of his own: he stands on the
    rendered mesh or the top of whatever solid Red climbed (`support_height`).
  - *Trail* (`gt_npc`'s `Follow`, `keep_follow`): while `Walk::followed` (the briefing
    to the rim, while Arthur walks behind Red) Arthur follows Red with a
    `Follow::new(red, FOLLOW_GAP 10).keep_to_trail().with_max_trail(f32::MAX)`, and it is
    removed after: down to the Sphere nobody is left to spend it (test
    `the_trail_is_kept_only_while_arthur_follows`). The crate records Red's ground
    position every `STEP` 0.5 m and, with it, Red's `TrailMark` (`mark_red_trail` writes
    his gait where he is now, before the crate reads his `GlobalTransform` and mark, so a
    point and its mark come from the same frame). Keeping to the trail, Arthur walks
    along its polyline by at most his pace times `dt`, never off it, and stands with the
    10 m of it ahead (`CATCH_UP` `CLOSE_ENOUGH` 1 mm); the points he passes are spent. He
    takes each point's gait (`Gait::from_mark`, then `follow_gait`: crawling or prone is a
    crawl, running a run, walking, jumping and climbing a walk), at Red's speed for it but
    at most `CATCH_UP` 4 m/s (crawl 0.7, walk 1.8, run 4.0, so a running Red at 4.5
    draws away). A safe line for Red is safe for Arthur but for the two deliberate
    exceptions (the sleepers and the sent shimmer, below). The line (`draw_trail`) is a
    gizmo linestrip from Arthur along the follower's own trail to Red (`TrailGizmos`:
    1.5 px, depth bias -0.01, a faint warm white, srgba(0.9, 0.88, 0.7, 0.35), 0.1 m over
    `mesh_height_at`), drawn while `UnderWay`; its draped points are rebuilt only when the
    trail gains or spends a point, as the order route's are. Test
    `arthur_walks_red_s_trail_in_the_world`.
  - *Orders* (`order_arthur`, only while `UnderWay`): **X**, "Down!": he drops prone where
    he stands for `DOWN_SECONDS` 4 s, whatever the trail says, or gets up at a second X.
    **Z**, "Wait": he holds where he stands until Z again; while he waits, Red coming back
    within `CUT_REACH` 2 m of him cuts the trail, so it restarts from where he stands and
    Red can lead him a new line round a hazard that woke or drifted onto the old one
    (a fresh `Follow`; he stays waiting until Z). Both orders hold the follower
    (`Follow::hold`), so his trail goes on growing while he stands and his stuck clock
    does not run. Z is ignored while he bolts.
  - *Panic beats* (`PANIC_BEATS` in `zone/chapter_four.rs`, two, on the Ridge leg): once
    Arthur comes within `PANIC_REACH` 3 m of a beat's spot on the trail he bolts for its
    mark at `PANIC_SPEED` 4.5 m/s, leaving the trail: at 1900 m, into the heat patch's
    reach, and at 2128 m, into the lightning hollow's. A "Down!" within `HEED_SECONDS` 1.5 s
    of the bolt stops him short (a heeded Arthur has run 6.75 m) and drops him. Unheeded he
    runs on to the mark, 1.5 m inside the hazard, and stands there frozen until the Zone
    takes him (the heat patch past `SCORCH_LIMIT` 2.5 s, the lightning on its next strike,
    he being upright), so a late "Down!" is a certain death: a bolt that ended with him
    walking back could outlive a 2.5 s scorch or a strike cycle. Each spot lies 7 m outside
    its hazard, so the hazard begins 6.75 to 7.25 m along the run (test
    `each_panic_beat_meets_its_hazard_just_past_a_heeded_stop`). A beat fires once per
    Arthur (`bolted`). Red shouts "Down! (X)" over the HUD's line while he bolts.
  - *Death and saves:* a death on the walk, either one's, loses it. `Died` carries
    `Who::{Stalker, Arthur}` (the mutants send `Who::Stalker`; the anomalies and the guns
    send the victim's own, from its `Mortal`). The splash (`ui/death.rs`, `Fallen`) titles
    "ARTHUR IS GONE" or "THE ZONE TOOK YOU" and, with the walk under way, the line "The walk
    is lost." Where a death off the walk writes `Respawn`, one on the walk writes `LoadSave`
    of the newest save (`NewestSave`, `slots::newest`) through `save::retry`, which keeps
    what the fatal try found and surveyed, so the anomaly that killed, Red or Arthur, stays
    marked (`find_killer` finds it on the stalker's death only: Arthur's leaves it unmarked); with no save (the web, or none yet) it writes
    `Respawn`. The load runs the usual way (`apply_load` → `Respawn`, `restore_progress`,
    `SaveRestored`): `end_on_restore` sets `Expedition::Off` and cuts the trail (on a bare
    `Respawn` it also sets `Walk::starting()`), the save's `chapter_four` sets
    `Walk::finished()` or `Walk::starting()` and `keep_arthur` puts a fresh, calm Arthur at
    the door, so the walk starts over from the briefing either way
    (`a_respawn_on_the_walk_starts_it_over_from_the_door`). The splash's end and the load
    land a frame apart (`StateTransition` runs after `PreUpdate`), so `trigger_anomalies`
    judges no one in a frame that carries `LoadSave` or `Respawn`: the dead are still where
    they fell (`a_body_being_brought_home_is_not_judged`). A save made while `UnderWay` (F5, the
    minute's, on quitting) is taken from the walk's start (`on_the_walk`): Red at the door,
    `chapter_four` false, the clock's hour kept (the briefing's jump to 23:00 brings the
    night back). A save made while Red's last words play (`WalkScene(Leg::Done)`; the walk
    is done and `Expedition` already `Off`) is taken from the scene's end
    (`woken_after_the_walk`): Red at the hangar at 08:00 the next morning, `chapter_four`
    done, never on the crater floor the walk has done with. The F5 list's note about a
    chapter saved from its start is Chapter 1's only. The walk's chapter replay is in the load list as "Chapter 4" once any save has
    finished it (`chapter_start(4)`: Red at the door at 22:30 with Chapter 1 behind, keeping
    the survey, the finds and the finished chapters). The danger autosave does not count
    while `UnderWay`; the walk's end has no autosave trigger of its own (the minute's and
    quitting's record it). Tests
    `a_death_on_the_walk_loads_the_newest_save_keeping_its_killer`,
    `a_save_mid_walk_puts_red_at_the_borscht_door`,
    `a_save_during_the_last_words_wakes_red_at_the_hangar`,
    `a_retry_keeps_what_the_fatal_walk_found`,
    `a_chapter_four_replay_starts_at_the_borscht_door_at_night`.
  - *Hazards* (`zone/chapter_four.rs`): 27 `ROWS`, appended to `placements()` after the
    Garage's bald, so indices 13 to 39 are save keys, and the seal's row after them (40;
    `old_indices_keep_their_rows` pins both). Each row is a kind, a spot, an optional reach,
    a `Temper`, an optional linked partner and, for a shimmer, what sends it; the comments
    keep the route coordinates (metres along the track, the quarry ramp or the crater ramp,
    and to the left). They are **permanent**: they stay in the Zone in free roam before and
    after the chapter, the same on every attempt. Twelve balds (four sleepers), five
    jellies, three lightnings, two grinders and two cobwebs, a ghost, a heat patch and a
    shimmer. In order: the breach (0-1), the suburbs (2-8: a grinder in a yard, a ghost over
    boards and a bald in the clear lane between them, two cobwebs, jelly in a dry ditch, a
    sleeping bald on the hollow road), the embankment (9-11), the marsh (12-16), the ridge
    (17-22: the heat patch, a bald on the gentle slope, the lightning hollow, the linked
    pair at 2240 m, a bald on the saddle) and the rim (23-26). The abandoned suburbs' ruins
    stand 124 m off the track, so the Suburbs hazards sit by the rocks and boulders at the
    fork (700 to 1005 m), within 40 m. Two rules from the user, tested on the table: **never
    pass between two things**: every pair of hazards that show from afar (an obvious tell,
    or lightning) with a gap under 8 m between their edges hides a third hazard in the gap
    or is a linked lightning pair (`every_close_pair_hides_a_third_or_is_linked`); **if it
    looks easy, 85% chance it is deadly**: `OPENINGS` (test data) names 20 inviting spots (a
    clear lane between a yard and some boards, the dry line in the reeds, the stepping
    stones, a saddle, the bank top over the quarry ramp, the crater's rim path), 17 of them
    trapped by a hazard reaching them and 3 honest (the rails' bed north, the firm bank and
    the crest path, drawn once with Python's `random.Random(1972)` among the 17 the rules
    left free, each 1 m or more clear of every hazard): 85% to the nearest opening
    (`most_inviting_openings_are_deadly`). Every hazard lies within 40 m of the track or a
    ramp (`every_hazard_lies_near_the_route`). The walk is still passable on foot: with
    every anomaly (Chapter 4's, the seal's and the scatter's; all but the ramp grinder) a
    solid ring 0.5 m past its reach, the stalker gets along the whole track and from the
    quarry junction to the crater floor (`the_walk_is_passable`); so does the marked road,
    from the Perimeter to its last marker (`the_marked_road_is_passable`).
  - *Anomaly behaviours* (`anomalies.rs`, `tells.rs`, `nuts.rs`): the four the rows need.
    **Sleepers** (`Temper::Sleeper`, `Sleep`): dormant, so harmless, until a living body
    has crossed their reach (`Crossing` while one is inside, however slowly it crawls);
    they arm `WAKE_DELAY` 2 s after the last body is out, so Red, who crossed first, is
    safe and Arthur, ten steps behind, is not. An awake sleeper goes off once, on a body or
    on a nut thrown into it, and is dormant again (the nut over a dormant one gives it away
    and leaves it dormant: nuts still protect), so a second crossing wakes it again; a
    respawn or a load puts every sleeper back to sleep, for the same layout on every attempt
    (`a_sleeper_wakes_only_once_the_body_has_crossed`,
    `a_sleeper_spares_the_first_and_takes_the_second`, `a_nut_spends_a_sleeper`,
    `a_respawn_puts_every_sleeper_back_to_sleep`). **Linked
    bolts** (`Link`): a lightning with a partner strikes together with it (both keep the
    lower index's clock) and its bolt arcs along the ground between them, a body's height
    up (each pole draws the arc, on its own clock, from a metre-long mesh scaled to the
    gap; every lightning's meshes and materials are made once, `BoltLook`, test
    `linked_bolts_share_one_arc_mesh`), so the strike kills within reach of the segment, not only of each centre
    (`segment_offset`); a prone body is still spared. The pair at 2240 m flanks the pass 11
    m apart: the gap between is the trap. **Spanning grinders** (`Anomaly.radius`,
    `RAMP_GRINDER_RADIUS` 4.8 m): an anomaly's reach is its own radius (still its kind's by
    default) in the kill rule (`effect(kind, footprint, ..)`), the nuts and
    the autosave watch, so the ramp grinder spans the crater road's 9 m bed (a
    vehicle it ignores). **Sent shimmers** (`Sends`): the one on the embankment rests still
    (`Drift::resting`) until Red comes within 4 m of its trigger, then drifts once across
    the line he just walked (`Drift::crossing`) and takes what moves there: the answer is Z,
    a new line. A respawn or a load sets it resting again. Found anomalies steer no
    click order: the player walks the line themself.
  - *Cut scenes* (`shots.rs`; the cut-scene player is Chapter 1's, see above): the
    **briefing** opens Staging: Red's line over the two of them from the side (6 s), then
    over Red toward the Zone to the west (4 s). The **dawn card** opens the Marsh (3.5 s,
    "Dawn"). The **sacrifice** plays on the Rim once Red comes within `SACRIFICE_REACH` 25 m
    of the ramp grinder (across the only way down, so it always comes before Red can reach
    the grinder): Arthur is `Spared` (the anomalies leave him be until the scene ends), sees
    the Sphere and shouts (`ARTHUR_SHOUT`, 2.5 s behind him looking at the Sphere) and runs
    for the grinder (the panic bolt, 4.5 m/s, the camera following), the camera holds the
    grinder for his last 1.5 s (drained) and falls to black (2 s) the moment he reaches it,
    then 5 s on Red where he stopped, from the grinder's side, drained. This kill is the
    story's, not a failure: no `Died`, no splash. Inside the grinder's ring a scripted cue
    (`Sacrifice { victim, index, motion }`, `story/expedition/sacrifice.rs`: `reach_grinder`
    then `take_sacrifice`) starts his grinder death motion under the falling black, writes
    the grinder's `AnomalyDischarged` and rests it; his `DeathOutcome` follows at the 2.4 s
    beat. When the scene ends or is skipped, `end_sacrifice` hands on an outcome still
    held, or, if he never reached the grinder, writes the discharge and an outcome at the
    grinder's centre: one outcome and one discharge either way (none when a `Respawn`, Red's
    death or a load, cuts the scene). Then (`close_walk_scene`, by `WalkScene` telling
    which scene it was) Arthur is despawned and the grinder rests `GRINDER_REST` 600 s, so
    Red can walk down;
    the leg becomes the Sphere's. The **last words** play on reaching the Sphere's pool (4 s
    on Red, 8 s of Red's words on a black card, `RED_LAST_WORDS`, then 3 s black), and
    nothing answers. As the walk reaches Done `Finished` gains 4 (a save then writes
    `chapter4 done`) and the clock is released; at the scene's end Red wakes at the hangar
    the next morning (`Respawn`, the clock skipped to 08:00): the permanent grinder, awake
    again after its rest, would otherwise trap a walker in the crater, which stays reachable
    by car. Tests `the_walk_scenes_play_on_their_legs`,
    `the_sacrifice_loses_arthur_to_black_as_he_reaches_the_grinder`,
    `the_rim_scene_spares_arthur_until_the_grinder_takes_him`,
    `the_grinder_takes_arthur_on_screen_and_hands_him_over_once`,
    `a_sacrifice_skipped_before_the_grinder_still_hands_him_over_once`,
    `a_sacrifice_skipped_mid_motion_hands_him_over_once`,
    `a_respawn_cutting_the_sacrifice_hands_nothing_over`,
    `finishing_records_chapter_four_and_wakes_red_at_the_hangar`.
  - *The crater seal* (`zone/crater_seal.rs`, `chapter_four.rs`): the Sphere is not
    approachable but through the ramp grinder. The grinder (`RAMP_GRINDER`, (-1246.2, 88.3),
    crater-ramp metre 462, the first point a 1.6 m eye sees the Sphere from, ray-marched
    once on the rendered ground) sits at the head of the road's last lap, with a derelict
    quarry excavator leaning over it from the inner bank (the rusted dump truck with a
    bucket boom, `VEHICLE_QUARRY` at scale 9, `Collider` and `Unclimbable`, at (-1233.2,
    91.8), 13.5 m from the grinder and 0.5 m off the bed, leaning 12° with the bank,
    `excavator_pose`; every pillar of it 4.5 m or more from the road's middle). Walkable
    ground (no steeper than 45°, as click orders take it) reaches the floor from the road
    only on the last bend before the grinder: by the pool the lap's inner bank is a cliff,
    and further on the excavator stands on it, which leaves the gentle slope between them,
    the easy way down. A bald waits there (the seal's one row, 9.5 m in from the road's
    middle, at crater metre 430; without it the test fails). So every walk to the Sphere
    passes through the grinder's reach: from 24 starts 160 m round the pool, every foot path
    passes within `RAMP_GRINDER_RADIUS` of it, and with its ring blocked too none comes
    within 15 m of the pool (`the_sphere_is_reached_only_past_the_ramp_grinder`;
    `the_seal_keeps_off_the_road_s_bed` keeps the bed clear). The seal is a hidden hazard,
    like the rest ("if it looks easy, it is deadly"), and no scree rocks: the lap's inner
    bank is already steeper than 45° there. A scramble down the cliffs stays possible, as
    anywhere in the Zone. Once the grinder and the bald are found, a foot click order no
    longer walks down the road (what routes is a scramble steeper than 45°); the car's and
    the carrier's still drive it (`click_orders_reach_the_crater_floor`).
- **Collision** (`src/world/collision.rs`; the pillar model and its queries are
  `gt_collision`'s, called as `PILLARS.push_out` and so on): every solid model carries
  a `Collider`, a set of upright `Pillar`s posed by its `GlobalTransform`; `push_out`
  moves bodies out of them. Pillars under `STEP_HEIGHT` are stepped over, ones above the body are passed
  under (standing body 1.8 m, crouching 1.15 m, prone 0.5 m; radius 0.35 m).
  `player/actions.rs` permits lowering immediately, but raising only if the
  posed pillars have headroom at the feet, including raised unclimbable
  pillars. Releasing a low stance keeps it when blocked; from prone the
  stalker may rise to crouching if that fits. Since saves store feet only,
  revalidate standing at each supported update, including after load and
  collision streaming; retain the highest requested-or-lower stance that
  fits at the saved feet. No posture field is added to the save. Reject a step that would raise
  the body into a ceiling, and clamp vertical ascent at overhead contact.
  Give every new solid model a `Collider`.
  A collider with a `Weight` (trees by size, the marsh props) gives way to a
  heavier `Crusher` (`world/crush.rs`): the stalker (90 kg), their car and the
  patrol (12 t) run through it and knock it down. Trees fall through
  `TreeBreak`, slender props topple and squat ones sink; none return during the
  run. Crushers also trample the plants under their footprint (`Trampled`
  keeps them gone when tiles re-stream). The stalker climbs a solid they press
  into (`climb_top`; `Gait::Climb` plays the crawl clip upright) and stands on
  its pillars' tops (`support_height`). `Unclimbable` solids (cordon walls and
  checkpoints, trees, guards, vegetation clusters, marsh trees) fence bodies
  out at any height (`fence_out`).
  Pillar files come from the model on a grid of upright columns, a disc of 0.6
  cells on each column the surface touches, so they overshot the model by up
  to 1.1-1.3 cells times the placed scale. ColliderLab's fit
  (`~/Projects/Hobby/julia-projects/ColliderLab`, `bin/colliderfit.jl`) measures
  every mapped solid's pillars against its GLB, per height slab and in the
  body band, and ranks them by the metres they stand off the model. Every file
  but the procedural ones is fitted: `tools/fit_collision_pillars.py` runs
  `tools/sample_landmark_ground.py --from-pillars <the unfitted file> --fit T`
  (via `tools/pillar_fit.py`) over the 67 non-rock files fitted here, from their state at
  `f3296e6`, and writes the options on each file's second line. It clips every
  disc to stand at most T off the model's plan footprint, T being 0.15 m over
  the largest scale the solid is placed at (0.1 m for solids up to 8 m per
  unit, 0.2 m for the dioramas; the Borscht is fitted in its 2x-stretched
  frame), and patches only what the clipping uncovered, so a courtyard the old
  discs left open stays open. Models with a body band (1.8 m over `ground`:
  buildings, vehicles, props, the sites with a flat footing) also clip the
  discs a walking body meets to the model's section there. The dioramas (the
  sites with a `_ground.rs` relief: Ridge, Golden Sphere, Marsh...) are only
  clipped, never patched, since their plan footprint is the whole slab and
  their relief file stays as it was; the vehicle that moves parts (the rescue
  helicopter) is fitted to its `Body` node alone. Measured 2026-12-04 (the fit
  before -> after; the worst metres off the model, plan or body band):
  | kind | solids | offenders | worst m | pillars |
  |---|---|---|---|---|
  | sites | 24 | 24 -> 0 | 1.95 -> 0.25 | 30,812 -> 31,675 |
  | Harmont buildings, warehouse | 18 | 18 -> 0 | 1.28 -> 0.20 | 6,016 -> 7,777 |
  | vehicles | 11 | 8 -> 0 | 1.49 -> 0.20 | 4,304 -> 4,505 |
  | dressing props | 9 | 7 -> 0 | 1.11 -> 0.16 | 492 -> 598 |
  | wreck props | 7 | 7 -> 0 | 0.85 -> 0.11 | 329 -> 461 |
  | vegetation stands | 4 | 4 -> 0 | 0.43 -> 0.15 | 300 -> 295 |
  | checkpoint | 1 | 1 -> 0 | 0.36 -> 0.18 | 785 -> 771 |
  `doc/collider-fit-audit.csv` keeps that run (each solid, its file's hash,
  worst metres, footprint share off the model), written by
  `tools/fit_collision_pillars.py --audit metrics.json`;
  `collision::tests::every_pillar_file_was_audited_within_the_bound` fails if a
  file changed since, or any solid stands over 0.3 m or 10% off.
  `collision::tests::the_other_pillar_files_are_pinned` hashes every pillar
  file but the rocks': regenerate one, measure it with the fit, rewrite the
  audit, then pin the printed hash. `--dump-colliders` has to be re-run before
  the fit's placement counts match again.
  Every query poses pillars through `Collider::posed` and scans every spawned
  collider; there is no broadphase on purpose. Measured 2026-11-30 (before the 2026-12-09 walker swap; traced playtest
  build, RTX 2060 on Xvfb): `move_player` with its four queries costs 0.27 ms a
  frame on a Zone walk and 0.30 ms in the hangar yard, the densest collider area
  (about 3,500 pillars within 60 m), so a grid kept in step with tile streaming,
  moving bodies and crushed solids would save at most ~0.2 ms. Add one only if a
  trace shows these queries grow.
  `--dump-colliders <FILE>` (`src/collider_dump.rs`, native only) writes them all
  for sealing audits: the run enters the Zone by itself without touching the save,
  steps its own `StreamAnchor` over the 28 x 28 playable tiles in 100 stops three
  tiles apart (each stays until 20 frames pass with no new collider, 30 to 600
  frames), and quits. It writes `# source`, `# settled` and `# complete: yes|no`
  lines, then `model,pillar_index,x,z,radius,bottom,top,collider,moving`, one row
  per posed pillar. `model` is the `Describe` place, else the nearest `Name` or
  scene file up the parents, prefixed `streamed:` under a `Streamed` group (scenery
  tiles, wall post chunks). Re-streamed statics are written once; bodies that moved
  during the sweep are marked `moving`, posed where first seen. Measured
  2026-11-29 (playtest build, RTX 2060 on Xvfb): 2-5 minutes, about 35,600
  colliders and 139,600 rows (11 MB). Of those, 880 are static, 34,703 streamed
  (23,840 wall posts, 9,011 boulders, 1,557 trees, 209 vegetation clusters, the
  site and building solids) and about 39 moving. Anything left without a name
  is written as `unnamed:<n>` and counted on stderr.
- **Audio** (`src/audio/`) is synthesized at startup. Every sound comes from
  an in-game entity (an animal, mutant, anomaly, vehicle, gun, helicopter): the
  hangar splash is silent, since no such entity is in the scene before the game
  starts (test `the_splash_is_silent_while_no_entity_sounds`; the ready chime is
  the one interface sound).
  In the Zone: looping ambience
  in three stems,
  gait-dependent footsteps, jump and landing, vehicle doors, and a speed-driven
  engine. Wildlife calls, footfalls, takeoff/landing, and fight cues originate
  from the creature's world position; nearby sounds pan with the camera and fade
  with distance. Footfalls follow accepted travel and attack sounds follow
  chase, lunge, and hit events. Each Perimeter gun burst (`GunSound`) plays a
  synthesized gatling or naval burst at the muzzle (`gt_synth::burst` with `Burst::LIGHT` or `Burst::HEAVY`, played by `audio/guns.rs`), full
  within 90 m and fading out by 650 m. Helicopter rotors and machine blasts
  have their own voices (see Rescue helicopter and Machines); a landing nut
  clinks, plops or, in a bald, slams (see Nuts). N mutes both positional and non-positional audio.
  *Primed one-shots*: every one-shot clip (footsteps, calls, nuts, blasts, bursts, the menu's cues, the wind's gusts) begins with 512 silent samples (`gt_synth::primed`, 1,024 bytes, 23 ms at 22,050 Hz). Bevy's audio makes the player on the mixer and appends the decoder after it, so the converter is built on rodio's empty queue, which always reports 512 samples at 48,000 Hz whatever the output's rate, so the first 512 samples of a 22,050 Hz clip played unconverted (too fast, a fast head on short sounds); the silence takes that hit. Loops are not primed. The lead goes (and the trace is re-recorded) once Bevy appends before the mixer add.
  *Menu tick* (`audio/menu.rs`): a tick (`gt_synth::menu_tick`, 35 ms, a short
  low-passed click, 2,610 bytes) plays whenever the focus moves in a list, and a
  soft two-note ping (`menu_confirm`, 0.22 s, 10,770 bytes) for Enter or a click
  that picks. `gt_settings` writes `MenuMoved` from the dialogs (the splash, save,
  load and pause lists and their questions: a step is `Step`, the pointer
  moving onto another row or answer `Hover`, Enter or a click that picks `Confirm`,
  Esc or a no `Back`) and from the settings screen (a row `Step`, a tab `Tab`, the
  pointer moving onto another row, a tab or a value's arrow `Hover`); Roadside's own
  lists write `Step` themselves: the carried list on I (`choose_thing`: Tab, Up,
  Down and Shift+Tab, one per real move; the list wraps, so only a lone thing
  says nothing) and the map's colour swatches (`tick_pen_colour`: keys 1-5 and a
  click, only when the pen's colour changes while the map is open). Nothing
  ticks as a menu opens, on a clamped step, or for the same swatch again.
  *Hover* (every clickable item lights and ticks): the pointer **moving** onto
  (not resting under: a list drawn again under a still pointer must not take the
  light from the keys) a dialog's row or answer button moves that list's cursor,
  so exactly one item of a list is lit; a settings row (or the arrow or Reset in
  it) takes the selection and its band; the settings tabs, the arrows, the Resets,
  the save list's Delete button and the map's colour swatches have no cursor and
  are lit only while the pointer is over them (`gt_settings::HoverItem`, read each
  frame from picking's hover map: a layer above hides what is under it): the
  tabs and arrows in the selected amber, the Delete button in the lit row
  background, a swatch other than the pen's with a 2 px ring in the note's
  bright fill (`ui/map_input.rs`' `make_swatch_hoverable`, `light_swatches`). The
  shown tab and the pen's own swatch are lit already: they are not `live`, so
  they neither light more nor tick (`light_swatches` follows the pen).
  Each says `Hover` once per item entered (the pointer going on over it says
  nothing), nothing while the settings screen awaits a key or a question is
  asked of the rows under it, and nothing from a menu under a covering layer. Not
  clickable, so not hovered: the carried list on I (keys only), the death splash,
  the cut scenes, the HUD and the hover box. The map's pins and strokes (a drag
  moves a pin, a right click rubs one out) are not lit under the pointer yet
  (`todo-issues.md`). The
  crate's `MenuSoundPlugin` plays the clip on the `effects` channel (so Master
  and Effects volume apply), one cue at a time (a new one cuts the old), and
  `MenuSoundSystems` runs only while the game is not N-muted. A failed splash
  (Enter or Esc quits) has no list, so no tick.
  *Ambience stems* (`audio/{ambience,stems}.rs`): the base (drone, the far
  moans and pings; 150 s), the birds (the old loop's chirps alone, 150 s)
  and the insects
  (a soft rasping buzz of four voices, a 12 s seamless loop, RMS 0.02,
  quiet under the base).
  `sync_ambience_stems` sets each from the listener's ear: the base stays at
  1; the birds and the insects take the quietest any anomaly makes them
  (`zone::senses::quiet`): 0 within its hush, measured across the ground from
  its edge, back to 1 over `FADE` 6 m, eased over about a second. Every kind
  hushes the insects while it is not a sleeper (a bolt only around its strike,
  so the insects come back for about 2.7 s between strikes): the grinder (20 m) and the
  bald (15 m) hush the birds too, a bolt (30 m, only in its 1.5 s warning and
  for `STRUCK_HUSH` 5 s after a strike) as well; the ghost and the heat patch
  hush the insects over 12 m, the shimmer 10 m, the jelly, burning fluff and
  shadow 8 m, and the cobweb 6 m. A sleeper not yet woken hushes nothing at
  all: it stays undetected by ear until a body wakes it. These distances
  are not class-scaled: the hush is an absence of ambience, not an anomaly voice. The insects play
  by day only (times `WorldClock::daylight`), and only in the Zone: they
  are silent at the Perimeter and everywhere on its Harmont side (the
  hangar yard, Harmont, the checkpoints) and rise smoothly to full 40 m
  inside it (`world::zone_depth_gain`, from the same ear), so the hangar
  yard and the town keep the drone and the birds, and the drone still plays
  everywhere. The fade keeps a crossing of the gate's road or the crawl hole
  from popping in one step; the hush, the night and the place multiply,
  every factor a gain in 0..=1, so the result is never louder than the quietest of them. The stems keep
  playing while paused, as the single loop did. The base and the birds play
  at the fixed `MIX_GAIN` 7.4689, the gain that once brought their mix (with
  the wind in it) to RMS 0.19, so each layer is as loud as it was: their mix
  is now RMS 0.13, peak 0.68 (was 0.80), and the base has no noise bed (sample
  roughness RMS(diff)/RMS 0.054, was 0.49). The old base wind, one-pole
  low-passed noise at ~350 Hz with a brown rumble, sounded like falling
  water and masked the Zone; it is kept, unplayed, as `add_rushing_water`
  for a future waterfall or fast river (the map has none).
  *Wind* (`audio/wind.rs`, all clips made once at startup in `WindSounds`, from `gt_synth`'s `GustBank`: the banks, voices and `GustScheduler` are the crate's, the spells and playing Roadside's):
  rare, and never a steady bed (a continuous band of noise sounded like
  water, so there is none). The wind is heard in spells (`spell(Wind::
  seconds)`): in each 90 s slot, 60% hold one of 30-60 s at a place the slot's
  hash picks, easing in and out over 4 s, so the windy stretches take about a
  third of the time with calms of minutes between and a heard gust comes about
  every two minutes; the plants and the coat still move in every gust. A heard
  gust (`heard` = `gust x spell`) brings one-shots (`WindCue`), picked by
  `GustScheduler` from a generator seeded per gust, never one variant twice in
  a row, each family's events coming at a rate that rises from its onset to a
  full gust: puffs and rustles from gust 0.1-0.15 (2.2/s and 2.4/s at full),
  the coat's slaps on foot or on the galosh's open deck from 0.5 (1.3
  clusters/s), whistles from 0.4
  (1/s), creaks from 0.45 (0.35/s). Puffs: 8 variants, 0.25-0.7 s, bands from
  400-1400 Hz up 2.5-4.5x, quick rise; the two biggest only from gust 0.55 and
  0.7; peak 0.11-0.22 times the gust. Slaps: 8 weights, 3-8 cracks of 10-25 ms
  fluttering at 7-12 Hz, from a heavy hem (150-1200 Hz) to a light collar
  (450-3200 Hz, only from gust 0.75); peak 0.11-0.2 times the gust squared.
  Whistles (wind through gaps and holes): 21 holes, a noise-excited resonance
  (Q 60, a beating pair 160) wavering 2%: 700 Hz-5 kHz, 0.3-2.8 s, steady,
  rising or falling by a third, warbling (6.5 Hz), pulsing (5 Hz), overblown
  (leaping to the octave at its peak) or a beating pair 6 Hz apart; peak 0.04
  (faint) to 0.18 (clear) times the gust; common chirps (weight 2-3, from gust
  0.4, 0.3-0.6 s), longer calls (1.2, from 0.5, 0.8-1.4 s), strong calls (0.8,
  from 0.75, 1.5-2 s) and rare long moans (0.3, from 0.85, 2.5-2.8 s).
  Rustles (weeds, grass, leaves, bushes): 8 variants of 0.5-2.6 s, random
  grains (120-1500 a second at the thickest) each a click through a band
  (600-3500 Hz up to 8 kHz) and bunched in bursts at 2-12 Hz, so they crackle
  (peak over RMS above 6, where a hiss has about 4); peak 0.06-0.12 times the
  gust, the long sweep only from gust 0.5. Creaks (trees and branches moving):
  5 variants of 0.7-2.2 s, a wooden resonance (Q 14, 120-520 Hz) gliding up
  or down and plucked by 9-55 stick-slip pulses a second; peak 0.09-0.16
  times the gust, the long dark sway only from gust 0.7. Levels sit below the
  approved prototype's at the input to the mix. The wind submix adds a 30%
  gain boost and scales overlapping clips together to a conservative
  summed peak of 0.30; it never changes the levels of the other sounds.
  Pausing freezes scheduling but lets the existing sounds finish alongside
  the ambience. Death and `Indoors` cut these one-shots. The outside
  ambience stems also fade down in interior cut scenes and return on exit.
  N mutes the wind; every clip leaves with the Zone.
  *Anomaly voices* (`audio/anomalies.rs`, all clips made once at startup in
  `AnomalySounds`): one looping spatial voice per (anomaly, `Hum`) heard at
  the listener's ear, culled past `CULL` 25 m from the edge; its gain is
  peak x `falloff::gain(across, Reach::Within(carries))` x the phase factor,
  spatial scale 1/`PAN_REACH` 75 (so the gain, not the panner, fades it).
  Revisit this scale in slice 2: a wobbled xxl footprint could reach 67.5 m
  from its centre, so with 25 m of sound reach the panner needs about 92.5 m.
  *Size class and reach:* every anomaly voice carries 3 to 25 m past the
  anomaly's edge by its size class (`footprint::SizeClass`, from the
  footprint's span across, twice the mean radius `Footprint::span`: xs, s, m,
  l, xl, xxl start at 5, 10, 20, 40, 70, 100 m; under 5 m is xs). This
  uses the mean diameter, not twice the sampled maximum radius
  (`Footprint::extent`): using extent would change the class of 56 of the
  773 rows. Confirm mean vs maximum diameter, and class starts vs nominal
  sizes, with the user before slice 2; the present rule stays as written. A class's
  main-voice reach (`SizeClass::sound_reach`) is 3, 6, 10, 15, 20, 25 m. A
  kind's main voice (a bald's thrum, the grinder's creak, the jelly's fizz, the
  ghost's whistle, the bolt's buzz, the heat whine, the shimmer's tick) carries
  that reach; its other voices keep their ratio to it (`Hum::carries`: a bald's
  hiss is 6/15 of its thrum, 1.2 m for an xs bald, 10 m for an xxl one). The
  one-shots (a bolt's crack and thunder, a bald's slam, a
  ghost's gust, the jelly's pops, a torn cobweb's crackle, the heat patch's
  dry grass) carry the main reach of their anomaly, measured from its edge, and
  are silent past it. The story's rows go by class like the rest (the balds
  there are xs: 3 m). The flies on remains keep their own 12 m. The baked rows
  (773, including saturation rows 153–772): 204 xs, 121 s, 283 m, 165 l,
  none xl or xxl yet; balds 3, 10 or 15 m, heat patches 6 or 10, ghosts and
  shimmers 3, 6 or 10, grinders, lightning, jelly and cobwebs 3; the silent
  fluff and shadow have class reaches of 6 and 3 m respectively. Loops (the base reach at which the
  ratio is taken, peak; the table above scales them): bald
  hum, 31 and 31.3 Hz with harmonics beating at 0.3 Hz plus a 62/62.6 Hz
  octave pair as loud as the fundamental, for laptop speakers (15 m, 0.9) and inflow
  hiss (6 m, 0.35); fed grinder creak, fading over `SETTLING` 90 s after a
  meal (25 m, 0.6; an armed grinder is silent); jelly fizz (3 m, 0.4); ghost
  whistle rising over `GHOST_RISE` 3 s in gain and pitch (0.6 to 1.2 speed)
  (30 m, 0.7); bolt buzz, 100 Hz odd harmonics and sparks, rising over the
  1.5 s warning (30 m, 0.8); heat tinnitus whine at 6.2 kHz (5 m, 0.25);
  shimmer ticking seven a second with a breeze while it drifts (20 m, 0.6);
  flies over a `Swarm` by day (12 m, 0.5; not scaled). Fluff, cobweb and shadow have no
  loop; a sleeper not yet woken is silent. One-shots (`AnomalyCue`): a bolt's
  crack and thunder once per strike, whichever pole reports it (the bolt's
  class reach from its edge); a bald's slam (the nut slam's clip, `nuts.rs`) for any
  bald discharge except one with a nut slam within twice `LARGEST_BALD`
  (63 m) that frame, so a nut
  never slams twice; a ghost's gust as it starts to whirl, which also
  emits the sparrow `CreatureSound` `Wings` audio cue within the 25 m cull
  (formerly 60 m, no change to bird movement); a pop as each jelly bubble
  bursts (`Bubble::bursts`); a dry crackle for a torn cobweb (one a frame);
  and dry-grass crackle every `CRACKLE_STRIDE` 0.7 m the stalker walks on a
  heat patch. Pausing despawns every voice and cue; mute (N) starts new
  voices muted and plays no cues; all leave with the Zone (`DespawnOnExit`).
  Playback follows the system's default audio output.
  *Distance law* (`audio/falloff.rs`): every positional sound (creatures,
  guns, blasts, nuts, anomaly cues and hums, rotors) gets its loudness from one
  pure function, `gain(distance, Reach)` (`gt_sound::gain_with_floor` with a 1 m floor): inverse distance beyond a floor of an
  eighth of the class's reach (at least 1 m, gain 1 inside), times a smoothstep
  cut over the last 30% of the reach, so it falls monotonely and is exactly 0 at
  the reach. The distance is `falloff::distance(ears, source)`: ground plane plus
  height difference from the audio `Ears` (the camera's `ViewFocus`), never the
  camera's height, so the shoulder view and the zoom hear alike. Each sound's
  `SpatialScale` is `1/reach` (`engine_scale`), so rodio's own 1/d^2 attenuation
  stays off and only pans. The pan is the one
  listener's on `Ears` (`audio::listener()`, the template's `gt_sound::ears`,
  ears 0.85 m apart): rodio 0.22 gives the louder channel to the farther ear, so
  its ear offsets are swapped and a sound right of the view is heard on the
  right, at most 2:1 over the other channel. Reaches (m): creature step 38, impact 40, nut clink
  45, wings 51, whine 62, call 76, yelp 96, growl/alarm/strike
  108, bird call 155, rotor 400, gun 650, blast 900; every anomaly voice
  (hums, a bald's slam, a ghost's gust, a bolt's crack, the tells' pops and
  crackles) uses `Reach::Within(m)` by its size class, 3 to 25 m from its edge. Before, each
  class had its own near/far and a squared linear fade; pinned in `cargo test`
  (`falloff::tests`; `audio/gain_trace.rs` pins every class's curve bit for bit).
  *Footsteps* (`audio/footsteps.rs` maps each `Footing` to a stock `gt_synth::Surface`; `gt_synth::footstep` makes the clips) sound the ground underfoot: weeds, earth,
  mud, gravel (crushed stone), asphalt, rock, stepping stones and metal, each
  synthesized for walking, running and crawling (24 clips), half as loud as the
  first design (`MILDNESS` 0.5, -6 dB), through a one-pole low-pass near 2.5 kHz
  (`SOFTEN`) and a 12 ms attack (`ATTACK`), with the jump half as loud and
  lower (120 Hz); a landing plays the surface's running step. `world/footing.rs` decides it when a step lands.
  Crouch walks use the walking clip family at a 0.45 m step spacing, while
  stationary crouch-idle remains silent. The smoothed effort value also shortens each step distance by up to 10%
  and lowers normal footstep playback pitch by up to 12%, sharing the stride
  scale used by the animation; the clip still follows the supporting surface.
  Standing more than 8 cm above the rendered ground and within a step of a supporting solid, the stalker hears
  its `Underfoot` tag (vehicles, wagons and wrecks are metal, boulders and the
  roadside rocks rock, the marsh's rocks stepping stones and its mud mounds
  mud), or concrete (the asphalt step) for an untagged one such as a building.
  Otherwise `Terrain::footing_at` reads the layers the terrain shader paints:
  water over 3 cm deep is mud; a road's bed is asphalt (its tar), gravel (the
  railway's ballast) or earth (dirt roads, ramps and shoulders); the plaza and
  the hangar yard are concrete; ground steeper than halfway into the shader's
  rock blend (1 - normal.y > 0.36) is rock; then wetness over 0.5 is mud, the
  quarry floor gravel, exposed earth over 0.5 earth, and the rest weeds.
- **Stalker model** (`STALKER_MODEL`: `assets/models/soldier/uhd/soldier_rigged.glb`)
  is the UHD Tripo soldier scan (~2M triangles, 4K normal-mapped PBR) rigged in
  headless Blender by `tools/rig_stalker.py` (its docstring has the soldier command).
  It binds in the scan's own arms-down pose. Its arms hang against the body, where
  distance weights would give the torso's sides to the arms, so bone heat runs on the
  `medium/` scan of the same soldier and `--weights-from` copies those weights onto
  the full mesh. `--player-locomotion` bakes planted Walk and Run for this model
  only; without it the shared rigs keep their five old clips. The stock player
  requires fourteen named clips: Crawl/Idle/Jump/Run/Walk/CrouchIdle/CrouchWalk/
  JumpFall/JumpLand/Roll/RollBack/RollLeft/RollRight/Pickup. The player's graph waits for the parent `Gltf` and
  resolves those names, refreshing them after a file reload; a missing name
  is logged as an error and disables the graph and foot correction rather than
  selecting a different clip. Guards, townsfolk and crew still use their own
  five-clip index contracts, and the splash poses this rig's bones directly.
  `src/player/animation.rs` cross-fades by `Gait` and pitches the body face-down
  while crawling (the Crawl clip is posed standing). Walk and Run advance by
  accepted horizontal travel, one cycle per 1.5 m and 2.7 m respectively,
  reversing their phase when moving backward; Crawl also follows accepted travel.
  From the first walking step, ankle targets move 25% closer to the player's
  centerline. Planted feet stay on their contact points. When walking stops,
  the feet blend back to the wider standing pose over 180 ms.
  While standing quietly on the ground the stalker occasionally touches their
  nose, scratches their head or performs a squat. The hand gestures reach
  head-relative targets using the right arm. The squat blends the existing
  standing and crouch clips without changing the gameplay posture or collider.
  Quiet intervals last 8–15 seconds. Movement and roll input interrupt the
  gesture immediately, and pause holds the displayed pose.
  CrouchWalk has a 0.9 m cycle with its own low, planted-foot stance.
  On the rebuilt soldier mesh, 60 Hz skinned samples (121 idle and 61 walk)
  reach at most 1.1384 m above the soles, with less than 1 mm
  floor penetration on level support. Runtime anchoring handles uneven ground.
  The authored rising, falling and landing clips are 0.2, 0.3 and 0.2 s;
  presentation follows the controller rather than setting its gravity.
  A blocked step or large teleport does not advance the cadence. Climb remains
  time-driven and a still prone body holds its crawl pose.
  **Actions** (`player/actions.rs`): Left Alt holds crouch at 1.0 m/s;
  Ctrl still requests prone, taking precedence. Both low postures suppress
  climbing, running and jumping, and remain low while falling off a ledge.
  Crouch-idle is still for the moving-body hazards, crouch-walk moves, and
  neither grants the prone-only rules of anomalies, the Golden Sphere or
  the Perimeter. Arthur follows a crouch trail as a normal walk; his existing
  rig and prone instructions are preserved. A valid standing jump consumes
  its Space edge during the movement Update before climb, scales takeoff by
  effort, and follows actual rising/falling motion. The 0.2 s landing pose is
  cosmetic; ordinary movement and another valid jump may interrupt it.
  Q, E, 2 and 3 start a left, right, forward or backward roll respectively
  on the grounded Update. The stalker keeps their starting facing and cancels
  the active click route. WASD can bend the travel at most 0.8 rad/s.
  Tapping (up to 0.1 s) moves 2 m on dry unloaded support. Holding the
  initiating key extends the same roll linearly from 2 m at 0.1 s to 6 m
  at 2 s. The roll starts immediately at 7.5 m/s. Releasing finishes the
  remaining tumble, and holding past the limit requires a fresh press for
  another roll. The full distance is scaled by the common roll capability (35% when fully burdened). A
  0.82 m radius, 1.15 m high upright tumble envelope tests existing
  collision queries at steps no longer than 0.175 m, resampling ground
  and rejecting deeper water beyond 0.28 m, drops/steps above 0.4 m,
  ceilings and obstructions. A blocked step ends the roll promptly; valid
  jump takes priority, and invalid edges do not queue. Rolling is moving,
  never prone or immune to hazards. The authored Pickup and four Roll poses use
  controller clocks, including after culling, with foot anchoring disabled.
  Pickup turns the authored right-hand bearing toward the item in place;
  it adds up to 0.18 m of wrist correction with length-preserving two-link
  constraints as for feet. Distant, unusually high or low targets retain
  the original logical reach: cosmetic correction cannot extend arm length. Cut
  scenes or dying bodies take precedence over locomotion; boarding, rescue,
  respawn and load use the existing controller reset.
  **Effort** (`player/effort.rs`): before steering, the controller reads
  actual footing and water depth, and the dressing bog marker. Mud retains
  72% of base pace; water retains 1 − 0.46 × depth in metres (depth capped
  at 1), with no run from 0.5 m. A bog retains 50% and forbids running;
  take the stricter surface penalty, never multiply bog/mud/water together.
  Raised support excludes underlying water and bog. The normalized load
  from `Inventory` (occupied small slots / four, or full for any big item)
  independently retains 65% pace, 45% jump and 35% roll capability at full load,
  linearly scaled from empty; running remains available at the reduced
  speed on firm ground even at full load. Surface impedance also scales jump
  takeoff and climb rate. A soft leg keeps its
  separate half-walk, no-run/no-jump rule. The limits apply immediately;
  only the stride/pitch and pose feedback ease at 8 per second. The
  stalker's spine leans forward by up to 12° times effort (separate from root
  pitch and foot placement), and sticky ground adds up to 7 cm of swing-foot
  lift using the existing bounded leg solve, with a slow-start extraction
  envelope. No stance contact is displaced. Neither layer owns an airborne,
  climbing, prone, driving or exclusive-action pose. Culled/paused clip
  frames retain the base spine rotation without accumulating lean, and the
  death handoff captures the last displayed effort pose. The existing
  collision sweep and water traversal limits still apply. Load derives from
  the saved inventory; controller-only apps without it use empty load. Native
  playtest-only `--carry-load 0|0.5|1` overrides this provider for measurements. In this fixture
  only, each created footstep audio sink logs its footing, gait, pitch, effort,
  accepted position and simulation time (`Playtest aid: footstep`), so actual
  emitted gait/audio events can be aligned to a game-only WAV and footage.
  **Foot placement** (`player/animation/feet.rs`; the two-bone solver and its
  joint write, the stride curves and the leg binding are `gt_anim`'s, which
  Roadside calls with its own stances, reach and bone names): after Bevy's
  animation and the soft-leg wobble, each stance foot retains its contact point on rendered terrain
  or a supporting posed collider, following that collider if it moves. The
  two-bone correction is limited to 18 cm and the leg's reachable length; the
  ankle's retained orientation is bounded too. When walking or running stops,
  the stride anchors fade through the 180 ms clip blend, then idle feet anchor
  from the settled pose; restarting a stride waits for its blend before planting.
  It yields to prone/crawl, jump, climb, driving, rescue sling, a pitched body or
  `ExclusiveAvatarPose` (the native physical recovery handoff marker), and
  releases anchors while the unseen-rig optimization has removed the graph. Clip and transition clocks hold while paused or unseen. Pausing restores
  the last displayed planted pose after raw curves; death hands that pose to the
  authored death capture once, before the death writer takes over. If a culled
  rig's gait, grounding or pitch makes planting ineligible, its old planted pose
  is discarded so death captures the live pose, even when both changes happen
  in one frame.
  **Rig audit:** the transferred knee weights are entirely on thigh/shin in the
  sampled joint regions; at the elbows their 10th-percentile share is at least
  98.8%. In sampled bent run poses, 99th-percentile joint-edge stretch fell from
  1.59× to 1.47× at a knee and 1.70× to 1.54× at an elbow. Crawl is unchanged
  and still reaches 2.23× at one sampled elbow: the scan's deformation is not
  fixed by animation alone. At the sampled interior stance keys and chosen
  cadence, horizontal ankle drift fell from 5.94/5.15 cm (walk/run) to under
  0.001 cm on both feet; the new run's hip-height range is 14.6 cm. These are
  offline measurements, not rendered foot-travel timings. A separate
  scratch-save run with the actual player rig checked starts, stops,
  backwards walk, lateral turns and running across the hangar floor. Follow-up
  footage checked stops, pause/resume, bald death and respawn; the culled-pose
  handoff is tested headlessly.
  The older trench-coat stalker
  (`models/stalker/uhd/stalker_rigged.glb`, T-pose bind with `--coat` bones that
  `swing_coat` drives) is no longer loaded; it and the soldier's unrigged sources
  are in the asset archive (see Asset tiers). Edit motion in the script and regenerate
  rather than hand-editing the GLB. Preview clips with
  `~/Projects/agentic/agentic-tooling/media/glb-preview`; check what a rebuild moved
  with `media/glb-diff` there (`--ignore NORMAL,TANGENT,indices`: Blender's glTF round
  trip reorders a few tiny triangles from run to run, while skeleton, weights,
  positions and clips rebuild identically). Every looping clip uses whole cycles
  of its length, so no bone jumps as it wraps.
  **Death poses** (`src/player/animation/{dying,death_rig}.rs`): a body with a
  `Dying { motion, t0, at, yaw }` plays a short procedural `DeathMotion` over the
  pose it died in, with no death clips and no ragdoll. `pose(motion, t)` is pure: the
  model root's offset, turn and scale, and a turn per `BoneRole` (hips, spine, chest,
  head, upper arm and forearm, thigh, shin and foot each side), all in the model's
  axes (+Z forward, +X left), so one curve reads the same on every rig. The motions
  (and how long until they hold still): Bald, pressed to 0.04 high and 1.5 wide
  (0.05 s); Grinder, lifted 1.5 m, the chest wrung 540° against the hips by 2 s,
  dropped (2.4 s); Ghost, thrown 5 m up and 1.5 m on, 2¼ tumbling turns, face down
  (2.0 s); Lightning, thrown 2 m back onto its back (0.6 s); Heat, a stagger, the
  knees, face down (2.4 s); Shimmer, drawn out 3× along the heading (1.5 s); Jelly,
  sunk 1.2 m with soft legs (2.5 s); Slump, heart failure's buckle and fold (1.2 s).
  A body already lying is not toppled again. Each mortal model carries a
  `gt_anim::OverlayRig` made by `death_rig(Rig)`: `Rig::Stalker` names the bones as `tools/rig_stalker.py` does
  (Red, and the scientist and factory worker that Kirill and Tender wear),
  `Rig::Humanoid` as its `HUMANOID_BONES` (Arthur's construction worker; its chest
  role is `Chest`, under `UpperChest`). The roles are tagged when the scene is ready;
  `DeathPoseSystems` runs in `PostUpdate` after the clips and the bodies' own pitch
  (`pose_arthur` is ordered before it): `write_dying_poses` puts the curve on the body
  as a `gt_anim::RolePose`, and the crate's overlay holds the pose each bone died in,
  lays the pose over it, and gives it back when `Dying` is removed, scale included. `Dying` is timed on the
  `DeathClock`, which runs in the Zone but stops under the pause menu (game time
  runs on there). **Starting and ending a death** (`src/player/death.rs`):
  `start_dying` puts `Dying` on the body whose `Mortal` a `Died` names, with the
  motion `motion(cause)` picks (bald, grinder, ghost, lightning, heat, shimmer and
  jelly their own; a stopped heart, a mutant, a gun or anything else `Slump`), its
  yaw the body's facing; `freeze_dying_clips` pauses the body's clips while it dies
  (`thaw_dying_clips` resumes them). Each motion has a *beat*, when the death splash
  may start to drain (`DeathMotion::beat`): bald 0.15 s, grinder 2.4, ghost 1.8,
  lightning 0.6, heat 1.6, shimmer 1.0, jelly 2.0, slump 0.5. At the beat
  `report_deaths` writes one `DeathOutcome { who, cause, at, anomaly_index,
  position, yaw, pose }` (`position` is where the hips come to rest, lowered with the
  body's squash, so a bald's remains lie flat, `pose` the
  `DeathMotion`), the remains' handoff (`zone::remains::record_deaths`, see
  **Saves**); `recover_the_dead` clears `Dying` and
  `Maimed` on a `Respawn` (a load sends one too), dropping an outcome still held:
  the splash outlasts every beat, so only a death the respawn undoes is.
- **Native local avatar collision bridge (A8):**
  `src/player/ragdoll/{collision,tests}.rs` mirrors the world surrounding the
  controlled stalker, with no physical body assigned to that stalker.
  `Terrain::collision_ground_mesh` supplies 16 m patches of the actual 2 m
  rendered grid (8 cells), including its edge triangles. The player's warm
  patch is nine tiles. A physical segment tagged `RagdollCollisionRegion`
  adds its own `StreamAnchor`, a 60 m/s speed cap, a separate collision layer,
  and coverage of its predicted quarter-second sweep plus a 2.5 m solid
  margin. The existing 128 m scenery-tile neighborhoods keep nearby source
  collision loaded even when the camera is elsewhere. Removing the marker
  removes the segment's stream anchor. The bridge mirrors only reachable
  upright game pillars; a cached extent of each immutable source slice
  rejects distant sources before posing its pillars. Mirrors follow source
  entity and pillar index; removing a `Collider` (crush, tree fall, carried
  props) or despawning its source removes the mirror. Cars, carrier, galosh,
  patrol, traffic, rescue helicopter and pedestrians have kinematic proxies;
  ordinary gameplay continues to own their transforms.
  Native Avian uses 120 Hz and six substeps; its main schedule sets, including
  full-scene transform propagation, stay asleep with no tagged physical
  segments. The simulation clock is paused with no tagged rigid bodies and
  outside Running. Warm mirrors follow propagated stock
  transforms in PostUpdate; during physics the mirror updates before Prepare
  in FixedPostUpdate. Environment colliders cannot collide with one another.
  Kinematic velocity follows observed stock displacement, is retained through
  repeated ticks of the same stock sample and starts one fixed step behind
  the authoritative pose so it does not drift. A jump of more than 8 m
  drops stale velocity. A9 and A10 use the same bridge during playable
  knockdowns. `--trace-avatar-proxies` outputs live counts and
  source-update totals once per second; the web build uses its existing
  collision queries only.
- **Playable avatar physical recovery (A9, native):**
  `src/player/ragdoll/{recovery,rig,placement}.rs` shares with the lab
  `gt_ragdoll`'s humanoid (`rig.rs` resolves it with the default rules): 12
  articulated bodies, 11 anatomically limited joints and authored face-up/down
  rise key poses. The normal player begins controlled. A world-space
  `Knockdown` message targets the player at a contact point with a requested
  delta velocity; the rig applies the bounded point impulse and inherits
  accepted root displacement, vertical velocity and yaw velocity. Capture
  the current skin after the gait clip, effort, feet and pickup overlays,
  before transform propagation; stop active clip evaluation, cancel the route
  and pending actions, and mark the root's pose as exclusive. During
  KnockedDown and Settling, interpolate solved world poses back onto the
  existing skeleton parent-first. The stable, yaw-only gameplay root follows
  the displaced pelvis so the camera does not tumble. Require 0.6 s of
  upward world contact with no more than 3.5 cm core or 5.5 cm limb proxy
  displacement (including rotation), resetting the window above 0.50 m/s or
  4 rad/s instantaneous segment speed. Stand at the current supported pelvis
  location if a 0.85 m radius/1.85 m high reserve fits; retain physical rest
  if blocked. Rebase the player while reconstructing the final simulated
  skin, remove all articulated bodies and joints, then rise face-down over
  1.60 s or face-up over 1.85 s. Query live nearby source colliders once per
  update and check the recovered pose's support and solid samples at up to
  120 Hz; reject floor overlap greater than 5 cm or obstructed volume.
  Re-enter physics from the last clear pose if the rise becomes blocked.
  Resume the evaluated idle clip and the stock controller at the settled
  location after the rise. Pause holds the physics and recovery clocks.
  Automatic impacts use the A10 adapter below. Staged
  impacts are enabled with `--stage-knockdown`, after the initial evaluated
  idle sample. F1, F2, F3 stage front, rear and oblique impulses; F6 stages
  a real, visible overhead collider after the body settles and its current
  envelope is clear; F8 removes it. The normal web build never installs
  native ragdoll simulation.
- **Playable-world impacts and lifecycle (A10, native):**
  `player/ragdoll/impact.rs` samples the ordinary player and the posed ground
  vehicle hulls (armored car, patrol, civilian traffic, Institute carrier)
  before and after each render's movement. A relative horizontal swept
  cylinder contact must overlap the avatar's actual posture height, close
  at 3 m/s or faster, and have at least 0.8 m/s of approaching hull motion.
  An accepted event carries a bounded point impulse (0.35 of relative speed,
  capped at 4 m/s delta velocity). The earliest contact per render wins and
  a source stays latched until the player clears its hull by 15 cm. Stationary
  hulls, grazing/separating contacts, warps, boarded/slung avatars and ongoing
  physical poses never retrigger. Grounded transitions from a falling pose
  use the pre-contact vertical speed and actual accepted drop; 6.5 m/s
  downward speed triggers physical recovery, ordinary hops and step-downs
  continue animation-led. The adapter runs once per render interval, not
  once per fixed tick. A confirmed physical hit resets the involved autonomous
  mover's speed and holds it near the downed avatar, preventing continuing
  push from its existing braking distance. Ordinary yielding resumes when
  the body clears the source or regains ordinary pose. Player-controlled and
  parked vehicles are untouched. If the confirmed stopped hull alone blocks
  the resting avatar's supported standing envelope, `ragdoll/clearance.rs`
  allows the autonomous mover to retreat along its existing lane. The total
  route travel is capped at 1.25 m and speed at 0.65 m/s, in steps no larger
  than 5 cm. Each preview must increase clearance toward the resting pelvis
  and sweep its actual hull cylinders clear of posed solids, other traffic
  and pedestrians. Existing prone-body contacts may only separate. An
  unsafe step leaves the route and hull pose unchanged. A real ceiling or
  additional blocking solid still prevents the rise. The avatar is never
  moved by this clearance maneuver.
  Physical ownership blocks boarding, Chapter 1's manual full-empty lift,
  and new rescue input. A blocked lift consumes neither F nor a story
  message; a new F after recovery uses the ordinary lift rule. Native simulation
  remains active with unseen animation graphs suspended; pause freezes its
  clock. Load's Respawn event clears all transient bodies before fixed
  physics can resume (and before the PostUpdate fallback if no ticks occur).
  Fatal events retain the displayed silhouette for the authored death
  owner, which removes transient bodies and takes precedence.
  Save writes the usual position field using a nearby supported clear
  standing point (search radii 0.5, 1, 2, 3 and 4 m around the displaced
  root, with the hangar as the last resort), never a physical pose or joint.
  Moving/boardable hulls, unclimbable objects and crushable light props
  cannot support this persisted position; they still obstruct standing.
  For an opt-in scratch-save check, `--stage-natural-impact` enables F9
  (ordinary traffic sedan starts in motion and runs through the normal
  yielding/braking mover), F10 (4 m airborne start, normal freefall and
  landing), F11 (clean up staged sedan after ordinary control returns), with actual `Avatar A10:` contact and
  landing log lines.
- **Integrated native avatar acceptance (A11):** A11 retains measured
  input/surface/load, action and physical recovery evidence (commands,
  exact binaries, traces, regression checks and release recordings) in
  `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-05-avatar-A11-factory/`.
  The real load provider is ordinary inventory (four small and one large
  slots, including mixed collections); the native carry-load override is
  a measurement aid, not additional inventory. Chapter 1 full-empty lift
  now obeys the same exclusive physical pose restriction as boarding.
  An actual extended prone traverse crossed the Perimeter crawl hole.
  The matched playtest-profile replay before A8 and after A10 on the same
  RTX 2060 shows warmed idle aggregate process CPU p50/p95/p99
  66.400/76.427/98.537 → 71.851/83.686/93.196 ms; mixed motion
  68.619/77.104/87.889 → 74.663/87.274/98.011 ms. CPU here sums game
  threads, sampled near individual frame flushes, not wall/frame time.
  Other intervening world and inventory changes prevent assigning that
  difference solely to the native physics. Similar GPU medians and
  achieved frame-trace means near 27–29 FPS are separate measurements.
  The shipping release replay uses a different optimization profile;
  it is contextual rather than a matched causal baseline. Actual
  rendering at 60 or 120 FPS remains unverified; simulated Update timings
  at 30/60/120 Hz are separate from captured-video cadence and visible
  HUD response.
  The dry-ground controller measurements match A1: first accepted Update
  at 30/60/120 Hz yields 4.500/2.500/1.250 m/s, reaches 90% of target
  in 33.3 ms at each rate, stops and reverses in 33.3/16.7/8.3 ms,
  and coasts zero. Before A1, the corresponding stop times were
  266.7/250.0/250.0 ms with 0.181/0.213/0.230 m coast.
  Actual warmed shipping scene input produced first visible HUD change
  in 110.5–121.6 and 123.5–135.8 ms, with S reversal in 112.3–124.0 ms
  at an observed 25.64 FPS; these bounds include display/capture delay
  and are not direct input-to-photon or internal controller latency.
  In the earlier 3 m/s roll baseline, six matched real-ground runs retained sound, motion,
  jump height and roll travel. Firm roll travel at empty/half/full was
  2.400/1.620/0.840 m; bog roll 1.200/0.810/0.420 m. Firm jump height
  was 0.664/0.350/0.137 m and bog 0.167/0.087/0.029 m. Bog did not
  accept running. Real four-small-item and Full Empty load runs also
  rolled 0.840 m, then dropping one small gave 1.230 m and dropping
  the large item 2.400 m. No load override in either real inventory run.
  The staged front, rear and oblique impacts, blocked ceiling and natural
  autonomous traffic/hard landing all demonstrate physical authority
  and return to ordinary accepted movement. Real roll into an active bald
  retained the authored death and remains path, with ordinary respawn.
  The tighter train roof held crouch after Alt release and blocked jump;
  a back roll stopped at a wall and relinquished its action. The strict
  release gate passed 1,355 tests with zero failures and 23 ignored.
  Stock release scenes exercised car/galosh boarding, driving, dismount,
  rescue, both chapters, and guard/turret presentation. The gun footage
  showed ordinary scanning (no hit observed); exact headless systems
  cover gun targeting and other anomaly branches. The full release matrix
  and limitations are indexed in the retained report.
- **Experimental ragdoll laboratory (A12, isolated app):**
  `src/player/ragdoll_experiment/{mod,scene,ground,impact,timing}.rs`; the rig
  and anatomical limits are `gt_ragdoll`'s, bound in `src/player/ragdoll/rig.rs`,
  and standing placement is shared from `src/player/ragdoll/`.
  The separate native app is enabled only by both Cargo's non-default
  `experimental-ragdoll` feature and `--experimental-ragdoll`; native stock
  builds use Avian for A8 collision and A9/A10 recovery, and flagged runs never install the
  stock save, gameplay, or death paths. The lab reuses the stock GLB,
  resolving Idle, Walk, Run and Jump by name; A4 added stock clips and
  shortened Jump without connecting the lab to the ordinary controller. The isolated actor walks at 2.0 m/s, runs at
  4.2 m/s and hops normally; gait phase follows accepted travel. A deterministic
  8 m/s armored-car fixture reuses the game's model, posed pillars and tire fit.
  The sweep uses previous/current relative motion and accepted closing velocity;
  the same relative sweep predicts a 0.28 s animation-led brace cue for
  an imminent hard contact, without consuming input. Crossing at 3 m/s or
  more relinquishes pose control before physical contact,
  and the kinematic car supplies the actual impulse, then retreats after a
  short carry. Lesser/glancing touches
  and the near-miss fixture remain controlled; hard landings preserve incoming
  vertical velocity instead of applying a second shove. Avian 0.8 uses 120 Hz,
  six substeps, 12 body proxies and 11 bounded joints derived from the real rig.
  Locally mirrored terrain detail triangles and source-indexed upright pillars
  remain around the actor and swept dynamic parts (2.5 m solid padding), not a
  second full-world simulation; environment collision layers exclude other
  environment shapes.
  The experimental preview colors follow `Terrain::footing_at`; the mud color
  is illustrative, not the production terrain shader or a new mire physics law.
  The F7 fixture selects the shallow (at most 0.20 m water) baked mire sample
  with rendered grade nearest 0.30 among grades 0.05–0.65; F7 drops the actor
  5 m there and R returns to the firm-ground origin. F6 stages a real low ceiling
  only after a hard landing settles and the resting body envelope is clear.
  F8 is a fatal-reset fixture, with no stock
  death or save involvement. The feet/root remain animation-led until a real
  handoff; physics writes the interpolated pose parent-first and teardown removes
  its bodies/joints. Settling accumulates 0.6 s below 0.15 m/s and 0.8 rad/s;
  brief mild corrections decrement the clock, significant motion resets it. A
  safe supported location and full standing reserve are checked before a
  distinct face-up/down recovery. Each proposed key pose is checked against
  terrain support and a conservative envelope of nearby pillars; an obstruction
  or unsupported rise returns control to physics, rather than standing through it.
  Esc stops the experiment's clocks and pose progress. No persistence; its
  lab scene and automatic crossing/landing fixtures remain separate from the stock avatar. The verified
  A12 experiment is documented with exact binary, replay commands, footage,
  headless tests and stock comparison in
  `~/Projects/agentic/superpowers-docs/roadside-picnic-overwatch/reviews/2026-12-04-avatar-A12/report.md`.
  The final fixture run completes five clear recoveries, keeps the obstructed
  body down, and exits with no physical proxies. The deliberately small
  authored get-ups and skin/car proxy overlap are not production IK/collision
  fidelity; the muddy hard drop has a transient 5.4 cm max joint gap and
  6.6 cm estimated support-point overlap (not exact manifold depth). Ordinary
  raw angular peaks exceed 30 rad/s with no hidden speed cap. The final
  rendered CPU measurements compare two separate scene workloads, not the
  cost of injecting ragdolls into the stock Zone.

- **Sky & lighting** (`src/world/sky.rs`, `gt_atmos`) use Bevy's physical `Atmosphere` with
  a `SunDisk` lit at `lux::RAW_SUNLIGHT` and a moon at the sky's `moon_lux` (1,800); the camera runs HDR at
  `Exposure { ev100: 13.0 }` by day, eased toward 9.0 at night by `gt_atmos::light_the_sky`. Tune light
  and emissive values in physical units for the daytime exposure, and steer the look with the
  clock, the sky's `density` (`HAZE`) and the weather rather than adding ambient light.
- **Precompiled textures**: every GLB the game loads embeds GPU block-compressed
  KTX2 textures with full mip chains (sRGB BC7 color, BC5 normals, linear BC7
  data maps), loaded through Bevy's `ktx2` + `zstd_rust` features. Finish every
  new or re-exported runtime GLB with
  `python3 tools/compress_glb_textures.py <glb>...` (needs `cargo install ctt-cli`).
  GLBs that share one texture (the emergency vehicles' atlas) instead write it
  once beside them with `--external-images <dir>` and refer to it by URI; give
  its path a constant in `assets/mod.rs` and preload it with the settings the
  glTF loader would use (`load_vehicle_atlas`). Run it last: Blender and glTF Transform cannot decode or edit the converted
  textures' pixels, so re-run earlier pipeline steps from the git/source GLB
  (the tangent bake below is the one step allowed after compression). Runtime CPU mipmaps
  (`terrain_material::mipmap_filtered_textures`) only cover procedural images
  and the small tiling terrain PNGs. Normal-mapped runtime GLBs also carry baked
  MikkTSpace tangents, so Bevy does not generate them at load (5–6 s for a
  1M-vertex scan): after a re-export, bake them with
  `python3 ~/Projects/agentic/agentic-tooling/media/glb-bake-tangents/glb_bake_tangents.py <glb>...`
  (it works on the compressed file and keeps its KTX2 images byte-identical).
  The standalone maps that are not in a GLB (the four asphalt maps,
  `assets/textures/terrain/asphalt_*.ktx2`, from `tools/prepare_asphalt_textures.py`,
  and the wall's depth map, `assets/textures/cordon/wall_depth.ktx2`, from
  `tools/bake_cordon_wall.py`) are encoded with the same `ctt` presets: sRGB BC7 for
  the colour, linear BC7 for the data maps and BC4 for the one-channel wall depth
  (`ctt_arguments("depth")`), full mip chains; their PNG sources stay in the
  assets workspace.
- **RAM and GPU** (`src/assets/mod.rs`: `ram_fill`, `uhd`, `UhdFiles`; the `ram://` fill is `gt_stream`'s `RamFillPlugin`; `src/assets/gpu_scans.rs`,
  `gpu_scans/{streaming,vram,tier}.rs`, `src/launch.rs`, `src/render/mod.rs`;
  the scan books, loads, paced upload, residency, live VRAM reading and
  out-of-memory recovery are `gt_stream`'s, `GpuScans` being its
  `StreamedModels`, on its default `StreamRules`, which are the numbers below):
  at start (`PreStartup`, native only) the GPU check (`gt_gpu::GpuCheckPlugin`
  with the game's texts, `render::gpu_check`) logs one `GPU: using <adapter>
  (<type>); the machine's display devices: ...` line, the adapter wgpu chose
  next to the display-class PCI devices in `/sys/bus/pci/devices` (independent
  of any driver, so an NVIDIA card whose Vulkan driver is broken still shows).
  The rule: a CPU rasterizer (llvmpipe) bails; a non-discrete adapter bails
  while the machine has an NVIDIA device (vendor `0x10de`) that is not the
  adapter (the message names both GPUs and says to try `nvidia-smi`; a "version
  mismatch" means reboot after a driver update); a non-discrete adapter alone
  runs with a logged warning (Modest tier); a discrete adapter runs. A bail
  prints the message to stderr and the log, shows it on Linux with `zenity`, `kdialog`
  or `notify-send` (best effort; the first that starts is left running) and
  quits after that first update with an error code, before the Zone is built.
  `--allow-slow-gpu` or `ROADSIDE_ALLOW_SLOW_GPU=1` turns the bail into a
  warning. There is no FPS backstop or benchmark, and no check on macOS or the
  web build (the check follows the cfg of the direct `wgpu` dependency).
  Behind the splash the `ram://` asset source reads every streamed UHD scan
  (the 46 in `world::uhd_files`: the three trees, the plants, the sites
  nearest the hangar first, then the showcase's six artifact scans; on
  Exceptional and Ultra GPUs the Golden Sphere's scan last)
  into RAM, four files at a time, while 4 GiB of
  RAM stay free (`RamFillPlugin::headroom_bytes`, 4 GiB: the game grows up to 3.2 GiB after the fill). A file that does not fit stays on disk and
  loads from `assets/` through the same source; the splash waits for the fill.
  Every streamed UHD scan loads through `assets::uhd(path)` (`ram://`
  natively, `assets/` on the web) and only through `GpuScans`, never straight
  from the `AssetServer`; the always-shown UHD models (the stalker,
  `STALKER_MODEL`, and the checkpoints, `SITE_CHECKPOINT`) are preloaded from
  `assets/` instead. Callers `want` a scan each frame from `UPLOAD_LEAD` (40 m)
  short of where it shows, passing how far the anchor is from where it would
  show (0 or less: it shows now), the three tree scans are `pin`ned, and
  `scene()` returns the scan only once it is resident; a caller despawns its
  instance when the scan leaves, since the VRAM is freed only once nothing
  holds the scene. `GpuScans::plan` loads pinned scans first, then the
  nearest wants, then prefills spare room while
  `StreamRules::headroom_gb` (0.5) stays free: first the scans the stream anchor
  is nearest to within `StreamRules::prefill_lead` (500 m; the sites report how far they
  are, `GpuScans::near`), nearest first, then the rest in fill order. A
  prefilled scan never makes another leave and, until it shows, is the first
  to leave itself, so spare VRAM is a cache of the scans the player is
  heading for (tests `scans_near_the_anchor_prefill_before_the_fill_order_nearest_first`,
  `under_a_shrinking_budget_a_near_prefill_leaves_before_a_scan_that_showed`); behind the entry curtain, while the
  world's own uploads still land, every admission leaves that headroom.
  Scans load held back in the main world (`RenderAssetUsages::MAIN_WORLD`)
  and are measured in the frame their load finishes. Bevy's mesh allocator
  writes every mesh extracted in a frame at once (`RenderAssetBytesPerFrame`
  paces images only), so `release_parts` (`gt_stream`'s `plugin/upload.rs`) hands a
  scan's meshes and images to the render world in order, up to
  `StreamRules::upload_bytes_per_frame` (12 MB) a frame and at least one part; each turns
  `RENDER_WORLD` only and leaves the main world as it is extracted. An evicted
  scan's unsent parts leave the queue. The render world reports over
  `gt_stream`'s `ModelResidency` once every mesh and image of a scan is on the GPU. A part
  cannot be split at runtime, so no scan primitive is over 8 MB: the eight
  scans that were one 65-72 MB primitive (dry grass, glowweed, hogweed, shrub,
  thornbush, the three trees) are split into nine by
  `python3 tools/split_scan_meshes.py <glb>...` (`--limit` MB, default 8; it
  keeps the triangles, their order and the material, and runs on compressed
  GLBs, so after `compress_glb_textures.py`). Run it on any new scan with a
  larger primitive. Measured 2026-11-30 (playtest build, RTX 2060 on Xvfb,
  the same hangar-yard walk): the frame before a landing went from up to
  1225 ms (mean 285) to at most 79 ms (mean 48), and the worst frame after
  entering from 1225 ms to 88 ms, none over 100 ms (11 before). The
  budget follows the driver's live reading (`VK_EXT_memory_budget`, each
  second, `gpu_scans/vram.rs`): the game's driver budget, capped by `--vram`,
  less `StreamRules::margin_gb` (0.5) and the most the rest of the game (all but the
  scans) has used this run. A dropped scan's bytes count as scan memory, not
  the rest of the game, until a reading shows them freed or reused (wgpu
  keeps freed memory in blocks until they empty; `main.rs` asks for 32-128 MiB
  blocks, `MemoryHints::Manual`, as the default 256 MiB ones left ~1.2 GB
  of the 6 GB card reserved but unused, which is what ran it out of memory;
  the smaller `MemoryUsage` blocks, 8-64 MiB with 4-32 MiB host staging
  blocks, saved ~0.1 GB more but made 5 of 8 runs crawl at ~620 ms a frame
  with the GPU idle, the paced uploads churning the staging blocks);
  after `StreamRules::free_wait_seconds` (30) they
  stop holding room for new scans, but a wanted scan that finds no other room
  may still load into them, one at a time within the live budget: the reading
  after it lands frees them if it reused them, or else no scan tries again
  for 30 s (its overrun is one scan, inside the margin). A scan stays two minutes after it last
  showed (`StreamRules::keep_seconds`); a wanted scan short of room drops scans not shown
  for that long: those nobody wants, least recently shown first, then those
  wanted further from showing than it, furthest first (never one showing
  now, nor a pin). When the resident scans outgrow a shrunken budget the
  least recently shown unwanted one leaves, unpinned before pinned
  (`UHD scan … left the GPU` in the log). Where the driver cannot report
  VRAM, the budget is `--vram` (6 GB without it) less `DESKTOP_GB` (0.6),
  `GAME_VRAM_GB` and the margin. If the GPU runs out of memory anyway (a
  spike between two readings), the game does not quit as Bevy would
  (`gt_stream::recover_from_out_of_memory`, the `RenderErrorHandler`): it drops every scan on
  or bound for the GPU, gives up `StreamRules::oom_squeeze_gb` (0.5) more of the scan
  budget for the rest of the run, drops the render world's per-frame textures
  (`TextureCache`, where the failed shadow map would otherwise be reused) and
  renders on; the scans come back as the smaller budget allows (`The GPU ran
  out of memory` in the log). A validation error within 2 s of one is its
  echo and recovers too. Any other render error, or a fourth recovery within a
  minute, quits as before, so a lasting error cannot make the screen flash. A
  full device recovery is not an option: the terrain, roads and scenery
  meshes are render-only and could not be uploaded again. The respawn after
  the stalker's death is the one planned spike: the base's own uploads land
  on a card the Zone's scans had filled to the budget (a car death in bald 0
  on the 2060 logged `Out of Memory` and 14 validation errors, recovered by
  the above; Bevy's shared shadow array growing a layer when the hangar's
  spot lights enter view is the inferred failing allocation, not a measured
  cause). During the splash the wanted set also moves and prefill admitted
  about 500 MB of plant scans. So any `Died` starts `GpuScans::relocating`
  (`gpu_scans/streaming.rs` `note_respawn_coming`, in Last before admissions):
  scans leave `StreamRules::headroom_gb` free and `plan` drops the least recently
  shown unwanted scans down to it (one per frame). The death holds admissions
  until the respawn or load is applied in Running, then for
  `StreamRules::settle_seconds` (3 real seconds). A load or respawn without a death
  starts just the settle. Another death starts the death hold again.
  `StreamRules::orphaned_relocation_seconds` (10 real minutes) is a bug safety net: if a death
  is never followed by an applied respawn or load and the death splash is not
  up, it releases the hold and logs a warning once. It ages by the length of
  each frame, capped at one second (`ORPHAN_FRAME_CAP_SECONDS`), so a stall
  of any length counts for at most one second, and every frame the splash (`InGamePhase::Dead`) is
  up restarts it (`GpuScans::still_relocating`), so a genuine mourning never does. The splash counts virtual time, which clamps long
  frames. The death itself raised the driver's usage by 130-570 MB in
  the walks (`vram_mb`), and evicted scans' bytes can stay in the usage for
  seconds (a night walk's stayed 4 s), so scans keep leaving during the hold
  until the last reading shows `StreamRules::relocation_free_gb` (0.6 GiB) free of the
  driver's budget (`GpuScans::relocation_room`); a shortage with no unwanted
  resident to evict is logged. The death splash (`ui/death.rs` `mourn`)
  holds the wake-up or retry for up to `RESPAWN_WAIT_SECONDS` (5 virtual
  seconds) until it does, without waiting if no reading exists
  ("Respawn waits for free GPU memory" / "Respawn goes on" in the
  log). Measured on the 6 GB RTX 2060 (with five tree species): peak RSS
  9.3–11.7 GiB, the fill 3.3 GB in 10–14 s warm or cold, 1.4–2.1 GB of scans
  on the GPU. All 42 scans of then would take about 4.4 GiB on the GPU, so every one
  would stay from a driver budget of about 7.4 GiB (a 10 GB card); that is an
  estimate (14 of the 24 site scans measured, the rest taken at ~107 MiB,
  plus 2.4 GiB for the rest of the game and the 0.5 GiB margin), not run on
  a larger card.
  Known limit: a stale driver reading can persist indefinitely, causing extra eviction or waiting, or premature waking.
  *GPU tier* (`GpuTier`, `gpu_scans/tier.rs`): effects that scale with the GPU
  read one level, `Modest`, `Strong`, `Exceptional` or `Ultra`, decided once at `PreStartup`
  (`settle_gpu_tier`, before the Zone spawns them) and fixed for the session.
  It is the starting point for the *GPU governor* below, which moves the
  shadows with the measured GPU time. It follows the card's size as the driver reports it (the largest device-local
  Vulkan heap, in the same reading as the budget), not the live budget, which
  falls whenever another program holds VRAM and would take a 6 GB card for a
  4 GB one. Under 4.75 GiB is Modest (4 GB cards), 4.75 GiB and up Strong (a
  5 GB card as the driver reports it, 6 GB, and so on; drivers report a little
  under the size sold) and 15 GiB and up Exceptional (16 GB cards), or 5.75 GiB
  and up with hardware ray tracing (15 GiB and up with ray queries is Ultra; without them remains Exceptional). The adapter's ray queries mark cards such as the 6 GB RTX 2060 or
  RX 6000 or newer; a 6 GB GTX 1660 stays Strong. The 2060 holds 42 FPS at
  the Golden Sphere on Exceptional (Strong: 38). Ray queries are only a
  heuristic for that class: slower cards report them too (an RTX 3050 6 GB, an
  RX 6500 XT, an Arc A380), so when they decide the tier the log says so and
  names `--gpu-tier strong`. `--vram`
  caps the size judged (`--vram 4` on a 16 GB card gives Modest; `--vram 6`
  on a 16 GB RTX card gives Exceptional). Where the
  driver reports no heap (the web, macOS), the fallback is judged from `--vram`,
  or 6 GB without it: Strong. An integrated GPU (or a CPU renderer, as wgpu's
  adapter reports it) is Modest whatever it reports, since its "device-local"
  heap is the system's RAM (15+ GiB on a 32 GB laptop). `--gpu-tier modest|strong|exceptional|ultra` forces the
  tier whatever the card, for testing (a missing or unknown value is warned
  about and ignored). The log says `GPU: effects at the Strong tier` at startup
  and `GPU: a N GB card, effects at the Strong tier` with the first reading.
  Ultra logs `Ultra` instead. A forced Ultra with `--vram 12` is accepted even
  on a 6 GB card, but the live scan budget still obeys the smaller driver budget.

  | Tier | Reported GiB / ray queries | Initial shadows | Explicit 8x samplers |
  |---|---|---|---|
  | Modest | <4.75, or integrated | Balanced | 8x |
  | Strong | >=4.75, below Exceptional | Balanced | 8x |
  | Exceptional | >=15 without ray queries, or >=5.75 with them below Ultra | High | 8x |
  | Ultra | >=15 with ray queries, discrete | Extended | 16x |

  The Sphere's grid, reflection faces and UHD range, vapour pillar cap and
  tells materials are identical on Exceptional and Ultra. The scan budget
  path is unchanged. No new models, colours, effects, AA, SSAO or terrain
  material. Tests: `the_tier_follows_the_cards_size_capped_by_vram`,
  `a_six_gb_rtx_card_runs_exceptional_effects`,
  `the_tier_is_decided_once`,
  `without_a_reading_the_fallback_settles_and_a_forced_tier_wins`,
  `an_integrated_gpu_stays_modest_unless_forced` (`tier.rs`), `a_gpu_tier_can_be_forced` (`launch.rs`).
  Ultra only sharpens: the default glTF sampler is set to 16x anisotropy,
  and the vehicle and repeating-texture samplers go from 8x to 16x.
  Tier settlement, glTF sampler configuration and retained explicit preloads
  run in that order in PreStartup, before any Startup asset loads. Lower tiers
  retain their original settings; the 4x poster and scenery samplers are unchanged.
  *Frame trace* (`src/frame_trace.rs` fills the columns, the template crate
  `gt_playtest` writes the file; native only): `--trace-frames <FILE>`
  writes one CSV row per in-game frame, flushed at once so a killed run keeps
  it, with no header:
  `frame_index,elapsed_s,camera_height_y,admitted,evicted,landed,gpu_ms,vram_mb,shadows,opaque_ms`.
  `elapsed_s` is `Time<Real>`. `admitted`, `evicted` and `landed` list scan paths (`;`-joined) from
  the `ScanTraffic` message: `admitted` started loading this frame, `evicted`
  left the GPU, `landed` showed up on it, so the time gap before a `landed`
  row is the frame that uploaded the scan's last parts (the upload is spread
  over the frames since it was measured). `gpu_ms` is the GPU time of the
  newest frame Bevy's timestamp queries reported (a few frames behind; empty
  in frames where none arrived), `vram_mb` the game's VRAM use at the
  driver's last reading, `shadows` the governor's level (0 Low to 5 Precision),
  `opaque_ms` the same frame's `render/main_opaque_pass_3d` span (every view
  that ran it, summed; empty like `gpu_ms`): the ground and the hangar are
  drawn there, which `gpu_ms` hides among shadows and fog. TraceLab
  (`~/Projects/Hobby/julia-projects`, `--frames`) reads the first five
  columns. On the RTX 2060 by the hangar a landing was a 115-200 ms gap at
  full clocks and 1.1-2.4 s while the driver held the GPU at P3/P5, before
  uploads were paced; it is now at most about 80 ms. Tests:
  `a_row_lists_each_kind_of_scan_traffic_in_its_column`,
  `a_quiet_frame_leaves_the_scan_columns_empty`,
  `the_camera_cell_reads_nan_without_a_camera`,
  `opaque_ms_is_the_newest_frames_opaque_pass_once` (`frame_trace.rs`); the file
  and the flag are tested in `gt_playtest`.
  *Surface detail* (`src/render/surfaces.rs`, `SurfaceDetail`): how the terrain
  and the hangar shell are drawn. Modest cards and the graphics preset Low get
  `Classic`, every other card `Procedural`; `--surfaces
  classic|procedural|unfiltered` overrides both (`unfiltered` is procedural
  without the fade by pixel footprint, the shimmer measurement's control).
  Chosen in `PreStartup` after the tier settles, again on each preset change,
  and logged as `Surfaces: <detail> (tier <tier>)`. A third family, the weathered
  paints (below), is swapped onto models in a procedural detail and removed again in
  classic. The detail is part of both
  surface materials' pipeline key (`gt_surface::SurfaceKey`, `#[bind_group_data]` on
  `GroundLayers` and `Cutaway`; `specialize` sets the shader defs
  `SURFACE_PROCEDURAL` and `SURFACE_UNFILTERED`), each built with the detail of
  the day, and `world/surface_sync.rs` sets it again when the resource changes,
  which specializes them again (a hitch, once). `Classic` runs today's shaders
  and maps; `Procedural` replaces the surfaces described under *Surface maps* below
  (the open ground's soil and grass, the mud, the asphalt, the hangar's floor,
  walls and apron, `wet_road`), and adds the wet ground: in the open (not under
  the hangar's shell, not on snow, mud or the marsh) `terrain.wesl`'s
  `wet_ground` darkens the ground by its porosity, glosses it, stands puddles
  in the hollows of level ground (`hollow_at`, 1-2.4 m noise, fuller hollows
  as `puddles` rise) and rings them while it rains (`ripples`). The shader
  library is `gt_surface`'s (`gt_surface::plugin::{noise,filter,layers,wet}`, registered
  by `gt_surface::SurfacePlugin`), imported as `gt_surface::plugin::<module>`; the shaders' own functions
  (`band`, `stripes`, `grating`, `stochastic`, `map_mean`, `patch_hash`) moved
  there. `stochastic` takes its four lattice weights from `lattice_weights`:
  classic's are bilinear, the procedural ones are raised to the fourth power and
  renormalised, so one copy dominates and sparse features (the mud's clods, the
  asphalt's aggregate) do not ghost where copies cross. That changes every
  procedural user of `stochastic`: the asphalt's grain, albedo, normal and
  surface (`old_asphalt`, `grain_depth`) and the rock's three maps (`rock_layer`).
  `stochastic_turned` (procedural mud only) also turns each lattice point's copy
  by its own hashed angle and turns the normal's xy back, so no ridge or rut runs
  the world's way on every bald. `SURFACE_UNFILTERED` makes `shows` always 1: the feature fade by
  pixel footprint off. The crate compiles its own library in every variant (its `tests/library.wesl`);
  `tests/terrain_shader.rs` compiles terrain and cutaway in every variant, serving the
  library from `gt_surface::SHADER_LIBRARY` (`cargo test --release --test terrain_shader
  -- --ignored`), and pins their composed text in `tests/fixtures/surface_shader_trace.csv`. The wet model skips any road (`WetCover.road` is gravel or tar,
  `max(road.r, road.b)`; gravel still drinks, only tar sets the porosity; tar's own rain, ruts and cracks filling, is `wet_road`), and
  heat patches and bolt glass (`dry`, `glass`) like snow, mud and the marsh. It
  returns early when both `surface_weather.x` (wet) and `.y` (puddles) are 0, the
  puddles draining past the ground's drying; the sync writes only in a
  procedural detail, snaps a lane that should be exactly 0 or 1, and writes the
  hangar shell's uniform the same way (its floor and apron read it).
  *Weathered paints* (`src/world/weathering.rs`, `weathering/{shared,cordon,masonry,hull}.rs`,
  `assets/shaders/weathering/{common,cordon,masonry,hull}.wesl`): the third family of
  procedural-detail materials, for models that ship as one atlas on a plain
  `StandardMaterial` (the cordon's box, the site buildings' scans and the abandoned vehicles'
  hulls and the wrecks'; the wrecks' own materials are *Wreck states* below). Nothing is swapped in classic, which keeps its pixels and
  loads none of the new maps. A mesh spawns with its `StandardMaterial`, a
  `Weatherable` tag (`Cordon`, `Masonry(SiteLook)` and `Hull`) and a
  `PlainPaint` (the original handle: `weatherable(family, &paint)`). A family is an
  extension implementing `Weathering` (`FAMILY`, `drawn_at(server, detail)`, the
  detail and water lanes; `draws(tag)` says which tags it owns, by variant, and
  `drawn_for(server, detail, tag)` makes the extension for a mesh whose tag carries
  data: both default to the plain forms). `weather_new_paint` draws a tagged mesh through the
  extended material the frame it appears, and `follow_surface_detail` restores
  every `PlainPaint` mesh when the detail turns classic and swaps them again in a
  procedural one (and a change between `Procedural` and `Unfiltered` reaches the
  made materials). One extended material is made for each source paint
  (`PaintCache`, keyed by the source `AssetId<StandardMaterial>`; it keeps ids, not
  handles, so a scan that streams out takes its material and its textures with it
  while a re-stream with a mesh still standing finds it). The weather's water
  reaches every family's materials as `surface_weather` (`sync_weathering_weather`
  in `surface_sync.rs`, procedural only, like the terrain's). The family's shader
  imports `package::shaders::weathering::common`, which holds what the families
  share: `footprint` (the world position's derivatives, taken first),
  `biplanar_grad` and `biplanar_tilt_grad` (a world-projected set on its two
  dominant planes, none under share 0.02), `modulate` (luminance ratio only, so
  the model's colour stays), `whiteout`, `facing_wet`, `rain_streaks`,
  `foot_grime`, `instance_seed(instance_index)` (the instance's translation,
  hashed, through `get_world_from_local`) and `instance_floor(instance_index, y)` (a
  model-space height as the instance's transform puts it in the world). The rules are the cost rules: take
  derivatives of the world position only, at the top, in uniform control flow; never
  `dpdx` a computed value (the hangar's `wall_surface` does, and so runs every
  layer on every fragment); skip a layer where its weight or fade is 0 and sample
  with `textureSampleGrad`; whole functions per `@if/@else`, and no statement-level `@if`
  but the one block at the end of a fragment that picks the output (`@if(PREPASS_PIPELINE) {
  deferred_output } @else { lighting }`: it declares nothing, so nothing collides; the cordon's,
  masonry's and hull's fragments end with it, as the hangar shell's does). `tests/terrain_shader.rs` compiles the cordon's, the masonry's and the hull's three
  variants each (and the masonry's without the visibility-range dither) and a
  shader that calls every function of `common` (`weathering_common_compiles_*`),
  and its trace is `tests/fixtures/weathering_shader_trace.csv`, recorded at integration (the
  stock fixture is never edited).
  A mesh whose plain paint has not loaded when it appears is left plain and tried again only
  when the detail changes (`weather_new_paint` sees a mesh once; the vehicles', scans' and cordon's
  materials are loaded with them, so it does not happen there); the swaps are `try_` commands, so a
  mesh that despawns in `Update` is not an error.
  *Rain streaks* (`rain_streaks` in `common.wesl`, the cordon's and the sites' rain): 0.12 m wide
  (`STREAK_WIDTH`), twelve times as long (`STREAK_STRETCH`, along the height), only on faces that
  do not look up, octaves faded an octave early. The coordinate across a streak is the world's own
  horizontal coordinate of the vertical plane the face looks at most (`plane_shares` of the
  normal with its height dropped: a face looking along x takes z, one looking along z takes x; a
  narrow band at a corner takes both and averages), one `fbm` per pixel and two in that band, never
  one built from the normal's azimuth (`weathering-fix-4`): that one moved by the position's size
  times the normal's turn, so a turn of 0.002 rad (a scan's noisy normal) moved it by 10.9 streak
  widths at x -657, 14.5 at x 868 and 0.28 at x 17, and a site wall in the Zone stippled in rain. A
  flat panel keeps its look (an axis-aligned face draws the same kind of noise along its own axis, on a
  different lattice; a face at an angle takes the nearer axis, so its streaks run across the
  world's axis, not exactly down its slope). `tests` in `weathering/shared.rs`.
  *The plane blend* (`plane_shares` in `common.wesl`, the share of each world plane a surface takes
  for the maps, `biplanar_fbm` and `vertical_fbm`; `weathering-fix-5`, B1 of the round 1 hull
  review): it is continuous in the normal. The first form picked the weakest axis by a comparison and
  dropped a plane under `PLANE_CUTOFF` (2 %) whole, which stepped the blend at the cutoff (a step of
  0.02 times the planes' difference, about 0.01 in the noise) and, where the two smaller components
  tie, handed the middle plane's whole share to the other (0.025 at 0.65 of the largest component, 0.12
  at 0.8, 0.32 near the cube's diagonal: seam lines on a rounded corner and a stipple on a car yawed 45
  degrees). Now the weakest axis's power is taken off all three (the middle plane's weight is 0 at the
  tie, as in iq's biplanar), the cutoff is taken off every share and the rest renormalised (a plane
  fades out to 0 at the cutoff), and a caller taps a plane whose share is above 0 (taps are still
  skipped). A face on one axis, or within the cutoff of it, takes that plane whole as before (so the
  flat cordon and masonry faces keep their look); the cube's diagonal takes a third each. The
  steepest slope along the tested arcs fell from 270 to 9,000 per radian to under 2 (offline
  numbers, the test mirrors them: `the_plane_blend_has_no_step_at_the_cutoff_or_at_the_tie_of_the_smaller_components`).
  *Columns on a wall* (`vertical_fbm`, `across_the_face`; `weathering-fix-5`, B2): the masonry's dirt
  columns (`dirt_streaks`) and the rain streaks lay `fbm` on the vertical plane the face looks at
  (`vertical_fbm`: z for a face looking along x, x for one looking along z, both in the narrow
  corner band), the cordon's stains and moss, which cut the wall into columns and cannot blend,
  take that coordinate through `across_the_face` (the dominant horizontal axis of the normal; a face
  at 45 degrees stretches its columns by up to 1.4). The along-the-face coordinate they had, built
  from the normal's azimuth, moved by 1.1 to 5.5 columns at the sites' distances (x 853, 868,
  -657) for a turn of 0.002 rad, which the walk-a 4x luma difference showed as zigzag chevrons on
  the Garage's and the brick factory's walls and a stipple on the Institute. No weathering shader
  builds a coordinate from the normal's azimuth (a text pin over all five:
  `no_weathering_shader_builds_a_coordinate_from_the_normals_azimuth`).
  *Hull metal* (`weathering/hull.rs` `HullMetal`, `shaders/weathering/hull.wesl`): the
  abandoned vehicles in a procedural detail. The ten vehicle props
  (`ZoneProp::is_vehicle`: sedan, station wagon, quarry truck, crawler, galosh, boxcar,
  tanker, tank wagon, flatbed, bogie wreck) are tagged `Weatherable::Hull` on both tiers
  by `LookKit::draw` (one extended material per look, shared by its rows and tiers), and
  the yard's four vehicles (`YARD_VEHICLES`, scenes) by `tag_hull_meshes` on their
  `WorldInstanceReady`; classic keeps the plain material. Bindings: 100 `surface_weather`,
  101 `wreck: Vec4` (zero for an abandoned vehicle: look, amount, seed, ground height; the
  wreck states fill it), 102-105 the `painted_steel` set, 106-108 the `rust` set (one
  sampler). The model's colour is the base and the sets only modulate its luminance. Each
  car draws its own rust and tone from `instance_seed` (its translation): `rusty` 0.3 to 1.
  The model's own rust is read from its base colour per pixel (hue between red and
  yellow, saturation and brightness bands, `own_rust`: a texel the fragment has fetched,
  cheaper than a mask map), and rust that the colour does not have grows as noise patches,
  thickest on the lower body and on a rustier car, in the rust set's colour (a departure from
  spec decision 3, below). The patches' and the mud splash's noise is laid on the world's own
  coordinates on the two planes the surface faces (`biplanar_fbm` in `common.wesl`, the maps'
  `plane_shares`, a plane whose share is 0 not tapped), never on an along-the-face coordinate built
  from the normal: that one moved with the normal's azimuth times the position's size, so at the
  Zone's distances (x -657, 862) one low-poly facet or a few pixels of a tyre shifted it by more
  than a patch's 0.8 m, which cut a car into straight-edged chevrons and scattered a stipple
  (the round 1 walk, fixed in `weathering-fix-3`; `rain_streaks`, which the cordon and the sites
  use, had the same coordinate and was fixed in `weathering-fix-4`, see *Rain streaks*).
  *The metal mask* (`metal_paint`, from the model's base colour, `weathering-fix-3`): the vehicle
  models are one atlas under one material, so a hull has no material, node or vertex flag that
  names its glass, tyres or plants; the colour is all there is. A texel is "not metal" where it is
  near black (rubber: brightness from 0.03 to 0.065 in linear, `NOT_RUBBER`), a bright, saturated
  green or yellow-green (a plant: saturation over 0.65 to 0.78 and green over the larger of red and
  blue over 0.05 to 0.12 of the brightness, with the brightness over 0.10 to 0.17: `LEAF_SATURATION`,
  `LEAF_GREEN`, `LEAF_BRIGHT`; the crawler's tufts read 0.8, 0.2 and 0.2, its olive paint under
  0.6 in saturation; the rule catches 99 % of the tufts' texels in the atlas and flags 1 % of
  the rest) or a cool
  grey (glass: blue over the larger of red and green over 0.02 to 0.08 of the brightness, and
  saturation under 0.35 to 0.5, and dark: brightness under 0.20 to 0.30, `GLASSY`,
  `GLASS_SATURATION`, `GLASS_BRIGHT`; paint more saturated than that, such
  as the sedan's own blue-grey, stays metal, and so does pale blue-grey paint). Where it is not metal the grown patches are 0 (so no
  chips: they need rust starting), and a wreck's scorch and jelly are not laid on (they are mixed in
  by the mask, so the jelly's etch no longer turns the tyres silver). The model's own rust is
  not masked: it keys on an orange hue that rubber, plants and glass do not have. Limits: the
  rule is a colour rule, so a dark paint under about 0.05 reads as rubber and takes no grown rust
  (56 % of the sedan's surface and 65 % of the crawler's: mostly underbody, interior and black rust),
  and a dark or mid blue-grey paint reads as glass, because the vehicle atlases hold a base colour
  only (no ARM map, one material, one mesh), and the sedan's windows (median sRGB 79, 85, 90) and
  the galosh's deck (86, 89, 96) are the same colour; a neutral grey and any warm or green paint is
  metal. The numbers are tested against sample colours of the sedan's and crawler's atlases
  (`rubber_plants_and_glass_are_not_metal_and_every_paint_is`). *Measured on the atlases*
  (`weathering-fix-5`, the shader's rules ported to Python over mesh-area-weighted samples of the
  workspace GLBs; the game's KTX2 atlases are these ones compressed): share of the surface read as
  rubber / plant / glass, and of the pale texels (linear brightness over 0.25) read as glass before
  `GLASS_BRIGHT`:

  | model | rubber % | plant % | glass % (before) | pale % of surface | pale read as glass (before) |
  |---|---|---|---|---|---|
  | sedan | 56.2 | 0 | 6.4 | 17.2 | 0.8 % |
  | station wagon | 40.8 | 0 | 0.03 | 26.4 | 0 |
  | quarry truck | 51.2 | 0 | 0.03 | 11.1 | 0 |
  | crawler | 64.8 | 1.1 | 0.2 | 8.7 | 0 |
  | galosh | 19.3 | 0 | 21.9 | 16.9 | **41 %** |
  | boxcar / tanker / tank wagon / flatbed / bogie wreck / train | 19 to 65 | 0 to 0.1 | 0 to 0.01 | 0 to 19 | 0 |

  The galosh is a lifeboat with no glass: its blue-grey deck and gunwale were read as glass, and a
  pale part of it got no grown rust, no chips and no wreck state. The glass rule now has a brightness
  bound (`GLASS_BRIGHT`): the sedan's windows read 0.11 at the median and 0.21 at the 95th percentile, so the
  sedan keeps 6.3 % glass and the galosh's pale texels read as paint (glass 21.9 to 14.8 % of its
  surface). What stays: the galosh's dark and mid blue-grey (14.8 %) and the sedan's blue-grey door
  paint in speckles (2.2 % of its atlas), which no colour tells from a window. A per-model flag
  (a vehicle without windows has no glass) would, and is queued (`todo-issues.md`). A wreck takes the model's own rust and none that grows, and no
  bare-steel chip: it keeps its paint except where it is burnt or etched (`is_wreck()`, the
  lane's x above 0.5, gates `rust_cover` and `bare_metal`; spec decision 5). Paint is the
  `painted_steel` micro-detail with roughness about 0.5 (the catalogue's flat 0.9 made
  cars clay), rust is the `rust` set's flakes and scale, rough and not metallic; where
  rust is starting the paint's chip field exposes bare steel (metallic 0.8, roughness at
  least 0.45, the car's brightness without its hue); a mud splash darkens the lower
  0.7 m of vertical faces; rain darkens through `facing_wet` (porosity paint 0.1, rust
  0.6) with no streaks. Shimmer guards: small micro-normals (paint 0.25, rust 0.5), their
  fade widening the highlight (`roughen`), and `specular_aa` from the world normal's
  derivatives, taken at the top. `wreck_on_hull` hands the colour, roughness and
  metallic of `HullSurface` (the struct the layers hand on: those, the normal, rust and
  paint weights, the chip and flake fields, `burn_edge`) to `wreck_layers` of
  `wreck.wesl` (the one implementation: the hull imports it and keeps no copy), only
  where the lane's x is above 0.5. The numbers are first values to tune by eye; the compile rows are
  in `tests/terrain_shader.rs`. A procedural start preloads the two sets with the tier's sampler
  (`preload_game_assets`, with the other procedural maps).
  *Departure from spec decision 3 (round 1, the user is told and may rule otherwise):* the
  spec makes each set only the normaliser of the model's own colour (a luminance ratio, so a
  green car stays green). Rust that grows where the model had none cannot work that way: a
  luminance change alone cannot make a green car rusty. So grown rust mixes toward the rust
  set's own mean colour (`RUST_COLOR`, pinned to the set's albedo by a test) by the share of
  the rust that is new (`rust_layer`'s `recolor`); the model's own rust, and all paint, stay
  luminance-only.
  *How much rust grows* (`weathering-fix-5`, N1 and N4 of the round 1 review): the patch field's
  threshold is `BLOOM_START - BLOOM_REACH * growth` (0.8 and 0.5; the first values, 0.8 and 0.7, were
  tuned by guess), which covers about 43 % of the lower body of an average car (rusty 0.65) with new
  rust, 14 % of the cleanest (0.3) and 76 % of the rustiest, and a quarter to a third of that on the
  upper body (the first values gave 68 %, 22 % and 96 %: flat orange blobs; measured offline on
  `fbm`'s two octaves, the test mirrors it). The rust set's texel lightens the grown rust by at most
  twice its mean (`RUST_RATIO_MAX` 2; the library's `RATIO_RANGE` allows 4, which read lighter than
  the scans' own brown). Not done: the growth cannot start from how rusty the scan already is (the
  pixel knows only its own colour; the union with the model's own rust keeps a rusty pixel from
  growing more): a per-model number is queued with the glass flag in `todo-issues.md`.
  *Wreck states* (`world/weathering/wreck.rs`, `shaders/weathering/wreck.wesl`,
  called by `hull.wesl`): a wreck lying in the Zone whose anomaly was lightning, a
  heat patch (scorch, the bend's `Deformation::Scorch`) or the witch's jelly (sag)
  draws its meshes through its own `HullMetal` materials (the vehicle metal's
  family) in a procedural detail; a squash, a wring and a twist (and classic)
  keep the plain paint. `bend_wreck` (`zone/wreckage.rs`) sets `WreckLook` on the
  wreck's model once its scene is ready, from `wreck_look(record, bend, ground)`:
  `HullMetal::wreck` x the look (1 scorch, 2 jelly), y the amount (the scorch's
  0.4 to 1, or the sag, 0.5 m), z the wreck's own number (from its seed, so the
  blisters of two wrecks differ), w the ground's height under the hull. `weather_wrecks`
  swaps each mesh to a material of its own (one per source paint of that wreck, so the
  at most 16 wrecks hold at most a few dozen), keeps the plain paint in `PlainPaint`
  (not `Weatherable`, which would hand the mesh to the shared per-paint swap) and
  puts it back in classic; the wreck's meshes hold the only handles, so its drop frees the materials. The swap is on
  the material, so the bend, the crumple's morph targets and `wreck_trace` stay as they were.
  The shader reads the burn from the scorch's own vertex colour
  (`burn = (1 - shade) / 0.9`, `gt_vfx`'s `SOOT`; the blotch is `burn / amount` from 0.4 to
  1): paint blisters off where the `painted_steel` chip field is under the blotch's
  share (up to 90 % of a full scorch), the bare steel is dull, rusting a little by the
  `rust` set's flakes, soot is rough, matte and not metal, and a straw and blue-grey
  temper ring marks where the blotch ends (widened by the burn's screen gradient so it
  never aliases). The jelly etches the paint below a line 1.6 sags (0.8 m) over the
  ground, wobbling by up to 25 cm: steel pitted by the flake field, a film of roughness
  0.15 with a faint green cast. No derivative is taken in `wreck.wesl`; the caller
  passes `burn_slope` (`burn_slope_of_shade_edge(fwidth(in.color.r))`, the derivative of the raw vertex colour taken at the top of the fragment, never of the computed burn); sets are sampled
  in branches (`biplanar_grad`, taps gone under 2 % share, blisters and pits gone with
  `shows` before a pixel is as wide as half of one). The sets are read in world
  space, so a fresh wreck's pattern slides while it falls and crumples (1 to 4 s).
  *The hangar floor* (`floor_surface` in `cutaway.wesl`, two whole functions
  chosen by `SURFACE_PROCEDURAL`; classic is today's code moved there
  unchanged). In the procedural detail the plate bindings (102-107) hold the
  `steel_plate` set instead of `textures/hangar/floor_*.png`
  (`assets::hangar_floor_maps`, swapped by `Cutaway::set_detail` when the detail
  changes; preloaded for a procedural start). The map is sampled once, with no
  stochastic tiling: the plates are a grid. The shader finds a plate's cell
  from the same layout as the bake (`PLATE_SIZE` 1.0 x 1.5 m, `PLATE_STAGGER`
  the middle column's 0.75 m, pinned to the bake's `PLATE_M` and
  `PLATE_STAGGER_M` by a test) and hashes it for the plate's tone (plus or minus
  8 %), its wear and whether it is new (12 %, brighter, unworn). Live layers:
  traffic polish along the car's two wheel tracks from its bay to the door
  (`car_tracks`, `TRACK_HALF` 0.85 m) and the walkways (`walkway_lane`), which
  bares the tread's tops (the map's A channel; bright, metallic, smoother);
  dirt in the grooves (the flats between the lozenges and the seams, from A and
  the height in B), more toward the walls and the door; oil spots (`oil_spots`,
  Worley cells, common within `OIL_REACH` of the bay and the repair stand
  `REPAIR_STAND`, rare elsewhere, 2 cm soft edges); rust only in the damp (a
  4 m belt inside the door and 1.5 m along the walls, patchy, never on the
  polish). Today's lines, bay, hazard band and grate are painted under the same
  wear (thinner where worn and in grooves). Specular anti-aliasing: Toksvig from
  the normal map's length (what the mips lost of the tread) alone; the tread's
  turn over a pixel is not read (H2 dropped the two taps). Wet: steel porosity
  0.1; within `RAIN_REACH` (3 m) of the door and `DOOR_HALF_WIDTH` it is
  darkened and glossed by `surface_weather.x` and water stands in the grooves
  by `surface_weather.y` (`wet_surface`, mirror-flat). No ripples there. The
  map's B channel is height, not metallic as in the old swatch: metal comes
  from the live wear. **One layer per fragment** (H1, 2026-12-10): the procedural
  shell used to run the floor, the wall and the apron for every pixel and blend
  them by weight, 3 to 4 times the budget at 4K (`reports/c0-hangar.md`: +11 to
  +12.6 ms of `opaque_ms` in rain over classic). Now the procedural `fragment`
  takes every derivative first (the world position's, the lit normal's, the
  shell UV's, and the marks that take `fwidth`: `floor_paint`, `wall_kick`; a
  `Screen` struct carries them) and then runs `wall_surface` only where
  `on_wall` is above 0 and `deck_surface` only where `on_floor` is (the two are
  exclusive: a roof, a ceiling or a cut edge runs neither). The layers take no
  derivative, so they sit in branches: maps are read with `textureSampleGrad`;
  what was a derivative of a computed value is a finite difference (the chip
  field is read one pixel along x and along y, where its coarse chips show; the
  edge's slope is the field's turn times the chip smoothstep's slope; the wall's
  specular variance is the lit normal's turn plus the seam grooves' slopes a
  pixel along). A new layer must keep to that: derivatives at the top of the
  fragment, none inside `floor_surface`, `wall_surface` or `apron_concrete`.
  Cuts that change nothing the eye can see: the plates are skipped where the
  apron covers them whole (`deck_surface`), the rust's noise is not sampled
  where there is no damp, a rust streak's gates only where its thin line is,
  and the oil's Worley search only within 3.8 m (`OIL_FAR` 0.05, was 5.5 m at
  0.002) of the bay and the stand (beyond it about three tiny spots are lost).
  The classic `fragment` is a separate `@else` twin, text unchanged (the golden
  trace pins it).
  **H2 (2026-12-10, `reports/weathering-h2.md`).** Measured at 4K, procedural
  minus classic `opaque_ms` (17 s median, interleaved A B A B, 3 reps): rain v0
  +5.9, rain v1 +5.8, dry v1 +2.6 (budget +3.5 / +3.5 / +3.0; H1 left +8.4 /
  +7.6 / +3.4). Of that, about +2.9 (v0), +1.9 (v1) and +1.1 (dry v1) stay with
  the shell layers all off: the procedural terrain and its sets, outside the
  hall's budget. The shell part is then about 3.0 / 3.9 / 1.5. The layers'
  worth (shell on vs off, clock-normalised, rain v0 / v1): plates 6.8 / 6.0,
  walls 6.4 / 3.9, apron 0.9 / 1.1; the marks (`floor_paint`, `wall_kick`) cost
  nothing measurable. What was cut (each exact, to float rounding, unless said):
  the floor's three noises (`broad`, `fine`, rust) and the wall's damp and chip
  scatter run one octave instead of three and two, each scaled to keep the
  spread of the octaves it lost (one octave spreads 0.176, two 0.197, three
  0.202): `FLOOR_OCTAVE_GAIN` 1.14 (1.146 would keep the spread) and `WALL_OCTAVE_GAIN`
  1.12; the share above a threshold also depends on the tail, so the look is
  judged by walk crops, and the large-scale tone is a little smoother; the
  floor's two extra tread normal taps are gone (the specular antialiasing is
  Toksvig alone, a shimmer risk for the meter to judge); **approximate, a look
  cost for the user's ruling:** wall rust streaks run only where a pixel is
  under 4 mm (faded in from 3 mm, `STREAK_FADE_FROM`/`_TO`, so no line cuts a
  receding wall; the gate is the world footprint `w`, so the unfiltered shimmer
  control drops streaks too). At the default 1.5 to 2 cm pixels there are none,
  where they covered about 0.15 to 0.5 of their line before. **Approximate:** a
  chip's streak is evaluated only below `CHIP_STREAK_TOP` (0.6 m); above 0.9 m
  its gate reaches at most 0.23, and about a quarter of one faint streak is lost
  over the hall. Exact: the wall's seam AA reads and the chip field's extra taps
  run only where they matter; `wet_surface` runs only where the floor is blown
  on (`blown`) and the wall's outer face is wet (identical to float rounding:
  its `pow(c, 1.0)` and `normalize`); the apron's `broken` noise, tyres and dirt
  run only where their weights are above 0 (the tyre gate fails only if the
  three-octave noise is under -1.5, bound 1.75).
  Tried and dropped (no gain): back-face
  culling (already on), anisotropy 2 on the hangar's own maps or the concrete.
  Anisotropy 2 on every repeating map took 2 to 5 ms more off the procedural
  walk, all of it in the terrain's sets (out of scope: a ruling for the user).
  Not done: classic for a family on Strong, a baked macro-mask texture in place
  of the floor and wall noises. Debug switches off a layer by folding its
  constants downstream, so a layer's "off" delta overstates and the deltas are
  not additive; the GPU clock moves 1000 to 1800 MHz between runs, so compare
  interleaved runs only.
  *Hangar walls* (`Procedural` and `Unfiltered`; `cutaway.wesl`'s `wall_surface`,
  one call from `fragment`; classic keeps the old code in its `@else`
  twin, and `with_wall_detail` and `wall_occlusion` are classic-only, the procedural fragment not calling them):
  the walls (`on_wall`) are the `painted_steel` set (2 m tile on the wall's own
  (along, up) meters, not stochastic: the chip field must keep its edges) under
  a grime read from `textures/hangar/shell_grime.ktx2` (BC4, 512 px, in the
  shell's UVs) instead of `0.5 + 2 * luma(scan)`: the scan's tone survives only
  as a slow shading of plus or minus 15 % (`GRIME_RANGE`; the mask is stretched
  so its 98th percentile of deviation spans 0 to 1, 0.5 the average). Panel seams
  lie on a 2.4 x 2.1 m grid (`PANEL`) as filtered lines (`line_cover`) with a groove
  (`groove`) in the normal. A chip is where `chip_chance` (macro: a few percent
  baseline, up to about a third by seams, in the kick zone, round the door frame
  and where `dampness` is high, times a 0.35 m scatter, with rare large ones in its
  peaks) is above the baked chip field (`paint_surface.a`), its edge antialiased by
  `fwidth` of the field and averaged to the share chipped only where a pixel is
  wider than the coarse chips, `CHIP_GRAIN` (5 cm; `shows` fades it from a 12 mm to
  a 25 mm pixel): the 10 to 15 cm chips keep their edges at the walk camera's 3 to
  10 mm pixels. Inside: a primer ring (`PRIMER_RING` in field units; grey or oxide by
  0.6 m cell), bare steel, rust only in large chips of damp spots. The paint's
  layer edge is a normal step (`PAINT_THICKNESS`) from the screen derivatives of
  the chip cover (`surface_gradient`, Mikkelsen); the kick band is chipped by the
  same mask; rust streaks run in 5 cm columns below damp seam stretches and damp
  chip-prone spots (`rust_streaks`, a few columns by hash). The shell's outer faces
  (normal away from the hall's middle) darken and gloss in rain through
  `wet_surface` (`PAINT_POROSITY` 0.2); the hall stays dry. Roughness gets Toksvig
  (`roughen`, `(1 - l) / l` of the paint micro-normal tap's length, `.xyz` of the read the
  lean already makes: first values for the shimmer meter to judge) and `specular_aa` from the
  final normal. A rust streak's column hash is looked at before its noise gates, and streaks run only where a pixel is under 4 mm (faded in from 3 mm). Bindings 110-115 of `Cutaway`
  (`paint_albedo/normal/surface`, `shell_grime`) hold the default image in
  classic and load on the first procedural detail (`Cutaway::set_detail`).
  Rebake the mask with `python3 tools/prepare_hangar_textures.py --shell-grime
  assets/models/hangar/medium/hangar.glb assets/textures/hangar/shell_grime.ktx2`
  (decodes the GLB's BC7 base colour itself; needs numpy and `ctt`; tests
  `tools/test_prepare_hangar_textures.py`). The chip, damp and streak constants
  are first values to tune by eye at the walls (V2, V0).
  *Apron* (`cutaway.wesl`, procedural detail; classic keeps the plates):
  the shell's flat faces past the door (hall-local z over 14.25, about 4.5 m deep
  and 34 m wide) are poured concrete from the `concrete` set at 4 m a slab:
  every slab reads its own random offset of the tile, joints (18 mm wide, 7 mm
  deep) every 4 m (x at -2 + 4n, z from the door), the set's cracks where a
  macro layer lets them show, dark smooth tyre tracks continuing the car's
  from its bay, a few oil drips (about a seventh of the 1.1 m cells by the door
  in clusters), dirt along the front wall's foot, and in rain strong darkening
  (porosity 1), puddles in the hollows and the joints first, and ripples. The
  shell holds the set's maps only in a procedural detail (bindings 130-133),
  loaded and dropped with the detail, preloaded at start-up when procedural.
  Walk: V4 dry and rain (`-x 845 -z -85`).
  *Surface maps* (the bake; `gt_surface::bake`, run by `bake_surface_maps` in `src/surface/mod.rs`, `tools/encode_surface_maps.py`,
  `assets/textures/surface/`): ten generated sets, seven stock and three of Roadside's own (below), `steel_plate` (3 m tile,
  1.46 mm texel, A the raised tread), `painted_steel` (2 m, 0.98 mm, A the chip
  field), `concrete` (4 m, 1.95 mm, A the crack depth), `soil` (3 m, 1.46 mm,
  A the share that is stone), `grass` (3 m, 1.46 mm, A the moss), `mud` (3 m,
  1024 squared: 2.9 mm, A the troughs' water film) and `asphalt` (2 m, 0.98 mm,
  A the polished aggregate tops), each an albedo, a normal and a surface map (R
  AO, G roughness, B height, A the set's own channel) of 2048 squared (a
  `Recipe`'s `size`; the mud's is 1024) in KTX2 with a full mip chain, in Git
  LFS. The hangar floor loads `steel_plate`, the hangar walls `painted_steel`
  and the apron `concrete` from the procedural detail on (see *The hangar
  floor*, *Hangar walls* and *Apron*); the helipad's maps are baked from
  `concrete`'s sources (`tools/bake_helipad.py`); the terrain loads `soil`,
  `grass`, `mud` and `asphalt` in the procedural detail (`GroundLayers::set_detail`
  loads them, and drops the photo asphalt maps, on a change of detail, from
  `world/surface_sync.rs`; classic loads no mud). A procedural start preloads
  every one of them (`preload_game_assets`: the ground, asphalt, mud, floor and
  `painted_steel` sets, with the tier's sampler, and `shell_grime.ktx2`, with
  the loader's default, and the apron's `concrete` by `preload_concrete`), so the splash waits for them; a
  switch to procedural at run time cannot, so `GroundLayers::set_detail` logs
  `Surfaces: loading the ... ground maps` and the ground draws once they are in. Roadside's own three
  sets (`src/surface/sets.rs`, `sets::ROADSIDE`, baked by `bake_surface_maps` after the stock ones,
  encoded by the same `encode_surface_maps.py`; `Masonry` loads plaster and bitumen, the hulls read `rust`) are `plaster` (2 m tile, 2048
  squared: 0.98 mm; sand grain 1 to 3 mm, trowel swirl, mottle and crazing; A the cracks, 3 mm wide in
  slabs of 0.7 m, with a gentle noise (the mottle) under them, spread evenly: the cracks are about 1 %
  of the texels and take only the top ranks, so they are A above about 0.99, and everything below is
  mottle, not cracks: a threshold of 0.1 to 0.3 would draw the mottle as blotches; mean albedo 0.42), `bitumen` (2 m, 1024 squared: 1.95 mm; granules 2 to 4 mm, blisters 2 to 6 cm,
  splits; A the blisters and splits, 0 elsewhere; mean 0.05) and `rust` (1.5 m, 2048 squared: 0.73 mm;
  scale plates 6 to 20 mm, flakes 3 to 8 mm, pits, a bloom; A the flake field with the bloom under it,
  spread evenly; mean (0.20, 0.10, 0.05)). They are courseless and meant to modulate the model's own
  brightness only (the shaders take a set's relative luminance), so the mean albedo is a normaliser.
  No `fired_clay`: the brick and the Old Factory use `concrete`. Golden trace:
  `tests/fixtures/surface_bake_trace_roadside.csv` (3 sets x 3 runs x 6 files), separate from the stock
  `surface_bake_trace.csv`, which is never touched; it and `weathering_shader_trace.csv` are recorded
  at integration, after the bake and the shader compiles pass (until then their tests are ignored or
  fail on the missing file). `soil` and `grass` keep the
  scales the terrain shader reads from the swatches they
  replace: R (occlusion) with a mean of 0.45 (`occlusion_mean`, about the
  classic maps' 0.41 earth and 0.46 grass: the cavities alone leave 0.93 and
  0.80, which the shader's `mix(1, r, 0.6)` turned into +48 % ambient light; the
  bake weights R by the texel's height, `0.35 + 0.65 h`, because lows lie in the
  highs' shade, and scales it to the mean), mean albedo of `earth_albedo.png` and `grass_albedo.png` (linear
  0.054 0.044 0.035 and 0.046 0.038 0.026; the shader tints them by `stone` and
  `moss` as before), G in the swatches' scale (the shader maps 0 to roughness
  0.34 and 1 to 0.98; a mean near 0.29 for soil and 0.38 for grass) and B (height)
  near 0.35 in the classic maps, which the patch blend and the slide read; the
  procedural terrain's relief is 0, so B there only feeds the shader's blends. `soil` is `soil_micro`'s
  pebbles in a dark bed, grit and grain, under 6 to 18 cm clods (`ground_clods`,
  one to a 10 cm cell) and gravel patches (a broad noise, dirt to gravel); a
  clod's rim melts into the dirt (`CLOD_RIM_RISE`), its tone varies in brightness
  with a hair of warm or cool (about 3 % in R against B, so the hue stays the
  swatch mean's) and the albedo mean stays pinned to classic's.
  `grass` (`grass_micro`) is short
  blades lying every which way, fallen leaves and moss patches
  (`flat_things`: capsules, one to a Worley cell, turned and narrowing toward
  their ends), under 5 to 16 cm litter clumps (the dark ones are dead leaves
  heaped). Neither goes darker than `GROUND_SHADE_FLOOR` (0.12) of its set's
  colour, which the spans of the clods and patches would otherwise reach near
  black; a pixel of 12 mm still sees their contrast (`luminance_cv` at least 0.4). Rebake with `SURFACE_BAKE_DIR=$PWD/target/surface-bake
  cargo test --profile playtest bake_surface_maps -- --ignored --nocapture`,
  then `python3 tools/encode_surface_maps.py target/surface-bake
  assets/textures/surface --sources <png dir>`.
  *GPU governor* (`gt_gpu`'s `GpuGovernorPlugin`, on Roadside's ladder and
  glue in `src/render/governor.rs`): the card's size picks
  where quality starts; the time the GPU actually spends per frame moves it.
  `RenderDiagnosticsPlugin` stays on for its timestamp queries (pipeline
  statistics are disabled in `main.rs`), and `gt_gpu` sums the
  newest frame's top-level `render/<pass>/elapsed_gpu` spans, every view's
  (`gt_gpu::GpuFrameTime`). GPU utilization cannot judge headroom: under vsync a frame
  that needs 20 ms of a 16.7 ms refresh waits for the next one and the GPU
  idles 40% of the time. The governor (in game, `InGamePhase::Running`)
  judges each 1 s window's mean GPU time against the frame budget: the
  primary monitor's refresh interval, never shorter than 60 FPS's (a 144 Hz
  panel is judged at 60) and 60 FPS where unknown or without vsync,
  lengthened to the main app's own CPU time per frame (First
  to Last) up to twice that interval, since GPU work inside a CPU-bound frame
  costs no frame rate; `--target-fps <N>` replaces all of that (30 on a weak
  card spends its GPU on quality at 30 FPS). Five windows in a row under 85%
  step one level up, two over 100% one level down; between them the level
  holds. Headroom counts only while the frames themselves come within 110%
  of the budget: a frame late past the main app's own time is held up by the
  render thread or presenting, and more cascades and reach add render-thread
  work (shadow casters culled and queued per cascade), so the level holds. Samples in the second after a step are dropped (the new shadow maps
  allocate then); a level stepped down from is barred 60 s, doubling to 8 min
  each time it fails again (back to 60 s if it had held over 8 min). The
  levels are the sun's shadows, `LADDER`: Low (2 cascades, 1024 px, 0.6 of
  the zoom-fitted reach), Reduced (3, 2048, 0.8), Balanced (4, 2048, 1.0: the
  look before the governor), High (4, 4096, 1.0), Extended (4, 4096, 1.5,
  formerly named Ultra), and Ultra-only Precision (4, 8192, 2.0).
  They change without compiling a pipeline: cascades are uniforms
  (`fit_view_to_zoom` refits them on a step), the map size is a texture in
  Bevy's per-frame cache (sized by `gt_gpu` from the rung's `shadow_map_size`). Filtering, MSAA and HDR would
  recompile every material and are not knobs; the tier's own effects (the
  Golden Sphere's) are built on entering the Zone and stay as settled. Modest
  and Strong start at Balanced, Exceptional at High, Ultra at Extended
  (`start_level`; `start_shadows` hands it to `gt_gpu` as `QualityStart`). Ultra also starts with 2048 px point-light shadow maps
  (1024 px otherwise). Only Ultra may climb to Precision: 4 × 8192² × 4
  bytes for one directional light's D32 maps is 4 × 256 MiB = 1 GiB,
  versus 256 MiB at Extended. The guard requires a live driver reading and
  room for growth between readings (a second apart, a quarter of a second from
  the last reading while the reserve is held, `reading_due`): one new
  8192 px array plus another for a descriptor change such as a headlamp
  toggle. Count all shadow-enabled spots (even hidden ones) and at least
  one directional light; each layer costs 256 MiB. With six shadow-capable
  spots, reserve twice the largest array (10 + 10 layers = 5 GiB).
  Bevy can allocate the same descriptor again after cache expiry, and
  sleeping reflection cameras can hold old arrays indefinitely. The
  reserve is not a bound on live arrays: the driver reading counts those
  retained allocations in the rest of the game, reducing the live scan
  budget. The guard also accounts for the cap, the 0.5 GiB margin, and
  scans pending at the reading plus admissions and positive size
  corrections since then. A scan landing or leaving cannot give that
  room back against an older reading.
  The ceiling has two limits, `render::governor`'s `ShadowCaps { room, preset }`.
  `cap_shadows` (PreUpdate, every frame, any phase) keeps `room` at Precision
  only on Ultra while that room holds, else at Extended. `read_preset`
  (PreUpdate, after `gt_settings`' `Apply`) keeps `preset` from each
  `PresetChanged`: the settings screen's Graphics preset, `PRESET_CAPS` =
  Low (rung 0), Medium (Balanced) and High, and Auto caps nothing.
  `apply_shadow_ceiling` writes `gt_gpu`'s `QualityCeiling` as `room.min(preset)`
  only when one of them changes, so a preset or a memory reading steps the
  shadows the same frame. A pinned `--gpu-tier` level is capped by the preset
  too.
  On the step up (`QualityStepped`, PostUpdate, the step's frame)
  `hold_precision_room` reserves the growth against
  the live scan budget (including prefill and the stuck-free retry in Last),
  bounding even a stale scan budget by the measured headroom. If that reserve
  fails (a scan measured larger since `cap_shadows` found the room), it lowers
  the ceiling to Extended at once and `gt_gpu` steps back the next frame.
  While at
  Precision `cap_shadows` renews the reserve every frame, including without fresh GPU
  timestamps or while paused. If the reserve no longer fits (including
  when measured usage plus margin exceeds the live budget), it lowers the
  ceiling to Extended: `gt_gpu` steps back that frame and bars Precision with the
  usual 60–480 s backoff, and `hold_precision_room` releases the reserve.
  The existing contraction path evicts unwanted resident scans as needed.
  The reserve stays until a fresh scan budget accounts for retained maps;
  repeated descriptor allocations can still overshoot before a reading
  (a probe face refreshes every frame when the stalker stands close, and
  the head lamp can be toggled faster than a reading), so this recovery is
  not an out-of-memory guarantee: the net under it is the out-of-memory
  recovery (`gt_stream`'s `recover_from_out_of_memory`), which clears Bevy's texture cache, drops the UHD
  scans and renders on (three recoveries a minute at most).
  `--gpu-tier` pins the level at the forced tier's start (`gt_gpu`'s `pin`:
  the governor, the room and the reserve do not run - the settings preset still
  caps the pin - and `gt_gpu`'s `--gpu-quality <N>` pin is accepted but replaced
  by this one, so it has no effect). The log says
  `GPU: shadows start at Balanced` and each step,
  `GPU: shadows Balanced -> High (frame budget 16.7 ms)`; a VRAM step down
  logs the reason, `GPU: VRAM budget lowers the shadows ceiling to Extended`,
  and then the one step line, `gt_gpu`'s
  `GPU: shadows Precision -> Extended (shadows ceiling 4)`. When the NVIDIA
  driver holds low clocks (P3/P5) GPU times read 25-40% higher and the
  governor steps down; "Prefer Maximum Performance" is the remedy. Tests:
  the governor's thresholds, bars, budget, GPU time and flags are tested in
  `gt_gpu`; Roadside's in `governor.rs`:
  `each_tier_starts_at_its_level`,
  `the_shadows_start_at_the_tiers_level_without_a_climb`,
  `balanced_shadows_are_the_games_look_before_the_governor`,
  `the_level_sets_the_cascade_count_and_reach`,
  `only_ultra_with_memory_headroom_can_climb_to_precision`,
  `precision_is_reserved_with_the_step_up_and_released_with_the_step_down`,
  `a_failed_reserve_on_the_step_up_lowers_the_ceiling`,
  `only_the_lowered_ceiling_is_logged_not_its_return`,
  `precision_falls_back_on_a_contracted_budget_without_timing_samples`,
  `precision_reserves_overlapping_arrays_before_a_headlamp_toggle`,
  `retained_precision_arrays_contract_scan_budget_and_step_down`,
  `point_maps_only_grow_on_ultra`, `a_forced_tier_pins_the_level`,
  `preset_caps_match_the_labels`, `a_preset_caps_the_shadows_at_once`,
  `a_pinned_tier_stays_under_the_preset` and
  `precision_needs_the_preset_and_the_room`. Measured on the T1200 proxy (RTX 2060, `--vram 4`,
  `vram-hog --leave 4`, the junction walk in the playtest window, 2026-12-01):
  GPU time at Low 10.4 ms, Balanced 10.5, Extended 10.6 (median; the main
  opaque pass dominates, so the shadows' range is small at this size); a
  step costs no frame gap; with `--target-fps 30` the governor climbed
  Balanced to Extended in 12 s, +50 MB of VRAM; no out-of-memory error, no gap
  over 41 ms against 54 ms on main.
  *Light clustering* (`src/render/mod.rs`): `RenderTuningPlugin` sets Bevy's
  `GlobalClusterSettings::gpu_clustering` to `None` in its `finish`, after
  `PbrPlugin`'s, so lamps are assigned to clusters on the CPU (0.2 ms a frame).
  Bevy 0.20's GPU clustering rebuilt each view's buffers on the CPU every frame
  at 30-44 ms a view when the GPU sat at low clocks. Measured on the RTX 2060
  in Xephyr: equal at full clocks (34 FPS at the crater junction on Modest,
  26-28 by the Sphere on Strong); when the driver holds the GPU at low clocks
  (P3/P5, about one run in three on main and on this build alike, with no
  thermal or power cap: the driver's own governor), 15-16 FPS instead of 8-11.
  "Prefer Maximum Performance" in the NVIDIA PowerMizer setting is the
  user-side remedy to try. Tests: `bevy_is_switched_to_cpu_light_clustering`,
  `without_a_renderer_the_switch_does_nothing`.
  *Unseen rigs* (`gt_anim::UnseenRigPlugin`, added by `src/render/mod.rs`): Bevy evaluates every bone of every
  rig each frame (1.7 ms on a Zone walk, mostly guards and townsfolk out of
  sight) and skips one only when its player has no animation graph. After the
  visibility checks, `note_seen_rigs` maps each skinned mesh's first animated
  joint to its player and notes whether any view, shadow cascades included,
  saw it; `freeze_unseen_rigs` moves an unseen rig's `AnimationGraphHandle`
  into `UnseenRig` and gives it back once a mesh is seen, so its clips hold
  still meanwhile (no gameplay waits on clip progress). A townsfolk far model
  copies its near rig's player, so `share_sight_with_leaders` keeps that near
  rig running while the far one is seen. Bone animation then cost 0.10 ms
  (plus 0.035 ms for the three systems). A rig coming into view shows its last
  pose for one frame. Tests: `a_seen_far_model_keeps_its_near_rig_running` here, the freeze's own in
  `gt_anim`, and the `rigs` section of `player/animation/anim_trace.rs`.
  *Final numbers* (RTX 2060 at 1440p, end of the gpu-optimal-usage branch):
  - The CPU's main app takes 10-13 ms a frame on every tier (p95 under 15 ms).
  - GPU time away from the Sphere was the same on all three original tiers: 20-22 ms at
    the crater junction at full clocks and 22-24 ms on a drive (mixed clocks).
    That misses the 16.7 ms target but holds the 30 FPS floor. The main opaque
    pass and the sun's shadow cascades dominate.
  - At the Golden Sphere, on the real display: Strong 38 FPS, Exceptional 42.
  - With 4 GB (`--vram 4` and the card held to 3.7 GiB free) the game uses
    2.0 of a 3.4 GB budget, with no crash.
  - The numbers and their caveats are in the GPU findings
    (`~/Projects/agentic/roadside-picnic-overwatch/reviews/`).
- **Entering the Zone** (`src/ui/curtain.rs`): an "Entering the Zone" curtain
  covers the freshly spawned world (`gt_gpu::WarmUp` with the curtain's numbers: 0.4 s quiet, 12 s at most; the pipeline
  queue is `gt_gpu::PipelineBacklog`) until the render pipeline queue has stayed
  empty, every streamed plant has spawned (`world::PlantsGrowing`) and the
  UHD scans have settled on the GPU (`GpuScans::settled`: every pinned tree
  scan that fits resident, nothing loading or uploading) for a moment (at most
  12 s), so shaders compile and spawn and upload hitches happen behind it
  instead of as pop-in. NVIDIA's driver caches compiled pipelines on
  disk; Bevy 0.20 itself has no persistent pipeline cache.
- **Death splash** (`src/ui/death.rs`): an anomaly, a mutant's strike or a
  Perimeter gun writes `Died { who, cause, at }` (the stalker, or Arthur on Chapter 4's walk),
  and the Zone stops (`InGamePhase::Dead`, held
  like a pause: the world stays spawned, its sounds stop as in a pause and
  only the ambience plays on; Esc does nothing). The body's death motion plays
  first, for its beat (see **Stalker model**, death poses: 0.15 s for a bald to
  2.4 s for a grinder); everything below counts from the beat. Over
  1.4 s the player camera's `ColorGrading` drains to gray (`post_saturation`
  1 to 0) and dims by 1.2 stops, while a full-screen veil flushes dark red and
  settles to 45 % black. The title fades in at 0.6 s: what took the stalker
  ("THE BALD PRESSED YOU FLAT", "THE MEAT GRINDER WRUNG YOU OUT", "THE MERRY
  GHOST THREW YOU DOWN", "THE BOLT FOUND YOU", "THE GROUND BURNED YOU THROUGH",
  "THE SHIMMER TOOK YOU", "THE WITCHES' JELLY HAD YOU"; "THE ZONE TOOK YOU" for a
  stopped heart, whose cobweb is never told, and every other death), or the name
  of a story character who died ("ARTHUR IS GONE", "KIRILL IS GONE", "TENDER IS
  GONE", from `Fallen { who, cause }`); "You wake at the hangar,
  alive and empty-handed." follows at 1.8 s (`ui/text.rs`). At 4.5 s the splash is ready to wake;
  if the last GPU reading shows less than 0.6 GiB free, it waits up to 5 s
  more (virtual time), then writes `Respawn` and the stalker wakes at the
  hangar with the colour restored. No initial reading means no extra wait. While
  Chapter 4's walk is under way (`Expedition::UnderWay`) the line is "The walk is
  lost." and the splash writes `LoadSave` of the newest save instead, keeping what
  the fatal try found (the killer stays marked) and the survey; with no save, or off
  the walk, it respawns. A save made while dead puts the stalker at the hangar,
  except on the walk, where it is saved from the Borscht's door. For a normal
  respawn, including a walk with no retry save, it also records a wrecked car's
  yard replacement without erasing the in-Zone wreck; a walk with a retry save
  keeps the walk's existing save policy.
- **Saves** (`src/save/`, `src/ui/saves.rs`, whose lists are `gt_settings` dialogs fed by `gt_save`'s slot rows): seven slot files under
  `<data>/roadside-picnic/saves/` (`$XDG_DATA_HOME`, `%APPDATA%` or
  `~/Library/Application Support`; the web build keeps none; the settings
  screen writes `<data>/roadside-picnic/settings.txt` beside them, or the file
  `--settings FILE` names, through `gt_settings`, whenever something is applied:
  a volume step at once, a kept display change, a preset or binding on Apply):
  `autosave.txt` and `save-1.txt` to `save-6.txt`, kept by the template's
  `gt_save` crate, each written atomically (`.tmp`, synced, then renamed). A
  pre-slot `progress.txt` moves into the autosave on startup, before `gt_save`
  first reads or writes a slot. The lists show each save by the date written
  in it, newest first, unreadable ones last. The text format (`save/progress.rs`) is
  `roadside-picnic progress 2`, then `saved <unix seconds>` and the old
  lines (hours, stalker, car, an optional carrier, found anomalies,
  `chapter1 done|epilogue`, `chapter4 done`, `finished <chapters ever finished>`, surveyed);
  a v1 file still reads (no date: the lists show and sort it by the
  file's modification time), as does a v2 one from before Chapter 4 (no
  `chapter4 done`: not done). A chapter that stands done is always among those
  finished. A `sites <index>...` line (always written, empty too; after the
  `mark` lines) lists the Zone sites the stalker has come within 10 m of
  (`world::SitesFound`); a save without it is from before the rule and shows
  the sites in the cells it surveyed (`SitesFound::surveyed`), as it did.
  After `found` come optional victim-remains lines, one per group,
  oldest first: `remains <id> <kind> <anomaly> <of> <x> <z> <yaw> [shape...]`
  (`zone/remains.rs`: `RemainsLog`, `RemainsRecord`). The id is unique and
  given in creation order (`RemainsLog::next_id`); kind is what lies there
  (`silhouette`, `candle`, `boot`, `body`, `scorch`, `ash`, `gear`, `wreck`),
  anomaly its placement index, of whose they were (`red`, `arthur`, `car`,
  `galosh`, `carrier`, `patrol`, or a creature's species word: `mutt`,
  `chimera`, `mechastag`...), and shape the finite numbers of the pose or
  deformation that rebuilds them, read by kind. Two kinds are the anomalies'
  creature victims (`CreatureBody`): `carcass`, a mutant, shaped `side pose
  slot`, and `scrap`, a machine, shaped `side pose` (side ±1, pose the index
  of `Pose::ALL`: felled, flattened, half sunk, scorched, wrung; slot the
  mutant's `MutantSlot`). At most `REMAINS_CAP` = 24 victim groups are kept,
  the youngest ids (`RemainsLog::insert`, whatever the order they come in, so
  an evicted group never comes back); the bodies are capped apart, per
  anomaly (3 carcasses, 2 wrecks) and in the Zone (48 carcasses, 24 wrecks),
  so they never push out a person's remains. The seeded environmental remains
  are baked separately and never enter `RemainsLog`, its caps, the save
  text or the load/merge path. A person's death lays its record
  from the `DeathOutcome` at the motion's beat (`record_deaths`, under
  `next_id`, at the body's resting `position` and `yaw`, no shape, its anomaly
  row the one in the `Cause::Anomaly` that killed, never `anomaly_index`),
  seconds before the splash's retry or load carries the log on, so it is laid
  once. Each one lays an `info!` line, `Remains laid: <kind> of <victim> at
  (x, z), anomaly <row>, id <id>`, so a walk can confirm it before the next
  autosave.
  The cause gives the kind (`anomaly_remains`): bald `silhouette`, grinder
  `candle`, jelly `boot`, ghost `body`, lightning `scorch`, heat `ash`. Arthur
  leaves that kind. The first Arthur candle kept for a grinder preserves its
  original resting position and yaw when Chapter 4 is retried or replayed,
  even if he falls differently. Loading a save also folds the duplicate
  candles an old save already holds at one grinder into the first laid, in
  creation-id order whichever order its `remains` lines stand in and before
  the caps see them (`RemainsLog::restored`), so the original's pose is the
  one kept. Red, who wakes at the hangar, leaves `gear`
  alone for those same causes; the shimmer, the cobweb and fluff, a stopped
  heart, mutants, guns and any other death leave nothing, and so does Kirill's
  or Tender's. A jelly's non-fatal maiming (`Maimed`) writes no outcome and
  so no record. After the remains an optional
  `fallen <slot>...` line lists every mutant taken for good, lying or long
  sunk out; a word that is not a slot is dropped alone. A death on Chapter
  4's walk retries the newest save with the fatal try's remains merged in
  (`RemainsLog::merged`): the save's groups, then each one only the live log
  holds (compared without its id) renumbered past the save's ids, and both
  logs' fallen; merging the same logs again adds nothing. A save without them
  (every one from before) reads with none and writes back byte for byte. The
  lines are read wherever they stand; a damaged one (unknown word, a missing or
  non-finite number, a negative index) or a second one under a kept id is
  dropped alone with a warning: the save still reads and is not unreadable. The
  remains are kept, like the found anomalies, by a chapter replay. After the
  remains come optional `claimed <hoard> <id>...` lines, one per hoard
  (`artifact`; design 8's stash loot adds `stash`): the collectibles taken
  (`zone::collect::Claimed`), read wherever they stand, a damaged one (an
  unknown hoard, a missing or non-`u16` id) dropped alone; a save without one
  claims nothing. After them an optional `carried <hoard> <id>...` line
  (pairs, in the order taken: `carried artifact 17 stash 2`) keeps what the
  stalker still carries (`zone::inventory::Inventory`); a damaged line (an
  unknown hoard, an odd count, a non-`u16` id) is dropped alone and a save
  without one carries nothing; what no longer fits the slots is dropped on
  reading, and a saved big thing needs no helper to come back. Right after it
  an optional `stashed <hoard> <id>...` line, in the same form, keeps what the
  hangar's locker holds (`zone::locker::Stored`, at most 64): a repeat, a thing
  past the cap or a prop no longer carryable is dropped on reading, and a save
  without the line loads the locker empty. Loading in place and a new game
  set `Stored` from the save like `Inventory`; a replay and a Chapter 4 retry
  keep the newest save's. Loading sets `Inventory` with `Claimed`. A carried
  or stashed prop is `prop <row> <x0> <z0>` on its line, `x0 z0` the row's
  baked spot to 2 decimals. After it come optional `placed <row>
  <x0> <z0> <x> <z> <yaw>` lines, one per prop put down
  (`zone::carry::PlacedProps`, oldest first, at most 64). A DressingLab
  rebake renumbers rows, so a prop is found by its baked spot
  (`world::resolve_prop`): its own row while it still lies within 0.5 m
  (`SAVED_SPOT_SLACK`), else the nearest carryable row there; when none
  does, that prop alone is dropped (from the carried line, or its whole
  placed line). The older id-only forms, `prop <row>` and `placed <row> <x>
  <z> <yaw>`, still read by id and are written back in the new form. A
  damaged placed line, or one whose row is no carryable prop, is dropped alone;
  a save without them has none, and loading sets the list (props carried or
  placed after the save go back where it had them); a replay keeps the
  newest save's. Loading sets `Claimed` from the save (`hide_claimed` puts
  back what was taken after it), a chapter replay keeps the newest save's set
  and a Chapter 4 retry loads the newest save's (what the fatal walk took lies
  there again). After the placed lines come optional `dropped <hoard> <id> <x>
  <z>` lines (`zone::dropped::Dropped`, oldest first, at most 32; hoard
  `artifact` or `stash`, never `prop`: a prop is placed): where each artifact
  or stash loot the stalker let go of, by U or at a death, lies; a damaged
  line (an unknown or `prop` hoard, a missing or non-`u16` id, a coordinate
  that is not finite, extra words) is dropped alone, and past the cap the
  oldest lines go. Loading sets `Dropped` with the rest (so a thing dropped
  after the save goes back to its baked row), a replay keeps the newest
  save's, and a save without the lines drops nothing: old saves read as
  before. The thing itself is un-claimed, so it is on no `claimed` line. After them come the vehicle wrecks, `wreck <id> <hull> <kind> <anomaly> <seed>
  <x> <z> <yaw> <cx> <cz>` (hull `car`, `carrier` or `galosh`; kind the
  anomaly's word, `bald` ... `shimmer`; yaw to 0.1 mrad, so a hull facing
  down an axis saves `0`; cx, cz the anomaly's center; at most
  16, `zone/wreckage.rs`: `WreckLog`, `WreckRecord`), and then one line per
  wrecked hull, `damage <hull> wrecked` (`Fleet`, `Condition`). They are read the same way
  (anywhere, a bad one dropped alone with a warning); none are written for no
  wrecks and an intact fleet, so older saves write back byte for byte. A
  replay keeps the wrecks but not the damage. After the damage come the
  player's map pins, `mark <x> <z> <note>` (`gt_map::Pins`, one per pin,
  at most 64, the note up to 40 characters and the rest of the line, where a
  backslash, a newline and a carriage return are written `\\`, `\n` and `\r`): read wherever
  they stand, a damaged one dropped alone, extra ones past the cap ignored; a
  save without any (every one from before) reads with none and writes back
  byte for byte. After the marks come the player's pen strokes, `stroke
  <colour> <x> <z> <x> <z>...` (`gt_map::Strokes`, one line a stroke, at most
  64 strokes, 256 points a stroke and 4096 points in all; the colour is an
  index into the pen's five inks, 0 to 4): read wherever they stand, the
  caps and the finite check re-applied, a damaged one (an unknown colour, an
  odd count of coordinates, a coordinate that is not a number, fewer than two
  points) dropped alone with a warning, extra ones past a cap cut; a save
  without any (every one from before) reads with none and writes back byte for
  byte (`a_saved_map_reads_and_writes_back_byte_for_byte`). A load sets them, a replay keeps the newest save's, and a new game has
  none. A file the game can't read (damaged, not UTF-8, no
  permission) is listed as "Unreadable save" and can't be loaded; saving
  over it still asks first.
  - **The menu** (`SaveMenu::{Closed, Load, Save}`, a top-level state): on
    the splash, once loading finishes, the load list: Continue (the newest
    readable save), every slot newest first, a "Chapter 1" replay once any
    save has finished it (from the briefing at 09:00, keeping the survey,
    the found anomalies and the finished chapters), likewise a "Chapter 4"
    (Red at the Borscht's door at 22:30, Chapter 1 behind him), New game. Each row
    shows the slot, the date and time it was written (in UTC, labeled), the game clock
    and the place (`place_at`, else "the Zone" or "Harmont"). F5 in the
    Zone (walking or paused, not dead nor in a cut scene) pauses and opens
    the save list (Save 1 to 6; a used slot asks before overwriting; a save
    goes back to where F5 was pressed, the game or the pause menu; with
    Chapter 1 under way the title warns it is saved from its start; Chapter 4's
    walk is saved from its start without the note); L in
    the pause menu opens the load list; Esc goes back to the pause menu;
    Del (or the Delete button) asks, then deletes the slot. Delete and the
    Yes/No pair are centred in the panel; the slot rows stay left-aligned.
    Up/Down (wrapping)
    and Enter or the mouse choose; a question starts on Yes, Left lights Yes
    and Right No, Enter gives the lit answer, Esc says no, the buttons
    answer as labelled and a click on a row says no. Up/Down, Del and row
    hover leave the row, the question and its lit answer unchanged until
    the question closes. The splash's list ends
    with Settings, then Quit, and a splash that failed to load quits on Enter or
    Esc. `--new` and `--continue` (the newest save)
    skip the splash's list, as does `--dump-colliders`.
  - **Loading in place** (`save/mod.rs`): `begin_load` (PostUpdate, so in
    the frame the load is chosen) sets `PendingLoad` and resumes;
    `apply_load` (`StateTransition`, right after the resume and before
    Update, so the old game runs no frame in between) writes `Respawn`, so
    every reader clears what the save replaces, and inserts `SavedProgress`;
    `restore_progress` (PostUpdate) then puts the stalker, car, carrier,
    clock, survey, found anomalies and chapters back (a save made before the
    carrier was taken parks it in its bay) and writes `SaveRestored`: the
    rescue helicopter lets go of what it holds and flies home, and a chapter
    not done berths its galosh. Anomalies found since are unfound (and rubbed
    off the map). The walk (`Walk`) is put back too, done or waiting at the door,
    `Expedition` goes `Off` and Arthur is respawned at the door
    (`end_on_restore`, `keep_arthur`). A save made while Chapter 4's walk is under
    way is taken from its start: Red at the Borscht's door, the walk not done, the
    clock's hour kept (`on_the_walk`); one made during Red's last words from the
    scene's end, Red at the hangar the next morning (`woken_after_the_walk`).
  - **The autosave** writes every 60 s of play and on quitting (`gt_save`; a
    closed window too), never while a load waits or is being put back, and
    after danger (`save/autosave.rs`): an anomaly passed within twice its radius and
    then left 30 m beyond it (a cluster counts once), the Perimeter crossed
    either way (`in_zone`), a chapter finished. The first two don't count
    while a chapter (Chapter 1, or Chapter 4's walk) is under way; a trigger
    while the stalker is dead or a
    cut scene plays is held until it ends. Any write restarts the minute.
    The minute's and the quit's saves still write during a cut scene; one
    during Chapter 1's epilogue says `chapter1 epilogue`, so it plays again.
    A stalker moved over 50 m in one frame (a respawn, a load) passed
    nothing: the watch starts over from there.
