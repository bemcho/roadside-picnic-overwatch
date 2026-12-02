//! The Zone's ambience in three stems, each a loop of its own: the base
//! (the drone and the far-off moans and pings), the birds, and the
//! insects. The birds and the insects fall silent near the anomalies that
//! hush them (`zone::senses::hush`), over `FADE` meters, easing over about a
//! second; the insects buzz by day only. Going indoors fades all three stems.

use bevy::audio::{AudioSink, AudioSinkPlayback, SpatialListener, Volume};
use bevy::prelude::*;

use crate::player::PlayerCamera;
use crate::world::{Indoors, WorldClock};
use crate::zone::senses::{Quiet, Senses};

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
/// ear and, for the insects, the daylight. It runs while paused too, as the
/// ambience plays on.
pub(super) fn sync_ambience_stems(
    time: Res<Time>,
    clock: Option<Res<WorldClock>>,
    senses: Senses,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    interior: Query<(), (With<Indoors>, With<PlayerCamera>)>,
    mut layers: Query<(&mut Layer, Option<&mut AudioSink>)>,
) {
    let quiet = listener.single().map_or(
        Quiet {
            birds: 1.0,
            insects: 1.0,
        },
        |ear| senses.quiet(ear.translation()),
    );
    let day = clock.map_or(1.0, |clock| clock.daylight());
    let dt = time.delta_secs();
    for (mut layer, sink) in &mut layers {
        let target = if interior.is_empty() {
            match layer.stem {
                Stem::Base => 1.0,
                Stem::Birds => quiet.birds,
                Stem::Insects => quiet.insects * day,
            }
        } else {
            0.0
        };
        layer.gain = ease(layer.gain, target, dt);
        if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(layer.gain));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::audio::PlaybackSettings;

    use super::*;
    use crate::zone::senses::{FADE, Stir, quiet};
    use crate::zone::{Anomaly, AnomalyKind, Cycle};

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
    // does, and each stem keeps to the kinds that hush it.
    fn every_hushing_anomaly_counts_and_only_for_its_own_stems() {
        let ghost_and_grinder = quiet([
            armed(AnomalyKind::MerryGhost, 1.0),
            armed(AnomalyKind::MeatGrinder, 18.0),
        ]);
        assert_eq!(
            ghost_and_grinder,
            Quiet {
                birds: 0.0,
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

    /// The three stems at a listener by a bald, at `hour`.
    fn stems_by_bald(hour: f32, across: f32) -> App {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(WorldClock::at(hour))
            .add_systems(Update, sync_ambience_stems);
        app.world_mut().spawn((
            Anomaly::new(AnomalyKind::MosquitoBald, 0),
            Cycle::default(),
            GlobalTransform::IDENTITY,
        ));
        let ear = Vec3::new(4.5 + across, 1.7, 0.0);
        app.world_mut().spawn((
            SpatialListener::default(),
            GlobalTransform::from_translation(ear),
        ));
        for stem in Stem::ALL {
            app.world_mut()
                .spawn((Layer::new(stem), PlaybackSettings::LOOP));
        }
        for _ in 0..60 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(100));
            app.update();
        }
        app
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
}
