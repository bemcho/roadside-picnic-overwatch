//! The Borscht's hall as a cut-scene set, and its people that evening.
//!
//! The hall (a Tripo diorama, roof and front wall cut away) stands
//! `SET_DEPTH` under the Borscht's own ground, on a render layer of its own
//! (`SET_LAYER`), so only interior shots (`Shot::inside`) see it and only its
//! own lamps light it. A black box around it hides the sky behind the open
//! sides. The people follow the script's beats (`evening.rs`) by the reel's
//! clock: where each is, facing where, doing what; Red and Guta's walk home
//! is in the street, on the town's layer. All of it is raised when the
//! epilogue begins and struck when its reel ends or is skipped.

use std::time::Duration;

use bevy::app::Propagate;
use bevy::camera::visibility::RenderLayers;
use bevy::gltf::Gltf;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use gt_cutscene::CutscenePlaying;

use super::cutscene::Takes;
use super::evening::{self, Beat};
use super::{Chapter, Stage, StageBegan};
use crate::assets::gpu_scans::GpuScans;
use crate::assets::{BORSCHT_HALL, BORSCHT_PEOPLE};
use crate::world::{Indoors, Terrain, borscht};

/// The set's render layer (0 is the world, 1 and 2 the Golden Sphere's).
const SET_LAYER: usize = 3;
/// How far under the Borscht's ground the set's floor lies.
const SET_DEPTH: f32 = 60.0;
/// Interior shots: the set's layer at a dim bar's exposure.
pub(super) const INDOORS: Indoors = Indoors {
    layer: SET_LAYER,
    ev100: 5.0,
};
/// The rigs stand 0.977 m tall; this makes them about 1.8 m, as the crew.
const MODEL_SCALE: f32 = 1.84;
const BLEND: Duration = Duration::from_millis(400);
/// The hall's file, for the scan budget before its first load measures it.
const HALL_FILE_BYTES: u64 = 61 << 20;

/// The black box around the set, its half size in meters.
const BOX_HALF: f32 = 20.0;
/// A bare bulb, in lumens, and where the set's hang: over each table and the bar.
const BULB_LUMENS: f32 = 1800.0;
const BULB_COLOR: Color = Color::srgb(1.0, 0.72, 0.42);
const BULBS: [Vec3; 6] = [
    Vec3::new(-1.66, 2.25, -0.9),
    Vec3::new(-0.52, 2.25, -0.9),
    Vec3::new(0.82, 2.25, -0.9),
    Vec3::new(2.11, 2.25, -0.9),
    Vec3::new(-0.5, 2.3, 1.3),
    Vec3::new(1.0, 2.3, 1.3),
];
const SHADOWED_BULB: usize = 2;
/// The four windows on the -Z wall: centre (x, height) and pane size, from
/// orthographic renders of the hall (`tools/place_borscht_hall.py`).
const WINDOWS: [f32; 4] = [-1.85, -0.78, 0.79, 1.89];
const WINDOW_HEIGHT: f32 = 1.6;
const WINDOW_SIZE: Vec2 = Vec2::new(0.64, 0.86);
/// The window wall's inner face, and the panes just in front of it.
const WINDOW_WALL: f32 = -1.5;
/// Afternoon sun through the windows: a spot from each, in lumens, and the
/// panes' own glow over the glass, in nits.
const WINDOW_LUMENS: f32 = 9000.0;
const WINDOW_NITS: f32 = 60.0;
const SUN_COLOR: Color = Color::srgb(1.0, 0.78, 0.5);
/// The silver cobweb's threads, set-local (from, to).
const THREAD_RADIUS: f32 = 0.004;
/// The lamp over the Borscht's door, for Red and Guta in the street: meters
/// from the Borscht's middle (toward the junction, and to the left), its
/// height and lumens.
/// The camera holds EV 9 at night, so it hangs close over where they meet.
const DOOR_LAMP: Vec2 = Vec2::new(0.4, 12.0);
const DOOR_LAMP_HEIGHT: f32 = 2.8;
const DOOR_LAMP_LUMENS: f32 = 30_000.0;

/// Who is in the Borscht that evening; the index into `BORSCHT_PEOPLE`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Who {
    Red,
    Ernest,
    Noonan,
    Gutalin,
    Creon,
    Guta,
    Stalker,
    Waitress,
}

/// The people's clips, by the names the rigs export them under
/// (`tools/rig_stalker.py --tavern`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Clip {
    Idle,
    Walk,
    Sit,
    SitTalk,
    SitDrink,
    Asleep,
    Wipe,
    Pour,
    Lean,
}

const CLIPS: [Clip; 9] = [
    Clip::Idle,
    Clip::Walk,
    Clip::Sit,
    Clip::SitTalk,
    Clip::SitDrink,
    Clip::Asleep,
    Clip::Wipe,
    Clip::Pour,
    Clip::Lean,
];

impl Clip {
    fn name(self) -> &'static str {
        match self {
            Clip::Idle => "Idle",
            Clip::Walk => "Walk",
            Clip::Sit => "Sit",
            Clip::SitTalk => "SitTalk",
            Clip::SitDrink => "SitDrink",
            Clip::Asleep => "Asleep",
            Clip::Wipe => "Wipe",
            Clip::Pour => "Pour",
            Clip::Lean => "Lean",
        }
    }
}

/// Where someone's beats place them: in the hall, or in the street outside.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ground {
    Hall,
    Street,
}

/// The evening under way: where the set stands and the street it faces.
#[derive(Resource)]
pub(super) struct Evening {
    borscht: Vec2,
    junction: Vec2,
    /// Each person's file, for its clips by name.
    files: Vec<Handle<Gltf>>,
}

impl Evening {
    /// A street spot `at.y` meters from the Borscht's middle toward the
    /// junction it faces and `at.x` to that line's left, and a facing turned
    /// the same way.
    fn street(&self, at: Vec2) -> Vec2 {
        self.borscht + self.turn(at)
    }

    fn turn(&self, along: Vec2) -> Vec2 {
        let ahead = (self.junction - self.borscht).normalize_or(Vec2::Y);
        ahead * along.y + ahead.perp() * along.x
    }
}

/// Where the set stands under the Borscht whose middle (on its ground) is `borscht`.
pub(super) fn set_origin(borscht: Vec3) -> Vec3 {
    borscht - Vec3::Y * SET_DEPTH
}

/// Everything raised for the evening, struck with it.
#[derive(Component)]
pub(super) struct EveningRoot;

/// The set's root, until its hall is in.
#[derive(Component)]
pub(super) struct Undressed;

/// One of the evening's people: their part, and what they are doing now.
#[derive(Component)]
pub(super) struct Regular {
    who: Who,
    ground: Ground,
    beats: &'static [Beat],
    clip: Clip,
}

/// The animation player in a person's model, and the clip it shows.
#[derive(Component)]
pub(super) struct RegularAnimator {
    owner: Entity,
    nodes: [AnimationNodeIndex; CLIPS.len()],
    shown: Option<Clip>,
}

#[derive(Component)]
pub(super) enum SetLamp {
    Bulb,
    Window,
}

#[derive(Component)]
pub(super) struct Thread;

/// The window panes' glow, brightened and dimmed with the hour of the evening.
#[derive(Resource)]
pub(super) struct PaneGlow(Handle<StandardMaterial>);

/// Raises the set under the Borscht and the evening's people as the
/// epilogue begins; the hall's scan streams in behind the opening cards.
pub(super) fn raise_evening(
    mut commands: Commands,
    mut began: MessageReader<StageBegan>,
    (server, terrain, takes): (Res<AssetServer>, Res<Terrain>, Option<Res<Takes>>),
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let done = began.read().any(|&StageBegan(stage)| stage == Stage::Done);
    // Only under a reel: its end is what strikes the set.
    if !done || takes.is_none() {
        return;
    }
    let ground = |at: Vec2| at.extend(terrain.mesh_height_at(at)).xzy();
    let (middle, junction) = borscht();
    let (borscht, junction) = (ground(middle), ground(junction));
    let origin = set_origin(borscht);
    let commands = &mut commands;
    let (meshes, materials) = (meshes.as_mut(), materials.as_mut());
    let set = commands
        .spawn((
            EveningRoot,
            Undressed,
            Transform::from_translation(origin),
            Visibility::default(),
            Propagate(RenderLayers::layer(SET_LAYER)),
        ))
        .id();
    let street = commands
        .spawn((EveningRoot, Transform::default(), Visibility::default()))
        .id();
    let ahead = (junction - borscht).xz().normalize_or(Vec2::Y);
    let lamp = borscht.xz() + ahead * DOOR_LAMP.y + ahead.perp() * DOOR_LAMP.x;
    commands.spawn((
        PointLight {
            color: BULB_COLOR,
            intensity: DOOR_LAMP_LUMENS,
            range: 18.0,
            radius: 0.1,
            ..default()
        },
        Transform::from_translation(
            lamp.extend(terrain.mesh_height_at(lamp) + DOOR_LAMP_HEIGHT)
                .xzy(),
        ),
        ChildOf(street),
    ));
    let glow = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::BLACK,
        alpha_mode: AlphaMode::Add,
        unlit: true,
        ..default()
    });
    commands.insert_resource(PaneGlow(glow.clone()));
    dress_box(commands, set, meshes, materials);
    hang_lamps(
        commands,
        set,
        meshes.add(Rectangle::from_size(WINDOW_SIZE)),
        glow,
    );
    string_cobweb(commands, set, meshes, materials);
    let files = BORSCHT_PEOPLE
        .map(|path| server.load::<Gltf>(path))
        .to_vec();
    for &(who, ground, beats) in evening::PARTS {
        let path = BORSCHT_PEOPLE[who as usize];
        let parent = if ground == Ground::Hall { set } else { street };
        commands
            .spawn((
                Regular {
                    who,
                    ground,
                    beats,
                    clip: Clip::Idle,
                },
                Transform::default(),
                Visibility::Hidden,
                ChildOf(parent),
            ))
            .with_children(|person| {
                person
                    .spawn((
                        Transform::from_scale(Vec3::splat(MODEL_SCALE)),
                        WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(path))),
                    ))
                    .observe(attach_regular_animator);
            });
    }
    commands.insert_resource(Evening {
        borscht: borscht.xz(),
        junction: junction.xz(),
        files,
    });
}

/// An unlit black box round the set: what shows past its open sides.
fn dress_box(
    commands: &mut Commands,
    set: Entity,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::from_length(BOX_HALF * 2.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::BLACK,
            unlit: true,
            cull_mode: None,
            ..default()
        })),
        Transform::from_xyz(0.0, BOX_HALF - 1.0, 0.0),
        NotShadowCaster,
        ChildOf(set),
    ));
}

/// The bulbs over the tables and the bar, and the windows' sun and glow.
fn hang_lamps(
    commands: &mut Commands,
    set: Entity,
    pane: Handle<Mesh>,
    glow: Handle<StandardMaterial>,
) {
    for (index, at) in BULBS.into_iter().enumerate() {
        commands.spawn((
            SetLamp::Bulb,
            PointLight {
                color: BULB_COLOR,
                intensity: 0.0,
                range: 8.0,
                radius: 0.03,
                // Every shadowed light adds six views, each with buffers sized
                // to the whole world's meshes: six bulbs ran a 6 GB card out
                // of memory. One shadowed bulb, over the window table.
                shadow_maps_enabled: index == SHADOWED_BULB,
                ..default()
            },
            Transform::from_translation(at),
            ChildOf(set),
        ));
    }
    for x in WINDOWS {
        let glass = Vec3::new(x, WINDOW_HEIGHT, WINDOW_WALL + 0.01);
        commands.spawn((
            Mesh3d(pane.clone()),
            MeshMaterial3d(glow.clone()),
            Transform::from_translation(glass),
            NotShadowCaster,
            ChildOf(set),
        ));
        // Low afternoon sun slanting in and down across the tables.
        commands.spawn((
            SetLamp::Window,
            SpotLight {
                color: SUN_COLOR,
                intensity: 0.0,
                range: 9.0,
                radius: 0.3,
                inner_angle: 0.35,
                outer_angle: 0.8,
                ..default()
            },
            Transform::from_translation(glass + Vec3::Z * 0.05)
                .looking_at(Vec3::new(x + 0.6, 0.0, 0.9), Vec3::Y),
            ChildOf(set),
        ));
    }
}

/// The silver threads seen across the bar at the news, hidden till then.
fn string_cobweb(
    commands: &mut Commands,
    set: Entity,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let silver = materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.87, 0.9),
        emissive: LinearRgba::rgb(2.0, 2.1, 2.4),
        metallic: 1.0,
        perceptual_roughness: 0.2,
        ..default()
    });
    let strand = meshes.add(Cylinder::new(THREAD_RADIUS, 1.0));
    for (from, to) in evening::COBWEB {
        let along = (to - from).normalize_or(Vec3::Y);
        commands.spawn((
            Thread,
            Mesh3d(strand.clone()),
            MeshMaterial3d(silver.clone()),
            Transform::from_translation((from + to) / 2.0)
                .with_rotation(Quat::from_rotation_arc(Vec3::Y, along))
                .with_scale(Vec3::new(1.0, from.distance(to), 1.0)),
            Visibility::Hidden,
            NotShadowCaster,
            ChildOf(set),
        ));
    }
}

/// Strikes the set and the people when the reel ends or is skipped.
pub(super) fn strike_evening(mut commands: Commands, roots: Query<Entity, With<EveningRoot>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
    commands.remove_resource::<Evening>();
    commands.remove_resource::<PaneGlow>();
}

/// Asks for the hall's scan while the evening plays, and puts it in the set
/// once it is on the GPU.
pub(super) fn dress_set(
    mut commands: Commands,
    (evening, chapter): (Option<Res<Evening>>, Res<Chapter>),
    mut scans: ResMut<GpuScans>,
    sets: Query<Entity, With<Undressed>>,
) {
    if evening.is_none() {
        // On the way home, into spare room only, so the hall is usually in
        // before the epilogue's cards end.
        if chapter.stage == Stage::Return {
            scans.estimate(BORSCHT_HALL, HALL_FILE_BYTES);
            scans.prefill(BORSCHT_HALL);
        }
        return;
    }
    scans.estimate(BORSCHT_HALL, HALL_FILE_BYTES);
    scans.want(BORSCHT_HALL, 0.0);
    let Some(hall) = scans.scene(BORSCHT_HALL) else {
        return;
    };
    for set in &sets {
        info!("The Borscht's hall is on the GPU; the evening's set is dressed");
        commands
            .entity(set)
            .remove::<Undressed>()
            .with_child((Transform::default(), WorldAssetRoot(hall.clone())));
    }
}

/// Builds a person's clips into a graph by name, once their model is in.
fn attach_regular_animator(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    evening: Option<Res<Evening>>,
    (gltfs, mut graphs): (Res<Assets<Gltf>>, ResMut<Assets<AnimationGraph>>),
    (models, regulars): (Query<&ChildOf>, Query<&Regular>),
    children: Query<&Children>,
    players: Query<(), With<AnimationPlayer>>,
) {
    let Some(evening) = evening else {
        return;
    };
    let Ok(owner) = models.get(ready.entity).map(ChildOf::parent) else {
        return;
    };
    let Ok(regular) = regulars.get(owner) else {
        return;
    };
    let Some(file) = gltfs.get(&evening.files[regular.who as usize]) else {
        return;
    };
    let idle = file
        .named_animations
        .get("Idle")
        .cloned()
        .unwrap_or_default();
    let clips = CLIPS.map(|clip| {
        file.named_animations
            .get(clip.name())
            .cloned()
            .unwrap_or_else(|| idle.clone())
    });
    let (graph, nodes) = AnimationGraph::from_clips(clips);
    let graph = graphs.add(graph);
    let nodes: [AnimationNodeIndex; CLIPS.len()] = nodes.try_into().expect("one node per clip");
    for entity in children.iter_descendants(ready.entity) {
        if players.contains(entity) {
            commands.entity(entity).insert((
                AnimationGraphHandle(graph.clone()),
                AnimationTransitions::new(),
                RegularAnimator {
                    owner,
                    nodes,
                    shown: None,
                },
            ));
        }
    }
}

/// Places everyone where their beats have them at this moment of the reel.
pub(super) fn follow_beats(
    reel: Option<Res<CutscenePlaying>>,
    evening: Option<Res<Evening>>,
    terrain: Res<Terrain>,
    mut regulars: Query<(&mut Regular, &mut Transform, &mut Visibility)>,
) {
    let (Some(reel), Some(evening)) = (reel, evening) else {
        return;
    };
    let now = reel.elapsed;
    for (mut regular, mut transform, mut visibility) in &mut regulars {
        let Some(pose) = evening::pose_at(regular.beats, now) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Inherited);
        let face = match regular.ground {
            Ground::Hall => {
                transform.translation = Vec3::new(pose.at.x, pose.rise, pose.at.y);
                pose.face
            }
            Ground::Street => {
                let at = evening.street(pose.at);
                transform.translation = at.extend(terrain.mesh_height_at(at)).xzy();
                evening.turn(pose.face)
            }
        };
        // The rigs face +Z.
        transform.rotation = Quat::from_rotation_y(face.x.atan2(face.y));
        regular.clip = pose.clip;
    }
}

/// Cross-fades each person to the clip their beat calls for.
pub(super) fn animate_regulars(
    regulars: Query<&Regular>,
    mut animators: Query<(
        &mut RegularAnimator,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
    )>,
) {
    for (mut animator, mut player, mut transitions) in &mut animators {
        let Ok(regular) = regulars.get(animator.owner) else {
            continue;
        };
        if animator.shown == Some(regular.clip) {
            continue;
        }
        let blend = if animator.shown.is_some() {
            BLEND
        } else {
            Duration::ZERO
        };
        let node = animator.nodes[CLIPS
            .iter()
            .position(|&clip| clip == regular.clip)
            .unwrap_or(0)];
        transitions.play(&mut player, node, blend).repeat();
        animator.shown = Some(regular.clip);
    }
}

/// The afternoon sun through the windows giving way to the bulbs, and the
/// cobweb showing at the news.
pub(super) fn light_the_set(
    reel: Option<Res<CutscenePlaying>>,
    glow: Option<Res<PaneGlow>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut bulbs: Query<(&SetLamp, &mut PointLight)>,
    mut windows: Query<(&SetLamp, &mut SpotLight)>,
    mut threads: Query<&mut Visibility, With<Thread>>,
) {
    let (Some(reel), Some(glow)) = (reel, glow) else {
        return;
    };
    let now = reel.elapsed;
    let (sun, lamps) = evening::light(now);
    for (_, mut bulb) in bulbs
        .iter_mut()
        .filter(|(lamp, _)| matches!(lamp, SetLamp::Bulb))
    {
        let intensity = BULB_LUMENS * lamps;
        if bulb.intensity != intensity {
            bulb.intensity = intensity;
        }
    }
    for (_, mut window) in windows
        .iter_mut()
        .filter(|(lamp, _)| matches!(lamp, SetLamp::Window))
    {
        let intensity = WINDOW_LUMENS * sun;
        if window.intensity != intensity {
            window.intensity = intensity;
        }
    }
    // The glass goes from the sun's gold to the dusk's blue. Touching the
    // material re-uploads it, so only when the light has changed.
    let gold = LinearRgba::from(SUN_COLOR) * sun;
    let dusk = LinearRgba::rgb(0.12, 0.16, 0.3) * (1.0 - sun) * 0.5;
    let emissive = (gold + dusk) * WINDOW_NITS * indoor_exposure();
    if materials
        .get(&glow.0)
        .is_some_and(|pane| pane.emissive != emissive)
        && let Some(mut pane) = materials.get_mut(&glow.0)
    {
        pane.emissive = emissive;
    }
    let cobweb = evening::cobweb_shows(now);
    for mut thread in &mut threads {
        thread.set_if_neq(if cobweb {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The indoor exposure as a multiplier, for emissive values given in nits.
fn indoor_exposure() -> f32 {
    bevy::camera::Exposure {
        ev100: INDOORS.ev100,
    }
    .exposure()
}
