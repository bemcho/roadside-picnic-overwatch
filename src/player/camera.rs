//! Tactical orbit camera: scroll zooms from over the shoulder out to the whole
//! map (pitch steepens with the zoom), right-drag rotates, and the arrow keys,
//! middle-drag or the screen edges roam freely while the M map is closed; P
//! toggles the free camera, and C always finds the stalker again.
//!
//! The input, the zoom pitch, the pans, the cursor grab, the follow lag and the
//! ground clearance are `gt_camera`'s (`add_camera` wires them). This module
//! keeps what the view follows and when: [`ViewRoam`] (the ground point P holds
//! and the arrow-key roam), `aim_view` (the stalker, their look height and the
//! seated rates) and `floor_under_eye` (the terrain under the eye).

use std::f32::consts::FRAC_PI_2;

use bevy::audio::SpatialListener;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::input::mouse::MouseScrollPixelsPerLine;
use bevy::light::CascadeShadowConfig;
use bevy::prelude::*;
use gt_camera::{
    DragPan, Lag, Orbit, OrbitCameraAdjust, OrbitCameraFloor, OrbitCameraMouse, OrbitCameraPan,
    OrbitCameraPlace, OrbitCameraPlugin, OrbitCameraSystems, OrbitControls, PanKeys, ZoomPitch,
};
use gt_gpu::GpuQuality;

use crate::render::{BALANCED, LADDER};
use crate::states::{CutScene, InGamePhase, InventoryView};
use crate::ui::{MapArrows, MapOverlay, map_is_open};
use crate::world::{CAMERA_FAR, StreamAnchor, TERRAIN_HALF_SIZE, Terrain, ViewFocus};

use super::move_player;
use super::orders::issue_move_order;
use super::vehicle::{drive_vehicle, fly_galosh, steer_carrier};
use super::{Player, vehicle::Driving};

pub(crate) use gt_camera::{OrbitCamera, OrbitView};

/// Height above the stalker's feet the camera orbits around and looks at.
pub(super) const LOOK_HEIGHT: f32 = 1.6;
/// The same above a vehicle's floor, while the stalker rides one.
const SEATED_LOOK_HEIGHT: f32 = 2.1;

/// Allowed camera pitch: from slightly below the look point to near top-down.
const PITCH_LIMITS: (f32, f32) = (-0.25, FRAC_PI_2 - 0.1);

/// Allowed orbit distance, in meters: over the shoulder out to the whole map.
const DISTANCE_LIMITS: (f32, f32) = (6.0, 4_600.0);
/// What one wheel line multiplies the orbit distance by on the way in.
const ZOOM_STEP: f32 = 0.84;
/// Pitch over the shoulder, at the tactical view and at the full-map overview:
/// the pitch the zoom sets from the distance.
const ZOOM_PITCH_KNOTS: [[f32; 2]; 3] = [[6.0, 0.3], [90.0, 0.98], [4_600.0, 1.4]];
/// Mouse wheel pixels a line, as the map's own zoom reads them.
const WHEEL_PIXELS_PER_LINE: f32 = 40.0;
/// The view focus streams nearby detail only while zoomed in this close.
const DETAIL_ZOOM: f32 = 250.0;
/// Start of a run: a raised view a little above the stalker.
const START_DISTANCE: f32 = 28.0;
/// Window border, in pixels, that pans the view while the cursor rests in it.
const EDGE_MARGIN: f32 = 6.0;
/// Key and edge panning speed, in orbit distances per second.
const PAN_RATE: f32 = 1.1;
/// A ground drag's pan, as a share of the orbit distance per mouse unit.
const DRAG_PAN_RATE: f32 = 0.0016;

/// Smallest gap kept between the camera and the ground below it.
const GROUND_CLEARANCE: f32 = 0.5;
const MAX_FOLLOW_LAG: f32 = 1.4;
/// How fast the shown focus and distance close in on the orbit's, per second.
const ON_FOOT_RATE: f32 = 22.0;
const SEATED_RATES: [f32; 3] = [12.0, 7.0, 12.0];
const DISTANCE_RATE: f32 = 14.0;
/// How fast a pending turn (the vehicle assist) eases in, per second.
const TURN_RATE: f32 = 10.0;

const ON_FOOT_LAG: Lag = Lag {
    focus_rate: [ON_FOOT_RATE; 3],
    max_lag: MAX_FOLLOW_LAG,
    distance_rate: DISTANCE_RATE,
};
const SEATED_LAG: Lag = Lag {
    focus_rate: SEATED_RATES,
    max_lag: MAX_FOLLOW_LAG,
    distance_rate: DISTANCE_RATE,
};

/// The arrow keys roam the view; the carried list takes them while it is open.
const PAN_KEYS: PanKeys = PanKeys {
    forward: KeyCode::ArrowUp,
    back: KeyCode::ArrowDown,
    left: KeyCode::ArrowLeft,
    right: KeyCode::ArrowRight,
};

/// The ground point the view roams over while P holds it, and the point the
/// pans aimed at before they moved it (their tell: a stalker's step moves the
/// aim too, a pan moves only the focus, and `settle_roam` cannot know which
/// without it).
#[derive(Component, Default, Debug)]
pub(crate) struct ViewRoam {
    pub(super) free_focus: Option<Vec2>,
    pub(super) aimed: Option<Vec2>,
}

impl ViewRoam {
    /// Whether the view roams freely instead of following the stalker.
    pub fn roaming(&self) -> bool {
        self.free_focus.is_some()
    }
}

/// Hears the Zone from the camera's focus, not from the raised camera itself.
#[derive(Component)]
#[require(SpatialListener = crate::audio::listener(), Transform, ViewFocus)]
pub(super) struct Ears;

type EarsPose<'w, 's> =
    Query<'w, 's, &'static mut Transform, (With<Ears>, Without<Player>, Without<OrbitCamera>)>;

/// Ground-plane rotation matching where the camera looks.
pub(crate) fn heading(orbit: &Orbit) -> Quat {
    Quat::from_rotation_y(orbit.yaw)
}

/// Back to following the stalker, snapping to them: after a cut scene.
pub(crate) fn recall(roam: &mut ViewRoam, orbit: &mut Orbit, view: &mut OrbitView) {
    roam.free_focus = None;
    roam.aimed = None;
    orbit.cancel_turn();
    view.snap();
}

/// The view behind the stalker again, facing `yaw`: at a spawn or a respawn.
pub(super) fn reset_heading(
    roam: &mut ViewRoam,
    orbit: &mut Orbit,
    view: &mut OrbitView,
    yaw: f32,
) {
    orbit.yaw = yaw;
    roam.free_focus = None;
    roam.aimed = None;
    orbit.cancel_turn();
    view.snap();
}

/// The stalker's orbit: over the shoulder out to the whole map, its pitch set
/// by the zoom, roaming no farther than the terrain, around `focus`.
pub(super) fn stalker_orbit(yaw: f32, focus: Vec3) -> OrbitCamera {
    let zoom_pitch = ZoomPitch::new(ZOOM_PITCH_KNOTS).expect("the zoom's pitch knots rise");
    OrbitCamera(Orbit {
        focus: focus.to_array(),
        yaw,
        pitch: zoom_pitch.pitch_at(START_DISTANCE),
        distance: START_DISTANCE,
        min_distance: DISTANCE_LIMITS.0,
        max_distance: DISTANCE_LIMITS.1,
        min_pitch: PITCH_LIMITS.0,
        max_pitch: PITCH_LIMITS.1,
        zoom_step: ZOOM_STEP,
        zoom_pitch: Some(zoom_pitch),
        focus_bounds: Some([
            [-TERRAIN_HALF_SIZE, -TERRAIN_HALF_SIZE],
            [TERRAIN_HALF_SIZE, TERRAIN_HALF_SIZE],
        ]),
        pending_turn: 0.0,
    })
}

/// What moves the stalker's camera: right-drag rotates with the cursor locked,
/// the middle button and the arrows (or the window's edge) roam over the ground.
pub(super) fn stalker_controls() -> OrbitControls {
    OrbitControls {
        rotate_button: MouseButton::Right,
        pan_button: Some(MouseButton::Middle),
        pan_keys: Some(PAN_KEYS),
        edge_pan: Some(EDGE_MARGIN),
        drag_pan: DragPan::Ground,
        drag_pan_rate: DRAG_PAN_RATE,
        pan_rate: PAN_RATE,
        round_pan: true,
        grab_cursor: true,
    }
}

/// What the stalker's camera shows: the orbit, trailed on foot, kept half a
/// metre off the ground, its vehicles' turns eased in.
pub(super) fn stalker_view() -> OrbitView {
    let mut view = OrbitView::default();
    view.lag = Some(ON_FOOT_LAG);
    view.clearance = Some(GROUND_CLEARANCE);
    view.turn_rate = TURN_RATE;
    view
}

/// Runs the camera: `gt_camera`'s rig in `Update` (the stalker moves after the
/// input and before the placement, so the view follows the same frame), the
/// roam's aim and the ground clearance around it.
pub(super) fn add_camera(app: &mut App) {
    let mut wheel = MouseScrollPixelsPerLine::default();
    *wheel = WHEEL_PIXELS_PER_LINE;
    app.add_plugins(OrbitCameraPlugin {
        turn_keys: false,
        schedule: Update.intern(),
    })
    .insert_resource(wheel)
    .configure_sets(
        Update,
        OrbitCameraSystems.run_if(in_state(InGamePhase::Running)),
    )
    .configure_sets(Update, OrbitCameraMouse.run_if(in_state(CutScene::Off)))
    // The open map owns the arrows (`map_closed`), and the slide and this
    // roam are ordered after the same toggle (`ui::MapArrows`), so a held
    // arrow slides the map or roams the camera in a frame, never both.
    .configure_sets(
        Update,
        OrbitCameraPan
            .run_if(in_state(CutScene::Off))
            .run_if(map_closed)
            .after(MapArrows),
    )
    .configure_sets(Update, OrbitCameraPlace.run_if(in_state(CutScene::Off)))
    // The stalker moves with the view a frame after the drags and the roam.
    .configure_sets(
        Update,
        (OrbitCameraMouse, OrbitCameraPan).before(issue_move_order),
    )
    .add_systems(
        Update,
        // Before the pans, so this frame's keys are the list's or the view's.
        hold_arrows_for_inventory.before(OrbitCameraPan),
    )
    .add_systems(
        Update,
        // A pause holds it with the pans: it is not in the rig's own sets.
        // After the map's keys like them, so it reads this frame's M toggle.
        aim_focus
            .after(MapArrows)
            .after(OrbitCameraMouse)
            .before(OrbitCameraPan)
            .run_if(in_state(CutScene::Off))
            .run_if(in_state(InGamePhase::Running))
            .run_if(map_closed),
    )
    .add_systems(Update, settle_roam.in_set(OrbitCameraAdjust))
    .add_systems(
        Update,
        aim_view
            .after(move_player)
            .after(drive_vehicle)
            .after(steer_carrier)
            .after(fly_galosh)
            .after(OrbitCameraAdjust)
            .before(OrbitCameraPlace)
            .run_if(in_state(CutScene::Off))
            .run_if(in_state(InGamePhase::Running)),
    )
    .add_systems(Update, floor_under_eye.in_set(OrbitCameraFloor))
    .add_systems(
        Update,
        // A pause holds the ears with the camera.
        place_ears
            .after(OrbitCameraPlace)
            .run_if(in_state(CutScene::Off))
            .run_if(in_state(InGamePhase::Running)),
    )
    .add_systems(
        Update,
        fit_view_to_zoom
            .after(OrbitCameraPlace)
            .run_if(in_state(InGamePhase::Running)),
    );
}

/// The open map owns the arrow keys (M, `ui/map_view.rs::scroll_map`), so the
/// roam stands down behind it: this is the pans' run condition, and it is half
/// of the one rule that keeps a held arrow from moving both the map and the
/// camera; the other half is the ordering of the pans and `aim_focus` after the
/// map's own key systems (`ui::MapArrows`), so all read the open state the M
/// toggle has just settled in the same frame.
pub(super) fn map_closed(maps: Query<&Visibility, With<MapOverlay>>) -> bool {
    !map_is_open(maps)
}

/// Keeps the arrow keys to the carried list while it is open (`ui/inventory.rs`
/// has them then): the rig pans with whatever keys its controls name, so they
/// are taken out of the controls and given back when the list closes. The
/// ground drag and the window's edge pan still roam meanwhile, as they did.
pub(super) fn hold_arrows_for_inventory(
    list: Option<Res<State<InventoryView>>>,
    mut cameras: Query<&mut OrbitControls, With<ViewRoam>>,
) {
    let listing = list.is_some_and(|view| *view.get() == InventoryView::Open);
    for mut controls in &mut cameras {
        if listing && controls.pan_keys.is_some() {
            controls.pan_keys = None;
        } else if !listing && controls.pan_keys.is_none() {
            controls.pan_keys = Some(PAN_KEYS);
        }
    }
}

/// Puts the orbit's focus where the pans start from: the roam point while P
/// holds one, else the stalker's feet. P toggles the free camera (held where it
/// is) and C always brings the view back to the stalker; on those frames the
/// pan is dropped, as today.
pub(super) fn aim_focus(
    keys: Res<ButtonInput<KeyCode>>,
    players: Query<&Transform, With<Player>>,
    mut cameras: Query<(&mut OrbitCamera, &mut ViewRoam)>,
) {
    let Ok((mut orbit, mut roam)) = cameras.single_mut() else {
        return;
    };
    if keys.just_pressed(KeyCode::KeyC) {
        roam.free_focus = None;
        roam.aimed = None;
        return;
    }
    if keys.just_pressed(KeyCode::KeyP) {
        roam.free_focus = match roam.free_focus {
            Some(_) => None,
            None => players.single().ok().map(|player| player.translation.xz()),
        };
        roam.aimed = None;
        return;
    }
    let Some(aim) = roam
        .free_focus
        .or_else(|| players.single().ok().map(|player| player.translation.xz()))
    else {
        return;
    };
    orbit.0.focus[0] = aim.x;
    orbit.0.focus[2] = aim.y;
    roam.aimed = Some(aim);
}

/// Takes the pans' move as the roam's new ground point: the crate's bounds have
/// clamped the focus already.
pub(super) fn settle_roam(mut cameras: Query<(&mut OrbitCamera, &mut ViewRoam)>) {
    let Ok((orbit, mut roam)) = cameras.single_mut() else {
        return;
    };
    let Some(aimed) = roam.aimed.take() else {
        return;
    };
    let moved = Vec2::new(orbit.0.focus[0], orbit.0.focus[2]);
    if moved != aimed {
        roam.free_focus = Some(moved);
    }
}

/// Where the view looks this frame: the roam point over the ground, or the
/// stalker (higher while they ride), trailed at the speeds that gait allows.
pub(super) fn aim_view(
    terrain: Res<Terrain>,
    players: Query<(&Transform, Option<&Driving>), With<Player>>,
    mut cameras: Query<(&mut OrbitCamera, &ViewRoam, &mut OrbitView)>,
) {
    let Ok((player, driving)) = players.single() else {
        return;
    };
    let Ok((mut orbit, roam, mut view)) = cameras.single_mut() else {
        return;
    };
    let seated = driving.is_some();
    let height = if seated {
        SEATED_LOOK_HEIGHT
    } else {
        LOOK_HEIGHT
    };
    let focus = match roam.free_focus {
        Some(at) => at.extend(terrain.mesh_height_at(at) + LOOK_HEIGHT).xzy(),
        None => player.translation + Vec3::Y * height,
    };
    orbit.0.focus = focus.to_array();
    view.lag = Some(if seated { SEATED_LAG } else { ON_FOOT_LAG });
}

/// The ground under the eye this frame shows: the terrain, over its rendered
/// surface. The crate lifts the eye clear of it by its clearance.
pub(super) fn floor_under_eye(
    terrain: Res<Terrain>,
    mut views: Query<&mut OrbitView, With<OrbitCamera>>,
) {
    for mut view in &mut views {
        let [x, _, z] = view.eye();
        view.floor = terrain
            .height_at(x, z)
            .max(terrain.mesh_height_at(Vec2::new(x, z)));
    }
}

/// Hears the Zone from where the camera looks, facing as it does.
pub(super) fn place_ears(
    cameras: Query<(&Transform, &OrbitView), With<OrbitCamera>>,
    mut ears: EarsPose,
) {
    let Ok((camera, view)) = cameras.single() else {
        return;
    };
    for mut pose in &mut ears {
        *pose = Transform::from_translation(Vec3::from_array(view.focus()))
            .with_rotation(camera.rotation);
    }
}

/// Keeps the far plane, the sun's shadow cascades and the focus's detail
/// streaming in step with the zoom, and the cascades with the GPU governor's
/// shadow level.
pub(super) fn fit_view_to_zoom(
    mut commands: Commands,
    mut cameras: Query<(&OrbitCamera, &mut Projection)>,
    ears: Query<Entity, With<Ears>>,
    mut suns: Query<&mut CascadeShadowConfig, With<DirectionalLight>>,
    quality: Option<Res<GpuQuality>>,
    mut fitted: Local<f32>,
) {
    let Ok((orbit, mut projection)) = cameras.single_mut() else {
        return;
    };
    let distance = orbit.0.distance;
    let requality = quality.as_ref().is_some_and(|quality| quality.is_changed());
    if (distance / *fitted - 1.0).abs() < 0.05 && !suns.is_empty() && !requality {
        return;
    }
    *fitted = distance;
    if let Projection::Perspective(perspective) = &mut *projection {
        perspective.far = CAMERA_FAR.max(distance * 2.5 + 800.0);
    }
    let shadows = LADDER[quality.map_or(BALANCED, |quality| quality.level)];
    for mut cascades in &mut suns {
        *cascades = shadows.cascades_at(distance);
    }
    for ears in &ears {
        if distance < DETAIL_ZOOM {
            commands.entity(ears).insert(StreamAnchor);
        } else {
            commands.entity(ears).remove::<StreamAnchor>();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::ui::map_view::MapView;
    use crate::world::BASE;

    /// A minimum app for the camera's own systems: the crate's rig, the ground,
    /// the input it reads and the one camera, without the game's states.
    fn camera_app(controls: OrbitControls, view: OrbitView) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(OrbitCameraPlugin {
                turn_keys: false,
                schedule: Update.intern(),
            })
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(Terrain::new())
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<MouseScrollPixelsPerLine>()
            .add_systems(
                Update,
                (
                    aim_view.before(OrbitCameraPlace),
                    floor_under_eye.in_set(OrbitCameraFloor),
                ),
            )
            .add_systems(Update, place_ears.after(OrbitCameraPlace));
        let base = Vec3::new(BASE.0, Terrain::new().height_at(BASE.0, BASE.1), BASE.1);
        let camera = app
            .world_mut()
            .spawn((
                stalker_orbit(0.0, base + Vec3::Y * LOOK_HEIGHT),
                controls,
                view,
                ViewRoam::default(),
                Transform::IDENTITY,
            ))
            .id();
        (app, camera)
    }

    #[test]
    fn chase_focus_and_zoom_ease_but_respawn_resets_follow() {
        let terrain = Terrain::new();
        let base = Vec3::new(BASE.0, terrain.height_at(BASE.0, BASE.1), BASE.1);
        let (mut app, camera) = camera_app(stalker_controls(), stalker_view());
        let world = app.world_mut();
        let car = world.spawn_empty().id();
        let player = world
            .spawn((
                Player::default(),
                Transform::from_translation(base),
                Driving(car),
            ))
            .id();
        app.update();

        let world = app.world_mut();
        world
            .get_mut::<Transform>(player)
            .expect("player")
            .translation
            .x += 1.0;
        world
            .get_mut::<OrbitCamera>(camera)
            .expect("orbit")
            .0
            .distance = 12.0;
        app.update();
        let view = app.world().get::<OrbitView>(camera).expect("view").clone();
        assert!(
            (base.x..base.x + 0.8).contains(&view.focus()[0]),
            "the focus trails, at {:?}",
            view.focus()
        );
        let separation = Vec3::from_array(view.eye()).distance(Vec3::from_array(view.focus()));
        assert!((12.0..START_DISTANCE).contains(&separation), "{separation}");

        let world = app.world_mut();
        world
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = base;
        world.entity_mut(player).remove::<Driving>();
        {
            let mut cameras = world.query::<(&mut OrbitCamera, &mut ViewRoam, &mut OrbitView)>();
            let (mut orbit, mut roam, mut view) = cameras
                .single_mut(world)
                .expect("the camera's orbit, roam and view");
            reset_heading(&mut roam, &mut orbit.0, &mut view, 0.0);
        }
        app.update();
        let view = app.world().get::<OrbitView>(camera).expect("view").clone();
        assert_eq!(
            view.focus(),
            (base + Vec3::Y * LOOK_HEIGHT).to_array(),
            "the reset snaps to the stalker"
        );
        let separation = Vec3::from_array(view.eye()).distance(Vec3::from_array(view.focus()));
        assert!((separation - 12.0).abs() < 1e-4, "{separation}");
    }

    #[test]
    fn the_ears_hear_from_the_focus_facing_as_the_camera_does() {
        let (mut app, camera) = camera_app(stalker_controls(), stalker_view());
        app.world_mut()
            .get_mut::<OrbitCamera>(camera)
            .expect("orbit")
            .0
            .yaw = 0.7;
        app.world_mut()
            .spawn((Player::default(), Transform::from_xyz(0.0, 0.0, 0.0)));
        let ears = app.world_mut().spawn((Ears, Transform::IDENTITY)).id();
        app.update();

        let world = app.world();
        let view = world.get::<OrbitView>(camera).expect("view");
        let camera_pose = world.get::<Transform>(camera).expect("camera pose");
        let ears_pose = world.get::<Transform>(ears).expect("ears pose");
        assert_eq!(ears_pose.translation, Vec3::from_array(view.focus()));
        // Not `angle_between`: its arc cosine turns one ulp into 7e-4 rad.
        assert!(ears_pose.rotation.abs_diff_eq(camera_pose.rotation, 1e-5));
        assert!((ears_pose.right().as_vec3() - camera_pose.right().as_vec3()).length() < 1e-5);
        let heard = world
            .get::<SpatialListener>(ears)
            .expect("Ears carry the listener");
        let wanted = crate::audio::listener();
        assert_eq!(heard.right_ear_offset, wanted.right_ear_offset);
        assert_eq!(heard.left_ear_offset, wanted.left_ear_offset);
    }

    #[test]
    fn default_orbit_sits_behind_and_above_the_stalker() {
        let orbit = stalker_orbit(0.0, Vec3::ZERO);
        let offset = Vec3::from_array(orbit.0.eye());
        assert!(offset.z > 0.0 && offset.y > 0.0, "offset {offset}");
        assert!(offset.x.abs() < 1e-5);
        assert!((offset.length() - START_DISTANCE).abs() < 1e-4);
    }

    /// The game's own map -- `UiPlugin`'s real M toggle and real arrow slide --
    /// with the game's real camera behind its real gates, wired exactly as
    /// `add_camera` wires it. A tenth of a second a frame, so a held arrow moves
    /// a measurable step.
    ///
    /// `hud_app` already holds the three things the camera needs, so this
    /// fixture spawns none of them again: its `PlayerCamera` requires the one
    /// `OrbitCamera` (a second one makes `cameras.single_mut()` fail and the
    /// roam returns at its first line without moving anything), the `Player`
    /// whose `Transform` is the roam's origin while no free focus is set, and
    /// the `PrimaryWindow`. That window is `Window::default()`, which is
    /// focused; it is its absent cursor that keeps the window-edge push off.
    fn map_and_roam_app() -> (App, Entity) {
        let mut app = crate::ui::tests::hud_app();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )));
        add_camera(&mut app);
        let mut orbits = app
            .world_mut()
            .query_filtered::<Entity, With<OrbitCamera>>();
        let camera = orbits
            .single(app.world())
            .expect("the player camera's orbit, and no second one");
        // The game's own camera on it: `hud_app` spawns `PlayerCamera`, which
        // requires the crate's default orbit and controls.
        app.world_mut().entity_mut(camera).insert((
            stalker_orbit(0.0, Vec3::ZERO),
            stalker_controls(),
            stalker_view(),
            ViewRoam::default(),
        ));
        app.update();
        (app, camera)
    }

    /// The one `Player` the `hud_app` fixture spawned.
    fn player(app: &mut App) -> Entity {
        let mut query = app.world_mut().query_filtered::<Entity, With<Player>>();
        query.single(app.world()).expect("the fixture's stalker")
    }

    fn free_focus(app: &App, camera: Entity) -> Option<Vec2> {
        app.world()
            .get::<ViewRoam>(camera)
            .expect("the camera's roam")
            .free_focus
    }

    fn map_open(app: &mut App) -> bool {
        let world = app.world_mut();
        let mut maps = world.query_filtered::<&Visibility, With<MapOverlay>>();
        maps.single(world)
            .is_ok_and(|shown| *shown != Visibility::Hidden)
    }

    /// Holds the key down, as the keyboard's repeat keeps it.
    fn hold(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
    }

    /// Lets the key go and forgets the press with it, as `keyboard_input_system`
    /// does on its own frame.
    fn let_go(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
    }

    /// One frame of that app, saying who moved: the map's view, and the camera's
    /// roam (`free_focus`). The frame's new presses are forgotten afterwards, as
    /// `keyboard_input_system` does, so a held key stays held and a tapped one
    /// is tapped once.
    fn map_or_roam_frame(
        (app, camera): (&mut App, Entity),
        view: &mut MapView,
        roam: &mut Option<Vec2>,
    ) -> (bool, bool) {
        app.update();
        let now = *app.world().resource::<MapView>();
        let slid = now != *view;
        *view = now;
        let now = free_focus(app, camera);
        let roamed = now != *roam;
        *roam = now;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        (slid, roamed)
    }

    /// A view zoomed in from the painted map and centred, away from the sheet's
    /// edges, so a few frames of slide have room to move.
    fn centred_zoom() -> MapView {
        MapView {
            zoom: 2.0,
            center: Vec2::splat(0.5),
        }
    }

    #[test]
    fn a_held_arrow_slides_the_map_opening_and_roams_the_frame_it_closes_but_never_both() {
        let (mut app, camera) = map_and_roam_app();
        let mut view = centred_zoom();
        app.insert_resource(view);
        let mut roam = None;
        assert!(!map_open(&mut app), "the map starts closed");
        hold(&mut app, KeyCode::ArrowRight);
        // Closed: the roam has the arrow, the hidden map slides nothing.
        for frame in 0..3 {
            let (slid, roamed) = map_or_roam_frame((&mut app, camera), &mut view, &mut roam);
            assert!(roamed, "the closed map roams, frame {frame}");
            assert!(!slid, "the hidden map slides nothing, frame {frame}");
        }
        let stopped = roam;
        // M opens the map with the arrow still held: the opening frame is the
        // map's, because the toggle settles the open state before the slide and
        // the roam read it.
        hold(&mut app, KeyCode::KeyM);
        let (slid, roamed) = map_or_roam_frame((&mut app, camera), &mut view, &mut roam);
        let_go(&mut app, KeyCode::KeyM);
        assert!(map_open(&mut app), "M opened the map");
        assert!(slid, "the opening frame slides the view");
        assert!(!roamed, "and the camera stays");
        assert_eq!(
            roam, stopped,
            "the opening frame left the camera where it was"
        );
        // Open: every frame is the map's.
        for frame in 0..4 {
            let (slid, roamed) = map_or_roam_frame((&mut app, camera), &mut view, &mut roam);
            assert!(slid, "the open map slides, frame {frame}");
            assert!(!roamed, "behind it the camera stays, frame {frame}");
        }
        // M closes it with the arrow still held: that frame is the camera's, and
        // the view stays exactly where the last slide left it.
        let rested = view;
        hold(&mut app, KeyCode::KeyM);
        let (slid, roamed) = map_or_roam_frame((&mut app, camera), &mut view, &mut roam);
        let_go(&mut app, KeyCode::KeyM);
        assert!(!map_open(&mut app), "M closed the map");
        assert!(!slid, "the closing frame slides nothing");
        assert!(roamed, "the closing frame roams");
        assert_eq!(view, rested, "the closing frame left the view where it was");
        // And the frames after it: the roam, nothing else.
        for frame in 0..3 {
            let (slid, roamed) = map_or_roam_frame((&mut app, camera), &mut view, &mut roam);
            assert!(roamed, "the closed map roams again, frame {frame}");
            assert!(!slid, "and the map stays still, frame {frame}");
        }
    }

    #[test]
    fn the_open_carried_list_keeps_the_arrows() {
        let (mut app, camera) = map_and_roam_app();
        let list = |app: &mut App, view: InventoryView| {
            app.world_mut()
                .resource_mut::<NextState<InventoryView>>()
                .set(view);
            app.update();
        };
        list(&mut app, InventoryView::Open);
        hold(&mut app, KeyCode::ArrowRight);
        hold(&mut app, KeyCode::ArrowUp);
        for frame in 0..5 {
            app.update();
            assert_eq!(free_focus(&app, camera), None, "frame {frame}");
        }
        let_go(&mut app, KeyCode::ArrowUp);
        list(&mut app, InventoryView::Closed);
        assert!(free_focus(&app, camera).is_some(), "the closed list roams");
    }

    #[test]
    fn a_pause_freezes_the_open_maps_slide_and_resuming_carries_it_on() {
        let (mut app, camera) = map_and_roam_app();
        let mut view = centred_zoom();
        app.insert_resource(view);
        let mut roam = None;
        hold(&mut app, KeyCode::ArrowRight);
        hold(&mut app, KeyCode::KeyM);
        let (slid, _) = map_or_roam_frame((&mut app, camera), &mut view, &mut roam);
        let_go(&mut app, KeyCode::KeyM);
        assert!(map_open(&mut app), "the map is open");
        assert!(slid, "the opening frame slides");
        let rested = view;
        // Pausing on a map-open frame: the slide stops where it was, and the
        // roam waits with it.
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        for frame in 0..3 {
            let (slid, roamed) = map_or_roam_frame((&mut app, camera), &mut view, &mut roam);
            assert!(!slid, "the paused map slides nothing, frame {frame}");
            assert!(!roamed, "nor does the camera roam, frame {frame}");
        }
        assert_eq!(view, rested, "the paused map stayed where it was");
        // Resumed, the held arrow slides it again from there.
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        let (slid, roamed) = map_or_roam_frame((&mut app, camera), &mut view, &mut roam);
        assert!(slid, "the resumed map slides again");
        assert!(!roamed, "still behind the open map");
        assert!(
            view.center.x > rested.center.x,
            "east, from {rested:?} to {view:?}"
        );
    }

    #[test]
    fn panning_roams_freely_inside_the_map_and_p_follows_again() {
        let (mut app, camera) = map_and_roam_app();
        let player = player(&mut app);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("the stalker's pose")
            .translation = Vec3::new(40.0, 0.0, -120.0);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Middle);
        app.world_mut()
            .resource_mut::<AccumulatedMouseMotion>()
            .delta = Vec2::new(0.0, 1.0e7);
        app.update();
        // Dragging the ground down roams forward (-Z at yaw 0), up to the map edge.
        assert_eq!(
            free_focus(&app, camera),
            Some(Vec2::new(40.0, -TERRAIN_HALF_SIZE))
        );
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Middle);
        let press_p = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyP);
            keys.clear();
            keys.press(KeyCode::KeyP);
            app.update();
            free_focus(app, camera)
        };
        assert_eq!(press_p(&mut app), None);
        // P alone detaches the view where the stalker stands.
        assert_eq!(
            press_p(&mut app),
            Some(
                app.world()
                    .get::<Transform>(player)
                    .expect("player")
                    .translation
                    .xz()
            )
        );
    }

    #[test]
    fn c_always_brings_the_view_back_to_the_stalker() {
        let (mut app, camera) = map_and_roam_app();
        app.world_mut()
            .get_mut::<ViewRoam>(camera)
            .expect("roam")
            .free_focus = Some(Vec2::new(900.0, 300.0));
        for _ in 0..2 {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyC);
            keys.clear();
            keys.press(KeyCode::KeyC);
            app.update();
            let roam = app.world().get::<ViewRoam>(camera).expect("roam");
            assert!(!roam.roaming(), "C follows the stalker and never detaches");
        }
    }

    #[test]
    fn heading_turns_forward_with_the_camera() {
        let orbit = stalker_orbit(std::f32::consts::FRAC_PI_2, Vec3::ZERO);
        // Camera swung round to the stalker's +X side, so forward is -X.
        let forward = heading(&orbit.0) * Vec3::NEG_Z;
        assert!((forward - Vec3::NEG_X).length() < 1e-5, "forward {forward}");
        assert!(orbit.0.eye()[0] > 0.0);
    }
}
