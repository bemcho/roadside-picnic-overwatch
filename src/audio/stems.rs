//! The Zone's ambience in three stems, each a loop of its own: the base
//! (the drone and the far-off moans and pings), the birds, and the
//! insects. The birds and the insects fall silent near the anomalies that
//! hush them (`zone::senses::hush`), over `FADE` meters, easing over about a
//! second; the insects buzz by day only, and only in the Zone: they are
//! silent over the hangar yard and Harmont and rise across the Perimeter
//! (`world::zone_depth_gain`); the base plays everywhere. Going indoors fades
//! all three stems.

use bevy::audio::{AudioSink, AudioSinkPlayback, SpatialListener, Volume};
use bevy::prelude::*;
use gt_atmos::Atmos;

use crate::player::PlayerCamera;
use crate::world::{Indoors, WorldClock, zone_depth_gain};
use crate::zone::senses::{Quiet, Senses};

use super::{AMBIENCE, Volumes};

/// Seconds a stem takes to ease about two thirds of the way to its gain.
const SMOOTHING: f32 = 1.0;

/// The ambience's stems, in the order `Sounds::ambience` holds their loops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stem {
    Base,
    Birds,
    Insects,
}

impl Stem {
    pub(super) const ALL: [Self; 3] = [Self::Base, Self::Birds, Self::Insects];
}

/// A stem's loop, and its gain now.
#[derive(Component, Debug)]
pub(super) struct Layer {
    pub stem: Stem,
    pub gain: f32,
}

impl Layer {
    /// The insects start silent and come up by day; the others start full.
    pub(super) fn new(stem: Stem) -> Self {
        Self {
            stem,
            gain: if stem == Stem::Insects { 0.0 } else { 1.0 },
        }
    }
}

/// `gain` eased toward `target` over `dt` seconds.
fn ease(gain: f32, target: f32, dt: f32) -> f32 {
    gain + (target - gain) * (1.0 - (-dt / SMOOTHING).exp())
}

/// Sets each stem's gain from the anomalies hushing it at the listener's
/// ear, and for the insects the daylight and the place (`zone_depth_gain`:
/// they play only in the Zone). It runs while paused too, as the ambience
/// plays on.
pub(super) fn sync_ambience_stems(
    time: Res<Time>,
    (clock, atmos): (Option<Res<WorldClock>>, Res<Atmos>),
    senses: Senses,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    interior: Query<(), (With<Indoors>, With<PlayerCamera>)>,
    volumes: Volumes,
    mut layers: Query<(&mut Layer, Option<&mut AudioSink>)>,
) {
    let (quiet, place) = listener.single().map_or(
        // No ears yet: there is nowhere to measure the hush or the place
        // from, so the insects fail closed rather than play everywhere (the
        // loops are not spatial).
        (
            Quiet {
                birds: 1.0,
                insects: 1.0,
            },
            0.0,
        ),
        |ear| {
            let at = ear.translation();
            (senses.quiet(at), zone_depth_gain(at))
        },
    );
    let day = clock.map_or(1.0, |clock| atmos.daylight(&clock));
    let dt = time.delta_secs();
    let master = volumes.gain(AMBIENCE);
    for (mut layer, sink) in &mut layers {
        let target = if interior.is_empty() {
            match layer.stem {
                Stem::Base => 1.0,
                Stem::Birds => quiet.birds,
                // The hush, the night and the far side of the Perimeter
                // multiply: every factor is a gain in 0..=1, so the insects
                // are never louder than the quietest of them (two half gains
                // give a quarter).
                Stem::Insects => quiet.insects * day * place,
            }
        } else {
            0.0
        };
        layer.gain = ease(layer.gain, target, dt);
        if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(layer.gain * master));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::audio::PlaybackSettings;

    use super::*;
    use crate::zone::senses::{FADE, STRIKE_WARNING, Stir, quiet};
    use crate::zone::{Anomaly, AnomalyKind, Cycle, Sleep};

    #[test]
    fn the_outdoor_stems_fade_inside_and_return_after_the_cut() {
        let mut app = stems_by_bald(12.0, 60.0);
        assert!(gains(&mut app).into_iter().all(|gain| gain > 0.9));
        let camera = app
            .world_mut()
            .spawn((
                crate::player::PlayerCamera,
                crate::world::Indoors {
                    layer: 3,
                    ev100: 9.0,
                },
            ))
            .id();
        let settle = |app: &mut App| {
            for _ in 0..50 {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(Duration::from_millis(100));
                app.update();
            }
        };
        settle(&mut app);
        assert!(gains(&mut app).into_iter().all(|gain| gain < 0.02));
        app.world_mut()
            .entity_mut(camera)
            .remove::<crate::world::Indoors>();
        settle(&mut app);
        assert!(gains(&mut app).into_iter().all(|gain| gain > 0.9));
    }

    fn armed(kind: AnomalyKind, across: f32) -> (AnomalyKind, Stir, f32) {
        (kind, Stir::Armed, across)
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
    // Silent inside the radius, full a fade beyond it, half way in between.
    fn a_stem_is_silent_inside_its_radius_and_full_past_the_fade() {
        let at = |across| quiet([armed(AnomalyKind::MosquitoBald, across)]);
        assert_eq!(
            at(3.0),
            Quiet {
                birds: 0.0,
                insects: 0.0
            }
        );
        assert_eq!(
            at(15.0),
            Quiet {
                birds: 0.0,
                insects: 0.0
            }
        );
        assert_eq!(at(15.0 + FADE * 0.5).birds, 0.5);
        assert_eq!(
            at(15.0 + FADE),
            Quiet {
                birds: 1.0,
                insects: 1.0
            }
        );
        assert_eq!(
            at(40.0),
            Quiet {
                birds: 1.0,
                insects: 1.0
            }
        );
    }

    #[test]
    // A nearer anomaly that hushes nothing does not mask a farther one that
    // does, each stem keeps to the kinds that hush it, every kind but a
    // sleeper silences the insects at its edge, and a sleeper silences
    // nothing at all.
    fn every_hushing_anomaly_counts_and_only_for_its_own_stems() {
        let sleeper_and_grinder = quiet([
            (AnomalyKind::MerryGhost, Stir::Dormant, 1.0),
            armed(AnomalyKind::MeatGrinder, 18.0),
        ]);
        assert_eq!(
            sleeper_and_grinder,
            Quiet {
                birds: 0.0,
                insects: 0.0
            }
        );
        let ghost = quiet([(AnomalyKind::MerryGhost, Stir::Active, 2.0)]);
        assert_eq!(
            ghost,
            Quiet {
                birds: 1.0,
                insects: 0.0
            }
        );
        let jelly = quiet([armed(AnomalyKind::WitchsJelly, 2.0)]);
        assert_eq!(
            jelly,
            Quiet {
                birds: 1.0,
                insects: 0.0
            }
        );
        let quiet_bolt = quiet([(AnomalyKind::Lightning, Stir::Struck { ago: 8.0 }, 2.0)]);
        assert_eq!(
            quiet_bolt,
            Quiet {
                birds: 1.0,
                insects: 1.0
            }
        );
        let warning = [(AnomalyKind::Lightning, Stir::Warning { left: 1.0 }, 20.0)];
        assert_eq!(
            quiet(warning),
            Quiet {
                birds: 0.0,
                insects: 0.0
            }
        );
        for kind in AnomalyKind::ALL {
            let edge = quiet([(kind, stirring(kind), 0.0)]);
            assert_eq!(edge.insects, 0.0, "{kind:?}");
            let birds = matches!(
                kind,
                AnomalyKind::MosquitoBald | AnomalyKind::MeatGrinder | AnomalyKind::Lightning
            );
            assert_eq!(edge.birds, if birds { 0.0 } else { 1.0 }, "{kind:?}");
            assert_eq!(
                quiet([(kind, Stir::Dormant, 0.0)]),
                Quiet {
                    birds: 1.0,
                    insects: 1.0
                },
                "{kind:?} asleep"
            );
        }
    }

    #[test]
    fn a_stem_eases_to_its_target_over_about_a_second() {
        let mut gain = 1.0;
        for _ in 0..10 {
            gain = ease(gain, 0.0, 0.1);
        }
        assert!((gain - (-1.0f32).exp()).abs() < 1e-3, "{gain}");
        assert_eq!(ease(0.3, 0.3, 0.5), 0.3);
    }

    /// The three stems at a listener `across` meters past an anomaly's edge
    /// at `hour`, the anomaly on `cycle`; `sleep` makes it a sleeper.
    fn stems_by(
        kind: AnomalyKind,
        cycle: Cycle,
        hour: f32,
        across: f32,
        sleep: Option<Sleep>,
    ) -> App {
        let mut app = stems_at_ear(Vec3::new(kind.radius() + across, 1.7, 0.0), hour);
        {
            let mut anomaly =
                app.world_mut()
                    .spawn((Anomaly::new(kind, 0), cycle, GlobalTransform::IDENTITY));
            if let Some(sleep) = sleep {
                anomaly.insert(sleep);
            }
        }
        settle(&mut app);
        app
    }

    /// The three stems and a listener at `ear`, the clock at `hour`, not yet
    /// eased.
    fn stems_at_ear(ear: Vec3, hour: f32) -> App {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .init_resource::<gt_atmos::Atmos>()
            .insert_resource(WorldClock::at(hour))
            .add_systems(Update, sync_ambience_stems);
        app.world_mut().spawn((
            SpatialListener::default(),
            GlobalTransform::from_translation(ear),
        ));
        for stem in Stem::ALL {
            app.world_mut()
                .spawn((Layer::new(stem), PlaybackSettings::LOOP));
        }
        app
    }

    /// Six seconds, so the stems have all but settled on their gains.
    fn settle(app: &mut App) {
        for _ in 0..60 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(100));
            app.update();
        }
    }

    /// The three stems at a listener by a bald, at `hour`.
    fn stems_by_bald(hour: f32, across: f32) -> App {
        stems_by(
            AnomalyKind::MosquitoBald,
            Cycle::default(),
            hour,
            across,
            None,
        )
    }

    fn gains(app: &mut App) -> [f32; 3] {
        let world = app.world_mut();
        let mut layers = world.query::<&Layer>();
        let mut gains = [f32::NAN; 3];
        for layer in layers.iter(world) {
            gains[layer.stem as usize] = layer.gain;
        }
        gains
    }

    #[test]
    // By day the birds and insects hush by a bald while the drone plays
    // on; at night the insects are off whatever is near.
    fn the_birds_and_insects_hush_by_day_and_the_base_plays_on() {
        let [base, birds, insects] = gains(&mut stems_by_bald(12.0, 3.0));
        assert_eq!(base, 1.0);
        assert!(birds < 0.01 && insects < 0.01, "{birds} {insects}");
        let [base, birds, insects] = gains(&mut stems_by_bald(12.0, 40.0));
        assert_eq!(base, 1.0);
        assert!(birds > 0.99 && insects > 0.95, "{birds} {insects}");
        let [_, birds, insects] = gains(&mut stems_by_bald(0.5, 40.0));
        assert!(birds > 0.99 && insects < 0.01, "{birds} {insects}");
    }

    #[test]
    // Every kind silences the insects at the ear by day, the birds too only
    // where it hushes them, while the drone plays on; a sleeper no body has
    // woken hushes nothing at all.
    fn every_kind_hushes_the_insects_and_a_sleeper_hushes_nothing() {
        for kind in AnomalyKind::ALL {
            // A bolt warns at once and strikes 1.2 s in, hushing the whole run.
            let cycle = if kind == AnomalyKind::Lightning {
                Cycle {
                    calm_until: 0.0,
                    next_strike: STRIKE_WARNING * 0.8,
                }
            } else {
                Cycle::default()
            };
            let [base, birds, insects] = gains(&mut stems_by(kind, cycle, 12.0, 2.0, None));
            assert_eq!(base, 1.0, "{kind:?}");
            assert!(insects < 0.01, "{kind:?}: insects {insects}");
            let birds_too = matches!(
                kind,
                AnomalyKind::MosquitoBald | AnomalyKind::MeatGrinder | AnomalyKind::Lightning
            );
            assert_eq!(birds > 0.99, !birds_too, "{kind:?}: birds {birds}");
        }
        let [base, birds, insects] = gains(&mut stems_by(
            AnomalyKind::MosquitoBald,
            Cycle::default(),
            12.0,
            2.0,
            Some(Sleep::Dormant),
        ));
        assert_eq!(base, 1.0);
        assert!(birds > 0.99 && insects > 0.95, "{birds} {insects}");
    }

    #[test]
    // The insects play only inside the Zone: silent over the hangar yard
    // while the drone and the birds play on, as loud as ever deep in the
    // Zone; going indoors still fades every stem.
    fn the_insects_play_only_inside_the_zone() {
        // The hangar's berth, where the user stood: the safe side.
        let yard = Vec3::new(crate::world::SPAWN.0, 1.7, crate::world::SPAWN.1);
        let mut app = stems_at_ear(yard, 12.0);
        settle(&mut app);
        let [base, birds, insects] = gains(&mut app);
        assert_eq!(base, 1.0);
        assert!(birds > 0.99, "{birds}");
        assert!(insects < 0.01, "{insects}");
        // The Zone's middle, by day: the insects as loud as they were
        // before the gate.
        let zone = Vec3::new(-510.0, 1.7, 0.0);
        let mut app = stems_at_ear(zone, 12.0);
        settle(&mut app);
        let [base, birds, insects] = gains(&mut app);
        assert_eq!(base, 1.0);
        assert!(birds > 0.99, "{birds}");
        assert!(insects > 0.99, "{insects}");
        // Halfway through the fade (`ZONE_DEPTH_FADE` deep, the smoothstep's
        // middle) they are neither off nor full: the fade is a ramp, not a gate.
        let halfway = Vec3::new(
            crate::world::PERIMETER_X - crate::world::ZONE_DEPTH_FADE / 2.0,
            1.7,
            0.0,
        );
        let mut app = stems_at_ear(halfway, 12.0);
        settle(&mut app);
        let insects = gains(&mut app)[2];
        assert!((0.35..0.65).contains(&insects), "{insects}");
        // And still off there at night.
        let mut app = stems_at_ear(zone, 0.5);
        settle(&mut app);
        assert!(gains(&mut app)[2] < 0.01);
        // Indoors still fades all three, wherever the ear is.
        let mut app = stems_at_ear(yard, 12.0);
        app.world_mut().spawn((
            crate::player::PlayerCamera,
            crate::world::Indoors {
                layer: 3,
                ev100: 9.0,
            },
        ));
        settle(&mut app);
        assert!(gains(&mut app).into_iter().all(|gain| gain < 0.02));
    }
}
