//! Flies over remains: a dozen dark specks circling close over a carcass
//! for as long as it lies (`bodies.rs`) or, through `Swarm`, any remains
//! that ask for them. They
//! show by day only; `audio/anomalies.rs` gives them their buzz.

use bevy::prelude::*;
use gt_atmos::Atmos;

use crate::world::WorldClock;

/// Flies in a swarm.
pub(super) const FLIES: usize = 12;
/// Below this daylight the flies have settled for the night.
pub(crate) const FLY_DAYLIGHT: f32 = 0.25;

/// Flies over remains, for `left` seconds, or for good.
#[derive(Component, Clone, Copy, Debug)]
#[require(Transform, Visibility)]
pub(crate) struct Swarm {
    left: Option<f32>,
}

impl Swarm {
    /// Flies that stay as long as the remains do.
    pub(crate) const FOREVER: Self = Self { left: None };

    /// Flies that leave after `seconds`.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "for remains that fade (dressing flies)")
    )]
    pub(crate) fn lasting(seconds: f32) -> Self {
        Self {
            left: Some(seconds),
        }
    }
}

/// One fly, the `0`th of its swarm.
#[derive(Component)]
pub(in crate::world) struct Fly(u8);

/// Gives each new swarm its flies, sharing one speck mesh and material,
/// made once.
pub(in crate::world) fn dress_swarms(
    mut commands: Commands,
    swarms: Query<Entity, Added<Swarm>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut look: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
) {
    for swarm in &swarms {
        let (mesh, material) = look
            .get_or_insert_with(|| {
                let speck = meshes.add(Sphere::new(0.012).mesh().ico(1).expect("a small ico"));
                let dark = materials.add(StandardMaterial {
                    base_color: Color::srgb(0.03, 0.03, 0.025),
                    perceptual_roughness: 0.6,
                    ..default()
                });
                (speck, dark)
            })
            .clone();
        commands.entity(swarm).with_children(|flies| {
            for i in 0..FLIES {
                flies.spawn((
                    Fly(i as u8),
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::default(),
                ));
            }
        });
    }
}

/// Where fly `i` circles, `t` seconds in: each on its own loop and pace,
/// within 0.6 m of the swarm's middle and 0.2 to 0.8 m up.
fn circle(i: u8, t: f32) -> Vec3 {
    let n = i as f32;
    let turn = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
    let angle = turn * t * (2.5 + (i % 5) as f32 * 0.9) + n * 2.39;
    let radius = 0.18 + 0.05 * (i % 7) as f32 + 0.08 * (t * 3.1 + n).sin();
    let height = 0.35 + 0.04 * (i % 9) as f32 + 0.12 * (t * 4.3 + n * 1.7).sin();
    Vec3::new(angle.cos() * radius, height, angle.sin() * radius)
}

/// Circles the flies, hides them by night and sends them off with the carcass.
pub(in crate::world) fn buzz_swarms(
    mut commands: Commands,
    time: Res<Time>,
    clock: Res<WorldClock>,
    atmos: Res<Atmos>,
    mut swarms: Query<(Entity, &mut Swarm, &mut Visibility)>,
    mut flies: Query<(&Fly, &mut Transform)>,
) {
    let dt = time.delta_secs();
    let shown = if atmos.daylight(&clock) > FLY_DAYLIGHT {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for (entity, mut swarm, mut visibility) in &mut swarms {
        if let Some(left) = swarm.left.as_mut() {
            *left -= dt;
            if *left <= 0.0 {
                commands.entity(entity).despawn();
                continue;
            }
        }
        visibility.set_if_neq(shown);
    }
    let t = time.elapsed_secs();
    for (fly, mut pose) in &mut flies {
        pose.translation = circle(fly.0, t);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn swarm_at(hour: f32, swarm: Swarm) -> (App, Entity) {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .init_resource::<gt_atmos::Atmos>()
            .insert_resource(WorldClock::at(hour))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Update, (dress_swarms, buzz_swarms).chain());
        let id = app
            .world_mut()
            .spawn((swarm, Transform::from_xyz(3.0, 1.0, 4.0)))
            .id();
        (app, id)
    }

    fn run(app: &mut App, seconds: f32) {
        for _ in 0..(seconds / 0.05).round() as u32 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            app.update();
        }
    }

    fn flies(app: &mut App) -> Vec<Vec3> {
        let world = app.world_mut();
        world
            .query_filtered::<&Transform, With<Fly>>()
            .iter(world)
            .map(|pose| pose.translation)
            .collect()
    }

    #[test]
    // By day a dozen flies circle close over the remains, never still; by
    // night the swarm is gone from sight.
    fn flies_circle_the_remains_by_day_and_hide_by_night() {
        let (mut app, swarm) = swarm_at(12.0, Swarm::FOREVER);
        run(&mut app, 0.1);
        let before = flies(&mut app);
        run(&mut app, 0.2);
        let after = flies(&mut app);
        assert_eq!(before.len(), FLIES);
        for (a, b) in before.iter().zip(&after) {
            assert!(a.distance(*b) > 0.01);
            assert!(b.xz().length() < 0.8 && (0.1..1.2).contains(&b.y), "{b}");
        }
        assert_eq!(
            app.world().get::<Visibility>(swarm),
            Some(&Visibility::Inherited)
        );

        let (mut night, swarm) = swarm_at(0.5, Swarm::FOREVER);
        run(&mut night, 0.1);
        assert_eq!(
            night.world().get::<Visibility>(swarm),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    fn a_carcass_swarm_leaves_when_its_time_is_up_and_a_remains_swarm_stays() {
        let (mut app, swarm) = swarm_at(12.0, Swarm::lasting(1.0));
        run(&mut app, 0.9);
        assert!(app.world().get_entity(swarm).is_ok());
        run(&mut app, 0.2);
        assert!(app.world().get_entity(swarm).is_err());
        assert!(flies(&mut app).is_empty());
        let (mut app, swarm) = swarm_at(12.0, Swarm::FOREVER);
        run(&mut app, 5.0);
        assert!(app.world().get_entity(swarm).is_ok());
    }
}
