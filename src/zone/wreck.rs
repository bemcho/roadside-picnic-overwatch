//! Which bend each anomaly kind gives a hull, on `gt_vfx`'s bends. An [`Encounter`] is where it
//! met the hull, fixed by its seed so a load bends the same way.

use bevy::prelude::*;
use gt_vfx::unit;

use super::AnomalyKind;

#[cfg(test)]
pub(crate) use gt_vfx::deformed_mesh;
pub(crate) use gt_vfx::{Deformation, Footprint, VertexData, mix};

/// A vehicle's local box: `gt_vfx`'s `Bounds`.
pub(crate) type Hull = gt_vfx::Bounds;

/// How far the jelly settles a hull, in meters (design 4).
const SETTLE: f32 = 0.5;
/// A grinder wrings a hull this many turns, at least and at most (design 4).
const MIN_TURNS: f32 = 1.0;
const MAX_TURNS: f32 = 1.5;

/// Where an anomaly met a hull, in the hull's local space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Encounter {
    pub hull: Hull,
    /// The anomaly's center on the ground plane (local x, z).
    pub center: Vec2,
    /// The anomaly's own radius (its baked footprint's; a bald's is round).
    pub radius: f32,
    /// The wheel that entered it, for the jelly.
    pub wheel: Vec3,
    /// Fixed per wreck, so it bends the same way on every load.
    pub seed: u64,
}

/// What this anomaly kind does to a hull's mesh, if anything. The match
/// has no catch-all, so a new kind has to be decided here.
pub(crate) fn choose(kind: AnomalyKind, at: &Encounter) -> Option<Deformation> {
    let severity = unit(mix(at.seed));
    match kind {
        AnomalyKind::MosquitoBald => Some(Deformation::Squash {
            footprint: Footprint {
                center: at.center,
                radius: at.radius,
            },
            top: at.hull.max.y,
            ground: at.hull.min.y,
        }),
        AnomalyKind::MeatGrinder => Some(Deformation::wring(
            at.hull,
            at.center,
            lerp(MIN_TURNS, MAX_TURNS, severity),
        )),
        AnomalyKind::WitchsJelly => Some(Deformation::Sag {
            center: at.wheel,
            depth: SETTLE,
        }),
        // Cars and galoshes flip rigidly; the grounded carrier is
        // twisted around its vertical axis, with the tracks held.
        AnomalyKind::MerryGhost => {
            let center = at.hull.center();
            let direction = if at.seed & 1 == 0 { 1.0 } else { -1.0 };
            Some(Deformation::Twist {
                origin: Vec3::new(center.x, at.hull.min.y, center.z),
                axis: Vec3::Y,
                len: at.hull.max.y - at.hull.min.y,
                turns: direction * lerp(0.10, 0.16, severity),
            })
        }
        AnomalyKind::Lightning => Some(Deformation::Scorch {
            amount: lerp(0.7, 1.0, severity),
            seed: at.seed,
        }),
        AnomalyKind::HeatPatch => Some(Deformation::Scorch {
            amount: lerp(0.4, 0.8, severity),
            seed: at.seed,
        }),
        AnomalyKind::BurningFluff
        | AnomalyKind::SilverCobweb
        | AnomalyKind::Shadow
        | AnomalyKind::CrawlingShimmer => None,
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hull() -> Hull {
        Hull {
            min: Vec3::new(-1.0, 0.0, -2.5),
            max: Vec3::new(1.0, 1.8, 2.5),
        }
    }

    fn encounter(seed: u64) -> Encounter {
        Encounter {
            hull: hull(),
            center: Vec2::new(0.0, 1.0),
            radius: AnomalyKind::MosquitoBald.radius(),
            wheel: Vec3::new(0.9, 0.35, 1.6),
            seed,
        }
    }

    #[test]
    fn a_grinder_wrings_one_to_one_and_a_half_turns() {
        let mut least = f32::MAX;
        let mut most = f32::MIN;
        for seed in 0..1000 {
            let Some(Deformation::Twist { turns, .. }) =
                choose(AnomalyKind::MeatGrinder, &encounter(seed))
            else {
                panic!("the grinder twists");
            };
            assert!((1.0..=1.5).contains(&turns), "{turns} turns");
            least = least.min(turns);
            most = most.max(turns);
        }
        assert!(least < 1.02 && most > 1.48, "seeds span {least}..{most}");
    }

    #[test]
    fn a_grinder_holds_the_end_farther_from_it() {
        let anchor = |center: Vec2, hull: Hull| {
            let at = Encounter {
                hull,
                center,
                ..encounter(3)
            };
            match choose(AnomalyKind::MeatGrinder, &at) {
                Some(Deformation::Twist {
                    origin, axis, len, ..
                }) => (origin, axis, len),
                other => panic!("expected a twist, got {other:?}"),
            }
        };
        let (origin, axis, len) = anchor(Vec2::new(0.0, 2.0), hull());
        assert_eq!(
            (origin, axis, len),
            (Vec3::new(0.0, 0.9, -2.5), Vec3::Z, 5.0)
        );
        let (origin, axis, _) = anchor(Vec2::new(0.0, -2.0), hull());
        assert_eq!((origin, axis), (Vec3::new(0.0, 0.9, 2.5), Vec3::NEG_Z));
        let wide = Hull {
            min: Vec3::new(-3.0, 0.0, -1.0),
            max: Vec3::new(3.0, 1.0, 1.0),
        };
        let (origin, axis, len) = anchor(Vec2::new(2.0, 0.0), wide);
        assert_eq!(
            (origin, axis, len),
            (Vec3::new(-3.0, 0.5, 0.0), Vec3::X, 6.0)
        );
    }

    #[test]
    fn each_kind_picks_its_own_routine() {
        let at = encounter(11);
        for kind in AnomalyKind::ALL {
            let picked = choose(kind, &at);
            match kind {
                AnomalyKind::MosquitoBald => assert_eq!(
                    picked,
                    Some(Deformation::Squash {
                        footprint: Footprint {
                            center: at.center,
                            radius: AnomalyKind::MosquitoBald.radius(),
                        },
                        top: 1.8,
                        ground: 0.0,
                    })
                ),
                AnomalyKind::MeatGrinder => {
                    assert!(matches!(picked, Some(Deformation::Twist { .. })))
                }
                AnomalyKind::WitchsJelly => assert_eq!(
                    picked,
                    Some(Deformation::Sag {
                        center: at.wheel,
                        depth: 0.5,
                    })
                ),
                AnomalyKind::Lightning | AnomalyKind::HeatPatch => {
                    let Some(Deformation::Scorch { amount, seed }) = picked else {
                        panic!("{kind:?} scorches");
                    };
                    assert!(amount > 0.0 && amount <= 1.0);
                    assert_eq!(seed, at.seed);
                }
                AnomalyKind::MerryGhost => {
                    let bend = picked.expect("the ghost bends a hull it cannot overturn");
                    let roof = at.hull.max;
                    assert!(
                        bend.apply(roof, 1.0).distance(roof) > 0.1,
                        "the battered hull is visibly bent"
                    );
                }
                AnomalyKind::BurningFluff
                | AnomalyKind::SilverCobweb
                | AnomalyKind::Shadow
                | AnomalyKind::CrawlingShimmer => assert_eq!(picked, None, "{kind:?}"),
            }
        }
    }

    #[test]
    fn the_same_seed_picks_the_same_wreck_and_others_differ() {
        for kind in AnomalyKind::ALL {
            assert_eq!(choose(kind, &encounter(42)), choose(kind, &encounter(42)));
        }
        let wrecks: Vec<_> = (0..50)
            .map(|seed| choose(AnomalyKind::MeatGrinder, &encounter(seed)))
            .collect();
        assert!(
            wrecks.iter().any(|w| *w != wrecks[0]),
            "seeds vary the wring"
        );
    }
}
