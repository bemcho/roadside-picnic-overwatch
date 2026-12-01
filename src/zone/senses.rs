//! What the living sense of the anomalies: what each is doing now (`Stir`),
//! where it hushes birdsong and insects, where a Mutt whines and keeps out,
//! and, through `Senses`, every anomaly near a point with its stir. Wildlife
//! (`world/wildlife`) and sound (`audio/`) read the Zone only through here
//! and `field`.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::anomalies::{
    Anomaly, AnomalyKind, Cycle, GRINDER_REST, STRIKE_FLASH, STRIKE_PERIOD, STRIKE_WARNING, Sleep,
};
use super::field::{AnomalyField, FieldHit};
use super::tells::Drift;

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

/// Where `kind`, doing `stir`, hushes birdsong and insects.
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
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "read by the Mutts (plan 05 task 2)")
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MuttSense {
    pub whine: f32,
    pub keep_out: f32,
}

/// What a Mutt senses of `kind` doing `stir`: nothing of a sleeper, nor of
/// the harmless or silent kinds.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "read by the Mutts (plan 05 task 2)")
)]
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
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn birds_and_insects_hush_by_kind_and_a_bolt_only_around_its_strike() {
        let armed = Stir::Armed;
        assert_eq!(hush(AnomalyKind::MeatGrinder, armed).birds, 20.0);
        assert_eq!(hush(AnomalyKind::MosquitoBald, armed).insects, 15.0);
        let jelly = hush(AnomalyKind::WitchsJelly, armed);
        assert_eq!((jelly.birds, jelly.insects), (0.0, 8.0));
        assert_eq!(hush(AnomalyKind::HeatPatch, armed).insects, 12.0);
        assert_eq!(hush(AnomalyKind::MerryGhost, Stir::Active), Hush::default());
        let bolt = AnomalyKind::Lightning;
        assert_eq!(hush(bolt, Stir::Warning { left: 1.0 }).birds, 30.0);
        assert_eq!(hush(bolt, Stir::Struck { ago: 4.0 }).birds, 30.0);
        assert_eq!(hush(bolt, Stir::Struck { ago: 6.0 }), Hush::default());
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
}
