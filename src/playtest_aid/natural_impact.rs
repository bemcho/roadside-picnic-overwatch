//! Starting conditions for A10: no fabricated knockdown event.
//! A stock traffic sedan uses its own mover and braking logic. A staged
//! airborne start uses normal gravity and support queries until landing.
use bevy::prelude::*;

use crate::{
    player::{
        Dying, ExclusiveAvatarPose, Locomotion, Player, Respawn,
        ragdoll::playable_recovery_ready,
        vehicle::{Driving, stage_crossing},
    },
    states::{AppState, CutScene, InGamePhase},
    world::Slung,
};

#[derive(Resource, Default)]
struct Fixture {
    car: Option<Entity>,
}

pub(super) fn install(app: &mut App) {
    info!("Playtest aid: A10 F9 moving traffic sedan, F10 airborne start, F11 remove staged sedan");
    app.init_resource::<Fixture>()
        .add_systems(
            Update,
            stage
                .run_if(in_state(AppState::InGame))
                .run_if(in_state(InGamePhase::Running))
                .run_if(in_state(CutScene::Off)),
        )
        .add_systems(Update, clear.run_if(on_message::<Respawn>).before(stage))
        .add_systems(OnExit(AppState::InGame), clear);
}

fn clear(mut commands: Commands, mut fixture: ResMut<Fixture>) {
    if let Some(car) = fixture.car.take() {
        commands.entity(car).try_despawn();
    }
}

fn stage(world: &mut World) {
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let crossing = keys.just_pressed(KeyCode::F9);
    let airborne = keys.just_pressed(KeyCode::F10);
    let remove = keys.just_pressed(KeyCode::F11);
    if !crossing && !airborne && !remove {
        return;
    }
    world.resource_scope(|world, mut fixture: Mut<Fixture>| {
        let mut players = world.query_filtered::<(Entity, &Transform, &Locomotion), (
            With<Player>,
            Without<Dying>,
            Without<Driving>,
            Without<Slung>,
            Without<ExclusiveAvatarPose>,
        )>();
        let Ok((entity, at, motion)) = players.single(world) else {
            if remove {
                info!("Playtest aid: A10 vehicle cleanup deferred until ordinary control");
            }
            return;
        };
        if !motion.grounded || !playable_recovery_ready(world, entity) {
            return;
        }
        if remove && let Some(car) = fixture.car.take() {
            if let Ok(car) = world.get_entity_mut(car) {
                car.despawn();
            }
            info!("Playtest aid: A10 staged vehicle removed after control returned");
            return;
        }
        if crossing && fixture.car.is_none() {
            let center = at.translation.xz();
            // Spawn side-on to the standing actor; the actual sedan then
            // brakes in the usual way rather than being guided into contact.
            let heading = (at.rotation * Vec3::X).xz().normalize_or_zero();
            fixture.car = Some(stage_crossing(world, center, heading));
            info!(
                "Playtest aid: A10 stock traffic starting lane at {center:?}, heading {heading:?}"
            );
        } else if airborne && fixture.car.is_none() {
            let before = at.translation;
            if let Some(mut pose) = world.get_mut::<Transform>(entity) {
                pose.translation.y += 4.0;
            }
            if let Some(mut motion) = world.get_mut::<Locomotion>(entity) {
                motion.stand_still();
                motion.grounded = false;
            }
            info!("Playtest aid: A10 ordinary airborne start at {before:?} +4m");
        }
    });
}
