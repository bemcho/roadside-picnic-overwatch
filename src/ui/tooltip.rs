//! Hover descriptions: names and describes what lies under the mouse pointer,
//! from sites and buildings to water, landforms, creatures and artifacts.
//! Places outside the surveyed land show only what kind of place they are.

use bevy::prelude::*;
use bevy::text::TextLayoutInfo;
use bevy::window::PrimaryWindow;

use crate::player::{Player, PlayerCamera, cast_to_ground};
use crate::states::InGamePhase;
use crate::world::{CreatureKind, Describe, Explored, Place, Terrain, place_at, structure_on_ray};

use super::map::{MapFrame, MapOverlay, map_is_open, pointer_over_frame};
use super::text::{self, Entry};
use super::{BOTTOM_HUD_GAP, BottomHudBox, HudControls};

/// Seconds between looks at what the pointer is over.
const REFRESH: f32 = 0.08;
const WIDTH: f32 = 320.0;
/// Rough panel height, for keeping it on screen.
const HEIGHT: f32 = 120.0;
const OFFSET: Vec2 = Vec2::new(18.0, 20.0);

#[derive(Component)]
pub(super) struct Tooltip;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(super) enum TooltipLine {
    Kind,
    Title,
    Body,
}

pub(super) fn spawn_tooltip(hud: &mut ChildSpawnerCommands) {
    hud.spawn((
        Tooltip,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Px(WIDTH),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(4.0),
            padding: UiRect::axes(Val::Px(12.0), Val::Px(9.0)),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(Color::srgb(0.66, 0.52, 0.30)),
        BackgroundColor(Color::srgba(0.025, 0.035, 0.042, 0.9)),
    ))
    .with_children(|tip| {
        for (line, size, color) in [
            (TooltipLine::Kind, 12.0, Color::srgb(0.85, 0.68, 0.38)),
            (TooltipLine::Title, 19.0, Color::srgb(0.96, 0.94, 0.88)),
            (TooltipLine::Body, 14.0, Color::srgb(0.80, 0.82, 0.80)),
        ] {
            tip.spawn((
                line,
                Text::default(),
                TextFont {
                    font_size: FontSize::Px(size),
                    ..default()
                },
                TextColor(color),
            ));
        }
    });
}

type TooltipPanel<'w, 's> = (
    // `Without<MapOverlay>` keeps this write disjoint from the map's read in `MapPointer`.
    Single<
        'w,
        's,
        (&'static mut Node, &'static mut Visibility),
        (With<Tooltip>, Without<MapOverlay>),
    >,
    Query<'w, 's, (&'static mut Text, &'static TooltipLine)>,
);

/// Where the pointer is and where the player's camera looks.
type PointerView<'w, 's> = (
    Single<'w, 's, &'static Window, With<PrimaryWindow>>,
    Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<PlayerCamera>>,
);

/// The open map and the frame whose ground it covers.
type MapPointer<'w, 's> = (
    Query<'w, 's, &'static Visibility, With<MapOverlay>>,
    Query<'w, 's, (&'static ComputedNode, &'static UiGlobalTransform), With<MapFrame>>,
);

/// The ground the pointer's ray meets (heights, what is surveyed) and the
/// stalker, whose place decides whether the hall's own balloon shows.
type GroundAndStalker<'w, 's> = (
    Res<'w, Terrain>,
    Option<Res<'w, Explored>>,
    Query<'w, 's, &'static Transform, With<Player>>,
);

/// Reads the pointer, the camera, the world it points at and the stalker the
/// hall's own balloon must not name from within; a Bevy system's arguments.
pub(super) fn update_tooltip(
    (time, phase, mouse): (
        Res<Time>,
        Res<State<InGamePhase>>,
        Res<ButtonInput<MouseButton>>,
    ),
    (window, cameras): PointerView,
    (maps, frames): MapPointer,
    (terrain, explored, stalker): GroundAndStalker,
    things: Query<(&Describe, &GlobalTransform, &InheritedVisibility)>,
    (mut tooltip, mut lines): TooltipPanel,
    mut since: Local<f32>,
) {
    let (node, visibility) = &mut *tooltip;
    let dragging = mouse.pressed(MouseButton::Right) || mouse.pressed(MouseButton::Middle);
    let (Some(cursor), Ok((camera, eye)), InGamePhase::Running, false) = (
        window.cursor_position(),
        cameras.single(),
        phase.get(),
        dragging,
    ) else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    // The open map covers the world under the pointer with a sheet and pins of
    // its own: the pointer there is the map's, so the world's description steps
    // aside. Off the frame, on the dark bands round it, the world shows as it
    // always did.
    // The frame's rectangle is the previous frame's layout: UI layout runs after
    // `VisibilityPropagate`, so ordering this after `UiSystems::PostLayout` and
    // before the propagation is a schedule cycle (the game aborts at start). A
    // resize with the map open therefore tests one old rectangle, for one frame.
    let on_frame = frames.single().is_ok_and(|(frame, at)| {
        let pointer = window.physical_cursor_position().unwrap_or_default();
        pointer_over_frame(frame.size(), at.translation, pointer)
    });
    if tooltip_steps_aside(map_is_open(maps), on_frame) {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    }
    let size = window.size();
    let left = if cursor.x + OFFSET.x + WIDTH > size.x {
        cursor.x - OFFSET.x - WIDTH
    } else {
        cursor.x + OFFSET.x
    };
    let top = if cursor.y + OFFSET.y + HEIGHT > size.y {
        cursor.y - OFFSET.y - HEIGHT
    } else {
        cursor.y + OFFSET.y
    };
    node.left = Val::Px(left.max(0.0));
    node.top = Val::Px(top.max(0.0));

    *since += time.delta_secs();
    if *since < REFRESH {
        return;
    }
    *since = 0.0;
    let found = camera.viewport_to_world(eye, cursor).ok().and_then(|ray| {
        pointed_at(
            &terrain,
            ray,
            things
                .iter()
                .filter(|(.., shown)| shown.get())
                .map(|(describe, pose, _)| (describe, pose)),
        )
    });
    let Some((at, place)) = found else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    let standing_in = stalker
        .iter()
        .next()
        .and_then(|pose| place_at(pose.translation.xz()));
    if !tooltip_wanted(place, standing_in) {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    }
    let (kind, entry) = describe(place);
    let surveyed = explored.is_some_and(|explored| explored.contains(at.to_array()));
    let (title, body) = if surveyed {
        (entry.title.to_owned(), entry.description)
    } else {
        (text::unexplored(kind), text::UNEXPLORED_DESCRIPTION)
    };
    for (mut text, line) in &mut lines {
        let wanted = match line {
            TooltipLine::Kind => kind.to_uppercase(),
            TooltipLine::Title => title.clone(),
            TooltipLine::Body => body.to_owned(),
        };
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
    visibility.set_if_neq(Visibility::Inherited);
}

/// Keep the pointer placement if clear; otherwise try the closest clear
/// position, preferring a gap. A feasible rectangle can always be slid along
/// each axis until it meets the original coordinate, a screen edge, or an
/// occupied rectangle's edge. Try those coordinates in both axes, including
/// side pockets and spaces between notices, before giving up.
fn clear_of_notices(panel: Rect, occupied: &[Rect], screen: Vec2, gap: f32) -> Option<Rect> {
    let size = panel.size();
    let limit = screen - size;
    if limit.cmplt(Vec2::ZERO).any() {
        return None;
    }
    let origin = panel.min.clamp(Vec2::ZERO, limit);
    let on_screen = Rect::from_corners(origin, origin + size);
    if occupied
        .iter()
        .all(|rect| on_screen.intersect(*rect).is_empty())
    {
        return Some(on_screen);
    }

    for gap in [gap, 0.0] {
        let xs = [origin.x, 0.0, limit.x].into_iter().chain(
            occupied
                .iter()
                .flat_map(|r| [r.min.x - size.x - gap, r.max.x + gap]),
        );
        let ys = [origin.y, 0.0, limit.y].into_iter().chain(
            occupied
                .iter()
                .flat_map(|r| [r.min.y - size.y - gap, r.max.y + gap]),
        );
        let mut best: Option<Rect> = None;
        for x in xs.filter(|&x| (0.0..=limit.x).contains(&x)) {
            for y in ys.clone().filter(|&y| (0.0..=limit.y).contains(&y)) {
                let at = Vec2::new(x, y);
                let candidate = Rect::from_corners(at, at + size);
                if occupied
                    .iter()
                    .any(|r| !candidate.intersect(r.inflate(gap)).is_empty())
                {
                    continue;
                }
                // Fixed coordinate tie-break independent of ECS query order.
                let rank = |r: Rect| (r.min.distance_squared(origin), r.min.y, r.min.x);
                if best.is_none_or(|old| rank(candidate) < rank(old)) {
                    best = Some(candidate);
                }
            }
        }
        if best.is_some() {
            return best;
        }
    }
    None
}

/// The text's rendered bounds in physical pixels, not the full-width flex
/// slot. Bevy positions glyph quads relative to the content-box's top left;
/// its shadow renderer adds the shadow's scaled offset to the same position.
pub(super) fn occupied_text_rect(
    node: &ComputedNode,
    at: &UiGlobalTransform,
    layout: &TextLayoutInfo,
    shadow: Option<&TextShadow>,
) -> Option<Rect> {
    if node.is_empty() {
        return None;
    }
    let top_left = at.translation + node.content_box().min;
    let rect = layout
        .glyphs
        .iter()
        .map(|glyph| {
            Rect::from_center_size(top_left + glyph.position, glyph.atlas_info.rect.size())
        })
        .reduce(|a, b| a.union(b))?;
    Some(if let Some(shadow) = shadow {
        let offset = shadow.offset / node.inverse_scale_factor();
        rect.union(Rect::from_corners(rect.min + offset, rect.max + offset))
    } else {
        rect
    })
}

/// After UI layout and text shaping, move the panel and its three text
/// children together, or suppress their inherited visibility this frame.
/// Bevy recomputes these global transforms from the unchanged Node positions;
/// the correction is never fed back into the next layout.
#[allow(clippy::type_complexity)]
pub(super) fn separate_tooltip_from_hud(
    window: Single<&Window, With<PrimaryWindow>>,
    maps: Query<&Visibility, With<MapOverlay>>,
    notices: Query<
        (
            &ComputedNode,
            &UiGlobalTransform,
            &TextLayoutInfo,
            &InheritedVisibility,
            Option<&TextShadow>,
        ),
        Or<(With<BottomHudBox>, With<HudControls>)>,
    >,
    panel: Single<(Entity, &ComputedNode, &Children), With<Tooltip>>,
    mut tooltip_nodes: Query<
        (
            &mut UiGlobalTransform,
            &mut InheritedVisibility,
            &mut Visibility,
        ),
        (
            Or<(With<Tooltip>, With<TooltipLine>)>,
            Without<BottomHudBox>,
            Without<HudControls>,
            Without<MapOverlay>,
        ),
    >,
    mut occupied: Local<Vec<Rect>>,
) {
    let (panel_entity, panel_node, children) = *panel;
    let Ok((panel_at, panel_visible, _)) = tooltip_nodes.get(panel_entity) else {
        return;
    };
    if !panel_visible.get() || panel_node.is_empty() || map_is_open(maps) {
        // The map's own hint and the hover on its dark bands are a separate rule.
        return;
    }
    occupied.clear();
    occupied.extend(
        notices
            .iter()
            .filter_map(|(node, at, layout, visible, shadow)| {
                if visible.get() {
                    occupied_text_rect(node, at, layout, shadow)
                } else {
                    None
                }
            }),
    );
    let original = Rect::from_center_size(panel_at.translation, panel_node.size());
    let placed = clear_of_notices(
        original,
        &occupied,
        Vec2::new(
            window.physical_width() as f32,
            window.physical_height() as f32,
        ),
        BOTTOM_HUD_GAP * window.scale_factor(),
    );

    for &entity in std::iter::once(&panel_entity).chain(children) {
        if let Ok((mut at, mut inherited, mut visibility)) = tooltip_nodes.get_mut(entity) {
            if let Some(placed) = placed {
                let delta = placed.min - original.min;
                if delta != Vec2::ZERO {
                    let mut affine = at.affine();
                    affine.translation += delta;
                    *at = affine.into();
                }
            } else {
                inherited.set_if_neq(InheritedVisibility::HIDDEN);
                // Do not change the picker's wanted Visibility. Mark the
                // parent dirty so next frame's propagation restores the
                // inherited state (including its children) before we retry.
                if entity == panel_entity {
                    visibility.set_changed();
                }
            }
        }
    }
}

/// Whether the world's hover description steps aside: while the map is open
/// and the pointer lies on its frame, the pointer is the map's, not the
/// world's. Off the frame the world shows as it always did, and the map's own
/// writing (a pin's note, its hint line) is not this panel and never goes.
pub(super) fn tooltip_steps_aside(map_open: bool, pointer_on_frame: bool) -> bool {
    map_open && pointer_on_frame
}

/// Places whose own hover balloon hides while the stalker stands inside them:
/// from within, it would only name the building they are already in. Things
/// that stand inside keep their tooltips (an exhibit, the locker, the car:
/// their places are never the building's). Only the hangar is in the table
/// today; add a place here once `place_at` names its inside by it.
const HIDDEN_WHILE_INSIDE: &[Place] = &[Place::Hangar];

/// Whether the tooltip for `hovered` shows, given the place `standing_in` that
/// the stalker stands on (`None` on unnamed ground).
fn tooltip_wanted(hovered: Place, standing_in: Option<Place>) -> bool {
    !HIDDEN_WHILE_INSIDE.contains(&hovered) || standing_in != Some(hovered)
}

/// What the ray points at, and where: a described thing first (even inside a
/// building's outline), then the nearest building or site, then named ground.
fn pointed_at<'a>(
    terrain: &Terrain,
    ray: Ray3d,
    things: impl Iterator<Item = (&'a Describe, &'a GlobalTransform)>,
) -> Option<(Vec2, Place)> {
    let ground = cast_to_ground(terrain, ray);
    let reach = ground.map_or(f32::INFINITY, |hit| hit.distance(ray.origin) + 0.5);
    let thing = things
        .filter_map(|(describe, pose)| {
            let center = pose.translation() + Vec3::Y * describe.height * 0.5;
            enter_sphere(ray, center, describe.radius.max(describe.height * 0.5))
                .filter(|&t| t < reach)
                .map(|t| (t, pose.translation().xz(), describe.place))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let structure =
        structure_on_ray(terrain, ray, reach).map(|(t, place)| (t, ray.get_point(t).xz(), place));
    thing
        .or(structure)
        .map(|(_, at, place)| (at, place))
        .or_else(|| ground.and_then(|hit| place_at(hit.xz()).map(|place| (hit.xz(), place))))
}

fn enter_sphere(ray: Ray3d, center: Vec3, radius: f32) -> Option<f32> {
    let from = ray.origin - center;
    let b = from.dot(*ray.direction);
    let disc = b * b - (from.length_squared() - radius * radius);
    let t = -b - disc.max(0.0).sqrt();
    (disc >= 0.0 && t >= 0.0).then_some(t)
}

/// The kind label and copy for a place.
/// The display name of a place or thing, as its tooltip titles it.
pub(super) fn title(place: Place) -> &'static str {
    describe(place).1.title
}

fn describe(place: Place) -> (&'static str, &'static Entry) {
    let sites: &'static [Entry] = &text::SITE_COPY;
    let creatures: &'static [Entry] = &text::CREATURE_COPY;
    let artifacts: &'static [Entry] = &text::ARTIFACT_COPY;
    match place {
        Place::Site(kind) if kind.is_landmark() => (text::KIND_LANDMARK, &sites[kind as usize]),
        Place::Site(kind) => (text::KIND_SITE, &sites[kind as usize]),
        Place::DerailedTrain => (text::KIND_LANDMARK, &text::DERAILED_TRAIN),
        Place::Hangar => (text::KIND_BUILDING, &text::HANGAR),
        Place::Locker => (text::KIND_FIXTURE, &text::LOCKER),
        Place::Checkpoint => (text::KIND_BUILDING, &text::CHECKPOINT),
        Place::Yard => (text::KIND_SITE, &text::YARD),
        Place::Town => (text::KIND_LANDMARK, &text::TOWN),
        Place::Quarry => (text::KIND_LANDMARK, &text::QUARRY),
        Place::BaldHill => (text::KIND_LANDMARK, &text::BALD_HILL),
        Place::StagnantFlats => (text::KIND_SWAMP, &text::STAGNANT_FLATS),
        Place::Swamp => (text::KIND_SWAMP, &text::SWAMP),
        Place::Lake => (text::KIND_LAKE, &text::LAKE),
        Place::Coast => (text::KIND_COAST, &text::COAST),
        Place::Creature(kind) => {
            let label = match kind {
                CreatureKind::Bovine
                | CreatureKind::Chimera
                | CreatureKind::Fleshdeer
                | CreatureKind::Mutt => text::KIND_MUTANT,
                machine if machine.is_machine() => text::KIND_MACHINE,
                _ => text::KIND_WILDLIFE,
            };
            (label, &creatures[kind as usize])
        }
        Place::Vehicle => (text::KIND_VEHICLE, &text::VEHICLE),
        Place::Guard => (text::KIND_GUARD, &text::GUARD),
        Place::Patrol => (text::KIND_VEHICLE, &text::PATROL),
        Place::Carrier => (text::KIND_VEHICLE, &text::CARRIER),
        Place::Helicopter => (text::KIND_AIRCRAFT, &text::HELICOPTER),
        Place::RescueHelicopter => (text::KIND_AIRCRAFT, &text::RESCUE_HELICOPTER),
        Place::Helipad => (text::KIND_SITE, &text::HELIPAD),
        Place::Sweeper => (text::KIND_VEHICLE, &text::SWEEPER),
        Place::Sedan => (text::KIND_VEHICLE, &text::SEDAN),
        Place::Ambulance => (text::KIND_VEHICLE, &text::AMBULANCE),
        Place::FireTruck => (text::KIND_VEHICLE, &text::FIRE_TRUCK),
        Place::PanelVan => (text::KIND_VEHICLE, &text::PANEL_VAN),
        Place::CrawlHole => (text::KIND_PASSAGE, &text::CRAWL_HOLE),
        Place::Turret => (text::KIND_GUARD, &text::TURRET),
        Place::Townsfolk(role) => (text::KIND_TOWNSFOLK, &text::TOWNSFOLK[role as usize]),
        Place::Artifact(index) => (
            text::KIND_ARTIFACT,
            &artifacts[index.min(artifacts.len() - 1)],
        ),
        Place::ZoneArtifact(index) => (
            text::KIND_ZONE_ARTIFACT,
            &artifacts[index.min(artifacts.len() - 1)],
        ),
        Place::Galosh => (text::KIND_VEHICLE, &text::GALOSH),
        Place::Kirill => (text::KIND_EXPEDITION, &text::KIRILL),
        Place::Tender => (text::KIND_EXPEDITION, &text::TENDER),
        Place::Arthur => (text::KIND_EXPEDITION, &text::ARTHUR),
        Place::Marker => (text::KIND_SITE, &text::MARKER),
        Place::Dressing(sight) => (
            text::KIND_LEFT_BEHIND,
            &text::DRESSING_COPY[(sight as usize).min(text::DRESSING_COPY.len() - 1)],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helicopter_tooltip_clears_notices_at_both_window_sizes() {
        for screen in [Vec2::new(1280.0, 720.0), Vec2::new(1920.0, 1080.0)] {
            let origin = screen * 0.5 + OFFSET;
            let panel = Rect::from_corners(origin, origin + Vec2::new(WIDTH, 151.0));
            let notice = Rect::from_center_size(
                Vec2::new(screen.x * 0.5, origin.y + 60.0),
                Vec2::new(200.0, 24.0),
            );
            assert!(!panel.intersect(notice).is_empty(), "reproduce the overlap");
            let placed =
                clear_of_notices(panel, &[notice], screen, 8.0).expect("room above the notice");
            assert!(placed.intersect(notice).is_empty());
            assert!(placed.min.cmpge(Vec2::ZERO).all() && placed.max.cmple(screen).all());
            assert_eq!(placed.size(), panel.size());
            assert_eq!(
                clear_of_notices(panel, &[notice], screen, 8.0),
                Some(placed)
            );
            assert_eq!(
                clear_of_notices(placed, &[notice], screen, 8.0),
                Some(placed)
            );
        }
    }

    #[test]
    fn constrained_helicopter_balloon_yields_to_menu_notices_and_hint() {
        // Synthetic obstacles in a 640x360 logical viewport. The wrapped
        // hint may overlap the menu; only the tooltip must clear both.
        let screen = Vec2::new(640.0, 360.0);
        let panel = Rect::new(0.0, 200.0, 320.0, 351.0);
        let occupied = [
            Rect::new(260.0, 114.0, 380.0, 138.0), // Taken
            Rect::new(245.0, 146.0, 395.0, 168.0), // Saved
            Rect::new(200.0, 176.0, 440.0, 224.0), // rescue menu
            Rect::new(12.0, 194.0, 605.0, 348.0),  // controls
        ];
        assert_eq!(clear_of_notices(panel, &occupied, screen, 8.0), None);
        // With the notices gone, the same balloon can be shown again.
        let placed = clear_of_notices(panel, &occupied[3..], screen, 8.0).expect("room above hint");
        assert!(placed.intersect(occupied[3]).is_empty());
        assert!(placed.min.cmpge(Vec2::ZERO).all() && placed.max.cmple(screen).all());
    }

    #[test]
    fn a_free_side_is_not_blocked_by_the_column() {
        let screen = Vec2::new(800.0, 360.0);
        let panel = Rect::new(200.0, 160.0, 520.0, 311.0);
        let occupied = [
            Rect::new(340.0, 114.0, 460.0, 138.0),
            Rect::new(330.0, 146.0, 470.0, 168.0),
            Rect::new(330.0, 176.0, 470.0, 224.0),
            Rect::new(12.0, 240.0, 605.0, 348.0),
        ];
        let placed =
            clear_of_notices(panel, &occupied, screen, 8.0).expect("room beside the notices");
        assert!(occupied.iter().all(|r| placed.intersect(*r).is_empty()));
        assert!(placed.min.cmpge(Vec2::ZERO).all() && placed.max.cmple(screen).all());
        let edge = Rect::new(0.0, 60.0, WIDTH, 211.0);
        assert_eq!(clear_of_notices(edge, &occupied, screen, 8.0), Some(edge));
    }

    #[test]
    fn a_tall_balloon_is_clamped_even_without_notices() {
        let panel = Rect::new(658.0, 580.0, 978.0, 731.0);
        assert_eq!(
            clear_of_notices(panel, &[], Vec2::new(1280.0, 720.0), 8.0),
            Some(Rect::new(658.0, 569.0, 978.0, 720.0))
        );
    }

    #[test]
    fn separation_clamps_the_panel_and_child_with_no_visible_hud_text() {
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.spawn((
            Window {
                resolution: bevy::window::WindowResolution::new(1280, 720)
                    .with_scale_factor_override(1.0),
                ..default()
            },
            PrimaryWindow,
        ));
        // A laid-out panel goes 11 pixels below the screen. No notices
        // or controls hint exist, so an empty-stack early return is a bug.
        let panel = world
            .spawn((
                Tooltip,
                ComputedNode {
                    size: Vec2::new(320.0, 151.0),
                    ..default()
                },
                UiGlobalTransform::from_xy(818.0, 655.5),
                Visibility::Inherited,
                InheritedVisibility::VISIBLE,
            ))
            .id();
        let line = world
            .spawn((
                TooltipLine::Body,
                UiGlobalTransform::from_xy(818.0, 700.0),
                Visibility::Inherited,
                InheritedVisibility::VISIBLE,
            ))
            .id();
        world.entity_mut(panel).add_child(line);

        world
            .run_system_once(separate_tooltip_from_hud)
            .expect("run HUD separation");
        assert_eq!(
            world
                .get::<UiGlobalTransform>(panel)
                .expect("panel")
                .translation,
            Vec2::new(818.0, 644.5)
        );
        assert_eq!(
            world
                .get::<UiGlobalTransform>(line)
                .expect("line")
                .translation,
            Vec2::new(818.0, 689.0)
        );
        assert!(
            world
                .get::<InheritedVisibility>(panel)
                .expect("panel")
                .get()
        );
        assert!(world.get::<InheritedVisibility>(line).expect("line").get());
    }

    #[test]
    fn the_open_maps_frame_is_not_the_worlds_to_describe() {
        assert!(!tooltip_steps_aside(false, false), "the map is closed");
        assert!(
            !tooltip_steps_aside(false, true),
            "with the map closed there is no sheet to stand on"
        );
        assert!(
            tooltip_steps_aside(true, true),
            "the open map's own sheet takes the pointer"
        );
        assert!(
            !tooltip_steps_aside(true, false),
            "off the frame, on the bands round it, the world stays"
        );
    }

    #[test]
    fn the_pointer_names_a_creature_before_the_ground_behind_it() {
        let terrain = Terrain::new();
        // In the hangar yard, in front of the hall.
        let ground = Vec2::from(crate::world::SPAWN) + Vec2::new(0.0, 43.0);
        let feet = ground.extend(terrain.mesh_height_at(ground)).xzy();
        let eye = feet + Vec3::new(0.0, 30.0, 30.0);
        let ray = Ray3d::new(
            eye,
            Dir3::new(feet + Vec3::Y - eye).expect("toward the wolf"),
        );
        let wolf = Describe {
            place: Place::Creature(CreatureKind::Frostwolf),
            radius: 1.1,
            height: 1.5,
        };
        let pose = GlobalTransform::from_translation(feet);
        assert_eq!(
            pointed_at(&terrain, ray, [(&wolf, &pose)].into_iter()),
            Some((ground, wolf.place))
        );
        // With the wolf gone, the same pointer names the hangar yard beneath.
        assert_eq!(
            pointed_at(&terrain, ray, std::iter::empty()).map(|(_, place)| place),
            Some(Place::Yard)
        );
    }

    #[test]
    fn the_hangars_own_balloon_hides_only_from_inside_the_hall() {
        let inside = place_at(Vec2::from(crate::world::SPAWN));
        assert_eq!(inside, Some(Place::Hangar), "the stalker starts inside");
        // Inside, with the pointer on the hall: hidden.
        assert!(!tooltip_wanted(Place::Hangar, inside));
        // Outside, the same pointer names the hall as before.
        let outside = place_at(Vec2::from(crate::world::SPAWN) + Vec2::new(25.0, 0.0));
        assert_ne!(outside, Some(Place::Hangar));
        assert!(tooltip_wanted(Place::Hangar, outside));
        // The things standing inside the hall keep their own tooltips.
        for thing in [
            Place::Artifact(0),
            Place::ZoneArtifact(3),
            Place::Locker,
            Place::Vehicle,
        ] {
            assert!(tooltip_wanted(thing, inside), "{thing:?} lost its tooltip");
        }
        // Another building's tooltip is never hidden by the hangar's rule.
        assert!(tooltip_wanted(Place::Checkpoint, inside));
        assert!(tooltip_wanted(Place::Checkpoint, Some(Place::Checkpoint)));
    }

    #[test]
    fn each_kind_of_place_has_its_own_label() {
        assert_eq!(describe(Place::Swamp).0, text::KIND_SWAMP);
        assert_eq!(describe(Place::Lake).1.title, text::LAKE.title);
        assert_eq!(
            describe(Place::Creature(CreatureKind::Mutt)).0,
            text::KIND_MUTANT
        );
        assert_eq!(
            describe(Place::Creature(CreatureKind::Discdrone)).0,
            text::KIND_MACHINE
        );
        assert_eq!(
            describe(Place::Artifact(3)).1.title,
            text::ARTIFACT_COPY[3].title
        );
        // One found in the Zone is no showcase piece.
        let (kind, entry) = describe(Place::ZoneArtifact(10));
        assert_eq!(kind, text::KIND_ZONE_ARTIFACT);
        assert_eq!(entry.title, text::ARTIFACT_COPY[10].title);
    }
}
