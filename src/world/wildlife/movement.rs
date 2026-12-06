use bevy::prelude::*;

use crate::zone::field::FieldHit;
use crate::zone::senses::Senses;

use super::downed::Downed;
use super::machines::Machine;
use super::mutants::Mutant;
use super::sound::MotionSound;
use super::wary::{Fence, Wariness, deeper, senses_anomalies, wariness};
use super::{BASE, CreatureSound, Cue, HALF_SIZE, Kind, Route, Terrain};

const REACH: f32 = 2.15;
const STRIKE_TIME: f32 = 0.60;
const HUNT_RANGE: f32 = 23.0;
const PURSUIT_LEASH: f32 = 31.0;
/// How far clear of an anomaly's column, and above its reach, birds keep.
pub(super) const BIRD_MARGIN: f32 = 3.0;

#[derive(Clone, Copy)]
pub(super) struct Flight {
    pub cruise: f32,
    pub lands: bool,
}

impl Flight {
    fn lift(self, age: f32) -> f32 {
        if !self.lands {
            return 1.0;
        }
        let t = age.rem_euclid(36.0);
        match t {
            ..18.0 => 1.0,
            ..22.0 => 1.0 - smooth((t - 18.0) / 4.0),
            ..31.0 => 0.0,
            _ => smooth((t - 31.0) / 5.0),
        }
    }
}

#[derive(Clone, Copy, Default)]
enum Hunt {
    #[default]
    Patrol,
    Chase {
        prey: Entity,
        until: f32,
    },
    Strike {
        prey: Entity,
        since: f32,
    },
    Recover {
        until: f32,
    },
}

impl Hunt {
    fn target(self) -> Option<Entity> {
        match self {
            Self::Chase { prey, .. } | Self::Strike { prey, .. } => Some(prey),
            _ => None,
        }
    }
}

#[derive(Component)]
pub(in crate::world) struct Wildlife {
    pub(super) kind: Kind,
    pub(super) senses_anomalies: bool,
    route: Route,
    flight: Option<Flight>,
    hunt: Hunt,
    route_time: f32,
    pub(super) age: f32,
    pub(super) gait: f32,
    pub(super) pace: f32,
    pub(super) run: f32,
    pub(super) air: f32,
    pub(super) lunge: f32,
    pub(super) look: f32,
    pub(super) attention: f32,
}

impl Wildlife {
    pub(super) fn new(kind: Kind, route: Route, flight: Option<Flight>) -> Self {
        Self {
            kind,
            senses_anomalies: (super::mutants::is_mutant(kind) || super::zone_walker(kind, route))
                && senses_anomalies(kind, route),
            route,
            flight,
            hunt: Hunt::Recover {
                until: 4.0 + route.phase.rem_euclid(4.0),
            },
            route_time: 0.0,
            age: 0.0,
            gait: route.phase.fract(),
            pace: 0.0,
            run: 0.0,
            air: flight.map_or(0.0, |flight| flight.lift(0.0)),
            lunge: 0.0,
            look: 0.0,
            attention: 0.0,
        }
    }

    /// A fresh animal of the same kind at the start of the same route.
    pub(super) fn reborn(&self) -> Self {
        Self::new(self.kind, self.route, self.flight)
    }

    pub(super) fn initial_pose(&self, terrain: &Terrain) -> Transform {
        self.pose_at(terrain, 0.0)
    }

    pub(super) fn pose_at(&self, terrain: &Terrain, time: f32) -> Transform {
        let (at, direction) = self.route.sample(time);
        Transform::from_xyz(at.x, self.height(terrain, at), at.y)
            .with_rotation(heading(direction))
            .with_scale(Vec3::splat(self.kind.model().1))
    }

    pub(super) fn phase(&self) -> f32 {
        self.route.phase
    }

    pub(super) fn call_seed(&self) -> f32 {
        let cell = self.route.center.as_ivec2();
        let salt = ((self.phase() + 10.0) * 247.0) as u32;
        crate::world::terrain::lattice_hash(cell.x, cell.y, 0xCA11 + salt + self.kind as u32)
    }

    fn height(&self, terrain: &Terrain, at: Vec2) -> f32 {
        let ground = terrain.mesh_height_at(at) + 0.012;
        self.flight.map_or(ground, |flight| {
            let wave = ((self.age + self.route.phase) * 0.72).sin();
            ground + self.air * (flight.cruise + 0.65 * wave - ground)
        })
    }

    fn step(
        &mut self,
        entity: Entity,
        pose: &mut Transform,
        (terrain, senses, scratch): (&Terrain, &Senses, &mut Wariness),
        dt: f32,
        nearby: &[Animal],
    ) {
        self.age += dt;
        self.air = self.flight.map_or(0.0, |flight| {
            if flight.lands && self.perch_hushed(terrain, senses) {
                1.0
            } else {
                flight.lift(self.age)
            }
        });
        self.route_time += dt
            * self.flight.map_or(1.0, |flight| {
                if flight.lands {
                    0.14 + 0.86 * self.air
                } else {
                    1.0
                }
            });
        if self.kind == Kind::Chameleon {
            return;
        }
        let (patrol, tangent) = self.route.sample(self.route_time);
        let from = pose.translation.xz();
        let (at, facing) = if self.flight.is_some() {
            let point = patrol.extend(self.height(terrain, patrol)).xzy();
            let near = senses.field().near(point, BIRD_MARGIN);
            let at = steer_clear(point, near, tangent);
            let travel = at - from;
            (at, if at == patrol { tangent } else { travel })
        } else {
            self.step_ground(
                entity,
                (terrain, senses, scratch),
                pose.translation,
                patrol,
                dt,
                nearby,
            )
        };
        self.apply_travel(pose, terrain, at, facing, dt);
    }

    /// Whether a landing bird's perch lies where the birds are hushed: it
    /// keeps to the air there.
    fn perch_hushed(&self, terrain: &Terrain, senses: &Senses) -> bool {
        let perch = self.route.center;
        let ground = perch.extend(terrain.mesh_height_at(perch)).xzy();
        // The whole circuit: its centre, widened by the circuit's reach.
        let reach = self.route.radius.max_element();
        senses.around(ground, 36.0 + reach).any(|near| {
            near.hit.across - reach < crate::zone::senses::hush(near.hit.kind, near.stir).birds
        })
    }

    pub(super) fn apply_travel(
        &mut self,
        pose: &mut Transform,
        terrain: &Terrain,
        at: Vec2,
        facing: Vec2,
        dt: f32,
    ) {
        let from = pose.translation.xz();
        let delta = at - from;
        let speed = delta.length() / dt;
        let fade = 1.0 - (-10.0 * dt).exp();
        self.pace += (smooth(speed / 0.28) - self.pace) * fade;
        self.run += (smooth((speed - 1.55) / 2.75) - self.run) * fade;
        let stride = super::rig::stride(self.kind, self.run) * pose.scale.x;
        self.gait = (self.gait + delta.length() * 0.59 / stride).fract();
        pose.translation = Vec3::new(at.x, self.height(terrain, at), at.y);
        if facing.length_squared() > 0.00001 {
            let bank = self.air * (-0.16 + ((self.age + self.phase()) * 1.3).sin() * 0.075);
            pose.rotation = pose.rotation.slerp(
                heading(facing) * Quat::from_rotation_z(bank),
                1.0 - (-8.0 * dt).exp(),
            );
        }
    }

    fn step_ground(
        &mut self,
        entity: Entity,
        (terrain, senses, scratch): (&Terrain, &Senses, &mut Wariness),
        position: Vec3,
        patrol: Vec2,
        dt: f32,
        nearby: &[Animal],
    ) -> (Vec2, Vec2) {
        let from = position.xz();
        self.lunge = 0.0;
        if self.kind == Kind::Frostwolf
            && let Some(step) = self.hunt(terrain, from, dt, nearby)
        {
            return step;
        }
        if self.kind == Kind::Hexadeer
            && from.distance(self.route.center) < HUNT_RANGE
            && let Some(wolf) = nearby
                .iter()
                .filter(|other| other.hunt.target() == Some(entity))
                .min_by(|a, b| {
                    from.distance_squared(a.at)
                        .total_cmp(&from.distance_squared(b.at))
                })
        {
            let away = (from - wolf.at).normalize_or_zero();
            let dodging = matches!(wolf.hunt, Hunt::Strike { .. });
            let flee = if dodging {
                Vec2::from_angle(0.52).rotate(away)
            } else {
                away
            };
            let at = land_step(
                terrain,
                from,
                flee * (if dodging { 4.1 } else { 3.65 } * dt),
            );
            return (at, at - from);
        }
        let delta = (patrol - from).clamp_length_max(1.8 * dt);
        // Scenic and oblivious walkers, stationary patrols, and the chase
        // and flee paths above need no keep-out query. The live field
        // cheaply rejects each distant footprint before reading its outline.
        let fences = if self.senses_anomalies && delta != Vec2::ZERO {
            wariness(senses, position, scratch);
            &scratch.fences[..]
        } else {
            &[]
        };
        // The prechecked orbit is safe even on the scenic side of the border.
        let at = if (patrol - from).length() < 1.8 * dt && !deeper(fences, delta) {
            patrol
        } else {
            land_step_warily(terrain, from, delta, fences)
        };
        (at, at - from)
    }

    fn hunt(
        &mut self,
        terrain: &Terrain,
        from: Vec2,
        dt: f32,
        animals: &[Animal],
    ) -> Option<(Vec2, Vec2)> {
        if let Hunt::Recover { until } = self.hunt
            && self.age >= until
        {
            self.hunt = Hunt::Patrol;
        }
        if matches!(self.hunt, Hunt::Patrol)
            && let Some(prey) = animals
                .iter()
                .filter(|animal| {
                    animal.kind == Kind::Hexadeer
                        && from.distance_squared(animal.at) < HUNT_RANGE * HUNT_RANGE
                        && from.distance_squared(self.route.center) < 10.0 * 10.0
                        && dry_ground(terrain, (animal.at + from) * 0.5)
                })
                .min_by(|a, b| {
                    from.distance_squared(a.at)
                        .total_cmp(&from.distance_squared(b.at))
                })
        {
            self.hunt = Hunt::Chase {
                prey: prey.entity,
                until: self.age + 8.5,
            };
        }
        let target = self.hunt.target()?;
        let prey = animals.iter().find(|animal| animal.entity == target);
        if let Some(prey) = prey {
            let facing = prey.at - from;
            match self.hunt {
                Hunt::Chase { until, .. }
                    if self.age < until && from.distance(self.route.center) < PURSUIT_LEASH =>
                {
                    if facing.length_squared() <= REACH * REACH {
                        self.hunt = Hunt::Strike {
                            prey: target,
                            since: self.age,
                        };
                    } else {
                        let at = land_step(terrain, from, facing.normalize_or_zero() * (6.4 * dt));
                        return Some((at, facing));
                    }
                }
                _ => {}
            }
            if let Hunt::Strike { since, .. } = self.hunt {
                let progress = (self.age - since) / STRIKE_TIME;
                if progress < 1.0 {
                    self.lunge = (progress * std::f32::consts::PI).sin();
                    let burst = (self.lunge * 3.6 * dt).min((facing.length() - 0.9).max(0.0));
                    let at = land_step(terrain, from, facing.normalize_or_zero() * burst);
                    return Some((at, facing));
                }
            }
        }
        self.hunt = Hunt::Recover {
            until: self.age + 34.0 + self.phase().rem_euclid(11.0),
        };
        None
    }
}

#[derive(Clone, Copy)]
pub(in crate::world) struct Animal {
    entity: Entity,
    at: Vec2,
    kind: Kind,
    hunt: Hunt,
}

/// The animals on their routes: not mutants or machines, nor any a gun brought down.
type Animals<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static mut Transform, &'static mut Wildlife),
    (Without<Mutant>, Without<Machine>, Without<Downed>),
>;

pub(in crate::world) fn move_wildlife(
    time: Res<Time>,
    terrain: Res<Terrain>,
    senses: Senses,
    mut animals: Animals,
    mut nearby: Local<Vec<Animal>>,
    mut scratch: Local<Wariness>,
    mut sounds: MessageWriter<CreatureSound>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    nearby.clear();
    nearby.extend(animals.iter().filter_map(|(entity, at, motion)| {
        (matches!(motion.kind, Kind::Frostwolf | Kind::Hexadeer)
            && motion.route.center.abs().max_element() < HALF_SIZE - HUNT_RANGE)
            .then_some(Animal {
                entity,
                at: at.translation.xz(),
                kind: motion.kind,
                hunt: motion.hunt,
            })
    }));
    for (entity, mut pose, mut motion) in &mut animals {
        let before = MotionSound::before(pose.translation, &motion);
        let prior = motion.hunt;
        motion.step(
            entity,
            &mut pose,
            (&terrain, &senses, &mut scratch),
            dt,
            &nearby,
        );
        let target = motion.hunt.target();
        let pursued = motion.kind == Kind::Hexadeer
            && nearby
                .iter()
                .any(|animal| animal.hunt.target() == Some(entity));
        // A bird does not call where the birds are hushed.
        let hushed = || motion.kind.is_bird() && senses.quiet(pose.translation).birds <= 0.0;
        before.emit(
            pose.translation,
            &motion,
            target.is_some() || pursued || hushed(),
            &mut sounds,
        );
        let voice = pose.translation + Vec3::Y * 0.65;
        match (prior, motion.hunt) {
            (Hunt::Strike { .. }, _) => {}
            (_, Hunt::Strike { .. }) => {
                sounds.write(CreatureSound::new(motion.kind, Cue::Strike, voice));
            }
            (_, Hunt::Chase { .. }) if prior.target().is_none() => {
                sounds.write(CreatureSound::new(motion.kind, Cue::Growl, voice));
            }
            _ => {}
        }
        if prior.target().is_none()
            && let Some(prey) = nearby.iter().find(|animal| Some(animal.entity) == target)
        {
            let at = prey.at;
            let height = terrain.mesh_height_at(at);
            sounds.write(CreatureSound::new(
                prey.kind,
                Cue::Alarm,
                Vec3::new(at.x, height + 0.85, at.y),
            ));
        }
    }
}

/// Where a bird flying for `point` goes instead: pushed out across the
/// ground of every anomaly column in `near` (those within `BIRD_MARGIN` of
/// it, above too) to the margin, so it slides round the column's side.
/// Dead centre, it goes out sideways to `heading`.
pub(super) fn steer_clear(
    point: Vec3,
    near: impl Iterator<Item = FieldHit>,
    heading: Vec2,
) -> Vec2 {
    near.fold(point.xz(), |at, hit| {
        let out = hit
            .offset
            .try_normalize()
            .unwrap_or(heading.perp().normalize_or_zero());
        at + out * (BIRD_MARGIN - hit.across).max(0.0)
    })
}

pub(super) fn dry_ground(terrain: &Terrain, at: Vec2) -> bool {
    (at - Vec2::from(BASE)).abs().max_element() > 22.0
        && !crate::world::cordon::near_wall_or_checkpoint(at, 1.0)
        && terrain.water_depth_at(at.x, at.y) <= 0.02
        && terrain.normal_at(at.x, at.y).y > 0.87
}

fn land_step(terrain: &Terrain, from: Vec2, delta: Vec2) -> Vec2 {
    land_step_warily(terrain, from, delta, &[])
}

fn land_step_warily(terrain: &Terrain, from: Vec2, delta: Vec2, fences: &[Fence]) -> Vec2 {
    [0.0, 0.72, -0.72, 1.25, -1.25]
        .into_iter()
        .map(|turn| from + Vec2::from_angle(turn).rotate(delta))
        .find(|&at| dry_ground(terrain, at) && !deeper(fences, at - from))
        .unwrap_or(from)
}

pub(super) fn heading(facing: Vec2) -> Quat {
    Quat::from_rotation_y(facing.x.atan2(facing.y))
}

pub(super) fn smooth(value: f32) -> f32 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use std::f32::consts::TAU;

    use super::*;
    use crate::world::wildlife::{flight_routes, ground_routes};
    use crate::zone::field::{footprint_edge, footprint_offset};
    use crate::zone::{Anomaly, AnomalyKind, Cycle};

    #[test]
    fn hangar_wolf_chases_lunges_and_recovers_while_deer_evades() {
        let terrain = Terrain::new();
        let ground = ground_routes(&terrain);
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain.clone())
            .add_message::<CreatureSound>()
            .add_systems(Update, move_wildlife);
        let ids = [Kind::Frostwolf, Kind::Hexadeer].map(|kind| {
            let (_, route) = ground
                .iter()
                .copied()
                .find(|(k, route)| *k == kind && route.center.distance(Vec2::from(BASE)) < 63.0)
                .expect("nearby hangar patrol");
            let animal = Wildlife::new(kind, route, None);
            app.world_mut()
                .spawn((animal.initial_pose(&terrain), animal))
                .id()
        });
        let mut chased = false;
        let mut fled = false;
        let mut lunged = false;
        let mut recovered = false;
        let mut encounter_sounds = Vec::new();
        for _ in 0..980 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            app.update();
            let wolf = app.world().get::<Wildlife>(ids[0]).expect("wolf");
            let deer = app.world().get::<Wildlife>(ids[1]).expect("deer");
            let position = app
                .world()
                .get::<Transform>(ids[0])
                .expect("wolf position")
                .translation
                .xz();
            assert!(
                dry_ground(&terrain, position),
                "wolf left safe terrain at {position:?}"
            );
            chased |=
                matches!(wolf.hunt, Hunt::Chase { prey, .. } if prey == ids[1]) && wolf.run > 0.6;
            fled |= deer.run > 0.5;
            lunged |= wolf.lunge > 0.8;
            recovered |= lunged && matches!(wolf.hunt, Hunt::Recover { .. }) && wolf.lunge == 0.0;
            encounter_sounds.extend(
                app.world_mut()
                    .resource_mut::<Messages<CreatureSound>>()
                    .drain()
                    .filter(|sound| matches!(sound.cue, Cue::Alarm | Cue::Growl | Cue::Strike))
                    .map(|sound| (sound.kind, sound.cue)),
            );
            if recovered {
                break;
            }
        }
        assert!(
            chased && fled && lunged && recovered,
            "{chased} {fled} {lunged} {recovered}"
        );
        assert_eq!(
            encounter_sounds,
            [
                (Kind::Frostwolf, Cue::Growl),
                (Kind::Hexadeer, Cue::Alarm),
                (Kind::Frostwolf, Cue::Strike)
            ]
        );
    }

    /// A hit on an anomaly of `radius` and `reach` centred at `center`, seen from `point`.
    fn hit(center: Vec3, radius: f32, reach: f32, point: Vec3) -> FieldHit {
        let (offset, height) = footprint_offset(center, None, point);
        FieldHit {
            entity: Entity::PLACEHOLDER,
            index: 0,
            kind: AnomalyKind::MosquitoBald,
            offset,
            edge: footprint_edge(radius, reach, offset, height),
            across: offset.length() - radius,
        }
    }

    #[test]
    // At the column's middle, on its edge and at the margin: pushed out to
    // the margin across the ground, sideways when dead centre; untouched on
    // the margin or above the reach and the margin.
    fn a_bird_is_pushed_out_of_a_column_to_its_margin() {
        let bald = Vec3::new(10.0, 2.0, -5.0);
        let clear = |point: Vec3| {
            let hits = [hit(bald, 4.5, 25.0, point)];
            steer_clear(
                point,
                hits.into_iter().filter(|h| h.edge < BIRD_MARGIN),
                Vec2::X,
            )
        };
        let middle = bald + Vec3::Y * 10.0;
        let pushed = clear(middle);
        assert!((pushed.distance(bald.xz()) - (4.5 + BIRD_MARGIN)).abs() < 1e-4);
        assert!(
            (pushed - bald.xz()).normalize().dot(Vec2::Y).abs() > 0.99,
            "dead centre goes sideways to the heading: {pushed}"
        );
        let on_edge = bald + Vec3::new(4.5, 10.0, 0.0);
        assert!((clear(on_edge) - (bald.xz() + Vec2::X * 7.5)).length() < 1e-4);
        let on_margin = bald + Vec3::new(4.5 + BIRD_MARGIN, 10.0, 0.0);
        assert_eq!(clear(on_margin), on_margin.xz());
        let over = bald + Vec3::new(1.0, 25.0 + BIRD_MARGIN + 0.5, 0.0);
        assert_eq!(clear(over), over.xz());
    }

    /// One bird on a 30 m circle round `center`, `clearance` above its
    /// highest ground, with a bald laid on the circle.
    fn flock_over_bald(clearance: f32) -> (App, Entity, Vec3) {
        let terrain = Terrain::new();
        let route = Route {
            center: Vec2::new(-400.0, 300.0),
            radius: Vec2::splat(30.0),
            phase: 0.0,
            speed: 0.2,
        };
        let top = route
            .circuit()
            .map(|at| terrain.mesh_height_at(at))
            .fold(f32::NEG_INFINITY, f32::max);
        let flight = Flight {
            cruise: top + clearance,
            lands: false,
        };
        let on_route = route.sample(1.0 / 0.2).0;
        let bald = on_route.extend(terrain.mesh_height_at(on_route)).xzy();
        let bird = Wildlife::new(Kind::Raven, route, Some(flight));
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain.clone())
            .insert_resource(crate::world::WorldClock::default())
            .add_message::<CreatureSound>()
            .add_systems(Update, move_wildlife);
        app.world_mut().spawn((
            Anomaly::new(AnomalyKind::MosquitoBald, 0),
            Cycle::default(),
            GlobalTransform::from_translation(bald),
        ));
        let id = app
            .world_mut()
            .spawn((bird.initial_pose(&terrain), bird))
            .id();
        (app, id, bald)
    }

    /// The bird's nearest pass to the bald across the ground over one circuit.
    fn nearest_pass(app: &mut App, id: Entity, bald: Vec3) -> f32 {
        let mut nearest = f32::INFINITY;
        for _ in 0..((TAU / 0.2) / 0.05) as usize {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            app.update();
            let at = app.world().get::<Transform>(id).expect("bird").translation;
            nearest = nearest.min(at.xz().distance(bald.xz()));
        }
        nearest
    }

    #[test]
    fn a_low_flock_bends_round_a_bald_column_and_a_high_one_flies_over() {
        let (mut low, id, bald) = flock_over_bald(12.0);
        let pass = nearest_pass(&mut low, id, bald);
        assert!(pass > 4.5 + BIRD_MARGIN - 0.05, "flew through at {pass} m");
        let (mut high, id, bald) = flock_over_bald(60.0);
        let pass = nearest_pass(&mut high, id, bald);
        assert!(pass < 1.0, "a flock above the reach was bent ({pass} m)");
    }

    #[test]
    // The landing raven by the hangar keeps to the air, silent, over a
    // grinder's hush, and calls and lands as before away from it.
    fn a_raven_neither_lands_nor_calls_where_the_birds_are_hushed() {
        let terrain = Terrain::new();
        let (kind, route, flight) = flight_routes(&terrain)[0];
        assert!(flight.lands);
        let run = |grinder: bool| {
            let mut app = App::new();
            app.insert_resource(Time::<()>::default())
                .insert_resource(terrain.clone())
                .add_message::<CreatureSound>()
                .add_systems(Update, move_wildlife);
            if grinder {
                let at = route
                    .center
                    .extend(terrain.mesh_height_at(route.center))
                    .xzy();
                app.world_mut().spawn((
                    Anomaly::new(AnomalyKind::MeatGrinder, 0),
                    Cycle::default(),
                    GlobalTransform::from_translation(at),
                ));
            }
            let bird = Wildlife::new(kind, route, Some(flight));
            let id = app
                .world_mut()
                .spawn((bird.initial_pose(&terrain), bird))
                .id();
            let (mut lowest, mut calls) = (f32::INFINITY, 0);
            for _ in 0..720 {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(Duration::from_millis(50));
                app.update();
                lowest = lowest.min(app.world().get::<Wildlife>(id).expect("raven").air);
                calls += app
                    .world_mut()
                    .resource_mut::<Messages<CreatureSound>>()
                    .drain()
                    .filter(|sound| sound.cue == Cue::Call)
                    .count();
            }
            (lowest, calls)
        };
        assert_eq!(run(true), (1.0, 0));
        let (lowest, calls) = run(false);
        assert!(lowest == 0.0 && calls >= 2, "{lowest} {calls}");
    }

    #[test]
    fn raven_descends_puts_feet_on_ground_and_takes_off_again() {
        let terrain = Terrain::new();
        let (kind, route, flight) = flight_routes(&terrain)[0];
        assert!(flight.lands);
        let bird = Wildlife::new(kind, route, Some(flight));
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain.clone())
            .add_message::<CreatureSound>()
            .add_systems(Update, move_wildlife);
        let id = app
            .world_mut()
            .spawn((bird.initial_pose(&terrain), bird))
            .id();
        let mut before = app.world().get::<Transform>(id).unwrap().translation.xz();
        let mut on_ground = 0.0;
        let (mut steps, mut calls, mut landings, mut takeoffs) = (0, 0, 0, 0);
        for _ in 0..720 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            app.update();
            let bird = app.world().get::<Wildlife>(id).unwrap();
            let air = bird.air;
            let transform = app.world().get::<Transform>(id).unwrap();
            let at = transform.translation.xz();
            let dy = transform.translation.y - terrain.mesh_height_at(at);
            if (22.1..30.9).contains(&bird.age) {
                assert!(dy < 0.014 && bird.air == 0.0 && bird.pace > 0.7);
                on_ground += before.distance(at);
            }
            for sound in app
                .world_mut()
                .resource_mut::<Messages<CreatureSound>>()
                .drain()
            {
                match sound.cue {
                    Cue::Step(_) => {
                        assert!(air <= 0.025 && before.distance(at) > 0.001);
                        steps += 1;
                    }
                    Cue::Call => calls += 1,
                    Cue::Land => landings += 1,
                    Cue::Wings => takeoffs += 1,
                    other => panic!("unexpected raven cue {other:?}"),
                }
            }
            before = at;
        }
        let bird = app.world().get::<Wildlife>(id).unwrap();
        let transform = app.world().get::<Transform>(id).unwrap();
        assert!(on_ground > 3.0 && bird.air > 0.99);
        assert!(steps > 4 && calls >= 2);
        assert_eq!((landings, takeoffs), (1, 1));
        assert!(
            (transform.rotation * Vec3::Z)
                .xz()
                .dot(route.sample(bird.route_time).1.normalize())
                > 0.95
        );
        assert!(
            transform.translation.y - terrain.mesh_height_at(transform.translation.xz()) > 10.0
        );
    }
}
