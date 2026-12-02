//! Creatures a Perimeter gun brought down: they tip onto their side, lie a
//! while, sink out of sight and later return to the start of their route as a
//! fresh animal, so the belt along the wall stays populated. A machine
//! (`machines.rs`) does not return: once sunk, it is gone. One a gun shot
//! blows up as it falls (`explosions.rs`); one that walked into the wall only
//! powers down. An anomaly's victim (`victims.rs`) is a carcass: it lies for
//! minutes under flies, flattened if a bald took it, before it returns.

use bevy::prelude::*;

use super::machines::Machine;
use super::movement::{Wildlife, smooth};
use super::mutants::{Mutant, PackMember, PackPatrol};
use super::{Kind, Terrain};
use crate::world::explosions::Blast;

/// Seconds to tip over, to lie on the ground and to sink out of sight.
const FALL: f32 = 0.6;
const LIE: f32 = 8.0;
const SINK: f32 = 2.5;
/// Seconds after the hit when the animal returns to its route.
const RETURN: f32 = 45.0;
/// Seconds an anomaly's carcass lies before it sinks.
pub(super) const CARCASS: f32 = 240.0;
/// How flat a bald presses its victim, as a share of its height.
const FLAT: f32 = 0.22;
/// How far it rolls, short of lying flat, in radians.
const ROLL: f32 = 1.45;

/// A creature brought down: it stops moving and posing until it returns.
#[derive(Component, Clone, Copy, Debug)]
pub(in crate::world) struct Downed {
    elapsed: f32,
    /// 1 tips it onto its right side (model +X), -1 onto its left.
    side: f32,
    /// Where it stood when hit, taken on its first downed frame.
    rest: Option<Transform>,
    /// Whether a gun brought it down, rather than it powering down.
    shot: bool,
    /// Seconds it lies before it sinks.
    lie: f32,
    /// Pressed flat where it stood, rather than tipped on its side.
    crushed: bool,
}

impl Downed {
    pub(in crate::world) fn new(side: f32) -> Self {
        Self {
            elapsed: 0.0,
            side: side.signum(),
            rest: None,
            shot: false,
            lie: LIE,
            crushed: false,
        }
    }

    /// One a gun's fire brought down, falling away from the gun.
    pub(in crate::world) fn shot(side: f32) -> Self {
        Self {
            shot: true,
            ..Self::new(side)
        }
    }

    /// An anomaly's victim, `crushed` flat by a bald.
    pub(super) fn carcass(side: f32, crushed: bool) -> Self {
        Self {
            lie: CARCASS,
            crushed,
            ..Self::new(side)
        }
    }

    /// Seconds after the hit when it returns to its route.
    fn returns(&self) -> f32 {
        RETURN - LIE + self.lie
    }

    pub(super) fn sink_depth(&self) -> f32 {
        let size = self.rest.map_or(0.0, |rest| rest.scale.x);
        size * 0.9 * fall(self.elapsed, self.lie).1
    }
}

/// How far it has tipped over and sunk, each from 0 to 1, `elapsed` seconds
/// after the hit, lying `lie` seconds between.
fn fall(elapsed: f32, lie: f32) -> (f32, f32) {
    (
        smooth(elapsed / FALL),
        smooth((elapsed - FALL - lie) / SINK),
    )
}

/// Downed creatures, with what returns them to their route.
type Fallen<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Downed,
        &'static mut Transform,
        &'static mut Wildlife,
        Option<&'static mut Mutant>,
        Option<&'static PackMember>,
        &'static mut Visibility,
        Has<Machine>,
    ),
>;

/// Tips downed creatures over and sinks them, then sends them back to their route
/// or, for a machine, despawns it. A machine a gun shot blows up as it starts to fall.
pub(in crate::world) fn fell_downed(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut downed: Fallen,
    packs: Query<&PackPatrol>,
    mut blasts: MessageWriter<Blast>,
) {
    let dt = time.delta_secs();
    for (entity, mut down, mut pose, mut motion, mutant, member, mut visibility, machine) in
        &mut downed
    {
        if machine && down.shot && down.rest.is_none() {
            blasts.write(Blast {
                at: pose.translation + Vec3::Y * pose.scale.y * 0.45,
                size: pose.scale.y,
            });
        }
        let rest = *down.rest.get_or_insert(*pose);
        down.elapsed += dt;
        if machine && down.elapsed >= FALL + down.lie + SINK {
            commands.entity(entity).despawn();
            continue;
        }
        if down.elapsed >= down.returns() {
            *motion = motion.reborn();
            if let Some(mut mutant) = mutant {
                *mutant = mutant.reborn(motion.kind);
            }
            let time = member
                .and_then(|member| packs.get(member.0).ok())
                .map_or(0.0, PackPatrol::time);
            *pose = motion.pose_at(&terrain, time);
            *visibility = Visibility::Inherited;
            commands.entity(entity).remove::<Downed>();
            continue;
        }
        let (tip, sink) = fall(down.elapsed, down.lie);
        let size = rest.scale.x;
        if down.crushed {
            pose.scale = rest.scale * Vec3::new(1.0 + 0.3 * tip, 1.0 - (1.0 - FLAT) * tip, 1.0);
        } else {
            // The origin is at its feet: lift it by about half its girth as it rolls.
            pose.rotation = rest.rotation * Quat::from_rotation_z(-down.side * ROLL * tip);
        }
        let lift = if down.crushed && motion.kind == Kind::Mutt {
            0.0
        } else {
            0.12 * tip
        };
        pose.translation = rest.translation + Vec3::Y * (size * lift - down.sink_depth());
        if sink >= 1.0 {
            *visibility = Visibility::Hidden;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::{Kind, Route};
    use super::*;

    #[test]
    fn a_fall_tips_lies_sinks_in_that_order() {
        assert_eq!(fall(0.0, LIE), (0.0, 0.0));
        assert_eq!(fall(FALL, LIE), (1.0, 0.0));
        assert_eq!(fall(FALL + LIE, LIE).1, 0.0);
        assert!(fall(FALL + LIE + SINK * 0.5, LIE).1 > 0.4);
        assert_eq!(fall(FALL + LIE + SINK, LIE), (1.0, 1.0));
    }

    #[test]
    // An anomaly's victim lies for minutes, not seconds, and a bald's lies
    // flattened instead of on its side; then it returns as any other does.
    fn an_anomaly_carcass_lies_long_and_a_bald_flattens_it() {
        let terrain = Terrain::new();
        let route = Route {
            center: Vec2::new(-400.0, 300.0),
            radius: Vec2::ZERO,
            phase: 0.2,
            speed: 0.0,
        };
        let mutt = Wildlife::new(Kind::Mutt, route, None);
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain.clone())
            .add_message::<Blast>()
            .add_systems(Update, fell_downed);
        let pose = mutt.initial_pose(&terrain);
        let [crushed, felled] = [true, false].map(|crushed| {
            app.world_mut()
                .spawn((
                    pose,
                    Wildlife::new(Kind::Mutt, route, None),
                    Visibility::default(),
                    Downed::carcass(1.0, crushed),
                ))
                .id()
        });
        let run = |app: &mut App, seconds: f32| {
            for _ in 0..(seconds / 0.5).round() as u32 {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(Duration::from_millis(500));
                app.update();
            }
        };
        run(&mut app, 60.0);
        let flat = app.world().get::<Transform>(crushed).unwrap();
        assert!(flat.scale.y < 0.4 * pose.scale.y && flat.rotation == pose.rotation);
        let side = app.world().get::<Transform>(felled).unwrap();
        assert!(side.scale == pose.scale && side.rotation != pose.rotation);
        for id in [crushed, felled] {
            assert!(app.world().get::<Downed>(id).is_some());
            assert_eq!(
                app.world().get::<Visibility>(id),
                Some(&Visibility::Inherited)
            );
        }
        run(&mut app, CARCASS + RETURN - LIE - 60.0 + 1.0);
        for id in [crushed, felled] {
            assert!(app.world().get::<Downed>(id).is_none(), "never returned");
            assert_eq!(app.world().get::<Transform>(id).unwrap().scale, pose.scale);
        }
    }

    #[test]
    fn a_crushed_mutt_stays_on_the_ground_before_it_sinks() {
        let terrain = Terrain::new();
        let route = Route {
            center: Vec2::new(-400.0, 300.0),
            radius: Vec2::ZERO,
            phase: 0.0,
            speed: 0.0,
        };
        let motion = Wildlife::new(Kind::Mutt, route, None);
        let rest = motion.initial_pose(&terrain);
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain)
            .add_message::<Blast>()
            .add_systems(Update, fell_downed);
        let dog = app
            .world_mut()
            .spawn((
                rest,
                motion,
                Visibility::default(),
                Downed::carcass(1.0, true),
            ))
            .id();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(FALL));
        app.update();
        let flattened = app.world().get::<Transform>(dog).unwrap();
        assert!(
            (flattened.translation.y - rest.translation.y).abs() < 0.001,
            "a pressed-flat dog must not float above the ground"
        );
        assert!(flattened.scale.y < rest.scale.y * 0.3);

        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(CARCASS + SINK * 0.5));
        app.update();
        assert!(
            app.world().get::<Transform>(dog).unwrap().translation.y < rest.translation.y - 0.3
        );
    }

    #[test]
    fn a_downed_machine_sinks_and_is_gone() {
        let terrain = Terrain::new();
        let route = Route {
            center: Vec2::new(-400.0, 300.0),
            radius: Vec2::ZERO,
            phase: 0.2,
            speed: 0.0,
        };
        let drone = Wildlife::new(Kind::Discdrone, route, None);
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain.clone())
            .add_message::<Blast>()
            .add_systems(Update, fell_downed);
        let id = app
            .world_mut()
            .spawn((
                drone.initial_pose(&terrain),
                drone,
                Visibility::default(),
                Downed::new(-1.0),
                Machine::marching(Vec2::X, 1.2),
            ))
            .id();
        for _ in 0..((FALL + LIE + SINK) / 0.05).round() as u32 + 2 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            app.update();
        }
        assert!(app.world().get_entity(id).is_err(), "the machine came back");
    }

    #[test]
    fn only_a_shot_machine_blows_up_and_only_once() {
        #[derive(Resource, Default)]
        struct Heard(Vec<Blast>);
        let terrain = Terrain::new();
        let route = Route {
            center: Vec2::new(-400.0, 300.0),
            radius: Vec2::ZERO,
            phase: 0.2,
            speed: 0.0,
        };
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain.clone())
            .init_resource::<Heard>()
            .add_message::<Blast>()
            .add_systems(
                Update,
                (
                    fell_downed,
                    |mut blasts: MessageReader<Blast>, mut heard: ResMut<Heard>| {
                        heard.0.extend(blasts.read().copied());
                    },
                )
                    .chain(),
            );
        let down = [
            (Kind::Mechastag, Downed::shot(1.0), true),
            (Kind::Clawdrone, Downed::new(1.0), true),
            (Kind::Hexadeer, Downed::shot(1.0), false),
        ];
        for (kind, downed, machine) in down {
            let motion = Wildlife::new(kind, route, None);
            let mut body = app.world_mut().spawn((
                motion.initial_pose(&terrain),
                motion,
                Visibility::default(),
                downed,
            ));
            if machine {
                body.insert(Machine::marching(Vec2::X, 1.2));
            }
        }
        for _ in 0..20 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            app.update();
        }
        let heard = &app.world().resource::<Heard>().0;
        assert_eq!(heard.len(), 1, "{heard:?}");
        let stag = Wildlife::new(Kind::Mechastag, route, None).initial_pose(&terrain);
        assert!(heard[0].at.y > stag.translation.y && heard[0].size == stag.scale.y);
    }

    #[test]
    fn a_downed_deer_falls_on_its_side_vanishes_and_returns_to_its_route() {
        let terrain = Terrain::new();
        let route = Route {
            center: Vec2::new(-400.0, 300.0),
            radius: Vec2::new(5.2, 4.0),
            phase: 0.7,
            speed: 0.15,
        };
        let deer = Wildlife::new(Kind::Hexadeer, route, None);
        let start = deer.initial_pose(&terrain);
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain.clone())
            .add_message::<Blast>()
            .add_systems(Update, fell_downed);
        let mut moved = start;
        moved.translation += Vec3::new(3.0, 0.0, 2.0);
        let id = app
            .world_mut()
            .spawn((moved, deer, Visibility::default(), Downed::new(1.0)))
            .id();
        let step = |seconds: f32, app: &mut App| {
            for _ in 0..(seconds / 0.05).round() as u32 {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(Duration::from_millis(50));
                app.update();
            }
        };
        step(1.0, &mut app);
        let pose = *app.world().get::<Transform>(id).expect("deer");
        let up = pose.rotation * Vec3::Y;
        assert!(up.y < 0.3, "the deer lies on its side: up {up}");
        assert!(app.world().get::<Downed>(id).is_some());
        step(FALL + LIE + SINK, &mut app);
        assert_eq!(app.world().get::<Visibility>(id), Some(&Visibility::Hidden));
        step(RETURN, &mut app);
        let world = app.world();
        assert!(world.get::<Downed>(id).is_none());
        assert_eq!(world.get::<Visibility>(id), Some(&Visibility::Inherited));
        let back = world.get::<Transform>(id).expect("deer");
        assert!(back.translation.distance(start.translation) < 0.01);
        assert!((back.rotation * Vec3::Y).y > 0.99);
    }
}
