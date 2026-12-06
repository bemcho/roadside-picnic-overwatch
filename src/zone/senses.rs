//! What the living sense of the anomalies: what each is doing now (`Stir`),
//! where it hushes birdsong and insects, where a Mutt whines and keeps out,
//! and, through `Senses`, every anomaly near a point with its stir. Wildlife
//! (`world/wildlife`) and sound (`audio/`) read the Zone only through here
//! and `field`.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

pub(crate) use super::anomalies::STRIKE_WARNING;
use super::anomalies::{
    Anomaly, AnomalyDischarged, AnomalyKind, Cycle, Effect, GRINDER_REST, Phase, STRIKE_FLASH,
    STRIKE_PERIOD, Sleep, Victim, effect, phase, wake,
};
use super::field::{AnomalyField, FieldHit};
use super::footprint::SizeClass;
use super::hulls::{HullEffect, machine_effect};
use super::tells::Drift;
pub(crate) use super::tells::{Bubble, Torn};
use crate::world::CreatureKind;

/// Seconds a merry ghost's whistle rises before it whirls.
pub(crate) const GHOST_RISE: f32 = 3.0;
/// Seconds after a bolt that the birds and insects stay hushed.
pub(crate) const STRUCK_HUSH: f32 = 5.0;

/// What an anomaly is doing, as the senses take it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Stir {
    /// Lying in wait, as it always does.
    Armed,
    /// A sleeper no living body has woken: nothing stirs yet.
    Dormant,
    /// A grinder that fed `ago` seconds ago, settling.
    Fed { ago: f32 },
    /// A ghost between whirls.
    Spent,
    /// A ghost that whirls in `left` seconds.
    Rising { left: f32 },
    /// A ghost whirling, a shimmer drifting.
    Active,
    /// A bolt's sparks, `left` seconds before it strikes.
    Warning { left: f32 },
    /// A bolt that struck `ago` seconds ago.
    Struck { ago: f32 },
}

/// What `kind` is doing at elapsed second `now`, by its clock, its sleep
/// and, for a shimmer, its drift.
pub(crate) fn stir(
    kind: AnomalyKind,
    cycle: &Cycle,
    sleep: Option<&Sleep>,
    drift: Option<&Drift>,
    now: f32,
) -> Stir {
    if sleep.is_some_and(|sleep| *sleep != Sleep::Awake) {
        return Stir::Dormant;
    }
    match kind {
        AnomalyKind::MeatGrinder if now < cycle.calm_until => Stir::Fed {
            ago: now - (cycle.calm_until - GRINDER_REST),
        },
        AnomalyKind::MerryGhost if now < cycle.calm_until => {
            let left = cycle.calm_until - now;
            if left <= GHOST_RISE {
                Stir::Rising { left }
            } else {
                Stir::Spent
            }
        }
        AnomalyKind::MerryGhost => Stir::Active,
        AnomalyKind::Lightning => {
            let left = cycle.next_strike - now;
            if left <= 0.0 {
                Stir::Struck { ago: -left }
            } else if left <= STRIKE_WARNING {
                Stir::Warning { left }
            } else {
                // `cycle_anomalies` sets the next strike a period after the
                // last one's flash ended.
                Stir::Struck {
                    ago: now - (cycle.next_strike - STRIKE_PERIOD - STRIKE_FLASH),
                }
            }
        }
        AnomalyKind::CrawlingShimmer if drift.is_some_and(|drift| drift.moving(now)) => {
            Stir::Active
        }
        _ => Stir::Armed,
    }
}

/// How far from its edge an anomaly hushes the birds and the insects, in
/// meters across the ground; 0 where it hushes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Hush {
    pub birds: f32,
    pub insects: f32,
}

/// Where `kind`, doing `stir`, hushes birdsong and insects: every kind
/// hushes the insects while it is not dormant, and only the grinder, the
/// bald and a bolt about to strike or just done hush the birds too.
pub(crate) fn hush(kind: AnomalyKind, stir: Stir) -> Hush {
    let both = |radius| Hush {
        birds: radius,
        insects: radius,
    };
    let insects = |radius| Hush {
        birds: 0.0,
        insects: radius,
    };
    match (kind, stir) {
        (_, Stir::Dormant) => Hush::default(),
        (AnomalyKind::MeatGrinder, _) => both(20.0),
        (AnomalyKind::MosquitoBald, _) => both(15.0),
        (AnomalyKind::Lightning, Stir::Warning { .. }) => both(30.0),
        (AnomalyKind::Lightning, Stir::Struck { ago }) if ago < STRUCK_HUSH => both(30.0),
        (AnomalyKind::WitchsJelly, _) => insects(8.0),
        (AnomalyKind::HeatPatch, _) => insects(12.0),
        (AnomalyKind::MerryGhost, _) => insects(12.0),
        (AnomalyKind::SilverCobweb, _) => insects(6.0),
        (AnomalyKind::BurningFluff, _) => insects(8.0),
        (AnomalyKind::Shadow, _) => insects(8.0),
        (AnomalyKind::CrawlingShimmer, _) => insects(10.0),
        _ => Hush::default(),
    }
}

/// Meters past an anomaly's hush over which a stem comes back to full.
pub(crate) const FADE: f32 = 6.0;
/// The widest hush (a bolt's), and its fade: nothing farther hushes.
const HUSH_REACH: f32 = 30.0 + FADE;

/// How loud the birdsong and the insects are at a point, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Quiet {
    pub birds: f32,
    pub insects: f32,
}

/// The birdsong and insects heard among anomalies of each kind, doing
/// each stir, each `across` meters from its edge: the quietest any of
/// them makes it. Silent inside a hush, full `FADE` meters beyond it.
pub(crate) fn quiet(near: impl IntoIterator<Item = (AnomalyKind, Stir, f32)>) -> Quiet {
    let fade = |across: f32, radius: f32| {
        if radius <= 0.0 {
            1.0
        } else {
            ((across - radius) / FADE).clamp(0.0, 1.0)
        }
    };
    near.into_iter().fold(
        Quiet {
            birds: 1.0,
            insects: 1.0,
        },
        |quiet, (kind, stir, across)| {
            let hush = hush(kind, stir);
            Quiet {
                birds: quiet.birds.min(fade(across, hush.birds)),
                insects: quiet.insects.min(fade(across, hush.insects)),
            }
        },
    )
}

/// How near its edge a Mutt starts to whine, and how near it will not step
/// unless it is chasing, in meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MuttSense {
    pub whine: f32,
    pub keep_out: f32,
}

/// What a Mutt senses of `kind` doing `stir`: nothing of a sleeper, nor of
/// the harmless or silent kinds.
pub(crate) fn mutt_sense(kind: AnomalyKind, stir: Stir) -> Option<MuttSense> {
    let (whine, keep_out) = match (kind, stir) {
        (_, Stir::Dormant) => return None,
        (AnomalyKind::MeatGrinder, _) => (15.0, 6.0),
        (AnomalyKind::MosquitoBald, _) => (10.0, 4.0),
        (AnomalyKind::Lightning, _) => (12.0, 5.0),
        (AnomalyKind::WitchsJelly, _) => (6.0, 2.0),
        (AnomalyKind::HeatPatch, _) => (8.0, 3.0),
        (AnomalyKind::MerryGhost, _) => (10.0, 4.0),
        _ => return None,
    };
    Some(MuttSense { whine, keep_out })
}

/// One anomaly as the senses take it from a point: where its edge is, what
/// it is doing now, and what it was doing a frame ago.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sensed {
    pub hit: FieldHit,
    pub stir: Stir,
    pub was: Stir,
    /// How big it is against its kind's usual (`Anomaly::variety`).
    pub variety: f32,
    /// Its size class, which sets how far its sounds carry.
    pub class: SizeClass,
}

/// Every anomaly with what it is doing, for what senses it.
#[derive(SystemParam)]
pub(crate) struct Senses<'w, 's> {
    time: Res<'w, Time>,
    field: AnomalyField<'w, 's>,
    states: Query<
        'w,
        's,
        (
            &'static Anomaly,
            &'static Cycle,
            Option<&'static Sleep>,
            Option<&'static Drift>,
        ),
    >,
}

impl Senses<'_, '_> {
    /// The footprints alone, as `effect` judges them.
    pub(crate) fn field(&self) -> &AnomalyField<'_, '_> {
        &self.field
    }

    /// How loud birdsong and insects are at `point`.
    pub(crate) fn quiet(&self, point: Vec3) -> Quiet {
        quiet(
            self.around(point, HUSH_REACH)
                .map(|near| (near.hit.kind, near.stir, near.hit.across)),
        )
    }

    /// The anomaly that takes a living animal standing at `point`, moving
    /// or still, as `effect` judges a body: a cobweb's touch and a heat
    /// patch's scorch leave an animal be. A jelly that would only soften a
    /// person's leg has an animal: it has no one to walk it out in time.
    pub(crate) fn takes(&self, point: Vec3, moving: bool) -> Option<FieldHit> {
        self.field.near(point, 0.0).find(|hit| {
            let Some((anomaly, phase)) = self.phase(hit) else {
                return false;
            };
            // Inside, as `near` found it: its height above the ground is moot.
            let victim = Victim {
                offset: hit.offset,
                height: 0.0,
                moving,
                low: false,
                living: true,
            };
            matches!(
                effect(anomaly.kind, anomaly.footprint(), phase, victim),
                Effect::Kill | Effect::Maim
            )
        })
    }

    /// The anomaly that wrecks one of the Zone's machines standing at
    /// `point`, judged as a hull (`hulls::machine_effect`).
    pub(crate) fn wrecks_machine(&self, point: Vec3) -> Option<FieldHit> {
        self.field.near(point, 0.0).find(|hit| {
            self.phase(hit).is_some_and(|(anomaly, phase)| {
                machine_effect(anomaly.kind, phase, hit.edge <= 0.0) != HullEffect::None
            })
        })
    }

    /// The anomaly `hit` found, and its phase now.
    fn phase(&self, hit: &FieldHit) -> Option<(&Anomaly, Phase)> {
        let (anomaly, cycle, sleep, _) = self.states.get(hit.entity).ok()?;
        let phase = Phase {
            dormant: sleep.is_some_and(|sleep| *sleep != Sleep::Awake),
            ..phase(cycle, self.time.elapsed_secs())
        };
        Some((anomaly, phase))
    }

    /// Every anomaly whose edge is within `distance` of `point` across the
    /// ground, with what it is doing.
    pub(crate) fn around(&self, point: Vec3, distance: f32) -> impl Iterator<Item = Sensed> {
        let now = self.time.elapsed_secs();
        let before = now - self.time.delta_secs();
        self.field.around(point, distance).filter_map(move |hit| {
            let (anomaly, cycle, sleep, drift) = self.states.get(hit.entity).ok()?;
            let stir_at = |t| stir(anomaly.kind, cycle, sleep, drift, t);
            Some(Sensed {
                hit,
                stir: stir_at(now),
                was: stir_at(before),
                variety: anomaly.variety(),
                class: SizeClass::of(anomaly.footprint()),
            })
        })
    }
}

/// An animal an anomaly took (`world/wildlife/victims.rs`): which anomaly,
/// which species, and where it lies. The remains log can keep it.
#[derive(Clone, Copy, Debug, Message)]
pub(crate) struct WildlifeTaken {
    /// The anomaly's row in `placements` (`Anomaly::index`).
    pub index: u16,
    pub kind: AnomalyKind,
    pub species: CreatureKind,
    pub at: Vec3,
}

/// An anomaly that took an animal fed as on any body: a grinder lies spent,
/// a woken sleeper sleeps again, and it goes off for the Zone to hear. It is
/// not marked found: the carcass is its tell.
pub(super) fn feed_on_wildlife(
    time: Res<Time>,
    mut taken: MessageReader<WildlifeTaken>,
    mut anomalies: Query<(&Anomaly, &mut Cycle, Option<&mut Sleep>)>,
    mut discharges: MessageWriter<AnomalyDischarged>,
) {
    let now = time.elapsed_secs();
    for meal in taken.read() {
        let Some((anomaly, mut cycle, sleep)) = anomalies
            .iter_mut()
            .find(|(anomaly, ..)| anomaly.index == meal.index)
        else {
            continue;
        };
        if anomaly.kind == AnomalyKind::MeatGrinder {
            cycle.calm_until = now + GRINDER_REST;
        }
        if let Some(mut sleep) = sleep {
            *sleep = wake(*sleep, false, true, now);
        }
        discharges.write(AnomalyDischarged {
            index: meal.index,
            kind: meal.kind,
            at: meal.at,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::world::CreatureKind;

    fn cycle(calm_until: f32, next_strike: f32) -> Cycle {
        Cycle {
            calm_until,
            next_strike,
        }
    }

    #[test]
    fn a_ghost_rises_for_three_seconds_whirls_then_lies_spent() {
        let ghost = |now| stir(AnomalyKind::MerryGhost, &cycle(100.0, 0.0), None, None, now);
        assert_eq!(ghost(90.0), Stir::Spent);
        assert_eq!(ghost(98.0), Stir::Rising { left: 2.0 });
        assert_eq!(ghost(100.0), Stir::Active);
    }

    #[test]
    fn a_bolt_warns_strikes_and_counts_the_seconds_since() {
        let bolt = |now| stir(AnomalyKind::Lightning, &cycle(0.0, 50.0), None, None, now);
        assert_eq!(bolt(49.0), Stir::Warning { left: 1.0 });
        assert_eq!(bolt(50.1), Stir::Struck { ago: 50.1 - 50.0 });
        // Rescheduled at the end of the flash: the last strike was 9.2 s before.
        let Stir::Struck { ago } = bolt(43.0) else {
            panic!("between strikes")
        };
        assert!((ago - 2.2).abs() < 1e-4, "{ago}");
    }

    #[test]
    fn a_grinder_settles_after_feeding_and_a_sleeper_does_nothing() {
        let fed = cycle(GRINDER_REST + 10.0, 0.0);
        let grinder = stir(AnomalyKind::MeatGrinder, &fed, None, None, 40.0);
        assert_eq!(grinder, Stir::Fed { ago: 30.0 });
        let armed = stir(
            AnomalyKind::MeatGrinder,
            &Cycle::default(),
            None,
            None,
            40.0,
        );
        assert_eq!(armed, Stir::Armed);
        let asleep = stir(
            AnomalyKind::MosquitoBald,
            &Cycle::default(),
            Some(&Sleep::Dormant),
            None,
            40.0,
        );
        assert_eq!(asleep, Stir::Dormant);
        assert_eq!(hush(AnomalyKind::MosquitoBald, asleep), Hush::default());
        assert_eq!(mutt_sense(AnomalyKind::MosquitoBald, asleep), None);
    }

    #[test]
    fn a_shimmer_stirs_only_while_it_drifts() {
        let shimmer = |drift: &Drift, now| {
            stir(
                AnomalyKind::CrawlingShimmer,
                &Cycle::default(),
                None,
                Some(drift),
                now,
            )
        };
        let resting = Drift::resting(Vec2::ZERO);
        assert_eq!(shimmer(&resting, 10.0), Stir::Armed);
        let sent = Drift::crossing(Vec2::ZERO, Vec2::X * 20.0, 10.0);
        assert_eq!(shimmer(&sent, 20.0), Stir::Active);
        assert_eq!(shimmer(&sent, 10_000.0), Stir::Armed, "stopped beyond");
    }

    /// A stir in which `kind` is up, and so not dormant.
    fn stirring(kind: AnomalyKind) -> Stir {
        match kind {
            AnomalyKind::Lightning => Stir::Warning { left: 1.0 },
            AnomalyKind::MerryGhost => Stir::Active,
            _ => Stir::Armed,
        }
    }

    #[test]
    // Every kind hushes the insects; only the kinds that always did hush
    // the birds, and a bolt only around its strike.
    fn every_kind_hushes_the_insects_and_some_the_birds_too() {
        let expected = [
            (AnomalyKind::MosquitoBald, 15.0),
            (AnomalyKind::MeatGrinder, 20.0),
            (AnomalyKind::WitchsJelly, 8.0),
            (AnomalyKind::BurningFluff, 8.0),
            (AnomalyKind::SilverCobweb, 6.0),
            (AnomalyKind::MerryGhost, 12.0),
            (AnomalyKind::Shadow, 8.0),
            (AnomalyKind::HeatPatch, 12.0),
            (AnomalyKind::CrawlingShimmer, 10.0),
            (AnomalyKind::Lightning, 30.0),
        ];
        for (kind, radius) in expected {
            let hush = hush(kind, stirring(kind));
            assert_eq!(hush.insects, radius, "{kind:?}");
            let birds = matches!(
                kind,
                AnomalyKind::MosquitoBald | AnomalyKind::MeatGrinder | AnomalyKind::Lightning
            );
            assert_eq!(hush.birds, if birds { radius } else { 0.0 }, "{kind:?}");
        }
        let bolt = AnomalyKind::Lightning;
        assert_eq!(hush(bolt, Stir::Struck { ago: 4.0 }).insects, 30.0);
        assert_eq!(hush(bolt, Stir::Struck { ago: 6.0 }), Hush::default());
    }

    #[test]
    // Silent out to its radius, half way back half a fade beyond, and full a
    // fade beyond, on whichever stem the kind hushes.
    fn every_hush_is_silent_inside_and_returns_over_the_fade() {
        for kind in AnomalyKind::ALL {
            let stir = stirring(kind);
            let hushed = hush(kind, stir);
            let at = |across: f32| quiet([(kind, stir, across)]);
            assert_eq!(at(hushed.insects).insects, 0.0, "{kind:?}");
            assert_eq!(at(hushed.insects + FADE * 0.5).insects, 0.5, "{kind:?}");
            assert_eq!(at(hushed.insects + FADE).insects, 1.0, "{kind:?}");
            if hushed.birds > 0.0 {
                assert_eq!(at(hushed.birds).birds, 0.0, "{kind:?}");
                assert_eq!(at(hushed.birds + FADE * 0.5).birds, 0.5, "{kind:?}");
                assert_eq!(at(hushed.birds + FADE).birds, 1.0, "{kind:?}");
            } else {
                assert_eq!(at(hushed.insects).birds, 1.0, "{kind:?}");
            }
        }
    }

    #[test]
    // `Senses::quiet` looks only `HUSH_REACH` across the ground, so a hush
    // whose radius plus fade ran past that would never be found at all.
    fn every_hush_lies_inside_the_senses_reach() {
        for kind in AnomalyKind::ALL {
            let hushed = hush(kind, stirring(kind));
            assert!(
                hushed.insects + FADE <= HUSH_REACH,
                "{kind:?}: {} + {FADE} past {HUSH_REACH}",
                hushed.insects
            );
            assert!(
                hushed.birds + FADE <= HUSH_REACH,
                "{kind:?}: {} + {FADE} past {HUSH_REACH}",
                hushed.birds
            );
        }
    }

    #[test]
    // A sleeper no body has woken stays undetected by ear: nothing it could
    // do once awake hushes anything yet.
    fn every_dormant_anomaly_hushes_nothing() {
        for kind in AnomalyKind::ALL {
            assert_eq!(hush(kind, Stir::Dormant), Hush::default(), "{kind:?}");
            assert_eq!(
                quiet([(kind, Stir::Dormant, 0.0)]),
                Quiet {
                    birds: 1.0,
                    insects: 1.0
                },
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_mutt_whines_wider_than_it_keeps_out() {
        for kind in AnomalyKind::ALL {
            if let Some(sense) = mutt_sense(kind, Stir::Armed) {
                assert!(sense.whine > sense.keep_out && sense.keep_out > 0.0);
            }
        }
        let grinder = mutt_sense(AnomalyKind::MeatGrinder, Stir::Armed);
        assert_eq!(
            grinder,
            Some(MuttSense {
                whine: 15.0,
                keep_out: 6.0
            })
        );
        assert_eq!(mutt_sense(AnomalyKind::Shadow, Stir::Armed), None);
    }

    #[test]
    // A grinder that takes an animal lies spent as after any meal, a woken
    // sleeper goes back to sleep, and each goes off once for the Zone.
    fn an_anomaly_that_takes_an_animal_feeds_and_goes_off() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .add_message::<WildlifeTaken>()
            .add_message::<AnomalyDischarged>()
            .add_systems(Update, feed_on_wildlife);
        let grinder = app
            .world_mut()
            .spawn((Anomaly::new(AnomalyKind::MeatGrinder, 3), Cycle::default()))
            .id();
        let jelly = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::WitchsJelly, 4),
                Cycle::default(),
                Sleep::Awake,
            ))
            .id();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs(10));
        for (index, kind) in [(3, AnomalyKind::MeatGrinder), (4, AnomalyKind::WitchsJelly)] {
            app.world_mut()
                .resource_mut::<Messages<WildlifeTaken>>()
                .write(WildlifeTaken {
                    index,
                    kind,
                    species: CreatureKind::Mutt,
                    at: Vec3::ZERO,
                });
        }
        app.update();
        let cycle = app.world().get::<Cycle>(grinder).unwrap();
        assert_eq!(cycle.calm_until, 10.0 + GRINDER_REST);
        assert_eq!(app.world().get::<Sleep>(jelly), Some(&Sleep::Dormant));
        let went_off: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<AnomalyDischarged>>()
            .drain()
            .map(|discharge| discharge.index)
            .collect();
        assert_eq!(went_off, [3, 4]);
    }
}
