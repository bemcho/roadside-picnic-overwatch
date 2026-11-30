//! The Zone's anomalies, after the novel: mostly invisible, each with its own
//! tell, and deadly in its own way. A fixed table places them; what each does
//! to whoever comes near is one pure rule (`effect`), so it can be tested
//! without a world. A thrown nut (`nuts.rs`) or a death reveals one: it is
//! then `Found`, staked out, described on hover and routed around.

use std::collections::BTreeSet;

use bevy::prelude::*;

use super::{ZoneRoot, garage, markers};
use crate::player::{
    Died, Driving, Gait, Galosh, Locomotion, Mortal, Player, Respawn, Stride, Who,
};
use crate::world::{Collider, Describe, Pillar, Place, Terrain, map};

/// The kinds of anomaly the Zone holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum AnomalyKind {
    /// Комариная плешь: a patch of crushing gravity, reaching high above it.
    MosquitoBald,
    /// Мясорубка: wrings whatever lives that walks in, then lies spent a while.
    MeatGrinder,
    /// Ведьмин студень: a colloid in low ground; blue flames over it at night.
    WitchsJelly,
    /// Жгучий пух: white fluff drifting on the wind. A suit keeps it off.
    BurningFluff,
    /// Серебристая паутина: silver threads in dim corners. Touching them seems harmless.
    SilverCobweb,
    /// Весёлый призрак: a whirl of dust over a heap of boards, then calm.
    MerryGhost,
    /// A shadow that falls toward the sun. Harmless.
    Shadow,
    /// Lilac sparks and a buzz, then a bolt into the ground.
    Lightning,
    /// Ground that scalds; the grass on it has crumbled to ash.
    HeatPatch,
    /// A ticking tremor in the air that drifts, and takes whatever moves.
    CrawlingShimmer,
}

/// How a mover stands relative to an anomaly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Victim {
    /// From the anomaly's center, on the ground plane.
    pub offset: Vec2,
    /// Feet above the anomaly's ground.
    pub height: f32,
    /// Walking, running, crawling or flying under power.
    pub moving: bool,
    /// Lying or crawling flat.
    pub low: bool,
    /// A living body (not a vehicle without its crew's bodies in reach).
    pub living: bool,
}

/// What an anomaly is doing right now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Phase {
    /// Spent: a meat grinder after feeding, a ghost between whirls.
    pub calm: bool,
    /// A bolt is striking this instant.
    pub striking: bool,
}

/// What it does to the victim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    Kill,
    /// Brushed the cobweb.
    Touch,
    /// Standing on scalding ground.
    Scorch,
}

impl AnomalyKind {
    #[cfg(test)]
    pub const ALL: [Self; 10] = [
        Self::MosquitoBald,
        Self::MeatGrinder,
        Self::WitchsJelly,
        Self::BurningFluff,
        Self::SilverCobweb,
        Self::MerryGhost,
        Self::Shadow,
        Self::Lightning,
        Self::HeatPatch,
        Self::CrawlingShimmer,
    ];

    /// How far it reaches across the ground, in meters.
    pub(crate) fn radius(self) -> f32 {
        match self {
            Self::MosquitoBald => 4.5,
            Self::MeatGrinder => 3.0,
            Self::WitchsJelly => 1.6,
            Self::BurningFluff => 10.0,
            Self::SilverCobweb => 1.0,
            Self::MerryGhost => 3.5,
            Self::Shadow => 1.5,
            Self::Lightning => 4.0,
            Self::HeatPatch => 12.0,
            Self::CrawlingShimmer => 6.0,
        }
    }

    /// How high above its ground it reaches. A bald crushed a helicopter.
    pub(crate) fn reach(self) -> f32 {
        match self {
            Self::MosquitoBald => 25.0,
            Self::WitchsJelly => 0.6,
            Self::CrawlingShimmer => 8.0,
            Self::Lightning => 12.0,
            _ => 3.0,
        }
    }

    /// Its tell shows from afar, so it is known from the start.
    pub(crate) fn obvious(self) -> bool {
        matches!(
            self,
            Self::MeatGrinder
                | Self::BurningFluff
                | Self::MerryGhost
                | Self::Shadow
                | Self::HeatPatch
        )
    }

    /// Whether a stalker who knows of it keeps clear: everything that kills
    /// where it stands. The shimmer drifts, so no route can keep out of it.
    pub(crate) fn kept_out(self) -> bool {
        !matches!(
            self,
            Self::BurningFluff | Self::Shadow | Self::SilverCobweb | Self::CrawlingShimmer
        )
    }

    /// The ground routes keep off once it is found.
    fn keep_out(self) -> &'static [Pillar] {
        const fn ring(radius: f32) -> Pillar {
            Pillar {
                x: 0.0,
                z: 0.0,
                radius,
                bottom: -2.0,
                top: 30.0,
            }
        }
        const BALD: &[Pillar] = &[ring(4.5)];
        const GRINDER: &[Pillar] = &[ring(3.0)];
        const JELLY: &[Pillar] = &[ring(1.6)];
        const GHOST: &[Pillar] = &[ring(3.5)];
        const LIGHTNING: &[Pillar] = &[ring(4.0)];
        const HEAT: &[Pillar] = &[ring(12.0)];
        match self {
            Self::MosquitoBald => BALD,
            Self::MeatGrinder => GRINDER,
            Self::WitchsJelly => JELLY,
            Self::MerryGhost => GHOST,
            Self::Lightning => LIGHTNING,
            Self::HeatPatch => HEAT,
            _ => &[],
        }
    }
}

/// What `kind`, in `phase`, does to `victim`.
pub(crate) fn effect(kind: AnomalyKind, phase: Phase, victim: Victim) -> Effect {
    let inside = victim.offset.length() < kind.radius() && victim.height < kind.reach();
    if !inside {
        return Effect::None;
    }
    match kind {
        AnomalyKind::MosquitoBald | AnomalyKind::WitchsJelly => Effect::Kill,
        AnomalyKind::MeatGrinder if victim.living && !phase.calm => Effect::Kill,
        AnomalyKind::MerryGhost if !phase.calm => Effect::Kill,
        AnomalyKind::Lightning if phase.striking && !victim.low => Effect::Kill,
        AnomalyKind::CrawlingShimmer if victim.moving => Effect::Kill,
        AnomalyKind::SilverCobweb if victim.living => Effect::Touch,
        AnomalyKind::HeatPatch if victim.living => Effect::Scorch,
        _ => Effect::None,
    }
}

/// One anomaly in the Zone; `index` is its row in `placements`, which the
/// save keeps for the found ones.
#[derive(Component, Clone, Copy, Debug)]
pub struct Anomaly {
    pub kind: AnomalyKind,
    pub index: u16,
}

/// The stalker knows of it: by a nut, by its tell, or the hard way.
#[derive(Component)]
pub(crate) struct Found;

/// Keeps routes off a found anomaly's ground. Not a `Collider`, so bodies
/// are not pushed out of it: walking in stays possible, and deadly.
#[derive(Component, Clone, Copy)]
pub(crate) struct KeepOut(pub Collider);

/// Its clock: when a grinder or ghost is spent until, and the next bolt.
#[derive(Component, Default)]
pub(crate) struct Cycle {
    pub calm_until: f32,
    pub next_strike: f32,
}

/// How long a body has stood on heat patches lately, in seconds; it cools
/// off as fast once clear.
#[derive(Component, Default)]
pub(crate) struct Scorched(pub f32);

/// A body the anomalies leave be: Arthur while a scene has him.
#[derive(Component)]
pub(crate) struct Spared;

/// Anomalies the stalker has found, by index: kept by the save.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct Discoveries(pub BTreeSet<u16>);

/// The stalker brushed a silver cobweb: their heart stops when this runs out.
/// The game never says why.
#[derive(Component)]
pub(crate) struct HeartFailure(pub Timer);

/// Kirill's three minutes in the novel are an evening; the game keeps them short.
pub(crate) const HEART_FAILURE_SECONDS: f32 = 180.0;
/// A grinder lies spent this long after feeding.
const GRINDER_REST: f32 = 600.0;
/// A merry ghost whirls this long of every `GHOST_PERIOD` seconds.
const GHOST_ACTIVE: f32 = 14.0;
const GHOST_PERIOD: f32 = 45.0;
/// Seconds between bolts, and the sparks' warning before one.
const STRIKE_PERIOD: f32 = 9.0;
pub(crate) const STRIKE_WARNING: f32 = 1.5;
/// How long a bolt lasts.
pub(crate) const STRIKE_FLASH: f32 = 0.2;
/// Seconds on a heat patch that kill.
const SCORCH_LIMIT: f32 = 2.5;

/// Where an anomaly lies and what it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    pub kind: AnomalyKind,
    pub at: Vec3,
}

/// The fixed spots, in world xz, of the anomalies not tied to the Garage.
const OPEN_GROUND: [(AnomalyKind, Vec2); 9] = [
    (AnomalyKind::MosquitoBald, Vec2::new(-13.0, 10.0)),
    (AnomalyKind::MosquitoBald, map(640.0, 352.0)),
    (AnomalyKind::MeatGrinder, Vec2::new(70.0, 40.0)),
    (AnomalyKind::MerryGhost, Vec2::new(21.0, -12.0)),
    (AnomalyKind::BurningFluff, map(645.0, 300.0)),
    (AnomalyKind::Lightning, map(860.0, 425.0)),
    (AnomalyKind::HeatPatch, map(600.0, 420.0)),
    (AnomalyKind::WitchsJelly, map(700.0, 300.0)),
    // 38 m off the marked road by its sixteenth and seventeenth markers.
    (AnomalyKind::CrawlingShimmer, Vec2::new(179.0, 104.0)),
];

/// Every anomaly, in save order: the open ground's, then the Garage's, then
/// the bald barring the straight way from the last marker to the Garage.
pub(crate) fn placements(terrain: &Terrain) -> Vec<Placement> {
    let on_ground = |at: Vec2| at.extend(terrain.mesh_height_at(at)).xzy();
    OPEN_GROUND
        .iter()
        .map(|&(kind, at)| (kind, on_ground(at)))
        .chain([
            (AnomalyKind::WitchsJelly, garage::jelly_pit()),
            (AnomalyKind::SilverCobweb, garage::canisters()),
            (AnomalyKind::Shadow, garage::gate_tyre()),
            (AnomalyKind::MosquitoBald, on_ground(barring_bald())),
        ])
        .map(|(kind, at)| Placement { kind, at })
        .collect()
}

/// The bald barring the straight way from the last marker to the Garage.
pub(crate) fn barring_bald() -> Vec2 {
    let (last_marker, _) = markers::marker(markers::MARKERS);
    last_marker.lerp(garage::landing(), 0.45)
}

/// The anomaly's tell, drawn under its entity (`tells.rs`).
pub(super) fn spawn_anomalies(
    mut commands: Commands,
    terrain: Res<Terrain>,
    roots: Query<Entity, With<ZoneRoot>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    for (index, placement) in placements(&terrain).into_iter().enumerate() {
        let kind = placement.kind;
        let mut anomaly = commands.spawn((
            Anomaly {
                kind,
                index: index as u16,
            },
            Cycle {
                next_strike: STRIKE_PERIOD * (1.0 + index as f32 * 0.37),
                ..default()
            },
            Transform::from_translation(placement.at),
            Visibility::default(),
            ChildOf(root),
        ));
        if kind.obvious() {
            anomaly.insert(Found);
        }
    }
}

/// Marks the anomalies a restored save had found, and unmarks those it had
/// not (found since, in the game a load replaces). The obvious ones never
/// enter the save and stay found.
pub(super) fn restore_discoveries(
    mut commands: Commands,
    discoveries: Res<Discoveries>,
    anomalies: Query<(Entity, &Anomaly, Option<Ref<Found>>)>,
) {
    if !discoveries.is_changed() {
        return;
    }
    for (entity, anomaly, found) in &anomalies {
        let saved = discoveries.0.contains(&anomaly.index);
        // Found this frame and not yet recorded (`record_found`): keep it.
        let settled = found.as_ref().is_some_and(|found| !found.is_added());
        if saved && found.is_none() {
            commands.entity(entity).insert(Found);
        } else if settled && !saved && !anomaly.kind.obvious() {
            commands
                .entity(entity)
                .remove::<(Found, Describe, KeepOut)>();
        }
    }
}

/// A newly found anomaly gets its hover text and, if it kills where it
/// stands, a keep-out for routes; the save learns of it.
pub(super) fn record_found(
    mut commands: Commands,
    mut discoveries: ResMut<Discoveries>,
    found: Query<(Entity, &Anomaly), Added<Found>>,
) {
    for (entity, anomaly) in &found {
        let kind = anomaly.kind;
        let mut marked = commands.entity(entity);
        marked.insert(Describe {
            place: Place::Anomaly(kind),
            radius: kind.radius(),
            height: kind.reach().min(4.0),
        });
        if kind.kept_out() {
            marked.insert(KeepOut(Collider(kind.keep_out())));
        }
        if !kind.obvious() {
            discoveries.0.insert(anomaly.index);
        }
    }
}

/// Spends grinders and ghosts, and times the bolts.
pub(super) fn cycle_anomalies(time: Res<Time>, mut anomalies: Query<(&Anomaly, &mut Cycle)>) {
    let now = time.elapsed_secs();
    for (anomaly, mut cycle) in &mut anomalies {
        match anomaly.kind {
            AnomalyKind::MerryGhost if now >= cycle.calm_until => {
                // Whirls for `GHOST_ACTIVE`, then calm for the rest of the period.
                if now - cycle.calm_until >= GHOST_ACTIVE {
                    cycle.calm_until = now + GHOST_PERIOD - GHOST_ACTIVE;
                }
            }
            AnomalyKind::Lightning if now >= cycle.next_strike + STRIKE_FLASH => {
                cycle.next_strike = now + STRIKE_PERIOD;
            }
            _ => {}
        }
    }
}

/// What the anomaly is doing at `now`.
pub(crate) fn phase(cycle: &Cycle, now: f32) -> Phase {
    Phase {
        calm: now < cycle.calm_until,
        striking: (cycle.next_strike..cycle.next_strike + STRIKE_FLASH).contains(&now),
    }
}

/// The stalker, or what they fly.
type Stalkers<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static Locomotion,
        Option<&'static Driving>,
        Has<HeartFailure>,
    ),
    With<Player>,
>;

/// The other mortal bodies: Arthur, unless a scene spares him.
type Companions<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Mortal,
        &'static Stride,
        &'static Transform,
        Has<HeartFailure>,
    ),
    (Without<Player>, Without<Spared>),
>;

/// A body the anomalies judge this frame: who it is, the entity that takes a
/// cobweb's touch or a heat patch's scorch, and how it stands.
struct Body {
    who: Who,
    entity: Entity,
    at: Vec3,
    moving: bool,
    low: bool,
    living: bool,
    touched: bool,
}

/// Every body the anomalies act on: the stalker (at the wheel they are safe,
/// except in the galosh, which a bald crushes and a shimmer takes as it
/// would a walker) and the companions on foot.
fn bodies(
    stalkers: &Stalkers,
    companions: &Companions,
    galoshes: &Query<(&GlobalTransform, &Galosh)>,
) -> Vec<Body> {
    let stalker =
        stalkers
            .single()
            .ok()
            .and_then(|(entity, pose, locomotion, driving, touched)| {
                let (at, moving, living) = match driving.map(|driving| galoshes.get(driving.0)) {
                    None => (pose.translation, locomotion.gait != Gait::Idle, true),
                    Some(Ok((pose, galosh))) => (pose.translation(), galosh.under_way, false),
                    // Any other vehicle keeps its crew safe.
                    Some(Err(_)) => return None,
                };
                Some(Body {
                    who: Who::Stalker,
                    entity,
                    at,
                    moving,
                    low: locomotion.gait.is_prone(),
                    living,
                    touched,
                })
            });
    let others = companions
        .iter()
        .map(|(entity, mortal, stride, pose, touched)| Body {
            who: mortal.0,
            entity,
            at: pose.translation,
            moving: stride.0 != Gait::Idle,
            low: stride.0.is_prone(),
            living: true,
            touched,
        });
    stalker.into_iter().chain(others).collect()
}

/// Kills, scorches or marks whoever an anomaly takes. The first death in a
/// frame is the only one: the Zone stops for it.
pub(super) fn trigger_anomalies(
    mut commands: Commands,
    time: Res<Time>,
    (mut run, mut deaths): (ResMut<super::ZoneRun>, MessageWriter<Died>),
    (stalkers, companions): (Stalkers, Companions),
    mut scorched: Query<&mut Scorched>,
    galoshes: Query<(&GlobalTransform, &Galosh)>,
    mut anomalies: Query<(Entity, &Anomaly, &GlobalTransform, &mut Cycle)>,
) {
    let now = time.elapsed_secs();
    let dt = time.delta_secs();
    for body in bodies(&stalkers, &companions, &galoshes) {
        let mut scorching = false;
        for (entity, anomaly, center, mut cycle) in &mut anomalies {
            let center = center.translation();
            let victim = Victim {
                offset: body.at.xz() - center.xz(),
                height: body.at.y - center.y,
                moving: body.moving,
                low: body.low,
                living: body.living,
            };
            match effect(anomaly.kind, phase(&cycle, now), victim) {
                Effect::None => continue,
                // A heart already failing fails no faster.
                Effect::Touch if body.touched => continue,
                Effect::Touch => {
                    commands
                        .entity(body.entity)
                        .insert(HeartFailure(Timer::from_seconds(
                            HEART_FAILURE_SECONDS,
                            TimerMode::Once,
                        )));
                    continue;
                }
                Effect::Scorch => {
                    scorching = true;
                    let exposure = scorched.get(body.entity).map_or(0.0, |s| s.0) + dt;
                    if exposure < SCORCH_LIMIT {
                        commands.entity(body.entity).insert(Scorched(exposure));
                        continue;
                    }
                    commands.entity(body.entity).insert(Scorched(0.0));
                }
                Effect::Kill => {}
            }
            if anomaly.kind == AnomalyKind::MeatGrinder {
                cycle.calm_until = now + GRINDER_REST;
            }
            commands.entity(entity).insert(Found);
            run.anomalies_triggered += 1;
            deaths.write(Died(body.who));
            return;
        }
        if !scorching && let Ok(mut exposure) = scorched.get_mut(body.entity) {
            exposure.0 = (exposure.0 - dt).max(0.0);
        }
    }
}

/// A stalker who wakes in the hangar after dying wakes whole.
pub(super) fn heal_on_respawn(
    mut commands: Commands,
    mut respawns: MessageReader<Respawn>,
    stalkers: Query<Entity, With<HeartFailure>>,
) {
    if respawns.read().count() == 0 {
        return;
    }
    for stalker in &stalkers {
        commands.entity(stalker).remove::<HeartFailure>();
    }
}

/// The heart of whoever brushed the cobweb stops when its time is up.
pub(super) fn stop_hearts(
    mut commands: Commands,
    time: Res<Time>,
    mut deaths: MessageWriter<Died>,
    mut hearts: Query<(Entity, &Mortal, &mut HeartFailure)>,
) {
    for (body, mortal, mut heart) in &mut hearts {
        if heart.0.tick(time.delta()).just_finished() {
            commands.entity(body).remove::<HeartFailure>();
            deaths.write(Died(mortal.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stalker_who_died_otherwise_wakes_with_a_sound_heart() {
        let mut world = World::new();
        world.init_resource::<Messages<Respawn>>();
        let stalker = world
            .spawn(HeartFailure(Timer::from_seconds(1.0, TimerMode::Once)))
            .id();
        world.write_message(Respawn);
        world
            .run_system_cached(heal_on_respawn)
            .expect("the system runs");
        world.flush();
        assert!(!world.entity(stalker).contains::<HeartFailure>());
    }

    /// A world with one anomaly of `kind` at the origin, ready to judge.
    fn zone_with(kind: AnomalyKind) -> World {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.init_resource::<super::super::ZoneRun>();
        world.init_resource::<Messages<Died>>();
        world.spawn((
            Anomaly { kind, index: 0 },
            Cycle::default(),
            GlobalTransform::default(),
        ));
        world
    }

    fn arthur_at(world: &mut World, x: f32, gait: Gait) -> Entity {
        world
            .spawn((
                Mortal(Who::Arthur),
                Stride(gait),
                Transform::from_xyz(x, 0.0, 0.0),
            ))
            .id()
    }

    /// Judges for `seconds` in tenths, and returns who died.
    fn judge_for(world: &mut World, seconds: f32) -> Vec<Who> {
        for _ in 0..(seconds * 10.0).round() as usize {
            world
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(100));
            world
                .run_system_cached(trigger_anomalies)
                .expect("the system runs");
            world.flush();
        }
        world
            .resource_mut::<Messages<Died>>()
            .drain()
            .map(|Died(who)| who)
            .collect()
    }

    #[test]
    fn a_companion_walking_into_a_bald_dies_by_name() {
        let mut world = zone_with(AnomalyKind::MosquitoBald);
        arthur_at(&mut world, 1.0, Gait::Walk);
        assert_eq!(judge_for(&mut world, 0.1), vec![Who::Arthur]);
        let found = world
            .query_filtered::<(), (With<Anomaly>, With<Found>)>()
            .iter(&world)
            .count();
        assert_eq!(found, 1, "the bald gave itself away");
    }

    #[test]
    fn two_bodies_in_one_bald_die_once() {
        let mut world = zone_with(AnomalyKind::MosquitoBald);
        arthur_at(&mut world, 1.0, Gait::Walk);
        world.spawn((Player::default(), Transform::from_xyz(-1.0, 0.0, 0.0)));
        assert_eq!(judge_for(&mut world, 0.1).len(), 1);
    }

    #[test]
    fn heat_exposure_counts_per_body() {
        let mut world = zone_with(AnomalyKind::HeatPatch);
        arthur_at(&mut world, 3.0, Gait::Idle);
        world.spawn((Player::default(), Transform::from_xyz(-3.0, 0.0, 0.0)));
        // Together 3 s of scorching, each 1.5 s: short of `SCORCH_LIMIT`.
        assert!(judge_for(&mut world, 1.5).is_empty());
    }

    #[test]
    fn a_spared_body_walks_through() {
        let mut world = zone_with(AnomalyKind::MeatGrinder);
        let arthur = arthur_at(&mut world, 0.5, Gait::Walk);
        world.entity_mut(arthur).insert(Spared);
        assert!(judge_for(&mut world, 0.5).is_empty());
    }

    fn standing(at: Vec2) -> Victim {
        Victim {
            offset: at,
            height: 0.0,
            moving: false,
            low: false,
            living: true,
        }
    }

    #[test]
    fn a_bald_crushes_anything_over_it_up_to_twenty_five_meters() {
        let calm = Phase::default();
        let bald = AnomalyKind::MosquitoBald;
        assert_eq!(effect(bald, calm, standing(Vec2::X)), Effect::Kill);
        let galosh = Victim {
            height: 5.0,
            living: false,
            moving: true,
            ..standing(Vec2::ZERO)
        };
        assert_eq!(effect(bald, calm, galosh), Effect::Kill);
        let high = Victim {
            height: 26.0,
            ..galosh
        };
        assert_eq!(effect(bald, calm, high), Effect::None);
        assert_eq!(effect(bald, calm, standing(Vec2::X * 5.0)), Effect::None);
    }

    #[test]
    fn a_grinder_takes_only_the_living_and_only_when_not_spent() {
        let grinder = AnomalyKind::MeatGrinder;
        let victim = standing(Vec2::ZERO);
        assert_eq!(effect(grinder, Phase::default(), victim), Effect::Kill);
        let spent = Phase {
            calm: true,
            ..default()
        };
        assert_eq!(effect(grinder, spent, victim), Effect::None);
        let empty = Victim {
            living: false,
            ..victim
        };
        assert_eq!(effect(grinder, Phase::default(), empty), Effect::None);
    }

    #[test]
    fn lying_flat_saves_the_stalker_from_a_bolt() {
        let striking = Phase {
            striking: true,
            ..default()
        };
        let lightning = AnomalyKind::Lightning;
        let standing = standing(Vec2::Y);
        assert_eq!(effect(lightning, Phase::default(), standing), Effect::None);
        assert_eq!(effect(lightning, striking, standing), Effect::Kill);
        let flat = Victim {
            low: true,
            ..standing
        };
        assert_eq!(effect(lightning, striking, flat), Effect::None);
    }

    #[test]
    fn the_shimmer_takes_only_what_moves() {
        let shimmer = AnomalyKind::CrawlingShimmer;
        let still = standing(Vec2::X * 2.0);
        assert_eq!(effect(shimmer, Phase::default(), still), Effect::None);
        let walking = Victim {
            moving: true,
            ..still
        };
        assert_eq!(effect(shimmer, Phase::default(), walking), Effect::Kill);
    }

    #[test]
    fn harmless_anomalies_harm_no_one_and_the_cobweb_only_touches() {
        let anyone = standing(Vec2::ZERO);
        for kind in [AnomalyKind::BurningFluff, AnomalyKind::Shadow] {
            assert_eq!(effect(kind, Phase::default(), anyone), Effect::None);
        }
        let web = effect(AnomalyKind::SilverCobweb, Phase::default(), anyone);
        assert_eq!(web, Effect::Touch);
        let heat = effect(AnomalyKind::HeatPatch, Phase::default(), anyone);
        assert_eq!(heat, Effect::Scorch);
    }

    #[test]
    fn every_anomaly_lies_in_the_zone() {
        let terrain = Terrain::new();
        let all = placements(&terrain);
        assert!(
            all.iter()
                .all(|anomaly| crate::world::in_zone(anomaly.at.xz()))
        );
        // Every kind is somewhere.
        for kind in AnomalyKind::ALL {
            assert!(all.iter().any(|anomaly| anomaly.kind == kind), "{kind:?}");
        }
        // The bald guards the straight way from marker 27 to the Garage.
        let (last, _) = markers::marker(markers::MARKERS);
        let bald = all.last().expect("the Garage's bald");
        assert_eq!(bald.kind, AnomalyKind::MosquitoBald);
        assert!(bald.at.xz().distance(last) < 122.0);
    }

    #[test]
    fn a_ghost_whirls_then_lies_calm() {
        let mut cycle = Cycle::default();
        assert!(!phase(&cycle, 5.0).calm);
        cycle.calm_until = 20.0 + GHOST_PERIOD - GHOST_ACTIVE;
        assert!(phase(&cycle, 30.0).calm);
        assert!(!phase(&cycle, cycle.calm_until + 1.0).calm);
    }

    #[test]
    fn an_anomaly_missing_from_the_save_is_unfound() {
        let mut world = World::new();
        world.insert_resource(Discoveries::default());
        let hidden = world
            .spawn((
                Anomaly {
                    kind: AnomalyKind::MosquitoBald,
                    index: 7,
                },
                Found,
                Describe {
                    place: Place::Anomaly(AnomalyKind::MosquitoBald),
                    radius: 1.0,
                    height: 1.0,
                },
                KeepOut(Collider(AnomalyKind::MosquitoBald.keep_out())),
            ))
            .id();
        let plain = world
            .spawn((
                Anomaly {
                    kind: AnomalyKind::MeatGrinder,
                    index: 8,
                },
                Found,
            ))
            .id();
        // A first run settles the finds: one made this very frame is kept.
        world
            .run_system_cached(restore_discoveries)
            .expect("the system runs");
        world.resource_mut::<Discoveries>().set_changed();
        world
            .run_system_cached(restore_discoveries)
            .expect("the system runs");
        world.flush();
        let hidden = world.entity(hidden);
        assert!(!hidden.contains::<Found>());
        assert!(!hidden.contains::<Describe>());
        assert!(!hidden.contains::<KeepOut>());
        assert!(world.entity(plain).contains::<Found>());
    }
}
