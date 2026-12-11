//! Nuts (гайки): the stalker's oldest probe. G throws one toward the pointer,
//! from the ground or the galosh's deck, up to `RANGE` meters, on a ballistic
//! arc. Over an anomaly it gives the thing away: a bald yanks it sideways and
//! down and it sticks; a ghost flings it up; a bolt strikes at it; the jelly
//! swallows it; a cobweb's thread tears; on a heat patch it glows. A grinder
//! lets it pass. The nuts stay where they fall, as the novel's did, a
//! breadcrumb trail of the way tried.
//!
//! The thing to be thrown stands on the ground where it would land (`aim.rs`).
//! A white rag shows where a nut lies, and it trails a streak in flight.
//! It clinks down (`NutLanded`, heard in
//! `audio/nuts.rs`); a bald slams it flat and leaves a lasting mud impact.

pub(super) mod aim;
pub(super) mod impact;
pub(super) mod pouch;
mod rag;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use gt_settings::Actions;

use super::ZoneRoot;
use super::anomalies::{
    Anomaly, AnomalyDischarged, AnomalyKind, Cycle, Found, Link, STRIKE_WARNING, Sleep, phase, wake,
};
use super::field::footprint_offset;
use super::reveal::Reveal;
use crate::player::controls::GameAction;
use crate::player::{Driving, Galosh, Player, PlayerCamera};
use crate::world::{Terrain, Wind};
use impact::{BaldHit, ImpactLook};
use pouch::{NutPouch, PouchAction, PouchChanged};
use rag::RagMeshes;

/// As far as a stalker throws a nut with any aim, in meters.
pub(super) const RANGE: f32 = 12.0;
/// The maximum pouch count and the independent limit on loose probes.
const MAX_NUTS: usize = 60;
const NUT_SIZE: f32 = 0.035;
const NUT_THICKNESS: f32 = NUT_SIZE;
const GRAVITY: f32 = 9.81;
/// How a bald takes a nut: toward its middle and down, hard.
const BALD_PULL: f32 = 40.0;
/// The streak behind a nut in flight, in meters.
const STREAK: f32 = 1.8;

#[derive(Component)]
pub(crate) struct Nut {
    velocity: Vec3,
    resting: bool,
    slammed: bool,
    /// Throw count, so the oldest is the one picked up.
    order: u32,
    /// The anomaly it has shown, so it reacts once.
    shown: Option<Entity>,
    lost: bool,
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

/// A nut the story throws for the stalker, in a cut scene.
#[derive(Message)]
pub(crate) struct ThrowNut {
    pub from: Vec3,
    pub to: Vec3,
}

#[derive(Resource)]
pub(super) struct NutLook {
    bare: Handle<Mesh>,
    steel: Handle<StandardMaterial>,
    rag: RagMeshes,
    canvas: Handle<StandardMaterial>,
    glowing: Handle<StandardMaterial>,
    streak: (Handle<Mesh>, Handle<StandardMaterial>),
}

fn bare_nut_mesh() -> Mesh {
    Mesh::from(Extrusion::new(
        RegularPolygon::new(NUT_SIZE, 6),
        NUT_THICKNESS,
    ))
}

pub(super) fn prepare_nuts(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(NutLook {
        bare: meshes.add(bare_nut_mesh()),
        steel: materials.add(StandardMaterial {
            base_color: Color::srgb(0.55, 0.55, 0.57),
            metallic: 0.9,
            perceptual_roughness: 0.35,
            ..default()
        }),
        rag: RagMeshes::new(&mut meshes),
        canvas: materials.add(StandardMaterial {
            perceptual_roughness: 0.82,
            double_sided: true,
            cull_mode: None,
            ..default()
        }),
        glowing: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.4, 0.1),
            emissive: LinearRgba::rgb(40.0, 8.0, 1.0),
            double_sided: true,
            cull_mode: None,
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
    });
    commands.insert_resource(ImpactLook::new(&mut meshes, &mut materials));
}

impl NutLook {
    /// Bare steel nuts in a stash, before the stalker ties on a rag.
    pub(super) fn heap(&self) -> (Handle<Mesh>, Handle<StandardMaterial>) {
        (self.bare.clone(), self.steel.clone())
    }
}

/// The launch velocity from `from` that lands on `to` (no farther than
/// `RANGE`), on a lob that takes longer the farther it goes.
pub(crate) fn lob(from: Vec3, to: Vec3) -> Vec3 {
    let across = aim::across(from, to);
    let flight = (across.length() / 9.0).clamp(0.45, 1.3);
    let rise = to.y - from.y;
    (across / flight)
        .extend((rise + 0.5 * GRAVITY * flight * flight) / flight)
        .xzy()
}

/// The stalker throwing a nut: on foot, or from the galosh's deck.
pub(super) type Thrower<'w, 's> = Query<
    'w,
    's,
    (&'static Transform, Option<&'static Driving>),
    (With<Player>, Without<crate::player::ExclusiveAvatarPose>),
>;

/// The camera the pointer aims through.
pub(super) type Aim<'w, 's> =
    Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<PlayerCamera>>;

pub(super) fn throw_nut(
    mut commands: Commands,
    (actions, terrain, look): (Res<Actions<GameAction>>, Res<Terrain>, Res<NutLook>),
    (window, cameras): (Single<&Window, With<PrimaryWindow>>, Aim),
    (stalkers, galoshes): (Thrower, Query<(), With<Galosh>>),
    roots: Query<Entity, With<ZoneRoot>>,
    (mut pouch, mut changed): (ResMut<NutPouch>, MessageWriter<PouchChanged>),
    mut thrown: Local<u32>,
) {
    if !actions.just_pressed(GameAction::Nut) {
        return;
    }
    let (Ok((stalker, driving)), Ok(root)) = (stalkers.single(), roots.single()) else {
        return;
    };
    if !aim::may_throw(driving, &galoshes) {
        return;
    }
    let Some(target) = aim::pointer_ground(&terrain, &window, &cameras) else {
        return;
    };
    let hand = stalker.translation + Vec3::Y * 1.5;
    let target = aim::landing_point(&terrain, stalker.translation, target);
    let action = if pouch.spend() {
        *thrown = thrown.wrapping_add(1).max(1);
        commands.spawn((nut(&look, hand, target, *thrown), ChildOf(root)));
        PouchAction::Thrown
    } else {
        PouchAction::Empty
    };
    changed.write(PouchChanged { at: hand, action });
}

/// Throws the nuts the story asks for. They count as the oldest, so they are
/// picked up first.
pub(super) fn throw_asked_nuts(
    mut commands: Commands,
    mut asked: MessageReader<ThrowNut>,
    look: Res<NutLook>,
    roots: Query<Entity, With<ZoneRoot>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    for throw in asked.read() {
        commands.spawn((nut(&look, throw.from, throw.to, 0), ChildOf(root)));
    }
}

pub(super) fn trim_nuts(mut commands: Commands, nuts: Query<(Entity, &Nut)>) {
    let excess = nuts.iter().len().saturating_sub(MAX_NUTS);
    if excess == 0 {
        return;
    }
    let mut by_age: Vec<_> = nuts.iter().collect();
    by_age.sort_unstable_by_key(|(entity, nut)| (nut.order, entity.to_bits()));
    for (entity, _) in by_age.into_iter().take(excess) {
        commands.entity(entity).despawn();
    }
}

fn nut(look: &NutLook, from: Vec3, to: Vec3, order: u32) -> impl Bundle {
    (
        Nut {
            velocity: lob(from, to),
            resting: false,
            slammed: false,
            order,
            shown: None,
            lost: false,
        },
        Mesh3d(look.rag.neutral().clone()),
        MeshMaterial3d(look.canvas.clone()),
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
#[derive(Clone, Copy)]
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

type NutHazards<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Anomaly,
        &'static GlobalTransform,
        Option<&'static Link>,
        &'static mut Cycle,
        Option<&'static mut Sleep>,
    ),
>;

/// Flies the nuts, lets anomalies take them, and lays them down where they fall.
pub(super) fn fly_nuts(
    mut commands: Commands,
    (time, terrain): (Res<Time>, Res<Terrain>),
    look: Res<NutLook>,
    mut nuts: Query<(Entity, &mut Nut, &mut Transform)>,
    mut anomalies: NutHazards,
    (mut landed, mut discharges, mut hits): (
        MessageWriter<NutLanded>,
        MessageWriter<AnomalyDischarged>,
        MessageWriter<BaldHit>,
    ),
) {
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    for (nut, mut flight, mut pose) in &mut nuts {
        if flight.resting {
            continue;
        }
        flight.velocity.y -= GRAVITY * dt;
        pose.translation += flight.velocity * dt;
        pose.look_to(flight.velocity, Vec3::Y);
        let at = pose.translation;
        let over = anomalies.iter_mut().find(|(_, anomaly, center, link, ..)| {
            let (offset, height) =
                footprint_offset(center.translation(), link.map(|link| link.0), at);
            anomaly.footprint().edge(offset) < 0.0 && height < anomaly.kind.reach()
        });
        if let Some((entity, anomaly, center, link, mut cycle, mut sleep)) = over
            && flight.shown != Some(entity)
        {
            let (offset, _) = footprint_offset(center.translation(), link.map(|link| link.0), at);
            let calm = phase(&cycle, now).calm;
            let reaction = react(anomaly.kind, calm, offset);
            flight.lost |= matches!(reaction, Reaction::Velocity(_) | Reaction::Strike)
                || (anomaly.kind == AnomalyKind::MeatGrinder && !calm);
            if show(reaction, &mut flight, &mut cycle, sleep.as_deref_mut(), now) {
                flight.shown = Some(entity);
                commands.entity(entity).insert((Found, Reveal::new()));
            }
        }
        let ground = terrain.mesh_height_at(at.xz());
        if at.y > ground + NUT_SIZE {
            continue;
        }
        *pose = Transform::from_translation(at.with_y(ground + 0.01));
        flight.resting = true;
        let landed_in = anomalies
            .iter()
            .find(|(_, anomaly, center, link, ..)| lies_within(anomaly, center, *link, at))
            .map(|(entity, anomaly, ..)| (entity, anomaly.kind, anomaly.index));
        flight.lost |= landed_in.is_some();
        // Whatever the kind and whether it reacts, a nut that comes down in
        // one gives it away on the map.
        if let Some((anomaly, ..)) = landed_in {
            commands.entity(anomaly).insert((Found, Reveal::new()));
        }
        let wet = terrain.water_depth_at(at.x, at.z) > 0.05;
        let on = land_nut(
            &mut commands,
            &look,
            nut,
            &mut pose,
            landed_in.map(|(entity, kind, _)| (entity, kind)),
            wet,
        );
        if on == Landing::Bald
            && let Some((_, kind, index)) = landed_in
        {
            flight.slammed = true;
            discharges.write(AnomalyDischarged {
                index,
                kind,
                at: pose.translation,
            });
            hits.write(BaldHit {
                bald: index,
                at: at.xz(),
            });
        }
        landed.write(NutLanded {
            at: pose.translation,
            on,
        });
    }
}

/// Whether `at` lies on the ground an anomaly covers: what a landing nut, or
/// a thrown thing, is judged by.
pub(super) fn lies_within(
    anomaly: &Anomaly,
    center: &GlobalTransform,
    link: Option<&Link>,
    at: Vec3,
) -> bool {
    let (offset, _) = footprint_offset(center.translation(), link.map(|link| link.0), at);
    anomaly.footprint().edge(offset) < 0.0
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

/// What a nut, or a thrown thing, comes down on, and the anomaly that gives
/// itself away to it: one rule for both, so a jelly under water is found by a
/// thrown thing as by a nut.
pub(super) fn landing_on(
    landed_in: Option<(Entity, AnomalyKind)>,
    wet: bool,
) -> (Landing, Option<Entity>) {
    match landed_in {
        Some((anomaly, AnomalyKind::WitchsJelly)) => (Landing::Water, Some(anomaly)),
        Some((anomaly, AnomalyKind::HeatPatch)) => (Landing::Ground, Some(anomaly)),
        Some((_, AnomalyKind::MosquitoBald)) => (Landing::Bald, None),
        _ if wet => (Landing::Water, None),
        _ => (Landing::Ground, None),
    }
}

/// Lays a nut down in what it `landed_in`, and says what it came down on.
fn land_nut(
    commands: &mut Commands,
    look: &NutLook,
    nut: Entity,
    pose: &mut Transform,
    landed_in: Option<(Entity, AnomalyKind)>,
    wet: bool,
) -> Landing {
    // The streak goes; the nut lies still now.
    commands.entity(nut).despawn_children();
    let (on, found) = landing_on(landed_in, wet);
    if let Some(anomaly) = found {
        commands.entity(anomaly).insert((Found, Reveal::new()));
    }
    match landed_in {
        Some((_, AnomalyKind::WitchsJelly)) => commands.entity(nut).despawn(),
        Some((_, AnomalyKind::HeatPatch)) => {
            commands
                .entity(nut)
                .insert(MeshMaterial3d(look.glowing.clone()));
        }
        // Pressed flat as a coin, face up.
        Some((_, AnomalyKind::MosquitoBald)) => pose.scale = Vec3::new(1.7, 0.10, 1.7),
        _ => {}
    }
    on
}

type NutCamera<'w, 's> = Query<
    'w,
    's,
    (&'static Camera, &'static Projection, &'static Transform),
    (With<PlayerCamera>, Without<Nut>),
>;

pub(super) fn dress_nuts(
    wind: Res<Wind>,
    look: Res<NutLook>,
    eyes: NutCamera,
    mut nuts: Query<(&Nut, &mut Transform, &mut Mesh3d)>,
) {
    let Ok((camera, Projection::Perspective(lens), eye)) = eyes.single() else {
        return;
    };
    let Some(size) = camera.physical_viewport_size() else {
        return;
    };
    for (nut, mut pose, mut mesh) in &mut nuts {
        if !nut.resting {
            continue;
        }
        let depth = (pose.translation - eye.translation).dot(*eye.forward());
        let magnify = rag::scale(depth, size.y as f32, lens.fov);
        let size = if nut.slammed {
            Vec3::new(1.7 * magnify, 0.10, 1.7 * magnify)
        } else {
            Vec3::splat(magnify)
        };
        if pose.scale != size {
            pose.scale = size;
        }
        let next = look.rag.ticking(*wind, nut.order);
        if &mesh.0 != next {
            mesh.0 = next.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;

    use super::*;

    #[test]
    fn a_thrown_nut_has_one_tall_white_rag_and_no_emissive_glint() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .add_message::<ThrowNut>()
            .add_systems(Startup, prepare_nuts)
            .add_systems(Update, throw_asked_nuts);
        app.world_mut().spawn(ZoneRoot);
        app.world_mut().write_message(ThrowNut {
            from: Vec3::Y,
            to: Vec3::X,
        });
        app.update();

        let world = app.world_mut();
        let (mesh, paint) = world
            .query_filtered::<(&Mesh3d, &MeshMaterial3d<StandardMaterial>), With<Nut>>()
            .single(world)
            .expect("one combined thrown nut mesh and material");
        let mesh = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("a visible nut mesh needs positions");
        };
        let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("a nut needs differently colored steel and cloth in the same mesh");
        };
        assert!(
            positions.iter().zip(colors).any(|(point, color)| {
                point[1] > 0.16 && color[..3].iter().all(|&channel| channel > 0.7)
            }),
            "the white cloth must rise above the steel"
        );
        let paint = world
            .resource::<Assets<StandardMaterial>>()
            .get(&paint.0)
            .unwrap();
        assert_eq!(paint.emissive, LinearRgba::BLACK);
    }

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
    fn a_bald_yanks_a_nut_down_and_a_grinder_lets_it_pass() {
        let offset = Vec2::new(-2.0, 0.0);
        let Reaction::Velocity(yanked) = react(AnomalyKind::MosquitoBald, false, offset) else {
            panic!("a bald takes the nut");
        };
        assert!(yanked.y < -30.0 && yanked.x > 0.0, "{yanked}");
        let grinder = react(AnomalyKind::MeatGrinder, false, offset);
        assert!(matches!(grinder, Reaction::None));
    }

    /// Throws one nut from 6 m off at `target`, with a `kind` anomaly standing
    /// at `anomaly`, and says whether the anomaly ends up `Found`.
    fn found_by_a_nut(kind: AnomalyKind, anomaly: Vec2, target: Vec2) -> bool {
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
            .init_resource::<impact::BaldImpacts>()
            .add_message::<BaldHit>()
            .add_message::<ThrowNut>()
            .add_message::<NutLanded>()
            .add_message::<super::super::anomalies::AnomalyDischarged>()
            .add_systems(Startup, prepare_nuts)
            .add_systems(Update, (throw_asked_nuts, fly_nuts).chain());
        let ground = |at: Vec2| {
            let height = app.world().resource::<Terrain>().mesh_height_at(at);
            at.extend(height).xzy()
        };
        let (anomaly, target) = (ground(anomaly), ground(target));
        app.world_mut()
            .spawn((ZoneRoot, Transform::default(), Visibility::default()));
        let entity = app
            .world_mut()
            .spawn((
                Anomaly::new(kind, 0),
                Cycle::default(),
                GlobalTransform::from_translation(anomaly),
            ))
            .id();
        app.world_mut().write_message(ThrowNut {
            from: target + Vec3::new(6.0, 1.5, 0.0),
            to: target,
        });
        for _ in 0..200 {
            app.update();
        }
        // Whatever finds it also makes it show its limits for a moment.
        let found = app.world().get::<Found>(entity).is_some();
        assert_eq!(
            found,
            app.world().get::<Reveal>(entity).is_some(),
            "{kind:?}"
        );
        found
    }

    #[test]
    // map-find-tests: a nut that lands in an anomaly finds it, whichever kind
    // and whether or not the kind reacts to a nut; one that lands outside
    // finds nothing.
    fn a_nut_finds_every_kind_it_lands_in_and_none_it_misses() {
        let at = Vec2::new(-300.0, 40.0);
        for kind in AnomalyKind::ALL {
            assert!(found_by_a_nut(kind, at, at), "{kind:?} found");
            assert!(
                !found_by_a_nut(kind, at, at + Vec2::new(60.0, 0.0)),
                "{kind:?} missed"
            );
        }
    }

    #[test]
    fn a_bald_impact_stays_under_the_zone_root_and_does_not_block_the_next_nut() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;
        use impact::{BaldImpacts, Impact, MudClod, fly_mud, show_impacts};

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                16,
            )))
            .insert_resource(Terrain::new())
            .init_resource::<BaldImpacts>()
            .add_message::<BaldHit>()
            .add_message::<ThrowNut>()
            .add_message::<NutLanded>()
            .add_message::<super::super::anomalies::AnomalyDischarged>()
            .add_systems(Startup, prepare_nuts)
            .add_systems(
                Update,
                (throw_asked_nuts, fly_nuts, show_impacts, fly_mud).chain(),
            );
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
                .query_filtered::<&ChildOf, With<Impact>>()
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
        assert_eq!(
            slams(&mut app),
            vec![root],
            "the impact lies under the root"
        );
        let world = app.world_mut();
        assert_eq!(
            world.query::<&MudClod>().iter(world).count(),
            impact::BURST_CLODS
        );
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
        let world = app.world_mut();
        let nuts = world.query::<&Nut>().iter(world).count();
        assert_eq!(nuts, 2, "the second nut flies");
        for _ in 0..120 {
            app.update();
        }
        assert_eq!(slams(&mut app), vec![root], "the impact outlasts the burst");
        let world = app.world_mut();
        assert_eq!(world.query::<&MudClod>().iter(world).count(), 0);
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
            .add_message::<BaldHit>()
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
            slammed: false,
            order: 0,
            shown: None,
            lost: false,
        };
        let mut cycle = Cycle::default();
        for state in [Sleep::Awake, Sleep::Waking(5.0), Sleep::Dormant] {
            let mut sleep = state;
            let pulled = Reaction::Velocity(Vec3::NEG_Y);
            assert!(show(pulled, &mut nut, &mut cycle, Some(&mut sleep), 1.0));
            assert_eq!(sleep, Sleep::Dormant, "spent from {state:?}");
        }
    }

    #[test]
    // What a landing comes down on, and which anomaly it gives away, for
    // every kind dry and wet.
    fn landing_on_covers_every_kind_dry_and_wet() {
        use AnomalyKind::*;
        let anomaly = Entity::from_raw_u32(7).expect("a valid entity");
        for kind in [
            MosquitoBald,
            MeatGrinder,
            WitchsJelly,
            BurningFluff,
            SilverCobweb,
            MerryGhost,
            Shadow,
            Lightning,
            HeatPatch,
            CrawlingShimmer,
        ] {
            for wet in [false, true] {
                let expected = match (kind, wet) {
                    (MosquitoBald, _) => (Landing::Bald, None),
                    (WitchsJelly, _) => (Landing::Water, Some(anomaly)),
                    (HeatPatch, _) => (Landing::Ground, Some(anomaly)),
                    (_, true) => (Landing::Water, None),
                    (_, false) => (Landing::Ground, None),
                };
                assert_eq!(
                    landing_on(Some((anomaly, kind)), wet),
                    expected,
                    "{kind:?} wet={wet}"
                );
            }
        }
        assert_eq!(landing_on(None, false), (Landing::Ground, None));
        assert_eq!(landing_on(None, true), (Landing::Water, None));
    }
}
