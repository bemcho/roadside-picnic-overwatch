use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use crate::player::{Cause, Died, Player, Who, vehicle::Driving};
use crate::world::{
    Body, Collider,
    cordon::{PERIMETER_GATE, PERIMETER_X, in_zone, inside_yard, near_wall_or_checkpoint},
    push_out,
    terrain::{QUARRY_CENTER, lattice_hash},
};

use super::downed::Downed;
use super::movement::{Wildlife, smooth};
use super::sound::MotionSound;
use super::wary::{BOLT, FRIGHT, Fence, MuttSenses, Wariness, deeper, whine_gap};
use super::{BASE, CreatureSound, Cue, HALF_SIZE, Kind, Route, SiteFauna, Terrain, site_fauna};

pub(super) const VIEW_DISTANCE: f32 = 125.0;
/// Solitary mutants farther than this from the stalker stand still, and safe.
/// A pack stays active while any standing member is within this distance.
pub(super) const ROAM: f32 = VIEW_DISTANCE + 57.0;
const SANCTUARY: f32 = 40.0;
const LEASH: f32 = 37.0;
const WINDUP: f32 = 0.52;
const LUNGE: f32 = 0.38;
const IMPACT: f32 = WINDUP + LUNGE * 0.58;
const SPECIES: [Kind; 4] = [Kind::Bovine, Kind::Chimera, Kind::Fleshdeer, Kind::Mutt];

/// One activity gate and patrol clock for the dogs sharing a circuit.
#[derive(Component)]
pub(in crate::world) struct PackPatrol {
    period: f32,
    time: f32,
    active: bool,
}

impl PackPatrol {
    pub(super) fn new(route: Route) -> Self {
        Self {
            period: TAU / route.speed,
            time: 0.0,
            active: false,
        }
    }

    fn advance(&mut self, active: bool, dt: f32) {
        self.active = active;
        if self.active {
            self.time = (self.time + dt).rem_euclid(self.period);
        }
    }

    pub(super) fn active(&self) -> bool {
        self.active
    }

    pub(super) fn time(&self) -> f32 {
        self.time
    }
}

#[derive(Component, Clone, Copy)]
pub(in crate::world) struct PackMember(pub Entity);

/// A creature's fixed place in the mutant, ground or herd route list:
/// how the remains log (`fallen`) names it across saves.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::world) struct MutantSlot(pub u16);

pub(super) fn is_mutant(kind: Kind) -> bool {
    SPECIES.contains(&kind)
}

#[derive(Clone, Copy)]
enum Temperament {
    Neutral,
    Curious,
    Aggressive {
        notice: f32,
        reach: f32,
        sprint: f32,
    },
}

#[derive(Clone, Copy, Default)]
enum Activity {
    #[default]
    Patrol,
    Inspect(f32),
    Chase(f32),
    Attack {
        elapsed: f32,
        aim: Vec2,
    },
    Recover(f32),
    /// A Mutt bolting, `left` seconds more, from an anomaly gone off `from`.
    Flee {
        left: f32,
        from: Vec2,
    },
}

/// A mutant the playtest aid placed (`placed.rs`): `move_mutants` leaves it
/// be, and it walks to `lure` or stands still where there is none.
#[derive(Component)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(in crate::world) struct Placed(pub(super) Option<Vec2>);

#[derive(Component)]
pub(in crate::world) struct Mutant {
    home: Route,
    patrol: f32,
    activity: Activity,
    temperament: Temperament,
    walk: f32,
    body: Body,
    /// Seconds to a Mutt's next whine by an anomaly, and how many it gave.
    whine: f32,
    whines: u32,
}

impl Mutant {
    pub(super) fn new(kind: Kind, home: Route) -> Self {
        let (temperament, walk, radius) = match kind {
            Kind::Bovine => (Temperament::Neutral, 0.85, 0.59),
            Kind::Fleshdeer => (Temperament::Curious, 1.15, 0.41),
            Kind::Mutt => (
                Temperament::Aggressive {
                    notice: 22.0,
                    reach: 1.76,
                    sprint: 5.3,
                },
                1.25,
                0.36,
            ),
            Kind::Chimera => (
                Temperament::Aggressive {
                    notice: 27.0,
                    reach: 2.45,
                    sprint: 6.1,
                },
                1.1,
                0.53,
            ),
            _ => unreachable!("only mutant species have temperaments"),
        };
        Self {
            home,
            patrol: 0.0,
            activity: Activity::Patrol,
            temperament,
            walk,
            body: Body {
                radius,
                height: 1.0,
            },
            whine: 0.0,
            whines: 0,
        }
    }

    /// A fresh mutant of `kind` patrolling the same home.
    pub(super) fn reborn(&self, kind: Kind) -> Self {
        Self::new(kind, self.home)
    }

    /// A Mutt bolts from the first of `blasts` within `FRIGHT` meters, unless
    /// it is already bolting; true when it starts to.
    fn startle(&mut self, from: Vec2, blasts: &[Vec2]) -> bool {
        if matches!(self.activity, Activity::Flee { .. }) {
            return false;
        }
        let Some(&blast) = blasts
            .iter()
            .find(|blast| blast.distance_squared(from) < FRIGHT * FRIGHT)
        else {
            return false;
        };
        self.activity = Activity::Flee {
            left: BOLT,
            from: blast,
        };
        true
    }

    /// Whether a chase draws it on whatever lies ahead.
    fn lured(&self) -> bool {
        matches!(self.activity, Activity::Chase(_) | Activity::Attack { .. })
    }

    /// By an anomaly it walks, except to strike or bolt.
    fn walk_warily(&self, intent: &mut Intent, dt: f32) {
        if !matches!(
            self.activity,
            Activity::Attack { .. } | Activity::Flee { .. }
        ) {
            intent.travel = intent.travel.clamp_length_max(self.walk * dt);
        }
    }

    /// Whether a Mutt whines this frame: at once on sensing an anomaly, then
    /// every 2 to 4 s while it does.
    fn whine(&mut self, whining: bool, dt: f32) -> bool {
        if !whining {
            self.whine = 0.0;
            return false;
        }
        self.whine -= dt;
        if self.whine > 0.0 {
            return false;
        }
        self.whine = whine_gap(self.home.center, self.whines);
        self.whines += 1;
        true
    }

    fn flee(&mut self, from: Vec2, forward: Vec2, blast: Vec2, left: f32, dt: f32) -> Intent {
        self.activity = if left > dt {
            Activity::Flee {
                left: left - dt,
                from: blast,
            }
        } else {
            Activity::Recover(6.0)
        };
        let sprint = match self.temperament {
            Temperament::Aggressive { sprint, .. } => sprint,
            _ => self.walk * 2.0,
        };
        let away = (from - blast).try_normalize().unwrap_or(-forward);
        Intent::toward(away * sprint, sprint * dt)
    }

    fn decide(
        &mut self,
        from: Vec2,
        forward: Vec2,
        target: Option<Vec2>,
        dt: f32,
        pack_time: Option<f32>,
    ) -> Intent {
        if let Activity::Flee { left, from: blast } = self.activity {
            return self.flee(from, forward, blast, left, dt);
        }
        let home_distance = from.distance(self.home.center);
        let toward = target.map(|at| at - from);
        let distance = toward.map_or(f32::INFINITY, |delta| delta.length());
        if matches!(self.activity, Activity::Patrol) && home_distance < LEASH - 5.0 {
            match self.temperament {
                Temperament::Neutral if distance < 5.0 => {
                    let away = -toward
                        .unwrap_or_default()
                        .try_normalize()
                        .unwrap_or(forward);
                    return Intent::toward(away * 5.0, 1.65 * dt);
                }
                Temperament::Curious if distance < 18.0 => self.activity = Activity::Inspect(7.5),
                Temperament::Aggressive { notice, .. } if distance < notice => {
                    self.activity = Activity::Chase(8.0);
                }
                _ => {}
            }
        }

        if let Some(toward) = toward.filter(|_| home_distance < LEASH) {
            let heading = toward.normalize_or_zero();
            match (self.activity, self.temperament) {
                (Activity::Inspect(left), Temperament::Curious)
                    if left > 0.0 && distance < 22.0 =>
                {
                    self.activity = Activity::Inspect(left - dt);
                    return Intent {
                        travel: heading * (distance - 4.2).clamp(0.0, 1.55 * dt),
                        facing: heading,
                        inspect: true,
                        ..default()
                    };
                }
                (
                    Activity::Chase(left),
                    Temperament::Aggressive {
                        notice,
                        reach,
                        sprint,
                    },
                ) if left > 0.0 && distance < notice + 8.0 => {
                    self.activity = if distance <= reach + 0.1 && forward.dot(heading) > 0.75 {
                        Activity::Attack {
                            elapsed: 0.0,
                            aim: heading,
                        }
                    } else {
                        Activity::Chase(left - dt)
                    };
                    return Intent {
                        travel: heading * (distance - reach).clamp(0.0, sprint * dt),
                        facing: heading,
                        ..default()
                    };
                }
                (Activity::Attack { elapsed, aim }, Temperament::Aggressive { reach, .. }) => {
                    return self.attack(elapsed, aim, toward, reach, dt);
                }
                _ => {}
            }
        }

        self.patrol_or_return(from, home_distance, dt, pack_time)
    }

    fn attack(&mut self, elapsed: f32, aim: Vec2, toward: Vec2, reach: f32, dt: f32) -> Intent {
        let time = elapsed + dt;
        if time >= WINDUP + LUNGE {
            self.activity = Activity::Recover(6.0);
            return Intent::toward(-aim, self.walk * dt);
        }
        // Track the player while bracing, then commit to one direction so the strike can be dodged.
        let aim = if elapsed < WINDUP && toward != Vec2::ZERO {
            toward.normalize()
        } else {
            aim
        };
        self.activity = Activity::Attack { elapsed: time, aim };
        let progress = ((time - WINDUP) / LUNGE).max(0.0);
        let thrust = (progress * PI).sin();
        let travel = if time >= WINDUP {
            aim * (thrust * 5.2 * dt).min((toward.dot(aim) - reach * 0.52).max(0.0))
        } else {
            Vec2::ZERO
        };
        Intent {
            travel,
            facing: aim,
            lunge: if time < WINDUP {
                -smooth(time / WINDUP)
            } else {
                thrust - (1.0 - smooth(progress / 0.26))
            },
            impact: (elapsed < IMPACT && time >= IMPACT).then_some((aim, reach)),
            ..default()
        }
    }

    fn patrol_or_return(
        &mut self,
        from: Vec2,
        home_distance: f32,
        dt: f32,
        pack_time: Option<f32>,
    ) -> Intent {
        self.activity = match self.activity {
            Activity::Patrol if home_distance < LEASH - 1.0 => Activity::Patrol,
            Activity::Recover(left) if left > 0.0 || home_distance > 13.0 => {
                Activity::Recover(left - dt)
            }
            Activity::Recover(_) => Activity::Patrol,
            Activity::Inspect(_) => Activity::Recover(12.0),
            _ => Activity::Recover(6.0),
        };
        if matches!(self.activity, Activity::Recover(_)) && home_distance > 13.0 {
            return Intent::toward(self.home.center - from, self.walk * 1.4 * dt);
        }
        self.patrol = pack_time.unwrap_or(self.patrol + dt);
        let (goal, tangent) = self.home.sample(self.patrol);
        let mut intent = Intent::toward(goal - from, self.walk * dt);
        if intent.travel.length_squared() < (self.walk * dt * 0.3).powi(2) {
            intent.facing = tangent.normalize_or_zero();
        }
        intent
    }
}

#[derive(Default)]
struct Intent {
    travel: Vec2,
    facing: Vec2,
    lunge: f32,
    inspect: bool,
    impact: Option<(Vec2, f32)>,
}

impl Intent {
    fn toward(delta: Vec2, budget: f32) -> Self {
        Self {
            travel: delta.clamp_length_max(budget),
            facing: delta.normalize_or_zero(),
            ..default()
        }
    }
}

fn outside_base(at: Vec2) -> bool {
    at.distance_squared(Vec2::from(BASE)) > SANCTUARY * SANCTUARY
}

pub(super) fn traversable(terrain: &Terrain, at: Vec2) -> bool {
    outside_base(at)
        && !near_wall_or_checkpoint(at, 1.0)
        && at.abs().max_element() < HALF_SIZE - 4.0
        && terrain.water_depth_at(at.x, at.y) < 0.08
        && terrain.normal_at(at.x, at.y).y > 0.88
}

fn step(
    terrain: &Terrain,
    from: Vec2,
    home: Vec2,
    intent: &Intent,
    body: Body,
    (obstacles, fences): (&[(&Collider, &GlobalTransform)], &[Fence]),
) -> Vec2 {
    let turns: &[f32] = if intent.lunge != 0.0 || intent.travel == Vec2::ZERO {
        &[0.0]
    } else {
        &[0.0, 0.58, -0.58, 1.14, -1.14]
    };
    if !obstacles.is_empty() {
        let clear = push_out(
            from,
            terrain.mesh_height_at(from),
            body,
            obstacles.iter().copied(),
        );
        if clear != from
            && clear.distance_squared(from) < 1.5_f32.powi(2)
            && clear.distance_squared(home) <= (LEASH + 2.0).powi(2)
            && traversable(terrain, clear)
            && !deeper(fences, clear - from)
        {
            return clear;
        }
    }
    let reach = intent.travel.length();
    for &turn in turns {
        let delta = Vec2::from_angle(turn).rotate(intent.travel);
        let point = from + delta;
        if point.distance_squared(home) > (LEASH + 2.0).powi(2)
            || !traversable(terrain, point)
            || deeper(fences, delta)
        {
            continue;
        }
        if obstacles.is_empty() {
            return point;
        }
        let at = push_out(
            point,
            terrain.mesh_height_at(point),
            body,
            obstacles.iter().copied(),
        );
        if at.distance_squared(home) <= (LEASH + 2.0).powi(2)
            && !deeper(fences, at - from)
            && (at == point
                || (at.distance_squared(from) <= (reach + 0.04).powi(2)
                    && (at - from).dot(delta) > reach * reach * 0.16
                    && traversable(terrain, at)))
        {
            return at;
        }
    }
    from
}

fn lands_hit(
    terrain: &Terrain,
    at: Vec3,
    player: Vec3,
    aim: Vec2,
    reach: f32,
    obstacles: &[(&Collider, &GlobalTransform)],
) -> bool {
    let delta = player.xz() - at.xz();
    if delta.length_squared() > reach * reach
        || delta.normalize_or_zero().dot(aim) < 0.80
        || !(-0.9..0.58).contains(&(player.y - at.y))
    {
        return false;
    }
    [0.25, 0.50, 0.75].into_iter().all(|t| {
        let point = at.xz() + t * delta;
        let body = Body {
            radius: 0.14,
            height: 1.0,
        };
        push_out(
            point,
            terrain.mesh_height_at(point),
            body,
            obstacles.iter().copied(),
        ) == point
    })
}

/// The mutants still on their feet.
type Mutants<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Mutant,
        &'static mut Wildlife,
        &'static mut Transform,
        Option<&'static PackMember>,
    ),
    (Without<Player>, Without<Downed>, Without<Placed>),
>;

type Surroundings<'w, 's> = (
    Query<'w, 's, (&'static Collider, &'static GlobalTransform)>,
    Query<'w, 's, (Entity, &'static mut PackPatrol)>,
);

pub(in crate::world) fn move_mutants(
    time: Res<Time>,
    terrain: Res<Terrain>,
    player: Query<(&Transform, Option<&Driving>), With<Player>>,
    mut mutants: Mutants,
    (colliders, mut packs): Surroundings,
    (mut deaths, mut sounds): (MessageWriter<Died>, MessageWriter<CreatureSound>),
    mut wary: MuttSenses,
) {
    let blasts = wary.blasts();
    let dt = time.delta_secs().min(0.050);
    let Ok((player, driving)) = player.single() else {
        return;
    };
    for (entity, mut pack) in &mut packs {
        let active = mutants.iter().any(|(_, _, pose, member)| {
            member.is_some_and(|member| member.0 == entity)
                && pose
                    .translation
                    .xz()
                    .distance_squared(player.translation.xz())
                    <= ROAM * ROAM
        });
        pack.advance(active, dt);
    }
    if dt <= 0.0 {
        return;
    }
    let target = (driving.is_none() && outside_base(player.translation.xz()))
        .then_some(player.translation.xz());
    let mut caught = false;
    for (mut mutant, mut animation, mut pose, member) in &mut mutants {
        let from = pose.translation.xz();
        let pack_time = if let Some(member) = member {
            let Ok((_, pack)) = packs.get(member.0) else {
                continue;
            };
            if !pack.active {
                continue;
            }
            Some(pack.time)
        } else {
            if from.distance_squared(player.translation.xz()) > ROAM * ROAM {
                continue;
            }
            None
        };
        // Aggressive mutants leave the stalker be in the yard and in Harmont.
        let target = target.filter(|&at| {
            !(inside_yard(at) || !in_zone(at))
                || !matches!(mutant.temperament, Temperament::Aggressive { .. })
        });
        let before = MotionSound::before(pose.translation, &animation);
        let mutt = animation.kind == Kind::Mutt;
        let sensed = if animation.senses_anomalies {
            wary.sense(pose.translation)
        } else {
            Wariness::default()
        };
        let bolted = mutt && mutant.startle(from, &blasts);
        let prior = mutant.activity;
        let mut intent = mutant.decide(from, (pose.rotation * Vec3::Z).xz(), target, dt, pack_time);
        if sensed.whining {
            mutant.walk_warily(&mut intent, dt);
        }
        let fences = if mutant.lured() {
            &[][..]
        } else {
            &sensed.fences[..]
        };
        let obstacles: Vec<_> = colliders
            .iter()
            .filter(|(_, pose)| pose.translation().xz().distance_squared(from) < 18.0_f32.powi(2))
            .collect();
        let at = step(
            &terrain,
            from,
            mutant.home.center,
            &intent,
            mutant.body,
            (&obstacles, fences),
        );
        let facing = if intent.lunge == 0.0 && !intent.inspect && (at - from).length() > dt * 0.4 {
            at - from
        } else {
            intent.facing
        };
        animation.age += dt;
        animation.lunge = intent.lunge;
        animation.apply_travel(&mut pose, &terrain, at, facing, dt);
        let voice = pose.translation + Vec3::Y * animation.kind.model().1 * 0.36;
        if bolted {
            sounds.write(CreatureSound::new(animation.kind, Cue::Yelp, voice));
        }
        if mutant.whine(sensed.whining, dt) {
            let cue = if mutt { Cue::Whine } else { Cue::Snort };
            sounds.write(CreatureSound::new(animation.kind, cue, voice));
        }
        match (prior, mutant.activity) {
            (Activity::Patrol, Activity::Chase(_)) => {
                sounds.write(CreatureSound::new(animation.kind, Cue::Growl, voice));
            }
            (Activity::Patrol, Activity::Inspect(_)) => {
                sounds.write(CreatureSound::new(animation.kind, Cue::Call, voice));
            }
            (Activity::Attack { elapsed: start, .. }, Activity::Attack { elapsed: end, .. })
                if start < WINDUP && end >= WINDUP =>
            {
                sounds.write(CreatureSound::new(animation.kind, Cue::Strike, voice));
            }
            _ => {}
        }
        // An uneasy Mutt whines instead of calling.
        before.emit(
            pose.translation,
            &animation,
            sensed.whining || !matches!(mutant.activity, Activity::Patrol | Activity::Recover(_)),
            &mut sounds,
        );
        let gaze = if intent.inspect {
            let relative =
                pose.rotation.inverse() * Vec3::new(intent.facing.x, 0.0, intent.facing.y);
            relative.x.atan2(relative.z).clamp(-0.55, 0.55)
        } else {
            0.0
        };
        let blend = 1.0 - (-5.0 * dt).exp();
        animation.look += (gaze - animation.look) * blend;
        let balk = !mutt && sensed.whining && !mutant.lured() && at.distance(from) < dt * 0.4;
        animation.attention +=
            (if intent.inspect || balk { 1.0 } else { 0.0 } - animation.attention) * blend;
        if let Some((aim, reach)) = intent.impact
            && lands_hit(
                &terrain,
                pose.translation,
                player.translation,
                aim,
                reach,
                &obstacles,
            )
        {
            if !caught {
                sounds.write(CreatureSound::new(
                    animation.kind,
                    Cue::Impact,
                    player.translation + Vec3::Y * 0.65,
                ));
            }
            caught = true;
        }
    }
    if caught {
        deaths.write(Died {
            who: Who::Stalker,
            cause: Cause::Mutant,
            at: player.translation,
        });
    }
}

pub(super) fn routes(terrain: &Terrain) -> Vec<(Kind, Route)> {
    // Just across the Perimeter from the hangar, and in the quarry.
    let gate = PERIMETER_GATE;
    let quarry = Vec2::from(QUARRY_CENTER);
    let mut routes = [
        (Kind::Bovine, gate + Vec2::new(-181.0, 84.5), 16.0),
        (Kind::Fleshdeer, gate + Vec2::new(-181.0, -84.5), 22.0),
        (Kind::Mutt, gate + Vec2::new(-52.0, -193.0), 24.0),
        (Kind::Chimera, gate + Vec2::new(-52.0, 193.0), 28.0),
        (Kind::Chimera, quarry + Vec2::new(39.0, 26.0), 28.0),
    ]
    .into_iter()
    .enumerate()
    .filter_map(|(i, (kind, site, spread))| {
        pick_route(terrain, kind, site, spread, i as i32, &[]).map(|route| (kind, route))
    })
    .collect::<Vec<_>>();
    for (index, site) in crate::world::sites::LANDMARKS.iter().enumerate() {
        if site_fauna(index) != SiteFauna::Mutant {
            continue;
        }
        let kind = SPECIES[(index / 3) % SPECIES.len()];
        if let Some(route) = pick_route(
            terrain,
            kind,
            site.center,
            90.0,
            900 + index as i32,
            &routes,
        ) {
            routes.push((kind, route));
        }
    }
    // A loose grid over the rest of the Zone.
    for z in -4_i32..=4 {
        for x in 0_i32..4 {
            let kind = SPECIES[(x + 2 * z).rem_euclid(4) as usize];
            let site = Vec2::new(PERIMETER_X - 190.0 - x as f32 * 380.0, z as f32 * 380.0);
            if let Some(route) = pick_route(terrain, kind, site, 154.0, 25 + x + 7 * z, &routes) {
                routes.push((kind, route));
            }
        }
    }
    routes
}

/// Reassigns two existing Mutts to the validated circuit near (0, -240),
/// retaining site coverage and a Mutt near the Perimeter.
pub(super) fn spawn_routes(terrain: &Terrain) -> (Vec<(Kind, Route)>, Option<Route>) {
    let mut patrols = routes(terrain);
    let Some(anchor) = patrols
        .iter()
        .filter(|(kind, _)| *kind == Kind::Mutt)
        .min_by(|a, b| {
            a.1.center
                .distance_squared(Vec2::new(0.0, -240.0))
                .total_cmp(&b.1.center.distance_squared(Vec2::new(0.0, -240.0)))
        })
        .map(|(_, route)| *route)
    else {
        return (patrols, None);
    };
    let mut joined = 0;
    for offset in [TAU / 3.0, 2.0 * TAU / 3.0] {
        let donor = patrols
            .iter()
            .enumerate()
            .filter(|(index, (kind, route))| {
                *kind == Kind::Mutt
                    && route.center != anchor.center
                    && keeps_coverage(&patrols, *index)
            })
            .min_by(|a, b| {
                a.1.1
                    .center
                    .distance_squared(anchor.center)
                    .total_cmp(&b.1.1.center.distance_squared(anchor.center))
            })
            .map(|(index, _)| index);
        let Some(donor) = donor else {
            break;
        };
        patrols[donor].1 = Route {
            phase: (anchor.phase + offset).rem_euclid(TAU),
            ..anchor
        };
        joined += 1;
    }
    (patrols, (joined > 0).then_some(anchor))
}

fn keeps_coverage(patrols: &[(Kind, Route)], excluding: usize) -> bool {
    let route = patrols[excluding].1;
    let gate = route.center.distance(PERIMETER_GATE) >= 240.0
        || patrols.iter().enumerate().any(|(i, (kind, other))| {
            i != excluding && *kind == Kind::Mutt && other.center.distance(PERIMETER_GATE) < 240.0
        });
    gate && crate::world::sites::LANDMARKS
        .iter()
        .enumerate()
        .filter(|(index, site)| {
            site_fauna(*index) == SiteFauna::Mutant && route.center.distance(site.center) < 140.0
        })
        .all(|(_, site)| {
            patrols
                .iter()
                .enumerate()
                .any(|(i, (_, other))| i != excluding && other.center.distance(site.center) < 140.0)
        })
}

fn pick_route(
    terrain: &Terrain,
    kind: Kind,
    site: Vec2,
    spread: f32,
    seed: i32,
    placed: &[(Kind, Route)],
) -> Option<Route> {
    let mut candidates: Vec<_> = (0..24)
        .filter_map(|i| {
            let noise = |channel| lattice_hash(seed, i, 127_u32 + channel);
            let at = site + Vec2::new(noise(0) - 0.5, noise(1) - 0.5) * (2.0 * spread);
            // Mutants keep to the Zone, off the Perimeter wall.
            if !in_zone(at)
                || (at.x - PERIMETER_X).abs() < 40.0
                || !traversable(terrain, at)
                || crate::world::sites::clear_footprint(at, 8.0)
                || placed
                    .iter()
                    .any(|(_, route)| route.center.distance_squared(at) < 142.0_f32.powi(2))
            {
                return None;
            }
            let wood = terrain.woodland_at(at.x, at.y);
            let habitat = match kind {
                Kind::Bovine => 1.0 - wood,
                Kind::Fleshdeer => 1.0 - (wood - 0.68).abs(),
                Kind::Mutt => 1.0 - (wood - 0.45).abs(),
                _ => wood,
            };
            let route = Route {
                center: at,
                radius: Vec2::new(9.0, 6.5),
                phase: noise(2) * TAU,
                speed: 0.091 + noise(3) * 0.02,
            };
            Some((habitat + 0.27 * noise(4), route))
        })
        .collect();
    candidates.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    candidates
        .into_iter()
        .map(|(_, route)| route)
        .find(|route| {
            route.circuit().all(|at| {
                traversable(terrain, at)
                    && terrain.road_mask(at.x, at.y) < 0.36
                    && !crate::world::sites::clear_footprint(at, 5.0)
            })
        })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::asset::AssetPlugin;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::gltf::GltfMaterial;
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::assets;
    use crate::world::Pillar;

    fn spawned_wildlife(terrain: &Terrain) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<GltfMaterial>()
            .init_asset::<StandardMaterial>()
            .init_asset::<SkinnedMeshInverseBindposes>()
            .insert_resource(terrain.clone())
            .insert_resource(super::super::feral_dog::DogLook {
                scene: Handle::default(),
                graph: Handle::default(),
                walk: AnimationNodeIndex::new(1),
            });
        let server = app.world().resource::<AssetServer>().clone();
        let mut handles = Vec::new();
        for kind in Kind::ALL {
            if kind == Kind::Mutt {
                continue;
            }
            let (mesh, paint) = assets::load_single_primitive(&server, kind.model().0);
            app.world_mut()
                .resource_mut::<Assets<Mesh>>()
                .insert(mesh.id(), Mesh::from(Cuboid::default()))
                .unwrap();
            app.world_mut()
                .resource_mut::<Assets<GltfMaterial>>()
                .insert(paint.id(), GltfMaterial::default())
                .unwrap();
            handles.extend([mesh.untyped(), paint.untyped()]);
        }
        app.world_mut()
            .run_system_once(super::super::spawn_wildlife)
            .expect("wildlife spawns");
        app
    }

    #[test]
    fn existing_mutts_spawn_as_a_spaced_pack_without_losing_other_routes() {
        let terrain = Terrain::new();
        let generated = routes(&terrain);
        let anchor = generated
            .iter()
            .filter(|(kind, _)| *kind == Kind::Mutt)
            .min_by(|a, b| {
                a.1.center
                    .distance_squared(Vec2::new(0.0, -240.0))
                    .total_cmp(&b.1.center.distance_squared(Vec2::new(0.0, -240.0)))
            })
            .unwrap()
            .1;
        assert!(anchor.center.distance(Vec2::new(5.83, -243.45)) < 0.1);
        let mut app = spawned_wildlife(&terrain);
        let world = app.world_mut();
        let mut descriptions = world.query::<(&Wildlife, &crate::world::Describe)>();
        for (motion, describe) in descriptions.iter(world) {
            if motion.kind != Kind::Mutt {
                let size = motion.kind.model().1;
                assert_eq!(
                    (describe.radius, describe.height),
                    (size * 0.45, size * 0.6),
                    "the target of {:?} changed",
                    motion.kind
                );
            }
        }
        let mut query = world.query::<(&Wildlife, &Mutant, &Transform)>();
        let spawned: Vec<_> = query
            .iter(world)
            .map(|(motion, mutant, pose)| (motion.kind, mutant.home, *pose))
            .collect();
        assert_eq!(spawned.len(), generated.len());
        for kind in SPECIES {
            assert_eq!(
                spawned.iter().filter(|(k, _, _)| *k == kind).count(),
                generated.iter().filter(|(k, _)| *k == kind).count(),
                "{kind:?} population changed"
            );
        }
        assert_eq!(
            spawned
                .iter()
                .filter(|(kind, _, _)| *kind == Kind::Mutt)
                .count(),
            12
        );
        assert!(spawned.iter().any(|(kind, home, _)| {
            *kind == Kind::Mutt && home.center.distance(PERIMETER_GATE) < 240.0
        }));
        for (kind, route) in generated.iter().filter(|(kind, _)| *kind != Kind::Mutt) {
            assert!(spawned.iter().any(|(actual, home, _)| {
                actual == kind
                    && home.center == route.center
                    && home.radius == route.radius
                    && home.phase == route.phase
                    && home.speed == route.speed
            }));
        }
        let pack: Vec<_> = spawned
            .iter()
            .filter(|(kind, home, _)| *kind == Kind::Mutt && home.center == anchor.center)
            .collect();
        assert_eq!(pack.len(), 3, "the existing circuit needs three Mutts");
        assert!(pack.iter().any(|(_, home, _)| home.phase == anchor.phase));
        for (_, home, pose) in &pack {
            assert_eq!((home.radius, home.speed), (anchor.radius, anchor.speed));
            assert!(pose.translation.xz().distance(home.sample(0.0).0) < 0.001);
            assert!(home.circuit().all(|at| {
                traversable(&terrain, at)
                    && terrain.road_mask(at.x, at.y) < 0.36
                    && !crate::world::sites::clear_footprint(at, 5.0)
            }));
        }
        for (i, first) in pack.iter().enumerate() {
            for second in &pack[i + 1..] {
                for step in 0..48 {
                    let t = step as f32 * TAU / (48.0 * anchor.speed);
                    assert!(
                        first.1.sample(t).0.distance(second.1.sample(t).0) >= 10.0,
                        "Mutts stack on their shared circuit"
                    );
                }
            }
        }
        let retained = generated
            .iter()
            .filter(|(kind, _)| *kind == Kind::Mutt)
            .filter(|(_, route)| {
                spawned
                    .iter()
                    .any(|(kind, home, _)| *kind == Kind::Mutt && home.center == route.center)
            })
            .count();
        assert_eq!(retained, 10, "only two Mutt routes are reassigned");
        for (index, site) in crate::world::sites::LANDMARKS.iter().enumerate() {
            if site_fauna(index) == SiteFauna::Mutant {
                assert!(
                    spawned
                        .iter()
                        .any(|(_, home, _)| home.center.distance(site.center) < 140.0),
                    "site {index} lost its mutant"
                );
            }
        }
        println!(
            "pack center {:?}, starts {:?}",
            anchor.center,
            pack.iter()
                .map(|(_, _, pose)| pose.translation.xz())
                .collect::<Vec<_>>()
        );
    }

    struct PackScene {
        app: App,
        terrain: Terrain,
        player: Entity,
        dogs: [Entity; 3],
    }

    impl PackScene {
        fn new() -> Self {
            let terrain = Terrain::new();
            let mut app = spawned_wildlife(&terrain);
            let world = app.world_mut();
            let mut query = world.query::<(Entity, &Wildlife, &Mutant, &Transform)>();
            let mut dogs: Vec<_> = query
                .iter(world)
                .filter(|(_, motion, mutant, _)| {
                    motion.kind == Kind::Mutt
                        && mutant.home.center.distance(Vec2::new(5.83, -243.45)) < 0.1
                })
                .map(|(entity, _, _, pose)| (entity, pose.translation.x))
                .collect();
            dogs.sort_by(|a, b| a.1.total_cmp(&b.1));
            let dogs: [Entity; 3] = dogs
                .into_iter()
                .map(|(entity, _)| entity)
                .collect::<Vec<_>>()
                .try_into()
                .expect("the three production pack members");
            let mut others = world.query_filtered::<Entity, With<Mutant>>();
            let others: Vec<_> = others
                .iter(world)
                .filter(|entity| !dogs.contains(entity))
                .collect();
            for entity in others {
                world.entity_mut(entity).remove::<Mutant>();
            }
            let player = world.spawn((Player::default(), Transform::IDENTITY)).id();
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .add_message::<Died>()
            .add_message::<CreatureSound>()
            .add_message::<crate::zone::AnomalyDischarged>()
            .add_systems(Update, move_mutants);
            let mut scene = Self {
                app,
                terrain,
                player,
                dogs,
            };
            scene.place_player(Vec2::new(-500.0, -248.93));
            scene.tick();
            scene
        }

        fn place_player(&mut self, at: Vec2) {
            self.app
                .world_mut()
                .get_mut::<Transform>(self.player)
                .unwrap()
                .translation = at.extend(self.terrain.mesh_height_at(at)).xzy();
        }

        fn tick(&mut self) {
            self.app.update();
        }

        fn positions(&self) -> [Vec2; 3] {
            self.dogs.map(|dog| {
                self.app
                    .world()
                    .get::<Transform>(dog)
                    .unwrap()
                    .translation
                    .xz()
            })
        }

        fn minimum_distance(&self) -> f32 {
            let points = self.positions();
            points[0]
                .distance(points[1])
                .min(points[0].distance(points[2]))
                .min(points[1].distance(points[2]))
        }

        fn slot_error(&self, first: Entity, second: Entity) -> f32 {
            let phase = |dog: Entity| {
                let mutant = self.app.world().get::<Mutant>(dog).unwrap();
                let at = self
                    .app
                    .world()
                    .get::<Transform>(dog)
                    .unwrap()
                    .translation
                    .xz();
                let normalized = (at - mutant.home.center) / mutant.home.radius;
                (normalized.y.atan2(normalized.x), mutant.home.phase)
            };
            let (actual_a, original_a) = phase(first);
            let (actual_b, original_b) = phase(second);
            (actual_a - actual_b - original_a + original_b + PI).rem_euclid(TAU) - PI
        }
    }

    #[test]
    fn pack_stays_spaced_at_the_roam_boundary_and_after_exit_and_reentry() {
        let mut scene = PackScene::new();
        let initial = scene.positions();
        for _ in 0..100 {
            scene.tick();
        }
        assert_eq!(scene.positions(), initial, "a distant pack must stay still");
        scene.place_player(Vec2::new(-171.38, -248.93));
        let mut closest = f32::INFINITY;
        let mut traveled = [0.0_f32; 3];
        for _ in 0..1600 {
            scene.tick();
            closest = closest.min(scene.minimum_distance());
            for (i, at) in scene.positions().into_iter().enumerate() {
                traveled[i] = traveled[i].max(at.distance(initial[i]));
            }
        }
        scene.place_player(Vec2::new(-500.0, -248.93));
        let exit = scene.positions();
        for _ in 0..100 {
            scene.tick();
        }
        assert_eq!(
            scene.positions(),
            exit,
            "all pack members must freeze together"
        );
        scene.place_player(Vec2::new(43.0, -243.737));
        let resume_time = scene.app.world().resource::<Time>().elapsed_secs();
        scene.tick();
        let resumed = scene.positions();
        let largest_step = exit
            .into_iter()
            .zip(resumed)
            .map(|(a, b)| a.distance(b))
            .fold(0.0_f32, f32::max);
        for _ in 0..400 {
            scene.tick();
            closest = closest.min(scene.minimum_distance());
        }
        let elapsed = scene.app.world().resource::<Time>().elapsed_secs() - resume_time;
        let home = scene.app.world().get::<Mutant>(scene.dogs[0]).unwrap().home;
        let position = (exit[0] - home.center) / home.radius;
        let phase = position.y.atan2(position.x) + home.speed * elapsed;
        let (sin, cos) = phase.sin_cos();
        let expected = home.center + home.radius * Vec2::new(cos, sin);
        println!(
            "boundary/reentry closest {closest:.3} m, first step {largest_step:.4} m, phase position error {:.3} m",
            scene.positions()[0].distance(expected)
        );
        assert!(
            scene.positions()[0].distance(expected) < 0.5,
            "reentry must continue the held patrol phase"
        );
        assert!(closest > 2.0, "pack members converged to {closest:.3} m");
        assert!(
            traveled.into_iter().all(|distance| distance > 1.0),
            "{traveled:?}"
        );
        assert!(
            largest_step <= 0.07,
            "reentry teleported a dog {largest_step} m"
        );
    }

    #[test]
    fn a_chasing_packmate_rejoins_its_original_slot_without_a_jump() {
        let mut scene = PackScene::new();
        scene.place_player(Vec2::new(43.0, -243.737));
        for _ in 0..40 {
            scene.tick();
        }
        let west = scene.dogs[0];
        let at = scene.positions()[0];
        scene.place_player(at + Vec2::NEG_X * 10.0);
        scene.tick();
        assert!(matches!(
            scene.app.world().get::<Mutant>(west).unwrap().activity,
            Activity::Chase(_)
        ));
        assert!(scene.dogs[1..].iter().all(|&dog| matches!(
            scene.app.world().get::<Mutant>(dog).unwrap().activity,
            Activity::Patrol
        )));
        for _ in 0..80 {
            let at = scene.positions()[0];
            scene.place_player(at + Vec2::NEG_X * 10.0);
            scene.tick();
        }
        scene.place_player(Vec2::new(43.0, -243.737));
        let mut largest_step = 0.0_f32;
        let mut closest = f32::INFINITY;
        for _ in 0..2400 {
            let before = scene.positions();
            scene.tick();
            let after = scene.positions();
            for (a, b) in before.into_iter().zip(after) {
                largest_step = largest_step.max(a.distance(b));
            }
            closest = closest.min(scene.minimum_distance());
        }
        let error = scene.slot_error(west, scene.dogs[1]);
        assert!(
            error.abs() < 0.15,
            "the returning dog lost its slot by {error:.3} rad"
        );
        assert!(
            closest > 2.0,
            "returning packmates converged to {closest:.3} m"
        );
        assert!(
            largest_step <= 0.27,
            "a dog jumped {largest_step:.3} m in one frame"
        );
    }

    #[test]
    fn an_active_packmate_beyond_individual_roam_can_be_taken_by_an_anomaly() {
        use crate::zone::{Anomaly, AnomalyKind, Cycle, senses::WildlifeTaken};

        let mut scene = PackScene::new();
        let east = scene.dogs[2];
        let at = scene.positions()[2];
        let player = Vec2::new(-171.38, -248.93);
        assert!(at.distance(player) > ROAM);
        scene.place_player(player);
        scene.app.world_mut().spawn((
            Anomaly::new(AnomalyKind::MosquitoBald, 7),
            Cycle::default(),
            GlobalTransform::from_translation(at.extend(scene.terrain.mesh_height_at(at)).xzy()),
        ));
        scene
            .app
            .init_resource::<crate::zone::RemainsLog>()
            .add_message::<WildlifeTaken>()
            .add_systems(Update, super::super::take_mutants.after(move_mutants));
        scene.tick();
        assert!(
            scene.app.world().get::<Downed>(east).is_some(),
            "an active packmate must not walk safely through a bald"
        );
        let taken: Vec<_> = scene
            .app
            .world_mut()
            .resource_mut::<Messages<WildlifeTaken>>()
            .drain()
            .collect();
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].species, Kind::Mutt);
    }

    #[test]
    fn a_fallen_packmate_returns_to_its_current_slot_after_sinking() {
        use crate::world::explosions::Blast;

        let mut scene = PackScene::new();
        scene.place_player(Vec2::new(43.0, -243.737));
        scene
            .app
            .add_message::<Blast>()
            .add_systems(Update, super::super::fell_downed.after(move_mutants));
        for _ in 0..200 {
            scene.tick();
        }
        let dog = scene.dogs[0];
        scene
            .app
            .world_mut()
            .entity_mut(dog)
            .insert(Downed::new(1.0));
        let mut hidden = false;
        for _ in 0..1000 {
            scene.tick();
            if scene.app.world().get::<Visibility>(dog) == Some(&Visibility::Hidden) {
                hidden = true;
            }
            if scene.app.world().get::<Downed>(dog).is_none() {
                break;
            }
        }
        assert!(hidden, "the dog must sink out of sight before returning");
        assert!(scene.app.world().get::<Downed>(dog).is_none());
        let error = scene.slot_error(dog, scene.dogs[1]);
        assert!(
            error.abs() < 0.15,
            "respawn lost the pack slot by {error:.3} rad"
        );
        assert!(scene.minimum_distance() > 2.0, "respawn stacked the pack");
    }

    #[test]
    fn packmates_keep_clear_when_each_can_chase_and_rejoin() {
        let center = Vec2::new(5.830_017, -243.450_62);
        for index in 0..3 {
            let mut scene = PackScene::new();
            let outward = (scene.positions()[index] - center).normalize();
            let mut chased = false;
            for _ in 0..80 {
                let at = scene.positions()[index];
                scene.place_player(at + outward * 18.0);
                scene.tick();
                chased |= matches!(
                    scene
                        .app
                        .world()
                        .get::<Mutant>(scene.dogs[index])
                        .unwrap()
                        .activity,
                    Activity::Chase(_)
                );
            }
            assert!(chased, "dog {index} did not chase");
            scene.place_player(center + Vec2::NEG_Y * 100.0);
            let mut closest = f32::INFINITY;
            for _ in 0..2400 {
                scene.tick();
                closest = closest.min(scene.minimum_distance());
            }
            assert!(
                closest > 2.0,
                "returning dog {index} passed within {closest:.3} m of a packmate"
            );
            let peer = scene.dogs[(index + 1) % 3];
            let error = scene.slot_error(scene.dogs[index], peer);
            println!("dog {index}: closest rejoin {closest:.3} m, slot error {error:.3} rad");
            assert!(
                error.abs() < 0.15,
                "dog {index} lost its slot by {error:.3}"
            );
        }
    }

    #[test]
    fn pack_slots_keep_time_while_every_member_is_chasing() {
        let mut scene = PackScene::new();
        let center = Vec2::new(5.830_017, -243.450_62);
        let start = scene.app.world().resource::<Time>().elapsed_secs();
        scene.place_player(center);
        scene.tick();
        assert!(scene.dogs.iter().all(|&dog| matches!(
            scene.app.world().get::<Mutant>(dog).unwrap().activity,
            Activity::Chase(_)
        )));
        for _ in 0..39 {
            scene.tick();
        }
        scene.place_player(center + Vec2::NEG_Y * 100.0);
        for _ in 0..2400 {
            scene.tick();
        }
        let elapsed = scene.app.world().resource::<Time>().elapsed_secs() - start;
        for dog in scene.dogs {
            let mutant = scene.app.world().get::<Mutant>(dog).unwrap();
            let phase = mutant.home.phase + mutant.home.speed * elapsed;
            let (sin, cos) = phase.sin_cos();
            let expected = mutant.home.center + mutant.home.radius * Vec2::new(cos, sin);
            let actual = scene
                .app
                .world()
                .get::<Transform>(dog)
                .unwrap()
                .translation
                .xz();
            assert!(
                actual.distance(expected) < 0.6,
                "a dog lost active patrol time: {actual:?} versus {expected:?}"
            );
        }
    }

    #[test]
    fn a_packmate_away_from_home_keeps_the_whole_pack_active_near_the_player() {
        let mut scene = PackScene::new();
        let center = Vec2::new(5.830_017, -243.450_62);
        let outward = (scene.positions()[0] - center).normalize();
        let dog = scene.dogs[0];
        let mut chased = false;
        for _ in 0..80 {
            let at = scene.positions()[0];
            scene.place_player(at + outward * 18.0);
            scene.tick();
            chased |= matches!(
                scene.app.world().get::<Mutant>(dog).unwrap().activity,
                Activity::Chase(_)
            );
        }
        assert!(chased);
        let player = center + outward * 200.0;
        assert!(scene.positions()[0].distance(player) < ROAM);
        scene.place_player(player);
        let before = scene.positions();
        for _ in 0..40 {
            scene.tick();
        }
        let after = scene.positions();
        assert!(
            before
                .into_iter()
                .zip(after)
                .all(|(a, b)| a.distance(b) > 0.1),
            "a nearby member outside the circuit must keep every packmate active: {before:?} -> {after:?}"
        );
    }

    #[test]
    fn packmates_whine_and_flee_independently() {
        use crate::zone::{Anomaly, AnomalyDischarged, AnomalyKind, Cycle};

        let mut scene = PackScene::new();
        scene.place_player(Vec2::new(43.0, -243.737));
        let west = scene.dogs[0];
        let at = scene.positions()[0];
        let bald = at + Vec2::NEG_X * 5.3;
        scene.app.world_mut().spawn((
            Anomaly::new(AnomalyKind::MosquitoBald, 7),
            Cycle::default(),
            GlobalTransform::from_translation(
                bald.extend(scene.terrain.mesh_height_at(bald)).xzy(),
            ),
        ));
        scene.tick();
        let whines: Vec<_> = scene
            .app
            .world_mut()
            .resource_mut::<Messages<CreatureSound>>()
            .drain()
            .filter(|sound| sound.cue == Cue::Whine)
            .collect();
        assert_eq!(whines.len(), 1);
        assert_eq!(scene.app.world().get::<Mutant>(west).unwrap().whines, 1);
        assert!(
            scene.dogs[1..]
                .iter()
                .all(|&dog| scene.app.world().get::<Mutant>(dog).unwrap().whines == 0)
        );
        let blast = at + Vec2::NEG_X * 36.0;
        scene
            .app
            .world_mut()
            .resource_mut::<Messages<AnomalyDischarged>>()
            .write(AnomalyDischarged {
                index: 0,
                kind: AnomalyKind::Lightning,
                at: blast.extend(scene.terrain.mesh_height_at(blast)).xzy(),
            });
        scene.tick();
        assert!(matches!(
            scene.app.world().get::<Mutant>(west).unwrap().activity,
            Activity::Flee { .. }
        ));
        assert!(scene.dogs[1..].iter().all(|&dog| matches!(
            scene.app.world().get::<Mutant>(dog).unwrap().activity,
            Activity::Patrol
        )));
        let yelps = scene
            .app
            .world_mut()
            .resource_mut::<Messages<CreatureSound>>()
            .drain()
            .filter(|sound| sound.cue == Cue::Yelp)
            .count();
        assert_eq!(yelps, 1);
    }

    #[test]
    fn a_packmate_warns_and_strikes_without_recruiting_the_others() {
        let mut scene = PackScene::new();
        let west = scene.dogs[0];
        let stalker = scene.positions()[0] + Vec2::NEG_X * 18.0;
        scene.place_player(stalker);
        let mut warned = false;
        let mut strikes = 0;
        for _ in 0..110 {
            scene.tick();
            warned |= scene.app.world().get::<Wildlife>(west).unwrap().lunge < -0.3;
            strikes += scene
                .app
                .world_mut()
                .resource_mut::<Messages<CreatureSound>>()
                .drain()
                .filter(|sound| sound.cue == Cue::Strike)
                .count();
            if strikes > 0 {
                break;
            }
        }
        assert!(warned, "the dog must brace before it strikes");
        assert_eq!(strikes, 1);
        assert!(scene.dogs[1..].iter().all(|&dog| matches!(
            scene.app.world().get::<Mutant>(dog).unwrap().activity,
            Activity::Patrol
        )));
    }

    #[test]
    fn patrols_cover_the_zone_without_clustering_or_blocking_the_pad_and_roads() {
        let terrain = Terrain::new();
        let patrols = routes(&terrain);
        assert!(patrols.len() >= 36, "patrols: {}", patrols.len());
        for kind in SPECIES {
            let sites: Vec<_> = patrols.iter().filter(|(k, _)| *k == kind).collect();
            assert!(
                sites.len() >= 6,
                "{kind:?} has only {} patrols",
                sites.len()
            );
            assert!(
                sites
                    .iter()
                    .any(|(_, route)| { route.center.distance(PERIMETER_GATE) < 240.0 })
            );
        }
        for (i, (_, route)) in patrols.iter().enumerate() {
            assert!(route.circuit().all(|at| {
                traversable(&terrain, at)
                    && terrain.road_mask(at.x, at.y) < 0.36
                    && !crate::world::sites::clear_footprint(at, 5.0)
            }));
            assert!(
                patrols[..i]
                    .iter()
                    .all(|(_, other)| { route.center.distance(other.center) > 30.0 })
            );
        }
        // Mutants roam the whole Zone, north and south, and leave Harmont be.
        assert!(patrols.iter().all(|(_, route)| in_zone(route.center)));
        for z in [1.0, -1.0] {
            assert!(
                patrols
                    .iter()
                    .filter(|(_, route)| route.center.y * z > 300.0)
                    .count()
                    >= 8
            );
        }
    }

    struct Encounter {
        app: App,
        player: Entity,
        mutant: Entity,
        origin: Vec2,
        heading: Vec2,
        terrain: Terrain,
        hits: usize,
    }

    impl Encounter {
        fn new(kind: Kind, distance: f32) -> Self {
            let terrain = Terrain::new();
            let route = routes(&terrain)
                .into_iter()
                .find(|(k, _)| *k == kind)
                .unwrap()
                .1;
            let motion = Wildlife::new(kind, route, None);
            let mut pose = motion.initial_pose(&terrain);
            let origin = pose.translation.xz();
            // The levelest open approach, so a jump clears the strike as on flat ground.
            let rise = |direction: Vec2| {
                (terrain.mesh_height_at(origin + direction * 10.0) - terrain.mesh_height_at(origin))
                    .abs()
            };
            let heading = (0..24)
                .map(|i| Vec2::from_angle(i as f32 * TAU / 24.0))
                .filter(|&direction| {
                    (-12..24).all(|n| traversable(&terrain, origin + direction * (n as f32 * 0.5)))
                })
                .min_by(|a, b| rise(*a).total_cmp(&rise(*b)))
                .expect("an open approach beside the patrol");
            pose.rotation = Quat::from_rotation_y(heading.x.atan2(heading.y));
            let mut app = App::new();
            app.insert_resource(Time::<()>::default())
                .insert_resource(terrain.clone())
                .add_message::<Died>()
                .add_message::<CreatureSound>()
                .add_message::<crate::zone::AnomalyDischarged>()
                .add_systems(Update, move_mutants);
            let player = app
                .world_mut()
                .spawn((Player::default(), Transform::IDENTITY))
                .id();
            let mutant = app
                .world_mut()
                .spawn((Mutant::new(kind, route), motion, pose))
                .id();
            let mut encounter = Self {
                app,
                player,
                mutant,
                origin,
                heading,
                terrain,
                hits: 0,
            };
            encounter.place_player(distance, 0.0);
            encounter
        }

        fn place_player(&mut self, distance: f32, lift: f32) {
            let point = self.origin + self.heading * distance;
            let mut pose = self
                .app
                .world_mut()
                .get_mut::<Transform>(self.player)
                .unwrap();
            pose.translation =
                Vec3::new(point.x, self.terrain.mesh_height_at(point) + lift, point.y);
        }

        fn tick(&mut self) -> (f32, f32) {
            self.app
                .world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(25));
            self.app.update();
            for died in self
                .app
                .world_mut()
                .resource_mut::<Messages<Died>>()
                .drain()
            {
                assert_eq!((died.who, died.cause), (Who::Stalker, Cause::Mutant));
                self.hits += 1;
            }
            let pose = self.app.world().get::<Transform>(self.mutant).unwrap();
            let motion = self.app.world().get::<Wildlife>(self.mutant).unwrap();
            (
                (pose.translation.xz() - self.origin).dot(self.heading),
                motion.lunge,
            )
        }
    }

    #[test]
    fn a_neutral_bovine_yields_while_a_curious_fleshdeer_approaches_and_inspects() {
        let mut bovine = Encounter::new(Kind::Bovine, 3.5);
        let mut deer = Encounter::new(Kind::Fleshdeer, 9.0);
        for _ in 0..140 {
            assert!(bovine.tick().1 == 0.0 && deer.tick().1 == 0.0);
        }
        assert!(bovine.tick().0 < -0.5, "the bovine didn't yield");
        let (approach, _) = deer.tick();
        assert!((4.0..5.0).contains(&approach), "approached by {approach} m");
        let motion = deer.app.world().get::<Wildlife>(deer.mutant).unwrap();
        assert!(
            motion.attention > 0.9 && motion.pace < 0.05,
            "didn't pause to inspect"
        );
        assert_eq!(bovine.hits + deer.hits, 0);
    }

    #[test]
    fn predators_telegraph_one_strike_then_recover_and_the_player_can_jump_it() {
        for kind in [Kind::Mutt, Kind::Chimera] {
            for dodge in [false, true] {
                let mut encounter = Encounter::new(kind, 10.0);
                let mut windup_seen = false;
                let mut charged = false;
                let mut peak_lunge: f32 = 0.0;
                let mut fight_sounds = Vec::new();
                for _ in 0..160 {
                    let (travel, pose) = encounter.tick();
                    charged |= travel > 5.0;
                    if pose < -0.3 && !windup_seen {
                        assert_eq!(encounter.hits, 0, "hit before the warning");
                        windup_seen = true;
                        if dodge {
                            encounter.place_player(10.0, 0.68);
                        }
                    }
                    peak_lunge = peak_lunge.max(pose);
                    for sound in encounter
                        .app
                        .world_mut()
                        .resource_mut::<Messages<CreatureSound>>()
                        .drain()
                    {
                        if matches!(sound.cue, Cue::Growl | Cue::Strike | Cue::Impact) {
                            assert_eq!(sound.kind, kind);
                            assert!(sound.cue != Cue::Strike || windup_seen);
                            fight_sounds.push(sound.cue);
                        }
                    }
                }
                assert!(charged && windup_seen && peak_lunge > 0.8);
                assert_eq!(
                    encounter.hits,
                    usize::from(!dodge),
                    "{kind:?}, dodge: {dodge}"
                );
                let expected = if dodge {
                    &[Cue::Growl, Cue::Strike][..]
                } else {
                    &[Cue::Growl, Cue::Strike, Cue::Impact]
                };
                assert_eq!(fight_sounds, expected);
                assert_eq!(encounter.tick().1, 0.0);
            }
        }
    }

    #[test]
    fn armor_and_cover_protect_the_stalker() {
        let mut encounter = Encounter::new(Kind::Mutt, 8.0);
        let car = encounter.app.world_mut().spawn_empty().id();
        encounter
            .app
            .world_mut()
            .entity_mut(encounter.player)
            .insert(Driving(car));
        for _ in 0..100 {
            assert_eq!(encounter.tick().1, 0.0);
        }
        assert_eq!(encounter.hits, 0);

        let terrain = Terrain::new();
        let point = Vec2::from(BASE) + Vec2::new(60.0, 0.0);
        let feet = Vec3::new(point.x, terrain.mesh_height_at(point), point.y);
        let player = feet + 1.4 * Vec3::X;
        const TRUNK: &[Pillar] = &[Pillar::centered(0.25, 4.0)];
        let obstacle = GlobalTransform::from_translation(feet + 0.7 * Vec3::X);
        assert!(lands_hit(&terrain, feet, player, Vec2::X, 1.8, &[]));
        assert!(!lands_hit(
            &terrain,
            feet,
            player,
            Vec2::X,
            1.8,
            &[(&Collider(TRUNK), &obstacle)]
        ));
        assert!(!lands_hit(&terrain, feet, player, Vec2::NEG_X, 1.8, &[]));
    }
}
