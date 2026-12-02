//! Nuts (гайки): the stalker's oldest probe. G throws one toward the pointer,
//! from the ground or the galosh's deck, up to `RANGE` meters, on a ballistic
//! arc. Over an anomaly it gives the thing away: a bald yanks it sideways and
//! down and it sticks; a ghost flings it up; a bolt strikes at it; the jelly
//! swallows it; a cobweb's thread tears; on a heat patch it glows. A grinder
//! lets it pass. The nuts stay where they fall, as the novel's did, a
//! breadcrumb trail of the way tried.
//!
//! So that a nut reads from the tactical camera, it glints wherever it lies
//! and trails a faint streak in flight. It clinks down (`NutLanded`, heard in
//! `audio/nuts.rs`); a bald slams it flat as a coin, and a ring of pressed
//! grass runs out to the bald's edge, showing how far it reaches.

use std::f32::consts::FRAC_PI_2;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::ZoneRoot;
use super::anomalies::{
    Anomaly, AnomalyDischarged, AnomalyKind, Cycle, Found, STRIKE_WARNING, Sleep, phase, wake,
};
use crate::player::{Driving, Galosh, Player, PlayerCamera, cast_to_ground};
use crate::world::Terrain;

/// As far as a stalker throws a nut with any aim, in meters.
const RANGE: f32 = 12.0;
/// The oldest nut on the ground is picked up past this many.
const MAX_NUTS: usize = 60;
const NUT_SIZE: f32 = 0.035;
const GRAVITY: f32 = 9.81;
/// How a bald takes a nut: toward its middle and down, hard.
const BALD_PULL: f32 = 40.0;
/// The streak behind a nut in flight, in meters.
const STREAK: f32 = 1.2;
/// How long a bald's ring of pressed grass takes to reach its edge, in seconds.
const SLAM_SPREAD: f32 = 0.7;

#[derive(Component)]
pub(crate) struct Nut {
    velocity: Vec3,
    resting: bool,
    /// Throw count, so the oldest is the one picked up.
    order: u32,
    /// The anomaly it has shown, so it reacts once.
    shown: Option<Entity>,
}

/// What a nut came down on, for its sound.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Landing {
    Ground,
    Water,
    /// Slammed flat by a mosquito bald.
    Bald,
}

/// A nut came down at `at`.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct NutLanded {
    pub at: Vec3,
    pub on: Landing,
}

/// The ring of pressed grass a bald's slam sends out, born at `born` seconds.
#[derive(Component)]
pub(super) struct BaldSlam {
    born: f32,
    reach: f32,
}

/// A nut the story throws for the stalker, in a cut scene.
#[derive(Message)]
pub(crate) struct ThrowNut {
    pub from: Vec3,
    pub to: Vec3,
}

#[derive(Resource)]
pub(super) struct NutLook {
    mesh: Handle<Mesh>,
    steel: Handle<StandardMaterial>,
    glowing: Handle<StandardMaterial>,
    streak: (Handle<Mesh>, Handle<StandardMaterial>),
    ring: Handle<Mesh>,
}

pub(super) fn prepare_nuts(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(NutLook {
        mesh: meshes.add(Extrusion::new(RegularPolygon::new(NUT_SIZE, 6), NUT_SIZE)),
        // The glint is display-referred (no exposure weight), so a nut shows
        // as a bright speck by day and by night alike.
        steel: materials.add(StandardMaterial {
            base_color: Color::srgb(0.55, 0.55, 0.57),
            metallic: 0.9,
            perceptual_roughness: 0.35,
            emissive: LinearRgba::rgb(1.1, 1.05, 0.95),
            ..default()
        }),
        glowing: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.4, 0.1),
            emissive: LinearRgba::rgb(40.0, 8.0, 1.0),
            ..default()
        }),
        streak: (
            meshes.add(Cuboid::new(0.03, 0.03, STREAK)),
            materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.97, 0.88, 0.8),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                ..default()
            }),
        ),
        ring: meshes.add(Annulus::new(0.8, 1.0)),
    });
}

impl NutLook {
    /// A nut's mesh and its glinting steel: a stash's heap.
    pub(super) fn heap(&self) -> (Handle<Mesh>, Handle<StandardMaterial>) {
        (self.mesh.clone(), self.steel.clone())
    }
}

/// The launch velocity from `from` that lands on `to` (no farther than
/// `RANGE`), on a lob that takes longer the farther it goes.
pub(crate) fn lob(from: Vec3, to: Vec3) -> Vec3 {
    let across = (to - from).xz().clamp_length_max(RANGE);
    let flight = (across.length() / 9.0).clamp(0.45, 1.3);
    let rise = to.y - from.y;
    (across / flight)
        .extend((rise + 0.5 * GRAVITY * flight * flight) / flight)
        .xzy()
}

/// The stalker throwing a nut: on foot, or from the galosh's deck.
type Thrower<'w, 's> = Query<'w, 's, (&'static Transform, Option<&'static Driving>), With<Player>>;

/// The camera the pointer aims through.
type Aim<'w, 's> = Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<PlayerCamera>>;

pub(super) fn throw_nut(
    mut commands: Commands,
    (keys, terrain, look): (Res<ButtonInput<KeyCode>>, Res<Terrain>, Res<NutLook>),
    (window, cameras): (Single<&Window, With<PrimaryWindow>>, Aim),
    (stalkers, galoshes): (Thrower, Query<(), With<Galosh>>),
    roots: Query<Entity, With<ZoneRoot>>,
    nuts: Query<(Entity, &Nut)>,
    mut thrown: Local<u32>,
) {
    if !keys.just_pressed(KeyCode::KeyG) {
        return;
    }
    let (Ok((stalker, driving)), Ok(root)) = (stalkers.single(), roots.single()) else {
        return;
    };
    // Not from inside a car's armor.
    if driving.is_some_and(|driving| !galoshes.contains(driving.0)) {
        return;
    }
    let (Some(cursor), Ok((camera, eye))) = (window.cursor_position(), cameras.single()) else {
        return;
    };
    let Some(target) = camera
        .viewport_to_world(eye, cursor)
        .ok()
        .and_then(|ray| cast_to_ground(&terrain, ray))
    else {
        return;
    };
    let hand = stalker.translation + Vec3::Y * 1.5;
    pick_up_oldest(&mut commands, &nuts);
    *thrown += 1;
    commands.spawn((nut(&look, hand, target, *thrown), ChildOf(root)));
}

/// Throws the nuts the story asks for. They count as the oldest, so they are
/// picked up first.
pub(super) fn throw_asked_nuts(
    mut commands: Commands,
    mut asked: MessageReader<ThrowNut>,
    look: Res<NutLook>,
    roots: Query<Entity, With<ZoneRoot>>,
    nuts: Query<(Entity, &Nut)>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    for throw in asked.read() {
        pick_up_oldest(&mut commands, &nuts);
        commands.spawn((nut(&look, throw.from, throw.to, 0), ChildOf(root)));
    }
}

fn pick_up_oldest(commands: &mut Commands, nuts: &Query<(Entity, &Nut)>) {
    if nuts.iter().count() >= MAX_NUTS
        && let Some((oldest, _)) = nuts.iter().min_by_key(|(_, nut)| nut.order)
    {
        commands.entity(oldest).despawn();
    }
}

fn nut(look: &NutLook, from: Vec3, to: Vec3, order: u32) -> impl Bundle {
    (
        Nut {
            velocity: lob(from, to),
            resting: false,
            order,
            shown: None,
        },
        Mesh3d(look.mesh.clone()),
        MeshMaterial3d(look.steel.clone()),
        Transform::from_translation(from),
        // Behind the nut, which faces the way it flies (-Z).
        children![(
            Mesh3d(look.streak.0.clone()),
            MeshMaterial3d(look.streak.1.clone()),
            Transform::from_xyz(0.0, 0.0, STREAK * 0.5),
            NotShadowCaster,
        )],
    )
}

/// What a nut in flight does over an anomaly.
enum Reaction {
    None,
    Velocity(Vec3),
    /// Draws a bolt.
    Strike,
    /// Shows it without changing course.
    Tear,
}

fn react(kind: AnomalyKind, calm: bool, offset: Vec2) -> Reaction {
    match kind {
        AnomalyKind::MosquitoBald => {
            Reaction::Velocity((-offset.normalize_or_zero() * 6.0).extend(-BALD_PULL).xzy())
        }
        AnomalyKind::MerryGhost if !calm => {
            Reaction::Velocity((offset.normalize_or(Vec2::X) * 7.0).extend(16.0).xzy())
        }
        AnomalyKind::Lightning => Reaction::Strike,
        AnomalyKind::SilverCobweb => Reaction::Tear,
        _ => Reaction::None,
    }
}

/// Flies the nuts, lets anomalies take them, and lays them down where they fall.
pub(super) fn fly_nuts(
    mut commands: Commands,
    (time, terrain): (Res<Time>, Res<Terrain>),
    look: Res<NutLook>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut nuts: Query<(Entity, &mut Nut, &mut Transform, &ChildOf)>,
    mut anomalies: Query<(
        Entity,
        &Anomaly,
        &GlobalTransform,
        &mut Cycle,
        Option<&mut Sleep>,
    )>,
    (mut landed, mut discharges): (MessageWriter<NutLanded>, MessageWriter<AnomalyDischarged>),
) {
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    for (nut, mut flight, mut pose, zone) in &mut nuts {
        if flight.resting {
            continue;
        }
        flight.velocity.y -= GRAVITY * dt;
        pose.translation += flight.velocity * dt;
        pose.look_to(flight.velocity, Vec3::Y);
        let at = pose.translation;
        let over = anomalies.iter_mut().find(|(_, anomaly, center, ..)| {
            let offset = at - center.translation();
            anomaly.footprint().edge(offset.xz()) < 0.0 && offset.y < anomaly.kind.reach()
        });
        if let Some((entity, anomaly, center, mut cycle, mut sleep)) = over
            && flight.shown != Some(entity)
        {
            let offset = (at - center.translation()).xz();
            let reaction = react(anomaly.kind, phase(&cycle, now).calm, offset);
            if show(reaction, &mut flight, &mut cycle, sleep.as_deref_mut(), now) {
                flight.shown = Some(entity);
                commands.entity(entity).insert(Found);
            }
        }
        let ground = terrain.mesh_height_at(at.xz());
        if at.y > ground + NUT_SIZE {
            continue;
        }
        pose.translation.y = ground + NUT_SIZE;
        flight.resting = true;
        let landed_in = anomalies
            .iter()
            .find(|(_, anomaly, center, ..)| {
                anomaly.footprint().edge((at - center.translation()).xz()) < 0.0
            })
            .map(|(entity, anomaly, ..)| (entity, anomaly.kind, anomaly.index));
        let wet = terrain.water_depth_at(at.x, at.z) > 0.05;
        let on = land_nut(
            (&mut commands, &mut materials),
            &look,
            (nut, zone.parent()),
            &mut pose,
            landed_in.map(|(entity, kind, _)| (entity, kind)),
            wet,
            now,
        );
        if on == Landing::Bald
            && let Some((_, kind, index)) = landed_in
        {
            discharges.write(AnomalyDischarged {
                index,
                kind,
                at: pose.translation,
            });
        }
        landed.write(NutLanded {
            at: pose.translation,
            on,
        });
    }
}

/// Lets an anomaly do `reaction` to a nut flying over it; true if that gave
/// the anomaly away. A sleeper that shows itself to a nut goes off on it, and
/// sleeps again.
fn show(
    reaction: Reaction,
    flight: &mut Nut,
    cycle: &mut Cycle,
    sleep: Option<&mut Sleep>,
    now: f32,
) -> bool {
    let shown = match reaction {
        Reaction::None => false,
        Reaction::Velocity(velocity) => {
            flight.velocity = velocity;
            true
        }
        Reaction::Strike => {
            cycle.next_strike = cycle.next_strike.min(now + STRIKE_WARNING);
            true
        }
        Reaction::Tear => true,
    };
    if shown && let Some(sleep) = sleep {
        *sleep = wake(*sleep, false, true, now);
    }
    shown
}

/// Lays a nut down in what it `landed_in`, and says what it came down on.
/// A bald's ring goes under the nut's `zone` root, beside the nut.
fn land_nut(
    (commands, materials): (&mut Commands, &mut Assets<StandardMaterial>),
    look: &NutLook,
    (nut, zone): (Entity, Entity),
    pose: &mut Transform,
    landed_in: Option<(Entity, AnomalyKind)>,
    wet: bool,
    now: f32,
) -> Landing {
    // The streak goes; the nut lies still now.
    commands.entity(nut).despawn_children();
    match landed_in {
        Some((anomaly, AnomalyKind::WitchsJelly)) => {
            commands.entity(anomaly).insert(Found);
            commands.entity(nut).despawn();
            Landing::Water
        }
        Some((anomaly, AnomalyKind::HeatPatch)) => {
            commands.entity(anomaly).insert(Found);
            commands
                .entity(nut)
                .insert(MeshMaterial3d(look.glowing.clone()));
            Landing::Ground
        }
        Some((_, AnomalyKind::MosquitoBald)) => {
            // Pressed flat as a coin, face up.
            *pose = Transform::from_translation(
                pose.translation.with_y(pose.translation.y - NUT_SIZE * 0.8),
            )
            .with_rotation(Quat::from_rotation_x(FRAC_PI_2))
            .with_scale(Vec3::new(1.7, 1.7, 0.2));
            let ring = materials.add(StandardMaterial {
                base_color: slam_tint(1.0),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            commands.spawn((slam(look, ring, pose.translation, now), ChildOf(zone)));
            Landing::Bald
        }
        _ if wet => Landing::Water,
        _ => Landing::Ground,
    }
}

fn slam_tint(strength: f32) -> Color {
    Color::srgba(0.85, 0.82, 0.7, 0.6 * strength)
}

/// The ring of pressed grass a bald sends out from where it slams a nut down,
/// with a material of its own to fade. It lies under the Zone's root (at the
/// origin), never as a root of its own: a second root would leave every
/// `roots.single()` (throwing a nut, laying the anomalies) without one.
fn slam(look: &NutLook, ring: Handle<StandardMaterial>, at: Vec3, now: f32) -> impl Bundle {
    (
        MeshMaterial3d(ring),
        BaldSlam {
            born: now,
            reach: AnomalyKind::MosquitoBald.radius(),
        },
        Mesh3d(look.ring.clone()),
        Transform::from_translation(at + Vec3::Y * 0.04)
            .with_rotation(Quat::from_rotation_x(-FRAC_PI_2))
            .with_scale(Vec3::splat(0.2)),
        NotShadowCaster,
    )
}

/// How far a slam's ring has run out (0 to 1) and how strongly it still
/// shows, `age` seconds after the slam.
fn slam_spread(age: f32) -> (f32, f32) {
    let run = (age / SLAM_SPREAD).clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - run).powi(3);
    (eased, (1.0 - run).powf(0.7))
}

/// Runs each slam's ring out to the bald's edge, fading it as it goes.
pub(super) fn spread_slams(
    mut commands: Commands,
    time: Res<Time>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut slams: Query<(
        Entity,
        &BaldSlam,
        &mut Transform,
        &MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let now = time.elapsed_secs();
    for (entity, slam, mut pose, material) in &mut slams {
        let age = now - slam.born;
        if age > SLAM_SPREAD {
            commands.entity(entity).despawn();
            continue;
        }
        let (run, strength) = slam_spread(age);
        pose.scale = Vec3::splat((slam.reach * run).max(0.2));
        if let Some(mut ring) = materials.get_mut(&material.0) {
            ring.base_color = slam_tint(strength);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a nut thrown with `velocity` from `from` comes down to `floor`.
    fn landing(from: Vec3, mut velocity: Vec3, floor: f32) -> Vec3 {
        let mut at = from;
        let dt = 1.0 / 240.0;
        while at.y > floor || velocity.y > 0.0 {
            velocity.y -= GRAVITY * dt;
            at += velocity * dt;
        }
        at
    }

    #[test]
    fn a_lob_lands_where_it_was_aimed_within_range() {
        let hand = Vec3::new(0.0, 1.5, 0.0);
        let near = Vec3::new(6.0, 0.0, -3.0);
        let landed = landing(hand, lob(hand, near), 0.0);
        assert!(landed.xz().distance(near.xz()) < 0.15, "{landed}");
        // Aimed past its range, it falls short at the range.
        let far = Vec3::new(40.0, 0.0, 0.0);
        let landed = landing(hand, lob(hand, far), 0.0);
        assert!((landed.x - RANGE).abs() < 0.2, "{landed}");
    }

    #[test]
    fn a_slam_runs_out_to_the_balds_edge_and_fades() {
        let (start, bright) = slam_spread(0.0);
        let (half, _) = slam_spread(SLAM_SPREAD * 0.5);
        let (end, gone) = slam_spread(SLAM_SPREAD);
        assert_eq!((start, bright), (0.0, 1.0));
        assert!(half > 0.8, "it races out first, then slows");
        assert_eq!((end, gone), (1.0, 0.0));
    }

    #[test]
    fn a_bald_yanks_a_nut_down_and_a_grinder_lets_it_pass() {
        let offset = Vec2::new(-2.0, 0.0);
        let Reaction::Velocity(yanked) = react(AnomalyKind::MosquitoBald, false, offset) else {
            panic!("a bald takes the nut");
        };
        assert!(yanked.y < -30.0 && yanked.x > 0.0, "{yanked}");
        let grinder = react(AnomalyKind::MeatGrinder, false, offset);
        assert!(matches!(grinder, Reaction::None));
    }

    #[test]
    // A slam's ring once was a second `ZoneRoot`: for its 0.7 s the nuts had
    // no single root to land under, and the next throw was lost.
    fn a_slam_rings_under_the_zone_root_and_the_next_nut_still_flies() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                16,
            )))
            .insert_resource(Terrain::new())
            .add_message::<ThrowNut>()
            .add_message::<NutLanded>()
            .add_message::<super::super::anomalies::AnomalyDischarged>()
            .add_systems(Startup, prepare_nuts)
            .add_systems(Update, (throw_asked_nuts, fly_nuts).chain());
        let bald = Vec2::new(-300.0, 40.0);
        let ground = app.world().resource::<Terrain>().mesh_height_at(bald);
        let bald = bald.extend(ground).xzy();
        let root = app
            .world_mut()
            .spawn((ZoneRoot, Transform::default(), Visibility::default()))
            .id();
        app.world_mut().spawn((
            Anomaly::new(AnomalyKind::MosquitoBald, 0),
            Cycle::default(),
            GlobalTransform::from_translation(bald),
        ));
        let throw = ThrowNut {
            from: bald + Vec3::new(6.0, 1.5, 0.0),
            to: bald,
        };
        app.world_mut().write_message(throw);
        let slams = |app: &mut App| {
            let world = app.world_mut();
            world
                .query_filtered::<&ChildOf, With<BaldSlam>>()
                .iter(world)
                .map(ChildOf::parent)
                .collect::<Vec<_>>()
        };
        for _ in 0..120 {
            app.update();
            if !slams(&mut app).is_empty() {
                break;
            }
        }
        assert_eq!(slams(&mut app), vec![root], "the ring lies under the root");
        let world = app.world_mut();
        let roots = world
            .query_filtered::<(), With<ZoneRoot>>()
            .iter(world)
            .count();
        assert_eq!(roots, 1, "one root for the Zone's objects");
        let throw = ThrowNut {
            from: bald + Vec3::new(6.0, 1.5, 0.0),
            to: bald + Vec3::new(9.0, 0.0, 0.0),
        };
        app.world_mut().write_message(throw);
        app.update();
        assert!(!slams(&mut app).is_empty(), "thrown while the ring spreads");
        let world = app.world_mut();
        let nuts = world.query::<&Nut>().iter(world).count();
        assert_eq!(nuts, 2, "the second nut flies");
    }

    #[test]
    fn a_nut_slammed_by_a_bald_discharges_it() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        use super::super::anomalies::AnomalyDischarged;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                16,
            )))
            .insert_resource(Terrain::new())
            .add_message::<ThrowNut>()
            .add_message::<NutLanded>()
            .add_message::<AnomalyDischarged>()
            .add_systems(Startup, prepare_nuts)
            .add_systems(Update, (throw_asked_nuts, fly_nuts).chain());
        let bald = Vec2::new(-300.0, 40.0);
        let ground = app.world().resource::<Terrain>().mesh_height_at(bald);
        let bald = bald.extend(ground).xzy();
        app.world_mut()
            .spawn((ZoneRoot, Transform::default(), Visibility::default()));
        app.world_mut().spawn((
            Anomaly::new(AnomalyKind::MosquitoBald, 6),
            Cycle::default(),
            GlobalTransform::from_translation(bald),
        ));
        app.world_mut().write_message(ThrowNut {
            from: bald + Vec3::new(6.0, 1.5, 0.0),
            to: bald,
        });
        let mut discharged = Vec::new();
        for _ in 0..120 {
            app.update();
            let world = app.world_mut();
            discharged.extend(world.resource_mut::<Messages<AnomalyDischarged>>().drain());
        }
        assert_eq!(discharged.len(), 1, "{discharged:?}");
        let slam = discharged[0];
        assert_eq!((slam.index, slam.kind), (6, AnomalyKind::MosquitoBald));
        let off = slam.at.xz().distance(bald.xz());
        assert!(off < AnomalyKind::MosquitoBald.radius(), "{off} m off");
    }

    #[test]
    fn a_nut_spends_a_sleeper() {
        let mut nut = Nut {
            velocity: Vec3::ZERO,
            resting: false,
            order: 0,
            shown: None,
        };
        let mut cycle = Cycle::default();
        for state in [Sleep::Awake, Sleep::Waking(5.0), Sleep::Dormant] {
            let mut sleep = state;
            let pulled = Reaction::Velocity(Vec3::NEG_Y);
            assert!(show(pulled, &mut nut, &mut cycle, Some(&mut sleep), 1.0));
            assert_eq!(sleep, Sleep::Dormant, "spent from {state:?}");
        }
    }
}
