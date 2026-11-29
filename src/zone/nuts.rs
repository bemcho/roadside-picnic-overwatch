//! Nuts (гайки): the stalker's oldest probe. G throws one toward the pointer,
//! from the ground or the galosh's deck, up to `RANGE` meters, on a ballistic
//! arc. Over an anomaly it gives the thing away: a bald yanks it sideways and
//! down and it sticks; a ghost flings it up; a bolt strikes at it; the jelly
//! swallows it; a cobweb's thread tears; on a heat patch it glows. A grinder
//! lets it pass. The nuts stay where they fall, as the novel's did, a
//! breadcrumb trail of the way tried.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::ZoneRoot;
use super::anomalies::{Anomaly, AnomalyKind, Cycle, Found, STRIKE_WARNING, phase};
use crate::player::{Driving, Galosh, Player, PlayerCamera, cast_to_ground};
use crate::world::Terrain;

/// As far as a stalker throws a nut with any aim, in meters.
const RANGE: f32 = 12.0;
/// The oldest nut on the ground is picked up past this many.
const MAX_NUTS: usize = 60;
const NUT_SIZE: f32 = 0.025;
const GRAVITY: f32 = 9.81;
/// How a bald takes a nut: toward its middle and down, hard.
const BALD_PULL: f32 = 40.0;

#[derive(Component)]
pub(crate) struct Nut {
    velocity: Vec3,
    resting: bool,
    /// Throw count, so the oldest is the one picked up.
    order: u32,
    /// The anomaly it has shown, so it reacts once.
    shown: Option<Entity>,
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
}

pub(super) fn prepare_nuts(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(NutLook {
        mesh: meshes.add(Extrusion::new(RegularPolygon::new(NUT_SIZE, 6), NUT_SIZE)),
        steel: materials.add(StandardMaterial {
            base_color: Color::srgb(0.55, 0.55, 0.57),
            metallic: 0.9,
            perceptual_roughness: 0.35,
            ..default()
        }),
        glowing: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.4, 0.1),
            emissive: LinearRgba::rgb(40.0, 8.0, 1.0),
            ..default()
        }),
    });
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
    time: Res<Time>,
    terrain: Res<Terrain>,
    look: Res<NutLook>,
    mut nuts: Query<(Entity, &mut Nut, &mut Transform)>,
    mut anomalies: Query<(Entity, &Anomaly, &GlobalTransform, &mut Cycle)>,
) {
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    for (nut, mut flight, mut pose) in &mut nuts {
        if flight.resting {
            continue;
        }
        flight.velocity.y -= GRAVITY * dt;
        pose.translation += flight.velocity * dt;
        pose.rotate_local_x(12.0 * dt);
        let at = pose.translation;
        let over = anomalies.iter_mut().find(|(_, anomaly, center, _)| {
            let offset = at - center.translation();
            offset.xz().length() < anomaly.kind.radius() && offset.y < anomaly.kind.reach()
        });
        if let Some((entity, anomaly, center, mut cycle)) = over
            && flight.shown != Some(entity)
        {
            let offset = (at - center.translation()).xz();
            let calm = phase(&cycle, now).calm;
            let shown = match react(anomaly.kind, calm, offset) {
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
            if shown {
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
        let landed_in = anomalies.iter().find(|(_, anomaly, center, _)| {
            (at - center.translation()).xz().length() < anomaly.kind.radius()
        });
        match landed_in.map(|(entity, anomaly, ..)| (entity, anomaly.kind)) {
            Some((entity, AnomalyKind::WitchsJelly)) => {
                commands.entity(entity).insert(Found);
                commands.entity(nut).despawn();
            }
            Some((entity, AnomalyKind::HeatPatch)) => {
                commands.entity(entity).insert(Found);
                commands
                    .entity(nut)
                    .insert(MeshMaterial3d(look.glowing.clone()));
            }
            _ => {}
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
    fn a_bald_yanks_a_nut_down_and_a_grinder_lets_it_pass() {
        let offset = Vec2::new(-2.0, 0.0);
        let Reaction::Velocity(yanked) = react(AnomalyKind::MosquitoBald, false, offset) else {
            panic!("a bald takes the nut");
        };
        assert!(yanked.y < -30.0 && yanked.x > 0.0, "{yanked}");
        let grinder = react(AnomalyKind::MeatGrinder, false, offset);
        assert!(matches!(grinder, Reaction::None));
    }
}
