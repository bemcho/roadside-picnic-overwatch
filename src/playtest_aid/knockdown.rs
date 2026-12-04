//! Reproducible stock-avatar A9 fixtures. These only send Knockdown messages
//! and stage a visible collider, using the ordinary gameplay recovery systems.
use bevy::prelude::*;

use crate::{
    player::{
        Locomotion, Player,
        ragdoll::{Knockdown, RecoveryPhase, physical_recovery_clearance, playable_recovery_ready},
        vehicle::Driving,
    },
    states::{AppState, CutScene, InGamePhase},
    world::{Collider, Pillar, Slung, Terrain, Unclimbable},
};

/// A synthetic overhead obstruction with the same visible and collision
/// extents. Wide enough to cover the local recovery-placement search.
const ROOF: &[Pillar] = &[Pillar {
    x: 0.0,
    z: 0.0,
    radius: 2.5,
    bottom: 0.0,
    top: 0.15,
}];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Front,
    Rear,
    Oblique,
    Ceiling,
}

impl Case {
    fn input(keys: &ButtonInput<KeyCode>) -> Option<Self> {
        [
            (KeyCode::F1, Self::Front),
            (KeyCode::F2, Self::Rear),
            (KeyCode::F3, Self::Oblique),
            (KeyCode::F6, Self::Ceiling),
        ]
        .into_iter()
        .find_map(|(key, case)| keys.just_pressed(key).then_some(case))
    }

    /// Controlled, nonfatal balance loss, expressed in the actual avatar
    /// facing. Physics decides where the actor falls and how it settles.
    fn contact(self, actor: Transform) -> (Vec3, Vec3) {
        let toward = match self {
            Self::Front | Self::Ceiling => Vec3::Z,
            Self::Rear => -Vec3::Z,
            Self::Oblique => (Vec3::X + Vec3::Z).normalize(),
        };
        let approach = (actor.rotation * toward).with_y(0.0).normalize_or_zero();
        let point = actor.translation + Vec3::Y * 0.95 + approach * 0.24;
        (point, -approach * 3.8)
    }
}

#[derive(Resource, Default)]
struct Stage {
    trial: Option<Trial>,
    roof: Option<Entity>,
}

struct Trial {
    case: Case,
    player: Entity,
    start: Vec3,
    time: f32,
    last_phase: &'static str,
    roof_placed: bool,
}

pub(super) fn install(app: &mut App) {
    info!(
        "Playtest aid: staged knockdowns F1 front, F2 rear, F3 oblique, F6 low ceiling, F8 remove ceiling"
    );
    app.init_resource::<Stage>()
        .add_systems(
            Update,
            update
                .run_if(in_state(AppState::InGame))
                .run_if(in_state(InGamePhase::Running))
                .run_if(in_state(CutScene::Off)),
        )
        .add_systems(OnExit(AppState::InGame), clear);
}

fn clear(mut commands: Commands, mut stage: ResMut<Stage>) {
    if let Some(roof) = stage.roof.take() {
        commands.entity(roof).try_despawn();
    }
    stage.trial = None;
}

fn update(world: &mut World) {
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let case = Case::input(keys);
    let release = keys.just_pressed(KeyCode::F8);
    world.resource_scope(|world, mut stage: Mut<Stage>| {
        let time = world.resource::<Time>().elapsed_secs();
        if release && let Some(roof) = stage.roof.take() {
            world.entity_mut(roof).despawn();
            info!("Playtest aid: A9 ceiling removed at t={time:.3}");
        }
        if let Some(mut trial) = stage.trial.take() {
            if track_trial(world, &mut stage, &mut trial, time) {
                stage.trial = Some(trial);
            }
            // Wait until the current trial actually ends before accepting
            // another trigger. Do not reset the avatar or its physical state.
            return;
        }
        if let Some(case) = case
            && stage.roof.is_none()
        {
            stage.trial = begin_trial(world, case, time);
        }
    });
}

fn begin_trial(world: &mut World, case: Case, time: f32) -> Option<Trial> {
    let mut players = world.query_filtered::<(Entity, &Transform, &Locomotion), (
        With<Player>,
        Without<Driving>,
        Without<Slung>,
        Without<RecoveryPhase>,
    )>();
    let (player, actor, locomotion) = players.single(world).ok()?;
    if !locomotion.grounded {
        return None;
    }
    if !playable_recovery_ready(world, player) {
        warn!("Playtest aid: A9 wait for the evaluated idle readiness log before staging");
        return None;
    }
    let pose = *actor;
    let start = pose.translation;
    let (point, impulse) = case.contact(pose);
    let terrain = world.resource::<Terrain>();
    let at = start.xz();
    let grade = terrain
        .sampled_mesh_patch(at - 0.1, at + 0.1)
        .map(|patch| patch.grade_at(at));
    info!(
        "Playtest aid: A9 {case:?} requested t={time:.3} root={start:?} mesh_grade={grade:?} point={point:?} delta_velocity={impulse:?}"
    );
    world.write_message(Knockdown {
        target: player,
        point,
        impulse,
    });
    Some(Trial {
        case,
        player,
        start,
        time,
        last_phase: "requested",
        roof_placed: false,
    })
}

/// Read-only observations of actual recovery, plus optional ceiling staging.
fn track_trial(world: &mut World, stage: &mut Stage, trial: &mut Trial, time: f32) -> bool {
    let Some(actor) = world.get::<Transform>(trial.player) else {
        warn!("Playtest aid: A9 actor removed before recovery");
        return false;
    };
    let root = actor.translation;
    let phase = match world.get::<RecoveryPhase>(trial.player) {
        Some(RecoveryPhase::KnockedDown) => "knocked_down",
        Some(RecoveryPhase::Settling) => "settling",
        Some(RecoveryPhase::GettingUp) => "getting_up",
        None => "controlled",
    };
    if phase == "controlled" && trial.last_phase == "requested" {
        if time - trial.time < 1.0 {
            return true;
        }
        warn!("Playtest aid: A9 {:?} request not accepted", trial.case);
        return false;
    }
    if phase != trial.last_phase {
        info!(
            "Playtest aid: A9 {:?} {phase} t={time:.3} dt={:.3} root={root:?} displacement={:.3}",
            trial.case,
            time - trial.time,
            root.xz().distance(trial.start.xz())
        );
        trial.last_phase = phase;
    }
    if phase == "controlled" {
        if stage.roof.is_some() {
            warn!("Playtest aid: A9 recovered while test ceiling remained");
        }
        return false;
    }
    if trial.case == Case::Ceiling
        && phase == "settling"
        && !trial.roof_placed
        && let Some(samples) = physical_recovery_clearance(world, trial.player)
    {
        let center = root.xz();
        let ground = world.resource::<Terrain>().mesh_height_at(center);
        if let Some(bottom) = roof_bottom(center, ground, &samples) {
            stage.roof = Some(spawn_roof(world, center, bottom));
            trial.roof_placed = true;
            info!(
                "Playtest aid: A9 ceiling admitted t={time:.3} center={center:?} bottom={bottom:.3}, ground={ground:.3}, samples={}",
                samples.len()
            );
        }
    }
    true
}

/// Admit an obstruction only after the settled body fits beneath it. Refuse
/// excessively tall placements which could allow ordinary standing.
fn roof_bottom(center: Vec2, ground: f32, samples: &[(Vec3, f32)]) -> Option<f32> {
    if samples.is_empty() {
        return None;
    }
    let top_of_body = samples
        .iter()
        .filter(|(point, radius)| point.xz().distance(center) < ROOF[0].radius + radius)
        .map(|(point, radius)| point.y + radius)
        .fold(f32::NEG_INFINITY, f32::max);
    if !top_of_body.is_finite() {
        return None;
    }
    let bottom = (top_of_body + 0.07).max(ground + 1.25);
    (bottom.is_finite() && bottom <= ground + 1.50).then_some(bottom)
}

fn spawn_roof(world: &mut World, center: Vec2, bottom: f32) -> Entity {
    let pillar = ROOF[0];
    let model = world
        .resource_mut::<Assets<Mesh>>()
        .add(Cylinder::new(pillar.radius, pillar.top - pillar.bottom));
    let material = world
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial {
            base_color: Color::srgba(0.68, 0.36, 0.16, 0.35),
            alpha_mode: AlphaMode::Blend,
            ..default()
        });
    let pose = Transform::from_xyz(center.x, bottom, center.y);
    world
        .spawn((
            Name::new("A9 staged low ceiling"),
            Collider(ROOF),
            Unclimbable,
            pose,
            GlobalTransform::from(pose),
            Visibility::default(),
            children![(
                Mesh3d(model),
                MeshMaterial3d(material),
                Transform::from_xyz(0.0, (pillar.bottom + pillar.top) * 0.5, 0.0),
            )],
        ))
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatar_recovery_stage_contacts_follow_actor_facing() {
        let actor = Transform::from_xyz(5.0, 4.0, 3.0)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        let (front, front_impulse) = Case::Front.contact(actor);
        let (rear, rear_impulse) = Case::Rear.contact(actor);
        let (_, oblique) = Case::Oblique.contact(actor);
        assert!(front.x > actor.translation.x);
        assert!(rear.x < actor.translation.x);
        assert!((front_impulse + rear_impulse).length() < 1e-5);
        assert!(front_impulse.x < -3.7);
        assert!(oblique.x < -2.5 && oblique.z > 2.5);
        assert_eq!(front_impulse.y, 0.0);
        assert_eq!(rear_impulse.y, 0.0);
    }

    #[test]
    fn avatar_recovery_stage_ceiling_must_admit_resting_body() {
        let center = Vec2::ZERO;
        let ground = 10.0;
        let prone = [(Vec3::Y * 10.8, 0.2)];
        assert_eq!(roof_bottom(center, ground, &prone), Some(11.25));
        let upright = [(Vec3::Y * 11.5, 0.1)];
        assert_eq!(roof_bottom(center, ground, &upright), None);
        assert_eq!(roof_bottom(center, ground, &[]), None);
    }
}
