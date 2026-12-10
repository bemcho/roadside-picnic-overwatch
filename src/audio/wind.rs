//! The wind as it is heard. It is rare: the wind blows in spells of 30–60 s
//! a few minutes apart (`spell`), and only a gust of `world::Wind` (its
//! `gust`, 0 to 1, swelling and fading over 4–10 s) that falls in a spell is
//! heard. The plants bend and the coat swings in every gust. A heard gust
//! brings, as one-shots and never as a steady bed of noise (that sounded like
//! water): air bursts, cloth slapping (the stalker's coat in the open),
//! whistles, rustles and creaks, each in many variants.
//!
//! The one-shots and the scheduler that picks them are `gt_synth`'s
//! (`GustBank`, `GustScheduler`): each family's events come faster as the gust
//! rises, each variant drawn by its odds from a generator seeded per gust,
//! never the same variant of a family twice in a row. This module keeps the
//! spells, every variant synthesized once at startup (`WindSounds`) and the
//! playing: the gust clock freezes when paused, but existing one-shots play
//! out. Indoors and death clear the wind.

use bevy::audio::{AudioSink, AudioSinkPlayback, PlaybackSettings, Volume};
use bevy::prelude::*;
use gt_synth::{Family, GustBank, GustScheduler, Gusted, primed};

use crate::player::{Driving, Galosh, Player, PlayerCamera};
use crate::states::{AppState, InGamePhase};
use crate::world::{Indoors, Wind, lattice_hash};

use super::{AMBIENCE, AudioMode, Volumes, encode_wav, manual};

/// Seconds in a slot of the wind's spells: each holds one, or none.
const SPELL_SLOT: f32 = 90.0;
/// The share of slots that hold a spell: about 30% of the time is windy to
/// the ear, and a spell holds a gust or two, so a heard gust comes about
/// every two minutes.
const SPELL_CHANCE: f32 = 0.6;
/// A spell lasts this long, in seconds, at the least and at the most.
const SPELL_LENGTH: [f32; 2] = [30.0, 60.0];
/// Seconds a spell takes to rise to full and to fade.
const SPELL_EDGE: f32 = 4.0;
const SPELL_SEED: u32 = 0x57E1_1000;

/// How far the wind is heard at `seconds` of wind: 0 in the calm between
/// spells, 1 inside one, easing over `SPELL_EDGE` at each end. A spell lies
/// in its slot, wherever in it, from the hash of the slot.
pub(super) fn spell(seconds: f32) -> f32 {
    let slot = (seconds / SPELL_SLOT).floor();
    let roll = |n| lattice_hash(slot as i32, n, SPELL_SEED);
    if roll(0) > SPELL_CHANCE {
        return 0.0;
    }
    let [short, long] = SPELL_LENGTH;
    let length = short + (long - short) * roll(1);
    let start = roll(2) * (SPELL_SLOT - length);
    let into = seconds - slot * SPELL_SLOT - start;
    let ease = |x: f32| {
        let t = (x / SPELL_EDGE).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    ease(into) * ease(length - into)
}

/// The gust the ear hears: the wind's own, in a spell.
pub(super) fn heard(wind: &Wind) -> f32 {
    wind.gust * spell(wind.seconds)
}

/// Every wind clip, made once.
#[derive(Resource)]
pub(super) struct WindSounds {
    puffs: Vec<Handle<AudioSource>>,
    flaps: Vec<Handle<AudioSource>>,
    whistles: Vec<Handle<AudioSource>>,
    rustles: Vec<Handle<AudioSource>>,
    creaks: Vec<Handle<AudioSource>>,
}

impl WindSounds {
    fn clip(&self, gusted: Gusted) -> Option<&Handle<AudioSource>> {
        match gusted.family {
            Family::Puff => self.puffs.get(gusted.variant),
            Family::Flap => self.flaps.get(gusted.variant),
            Family::Whistle => self.whistles.get(gusted.variant),
            Family::Rustle => self.rustles.get(gusted.variant),
            Family::Creak => self.creaks.get(gusted.variant),
        }
    }
}

pub(super) fn load_wind_sounds(mut commands: Commands, mut assets: ResMut<Assets<AudioSource>>) {
    let bank = GustBank::default();
    let mut clip = |samples: Vec<f32>| {
        assets.add(AudioSource {
            bytes: primed(&encode_wav(samples.len(), samples)),
        })
    };
    commands.insert_resource(WindSounds {
        puffs: bank
            .voices(Family::Puff)
            .into_iter()
            .map(&mut clip)
            .collect(),
        flaps: bank
            .voices(Family::Flap)
            .into_iter()
            .map(&mut clip)
            .collect(),
        whistles: bank
            .voices(Family::Whistle)
            .into_iter()
            .map(&mut clip)
            .collect(),
        rustles: bank
            .voices(Family::Rustle)
            .into_iter()
            .map(&mut clip)
            .collect(),
        creaks: bank
            .voices(Family::Creak)
            .into_iter()
            .map(&mut clip)
            .collect(),
    });
}

/// One of the wind's one-shots, with its requested peak before mix limiting.
#[derive(Component)]
pub(super) struct WindCue(f32);

type Interior<'w, 's> = Query<'w, 's, (), (With<PlayerCamera>, With<Indoors>)>;

/// Wind tails play through a pause, but not a death or a cut to the indoors.
pub(super) fn clear_outdoor_wind(
    mut commands: Commands,
    phase: Res<State<InGamePhase>>,
    interior: Interior,
    cues: Query<Entity, With<WindCue>>,
) {
    if *phase.get() == InGamePhase::Dead || !interior.is_empty() {
        for cue in &cues {
            commands.entity(cue).despawn();
        }
    }
}

/// Plays the heard gust's one-shots and the coat's slaps out in the open.
pub(super) fn play_wind_gusts(
    mut commands: Commands,
    (sounds, mode, time, volumes): (Res<WindSounds>, Res<AudioMode>, Res<Time>, Volumes),
    wind: Option<Res<Wind>>,
    interior: Interior,
    stalker: Query<Option<&Driving>, With<Player>>,
    galoshes: Query<(), With<Galosh>>,
    mut scheduler: Local<GustScheduler>,
) {
    let Some(wind) = wind.filter(|_| interior.is_empty()) else {
        return;
    };
    let exposed = stalker
        .single()
        .is_ok_and(|driving| driving.is_none_or(|seat| galoshes.contains(seat.0)));
    for gusted in scheduler.advance(heard(&wind), time.delta_secs(), exposed) {
        let Some(clip) = sounds.clip(gusted) else {
            continue;
        };
        let peak = gusted.volume * 1.3;
        commands.spawn((
            WindCue(peak),
            AudioPlayer(clip.clone()),
            manual(
                mode.settings(PlaybackSettings::DESPAWN.with_volume(Volume::Linear(peak))),
                AMBIENCE,
                &volumes,
            ),
            DespawnOnExit(AppState::InGame),
        ));
    }
}

/// Quiet gusts get a boost; overlapping voices share a conservative peak
/// budget because any of their normalized WAVs can peak at the same time.
pub(super) fn mix_wind_cues(
    mut cues: Query<(&WindCue, &mut PlaybackSettings, Option<&mut AudioSink>)>,
    volumes: Volumes,
) {
    let peak: f32 = cues.iter().map(|(cue, ..)| cue.0).sum();
    let scale = if peak > 0.30 { 0.30 / peak } else { 1.0 };
    let master = volumes.gain(AMBIENCE);
    for (cue, mut settings, sink) in &mut cues {
        let volume = Volume::Linear(cue.0 * scale * master);
        if settings.volume != volume {
            settings.volume = volume;
            if let Some(mut sink) = sink {
                sink.set_volume(volume);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;
    use std::time::Duration;

    use super::*;
    use crate::audio::SAMPLE_RATE;
    use crate::audio::ambience::synth_ambience_stems;

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |m, s| m.max(s.abs()))
    }

    /// The least and the most of `values`.
    fn span(values: Vec<f32>) -> (f32, f32) {
        values
            .iter()
            .fold((f32::MAX, 0.0f32), |(lo, hi), &v| (lo.min(v), hi.max(v)))
    }

    /// A moment of wind inside a spell, at full, and one in the calm.
    fn in_a_spell() -> f32 {
        (0..10_000)
            .map(|s| s as f32)
            .find(|&s| spell(s) == 1.0)
            .expect("a spell")
    }

    fn in_a_calm() -> f32 {
        (0..10_000)
            .map(|s| s as f32)
            .find(|&s| spell(s) == 0.0)
            .expect("a calm")
    }

    #[test]
    // The wind is rare: spells of 30-60 s that take up about a third of the
    // time, with calms of several minutes between them.
    fn the_wind_blows_in_rare_spells() {
        let day: Vec<f32> = (0..86_400).map(|s| spell(s as f32)).collect();
        let windy = day.iter().filter(|&&s| s > 0.0).count() as f32 / day.len() as f32;
        assert!((0.2..0.4).contains(&windy), "windy {windy}");
        // Each stretch of wind, and each stretch of calm, in seconds.
        let (mut spells, mut calms) = (Vec::new(), Vec::new());
        let mut run = 1;
        for pair in day.windows(2) {
            if (pair[0] > 0.0) == (pair[1] > 0.0) {
                run += 1;
            } else {
                if pair[0] > 0.0 {
                    &mut spells
                } else {
                    &mut calms
                }
                .push(run as f32);
                run = 1;
            }
        }
        // The first and the last stretch are cut short; leave them out.
        let (shortest, longest) = span(spells[1..].to_vec());
        assert!(shortest >= 29.0 && longest <= 61.0, "{shortest} {longest}");
        let (_, longest_calm) = span(calms[1..].to_vec());
        assert!(longest_calm >= 200.0, "longest calm {longest_calm}");
        let mean_calm = calms.iter().sum::<f32>() / calms.len() as f32;
        assert!(mean_calm >= 90.0, "mean calm {mean_calm}");
    }

    #[test]
    // A spell rises and fades over seconds, never in a step, and holds a
    // gust unchanged inside it.
    fn a_spell_has_soft_edges() {
        let steepest = (0..864_000)
            .map(|s| s as f32 * 0.1)
            .map(|t| (spell(t + 0.1) - spell(t)).abs())
            .fold(0.0, f32::max);
        assert!(steepest < 0.05, "steepest step in 0.1 s: {steepest}");
        let wind = Wind {
            gust: 0.8,
            seconds: in_a_spell(),
            ..default()
        };
        assert_eq!(heard(&wind), 0.8);
        let calm = Wind {
            seconds: in_a_calm(),
            ..wind
        };
        assert_eq!(heard(&calm), 0.0);
    }

    /// The wind of one strong gust (a swell and fade of 9 s peaking at
    /// `top`), mixed as the game sums its sinks: each one-shot at its volume.
    fn render_gust(scheduler: &mut GustScheduler, top: f32) -> Vec<f32> {
        let bank = GustBank::default();
        let clips = Family::ALL.map(|family| bank.voices(family));
        let rate = SAMPLE_RATE as usize;
        let mut out = vec![0.0f32; 12 * rate];
        let frame = rate / 60;
        for (f, start) in (0..out.len()).step_by(frame).enumerate() {
            let t = f as f32 / 60.0;
            let gust = if t < 9.0 {
                (PI * t / 9.0).sin().powi(2) * top
            } else {
                0.0
            };
            for event in scheduler.advance(gust, 1.0 / 60.0, true) {
                let clip = &clips[event.family as usize][event.variant];
                for (i, s) in clip.iter().enumerate() {
                    if let Some(slot) = out.get_mut(start + i) {
                        *slot += s * event.volume;
                    }
                }
            }
        }
        out
    }

    #[test]
    // Headroom: the ambience plus a full gust every 24 s over its whole
    // loop, wherever the gusts fall, peaks no higher than the old ambience
    // (base and birds, 0.80) did alone; a gust's wind alone peaks under 0.35.
    fn the_loudest_gust_leaves_the_mix_its_headroom() {
        let decode = |wav: &[u8]| -> Vec<f32> {
            wav[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| i16::from_le_bytes(c) as f32 / i16::MAX as f32)
                .collect()
        };
        let [base, birds, _] = synth_ambience_stems();
        let mix: Vec<f32> = decode(&base)
            .iter()
            .zip(decode(&birds))
            .map(|(a, b)| a + b)
            .collect();
        let calm = peak(&mix);
        let mut scheduler = GustScheduler::default();
        let gusts: Vec<Vec<f32>> = (0..7).map(|_| render_gust(&mut scheduler, 1.0)).collect();
        let loudest = gusts.iter().map(|gust| peak(gust)).fold(0.0, f32::max);
        assert!(loudest < 0.35, "a gust's wind peaks at {loudest}");
        let rate = SAMPLE_RATE as usize;
        for offset in [0, 6, 12, 18] {
            let mut windy = mix.clone();
            let starts = (offset * rate..windy.len()).step_by(24 * rate);
            for (start, gust) in starts.zip(gusts.iter().cycle()) {
                for (slot, s) in windy[start..].iter_mut().zip(gust) {
                    *slot += s;
                }
            }
            let windy = peak(&windy);
            assert!(windy <= 0.80, "offset {offset}: calm {calm} windy {windy}");
        }
    }

    /// The wind's systems on a running game, with the clips built, at
    /// `seconds` of wind.
    fn wind_app(mode: AudioMode, gust: f32, seconds: f32) -> App {
        let mut app = App::new();
        app.init_resource::<Assets<AudioSource>>()
            .insert_resource(mode)
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(Time::<()>::default())
            .insert_resource(Wind {
                gust,
                seconds,
                ..default()
            })
            .add_systems(Startup, load_wind_sounds)
            .add_systems(
                Update,
                (
                    clear_outdoor_wind,
                    play_wind_gusts.run_if(in_state(InGamePhase::Running)),
                    mix_wind_cues,
                )
                    .chain(),
            );
        app.update();
        app
    }

    fn step(app: &mut App, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(1.0 / 60.0));
            app.update();
        }
    }

    fn cue_settings(app: &mut App) -> Vec<PlaybackSettings> {
        let world = app.world_mut();
        world
            .query_filtered::<&PlaybackSettings, With<WindCue>>()
            .iter(world)
            .copied()
            .collect()
    }

    #[test]
    // `load_wind_sounds` builds its clips from `GustBank::default()` and
    // `play_wind_gusts` picks variants with `GustScheduler::default()`'s own
    // stock bank: two separate choices that must stay one. A scheduler
    // naming a variant the clips lack is silent (`WindSounds::clip` gives
    // `None`), so the counts must match for every family.
    fn every_family_has_a_clip_for_each_variant_the_scheduler_can_pick() {
        let app = wind_app(AudioMode::Audible, 0.0, 0.0);
        let sounds = app.world().resource::<WindSounds>();
        let bank = GustBank::default();
        for (family, clips) in [
            (Family::Puff, &sounds.puffs),
            (Family::Flap, &sounds.flaps),
            (Family::Whistle, &sounds.whistles),
            (Family::Rustle, &sounds.rustles),
            (Family::Creak, &sounds.creaks),
        ] {
            assert_eq!(clips.len(), bank.variants(family), "{family:?}");
        }
    }

    #[test]
    // In a calm nothing sounds, and a gust outside a spell is not heard; in
    // a spell a gust plays one-shots, all leaving with the Zone.
    fn a_gust_is_heard_only_in_a_spell() {
        let mut calm = wind_app(AudioMode::Audible, 0.0, in_a_spell());
        step(&mut calm, 3.0);
        assert!(cue_settings(&mut calm).is_empty());

        let mut between = wind_app(AudioMode::Audible, 1.0, in_a_calm());
        step(&mut between, 20.0);
        assert!(cue_settings(&mut between).is_empty());

        let mut gusty = wind_app(AudioMode::Audible, 1.0, in_a_spell());
        step(&mut gusty, 3.0);
        assert!(!cue_settings(&mut gusty).is_empty());
        let world = gusty.world_mut();
        let leaving = world
            .query_filtered::<&DespawnOnExit<AppState>, With<WindCue>>()
            .iter(world)
            .map(|leaves| leaves.0.clone())
            .collect::<Vec<_>>();
        assert!(leaving.len() > 1 && leaving.iter().all(|s| *s == AppState::InGame));
        super::super::assert_volumed(gusty.world_mut());
    }

    #[test]
    fn paused_wind_keeps_its_tails_but_death_clears_them() {
        let mut app = wind_app(AudioMode::Muted, 1.0, in_a_spell());
        step(&mut app, 2.0);
        let cues = cue_settings(&mut app);
        assert!(!cues.is_empty() && cues.iter().all(|s| s.muted));

        app.insert_resource(State::new(InGamePhase::Paused));
        step(&mut app, 0.5);
        assert_eq!(cue_settings(&mut app).len(), cues.len());

        app.insert_resource(State::new(InGamePhase::Dead));
        step(&mut app, 0.5);
        assert!(cue_settings(&mut app).is_empty());

        app.insert_resource(State::new(InGamePhase::Running));
        app.insert_resource(AudioMode::Audible);
        step(&mut app, 2.0);
        assert!(cue_settings(&mut app).iter().any(|s| !s.muted));
        super::super::assert_volumed(app.world_mut());
    }

    #[test]
    fn the_wind_does_not_blow_in_an_indoor_cut_scene() {
        let mut app = wind_app(AudioMode::Audible, 1.0, in_a_spell());
        step(&mut app, 2.0);
        assert!(!cue_settings(&mut app).is_empty());
        app.world_mut().spawn((
            crate::player::PlayerCamera,
            crate::world::Indoors {
                layer: 3,
                ev100: 9.0,
            },
        ));
        step(&mut app, 2.0);
        assert!(cue_settings(&mut app).is_empty());
    }

    #[test]
    fn overlapping_gust_sounds_leave_room_for_the_ambience() {
        let mut app = wind_app(AudioMode::Audible, 1.0, in_a_spell());
        step(&mut app, 0.4);
        let solo = cue_settings(&mut app);
        assert!(!solo.is_empty());
        step(&mut app, 5.0);
        let louder = cue_settings(&mut app);
        assert!(louder.len() > solo.len());
        let peak_bound: f32 = louder
            .iter()
            .map(|settings| settings.volume.to_linear())
            .sum();
        assert!(peak_bound <= 0.301, "wind peaks can add to {peak_bound}");
        super::super::assert_volumed(app.world_mut());
    }

    #[test]
    fn the_coat_slaps_in_exposed_spaces_but_not_in_a_cab() {
        let flaps = |vehicle: Option<bool>| {
            let mut app = wind_app(AudioMode::Audible, 1.0, in_a_spell());
            let stalker = app.world_mut().spawn(Player::default()).id();
            if let Some(deck) = vehicle {
                let seat = if deck {
                    app.world_mut().spawn(crate::player::Galosh::default()).id()
                } else {
                    Entity::PLACEHOLDER
                };
                app.world_mut().entity_mut(stalker).insert(Driving(seat));
            }
            step(&mut app, 20.0);
            super::super::assert_volumed(app.world_mut());
            let flap_clips = app.world().resource::<WindSounds>().flaps.clone();
            // Without an audio device no one-shot ends, so all are still here.
            let world = app.world_mut();
            world
                .query_filtered::<&AudioPlayer, With<WindCue>>()
                .iter(world)
                .filter(|player| flap_clips.contains(&player.0))
                .count()
        };
        assert!(flaps(None) > 0);
        assert_eq!(flaps(Some(false)), 0);
        assert!(flaps(Some(true)) > 0);
    }
}
