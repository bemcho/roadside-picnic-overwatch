//! Vehicles judged by the anomalies (design 4, "Vehicles judged and
//! wrecked"): what an anomaly does to a hull, and, separately, to whoever
//! rides in it. A wrecked hull does not by itself kill its crew; each
//! occupant is judged at their own seat, behind the protection the hull
//! gives (a closed car is a Faraday cage, the open galosh is not).
//!
//! The two rules are pure (`hull_effect`, `occupant_effect`) so the whole
//! table is tested without a world. `judge_hulls` applies the hull rule to
//! the stalker's vehicles once per trigger and sends [`HullStruck`];
//! `trigger_anomalies` applies the occupant rule to the stalker at the wheel.

use std::collections::HashMap;

use bevy::prelude::*;

use super::anomalies::{Cycle, Effect, Found, Link, Phase, Sleep, Victim, effect, phase};
use super::field::{footprint_edge, footprint_offset};
use super::{Anomaly, AnomalyDischarged, AnomalyKind};
use crate::player::vehicle::{Carrier, Vehicle};
use crate::player::{Driving, Galosh, Player, Respawn};
use crate::save::LoadSave;
use crate::world::Slung;

/// How long a bolt stalls a closed hull's engine, in seconds (design 4).
pub(crate) const STALL: f32 = 10.0;
/// What a vehicle with burst tyres keeps of its speed (design 4).
const BURST_TYRES: f32 = 0.4;
/// How far a whirl shoves the car, at least and at most, in meters.
const SHOVE: (f32, f32) = (3.0, 6.0);
/// The deceleration a sliding car's tyres give it, in m/s² (the car's own
/// grip on flat ground: `MAX_GRIP_GRADE` times gravity).
const SLIDE_GRIP: f32 = 0.66 * 9.81;
/// Paint scorched by a bolt and by scalding ground: least and most.
const BOLT_SCORCH: (f32, f32) = (0.7, 1.0);
const HEAT_SCORCH: (f32, f32) = (0.4, 0.8);

/// What the anomalies have done to each of the stalker's vehicles; saved
/// (`damage` lines) and put back by a load. A hull without damage is intact.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Fleet {
    pub car: Condition,
    pub carrier: Condition,
    pub galosh: Condition,
}

impl Fleet {
    pub(crate) fn of(&self, hull: HullKind) -> &Condition {
        match hull {
            HullKind::Car => &self.car,
            HullKind::Carrier => &self.carrier,
            HullKind::Galosh => &self.galosh,
        }
    }

    pub(crate) fn of_mut(&mut self, hull: HullKind) -> &mut Condition {
        match hull {
            HullKind::Car => &mut self.car,
            HullKind::Carrier => &mut self.carrier,
            HullKind::Galosh => &mut self.galosh,
        }
    }
}

/// One hull's damage: wrecked for good, or still running with a stalled
/// engine, burst tyres or scorched paint.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Condition {
    /// Bent, sunk or overturned: a disabled placeholder until replaced.
    pub wrecked: bool,
    /// Seconds left of a bolt's stall.
    pub stall: f32,
    /// Tyres blistered or burst.
    pub tyres: bool,
    /// How scorched its paint is (0-1) and the blotches' seed.
    pub scorch: Option<(f32, u64)>,
}

impl Condition {
    pub(crate) fn intact(&self) -> bool {
        *self == Self::default()
    }

    /// What it keeps of its top speed: none while stalled or wrecked.
    pub(crate) fn speed_factor(&self) -> f32 {
        if self.wrecked || self.stall > 0.0 {
            0.0
        } else if self.tyres {
            BURST_TYRES
        } else {
            1.0
        }
    }

    /// Scorched to at least `amount`; a darker scorch keeps its blotches.
    fn scorch(&mut self, amount: f32, seed: u64) {
        if self.scorch.is_none_or(|(before, _)| before < amount) {
            self.scorch = Some((amount, seed));
        }
    }
}

/// The vehicles an anomaly can meet: the stalker's armored car, the
/// Institute's tracked carrier once the stalker has taken it, and the open
/// galosh. (The UN patrol and Harmont's traffic keep to Harmont's side of the
/// Perimeter, where there are no anomalies.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum HullKind {
    Car,
    Carrier,
    Galosh,
}

impl HullKind {
    #[cfg(test)]
    pub const ALL: [Self; 3] = [Self::Car, Self::Carrier, Self::Galosh];

    /// A closed hull shields its crew from a bolt, a whirl and the shimmer.
    pub(crate) fn closed(self) -> bool {
        !matches!(self, Self::Galosh)
    }

    /// How high its crew sits over the vehicle's origin, in meters: the car's
    /// and carrier's seats over their wheels and tracks, the galosh's deck
    /// over its keel.
    pub(crate) fn seat_height(self) -> f32 {
        match self {
            Self::Car => 1.0,
            Self::Carrier => 1.6,
            Self::Galosh => crate::player::DECK,
        }
    }

    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Car => "car",
            Self::Carrier => "carrier",
            Self::Galosh => "galosh",
        }
    }

    pub(crate) fn from_word(word: &str) -> Option<Self> {
        [Self::Car, Self::Carrier, Self::Galosh]
            .into_iter()
            .find(|hull| hull.word() == word)
    }
}

/// What an anomaly does to a hull.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HullEffect {
    None,
    /// Bent for good (bald, grinder) or sunk and stuck (jelly): the mesh
    /// deformation of `wreck.rs` runs and the vehicle is done.
    Wreck,
    /// The galosh in a whirl: thrown over, a wreck lying upside down.
    Flip,
    /// The car in a whirl: shoved a few meters and rocked, still drivable.
    Shove,
    /// The carrier in a whirl: its glass only.
    Glass,
    /// A bolt on a closed hull: the engine stalls, tyres burst, paint scorched.
    Strike,
    /// Scalding ground: tyres blister and burst, paint bubbles.
    Blister,
}

/// What `kind`, in `phase`, does to a hull of kind `hull` that stands in its
/// footprint (`inside`); `crewed` when a living occupant rides in it.
pub(crate) fn hull_effect(
    kind: AnomalyKind,
    hull: HullKind,
    phase: Phase,
    inside: bool,
    crewed: bool,
) -> HullEffect {
    if !inside || phase.dormant {
        return HullEffect::None;
    }
    let ground = hull != HullKind::Galosh;
    match kind {
        AnomalyKind::MosquitoBald => HullEffect::Wreck,
        AnomalyKind::MeatGrinder if crewed && !phase.calm => HullEffect::Wreck,
        // The galosh hovers over the colloid; wheels and tracks sink in it.
        AnomalyKind::WitchsJelly if ground => HullEffect::Wreck,
        AnomalyKind::MerryGhost if !phase.calm => match hull {
            HullKind::Car => HullEffect::Shove,
            HullKind::Carrier => HullEffect::Glass,
            HullKind::Galosh => HullEffect::Flip,
        },
        AnomalyKind::Lightning if phase.striking && hull.closed() => HullEffect::Strike,
        AnomalyKind::HeatPatch if ground => HullEffect::Blister,
        _ => HullEffect::None,
    }
}

/// What `kind` does to an occupant sitting at `victim` (their seat: the
/// vehicle's position raised by [`HullKind::seat_height`]) in a hull of kind
/// `hull`; `victim.moving` says whether the vehicle is under way.
pub(crate) fn occupant_effect(
    kind: AnomalyKind,
    radius: f32,
    phase: Phase,
    victim: Victim,
    hull: HullKind,
) -> Effect {
    let judged = match effect(kind, radius, phase, victim) {
        // A soft leg and a roll along the ground are for people on foot: a
        // whirl turns a crewed galosh over with its crew (the hull's `Flip`).
        Effect::Maim | Effect::Shove => Effect::None,
        judged => judged,
    };
    match kind {
        // The heat reaches only a crew that stops on it.
        AnomalyKind::HeatPatch if victim.moving => Effect::None,
        // Its threads hang in dim corners at a walker's height, not over a deck.
        AnomalyKind::SilverCobweb => Effect::None,
        // Only the bald's weight, the grinder and the colloid (whoever is
        // actually in it) reach through a closed hull.
        AnomalyKind::MosquitoBald | AnomalyKind::MeatGrinder | AnomalyKind::WitchsJelly => judged,
        AnomalyKind::HeatPatch => judged,
        _ if hull.closed() => Effect::None,
        _ => judged,
    }
}

/// An anomaly acted on one of the stalker's vehicles.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub(crate) struct HullStruck {
    pub vehicle: Entity,
    pub hull: HullKind,
    pub effect: HullEffect,
    pub kind: AnomalyKind,
    pub index: u16,
    /// The anomaly's center.
    pub center: Vec3,
    /// Fixed per encounter: how far a shove throws, how a wreck bends.
    pub seed: u64,
}

/// The stalker's vehicles the anomalies judge: the car, the galosh and the
/// carrier, not one already wrecked or hanging from the rescue helicopter.
type Hulls<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static GlobalTransform,
        AnyOf<(&'static Vehicle, &'static Galosh, &'static Carrier)>,
    ),
    (Without<super::wreckage::Wrecked>, Without<Slung>),
>;

/// What the hulls' watch reads of each anomaly.
type Watched<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Anomaly,
        &'static GlobalTransform,
        &'static Cycle,
        Option<&'static Link>,
        Option<&'static Sleep>,
    ),
>;

/// A vehicle's kind, and whether it is under way, as the rules read it.
pub(crate) fn hull_of(
    (car, galosh, carrier): (Option<&Vehicle>, Option<&Galosh>, Option<&Carrier>),
) -> Option<(HullKind, bool)> {
    match (car, galosh, carrier) {
        (Some(car), ..) => Some((HullKind::Car, car.under_way())),
        (_, Some(galosh), _) => Some((HullKind::Galosh, galosh.under_way)),
        // The carrier answers only once it is the stalker's: on its
        // expeditions it keeps to the Institute's road.
        (.., Some(carrier)) if carrier.left_at().is_some() => {
            Some((HullKind::Carrier, carrier.under_way()))
        }
        _ => None,
    }
}

/// Judges the stalker's vehicles against every anomaly whose footprint holds
/// them: each anomaly acts on a hull once, when it starts to (the hull
/// drives in, a whirl rises, a bolt strikes), and again only after it has
/// let go. A discharge is reported here unless the occupant's death already
/// reports it (`trigger_anomalies`), or the bolt's own strike does.
#[allow(clippy::too_many_arguments)]
pub(super) fn judge_hulls(
    mut commands: Commands,
    time: Res<Time>,
    (mut loads, mut respawns): (MessageReader<LoadSave>, MessageReader<Respawn>),
    drivers: Query<&Driving, With<Player>>,
    hulls: Hulls,
    anomalies: Watched,
    (mut struck, mut discharges): (MessageWriter<HullStruck>, MessageWriter<AnomalyDischarged>),
    mut acting: Local<HashMap<Entity, Vec<u16>>>,
) {
    // The bodies are being brought home: judge nothing where they fell.
    if loads.read().count() + respawns.read().count() > 0 {
        acting.clear();
        return;
    }
    let now = time.elapsed_secs();
    let crewed = drivers.single().ok().map(|driving| driving.0);
    acting.retain(|vehicle, _| hulls.contains(*vehicle));
    for (vehicle, pose, parts) in &hulls {
        let Some((hull, moving)) = hull_of(parts) else {
            continue;
        };
        let at = pose.translation();
        let crewed = crewed == Some(vehicle);
        let acting = acting.entry(vehicle).or_default();
        for (entity, anomaly, center, cycle, link, sleep) in &anomalies {
            let center = center.translation();
            let link = link.map(|link| link.0);
            let reach = |point: Vec3| {
                let (offset, height) = footprint_offset(center, link, point);
                let inside = footprint_edge(anomaly.radius, anomaly.kind.reach(), offset, height);
                (offset, height, inside < 0.0)
            };
            let (.., inside) = reach(at);
            let phase = Phase {
                dormant: sleep.is_some_and(|sleep| *sleep != Sleep::Awake),
                ..phase(cycle, now)
            };
            let hit = hull_effect(anomaly.kind, hull, phase, inside, crewed);
            let known = acting.contains(&anomaly.index);
            if hit == HullEffect::None {
                if known {
                    acting.retain(|index| *index != anomaly.index);
                }
                continue;
            }
            if known {
                continue;
            }
            acting.push(anomaly.index);
            let seed = encounter_seed(anomaly.index, at, now);
            struck.write(HullStruck {
                vehicle,
                hull,
                effect: hit,
                kind: anomaly.kind,
                index: anomaly.index,
                center,
                seed,
            });
            if matches!(hit, HullEffect::Wreck | HullEffect::Flip) {
                commands.entity(entity).insert(Found);
            }
            let (offset, height, _) = reach(at + Vec3::Y * hull.seat_height());
            let seat = Victim {
                offset,
                height,
                moving,
                low: false,
                living: true,
            };
            let killed = crewed
                && occupant_effect(anomaly.kind, anomaly.radius, phase, seat, hull) == Effect::Kill;
            if anomaly.kind != AnomalyKind::Lightning && !killed {
                discharges.write(AnomalyDischarged {
                    index: anomaly.index,
                    kind: anomaly.kind,
                    at,
                });
            }
        }
    }
}

/// A seed for one encounter: the anomaly, where the hull stood and when.
fn encounter_seed(index: u16, at: Vec3, now: f32) -> u64 {
    let bits = [at.x.to_bits(), at.z.to_bits(), now.to_bits()];
    bits.into_iter().fold(u64::from(index), |seed, bits| {
        crate::zone::wreck::mix(seed ^ u64::from(bits))
    })
}

/// The damage a hull takes that leaves it running: a bolt stalls it and
/// bursts its tyres, scalding ground blisters them, both scorch the paint,
/// and a whirl shoves the car aside. Wrecks are `wreckage.rs`'s.
pub(super) fn strike_hulls(
    mut struck: MessageReader<HullStruck>,
    mut fleet: ResMut<Fleet>,
    mut cars: Query<(&mut Vehicle, &GlobalTransform)>,
) {
    for hit in struck.read() {
        let fraction = crate::zone::wreck::unit(hit.seed);
        let lerp = |(least, most): (f32, f32)| least + (most - least) * fraction;
        let condition = fleet.of_mut(hit.hull);
        match hit.effect {
            HullEffect::Strike => {
                condition.stall = STALL;
                condition.tyres = true;
                condition.scorch(lerp(BOLT_SCORCH), hit.seed);
            }
            HullEffect::Blister => {
                condition.tyres = true;
                condition.scorch(lerp(HEAT_SCORCH), hit.seed);
            }
            HullEffect::Shove => {
                if let Ok((mut car, pose)) = cars.get_mut(hit.vehicle) {
                    car.shove(shove_velocity(pose.translation(), hit.center, lerp(SHOVE)));
                }
            }
            HullEffect::None | HullEffect::Glass | HullEffect::Wreck | HullEffect::Flip => {}
        }
    }
}

/// The ground velocity that slides a car at `at` `distance` meters straight
/// away from a whirl at `center` before its tyres stop it.
pub(crate) fn shove_velocity(at: Vec3, center: Vec3, distance: f32) -> Vec2 {
    let away = (at - center).xz().normalize_or(Vec2::X);
    away * (2.0 * SLIDE_GRIP * distance).sqrt()
}

/// Runs down a bolt's stall.
pub(super) fn tick_stalls(time: Res<Time>, mut fleet: ResMut<Fleet>) {
    let dt = time.delta_secs();
    for hull in [HullKind::Car, HullKind::Carrier, HullKind::Galosh] {
        if fleet.of(hull).stall > 0.0 {
            let condition = fleet.of_mut(hull);
            condition.stall = (condition.stall - dt).max(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTIVE: Phase = Phase {
        calm: false,
        striking: false,
        dormant: false,
    };
    const CALM: Phase = Phase {
        calm: true,
        ..ACTIVE
    };
    const STRIKING: Phase = Phase {
        striking: true,
        ..ACTIVE
    };

    /// An occupant at their seat in `hull`, over the anomaly's center.
    fn seated(hull: HullKind, moving: bool) -> Victim {
        Victim {
            offset: Vec2::new(0.5, 0.0),
            height: hull.seat_height(),
            moving,
            low: false,
            living: true,
        }
    }

    /// The hull rule for every kind against every hull, crewed, in the
    /// phase in which the kind acts (a bolt striking, the rest active).
    #[test]
    fn every_kind_treats_every_hull_by_the_table() {
        use AnomalyKind::*;
        use HullEffect as H;
        use HullKind::*;
        let table = [
            (MosquitoBald, [H::Wreck, H::Wreck, H::Wreck]),
            (MeatGrinder, [H::Wreck, H::Wreck, H::Wreck]),
            (WitchsJelly, [H::Wreck, H::Wreck, H::None]),
            (MerryGhost, [H::Shove, H::Glass, H::Flip]),
            (Lightning, [H::Strike, H::Strike, H::None]),
            (HeatPatch, [H::Blister, H::Blister, H::None]),
            (CrawlingShimmer, [H::None, H::None, H::None]),
            (BurningFluff, [H::None, H::None, H::None]),
            (SilverCobweb, [H::None, H::None, H::None]),
            (Shadow, [H::None, H::None, H::None]),
        ];
        assert_eq!(table.len(), AnomalyKind::ALL.len(), "every kind decided");
        for (kind, effects) in table {
            for (hull, expected) in [Car, Carrier, Galosh].into_iter().zip(effects) {
                let phase = if kind == Lightning { STRIKING } else { ACTIVE };
                assert_eq!(
                    hull_effect(kind, hull, phase, true, true),
                    expected,
                    "{kind:?} on the {hull:?}"
                );
            }
        }
    }

    #[test]
    fn nothing_happens_to_a_hull_outside_the_footprint_or_by_a_sleeper() {
        let dormant = Phase {
            dormant: true,
            ..STRIKING
        };
        for kind in AnomalyKind::ALL {
            for hull in HullKind::ALL {
                assert_eq!(
                    hull_effect(kind, hull, STRIKING, false, true),
                    HullEffect::None
                );
                assert_eq!(
                    hull_effect(kind, hull, dormant, true, true),
                    HullEffect::None
                );
            }
        }
    }

    #[test]
    // Canon: the grinder takes living things, so an empty hull rolls through
    // it; a spent one takes nothing.
    fn the_grinder_takes_a_hull_only_with_a_living_crew_and_not_while_spent() {
        for hull in HullKind::ALL {
            let grinder = AnomalyKind::MeatGrinder;
            assert_eq!(
                hull_effect(grinder, hull, ACTIVE, true, false),
                HullEffect::None
            );
            assert_eq!(
                hull_effect(grinder, hull, CALM, true, true),
                HullEffect::None
            );
        }
    }

    #[test]
    fn a_bald_crushes_an_empty_hull_too() {
        for hull in HullKind::ALL {
            let bald = AnomalyKind::MosquitoBald;
            assert_eq!(
                hull_effect(bald, hull, ACTIVE, true, false),
                HullEffect::Wreck
            );
        }
    }

    #[test]
    fn a_calm_ghost_and_a_bolt_between_strikes_leave_hulls_alone() {
        for hull in HullKind::ALL {
            let ghost = hull_effect(AnomalyKind::MerryGhost, hull, CALM, true, true);
            let bolt = hull_effect(AnomalyKind::Lightning, hull, ACTIVE, true, true);
            assert_eq!((ghost, bolt), (HullEffect::None, HullEffect::None));
        }
    }

    /// The occupant rule for every kind against every hull, stopped and
    /// under way, in the phase in which the kind acts.
    #[test]
    fn every_kind_judges_every_occupant_by_the_table() {
        use AnomalyKind::*;
        use Effect as E;
        // (kind, [car, carrier, galosh] stopped, the same under way)
        let table = [
            (MosquitoBald, [E::Kill; 3], [E::Kill; 3]),
            (MeatGrinder, [E::Kill; 3], [E::Kill; 3]),
            // The crew sits above the colloid.
            (WitchsJelly, [E::None; 3], [E::None; 3]),
            // A whirl kills on the open deck only.
            (
                MerryGhost,
                [E::None, E::None, E::Kill],
                [E::None, E::None, E::Kill],
            ),
            // A closed hull is a Faraday cage.
            (
                Lightning,
                [E::None, E::None, E::Kill],
                [E::None, E::None, E::Kill],
            ),
            // The heat reaches a crew that stops on it, not one driving on.
            (HeatPatch, [E::Scorch; 3], [E::None; 3]),
            // The shimmer takes a moving galosh's crew, as before.
            (CrawlingShimmer, [E::None; 3], [E::None, E::None, E::Kill]),
            (BurningFluff, [E::None; 3], [E::None; 3]),
            (SilverCobweb, [E::None; 3], [E::None; 3]),
            (Shadow, [E::None; 3], [E::None; 3]),
        ];
        assert_eq!(table.len(), AnomalyKind::ALL.len(), "every kind decided");
        for (kind, stopped, under_way) in table {
            let phase = if kind == Lightning { STRIKING } else { ACTIVE };
            for (moving, row) in [(false, stopped), (true, under_way)] {
                for (hull, expected) in HullKind::ALL.into_iter().zip(row) {
                    let victim = seated(hull, moving);
                    assert_eq!(
                        occupant_effect(kind, kind.radius(), phase, victim, hull),
                        expected,
                        "{kind:?} on the {hull:?}'s crew, moving: {moving}"
                    );
                }
            }
        }
    }

    #[test]
    // A wrecked hull alone kills nobody: an occupant whose seat is out of
    // the anomaly's reach lives, whatever the hull suffers.
    fn an_occupant_out_of_reach_survives_whatever_the_hull_suffers() {
        for kind in AnomalyKind::ALL {
            for hull in HullKind::ALL {
                let far = Victim {
                    offset: Vec2::new(kind.radius() + 0.5, 0.0),
                    ..seated(hull, false)
                };
                assert_eq!(
                    occupant_effect(kind, kind.radius(), STRIKING, far, hull),
                    Effect::None,
                    "{kind:?} reached past its edge into the {hull:?}"
                );
            }
        }
    }

    #[test]
    fn a_crew_lying_flat_on_the_galosh_is_spared_the_bolt() {
        let low = Victim {
            low: true,
            ..seated(HullKind::Galosh, false)
        };
        let bolt = AnomalyKind::Lightning;
        assert_eq!(
            occupant_effect(bolt, bolt.radius(), STRIKING, low, HullKind::Galosh),
            Effect::None
        );
    }

    #[test]
    fn a_whirl_flips_a_crewed_galosh_and_shoves_no_one_lying_on_its_deck() {
        let ghost = AnomalyKind::MerryGhost;
        let low = Victim {
            low: true,
            ..seated(HullKind::Galosh, false)
        };
        assert_eq!(
            occupant_effect(ghost, ghost.radius(), ACTIVE, low, HullKind::Galosh),
            Effect::None,
            "the crew goes over with the hull"
        );
        let flip = hull_effect(ghost, HullKind::Galosh, ACTIVE, true, true);
        assert_eq!(flip, HullEffect::Flip);
    }

    #[test]
    fn the_jelly_maims_walkers_and_never_a_rider_whatever_their_seat() {
        let jelly = AnomalyKind::WitchsJelly;
        // A seat down in the colloid, as low as a walker's feet.
        let sunk = |hull| Victim {
            height: 0.0,
            ..seated(hull, false)
        };
        for hull in HullKind::ALL {
            assert_eq!(
                occupant_effect(jelly, jelly.radius(), ACTIVE, sunk(hull), hull),
                Effect::None,
                "{hull:?}"
            );
        }
        let walker = sunk(HullKind::Car);
        assert_eq!(effect(jelly, jelly.radius(), ACTIVE, walker), Effect::Maim);
    }

    /// A Zone with one anomaly of `kind` at the origin and the stalker at
    /// the wheel of `hull` standing `x` meters east of it.
    fn zone_with(kind: AnomalyKind, hull: HullKind, x: f32) -> (World, Entity, Entity) {
        use crate::player::{Locomotion, Player};
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.init_resource::<super::super::ZoneRun>();
        world.init_resource::<Fleet>();
        world.init_resource::<Messages<crate::player::Died>>();
        world.init_resource::<Messages<AnomalyDischarged>>();
        world.init_resource::<Messages<HullStruck>>();
        world.init_resource::<Messages<Respawn>>();
        world.init_resource::<Messages<LoadSave>>();
        world.spawn((
            Anomaly::new(kind, 7),
            Cycle::default(),
            GlobalTransform::default(),
        ));
        let at = Transform::from_xyz(x, 0.0, 0.0);
        let vehicle = match hull {
            HullKind::Car => world.spawn((Vehicle::default(), at, GlobalTransform::from(at))),
            HullKind::Galosh => world.spawn((Galosh::default(), at, GlobalTransform::from(at))),
            HullKind::Carrier => {
                let mut carrier = Carrier::new();
                let mut pose = at;
                carrier.leave(
                    (Vec2::new(x, 0.0), 0.0),
                    &mut pose,
                    &crate::world::Terrain::new(),
                );
                world.spawn((carrier, at, GlobalTransform::from(at)))
            }
        }
        .id();
        let stalker = world
            .spawn((
                Player::default(),
                Locomotion::default(),
                at,
                Driving(vehicle),
            ))
            .id();
        (world, vehicle, stalker)
    }

    /// Runs the hulls' and the bodies' judges for `frames` tenths of a second.
    fn run(world: &mut World, frames: usize) {
        for _ in 0..frames {
            world
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(100));
            world.run_system_cached(judge_hulls).expect("judges hulls");
            world
                .run_system_cached(super::super::anomalies::trigger_anomalies)
                .expect("judges bodies");
            world
                .run_system_cached(strike_hulls)
                .expect("strikes hulls");
            world.flush();
        }
    }

    fn drained<M: Message>(world: &mut World) -> Vec<M> {
        world.resource_mut::<Messages<M>>().drain().collect()
    }

    #[test]
    // Standing in a bald for a second wrecks the car once, kills its driver
    // once, and reports one discharge: the death's.
    fn a_hull_in_a_footprint_is_struck_once_and_discharges_once() {
        let (mut world, car, stalker) = zone_with(AnomalyKind::MosquitoBald, HullKind::Car, 1.0);
        run(&mut world, 1);
        // The death splash stops the Zone; here the body is just taken away.
        world.entity_mut(stalker).despawn();
        run(&mut world, 9);
        let struck = drained::<HullStruck>(&mut world);
        assert_eq!(struck.len(), 1, "struck once: {struck:?}");
        assert_eq!(
            (struck[0].vehicle, struck[0].effect),
            (car, HullEffect::Wreck)
        );
        assert_eq!(drained::<crate::player::Died>(&mut world).len(), 1);
        assert_eq!(drained::<AnomalyDischarged>(&mut world).len(), 1);
    }

    #[test]
    // The colloid sinks the car but not its driver: the hull's own discharge
    // is the only one, and nobody dies.
    fn a_hull_taken_without_its_crew_discharges_on_its_own() {
        let (mut world, _, _) = zone_with(AnomalyKind::WitchsJelly, HullKind::Car, 0.5);
        run(&mut world, 10);
        assert_eq!(drained::<HullStruck>(&mut world).len(), 1);
        assert!(drained::<crate::player::Died>(&mut world).is_empty());
        assert_eq!(drained::<AnomalyDischarged>(&mut world).len(), 1);
    }

    #[test]
    // A Faraday cage: the bolt stalls the car for ten seconds, bursts its
    // tyres and scorches it; the driver lives. The bolt's own strike reports
    // its discharge (`cycle_anomalies`), so the hull adds none.
    fn a_bolt_on_a_closed_car_stalls_it_and_spares_its_driver() {
        let (mut world, _, _) = zone_with(AnomalyKind::Lightning, HullKind::Car, 1.0);
        // The first strike is due at once.
        run(&mut world, 1);
        assert_eq!(drained::<HullStruck>(&mut world).len(), 1);
        assert!(drained::<crate::player::Died>(&mut world).is_empty());
        assert!(drained::<AnomalyDischarged>(&mut world).is_empty());
        let car = world.resource::<Fleet>().car;
        assert_eq!(car.stall, STALL);
        assert!(car.tyres && car.scorch.is_some() && !car.wrecked);
        assert_eq!(car.speed_factor(), 0.0, "stalled");
        world.run_system_cached(tick_stalls).expect("ticks");
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(STALL));
        world.run_system_cached(tick_stalls).expect("ticks");
        let car = world.resource::<Fleet>().car;
        assert_eq!(car.stall, 0.0);
        assert_eq!(car.speed_factor(), BURST_TYRES, "running on burst tyres");
    }

    #[test]
    // Each strike is a new trigger: a stalled car left under the pole is
    // struck again.
    fn a_bolt_strikes_a_hull_again_at_its_next_strike() {
        let (mut world, _, _) = zone_with(AnomalyKind::Lightning, HullKind::Car, 1.0);
        let strike = |world: &mut World, at: f32| {
            for mut cycle in world.query::<&mut Cycle>().iter_mut(world) {
                cycle.next_strike = at;
            }
        };
        strike(&mut world, 0.05);
        run(&mut world, 3);
        strike(&mut world, 0.55);
        run(&mut world, 3);
        assert_eq!(drained::<HullStruck>(&mut world).len(), 2);
    }

    #[test]
    // Preserved from before vehicles were judged: the shimmer takes the crew
    // of a galosh under way and spares a still one, and leaves the hull be.
    fn the_shimmer_takes_a_moving_galosh_crew_and_spares_a_still_one() {
        for moving in [true, false] {
            let (mut world, galosh, _) =
                zone_with(AnomalyKind::CrawlingShimmer, HullKind::Galosh, 1.0);
            world.get_mut::<Galosh>(galosh).expect("galosh").under_way = moving;
            run(&mut world, 5);
            let died = drained::<crate::player::Died>(&mut world);
            assert_eq!(!died.is_empty(), moving, "moving: {moving}");
            assert!(drained::<HullStruck>(&mut world).is_empty());
        }
    }

    #[test]
    // A closed hull keeps the shimmer off, moving or not.
    fn the_shimmer_spares_the_crew_of_a_closed_hull() {
        for hull in [HullKind::Car, HullKind::Carrier] {
            let (mut world, ..) = zone_with(AnomalyKind::CrawlingShimmer, hull, 1.0);
            run(&mut world, 5);
            assert!(
                drained::<crate::player::Died>(&mut world).is_empty(),
                "{hull:?}"
            );
        }
    }

    #[test]
    // The grinder takes the living: an empty car rolls through it unharmed,
    // and the same car with its driver aboard is wrung, driver and all.
    fn the_grinder_wrings_a_crewed_car_and_lets_an_empty_one_pass() {
        let (mut world, _, stalker) = zone_with(AnomalyKind::MeatGrinder, HullKind::Car, 1.0);
        world.entity_mut(stalker).remove::<Driving>();
        world
            .get_mut::<Transform>(stalker)
            .expect("stalker")
            .translation
            .x = 30.0;
        run(&mut world, 5);
        assert!(
            drained::<HullStruck>(&mut world).is_empty(),
            "empty car taken"
        );
        let (mut world, ..) = zone_with(AnomalyKind::MeatGrinder, HullKind::Car, 1.0);
        run(&mut world, 5);
        let struck = drained::<HullStruck>(&mut world);
        assert_eq!(struck.len(), 1);
        assert_eq!(struck[0].effect, HullEffect::Wreck);
        assert_eq!(drained::<crate::player::Died>(&mut world).len(), 1);
    }

    #[test]
    fn a_whirl_shoves_the_car_straight_away_from_it() {
        let (mut world, car, _) = zone_with(AnomalyKind::MerryGhost, HullKind::Car, 1.0);
        run(&mut world, 1);
        assert!(drained::<crate::player::Died>(&mut world).is_empty());
        let velocity = shove_velocity(Vec3::X, Vec3::ZERO, SHOVE.0);
        assert!(velocity.x > 0.0 && velocity.y == 0.0);
        let thrown = (velocity.length_squared() / (2.0 * SLIDE_GRIP) - SHOVE.0).abs();
        assert!(thrown < 1e-4, "stops {thrown} m off");
        assert!(world.get::<Vehicle>(car).is_some());
    }

    #[test]
    fn hull_words_read_back() {
        for hull in HullKind::ALL {
            assert_eq!(HullKind::from_word(hull.word()), Some(hull));
        }
        assert_eq!(HullKind::from_word("patrol"), None);
    }
}
