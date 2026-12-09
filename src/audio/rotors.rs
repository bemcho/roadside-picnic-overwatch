//! The helicopters' rotors: a looping blade slap, rotor wash and turbine whine
//! that follows each helicopter while its rotor turns, deepening and fading as
//! it spins down and swelling as it spins up.

use bevy::audio::{AudioSinkPlayback, PlaybackSettings, SpatialAudioSink, SpatialListener, Volume};
use bevy::prelude::*;

use crate::states::{AppState, InGamePhase};
use crate::world::Helicopter;

use super::falloff::{self, Reach};
use super::{AudioMode, EFFECTS, Volumes, manual};

#[derive(Resource)]
pub(super) struct RotorSound(Handle<AudioSource>);

/// The rotor sound of the helicopter it names.
#[derive(Component)]
pub(super) struct RotorVoice(Entity);

pub(super) fn load_rotor_sound(mut commands: Commands, mut bank: ResMut<Assets<AudioSource>>) {
    commands.insert_resource(RotorSound(bank.add(AudioSource {
        bytes: gt_synth::rotor_loop(),
    })));
}

/// Playback speed and volume for a rotor turning at `rotor` (0 to 1) of full speed.
fn pitch(rotor: f32) -> f32 {
    0.35 + 0.65 * rotor
}

fn gain(rotor: f32) -> f32 {
    rotor.clamp(0.0, 1.0).powf(0.7)
}

/// Starts a rotor sound for each helicopter whose rotor turns, keeps it on the
/// helicopter at its rotor's pitch and gain, and stops it once the rotor rests.
pub(super) fn sync_rotor_sounds(
    mut commands: Commands,
    sound: Res<RotorSound>,
    (mode, phase): (Res<AudioMode>, Res<State<InGamePhase>>),
    helicopters: Query<(Entity, &Helicopter)>,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    volumes: Volumes,
    mut voices: Query<(
        Entity,
        &RotorVoice,
        &mut Transform,
        Option<&mut SpatialAudioSink>,
    )>,
) {
    let running = *phase.get() == InGamePhase::Running;
    let ears = listener
        .single()
        .map_or(Vec3::ZERO, |ears| ears.translation());
    let heard = |rotor: f32, at: Vec3| {
        gain(rotor) * falloff::gain(falloff::distance(ears, at), Reach::Rotor)
    };
    for (entity, voice, mut pose, sink) in &mut voices {
        let turning = helicopters
            .get(voice.0)
            .ok()
            .map(|(_, helicopter)| helicopter.rotor())
            .filter(|(rotor, _)| *rotor > 0.0);
        let Some((rotor, at)) = turning else {
            commands.entity(entity).despawn();
            continue;
        };
        pose.translation = at;
        if let Some(mut sink) = sink {
            sink.set_speed(pitch(rotor));
            sink.set_volume(Volume::Linear(heard(rotor, at) * volumes.gain(EFFECTS)));
            if running { sink.play() } else { sink.pause() }
        }
    }
    for (entity, helicopter) in &helicopters {
        let (rotor, at) = helicopter.rotor();
        if rotor <= 0.0 || voices.iter().any(|(_, voice, ..)| voice.0 == entity) {
            continue;
        }
        commands.spawn((
            RotorVoice(entity),
            AudioPlayer(sound.0.clone()),
            manual(
                mode.settings(
                    PlaybackSettings::LOOP
                        .with_spatial(true)
                        .with_spatial_scale(falloff::engine_scale(Reach::Rotor))
                        .with_volume(Volume::Linear(heard(rotor, at)))
                        .with_speed(pitch(rotor)),
                ),
                EFFECTS,
                &volumes,
            ),
            Transform::from_translation(at),
            DespawnOnExit(AppState::InGame),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rotor_is_silent_at_rest_and_swells_and_rises_as_it_spins_up() {
        assert_eq!(gain(0.0), 0.0);
        assert_eq!(gain(1.0), 1.0);
        assert!(gain(0.2) < gain(0.5) && gain(0.5) < gain(0.9));
        assert!(pitch(0.0) > 0.0 && pitch(0.0) < pitch(1.0));
        assert_eq!(pitch(1.0), 1.0);
    }
}
