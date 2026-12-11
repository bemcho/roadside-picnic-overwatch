//! Vehicles judged by the anomalies (design 4, "Vehicles judged and
//! wrecked"): what an anomaly does to a hull, and, separately, to whoever
//! rides in it. A wrecked hull does not by itself kill its crew; each
//! occupant is judged at their own seat, behind the protection the hull
//! gives (a closed car is a Faraday cage, the open galosh is not, though its
//! deck hovers clear of a heat patch's scalding ground, so heat spares it).
//!
//! The two rules are pure (`hull_effect`, `occupant_effect`) so the whole
//! table is tested without a world. `judge_hulls` applies the hull rule to
//! the stalker's vehicles once per trigger and sends [`HullStruck`];
//! `trigger_anomalies` applies the occupant rule to the stalker at the wheel
//! and the galosh's heat protection to the seated Chapter 1 crew.
//!
//! The occupant judge reads who rides what in the same frame it changes:
//! boarding and leaving (`interact_vehicle`) and the crew's seats
//! (`note_crew_seats`, before the walk) are ordered before it
//! (`anomalies::judge_bodies`) with the sync points Bevy inserts for their
//! deferred commands; `move_crew` moves transforms directly, so its edge
//! needs only the order.

use std::collections::HashMap;

use bevy::prelude::*;

use super::anomalies::{Cycle, Effect, Link, Phase, Sleep, Victim, effect, phase};
use super::field::{footprint_edge, footprint_offset};
use super::footprint::Footprint;
use super::{Anomaly, AnomalyDischarged, AnomalyKind};
use crate::player::vehicle::{Carrier, Vehicle};
use crate::player::{Driving, Galosh, Player, Respawn};
use crate::save::LoadSave;
use crate::world::Slung;

/// Which of the stalker's vehicles the anomalies have wrecked; saved
/// (`damage` lines) and put back by a load.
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

/// One hull's state: whole, or wrecked for good.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Condition {
    /// Bent, sunk, overturned or disabled: a placeholder until replaced.
    pub wrecked: bool,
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

/// What an anomaly does to a hull. Whatever an anomaly does to a hull at
/// all, it does for good: every taken hull is a saved wreck.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HullEffect {
    None,
    /// Done for where it stands: bent (bald, grinder), sunk (jelly), or
    /// disabled (a bolt's dead engine and tyres, tyres burst on scalding
    /// ground, the heavy carrier battered by a whirl).
    Wreck,
    /// Thrown over by a whirl (the car, the galosh): a wreck on its roof.
    Flip,
}

/// What `kind`, in `phase`, does to a hull of kind `hull` that stands in its
/// footprint (`inside`); `crewed` when a living occupant rides in it,
/// `moving` while it is under way.
pub(crate) fn hull_effect(
    kind: AnomalyKind,
    hull: HullKind,
    phase: Phase,
    inside: bool,
    (crewed, moving): (bool, bool),
) -> HullEffect {
    if !inside || phase.dormant {
        return HullEffect::None;
    }
    let ground = hull != HullKind::Galosh;
    match kind {
        // Nothing survives a thousand g, whatever it rides in.
        AnomalyKind::MosquitoBald => HullEffect::Wreck,
        AnomalyKind::MeatGrinder if crewed && !phase.calm => HullEffect::Wreck,
        // The galosh hovers over the colloid; wheels and tracks sink in it.
        AnomalyKind::WitchsJelly if ground => HullEffect::Wreck,
        AnomalyKind::MerryGhost if !phase.calm && hull == HullKind::Carrier => HullEffect::Wreck,
        AnomalyKind::MerryGhost if !phase.calm => HullEffect::Flip,
        AnomalyKind::Lightning if phase.striking && hull.closed() => HullEffect::Wreck,
        // Driven across, it only warms the tyres; stopped on, it bursts them.
        AnomalyKind::HeatPatch if ground && !moving => HullEffect::Wreck,
        _ => HullEffect::None,
    }
}

/// What `kind`, in `phase`, does to one of the Zone's machines (the mecha
/// stag and the walker drones) standing in its footprint: judged by the
/// hull rules as a closed, heavy ground hull like the carrier, its engine
/// its crew (so a grinder, which takes what moves of itself, wrings it) and
/// its feet on the ground at every step (so heat holds it as it holds a
/// stopped tyre). Whatever takes it wrecks it for good.
pub(crate) fn machine_effect(kind: AnomalyKind, phase: Phase, inside: bool) -> HullEffect {
    hull_effect(kind, HullKind::Carrier, phase, inside, (true, false))
}

/// Whether the wreck `kind` makes keeps its crew aboard: a hull sunk in the
/// colloid or stuck on scalding ground stays where it was taken, and whoever
/// is in it must get out (F) before the anomaly has them as it has someone
/// standing there. Every other wreck throws its crew out.
pub(crate) fn strands_crew(kind: AnomalyKind) -> bool {
    matches!(kind, AnomalyKind::WitchsJelly | AnomalyKind::HeatPatch)
}

/// What `kind` does to an occupant sitting at `victim` (their seat: the
/// vehicle's position raised by [`HullKind::seat_height`]) in a hull of kind
/// `hull`; `victim.moving` says whether the vehicle is under way.
pub(crate) fn occupant_effect(
    kind: AnomalyKind,
    footprint: impl Into<Footprint>,
    phase: Phase,
    victim: Victim,
    hull: HullKind,
) -> Effect {
    let judged = match effect(kind, footprint, phase, victim) {
        // A soft leg and a roll along the ground are for people on foot: a
        // whirl turns a crewed galosh over with its crew (the hull's `Flip`).
        Effect::Maim | Effect::Shove => Effect::None,
        judged => judged,
    };
    match kind {
        // The galosh's deck hovers over the scalding ground, moving or
        // standing: whoever rides it is unhurt, the stalker at its controls
        // and the Chapter 1 companions its seat marker holds (`ride: Some`
        // in `bodies`). A companion on foot in the patch scorches like anyone.
        AnomalyKind::HeatPatch if hull == HullKind::Galosh => Effect::None,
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
    /// Fixed per encounter: how its wreck bends.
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
        for (_, anomaly, center, cycle, link, sleep) in &anomalies {
            let center = center.translation();
            let link = link.map(|link| link.0);
            let reach = |point: Vec3| {
                let (offset, height) = footprint_offset(center, link, point);
                let inside =
                    footprint_edge(anomaly.footprint(), anomaly.kind.reach(), offset, height);
                (offset, height, inside < 0.0)
            };
            let (.., inside) = reach(at);
            let phase = Phase {
                dormant: sleep.is_some_and(|sleep| *sleep != Sleep::Awake),
                ..phase(cycle, now)
            };
            let hit = hull_effect(anomaly.kind, hull, phase, inside, (crewed, moving));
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
            let (offset, height, _) = reach(at + Vec3::Y * hull.seat_height());
            let seat = Victim {
                offset,
                height,
                moving,
                low: false,
                living: true,
            };
            let killed = crewed
                && occupant_effect(anomaly.kind, anomaly.footprint(), phase, seat, hull)
                    == Effect::Kill;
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
            // Thrown over on its roof; the heavy carrier is disabled in place.
            (MerryGhost, [H::Flip, H::Wreck, H::Flip]),
            // Engine and tyres gone: a closed hull is dead, its crew safe.
            (Lightning, [H::Wreck, H::Wreck, H::None]),
            // Tyres burst under a hull standing on it.
            (HeatPatch, [H::Wreck, H::Wreck, H::None]),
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
                    hull_effect(kind, hull, phase, true, (true, false)),
                    expected,
                    "{kind:?} on the {hull:?}"
                );
            }
        }
    }

    #[test]
    // A machine is judged as a hull: scrap flattened by a bald, sunk in
    // jelly, scorched by heat and a bolt, wrung by a grinder, battered by a
    // whirl; never outside, by a sleeper, a spent grinder or a calm ghost.
    fn a_machine_is_judged_as_a_hull() {
        use AnomalyKind::*;
        let wrecked = [
            MosquitoBald,
            MeatGrinder,
            WitchsJelly,
            MerryGhost,
            Lightning,
            HeatPatch,
        ];
        for kind in AnomalyKind::ALL {
            let phase = if kind == Lightning { STRIKING } else { ACTIVE };
            let expected = if wrecked.contains(&kind) {
                HullEffect::Wreck
            } else {
                HullEffect::None
            };
            assert_eq!(machine_effect(kind, phase, true), expected, "{kind:?}");
            assert_eq!(machine_effect(kind, phase, false), HullEffect::None);
            let dormant = Phase {
                dormant: true,
                ..phase
            };
            assert_eq!(machine_effect(kind, dormant, true), HullEffect::None);
        }
        assert_eq!(machine_effect(Lightning, ACTIVE, true), HullEffect::None);
        for kind in [MeatGrinder, MerryGhost] {
            assert_eq!(machine_effect(kind, CALM, true), HullEffect::None);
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
                    hull_effect(kind, hull, STRIKING, false, (true, false)),
                    HullEffect::None
                );
                assert_eq!(
                    hull_effect(kind, hull, dormant, true, (true, false)),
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
                hull_effect(grinder, hull, ACTIVE, true, (false, false)),
                HullEffect::None
            );
            assert_eq!(
                hull_effect(grinder, hull, CALM, true, (true, false)),
                HullEffect::None
            );
        }
    }

    #[test]
    // Nothing survives a thousand g: every hull, standing or under way,
    // crewed or empty, is crushed, and whoever rides in it dies.
    fn a_bald_leaves_nothing_alive_in_any_hull() {
        let bald = AnomalyKind::MosquitoBald;
        for hull in HullKind::ALL {
            for moving in [false, true] {
                for crewed in [false, true] {
                    assert_eq!(
                        hull_effect(bald, hull, ACTIVE, true, (crewed, moving)),
                        HullEffect::Wreck,
                        "{hull:?}, moving: {moving}, crewed: {crewed}"
                    );
                }
                let seat = seated(hull, moving);
                assert_eq!(
                    occupant_effect(bald, bald.radius(), ACTIVE, seat, hull),
                    Effect::Kill,
                    "the {hull:?}'s crew, moving: {moving}"
                );
            }
        }
    }

    #[test]
    // Driven across, scalding ground only warms the tyres; a ground hull
    // that stops on it has them burst for good. The galosh hovers over it.
    fn heat_takes_a_ground_hull_that_stops_on_it() {
        let heat = AnomalyKind::HeatPatch;
        for hull in HullKind::ALL {
            let (stopped, driven) = (
                hull_effect(heat, hull, ACTIVE, true, (true, false)),
                hull_effect(heat, hull, ACTIVE, true, (true, true)),
            );
            let expected = if hull.closed() {
                HullEffect::Wreck
            } else {
                HullEffect::None
            };
            assert_eq!((stopped, driven), (expected, HullEffect::None), "{hull:?}");
        }
    }

    #[test]
    // The galosh's deck hovers over scalding ground: its crew is unhurt
    // whether it stands or moves. A stopped car's or carrier's crew is still
    // judged, and so is a person on foot (also one who stepped off the galosh).
    fn heat_spares_the_galosh_crew_and_still_scorches_the_rest() {
        let heat = AnomalyKind::HeatPatch;
        let judge =
            |hull, moving| occupant_effect(heat, heat.radius(), ACTIVE, seated(hull, moving), hull);
        for moving in [false, true] {
            assert_eq!(judge(HullKind::Galosh, moving), Effect::None, "{moving}");
        }
        for hull in [HullKind::Car, HullKind::Carrier] {
            assert_eq!(judge(hull, false), Effect::Scorch, "{hull:?} stopped");
            assert_eq!(judge(hull, true), Effect::None, "{hull:?} moving");
        }
        let on_foot = Victim {
            height: 0.0,
            ..seated(HullKind::Car, false)
        };
        assert_eq!(
            effect(heat, heat.radius(), ACTIVE, on_foot),
            Effect::Scorch,
            "a person on foot"
        );
    }

    #[test]
    fn only_the_colloid_and_scalding_ground_keep_a_crew_aboard_their_wreck() {
        for kind in AnomalyKind::ALL {
            let strands = matches!(kind, AnomalyKind::WitchsJelly | AnomalyKind::HeatPatch);
            assert_eq!(strands_crew(kind), strands, "{kind:?}");
        }
    }

    #[test]
    fn a_calm_ghost_and_a_bolt_between_strikes_leave_hulls_alone() {
        for hull in HullKind::ALL {
            let ghost = hull_effect(AnomalyKind::MerryGhost, hull, CALM, true, (true, false));
            let bolt = hull_effect(AnomalyKind::Lightning, hull, ACTIVE, true, (true, false));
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
            // The heat reaches a crew that stops on it, not one driving on,
            // and never the galosh's, whose deck hovers over the ground.
            (HeatPatch, [E::Scorch, E::Scorch, E::None], [E::None; 3]),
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
        let flip = hull_effect(ghost, HullKind::Galosh, ACTIVE, true, (true, false));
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
    // A Faraday cage: the bolt kills the car (engine and tyres) for good and
    // spares its driver. The bolt's own strike reports its discharge
    // (`cycle_anomalies`), so the hull adds none.
    fn a_bolt_wrecks_a_closed_car_and_spares_its_driver() {
        let (mut world, car, _) = zone_with(AnomalyKind::Lightning, HullKind::Car, 1.0);
        // The first strike is due at once.
        run(&mut world, 1);
        let struck = drained::<HullStruck>(&mut world);
        assert_eq!(struck.len(), 1);
        assert_eq!(
            (struck[0].vehicle, struck[0].effect),
            (car, HullEffect::Wreck)
        );
        assert!(drained::<crate::player::Died>(&mut world).is_empty());
        assert!(drained::<AnomalyDischarged>(&mut world).is_empty());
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
    // The galosh's deck hovers over the patch: stopped on it well past the
    // 2.5 s scorch, its crew lives and its hull is left whole. The car, which
    // has its tyres burst, then scorches its driver aboard, as before.
    fn a_galosh_stopped_on_heat_spares_its_crew_and_a_car_does_not() {
        use crate::player::Who;

        let (mut world, ..) = zone_with(AnomalyKind::HeatPatch, HullKind::Galosh, 1.0);
        run(&mut world, 40);
        assert!(drained::<crate::player::Died>(&mut world).is_empty());
        assert!(drained::<HullStruck>(&mut world).is_empty());
        let (mut world, car, _) = zone_with(AnomalyKind::HeatPatch, HullKind::Car, 1.0);
        run(&mut world, 40);
        let struck = drained::<HullStruck>(&mut world);
        assert_eq!(
            struck.iter().map(|s| (s.vehicle, s.effect)).next(),
            Some((car, HullEffect::Wreck))
        );
        let deaths = drained::<crate::player::Died>(&mut world);
        assert!(
            !deaths.is_empty()
                && deaths
                    .iter()
                    .all(|death| (death.who, death.cause) == (Who::Stalker, heat_cause())),
            "the car's driver, scorched aboard the stopped hull: {deaths:?}"
        );
    }

    #[test]
    // Stepping off the galosh onto the patch is on foot again: it scorches.
    fn the_stalker_who_steps_off_the_galosh_onto_heat_scorches() {
        use crate::player::Who;

        let (mut world, _, stalker) = zone_with(AnomalyKind::HeatPatch, HullKind::Galosh, 1.0);
        world.entity_mut(stalker).remove::<Driving>();
        run(&mut world, 40);
        let deaths = drained::<crate::player::Died>(&mut world);
        assert!(
            !deaths.is_empty()
                && deaths
                    .iter()
                    .all(|death| (death.who, death.cause) == (Who::Stalker, heat_cause())),
            "the stalker on foot on the patch: {deaths:?}"
        );
    }

    #[test]
    fn seated_chapter_crew_survive_heat_until_they_step_off() {
        use crate::player::{Died, Mortal, Stride, Who};
        use crate::story::ChapterGaloshRider;

        let (mut world, ..) = zone_with(AnomalyKind::HeatPatch, HullKind::Galosh, 1.0);
        let crew = [(Who::Kirill, 1.0), (Who::Tender, -1.9)].map(|(who, z)| {
            world
                .spawn((
                    Mortal(who),
                    Stride::default(),
                    Transform::from_xyz(1.0, HullKind::Galosh.seat_height(), z),
                    ChapterGaloshRider,
                ))
                .id()
        });
        run(&mut world, 40);
        assert!(drained::<Died>(&mut world).is_empty());

        world.entity_mut(crew[0]).remove::<ChapterGaloshRider>();
        run(&mut world, 40);
        let deaths = drained::<Died>(&mut world);
        assert!(!deaths.is_empty());
        assert!(
            deaths
                .iter()
                .all(|death| (death.who, death.cause) == (Who::Kirill, heat_cause())),
            "only the companion who stepped off, scorched by the heat: {deaths:?}"
        );
    }

    /// The row the fixtures' one heat patch claims; `zone_with` and
    /// `riding_app` both put it in row 7, and a death's cause carries the row.
    const HEAT_ROW: u16 = 7;

    fn heat_cause() -> crate::player::Cause {
        crate::player::Cause::Anomaly {
            kind: AnomalyKind::HeatPatch,
            index: HEAT_ROW,
        }
    }

    /// A headless app over one heat patch at the hangar yard's berth (dry
    /// ground, on the map, so the galosh's door spots are reachable). It adds
    /// the body judge through `anomalies::judge_bodies`, the configuration the
    /// Zone plugin itself adds, so the test and the game cannot drift on its
    /// order. `riding_app` is the stalker's app; `riding_app_with_crew` adds
    /// the stage's crew for the tests that judge companions.
    struct Riding {
        app: App,
        stalker: Entity,
        galosh: Entity,
        /// Whether the crew's notes and walk are registered, which only the
        /// companions' tests need (`add_crew` refuses an app without them).
        crew_wired: bool,
        /// Every death the frames wrote: the app rotates its message buffers
        /// on every update, so a death is only readable for a frame or two.
        deaths: Vec<crate::player::Died>,
    }

    /// The stalker's app: `interact_vehicle` and the bodies' judge, and
    /// nothing else that could apply their commands. Both are the real
    /// systems, the judge in `judge_bodies`' production configuration, whose
    /// `.after(interact_vehicle)` edge Bevy's `AutoInsertApplyDeferredPass`
    /// turns into the sync point that lets the judge read this frame's
    /// boarding or leaving.
    ///
    /// The crew's chain is deliberately absent. `note_crew_seats` carries
    /// `Commands` too, so its own sync point (on the judge's
    /// `.after(note_crew_seats)` edge) would flush the vehicle's commands
    /// ahead of the judge, and a fixture that dropped the
    /// `.after(interact_vehicle)` edge would still pass. With only these two
    /// systems in `Update`, deleting that edge leaves the judge reading last
    /// frame's occupancy.
    fn riding_app(stage: crate::story::Stage) -> Riding {
        riding_app_with(stage, false)
    }

    /// The companions' app: the same, plus the stage's seat notes and the walk
    /// (`walk_systems`, which production runs after the stalker's boarding,
    /// its chain following `fly_galosh`) and `seat_crew`'s pose, for the tests
    /// that judge companions. A stalker-only claim must not use it: the crew
    /// chain syncs the judge for the reason above.
    fn riding_app_with_crew(stage: crate::story::Stage) -> Riding {
        riding_app_with(stage, true)
    }

    fn riding_app_with(stage: crate::story::Stage, crew: bool) -> Riding {
        use crate::player::Player;
        use crate::player::vehicle::Seat;
        use crate::story::{BERTH, Chapter, ChapterGalosh};

        let terrain = crate::world::Terrain::new();
        let ground = terrain.mesh_height_at(BERTH);
        let at = |x: f32| Vec3::new(BERTH.x + x, ground, BERTH.y);

        let mut app = App::new();
        app.add_message::<crate::player::Died>()
            .add_message::<AnomalyDischarged>()
            .add_message::<crate::player::Respawn>()
            .add_message::<crate::save::LoadSave>()
            .init_resource::<super::super::ZoneRun>()
            .insert_resource(Time::<()>::default())
            .insert_resource(terrain)
            .add_plugins(crate::player::controls::test_actions());
        let mut chapter = Chapter::starting(0.0);
        chapter.stage = stage;
        app.insert_resource(chapter);
        app.add_systems(
            Update,
            (
                crate::player::interact_vehicle,
                super::super::anomalies::judge_bodies(),
            ),
        );
        if crew {
            // Kirill is steered by `gt_npc` and steps where it sends him.
            app.add_plugins((bevy::transform::TransformPlugin, gt_npc::NpcPlugin::new()))
                .add_systems(
                    Update,
                    (
                        crate::story::crew::steer_systems(),
                        crate::story::crew::walk_systems().after(crate::player::interact_vehicle),
                    ),
                )
                .add_systems(PostUpdate, crate::story::crew::seat_crew);
        }

        let world = app.world_mut();
        world.spawn((
            Anomaly::new(AnomalyKind::HeatPatch, HEAT_ROW),
            Cycle::default(),
            GlobalTransform::from_translation(at(0.0)),
        ));
        let galosh = world
            .spawn((
                Galosh::default(),
                // The galosh's own footprint (`galosh::HALF_EXTENTS`) and deck.
                Seat::new(Vec2::new(1.0, 3.5), crate::player::DECK),
                ChapterGalosh,
                Transform::from_translation(at(1.0)),
                GlobalTransform::from_translation(at(1.0)),
            ))
            .id();
        let stalker = world
            .spawn((
                Player::default(),
                crate::player::vehicle::grounded_idle(),
                Transform::from_translation(at(1.0)),
                GlobalTransform::from_translation(at(1.0)),
                Visibility::Inherited,
            ))
            .id();
        Riding {
            app,
            stalker,
            galosh,
            crew_wired: crew,
            deaths: Vec::new(),
        }
    }

    impl Riding {
        /// The two companions where `spawn_crew` leaves them, on their feet at
        /// `crew::waiting_spot` beside the galosh: inside the fixture's patch,
        /// so the real stage systems have to save them or leave them to the
        /// heat. `note_crew_seats`, `steer_crew`, `move_crew` and `seat_crew` then move them
        /// as the stage says, from the first frame on; the test places nobody.
        fn add_crew(&mut self) -> (Entity, Entity) {
            assert!(
                self.crew_wired,
                "the companions' tests need `riding_app_with_crew`"
            );
            use crate::player::{Mortal, Stride, Who};
            use crate::story::BERTH;
            use crate::story::crew::{Kirill, Tender, Walker, kirill_steering};

            let ground = self
                .app
                .world()
                .resource::<crate::world::Terrain>()
                .mesh_height_at(BERTH);
            let mut spawn = |kirill: bool| {
                let beside = BERTH + Vec2::new(-2.6, if kirill { 1.2 } else { -1.4 });
                let pose = Transform::from_translation(beside.extend(ground).xzy());
                let mut member = self.app.world_mut().spawn((
                    Walker::default(),
                    Stride::default(),
                    pose,
                    GlobalTransform::from(pose),
                    Visibility::Inherited,
                ));
                if kirill {
                    member.insert((Kirill, Mortal(Who::Kirill), kirill_steering()));
                } else {
                    member.insert((Tender, Mortal(Who::Tender)));
                }
                member.id()
            };
            (spawn(true), spawn(false))
        }

        /// One tenth of a second of game time: a real frame (`Main` runs the
        /// sub-schedules, each applying the commands of its last systems), then
        /// whatever the very last of them left. Every death is kept as it is
        /// written: the app's message update rotates the buffers on each frame,
        /// so a death from an earlier frame would be gone by the assertion.
        fn frame(&mut self) {
            self.app
                .world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(100));
            self.app.update();
            self.app.world_mut().flush();
            self.deaths
                .extend(drained::<crate::player::Died>(self.app.world_mut()));
            // The next frame's input starts clean, as the input system leaves it.
            self.app
                .world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
        }

        fn frames(&mut self, count: usize) {
            for _ in 0..count {
                self.frame();
            }
        }

        fn press_f(&mut self) {
            self.app
                .world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyF);
        }

        /// Every death since the last call, in the order the frames wrote them.
        fn deaths(&mut self) -> Vec<crate::player::Died> {
            std::mem::take(&mut self.deaths)
        }

        fn scorched(&self, entity: Entity) -> Option<f32> {
            self.app
                .world()
                .get::<super::super::anomalies::Scorched>(entity)
                .map(|scorched| scorched.0)
        }
    }

    #[test]
    // B1: the judge reads the boarding the frame it happens. One frame short
    // of the 2.5 s scorch, a judge that still saw the stalker on foot would
    // kill them there; aboard, the deck spares them and the exposure cools.
    fn boarding_the_galosh_over_heat_is_judged_the_same_frame() {
        use super::super::anomalies::Scorched;
        use crate::player::Driving;
        use crate::story::Stage;

        let mut ride = riding_app(Stage::Briefing);
        ride.app
            .world_mut()
            .entity_mut(ride.stalker)
            .insert(Scorched(2.45));
        ride.press_f();
        ride.frame();
        assert!(
            ride.app.world().get::<Driving>(ride.stalker).is_some(),
            "the F did not board"
        );
        assert!(
            ride.deaths().is_empty(),
            "the judge killed the stalker on the boarding frame"
        );
        assert!(
            ride.scorched(ride.stalker)
                .is_none_or(|exposure| exposure < 2.45),
            "still judged on foot after boarding"
        );
        ride.frames(40);
        assert!(
            ride.deaths().is_empty(),
            "the deck spares its crew, standing or moving"
        );
    }

    #[test]
    // B1 the other way: stepping off is judged the frame it happens, so heat
    // starts to work on the stalker at once, and kills as it always has.
    fn leaving_the_galosh_over_heat_burns_from_the_same_frame() {
        use crate::player::{Driving, Who};
        use crate::story::Stage;

        let mut ride = riding_app(Stage::Briefing);
        ride.app
            .world_mut()
            .entity_mut(ride.stalker)
            .insert(Driving(ride.galosh));
        ride.frames(40);
        assert!(
            ride.deaths().is_empty(),
            "aboard the standing galosh over the patch"
        );
        ride.press_f();
        ride.frame();
        assert!(
            ride.app.world().get::<Driving>(ride.stalker).is_none(),
            "the F did not step off"
        );
        assert!(
            ride.scorched(ride.stalker)
                .is_some_and(|exposure| exposure > 0.0),
            "still judged aboard on the frame they stepped off"
        );
        ride.frames(40);
        let deaths = ride.deaths();
        assert_eq!(
            deaths
                .iter()
                .map(|death| (death.who, death.cause))
                .collect::<Vec<_>>(),
            [(Who::Stalker, heat_cause())],
            "an on-foot stalker on the patch scorches as before: {deaths:?}"
        );
    }

    #[test]
    // B2: the stage lets Kirill off the deck to walk, and the judge has to see
    // him on foot that frame, not the next.
    fn a_companion_who_walks_off_the_deck_scorches_the_same_frame() {
        use crate::player::Who;
        use crate::story::Stage;

        let mut ride = riding_app_with_crew(Stage::Landing);
        let (kirill, tender) = ride.add_crew();
        // Red at the controls, so only the companion who steps off is judged.
        ride.app
            .world_mut()
            .entity_mut(ride.stalker)
            .insert(crate::player::Driving(ride.galosh));
        ride.frames(2);
        assert!(
            ride.scorched(kirill).is_none(),
            "aboard the deck over the patch"
        );
        assert!(ride.scorched(tender).is_none(), "Tender sits it out astern");
        // The stage lets Kirill off the deck, to walk at Red's elbow.
        ride.app
            .world_mut()
            .resource_mut::<crate::story::Chapter>()
            .stage = Stage::Garage;
        ride.frame();
        assert!(
            ride.scorched(kirill).is_some(),
            "a walking companion still treated as seated"
        );
        assert!(
            ride.scorched(tender).is_none(),
            "Tender keeps the seat the stage left her"
        );
        assert!(ride.deaths().is_empty(), "far short of the scorch limit");
        assert!(
            ride.scorched(ride.stalker).is_none(),
            "the galosh still spares its stalker"
        );
        ride.frames(40);
        let deaths = ride.deaths();
        assert_eq!(
            deaths
                .iter()
                .map(|death| (death.who, death.cause))
                .collect::<Vec<_>>(),
            [(Who::Kirill, heat_cause())],
            "Kirill walks the patch on foot and scorches: {deaths:?}"
        );
    }

    #[test]
    // B2 the other way: a companion the stage seats is spared from that frame.
    // At the scorch limit on foot, a judge still reading them on foot kills
    // them there.
    fn a_companion_who_sits_is_spared_the_same_frame() {
        use crate::story::Stage;

        let mut ride = riding_app_with_crew(Stage::Garage);
        let (kirill, tender) = ride.add_crew();
        ride.app
            .world_mut()
            .entity_mut(kirill)
            .insert(super::super::anomalies::Scorched(2.45));
        ride.app
            .world_mut()
            .resource_mut::<crate::story::Chapter>()
            .stage = Stage::Return;
        ride.frame();
        assert!(
            ride.deaths().is_empty(),
            "seated for the frame, but still judged on foot"
        );
        assert!(
            ride.scorched(kirill)
                .is_some_and(|exposure| exposure < 2.45),
            "a seated companion's exposure cools, not grows"
        );
        assert!(
            ride.scorched(tender).is_none(),
            "Tender sits in the patch unhurt"
        );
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
    // A whirl throws the car over on its roof; its closed hull keeps the
    // driver alive.
    fn a_whirl_throws_the_car_over_and_spares_its_driver() {
        let (mut world, car, _) = zone_with(AnomalyKind::MerryGhost, HullKind::Car, 1.0);
        run(&mut world, 1);
        let struck = drained::<HullStruck>(&mut world);
        assert_eq!(struck.len(), 1);
        assert_eq!(
            (struck[0].vehicle, struck[0].effect),
            (car, HullEffect::Flip)
        );
        assert!(drained::<crate::player::Died>(&mut world).is_empty());
    }

    #[test]
    // Reported in a playtest on main: the car driven into the Garage's jelly
    // (row 9) and the bald barring its way (row 12) came through. Both are
    // always on watch (no sleeper waiting on a story beat), and the hulls'
    // judge reads no story state: at every stage of Chapter 1, unstarted to
    // done, the bald crushes the car and kills its driver, and the jelly
    // sinks it with the driver alive aboard (to get out: `escape_wrecks`).
    fn the_garage_jelly_and_barring_bald_take_the_car_at_every_stage() {
        use super::super::anomalies::{Temper, placements};
        use crate::story::{Chapter, Stage};
        let rows = placements(&crate::world::Terrain::new());
        for (row, kind, deaths) in [
            (9, AnomalyKind::WitchsJelly, 0),
            (12, AnomalyKind::MosquitoBald, 1),
        ] {
            let placement = &rows[row];
            assert_eq!(placement.kind, kind, "row {row}");
            assert!(placement.temper == Temper::Always, "row {row} sleeps");
            for stage in [Stage::Briefing, Stage::Bald, Stage::Garage, Stage::Done] {
                let (mut world, car, _) = zone_with(kind, HullKind::Car, 0.0);
                let mut chapter = Chapter::starting(0.0);
                chapter.stage = stage;
                world.insert_resource(chapter);
                let mut poses = world.query::<&mut GlobalTransform>();
                for mut pose in poses.iter_mut(&mut world) {
                    *pose = GlobalTransform::from_translation(pose.translation() + placement.at);
                }
                for mut anomaly in world.query::<&mut Anomaly>().iter_mut(&mut world) {
                    (anomaly.index, anomaly.radius) = (row as u16, placement.radius);
                    anomaly.shape = placement.shape;
                }
                run(&mut world, 1);
                let struck = drained::<HullStruck>(&mut world);
                let taken: Vec<_> = struck.iter().map(|hit| (hit.vehicle, hit.effect)).collect();
                assert_eq!(taken, [(car, HullEffect::Wreck)], "row {row}, {stage:?}");
                let died = drained::<crate::player::Died>(&mut world).len();
                assert_eq!(died, deaths, "row {row}, {stage:?}");
            }
        }
    }

    #[test]
    fn hull_words_read_back() {
        for hull in HullKind::ALL {
            assert_eq!(HullKind::from_word(hull.word()), Some(hull));
        }
        assert_eq!(HullKind::from_word("patrol"), None);
    }
}
