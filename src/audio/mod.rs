//! Game audio, synthesized once and played through the system's default output.

mod ambience;
mod anomalies;
mod blasts;
#[cfg(test)]
mod clip_trace;
mod creatures;
mod effects;
mod falloff;
mod footsteps;
mod guns;
mod nuts;
mod rotors;
mod stems;
mod wind;

pub(crate) use falloff::listener;

use std::sync::Arc;

use bevy::audio::{AudioSink, AudioSinkPlayback, PlaybackSettings, SpatialAudioSink, Volume};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use gt_settings::{BaseVolume, ManualVolume, VolumeChannel};

use crate::player::{
    Gait, Locomotion, Player, Solids, supporting_solids,
    vehicle::{Carrier, Driving, Vehicle},
};
use crate::states::{AppState, InGamePhase, SplashPhase};
use crate::world::{Blast, CreatureSound, Footing, GunSound, Terrain, footing_under};
use crate::zone::NutLanded;

const SAMPLE_RATE: u32 = 22_050;

pub struct GameAudioPlugin;

#[derive(Resource, Default, PartialEq, Eq)]
pub(crate) enum AudioMode {
    #[default]
    Audible,
    Muted,
}

impl AudioMode {
    fn settings(&self, mut settings: PlaybackSettings) -> PlaybackSettings {
        settings.muted = *self == Self::Muted;
        settings
    }
}

/// The volume channel of everything the world does, which the player turns
/// down under Master: steps, guns, creatures, the anomalies, the engine and
/// the rotors. Declared to `gt_settings` in `ui::settings`.
pub(crate) const EFFECTS: &str = "effects";
/// The ambience's own channel: the stems and the wind, which follow Master
/// alone. Never declared, so the crate plays it at master, as it should.
const AMBIENCE: &str = "ambience";

/// A sound the crate sets: `playback`'s volume becomes its `BaseVolume` (one
/// value, so the two cannot drift apart), and it plays on `channel`.
fn on_channel(
    playback: PlaybackSettings,
    channel: &str,
) -> (PlaybackSettings, BaseVolume, VolumeChannel) {
    let base = BaseVolume(playback.volume.to_linear());
    (playback, base, VolumeChannel(channel.to_owned()))
}

/// The player's volumes for the sounds Roadside sets itself. 1.0 with no
/// `Settings` (tests, and a build without the settings plugin).
#[derive(SystemParam)]
struct Volumes<'w> {
    settings: Option<Res<'w, gt_settings::Settings>>,
}

impl Volumes<'_> {
    /// Master times `channel`'s own volume, the gain `gt_settings` applies.
    fn gain(&self, channel: &str) -> f32 {
        self.settings
            .as_ref()
            .map_or(1.0, |settings| settings.gain(channel))
    }
}

/// A sound whose sink Roadside sets every frame (a fade, a falloff, an engine
/// load): `playback`'s volume times `channel`'s gain now, and `ManualVolume`
/// so the crate leaves the sink to the game.
fn manual(
    playback: PlaybackSettings,
    channel: &str,
    volumes: &Volumes,
) -> (PlaybackSettings, ManualVolume, VolumeChannel) {
    let volume = Volume::Linear(playback.volume.to_linear() * volumes.gain(channel));
    (
        playback.with_volume(volume),
        ManualVolume,
        VolumeChannel(channel.to_owned()),
    )
}

/// What a spawner has to give its sound: one of the two markers, or neither.
type Marked<'a> = (Entity, Option<&'a BaseVolume>, Option<&'a ManualVolume>);

/// Fails a walk on a sound no volume reaches: one spawned without
/// `BaseVolume` or `ManualVolume` plays at master times 1.0, whatever the
/// player chose. Every spawner runs earlier in `Last`.
fn report_unvolumed_sounds(sounds: Query<Marked, Added<AudioPlayer>>) {
    for (sound, base, manual) in &sounds {
        if base.is_none() && manual.is_none() {
            error!(
                "Audio: sound {sound} has no BaseVolume or ManualVolume; the player's volumes cannot reach it"
            );
        }
    }
}

/// Every system that starts a sound; `report_unvolumed_sounds` runs after them.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct SoundSpawners;

/// Every sound the crate may set carries its volume: a `BaseVolume` equal to
/// its `PlaybackSettings` volume, or `ManualVolume` for the game's own.
#[cfg(test)]
fn assert_volumed(world: &mut World) {
    type Sound<'a> = (
        &'a PlaybackSettings,
        Option<&'a BaseVolume>,
        Option<&'a ManualVolume>,
    );
    let mut sounds = world.query_filtered::<Sound, With<AudioPlayer>>();
    for (playback, base, manual) in sounds.iter(world) {
        if manual.is_some() {
            continue;
        }
        let base = base.map_or_else(
            || panic!("a sound without ManualVolume and without a BaseVolume"),
            |base| base.0,
        );
        assert!(
            (base - playback.volume.to_linear()).abs() < 1e-6,
            "BaseVolume {base} is not the playback volume {}",
            playback.volume.to_linear()
        );
    }
}

impl Plugin for GameAudioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AudioMode>()
            .add_message::<CreatureSound>()
            .add_message::<GunSound>()
            .add_message::<Blast>()
            .add_message::<NutLanded>()
            .add_systems(
                Startup,
                (
                    load_sounds,
                    creatures::load_creature_sounds,
                    guns::load_gun_sounds,
                    rotors::load_rotor_sound,
                    blasts::load_blast_sound,
                    nuts::load_nut_sounds,
                    anomalies::load_anomaly_sounds,
                    wind::load_wind_sounds,
                ),
            )
            .add_systems(OnEnter(SplashPhase::Ready), play_ready_signal)
            .add_systems(OnEnter(AppState::InGame), start_ambience)
            .add_systems(
                Last,
                (
                    // Not while the settings screen or a menu has the keys: N
                    // there is the screen's own.
                    toggle_mute.run_if(gt_hud::keys_on_world()),
                    (
                        (
                            play_actions,
                            report_effort_steps,
                            sync_engine,
                            stems::sync_ambience_stems,
                            creatures::play_creature_sounds,
                            guns::play_gun_sounds,
                            rotors::sync_rotor_sounds,
                            blasts::play_blast_sounds,
                            nuts::play_nut_sounds,
                            anomalies::sync_anomaly_voices,
                            anomalies::play_discharges,
                            anomalies::play_whirls,
                            anomalies::play_tells,
                            wind::clear_outdoor_wind,
                            wind::play_wind_gusts.run_if(in_state(InGamePhase::Running)),
                            wind::mix_wind_cues.after(wind::play_wind_gusts),
                        )
                            .in_set(SoundSpawners),
                        // After every spawner: a sound no volume reaches is a bug.
                        report_unvolumed_sounds.after(SoundSpawners),
                    )
                        .run_if(in_state(AppState::InGame)),
                )
                    .chain(),
            );
    }
}

#[derive(Resource)]
struct Sounds {
    /// The ambience's loops, by `Stem`.
    ambience: [Handle<AudioSource>; 3],
    /// A footstep per kind of ground (`Footing as usize`) and gait (walk, run, crawl).
    steps: [[Handle<AudioSource>; 3]; Footing::ALL.len()],
    jump: Handle<AudioSource>,
    enter: Handle<AudioSource>,
    exit: Handle<AudioSource>,
    engine: Handle<AudioSource>,
}

#[derive(Component)]
struct Ambience;

#[derive(Component)]
struct Engine;

fn play_ready_signal(
    mut commands: Commands,
    mut bank: ResMut<Assets<AudioSource>>,
    mode: Res<AudioMode>,
) {
    commands.spawn((
        AudioPlayer(bank.add(AudioSource {
            bytes: effects::ready_signal(),
        })),
        on_channel(mode.settings(PlaybackSettings::DESPAWN), EFFECTS),
        DespawnOnExit(AppState::Loading),
    ));
}

fn load_sounds(mut commands: Commands, mut bank: ResMut<Assets<AudioSource>>) {
    let mut clip = |bytes| bank.add(AudioSource { bytes });
    commands.insert_resource(Sounds {
        ambience: ambience::synth_ambience_stems().map(&mut clip),
        steps: Footing::ALL.map(|footing| {
            footsteps::TREADS.map(|tread| clip(footsteps::footstep(footing, tread)))
        }),
        jump: clip(effects::step(0xA13, 0.12, 120.0, 0.145)),
        enter: clip(effects::door(true)),
        exit: clip(effects::door(false)),
        engine: clip(effects::engine()),
    });
}

fn start_ambience(
    mut commands: Commands,
    sounds: Res<Sounds>,
    mode: Res<AudioMode>,
    volumes: Volumes,
) {
    for (stem, sound) in stems::Stem::ALL.into_iter().zip(&sounds.ambience) {
        let layer = stems::Layer::new(stem);
        let gain = Volume::Linear(layer.gain);
        commands.spawn((
            Ambience,
            layer,
            AudioPlayer(sound.clone()),
            manual(
                mode.settings(PlaybackSettings::LOOP.with_volume(gain)),
                AMBIENCE,
                &volumes,
            ),
            DespawnOnExit(AppState::InGame),
        ));
    }
}

fn toggle_mute(
    keys: Res<ButtonInput<KeyCode>>,
    mut mode: ResMut<AudioMode>,
    mut sinks: Query<&mut AudioSink>,
    mut spatial: Query<&mut SpatialAudioSink>,
    mut pending: Query<&mut PlaybackSettings, (Without<AudioSink>, Without<SpatialAudioSink>)>,
) {
    if !keys.just_pressed(KeyCode::KeyN) {
        return;
    }
    let mute = *mode == AudioMode::Audible;
    *mode = if mute {
        AudioMode::Muted
    } else {
        AudioMode::Audible
    };
    for mut sink in &mut sinks {
        if mute { sink.mute() } else { sink.unmute() }
    }
    for mut sink in &mut spatial {
        if mute { sink.mute() } else { sink.unmute() }
    }
    for mut settings in &mut pending {
        settings.muted = mute;
    }
}

#[derive(Default)]
struct StepClock {
    previous: Option<Vec3>,
    distance: f32,
    gait: Gait,
    variation: usize,
    driving: bool,
}

impl StepClock {
    fn advance(&mut self, pos: Vec3, gait: Gait, effort: f32) -> Option<(usize, f32)> {
        let previous = self.previous.replace(pos);
        let old_gait = std::mem::replace(&mut self.gait, gait);
        let distance = previous.map_or(0.0, |p| p.xz().distance(pos.xz()));
        if distance > 1.5 || previous.is_none() {
            self.distance = 0.0;
            return None;
        }
        let (clip, stride) = match gait {
            Gait::Walk => (0, 0.64),
            Gait::CrouchWalk => (0, 0.45),
            Gait::Run => (1, 1.20),
            Gait::Crawl => (2, 0.39),
            _ => (0, 1.0),
        };
        let stride = stride * crate::player::effort::stride_scale(effort);
        if gait != old_gait {
            if gait == Gait::Jump {
                return Some((3, 1.0));
            }
            if old_gait == Gait::Jump {
                self.distance = 0.0;
                return Some((4, 1.0));
            }
            self.distance = stride * 0.75;
        }
        if !matches!(
            gait,
            Gait::Walk | Gait::Run | Gait::Crawl | Gait::CrouchWalk
        ) || distance < 0.001
        {
            return None;
        }
        self.distance += distance;
        if self.distance < stride {
            return None;
        }
        self.distance %= stride;
        self.variation = (self.variation + 1) % 4;
        Some((
            clip,
            [0.93, 1.06, 0.98, 1.11][self.variation] * crate::player::effort::step_pitch(effort),
        ))
    }
}

type AudioPlayerState<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        &'static Locomotion,
        Option<&'static Driving>,
    ),
    With<Player>,
>;

/// The stalker and what their feet can land on: the ground and the solids on it.
#[derive(SystemParam)]
struct Walker<'w, 's> {
    player: AudioPlayerState<'w, 's>,
    terrain: Res<'w, Terrain>,
    solids: Solids<'w, 's>,
    #[cfg(not(target_arch = "wasm32"))]
    aid: Option<Res<'w, crate::playtest_aid::Aid>>,
}

impl Walker<'_, '_> {
    fn underfoot(&self, feet: Vec3) -> Footing {
        footing_under(&self.terrain, feet, supporting_solids(&self.solids))
    }

    fn trace_effort_steps(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return self
            .aid
            .as_ref()
            .is_some_and(|aid| aid.carry_load.is_some());
        #[cfg(target_arch = "wasm32")]
        false
    }
}

/// Added only to steps from an explicit native load fixture. Report the
/// actual mixer sink, not merely a requested step before audio can play it.
#[derive(Component)]
struct EffortStep {
    footing: Footing,
    gait: Gait,
    pitch: f32,
    effort: f32,
    at: Vec3,
}

fn report_effort_steps(time: Res<Time>, steps: Query<&EffortStep, Added<AudioSink>>) {
    for step in &steps {
        info!(
            "Playtest aid: footstep {:?} {:?} pitch={:.4} effort={:.4} x={:.3} z={:.3} sim={:.3}",
            step.footing,
            step.gait,
            step.pitch,
            step.effort,
            step.at.x,
            step.at.z,
            time.elapsed_secs_f64()
        );
    }
}

fn play_actions(
    mut commands: Commands,
    (sounds, mode): (Res<Sounds>, Res<AudioMode>),
    phase: Res<State<InGamePhase>>,
    ambience: Query<(), (With<Ambience>, With<AudioSink>)>,
    walker: Walker,
    mut clock: Local<StepClock>,
) {
    let Ok((at, locomotion, driving)) = walker.player.single() else {
        return;
    };
    let running = *phase.get() == InGamePhase::Running;
    let seated = driving.is_some();
    let changed_seat = clock.driving != seated;
    clock.driving = seated;
    let mut one_shot = |sound: &Handle<AudioSource>, speed, trace: Option<EffortStep>| {
        let mut entity = commands.spawn((
            AudioPlayer(sound.clone()),
            on_channel(
                mode.settings(PlaybackSettings::DESPAWN.with_speed(speed)),
                EFFECTS,
            ),
            DespawnOnExit(AppState::InGame),
        ));
        if let Some(step) = trace {
            entity.insert(step);
        }
    };
    if !ambience.is_empty() && running {
        if changed_seat {
            one_shot(if seated { &sounds.enter } else { &sounds.exit }, 1.0, None);
        }
        if seated || changed_seat {
            clock.previous = None;
        } else if let Some((clip, speed)) =
            clock.advance(at.translation, locomotion.gait, locomotion.effort)
        {
            if clip == 3 {
                one_shot(&sounds.jump, speed, None);
            } else {
                // Only when a step lands: what is underfoot is looked up a few times a second.
                let footing = walker.underfoot(at.translation);
                let underfoot = &sounds.steps[footing as usize];
                if clip == 4 {
                    // A landing is a heavy running step on whatever it lands on.
                    one_shot(&underfoot[1], 0.86, None);
                } else {
                    let trace = walker.trace_effort_steps().then_some(EffortStep {
                        footing,
                        gait: locomotion.gait,
                        pitch: speed,
                        effort: locomotion.effort,
                        at: at.translation,
                    });
                    one_shot(&underfoot[clip], speed, trace);
                }
            }
        }
    }
}

fn sync_engine(
    mut commands: Commands,
    (sounds, mode, volumes): (Res<Sounds>, Res<AudioMode>, Volumes),
    phase: Res<State<InGamePhase>>,
    driver: Query<&Driving, With<Player>>,
    vehicles: Query<AnyOf<(&Vehicle, &Carrier)>>,
    mut engine: Query<(Entity, Option<&mut AudioSink>), With<Engine>>,
) {
    let load = driver
        .single()
        .ok()
        .and_then(|d| vehicles.get(d.0).ok())
        .map(|driven| match driven {
            (Some(car), _) => car.engine_load(),
            (None, Some(carrier)) => carrier.engine_load(),
            (None, None) => 0.0,
        });
    let running = *phase.get() == InGamePhase::Running;
    match (load, engine.single_mut().ok()) {
        (Some(load), Some((_, Some(mut sink)))) => {
            sink.set_speed(0.82 + load * 0.95);
            sink.set_volume(Volume::Linear((0.30 + load * 0.45) * volumes.gain(EFFECTS)));
            if running { sink.play() } else { sink.pause() }
        }
        (Some(_), None) => {
            commands.spawn((
                Engine,
                AudioPlayer(sounds.engine.clone()),
                manual(
                    mode.settings(PlaybackSettings::LOOP.with_volume(Volume::Linear(0.25))),
                    EFFECTS,
                    &volumes,
                ),
                DespawnOnExit(AppState::InGame),
            ));
        }
        (None, Some((entity, _))) => {
            commands.entity(entity).despawn();
        }
        _ => {}
    }
}

fn encode_wav(sample_count: usize, samples: impl IntoIterator<Item = f32>) -> Arc<[u8]> {
    let len = 2 * sample_count as u32;
    let mut out = Vec::with_capacity(44 + len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(2 * SAMPLE_RATE).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&len.to_le_bytes());
    for value in samples {
        out.extend_from_slice(&((value.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_follow_distance_instead_of_keys_and_do_not_play_on_teleport() {
        let mut clock = StepClock::default();
        assert!(clock.advance(Vec3::ZERO, Gait::Idle, 0.0).is_none());
        for _ in 0..10 {
            assert!(clock.advance(Vec3::ZERO, Gait::Walk, 0.0).is_none());
        }
        assert_eq!(
            clock.advance(Vec3::X * 0.3, Gait::Walk, 0.0).map(|p| p.0),
            Some(0)
        );
        assert_eq!(
            clock.advance(Vec3::X * 0.7, Gait::Run, 0.0).map(|p| p.0),
            Some(1)
        );
        assert_eq!(
            clock.advance(Vec3::X * 0.81, Gait::Crawl, 0.0).map(|p| p.0),
            Some(2)
        );
        assert!(clock.advance(Vec3::X * 40.0, Gait::Idle, 0.0).is_none());
    }

    #[test]
    fn avatar_effort_steps_follow_the_shared_stride_and_pitch() {
        // Advance identical accepted travel, not elapsed time or held input.
        let mut empty = StepClock::default();
        let mut burdened = StepClock::default();
        empty.advance(Vec3::ZERO, Gait::Walk, 0.0);
        burdened.advance(Vec3::ZERO, Gait::Walk, 1.0);
        let mut steps = (0, 0);
        let mut first_pitch = (None, None);
        for tick in 1..=200 {
            let at = Vec3::X * (tick as f32 * 0.05);
            if let Some((clip, pitch)) = empty.advance(at, Gait::Walk, 0.0) {
                assert_eq!(clip, 0);
                steps.0 += 1;
                first_pitch.0.get_or_insert(pitch);
            }
            if let Some((clip, pitch)) = burdened.advance(at, Gait::Walk, 1.0) {
                assert_eq!(clip, 0);
                steps.1 += 1;
                first_pitch.1.get_or_insert(pitch);
            }
        }
        assert!(steps.1 > steps.0);
        assert!(first_pitch.1.expect("burdened footstep") < first_pitch.0.expect("empty footstep"));
    }

    #[test]
    // A sound is real only when an entity emanates it: with no emitter in the
    // scene, the hangar splash starts no audio at all.
    fn the_splash_is_silent_while_no_entity_sounds() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .init_resource::<Assets<AudioSource>>()
            .init_resource::<ButtonInput<KeyCode>>()
            // `toggle_mute`'s condition (N is not the settings screen's).
            .init_resource::<gt_hud::WorldInput>()
            .init_state::<AppState>()
            .add_sub_state::<SplashPhase>()
            .add_sub_state::<InGamePhase>()
            .add_plugins(GameAudioPlugin);
        for _ in 0..5 {
            app.update();
            std::thread::yield_now();
        }
        let world = app.world_mut();
        assert_eq!(
            world.query::<&AudioPlayer>().iter(world).count(),
            0,
            "no loop or call plays on the splash without an emitting entity"
        );
    }

    #[test]
    // Three loops, muted if the game is, and gone when the Zone is left.
    fn the_ambience_stems_start_as_muted_as_the_game_and_leave_with_the_zone() {
        let mut app = App::new();
        app.init_resource::<Assets<AudioSource>>()
            .insert_resource(AudioMode::Muted)
            .add_systems(Startup, load_sounds)
            .add_systems(Update, start_ambience);
        app.update();
        let started = {
            let world = app.world_mut();
            let mut stems =
                world.query::<(&stems::Layer, &PlaybackSettings, &DespawnOnExit<AppState>)>();
            let mut started: Vec<_> = stems
                .iter(world)
                .map(|(layer, settings, leaves)| {
                    assert!(settings.muted && leaves.0 == AppState::InGame);
                    layer.stem as usize
                })
                .collect();
            started.sort_unstable();
            started
        };
        assert_eq!(started, [0, 1, 2]);
        assert_volumed(app.world_mut());
    }

    #[test]
    fn on_channel_keeps_the_volume_it_was_given() {
        let playback = PlaybackSettings::DESPAWN.with_volume(Volume::Linear(0.37));
        let (playback, base, channel) = on_channel(playback, EFFECTS);
        assert_eq!(base, BaseVolume(0.37));
        assert_eq!(channel, VolumeChannel(EFFECTS.to_owned()));
        assert_eq!(playback.volume.to_linear(), 0.37);
    }

    /// One of the test's sounds, to report where it started.
    #[derive(Component, Clone, Copy, Debug, PartialEq)]
    enum Played {
        OneShot,
        MutedOneShot,
        Ambience,
        ManualEffects,
    }

    /// Where Bevy would start each waiting sound: the volume, before the sink.
    #[derive(Component)]
    struct StartsAt(Played, f32, bool);

    fn read_pending(mut commands: Commands, pending: Query<(Entity, &PlaybackSettings, &Played)>) {
        for (sound, settings, played) in &pending {
            commands.entity(sound).insert(StartsAt(
                *played,
                settings.volume.to_linear(),
                settings.muted,
            ));
        }
    }

    /// The four kinds of sound the game spawns, as `gt_settings` sees them.
    fn spawn_sounds(mut commands: Commands, mode: Res<AudioMode>, volumes: Volumes) {
        let song = || AudioPlayer::<AudioSource>(Handle::default());
        let at = |volume: f32| PlaybackSettings::ONCE.with_volume(Volume::Linear(volume));
        commands.spawn((Played::OneShot, song(), on_channel(at(0.8), EFFECTS)));
        commands.spawn((
            Played::MutedOneShot,
            song(),
            on_channel(mode.settings(at(0.8)), EFFECTS),
        ));
        commands.spawn((
            Played::Ambience,
            song(),
            manual(at(0.4), AMBIENCE, &volumes),
        ));
        commands.spawn((
            Played::ManualEffects,
            song(),
            manual(at(0.4), EFFECTS, &volumes),
        ));
    }

    /// The settings file hands the crate 0.5 master and 0.5 effects.
    fn quiet_settings_file() -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!(
            "roadside-audio-volumes-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        let file = folder.join("settings.txt");
        std::fs::write(&file, "volume.master = 0.50\nvolume.effects = 0.50\n").expect("written");
        file
    }

    #[test]
    // gt_settings multiplies what the game gave it: BaseVolume times master
    // times the channel; the game's own loops multiply its gain in itself.
    fn the_players_volumes_reach_one_shots_and_loops() {
        let file = quiet_settings_file();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin))
            .add_plugins(
                gt_settings::SettingsPlugin::<()>::new("roadside-picnic-test")
                    .file(&file)
                    .volume_channel(EFFECTS, "Effects")
                    .no_screen(),
            )
            // The player has muted with N: the crate may give a waiting sound
            // its volume, and must leave its `muted` alone.
            .insert_resource(AudioMode::Muted)
            .add_systems(Update, spawn_sounds)
            .add_systems(
                PostUpdate,
                read_pending.after(bevy::transform::TransformSystems::Propagate),
            );
        app.update();
        let mut starts: Vec<(Played, f32, bool)> = {
            let world = app.world_mut();
            world
                .query::<&StartsAt>()
                .iter(world)
                .map(|start| (start.0, start.1, start.2))
                .collect()
        };
        starts.sort_by_key(|(played, ..)| *played as u8);
        let expected = [
            (Played::OneShot, 0.2, false),
            (Played::MutedOneShot, 0.2, true),
            (Played::Ambience, 0.2, false),
            (Played::ManualEffects, 0.1, false),
        ];
        assert_eq!(starts.len(), expected.len());
        for ((played, volume, muted), (wanted, wanted_volume, wanted_muted)) in
            starts.iter().zip(expected)
        {
            assert_eq!(*played, wanted);
            assert!(
                (volume - wanted_volume).abs() < 1e-6,
                "{played:?} starts at {volume}, not {wanted_volume}"
            );
            assert_eq!(*muted, wanted_muted, "{played:?}");
        }
        let _ = std::fs::remove_dir_all(file.parent().expect("a folder"));
    }

    #[test]
    fn m_mutes_newly_queued_sounds_and_unmutes_without_changing_gain() {
        let mut app = App::new();
        app.init_resource::<AudioMode>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, toggle_mute);
        let ambient = app
            .world_mut()
            .spawn(PlaybackSettings::LOOP.with_volume(Volume::Linear(0.6)))
            .id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyN);
        app.update();
        let mode = app.world().resource::<AudioMode>();
        assert!(mode.settings(PlaybackSettings::DESPAWN).muted);
        assert!(
            app.world()
                .get::<PlaybackSettings>(ambient)
                .expect("loop")
                .muted
        );
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::KeyN);
        keys.press(KeyCode::KeyN);
        app.update();
        let settings = app.world().get::<PlaybackSettings>(ambient).expect("loop");
        assert!(!settings.muted);
        assert_eq!(settings.volume.to_linear(), 0.6);
    }
}
