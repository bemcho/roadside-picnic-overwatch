//! The Harmont map on M: the reference map (`assets::UI_MAP`) with a marker at
//! the stalker (or the car they drive), fog over every place they have not
//! surveyed yet, and a few birds wheeling over it. Every anomaly found is
//! pencilled on it by hand: a rough loop a few metres off and only roughly
//! its size, with its name, so the map is a guide, not a guarantee. Only the
//! stalker's own acts find one. Each Zone site's painted place wears smoke
//! until he has come within 10 m of it (`MapSiteCover`); the base map's own
//! marks -- the Meat Grinder label and lightning triangle, the quarry's
//! lettering, the Ridge's peaks and foothills -- stay painted from the start,
//! and the baked `AUTHORED_MARKS` rectangles beside `SITE_COVERS` (test only)
//! keep a cover off their ink, while `SITE_LETTERING` keeps a cover over every
//! letter of a painted name. The fog covers the pencil too, over ground not
//! surveyed.
//!
//! The overlay, its view (wheel and arrows) and the fog of war are `gt_map`'s,
//! set up here by [`add_map`]; the map's own content is hung on the crate's
//! nodes once, on entering the game ([`dress_map`]). The pins and the pen are
//! `map_pins` and `map_pen`.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::UiSystems;
use gt_map::{
    CloseFullMap, FogStyle, FullMap, FullMapChrome, FullMapFrame, FullMapKeys, FullMapOpen,
    KeySlide, Layers, MapAnchor, MapArea, MapBackground, MapHit, MapPlugin, MapStyle, MapSystems,
    MapView, OpenFullMap, SetMapBackground, SheetLayer,
};

use super::map_pen::{self, MapPen, StrokeSegment};
use super::map_pins::{self, MapDraft, MapHand, PinStroke};
use super::{MapArrows, text};
use crate::assets;
use crate::player::Player;
use crate::states::{AppState, CutScene, InGamePhase, InputCapture};
use crate::world::{
    MAP_SIZE, METERS_PER_PIXEL, MapMarks, MapStrokes, PAINTED_AT, SHEET_SIZE, SITE_COVERS,
    SitesFound, lattice_hash, sheet_pixel, sheet_world,
};
use crate::zone::{Anomaly, Found, Link, footprint_outline};

/// The map's height on screen, as a share of the window's.
const HEIGHT: f32 = 78.0;
/// Fog over unsurveyed ground: opaque near-black smoke, a shade lighter in
/// patches. Even a few percent of the bright paper would show through, since
/// the UI blends in linear light.
const FOG: [u8; 3] = [9, 10, 12];
pub(super) const FOG_SMOKE: [u8; 3] = [22, 24, 28];
const BIRDS: usize = 7;
const MARKER: f32 = 12.0;
/// The map overlay's own layer in the UI's global z order. The pause menu sits
/// at 16, the carried list at 15 and the save list at 20, so the overlay (and a
/// note lifted one layer above it, `map_pins::NOTE_LAYER`) stays under them.
pub(super) const MAP_LAYER: i32 = 10;

/// The side of the painted sheet in the world, in metres.
pub(crate) const SHEET_METRES: f32 = SHEET_SIZE.x * METERS_PER_PIXEL;
/// The world square the sheet covers, centred on the origin and seen turned
/// half round: +X (Harmont) on the left, +Z up (`world::sheet_pixel`).
pub(crate) const MAP_AREA: MapArea = MapArea {
    min: [-SHEET_METRES / 2.0; 2],
    size: SHEET_METRES,
    turned: true,
};
/// The share of the sheet the frame shows at zoom 1: the painted image.
pub(super) const SPAN: [f32; 2] = [MAP_SIZE.x / SHEET_SIZE.x, MAP_SIZE.y / SHEET_SIZE.y];
/// The most the map zooms in: a quarter of the painted map's width (and height) shows.
pub(super) const ZOOM_MAX: f32 = 4.0;
/// The most the map zooms out: the whole world fits the frame.
pub(super) const ZOOM_MIN: f32 = SPAN[1];

/// Whether the Harmont map is open (M), as a run condition for what the map covers.
pub(crate) fn map_is_open(open: Option<Res<FullMapOpen>>) -> bool {
    open.is_some()
}

/// `gt_map` set up as the Harmont map. The arrows slide it and nothing drags
/// it; the keys stay the game's (M, Esc), and the pointer is the frame's
/// rectangle, so no HUD line over it takes the map's clicks.
pub(super) fn map_plugin() -> MapPlugin {
    // The crate's dot and outline images, which this map never paints on.
    let unused = Layers { pixels: 16, dot: 1 };
    MapPlugin {
        minimap: unused,
        full_map: unused,
        zoom_max: ZOOM_MAX,
        style: MapStyle {
            backdrop: Color::srgba(0.01, 0.012, 0.015, 0.82),
            frame: Color::srgb(0.66, 0.52, 0.30),
            ..default()
        },
        full: FullMap {
            span: SPAN,
            // It opens on the painted map.
            home: Some(sheet_world(PAINTED_AT + MAP_SIZE / 2.0).to_array()),
            height: Val::Percent(HEIGHT),
            gap: 8.0,
            z: MAP_LAYER,
            keys: FullMapKeys::Pass,
            drag_pan: None,
            slide: Some(KeySlide::arrows()),
        },
        hit: MapHit::Bounds,
        fog: Some(FogStyle {
            dark: FOG,
            light: FOG_SMOKE,
            seed: 0x3F09,
        }),
        // The camera, the aim marker and the slide read the open state in the
        // frame M changes it.
        open_schedule: Update.intern(),
        ..MapPlugin::new(MAP_AREA)
    }
}

/// The slide stands down outside the running game, and while a note being typed
/// has the arrows.
pub(super) fn hold_slide(app: &mut App) {
    app.configure_sets(
        Update,
        MapSystems::Slide
            .run_if(in_state(InGamePhase::Running))
            .run_if(|draft: Res<MapDraft>| !draft.typing()),
    );
}

/// The map's wiring: the crate, the pointer and the note's keys, the toggle,
/// what is drawn on the sheet, and what ends a stroke.
pub(super) fn add_map(app: &mut App) {
    app.add_plugins(map_plugin())
        .init_resource::<MapDraft>()
        .init_resource::<MapHand>()
        .init_resource::<MapMarks>()
        .init_resource::<MapPen>()
        .init_resource::<MapStrokes>()
        .add_systems(OnEnter(AppState::InGame), dress_map)
        .add_systems(OnExit(AppState::InGame), undress_map);
    add_map_input(app);
    add_map_keys(app);
    add_map_drawing(app);
}

/// The pointer and the note's keys, before anything in `Update` reads them.
fn add_map_input(app: &mut App) {
    // Ordered after `UiSystems::Focus` as well as the input: that is where
    // `bevy_ui` writes `RelativeCursorPosition` from this frame's mouse
    // position, and the map reads the pointer through it - an order that let a
    // click land in the frame before the move would judge the pointer where it
    // was last frame (onto a swatch and off a stroke). The crate's own input,
    // the wheel's zoom, runs between the two: drags and strokes follow the view
    // as it was, presses land on the zoomed one.
    app.configure_sets(
        PreUpdate,
        MapSystems::Input.run_if(in_state(InGamePhase::Running)),
    )
    .add_systems(
        PreUpdate,
        (
            map_pins::map_follow
                .before(MapSystems::Input)
                .run_if(in_state(InGamePhase::Running)),
            map_pins::map_press
                .after(MapSystems::Input)
                .run_if(in_state(InGamePhase::Running)),
            // Drain physical digit releases even during a pause or load.
            map_pins::capture_note_keys
                .in_set(InputCapture)
                .after(map_pins::map_press),
        )
            .after(InputSystems)
            .after(UiSystems::Focus),
    );
}

/// M, then the crate's open or close, then the arrows' slide (`MapArrows`).
fn add_map_keys(app: &mut App) {
    app.add_systems(
        Update,
        toggle_map
            .in_set(MapArrows)
            .run_if(in_state(InGamePhase::Running)),
    )
    .configure_sets(
        Update,
        (
            MapSystems::Open.after(toggle_map),
            MapSystems::Slide.in_set(MapArrows),
        ),
    )
    // A cut scene has the screen, and two frames leave its own input swallow
    // (`story::cutscene::swallow_input`) behind: the frame one begins (its
    // `PreUpdate` still saw `CutScene::Off`) and the frame a paused one resumes
    // (the swallow does not run while paused). In both, M and a held arrow
    // reach `Update`, after `OnEnter(CutScene::Playing)` has asked the map to
    // close (`close_map`). Gated here, exactly the M toggle and the arrow slide
    // stand down for the whole scene -- the toggle could otherwise reopen the
    // map during it and the slide would carry a held arrow through it. The
    // crate's `MapSystems::Open` is not in the set: the close goes through.
    .configure_sets(Update, MapArrows.run_if(in_state(CutScene::Off)));
    hold_slide(app);
}

/// What is drawn on the sheet, and what ends a stroke.
fn add_map_drawing(app: &mut App) {
    app.add_systems(
        Update,
        (
            // First after the toggle: the frame the map closes commits the
            // stroke it interrupted, and Backspace takes back the last kept
            // one. Both read the open state this frame settled.
            map_pen::end_pen,
            map_pen::undo_stroke,
            update_map,
            cover_sites,
            pencil_found,
            fly_map_birds,
            map_pen::draw_strokes,
            map_pins::draw_pins,
            map_pen::draw_swatches,
        )
            .chain()
            .after(MapArrows)
            .run_if(in_state(InGamePhase::Running)),
    )
    .add_systems(
        PostUpdate,
        map_pins::place_notes
            .before(UiSystems::Layout)
            .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
    )
    .add_systems(
        OnEnter(CutScene::Playing),
        (close_map, map_pen::end_stroke_any),
    )
    // The pause menu and the death splash take the screen from the map, which
    // may still show underneath: a stroke in flight ends there, with the button
    // still down, never to be resumed by it.
    .add_systems(OnEnter(InGamePhase::Paused), map_pen::end_stroke_any)
    .add_systems(OnEnter(InGamePhase::Dead), map_pen::end_stroke_any);
}

/// A node Roadside hangs on the crate's map.
#[derive(Component)]
pub(super) struct MapDressing;

/// The pencil's loop and the player's pin, drawn once.
#[derive(Resource)]
pub(super) struct MapMarkImages {
    pencil: Handle<Image>,
    pub(super) pin: Handle<Image>,
}

/// The hint line under the map.
#[derive(Component)]
pub(super) struct MapHint;

/// The sheet's ink layer, between the fog and the birds: the player's own
/// strokes are its children, so they lie over the fog and the pencilled marks
/// and under the pins and their notes.
#[derive(Component)]
pub(super) struct MapInk;

#[derive(Component)]
pub(super) struct MapStalker;

#[derive(Component)]
pub(super) struct MapBird(usize);

/// The layer between the map and its fog that the stalker pencils on.
#[derive(Component)]
pub(super) struct MapPencils;

/// A found anomaly pencilled on the map: which, and where and how large the
/// stalker drew it, in the world's metres.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(super) struct MapPencil {
    index: u16,
    at: Vec2,
    radius: f32,
}

/// Smudged smoke over a Zone site's place on the painted map, until the
/// stalker has come within reach of the site (`SitesFound`).
#[derive(Component)]
pub(super) struct MapSiteCover(u8);

/// The name pencilled beside a mark.
#[derive(Component)]
pub(super) struct MapPencilNote;

/// Anything the pencil drew: a mark or its note, rubbed out together.
#[derive(Component, Clone)]
pub(super) struct PencilStroke;

/// How far off a stalker pencils an anomaly, in metres, and the round
/// figure he puts its size at.
const PENCIL_MISS: (f32, f32) = (3.0, 8.0);
const PENCIL_ROUNDING: f32 = 5.0;
/// A mark is never drawn smaller than this, in pixels: most footprints are
/// a few pixels across on the map.
const PENCIL_MIN: f32 = 16.0;
/// A found anomaly's name, in pixels: a shade over the pencil's own type, so
/// its keyline leaves the letters readable.
const PENCIL_NAME: f32 = 13.0;

// The map's own palette, after Okabe and Ito's colour-blind-safe set, defined
// here once for the pencil's names and the player's pins alike. It leans on
// brightness and shape, not hue: the paper is a mid-pale tan, so only a very
// dark tone reaches 7:1 against it, and the fog is near black, so only a very
// bright one does. No single tone is both (`one_tone_cannot_read_over_both`
// measures the gap), so every mark wears a bright fill and a near-black
// keyline; `ui/map_pins.rs` holds the contrast tests.

/// The near-black keyline around a bright fill, and the plate under a pin.
pub(super) const KEYLINE: [u8; 3] = [10, 10, 12];
/// The bright fill of a note and of a found anomaly's name.
pub(super) const NOTE_FILL: [u8; 3] = [245, 243, 235];
/// The player's own pin: Okabe and Ito's sky blue.
pub(super) const PIN_FILL: [u8; 3] = [86, 180, 233];

/// An sRGB triple as a UI colour.
pub(super) fn ink(rgb: [u8; 3]) -> Color {
    Color::srgb_u8(rgb[0], rgb[1], rgb[2])
}

/// The eight directions a label's keyline is stamped in: a `TextShadow` draws
/// one offset copy, so a thick outline around the fill is eight of them.
const KEYLINE_RING: [(f32, f32); 8] = [
    (-1.0, -1.0),
    (0.0, -1.0),
    (1.0, -1.0),
    (-1.0, 0.0),
    (1.0, 0.0),
    (-1.0, 1.0),
    (0.0, 1.0),
    (1.0, 1.0),
];

/// How thick a label's keyline is: about a tenth of its type, never thinner
/// than a pixel.
fn keyline_width(size: f32) -> f32 {
    (size * 0.11).max(1.0)
}

/// Spawns `content` at the world point `at` of `parent` (a layer covering the
/// sheet: the pencil's) as one readable label: the bright fill over a thick
/// dark keyline, eight offset copies of the same text (a `TextShadow` draws
/// one), so it reads over the pale paper and the black fog alike. `offset` is
/// where the label sits from its spot, in pixels. Returns the fill, the one
/// part a caller can tag further.
///
/// All nine copies share one `Node` and one anchor: the same spot and the same
/// margin, so every copy is laid out in the same available width and a long
/// note wraps on the same word in its outline as in its fill. The keyline's
/// offsets are `UiTransform` translations applied by layout, which move a node
/// without changing what it wraps at; a margin per copy would give each a
/// different width.
pub(super) fn spawn_bright_label<M: Bundle + Clone>(
    commands: &mut Commands,
    parent: Entity,
    at: Vec2,
    offset: Vec2,
    content: &str,
    size: f32,
    marked: M,
) -> Entity {
    let layout = Node {
        position_type: PositionType::Absolute,
        margin: UiRect::new(Val::Px(offset.x), Val::ZERO, Val::Px(offset.y), Val::ZERO),
        ..default()
    };
    let anchored = (marked, MapAnchor(at));
    spawn_bright_label_layout(commands, parent, layout, content, size, anchored)
}

/// The immutable keyline offset of a label copy, in logical pixels. A
/// movable label adds its placement to this rather than to last frame's
/// translation.
#[derive(Component, Clone, Copy)]
pub(super) struct LabelOffset(pub Vec2);

/// The same nine-copy label with a caller-supplied common layout.
pub(super) fn spawn_bright_label_layout<M: Bundle + Clone>(
    commands: &mut Commands,
    parent: Entity,
    layout: Node,
    content: &str,
    size: f32,
    marked: M,
) -> Entity {
    let font = TextFont {
        font_size: FontSize::Px(size),
        ..default()
    };
    let width = keyline_width(size);
    let parts = KEYLINE_RING
        .into_iter()
        .map(|(dx, dy)| ((dx, dy), KEYLINE, false))
        .chain([((0.0, 0.0), NOTE_FILL, true)]);
    let mut fill = Entity::PLACEHOLDER;
    for ((dx, dy), rgb, is_fill) in parts {
        let part = commands
            .spawn((
                marked.clone(),
                Text::new(content),
                font.clone(),
                TextColor(ink(rgb)),
                layout.clone(),
                LabelOffset(Vec2::new(dx * width, dy * width)),
                UiTransform {
                    translation: Val2::px(dx * width, dy * width),
                    ..UiTransform::IDENTITY
                },
                ChildOf(parent),
            ))
            .id();
        if is_fill {
            fill = part;
        }
    }
    fill
}

/// A baked cover rectangle (painted-image pixels) as its corners on the
/// sheet, in percent of it: the sheet carries the image's offset.
fn cover_box([x0, y0, x1, y1]: [f32; 4]) -> (Vec2, Vec2) {
    (
        (Vec2::new(x0, y0) + PAINTED_AT) / SHEET_SIZE * 100.0,
        (Vec2::new(x1, y1) + PAINTED_AT) / SHEET_SIZE * 100.0,
    )
}

/// Where a world position lies on the sheet, as a share of its width and height.
pub(super) fn on_map(at: Vec2) -> Vec2 {
    sheet_pixel(at) / SHEET_SIZE
}

/// The world position (x, z) of a point of the sheet, a share of it: the pins
/// and the pen both read the pointer through it.
pub(super) fn world_at(map_share: Vec2) -> Vec2 {
    sheet_world(map_share * SHEET_SIZE)
}

/// Where the view shows a point of the sheet (a share of it), as a share of the
/// frame.
pub(super) fn to_frame(view: MapView, share: Vec2) -> Vec2 {
    Vec2::from_array(view.to_frame(share.to_array()))
}

/// The point of the sheet (a share of it) at a place in the frame (a share of
/// the frame): the inverse of [`to_frame`].
pub(super) fn to_map(view: MapView, frame: Vec2) -> Vec2 {
    Vec2::from_array(view.to_map(frame.to_array()))
}

/// Whether the window's pointer lies on the map's frame, from the frame's
/// laid-out size and its centre on the window (physical pixels, as `bevy_ui`
/// lays them out). The frame is never rotated or scaled, so the rectangle round
/// it is its whole shape; a frame not laid out yet (a zero size) holds nothing.
/// The world's hover description gives that ground up while the map is open
/// (`ui/tooltip.rs`), so it asks this rather than reading
/// `RelativeCursorPosition`: that is written only for visible nodes, and is a
/// frame stale on the frame the map opens.
pub(crate) fn pointer_over_frame(size: Vec2, centre: Vec2, pointer: Vec2) -> bool {
    size.min_element() > 0.0 && (pointer - centre).abs().cmple(size / 2.0).all()
}

/// A node over all of its parent.
fn fill() -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    }
}

/// A line of the map's own chrome, above or below the frame.
fn label(content: &'static str, size: f32) -> impl Bundle {
    (
        MapDressing,
        Text::new(content),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(Color::srgb(0.88, 0.86, 0.80)),
    )
}

/// The crate's nodes the map's content is hung on.
type CrateNodes<'w, 's> = (
    Query<'w, 's, Entity, With<FullMapFrame>>,
    Query<'w, 's, (Entity, &'static FullMapChrome)>,
    Query<'w, 's, (Entity, &'static SheetLayer)>,
);

/// Hangs the map's content on `gt_map`'s nodes: the title and hint round the
/// frame, the pen's swatches in it, and on the sheet what lies under the fog
/// and over it; and gives the crate the painted map.
pub(super) fn dress_map(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    pen: Res<MapPen>,
    (frames, chrome, layers): CrateNodes,
    mut background: MessageWriter<SetMapBackground>,
) {
    let slot = |wanted| chrome.iter().find(|(_, slot)| **slot == wanted);
    let layer = |wanted| layers.iter().find(|(_, layer)| **layer == wanted);
    let (Ok(frame), Some((top, _)), Some((bottom, _)), Some((under_fog, _)), Some((over_fog, _))) = (
        frames.single(),
        slot(FullMapChrome::Top),
        slot(FullMapChrome::Bottom),
        layer(SheetLayer::UnderFog),
        layer(SheetLayer::OverFog),
    ) else {
        return;
    };
    commands.spawn((label(text::MAP_TITLE, 26.0), ChildOf(top)));
    commands.spawn((MapHint, label(text::MAP_HINT, 16.0), ChildOf(bottom)));
    // The pen's five colours, over the sheet, at the frame's bottom-left: a
    // click on one picks it (`map_pen`).
    commands
        .entity(frame)
        .with_children(|frame| map_pen::spawn_swatches(frame, pen.colour()));
    dress_under_fog(&mut commands, under_fog);
    dress_over_fog(&mut commands, over_fog);
    background.write(SetMapBackground(MapBackground::Image(
        server.load(assets::UI_MAP),
    )));
    commands.insert_resource(MapMarkImages {
        pencil: images.add(pencil_loop()),
        pin: images.add(pin_mark()),
    });
}

/// Under the fog: the site covers, then the pencil's layer.
fn dress_under_fog(commands: &mut Commands, layer: Entity) {
    // Each painted site (icon and name) under smoke, from the baked rectangles. The covers are
    // square-cornered: a rounded corner a few screen pixels across is a dozen map pixels, and the
    // Marsh's tight box over the end of its name (892-917, 517-534) is only 25 by 17 -- rounding it
    // would leave the letters at its corners showing, which is what the boxes are measured to hide.
    for &(index, [x0, y0, x1, y1]) in SITE_COVERS {
        let (low, high) = cover_box([x0, y0, x1, y1]);
        commands.spawn((
            MapDressing,
            MapSiteCover(index),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(low.x),
                top: Val::Percent(low.y),
                width: Val::Percent(high.x - low.x),
                height: Val::Percent(high.y - low.y),
                ..default()
            },
            BackgroundColor(Color::srgb_u8(FOG_SMOKE[0], FOG_SMOKE[1], FOG_SMOKE[2])),
            ChildOf(layer),
        ));
    }
    commands.spawn((MapDressing, MapPencils, fill(), ChildOf(layer)));
}

/// Over the fog, bottom to top: the ink, the birds and the stalker. The pins
/// join them as they are drawn (`map_pins::draw_pins`).
fn dress_over_fog(commands: &mut Commands, layer: Entity) {
    // The player's own hand, over the fog and the pencil, under the pins.
    commands.spawn((MapDressing, MapInk, fill(), ChildOf(layer)));
    for index in 0..BIRDS {
        commands.spawn((
            MapDressing,
            MapBird(index),
            Text::new(text::MAP_BIRD[0]),
            TextFont {
                font_size: FontSize::Px(15.0),
                ..default()
            },
            TextColor(Color::srgba(0.08, 0.08, 0.09, 0.85)),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ChildOf(layer),
        ));
    }
    commands.spawn((
        MapDressing,
        MapStalker,
        MapAnchor(Vec2::ZERO),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Px(MARKER),
            height: Val::Px(MARKER),
            margin: UiRect::new(
                Val::Px(-MARKER / 2.0),
                Val::ZERO,
                Val::Px(-MARKER / 2.0),
                Val::ZERO,
            ),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(Color::srgb(1.0, 0.85, 0.1)),
        BorderColor::all(Color::srgb(0.1, 0.08, 0.02)),
        ChildOf(layer),
    ));
}

/// Everything Roadside has drawn on the crate's map.
type Dressed = Or<(
    With<MapDressing>,
    With<PencilStroke>,
    With<PinStroke>,
    With<StrokeSegment>,
)>;

/// Leaving the game takes the map's content with it and closes the map.
pub(super) fn undress_map(
    mut commands: Commands,
    dressed: Query<Entity, Dressed>,
    mut close: MessageWriter<CloseFullMap>,
) {
    for entity in &dressed {
        // Some go with their parent first.
        commands.entity(entity).try_despawn();
    }
    close.write(CloseFullMap);
}

/// M opens and closes the map.
pub(super) fn toggle_map(
    keys: Res<ButtonInput<KeyCode>>,
    open: Option<Res<FullMapOpen>>,
    mut opens: MessageWriter<OpenFullMap>,
    mut closes: MessageWriter<CloseFullMap>,
) {
    if !keys.just_pressed(KeyCode::KeyM) {
        return;
    }
    if map_is_open(open) {
        closes.write(CloseFullMap);
    } else {
        opens.write(OpenFullMap);
    }
}

/// A cut scene has the screen: an open map closes.
pub(super) fn close_map(mut close: MessageWriter<CloseFullMap>) {
    close.write(CloseFullMap);
}

/// Moves the stalker's marker while the map is open.
pub(super) fn update_map(
    open: Option<Res<FullMapOpen>>,
    player: Query<&Transform, With<Player>>,
    mut marker: Query<&mut MapAnchor, With<MapStalker>>,
) {
    if open.is_none() {
        return;
    }
    if let (Ok(player), Ok(mut anchor)) = (player.single(), marker.single_mut()) {
        anchor.set_if_neq(MapAnchor(player.translation.xz()));
    }
}

/// Shows the smoke over the sites the stalker has not come near, and lifts
/// it from those they have.
pub(super) fn cover_sites(
    found: Option<Res<SitesFound>>,
    mut covers: Query<(&MapSiteCover, &mut Visibility)>,
) {
    let Some(found) = found else {
        return;
    };
    for (cover, mut visibility) in &mut covers {
        let wanted = if found.0.contains(&cover.0) {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        visibility.set_if_neq(wanted);
    }
}

/// Where a stalker pencils anomaly `index` lying at `at`, `radius` across:
/// a few metres off, and its size rounded loosely, never the exact
/// footprint. The same every time for the same anomaly.
fn pencil_mark(index: u16, at: Vec2, radius: f32) -> (Vec2, f32) {
    let seed = i32::from(index);
    let angle = lattice_hash(seed, 0, 91) * TAU;
    let (near, far) = PENCIL_MISS;
    let miss = near + (far - near) * lattice_hash(seed, 0, 92);
    let guess = radius * (0.8 + 0.5 * lattice_hash(seed, 0, 93));
    let mut loose = ((guess / PENCIL_ROUNDING).round() * PENCIL_ROUNDING).max(PENCIL_ROUNDING);
    if (loose - radius).abs() < 0.5 {
        loose += PENCIL_ROUNDING;
    }
    (at + Vec2::from_angle(angle) * miss, loose)
}

/// Presses the pencil at (`x`, `y`) on a square RGBA image `size` texels
/// across: a soft dot of `rgb`, darker where `press` is near 1.
fn stamp(data: &mut [u8], size: usize, (x, y): (f32, f32), press: f32, rgb: [u8; 3]) {
    for py in (y as usize).saturating_sub(2)..(y as usize + 3).min(size) {
        for px in (x as usize).saturating_sub(2)..(x as usize + 3).min(size) {
            let near = Vec2::new(px as f32 + 0.5 - x, py as f32 + 0.5 - y).length();
            let alpha = (press * (1.0 - near / 1.6)).clamp(0.0, 1.0);
            let texel = &mut data[(py * size + px) * 4..][..4];
            texel[..3].copy_from_slice(&rgb);
            texel[3] = texel[3].max((alpha * 255.0) as u8);
        }
    }
}

fn square_image(size: usize, data: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width: size as u32,
            height: size as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// A pencil loop drawn by hand, made once: a wobbly ring, a little squashed,
/// that overshoots where it began and is darker where the pencil pressed.
fn pencil_loop() -> Image {
    const SIZE: usize = 64;
    let mut data = vec![0u8; SIZE * SIZE * 4];
    let middle = SIZE as f32 / 2.0;
    for step in 0..480 {
        let t = step as f32 / 480.0 * 1.15;
        let angle = t * TAU + 0.6;
        let reach = middle
            * (0.78 + 0.07 * (3.0 * angle).sin() + 0.04 * (7.0 * angle + 1.0).sin() + 0.05 * t);
        let at = (
            middle + angle.cos() * reach,
            middle + angle.sin() * reach * 0.9,
        );
        let press = 0.55 + 0.45 * (t * 9.0).sin().abs();
        stamp(&mut data, SIZE, at, press, [40, 38, 35]);
    }
    square_image(SIZE, data)
}

/// The player's own pin, made once: a sky-blue cross on a near-black diamond
/// plate. The diamond says pin by its shape as well as its colour: nothing
/// else on the map wears one (the stalker's marker is a filled disc, the
/// stalker's finds are wobbly pencil ovals), and the plate is what carries the
/// pin over the pale paper, where even a bright fill is only a faint tint.
fn pin_mark() -> Image {
    const SIZE: usize = 32;
    /// The plate's half-diagonal, in texels: room for the cross, clear of the
    /// texture's edge.
    const HALF: f32 = 14.0;
    /// How thick the cross's strokes are, in texels, and how finely they are
    /// walked: a hand's wobble, not a line drawing.
    const RADIUS: f32 = 1.4;
    const STEPS: usize = 200;

    /// Blends the fill into one texel of the plate at `cover`; a texel off the
    /// plate stays clear, so the cross never spills past the diamond.
    fn blend(data: &mut [u8], size: usize, (x, y): (usize, usize), cover: f32, rgb: [u8; 3]) {
        let texel = &mut data[(y * size + x) * 4..][..4];
        if texel[3] == 0 {
            return;
        }
        for (channel, &over) in rgb.iter().enumerate() {
            let under = texel[channel] as f32;
            texel[channel] = (over as f32 * cover + under * (1.0 - cover)) as u8;
        }
        texel[3] = texel[3].max((cover * 255.0) as u8);
    }

    let mut data = vec![0u8; SIZE * SIZE * 4];
    let middle = SIZE as f32 / 2.0;
    for spot in 0..SIZE * SIZE {
        let (px, py) = ((spot % SIZE) as f32 + 0.5, (spot / SIZE) as f32 + 0.5);
        let cover = (HALF + 0.5 - ((px - middle).abs() + (py - middle).abs())).clamp(0.0, 1.0);
        if cover == 0.0 {
            continue;
        }
        let texel = &mut data[spot * 4..][..4];
        texel[..3].copy_from_slice(&KEYLINE);
        texel[3] = (cover * 255.0) as u8;
    }
    let span = RADIUS.ceil() as usize + 1;
    for (from, to) in [((10.0, 11.0), (22.0, 21.0)), ((22.0, 11.0), (10.0, 21.0))] {
        for step in 0..STEPS {
            let t = step as f32 / STEPS as f32 * 1.04 - 0.02;
            let wobble = (t * 11.0).sin() * 0.5;
            let at = (
                from.0 + (to.0 - from.0) * t + wobble,
                from.1 + (to.1 - from.1) * t - wobble,
            );
            for py in (at.1 as usize).saturating_sub(span)..SIZE.min(at.1 as usize + span + 1) {
                for px in (at.0 as usize).saturating_sub(span)..SIZE.min(at.0 as usize + span + 1) {
                    let near = Vec2::new(px as f32 + 0.5 - at.0, py as f32 + 0.5 - at.1).length();
                    let cover = (RADIUS + 0.5 - near).clamp(0.0, 1.0);
                    if cover > 0.0 {
                        blend(&mut data, SIZE, (px, py), cover, PIN_FILL);
                    }
                }
            }
        }
    }
    square_image(SIZE, data)
}

/// A found anomaly as the pencil needs it: what, where, and a bolt's partner.
type Pencilled = (&'static Anomaly, &'static Transform, Option<&'static Link>);

/// Pencils every found anomaly on the map as it opens or the finds change,
/// and rubs out those a load has unfound.
pub(super) fn pencil_found(
    mut commands: Commands,
    open: Option<Res<FullMapOpen>>,
    (layers, images): (Query<Entity, With<MapPencils>>, Option<Res<MapMarkImages>>),
    drawn: Query<Entity, With<PencilStroke>>,
    found: Query<Pencilled, With<Found>>,
    newly: Query<(), Added<Found>>,
    mut unfound: RemovedComponents<Found>,
) {
    let lost = unfound.read().count() > 0;
    let (Some(open), Some(images), Ok(layer)) = (open, images, layers.single()) else {
        return;
    };
    if !(open.is_added() || lost || !newly.is_empty()) {
        return;
    }
    for mark in &drawn {
        commands.entity(mark).despawn();
    }
    for (anomaly, pose, link) in &found {
        let at = pose.translation.xz();
        let outline = footprint_outline(anomaly, link.map(|link| link.0 - at), 16);
        let middle = outline.iter().sum::<Vec2>() / outline.len().max(1) as f32;
        let reach = outline
            .iter()
            .map(|p| p.distance(middle))
            .fold(0.0, f32::max);
        let (mark, radius) = pencil_mark(anomaly.index, at + middle, reach);
        let across = 2.0 * radius / SHEET_METRES * 100.0;
        commands.spawn((
            PencilStroke,
            MapPencil {
                index: anomaly.index,
                at: mark,
                radius,
            },
            ImageNode::new(images.pencil.clone()),
            MapAnchor(mark),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(across),
                min_width: Val::Px(PENCIL_MIN),
                aspect_ratio: Some(1.0),
                ..default()
            },
            UiTransform {
                translation: Val2::percent(-50.0, -50.0),
                rotation: Rot2::radians(lattice_hash(i32::from(anomaly.index), 0, 94) * TAU),
                ..UiTransform::IDENTITY
            },
            ChildOf(layer),
        ));
        let fill = spawn_bright_label(
            &mut commands,
            layer,
            mark,
            Vec2::new(PENCIL_MIN * 0.6, -6.0),
            text::ANOMALY_NAMES[anomaly.kind as usize],
            PENCIL_NAME,
            PencilStroke,
        );
        commands.entity(fill).insert(MapPencilNote);
    }
}

/// Where bird `index` flies over the painted map at `seconds`, as a share of
/// its size, and whether its wings are up: slow loops spread over the map.
fn bird_at(index: usize, seconds: f32) -> (Vec2, bool) {
    let spread = index as f32 * 2.399_963;
    let center = Vec2::new(0.5 + 0.3 * spread.cos(), 0.5 + 0.28 * (spread * 1.7).sin());
    let angle = seconds * (0.10 + 0.03 * (index % 3) as f32) + spread;
    let at = center + Vec2::new(0.2 * angle.cos(), 0.14 * (2.0 * angle).sin());
    let wings_up = (seconds * 2.6 + index as f32 * 0.37).fract() < 0.5;
    (at.clamp(Vec2::splat(0.02), Vec2::splat(0.97)), wings_up)
}

pub(super) fn fly_map_birds(time: Res<Time>, mut birds: Query<(&MapBird, &mut Node, &mut Text)>) {
    for (bird, mut node, mut glyph) in &mut birds {
        let (over_painted, wings_up) = bird_at(bird.0, time.elapsed_secs());
        // The birds circle over the painted map, not the plain extension.
        let at = (PAINTED_AT + over_painted * MAP_SIZE) / SHEET_SIZE;
        node.left = Val::Percent(at.x * 100.0);
        node.top = Val::Percent(at.y * 100.0);
        let shown = text::MAP_BIRD[usize::from(!wings_up)];
        if glyph.0 != shown {
            glyph.0 = shown.to_string();
        }
    }
}

/// What `gt_map`'s systems read, for a test app without the input, picking and
/// focus plugins; the wheel's pixels to a line as the game's camera sets them.
#[cfg(test)]
pub(super) fn add_map_needs(app: &mut App) {
    use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollPixelsPerLine};

    let mut wheel = MouseScrollPixelsPerLine::default();
    *wheel = 40.0;
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<AccumulatedMouseScroll>()
        .init_resource::<bevy::picking::hover::HoverMap>()
        .init_resource::<bevy::input_focus::InputFocus>()
        .insert_resource(wheel);
}

#[cfg(test)]
mod tests {
    use bevy::input::mouse::MouseScrollPixelsPerLine;
    use gt_map::MapFogLayer;

    use super::*;
    use crate::player::PlayerPlugin;
    use crate::world::{Explored, SURVEY_CELL, SURVEY_RANGE, map, new_survey, survey_from_cells};

    /// The fog's texels across: one per survey cell across the sheet.
    const FOG_SIDE: u32 = 108;

    /// The fog `gt_map` paints over `survey` on the opened map: its side and
    /// its bytes.
    fn crate_fog(survey: Explored) -> (u32, Vec<u8>) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        add_map_needs(&mut app);
        app.add_plugins(map_plugin()).insert_resource(survey);
        app.update();
        app.world_mut().write_message(OpenFullMap);
        app.update();
        let world = app.world_mut();
        let fog = world
            .query_filtered::<&ImageNode, With<MapFogLayer>>()
            .single(world)
            .expect("the fog")
            .image
            .clone();
        let images = world.resource::<Assets<Image>>();
        let image = images.get(&fog).expect("the fog's image");
        (image.width(), image.data.clone().expect("its bytes"))
    }

    /// Whether the fog's texel over a world point is smoke (255) or clear (0).
    fn alpha(data: &[u8], at: Vec2) -> u8 {
        let cell = (on_map(at) * FOG_SIDE as f32).as_uvec2();
        data[((cell.y * FOG_SIDE + cell.x) * 4 + 3) as usize]
    }

    #[test]
    fn a_pointer_lies_on_the_frame_only_inside_its_laid_out_rectangle() {
        let size = Vec2::new(1030.0, 620.0);
        let centre = Vec2::new(640.0, 360.0);
        // The middle, and a pixel inside every corner.
        assert!(pointer_over_frame(size, centre, centre));
        for inside in [
            centre + Vec2::new(-size.x / 2.0 + 1.0, -size.y / 2.0 + 1.0),
            centre + Vec2::new(size.x / 2.0 - 1.0, -size.y / 2.0 + 1.0),
            centre + Vec2::new(-size.x / 2.0 + 1.0, size.y / 2.0 - 1.0),
            centre + Vec2::new(size.x / 2.0 - 1.0, size.y / 2.0 - 1.0),
        ] {
            assert!(
                pointer_over_frame(size, centre, inside),
                "{inside} is on it"
            );
        }
        // A pixel beyond any edge is the world's again.
        for outside in [
            centre + Vec2::new(-size.x / 2.0 - 1.0, 0.0),
            centre + Vec2::new(size.x / 2.0 + 1.0, 0.0),
            centre + Vec2::new(0.0, -size.y / 2.0 - 1.0),
            centre + Vec2::new(0.0, size.y / 2.0 + 1.0),
        ] {
            assert!(
                !pointer_over_frame(size, centre, outside),
                "{outside} is off it"
            );
        }
        // A frame `bevy_ui` has not laid out yet covers no pointer at all.
        assert!(!pointer_over_frame(Vec2::ZERO, centre, centre));
    }

    #[test]
    fn the_map_projection_round_trips_and_spans_the_sheet() {
        for at in [
            Vec2::ZERO,
            Vec2::new(840.0, -113.0),
            Vec2::new(-1500.0, 600.0),
            Vec2::new(-1700.0, 1700.0),
        ] {
            let pixel = sheet_pixel(at);
            assert!(sheet_world(pixel).distance(at) < 1e-3);
            assert!(on_map(at).min_element() > 0.0 && on_map(at).max_element() < 1.0);
        }
        assert_eq!(on_map(Vec2::ZERO), Vec2::splat(0.5));
        // The painted image's corners keep their place on the sheet.
        assert_eq!(on_map(map(0.0, 0.0)), PAINTED_AT / SHEET_SIZE);
        assert_eq!(
            on_map(map(MAP_SIZE.x, MAP_SIZE.y)),
            (PAINTED_AT + MAP_SIZE) / SHEET_SIZE
        );
    }

    #[test]
    fn the_fog_covers_the_whole_sheet_one_texel_per_survey_cell() {
        let (side, _) = crate_fog(new_survey());
        assert_eq!(side, FOG_SIDE);
        // Covers the sheet to within the f32 noise of 1440 * 2.4.
        assert!(side as f32 * SURVEY_CELL >= SHEET_METRES - 0.01);
    }

    #[test]
    fn fog_lifts_only_over_surveyed_ground() {
        let mut explored = new_survey();
        explored.reveal_around([840.0, -113.0], SURVEY_RANGE);
        let (_, data) = crate_fog(explored);
        assert_eq!(alpha(&data, Vec2::new(840.0, -113.0)), 0);
        assert_eq!(
            alpha(&data, Vec2::new(-1200.0, 400.0)),
            255,
            "the smoke hides the map"
        );
    }

    /// The fog as the game painted it before it moved to `gt_map`.
    fn old_fog(explored: &Explored) -> Vec<u8> {
        let size = UVec2::splat(FOG_SIDE);
        let mut data = vec![0; (size.x * size.y * 4) as usize];
        for (index, texel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let cell = UVec2::new(index as u32 % size.x, index as u32 / size.x);
            let pixel = (cell.as_vec2() + 0.5) / size.as_vec2() * SHEET_SIZE;
            let patch = lattice_hash(cell.x as i32, cell.y as i32, 0x3F09);
            let alpha = if explored.contains(sheet_world(pixel).to_array()) {
                0
            } else {
                255
            };
            let shade = |channel: usize| {
                let (dark, light) = (FOG[channel] as f32, FOG_SMOKE[channel] as f32);
                (dark + (light - dark) * patch * patch) as u8
            };
            *texel = [shade(0), shade(1), shade(2), alpha];
        }
        data
    }

    #[test]
    fn the_crates_fog_is_the_old_fog() {
        let mut explored = new_survey();
        for at in [[-500.0, 0.0], [-900.0, 300.0], [-1300.0, -200.0]] {
            explored.reveal_around(at, SURVEY_RANGE);
        }
        let old = old_fog(&explored);
        assert_eq!(crate_fog(explored), (FOG_SIDE, old));
    }

    #[test]
    fn the_crates_area_is_the_sheet() {
        for index in 0..15 * 15 {
            let at = Vec2::new((index % 15) as f32, (index / 15) as f32) / 14.0 * 3600.0
                - Vec2::splat(1800.0);
            let share = Vec2::from_array(MAP_AREA.to_share(at.to_array()));
            assert!(
                (share * SHEET_SIZE - sheet_pixel(at)).abs().max_element() < 1e-3,
                "{at} on the sheet"
            );
            let back = Vec2::from_array(MAP_AREA.to_world(share.to_array()));
            assert!(back.distance(at) < 1e-3, "{at} from the crate");
            assert!(world_at(share).distance(at) < 1e-3, "{at} from the pins");
        }
    }

    #[test]
    fn the_crate_is_configured_with_roadsides_values() {
        let plugin = map_plugin();
        assert_eq!(plugin.area, MAP_AREA);
        assert_eq!(plugin.zoom_max, 4.0);
        assert_eq!(
            plugin.full,
            FullMap {
                span: [1408.0 / 1440.0, 768.0 / 1440.0],
                home: Some([2.4, -2.4]),
                drag_pan: None,
                height: Val::Percent(78.0),
                gap: 8.0,
                z: 10,
                keys: FullMapKeys::Pass,
                // Half the visible sheet a second, three times that with Shift.
                slide: Some(KeySlide {
                    left: KeyCode::ArrowLeft,
                    right: KeyCode::ArrowRight,
                    up: KeyCode::ArrowUp,
                    down: KeyCode::ArrowDown,
                    fast: [KeyCode::ShiftLeft, KeyCode::ShiftRight],
                    per_second: 0.5,
                    fast_times: 3.0,
                    max_step: 0.1,
                }),
            }
        );
        assert_eq!(plugin.hit, MapHit::Bounds);
        assert_eq!(
            plugin.fog,
            Some(FogStyle {
                dark: [9, 10, 12],
                light: [22, 24, 28],
                seed: 0x3F09,
            })
        );
        assert_eq!(plugin.open_schedule, Update.intern());
        assert_eq!(plugin.validate(), Ok(()));
    }

    /// The map zooms by the wheel resource the player's camera sets; the map's
    /// test apps set their own (`add_map_needs`).
    #[test]
    fn the_map_and_the_camera_take_40_pixels_to_a_wheel_notch() {
        let pixels = |app: &App| **app.world().resource::<MouseScrollPixelsPerLine>();
        let mut map = App::new();
        add_map_needs(&mut map);
        let mut game = App::new();
        game.add_plugins(PlayerPlugin);
        assert_eq!(pixels(&map), 40.0, "the map's tests");
        assert_eq!(pixels(&game), 40.0, "the camera");
    }

    #[test]
    fn the_map_opens_on_the_painted_map_filling_the_frame() {
        let view = map_plugin().home_view();
        assert_eq!(view.zoom, 1.0);
        let frame = |share: Vec2| Vec2::from_array(view.to_frame(share.to_array()));
        let (low, high) = (
            PAINTED_AT / SHEET_SIZE,
            (PAINTED_AT + MAP_SIZE) / SHEET_SIZE,
        );
        assert!(frame(low).abs().max_element() < 1e-4, "top left");
        assert!((frame(high) - Vec2::ONE).abs().max_element() < 1e-4);
        assert_eq!(view, view.on_map(), "the home view is a legal view");
    }

    #[test]
    fn the_widest_view_holds_the_whole_world_and_the_closest_a_quarter_of_the_painted_map() {
        const EDGE: [f32; 2] = [0.9, 0.2];
        let mut view: MapView = map_plugin().home_view().zoomed(-50.0, EDGE, ZOOM_MAX);
        assert_eq!(view.zoom, ZOOM_MIN, "no zooming out past the whole world");
        let (low, high) = (view.to_frame([0.0; 2]), view.to_frame([1.0; 2]));
        assert!(
            (low[1] - 0.0).abs() < 1e-4 && (high[1] - 1.0).abs() < 1e-4,
            "fits the height"
        );
        assert!(
            low[0] > 0.0 && high[0] < 1.0,
            "narrower than the frame, centred"
        );
        assert!((low[0] + high[0] - 1.0).abs() < 1e-4);
        for _ in 0..50 {
            view = view.zoomed(1.0, EDGE, ZOOM_MAX);
        }
        assert_eq!(view.zoom, ZOOM_MAX);
        let (low, high) = (
            Vec2::from_array(view.to_map([0.0; 2])),
            Vec2::from_array(view.to_map([1.0; 2])),
        );
        let quarter = Vec2::from_array(SPAN) / 4.0;
        assert!((high - low - quarter).abs().max_element() < 1e-5);
        assert!(low.min_element() >= -1e-5 && high.max_element() <= 1.0 + 1e-5);
    }

    #[test]
    fn an_old_save_loads_into_the_larger_sheet_and_shows_what_it_showed() {
        // The survey already spanned the whole world, so a save written
        // before the sheet grew restores to the same fog, and the extension
        // beyond the painted frame follows the same rule: Harmont's side
        // (east of the Perimeter) clear, the Zone's black until surveyed.
        let mut seen = new_survey();
        seen.reveal_around([-600.0, 40.0], SURVEY_RANGE);
        let saved: Vec<bool> = seen.cells().collect();
        // What a save written before the sheet grew holds: 108 x 108 cells.
        assert_eq!(saved.len(), 108 * 108);
        let restored = survey_from_cells(saved).expect("an old save's survey");
        let (_, data) = crate_fog(restored);
        assert_eq!(crate_fog(seen).1, data);
        assert_eq!(alpha(&data, Vec2::new(-600.0, 40.0)), 0, "what it surveyed");
        assert_eq!(
            alpha(&data, Vec2::new(1500.0, 1600.0)),
            0,
            "Harmont north of the painted frame"
        );
        assert_eq!(
            alpha(&data, Vec2::new(-1500.0, 1600.0)),
            255,
            "the Zone's far corner"
        );
    }

    #[test]
    fn a_site_cover_lies_where_the_painted_site_lies_on_the_sheet() {
        for &(index, rect) in SITE_COVERS {
            let (low, high) = cover_box(rect);
            let (top_left, bottom_right) = (
                on_map(map(rect[0], rect[1])) * 100.0,
                on_map(map(rect[2], rect[3])) * 100.0,
            );
            assert!(low.distance(top_left) < 1e-3, "cover {index} corner");
            assert!(high.distance(bottom_right) < 1e-3, "cover {index} corner");
        }
    }

    #[test]
    // A stalker pencils an anomaly a few metres off and only roughly its size.
    fn a_pencil_mark_is_a_guide_not_a_guarantee() {
        for index in 0..300u16 {
            let at = Vec2::new(index as f32 * 7.3 - 900.0, 40.0);
            for radius in [1.0, 3.0, 4.5, 10.0, 12.0, 25.0] {
                let (mark, loose) = pencil_mark(index, at, radius);
                let off = mark.distance(at);
                assert!((2.999..=8.001).contains(&off), "{off} m off");
                assert!((loose - radius).abs() >= 0.5, "never the exact footprint");
                assert_eq!(loose % PENCIL_ROUNDING, 0.0, "a round figure: {loose}");
                assert_eq!(
                    pencil_mark(index, at, radius),
                    (mark, loose),
                    "the same each time"
                );
            }
        }
    }

    #[test]
    fn found_anomalies_are_pencilled_and_rubbed_out_when_unfound() {
        use crate::zone::AnomalyKind;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, pencil_found);
        app.insert_resource(FullMapOpen)
            .insert_resource(MapMarkImages {
                pencil: Handle::default(),
                pin: Handle::default(),
            });
        let world = app.world_mut();
        world.spawn(MapPencils);
        let at = Vec2::new(-500.0, 40.0);
        let found = world
            .spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, 5),
                Transform::from_translation(at.extend(3.0).xzy()),
                Found,
            ))
            .id();
        world.spawn((
            Anomaly::new(AnomalyKind::HeatPatch, 6),
            Transform::default(),
        ));
        let marks = |app: &mut App| {
            let world = app.world_mut();
            let notes = world.query::<&MapPencilNote>().iter(world).count();
            let marks: Vec<MapPencil> = world.query::<&MapPencil>().iter(world).copied().collect();
            assert_eq!(notes, marks.len(), "each mark has its name");
            marks
        };
        app.update();
        let first = marks(&mut app);
        assert_eq!(first.len(), 1, "only the found one");
        assert_eq!(first[0].index, 5);
        let off = first[0].at.distance(at);
        assert!((2.999..=8.001).contains(&off), "{off} m off");
        app.world_mut().entity_mut(found).remove::<Found>();
        app.update();
        assert!(
            marks(&mut app).is_empty(),
            "a load that unfinds it rubs it out"
        );
        app.world_mut().entity_mut(found).insert(Found);
        app.update();
        assert_eq!(marks(&mut app), first, "pencilled again just where it was");
    }

    #[test]
    fn every_copy_of_a_label_lays_out_the_same_so_no_copy_wraps_alone() {
        // The outline is nine copies of one text. Each must be laid out in the
        // same available width, or a note near a wrapping threshold wraps
        // differently per copy and the outline drifts off its fill; the copies
        // are moved by UI transforms, which change nothing they wrap
        // at.
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let parent = app.world_mut().spawn_empty().id();
        let size = PENCIL_NAME;
        app.world_mut()
            .run_system_once(move |mut commands: Commands| {
                spawn_bright_label(
                    &mut commands,
                    parent,
                    Vec2::new(72.0, 31.0),
                    Vec2::new(13.0, -10.0),
                    "a forty character note along the paper edge ok",
                    size,
                    (),
                );
            })
            .expect("spawns the label");
        app.world_mut().flush();
        let world = app.world_mut();
        let parts = world
            .query_filtered::<(&Node, &UiTransform), With<Text>>()
            .iter(world)
            .map(|(node, transform)| (node.clone(), *transform))
            .collect::<Vec<_>>();
        assert_eq!(parts.len(), KEYLINE_RING.len() + 1, "a ring and a fill");
        let layout = parts[0].0.clone();
        for (node, _) in &parts {
            assert_eq!(*node, layout, "every copy shares one layout");
        }
        let width = keyline_width(size);
        let offsets = parts
            .iter()
            .map(|(_, transform)| transform.translation)
            .collect::<Vec<_>>();
        assert!(
            offsets.contains(&Val2::ZERO),
            "the fill sits at the label's own spot"
        );
        for (index, offset) in offsets.iter().enumerate() {
            for later in offsets.iter().skip(index + 1) {
                assert_ne!(offset, later, "each copy is offset its own way");
            }
            for axis in [offset.x, offset.y] {
                match axis {
                    Val::Px(px) => assert!(
                        px.abs() <= width + 1e-4,
                        "a copy {px} px out, past the {width} px keyline"
                    ),
                    other => panic!("an offset in {other:?}, not in pixels"),
                }
            }
        }
    }

    #[test]
    fn the_pin_wears_a_diamond_plate_so_shape_says_pin_and_not_only_hue() {
        const SIZE: usize = 32;
        const HALF: f32 = 14.0;
        let image = pin_mark();
        let data = image.data.expect("the pin's pixels");
        let middle = SIZE as f32 / 2.0;
        let (mut keyline, mut fill, mut off_plate) = (0usize, 0usize, 0usize);
        for py in 0..SIZE {
            for px in 0..SIZE {
                let texel = &data[(py * SIZE + px) * 4..][..4];
                if texel[3] == 0 {
                    continue;
                }
                let (dx, dy) = (px as f32 + 0.5 - middle, py as f32 + 0.5 - middle);
                if dx.abs() + dy.abs() > HALF + 0.5 {
                    off_plate += 1;
                }
                if texel[..3] == KEYLINE {
                    keyline += 1;
                } else if texel[..3] == PIN_FILL {
                    fill += 1;
                }
            }
        }
        assert_eq!(off_plate, 0, "the silhouette is a diamond, not a cross");
        assert!(keyline > 150, "a plate of the keyline: {keyline} texels");
        assert!(fill > 30, "a cross of the fill over it: {fill} texels");
    }

    #[test]
    fn birds_stay_over_the_painted_map() {
        for index in 0..BIRDS {
            for step in 0..400 {
                let (at, _) = bird_at(index, step as f32 * 0.7);
                assert!(at.min_element() >= 0.0 && at.max_element() <= 1.0);
            }
        }
    }
}
