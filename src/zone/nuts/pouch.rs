use bevy::prelude::*;

use crate::player::{Driving, Dying, Player, Respawn};
use crate::save::SaveRestored;
use crate::zone::collect::{Collected, Hoard, in_pickup_reach};
use crate::zone::field::AnomalyField;
use crate::zone::stash;

use super::{MAX_NUTS, Nut};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Resource)]
pub(crate) struct NutPouch(u8);

impl Default for NutPouch {
    fn default() -> Self {
        Self::with_count(MAX_NUTS as u8)
    }
}

impl NutPouch {
    pub(crate) fn with_count(count: u8) -> Self {
        Self(count.min(MAX_NUTS as u8))
    }

    pub(crate) fn remaining(self) -> u8 {
        self.0
    }

    pub(super) fn spend(&mut self) -> bool {
        if self.0 == 0 {
            return false;
        }
        self.0 -= 1;
        true
    }

    fn refill(&mut self, how_many: u8) -> bool {
        let next = Self::with_count(self.0.saturating_add(how_many));
        if *self == next {
            return false;
        }
        *self = next;
        true
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PouchAction {
    Thrown,
    Received,
    Empty,
}

#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct PouchChanged {
    pub at: Vec3,
    pub action: PouchAction,
}

type OnFoot<'w, 's> =
    Query<'w, 's, &'static Transform, (With<Player>, Without<Driving>, Without<Dying>)>;

pub(in crate::zone) fn recover_nuts(
    mut commands: Commands,
    players: OnFoot,
    field: AnomalyField,
    mut nuts: Query<(Entity, &mut Nut, &Transform)>,
    mut pouch: ResMut<NutPouch>,
    mut changed: MessageWriter<PouchChanged>,
) {
    let feet = players.single().ok().map(|pose| pose.translation);
    for (entity, mut nut, pose) in &mut nuts {
        if !nut.resting || nut.lost || nut.order == 0 {
            continue;
        }
        let at = pose.translation;
        if field.around(at, 0.0).next().is_some() {
            // Once a resting probe enters a footprint it is lost, even if a
            // drifting anomaly moves on again before the stalker reaches it.
            nut.lost = true;
        } else if let Some(feet) = feet
            && in_pickup_reach(feet, at)
            && pouch.refill(1)
        {
            commands.entity(entity).despawn();
            changed.write(PouchChanged {
                at,
                action: PouchAction::Received,
            });
        }
    }
}

pub(in crate::zone) fn refill_from_stashes(
    mut collected: MessageReader<Collected>,
    mut pouch: ResMut<NutPouch>,
    mut changed: MessageWriter<PouchChanged>,
) {
    for item in collected.read() {
        if item.hoard == Hoard::Stash && pouch.refill(stash::NUTS) {
            changed.write(PouchChanged {
                at: item.at,
                action: PouchAction::Received,
            });
        }
    }
}

/// A load replaces the pouch the save holds and a respawn ends the throw the
/// stalker died with: what was in the air is dropped, so nothing the old game
/// set off comes down in an anomaly once they are home. A laid probe is the
/// stalker's own line into the Zone and stays through a respawn; a load puts
/// back a pouch with no nut in the world, so it takes every one.
pub(in crate::zone) fn clear_probes_on_reset(
    mut commands: Commands,
    (mut respawns, mut restored): (MessageReader<Respawn>, MessageReader<SaveRestored>),
    probes: Query<(Entity, &Nut)>,
) {
    let loaded = restored.read().count() > 0;
    let respawned = respawns.read().count() > 0;
    if !loaded && !respawned {
        return;
    }
    for (probe, nut) in &probes {
        if loaded || !nut.resting {
            commands.entity(probe).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::footprint::Shape;
    use crate::zone::{Anomaly, AnomalyKind, Link};

    fn app(count: u8) -> App {
        let mut app = App::new();
        app.insert_resource(NutPouch::with_count(count))
            .add_message::<PouchChanged>()
            .add_message::<Collected>()
            .add_systems(Update, (recover_nuts, refill_from_stashes).chain());
        app
    }

    fn lay(app: &mut App, at: Vec3, lost: bool) -> Entity {
        app.world_mut()
            .spawn((
                Nut {
                    velocity: Vec3::ZERO,
                    resting: true,
                    slammed: false,
                    order: 1,
                    shown: None,
                    lost,
                },
                Transform::from_translation(at),
            ))
            .id()
    }

    /// A nut on its way down.
    fn flying(app: &mut App, at: Vec3) -> Entity {
        app.world_mut()
            .spawn((
                Nut {
                    velocity: Vec3::Y,
                    resting: false,
                    slammed: false,
                    order: 1,
                    shown: None,
                    lost: false,
                },
                Transform::from_translation(at),
            ))
            .id()
    }

    #[test]
    // A load keeps no nut at all; a death's respawn drops the one in the air
    // and keeps the ones laid down, the stalker's own line into the Zone.
    fn a_reset_drops_what_the_old_game_left_in_the_air() {
        let mut app = App::new();
        app.add_message::<Respawn>()
            .add_message::<SaveRestored>()
            .add_systems(Update, clear_probes_on_reset);
        let laid = lay(&mut app, Vec3::X * 2.0, false);
        let airborne = flying(&mut app, Vec3::Y);
        app.world_mut().write_message(Respawn);
        app.update();
        let world = app.world();
        assert!(
            world.get_entity(airborne).is_err(),
            "the throw ends with the life"
        );
        assert!(
            world.get_entity(laid).is_ok(),
            "the laid probe stays for the next walk"
        );
        app.world_mut().write_message(SaveRestored);
        app.update();
        assert!(app.world().get_entity(laid).is_err(), "a load keeps no nut");
    }

    #[test]
    fn a_restore_and_respawn_together_do_not_drop_the_next_throw() {
        let mut app = App::new();
        app.add_message::<Respawn>()
            .add_message::<SaveRestored>()
            .add_systems(Update, clear_probes_on_reset);
        app.world_mut().write_message(Respawn);
        app.world_mut().write_message(SaveRestored);
        app.update();
        let next = flying(&mut app, Vec3::Y);
        app.update();
        assert!(
            app.world().get_entity(next).is_ok(),
            "both reset readers were consumed"
        );
    }

    #[test]
    fn five_safe_nuts_return_once_when_crossed_on_foot() {
        let mut app = app(55);
        for i in 1..=5 {
            lay(&mut app, Vec3::X * (i as f32 * 2.0), false);
        }
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::default()))
            .id();
        for i in 1..=5 {
            app.world_mut()
                .get_mut::<Transform>(player)
                .unwrap()
                .translation = Vec3::X * (i as f32 * 2.0);
            app.update();
        }
        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<NutPouch>().remaining(), 60);
        assert_eq!(world.query::<&Nut>().iter(world).count(), 0);
    }

    #[test]
    fn linked_footprints_and_prior_contacts_deny_recovery() {
        let mut app = app(56);
        let first = lay(&mut app, Vec3::ZERO, false);
        let second = lay(&mut app, Vec3::new(0.0, 0.0, 0.2), true);
        let third = lay(&mut app, Vec3::new(0.0, 0.0, 0.4), false);
        let bolt = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::Lightning, 3),
                GlobalTransform::from_translation(Vec3::NEG_X * 24.0),
                Link(Vec2::X * 24.0),
            ))
            .id();
        app.update();
        app.world_mut().despawn(bolt);
        app.world_mut()
            .spawn((Player::default(), Transform::default()));
        app.update();
        let world = app.world();
        for probe in [first, second, third] {
            assert!(world.get::<Nut>(probe).is_some_and(|nut| nut.lost));
        }
        assert_eq!(world.resource::<NutPouch>().remaining(), 56);
    }

    #[test]
    fn irregular_footprint_distinguishes_a_lobe_from_the_safe_recess() {
        let mut app = app(58);
        let lobe = Vec3::X * 5.0;
        let recess = Vec3::Z * 4.0;
        let lost = lay(&mut app, lobe, false);
        let safe = lay(&mut app, recess, false);
        app.world_mut().spawn((
            Anomaly {
                kind: AnomalyKind::MosquitoBald,
                index: 1,
                radius: 4.5,
                shape: Shape([0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            },
            GlobalTransform::IDENTITY,
        ));
        let walker = app
            .world_mut()
            .spawn((Player::default(), Transform::from_translation(lobe)))
            .id();
        app.update();
        assert!(app.world().get::<Nut>(lost).unwrap().lost);
        app.world_mut()
            .get_mut::<Transform>(walker)
            .unwrap()
            .translation = recess;
        app.update();
        assert!(app.world().get_entity(safe).is_err());
        assert_eq!(app.world().resource::<NutPouch>().remaining(), 59);
    }

    #[test]
    fn landing_a_real_probe_in_each_kind_never_returns_it_to_the_pouch() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        use super::super::{BaldHit, NutLanded, NutLook, fly_nuts, nut, prepare_nuts};
        use crate::world::Terrain;
        use crate::zone::{AnomalyDischarged, Cycle};

        let terrain = Terrain::new();
        let xz = Vec2::new(-300.0, 40.0);
        let center = xz.extend(terrain.mesh_height_at(xz)).xzy();
        for kind in AnomalyKind::ALL {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, AssetPlugin::default()))
                .init_asset::<Mesh>()
                .init_asset::<StandardMaterial>()
                .insert_resource(terrain.clone())
                .insert_resource(NutPouch::with_count(59))
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                    16,
                )))
                .add_message::<BaldHit>()
                .add_message::<NutLanded>()
                .add_message::<AnomalyDischarged>()
                .add_message::<PouchChanged>()
                .add_systems(Startup, prepare_nuts)
                .add_systems(Update, (fly_nuts, recover_nuts).chain());
            app.world_mut().spawn((
                Anomaly::new(kind, 1),
                Cycle::default(),
                GlobalTransform::from_translation(center),
            ));
            app.update();
            let look = app.world().resource::<NutLook>();
            let probe = nut(look, center + Vec3::Y * 1.5 + Vec3::X * 0.1, center, 1);
            let entity = app.world_mut().spawn(probe).id();
            for _ in 0..320 {
                app.update();
                if app.world().get::<Nut>(entity).is_none_or(|nut| nut.resting) {
                    break;
                }
            }
            if let Some(at) = app.world().get::<Transform>(entity).map(|p| p.translation) {
                assert!(app.world().get::<Nut>(entity).unwrap().resting, "{kind:?}");
                app.world_mut()
                    .spawn((Player::default(), Transform::from_translation(at)));
                app.update();
            }
            assert_eq!(
                app.world().resource::<NutPouch>().remaining(),
                59,
                "{kind:?}"
            );
        }
    }

    #[test]
    fn stashes_refill_at_most_sixty_and_an_empty_pouch_cannot_throw() {
        let mut app = app(0);
        {
            let mut pouch = app.world_mut().resource_mut::<NutPouch>();
            assert!(!pouch.spend(), "an empty pouch rejects the throw");
            for _ in 0..58 {
                assert!(pouch.refill(1));
            }
        }
        app.world_mut().write_message(Collected {
            hoard: Hoard::Stash,
            id: 8,
            at: Vec3::ZERO,
        });
        app.update();
        let mut pouch = app.world_mut().resource_mut::<NutPouch>();
        assert_eq!(pouch.remaining(), 60);
        assert!(pouch.spend());
        assert_eq!(pouch.remaining(), 59);
    }
}
