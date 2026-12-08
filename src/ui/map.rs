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
//! The fog is a small texture, one texel per survey cell, stretched over the
//! map; linear filtering softens its edges. It is redrawn only when the map
//! opens or the survey grows.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::RelativeCursorPosition;

use super::map_pen;
use super::text;
use crate::assets;
use crate::player::Player;
use crate::world::{
    Explored, MAP_SIZE, METERS_PER_PIXEL, PAINTED_AT, SHEET_SIZE, SITE_COVERS, SURVEY_CELL,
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

#[derive(Component)]
pub(crate) struct MapOverlay;

/// Whether the Harmont map is open (M), as a run condition for what the map covers.
pub(crate) fn map_is_open(maps: Query<&Visibility, With<MapOverlay>>) -> bool {
    maps.iter()
        .any(|visibility| *visibility != Visibility::Hidden)
}

/// The window the map shows through: it clips the sheet and reads the pointer.
#[derive(Component)]
pub(super) struct MapFrame;

/// The map as one sheet inside the frame, scaled and slid by `MapView` so
/// that everything on it (the fog, the pencil loops, the birds, the pins)
/// stays aligned. It holds the pencilled pin's image.
#[derive(Component)]
pub(super) struct MapSheet(pub Handle<Image>);

/// The hint line under the map.
#[derive(Component)]
pub(super) struct MapHint;

#[derive(Component)]
pub(super) struct MapFog;

/// The sheet's ink layer, between the fog and the birds: the player's own
/// strokes are its children, so they lie over the fog and the pencilled marks
/// and under the pins and their notes.
#[derive(Component)]
pub(super) struct MapInk;

#[derive(Component)]
pub(super) struct MapStalker;

#[derive(Component)]
pub(super) struct MapBird(usize);

/// The layer between the map and its fog that the stalker pencils on, and
/// his pencil loop.
#[derive(Component)]
pub(super) struct MapPencils(Handle<Image>);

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

/// Spawns `content` at `spot` (percent of `parent`, which must be a sized
/// layer: the sheet or the pencil layer) as one readable label: the bright
/// fill over a thick dark keyline, eight offset copies of the same text (a
/// `TextShadow` draws one), so it reads over the pale paper and the black fog
/// alike. `offset` is where the label sits from its spot, in pixels. Returns
/// the fill, the one part a caller can tag further.
///
/// All nine copies share one `Node`: the same spot and the same margin, so
/// every copy is laid out in the same available width and a long note wraps on
/// the same word in its outline as in its fill. The keyline's offsets are
/// `UiTransform` translations applied by layout, which move a node without changing
/// what it wraps at; a margin per copy would give each a different width.
pub(super) fn spawn_bright_label<M: Bundle + Clone>(
    commands: &mut Commands,
    parent: Entity,
    spot: Vec2,
    offset: Vec2,
    content: &str,
    size: f32,
    marked: M,
) -> Entity {
    let layout = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(spot.x),
        top: Val::Percent(spot.y),
        margin: UiRect::new(Val::Px(offset.x), Val::ZERO, Val::Px(offset.y), Val::ZERO),
        ..default()
    };
    spawn_bright_label_layout(commands, parent, layout, content, size, marked)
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

/// The fog texture's size: one texel per survey cell across the sheet. The sheet is exactly
/// 108 cells wide, but `1440 * 2.4f32` rounds a hair above 3456 m, and a plain `ceil` would
/// make a 109th texel and so shrink every texel to 31.7 m, a cell of drift at the far edge.
fn fog_size() -> UVec2 {
    (SHEET_SIZE * METERS_PER_PIXEL / SURVEY_CELL - Vec2::splat(1e-3))
        .ceil()
        .as_uvec2()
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

pub(super) fn spawn_map(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    pen: Res<map_pen::MapPen>,
) {
    let size = fog_size();
    let mut fog = Image::new_fill(
        Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    fog.sampler = ImageSampler::linear();
    let fog = images.add(fog);
    let pencil = images.add(pencil_loop());
    let pin = images.add(pin_mark());
    let fill = Node {
        position_type: PositionType::Absolute,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    };
    let label = |content: &'static str, size: f32| {
        (
            Text::new(content),
            TextFont {
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(Color::srgb(0.88, 0.86, 0.80)),
        )
    };
    commands
        .spawn((
            MapOverlay,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(8.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.01, 0.012, 0.015, 0.82)),
            GlobalZIndex(MAP_LAYER),
            Visibility::Hidden,
        ))
        .with_children(|overlay| {
            overlay.spawn(label(text::MAP_TITLE, 26.0));
            overlay
                .spawn((
                    MapFrame,
                    RelativeCursorPosition::default(),
                    Node {
                        height: Val::Percent(HEIGHT),
                        aspect_ratio: Some(MAP_SIZE.x / MAP_SIZE.y),
                        border: UiRect::all(Val::Px(2.0)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BorderColor::all(Color::srgb(0.66, 0.52, 0.30)),
                ))
                .with_children(|frame| {
                    frame
                        .spawn((MapSheet(pin), fill.clone()))
                        .with_children(|sheet| spawn_sheet(sheet, &fill, &server, pencil, fog));
                    // The pen's five colours, over the sheet, at the frame's
                    // bottom-left: a click on one picks it (`map_pen`).
                    map_pen::spawn_swatches(frame, pen.colour());
                });
            overlay.spawn((MapHint, label(text::MAP_HINT, 16.0)));
        });
}

/// What lies on the sheet, bottom to top: the map, the pencil's layer, the
/// fog, the birds and the stalker.
fn spawn_sheet(
    sheet: &mut ChildSpawnerCommands,
    fill: &Node,
    server: &AssetServer,
    pencil: Handle<Image>,
    fog: Handle<Image>,
) {
    let stretched = |image| ImageNode {
        image_mode: NodeImageMode::Stretch,
        ..ImageNode::new(image)
    };
    sheet.spawn((fill.clone(), stretched(server.load(assets::UI_MAP))));
    // Each painted site (icon and name) under smoke, from the baked rectangles. The covers are
    // square-cornered: a rounded corner a few screen pixels across is a dozen map pixels, and the
    // Marsh's tight box over the end of its name (892-917, 517-534) is only 25 by 17 -- rounding it
    // would leave the letters at its corners showing, which is what the boxes are measured to hide.
    for &(index, [x0, y0, x1, y1]) in SITE_COVERS {
        let (low, high) = cover_box([x0, y0, x1, y1]);
        sheet.spawn((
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
        ));
    }
    sheet.spawn((MapPencils(pencil), fill.clone()));
    sheet.spawn((MapFog, fill.clone(), stretched(fog)));
    // The player's own hand, over the fog and the pencil, under the pins.
    sheet.spawn((MapInk, fill.clone()));
    for index in 0..BIRDS {
        sheet.spawn((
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
        ));
    }
    sheet.spawn((
        MapStalker,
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
    ));
}

pub(super) fn despawn_map(mut commands: Commands, maps: Query<Entity, With<MapOverlay>>) {
    for map in &maps {
        commands.entity(map).despawn();
    }
}

/// M opens and closes the map.
pub(super) fn toggle_map(
    keys: Res<ButtonInput<KeyCode>>,
    mut maps: Query<&mut Visibility, With<MapOverlay>>,
) {
    if !keys.just_pressed(KeyCode::KeyM) {
        return;
    }
    for mut visibility in &mut maps {
        *visibility = match *visibility {
            Visibility::Hidden => Visibility::Inherited,
            _ => Visibility::Hidden,
        };
    }
}

/// A cut scene has the screen: an open map closes.
pub(super) fn close_map(mut maps: Query<&mut Visibility, With<MapOverlay>>) {
    for mut map in &mut maps {
        map.set_if_neq(Visibility::Hidden);
    }
}

/// Moves the stalker's marker and redraws the fog when the map has just opened
/// or the survey has grown.
pub(super) fn update_map(
    explored: Option<Res<Explored>>,
    maps: Query<Ref<Visibility>, With<MapOverlay>>,
    player: Query<&Transform, With<Player>>,
    fog: Query<&ImageNode, With<MapFog>>,
    mut marker: Query<&mut Node, With<MapStalker>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Ok(shown) = maps.single() else {
        return;
    };
    if *shown == Visibility::Hidden {
        return;
    }
    if let (Ok(player), Ok(mut node)) = (player.single(), marker.single_mut()) {
        let at = on_map(player.translation.xz()) * 100.0;
        node.left = Val::Percent(at.x);
        node.top = Val::Percent(at.y);
    }
    let Some(explored) = explored else {
        return;
    };
    if !shown.is_changed() && !explored.is_changed() {
        return;
    }
    let Some(mut image) = fog.single().ok().and_then(|fog| images.get_mut(&fog.image)) else {
        return;
    };
    if let Some(data) = image.data.as_mut() {
        draw_fog(data, &explored);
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
    maps: Query<Ref<Visibility>, With<MapOverlay>>,
    layers: Query<(Entity, &MapPencils)>,
    drawn: Query<Entity, With<PencilStroke>>,
    found: Query<Pencilled, With<Found>>,
    newly: Query<(), Added<Found>>,
    mut unfound: RemovedComponents<Found>,
) {
    let lost = unfound.read().count() > 0;
    let (Ok(shown), Ok((layer, pencil))) = (maps.single(), layers.single()) else {
        return;
    };
    if *shown == Visibility::Hidden || !(shown.is_changed() || lost || !newly.is_empty()) {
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
        let spot = on_map(mark) * 100.0;
        let across = 2.0 * radius / (SHEET_SIZE.x * METERS_PER_PIXEL) * 100.0;
        commands.spawn((
            PencilStroke,
            MapPencil {
                index: anomaly.index,
                at: mark,
                radius,
            },
            ImageNode::new(pencil.0.clone()),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(spot.x),
                top: Val::Percent(spot.y),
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
            spot,
            Vec2::new(PENCIL_MIN * 0.6, -6.0),
            text::ANOMALY_NAMES[anomaly.kind as usize],
            PENCIL_NAME,
            PencilStroke,
        );
        commands.entity(fill).insert(MapPencilNote);
    }
}

/// Paints smoke over every texel whose middle lies on unsurveyed ground.
fn draw_fog(data: &mut [u8], explored: &Explored) {
    let size = fog_size();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{SURVEY_RANGE, map, new_survey, survey_from_cells};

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
        let size = fog_size();
        assert_eq!(size, UVec2::splat(108));
        // Covers the sheet to within the f32 noise of 1440 * 2.4 (see `fog_size`).
        assert!(size.x as f32 * SURVEY_CELL >= SHEET_SIZE.x * METERS_PER_PIXEL - 0.01);
    }

    #[test]
    fn fog_lifts_only_over_surveyed_ground() {
        let size = fog_size();
        let mut data = vec![0; (size.x * size.y * 4) as usize];
        let mut explored = new_survey();
        explored.reveal_around([840.0, -113.0], SURVEY_RANGE);
        draw_fog(&mut data, &explored);
        let alpha = |at: Vec2| {
            let cell = (on_map(at) * size.as_vec2()).as_uvec2();
            data[((cell.y * size.x + cell.x) * 4 + 3) as usize]
        };
        assert_eq!(alpha(Vec2::new(840.0, -113.0)), 0);
        assert_eq!(
            alpha(Vec2::new(-1200.0, 400.0)),
            255,
            "the smoke hides the map"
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
        let fog = |explored: &Explored| {
            let size = fog_size();
            let mut data = vec![0; (size.x * size.y * 4) as usize];
            draw_fog(&mut data, explored);
            data
        };
        assert_eq!(fog(&seen), fog(&restored));
        let size = fog_size();
        let data = fog(&restored);
        let alpha = |at: Vec2| {
            let cell = (on_map(at) * size.as_vec2()).as_uvec2();
            data[((cell.y * size.x + cell.x) * 4 + 3) as usize]
        };
        assert_eq!(alpha(Vec2::new(-600.0, 40.0)), 0, "what it surveyed");
        assert_eq!(
            alpha(Vec2::new(1500.0, 1600.0)),
            0,
            "Harmont north of the painted frame"
        );
        assert_eq!(
            alpha(Vec2::new(-1500.0, 1600.0)),
            255,
            "the Zone's far corner"
        );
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
        let world = app.world_mut();
        let overlay = world.spawn((MapOverlay, Visibility::Inherited)).id();
        world.spawn((MapPencils(Handle::default()), ChildOf(overlay)));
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
