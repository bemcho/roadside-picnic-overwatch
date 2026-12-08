//! The anomalies' voices, synthesized once at startup (`AnomalySounds`):
//! - loops: one spatial voice per (anomaly, `Hum`) the listener can hear,
//!   its gain from the anomaly's `Stir` and the listener's distance across
//!   the ground from its edge, none past `CULL` (the rotor pattern,
//!   `rotors.rs`); the flies over remains by day. Every anomaly voice carries
//!   3 m (xs) to 25 m (xxl) past its edge by its size class
//!   (`SizeClass::sound_reach`), a kind's secondary voices in the same ratio
//!   to its main one as before (`Hum::carries`);
//! - one-shots (`AnomalyCue`): a bolt's crack and thunder, a bald's slam on
//!   anything but a nut (whose slam `nuts.rs` plays), a ghost's gust as it
//!   whirls (which flushes the birds), the jelly's bubbles popping, a torn
//!   cobweb's crackle and heat-dried grass underfoot; each carries its
//!   anomaly's main reach, from the edge.
//!
//! Fluff and shadow are silent, and so is an armed grinder: its hush (the
//! ambience stems, `stems.rs`) is its tell. Every voice is gone when the
//! game is paused or the Zone is left, and starts muted when the game is.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use bevy::audio::{
    AudioSinkPlayback, PlaybackSettings, SpatialAudioSink, SpatialListener, SpatialScale, Volume,
};
use bevy::prelude::*;

use crate::player::Player;
use crate::states::{AppState, InGamePhase};
use crate::world::{CreatureCue, CreatureKind, CreatureSound, FLY_DAYLIGHT, Swarm, WorldClock};
use crate::zone::footprint::{LARGEST_BALD, SizeClass};
use crate::zone::senses::{Bubble, GHOST_RISE, STRIKE_WARNING, Sensed, Senses, Stir, Torn};
use crate::zone::{AnomalyDischarged, AnomalyKind, Landing, NutLanded, drift_pace};

use super::falloff::{self, Reach};
use super::nuts::NutSounds;
use super::{
    AudioMode, EFFECTS, SAMPLE_RATE, Volumes, ambience::XorShift64, encode_wav, manual, on_channel,
};

/// No anomaly is heard farther than this from its edge, in meters: the
/// reach of an xxl one's main voice (`SizeClass::sound_reach`).
pub(super) const CULL: f32 = 25.0;
/// The engine's panning scale covers the centre of the widest anomaly (an
/// xxl one, 50 m from edge to centre) heard from its farthest edge, so the
/// law's gain alone sets the loudness.
pub(super) const PAN_REACH: f32 = CULL + 50.0;
/// Seconds a grinder creaks as it settles after feeding.
const SETTLING: f32 = 90.0;
/// Meters of heat-dried grass walked between crackles.
const CRACKLE_STRIDE: f32 = 0.7;

/// The anomalies' loops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hum {
    /// A bald's sub-bass hum, beating at 0.3 Hz.
    BaldThrum,
    /// The air drawn into a bald, on the cheek.
    BaldHiss,
    /// A fed grinder settling.
    GrinderCreak,
    /// A jelly fizzing close by.
    JellyFizz,
    /// A ghost's whistle rising before it whirls.
    GhostWhistle,
    /// A bolt's buzzing hiss in its warning.
    BoltBuzz,
    /// A heat patch's tinnitus whine.
    HeatWhine,
    /// A shimmer's "trr-r" and breeze while it is sent.
    ShimmerTick,
    /// Flies over remains.
    Flies,
}

impl Hum {
    pub(super) const ALL: [Self; 9] = [
        Self::BaldThrum,
        Self::BaldHiss,
        Self::GrinderCreak,
        Self::JellyFizz,
        Self::GhostWhistle,
        Self::BoltBuzz,
        Self::HeatWhine,
        Self::ShimmerTick,
        Self::Flies,
    ];

    /// Meters from the edge it carries to for an anomaly whose main voice
    /// carries 3 to 30 m before class scaling, and its gain at the edge. See `carries`.
    fn reach(self) -> (f32, f32) {
        match self {
            Self::BaldThrum => (15.0, 0.9),
            Self::BaldHiss => (6.0, 0.35),
            Self::GrinderCreak => (25.0, 0.6),
            Self::JellyFizz => (3.0, 0.4),
            Self::GhostWhistle => (30.0, 0.7),
            Self::BoltBuzz => (30.0, 0.8),
            Self::HeatWhine => (5.0, 0.25),
            Self::ShimmerTick => (20.0, 0.6),
            Self::Flies => (12.0, 0.5),
        }
    }

    /// The base reach of the main voice of this hum's kind: the thrum for a
    /// bald's hiss, itself for every other.
    fn main_reach(self) -> f32 {
        match self {
            Self::BaldHiss => Self::BaldThrum.reach().0,
            hum => hum.reach().0,
        }
    }

    /// Meters from the edge this hum carries to for an anomaly of `class`:
    /// the kind's main voice carries the class's reach, its other voices the
    /// same share of it as their base reach has of the main one's (a bald's
    /// hiss, 6 m to the thrum's 15). The flies on remains belong to the
    /// remains, not to a class.
    fn carries(self, class: SizeClass) -> f32 {
        match self {
            Self::Flies => self.reach().0,
            hum => hum.reach().0 * class.sound_reach() / hum.main_reach(),
        }
    }
}

/// The loops `kind` sounds.
pub(super) fn hums(kind: AnomalyKind) -> &'static [Hum] {
    match kind {
        AnomalyKind::MosquitoBald => &[Hum::BaldThrum, Hum::BaldHiss],
        AnomalyKind::MeatGrinder => &[Hum::GrinderCreak],
        AnomalyKind::WitchsJelly => &[Hum::JellyFizz],
        AnomalyKind::MerryGhost => &[Hum::GhostWhistle],
        AnomalyKind::Lightning => &[Hum::BoltBuzz],
        AnomalyKind::HeatPatch => &[Hum::HeatWhine],
        AnomalyKind::CrawlingShimmer => &[Hum::ShimmerTick],
        AnomalyKind::BurningFluff | AnomalyKind::SilverCobweb | AnomalyKind::Shadow => &[],
    }
}

/// How far into a rise of `seconds` it is with `left` to go: 0.15 to 1.
fn ramp(left: f32, seconds: f32) -> f32 {
    1.0 - 0.85 * (left / seconds).clamp(0.0, 1.0)
}

/// How loud `hum` is `across` meters from its anomaly's edge, while the
/// anomaly stirs so; 0 is silent.
pub(super) fn loudness(hum: Hum, stir: Stir, across: f32, class: SizeClass) -> f32 {
    let peak = hum.reach().1;
    let near = falloff::gain(across.max(0.0), Reach::Within(hum.carries(class)));
    let phase = match (hum, stir) {
        (_, Stir::Dormant) => 0.0,
        (Hum::GrinderCreak, Stir::Fed { ago }) => (1.0 - ago / SETTLING).max(0.0),
        (Hum::GhostWhistle, Stir::Rising { left }) => ramp(left, GHOST_RISE),
        (Hum::BoltBuzz, Stir::Warning { left }) => ramp(left, STRIKE_WARNING),
        (Hum::ShimmerTick, Stir::Active) => 1.0,
        (Hum::GrinderCreak | Hum::GhostWhistle | Hum::BoltBuzz | Hum::ShimmerTick, _) => 0.0,
        _ => 1.0,
    };
    peak * near * phase
}

/// A whistle rises in pitch as the ghost nears its whirl, lower in a big
/// one's throat, a buzz as the bolt nears its strike; a shimmer ticks as
/// fast as it drifts (`variety`: its size against the usual).
fn pitch(hum: Hum, stir: Stir, variety: f32) -> f32 {
    match (hum, stir) {
        (Hum::GhostWhistle, Stir::Rising { left }) => {
            (0.6 + 0.6 * ramp(left, GHOST_RISE)) / variety.sqrt()
        }
        (Hum::ShimmerTick, _) => drift_pace(variety),
        (Hum::BoltBuzz, Stir::Warning { left }) => 0.85 + 0.25 * ramp(left, STRIKE_WARNING),
        _ => 1.0,
    }
}

/// Every anomaly clip, made once.
#[derive(Resource)]
pub(super) struct AnomalySounds {
    /// The loops, by `Hum`.
    pub hums: [Handle<AudioSource>; Hum::ALL.len()],
    pub pop: Handle<AudioSource>,
    pub gust: Handle<AudioSource>,
    pub strike: Handle<AudioSource>,
    pub crackle: Handle<AudioSource>,
    pub tear: Handle<AudioSource>,
}

pub(super) fn load_anomaly_sounds(mut commands: Commands, mut bank: ResMut<Assets<AudioSource>>) {
    let mut clip = |bytes| bank.add(AudioSource { bytes });
    commands.insert_resource(AnomalySounds {
        hums: Hum::ALL.map(|hum| clip(hum_loop(hum))),
        pop: clip(pop()),
        gust: clip(gust()),
        strike: clip(strike()),
        crackle: clip(crackle(0xC4AC, 0.3, 0.90, 0.25)),
        tear: clip(crackle(0x7EA2, 0.42, 0.95, 0.6)),
    });
}

/// A loop playing from an anomaly or a swarm.
#[derive(Component)]
pub(super) struct AnomalyVoice {
    pub source: Entity,
    pub hum: Hum,
}

/// A one-shot from an anomaly.
#[derive(Component)]
pub(super) struct AnomalyCue;

/// A loop the listener hears now.
struct Heard {
    source: Entity,
    hum: Hum,
    at: Vec3,
    gain: f32,
    speed: f32,
}

/// Every loop audible at `ear`: the anomalies within `CULL`, and by day the
/// flies over remains.
fn hear(
    senses: &Senses,
    ear: Vec3,
    places: &Query<&GlobalTransform>,
    swarms: impl Iterator<Item = (Entity, Vec3)>,
) -> Vec<Heard> {
    let mut heard = Vec::new();
    for near in senses.around(ear, CULL) {
        let Ok(center) = places.get(near.hit.entity) else {
            continue;
        };
        for &hum in hums(near.hit.kind) {
            let gain = loudness(hum, near.stir, near.hit.across, near.class);
            if gain > 0.0 {
                heard.push(Heard {
                    source: near.hit.entity,
                    hum,
                    at: center.translation() + Vec3::Y,
                    gain,
                    speed: pitch(hum, near.stir, near.variety),
                });
            }
        }
    }
    for (swarm, at) in swarms {
        let gain = loudness(
            Hum::Flies,
            Stir::Armed,
            at.xz().distance(ear.xz()),
            SizeClass::Xs,
        );
        if gain > 0.0 {
            heard.push(Heard {
                source: swarm,
                hum: Hum::Flies,
                at: at + Vec3::Y * 0.5,
                gain,
                speed: 1.0,
            });
        }
    }
    heard
}

/// Keeps one looping voice on each anomaly and swarm the listener hears, at
/// its gain and pitch, and stops it once it falls silent. Pausing stops
/// them all, and the anomalies' one-shots with them.
#[allow(clippy::too_many_arguments)]
pub(super) fn sync_anomaly_voices(
    mut commands: Commands,
    sounds: Res<AnomalySounds>,
    (mode, phase, clock): (Res<AudioMode>, Res<State<InGamePhase>>, Res<WorldClock>),
    (senses, listener): (Senses, Query<&GlobalTransform, With<SpatialListener>>),
    places: Query<&GlobalTransform>,
    swarms: Query<(Entity, &GlobalTransform), With<Swarm>>,
    volumes: Volumes,
    mut voices: Query<(
        Entity,
        &AnomalyVoice,
        &mut Transform,
        Option<&mut SpatialAudioSink>,
    )>,
    cues: Query<Entity, With<AnomalyCue>>,
) {
    let running = *phase.get() == InGamePhase::Running;
    if !running {
        for cue in &cues {
            commands.entity(cue).despawn();
        }
    }
    let day = clock.daylight() > FLY_DAYLIGHT;
    let heard = match listener.single() {
        Ok(ear) if running => hear(
            &senses,
            ear.translation(),
            &places,
            swarms
                .iter()
                .filter(|_| day)
                .map(|(swarm, at)| (swarm, at.translation())),
        ),
        _ => Vec::new(),
    };
    let find = |source, hum| heard.iter().find(|h| h.source == source && h.hum == hum);
    for (entity, voice, mut pose, sink) in &mut voices {
        let Some(now) = find(voice.source, voice.hum) else {
            commands.entity(entity).despawn();
            continue;
        };
        pose.translation = now.at;
        if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(now.gain * volumes.gain(EFFECTS)));
            sink.set_speed(now.speed);
        }
    }
    for now in &heard {
        let playing = voices
            .iter()
            .any(|(_, voice, ..)| voice.source == now.source && voice.hum == now.hum);
        if playing {
            continue;
        }
        commands.spawn((
            AnomalyVoice {
                source: now.source,
                hum: now.hum,
            },
            AudioPlayer(sounds.hums[now.hum as usize].clone()),
            manual(
                mode.settings(
                    PlaybackSettings::LOOP
                        .with_spatial(true)
                        // Full within the pan reach: the gain above does the fading.
                        .with_spatial_scale(SpatialScale::new(1.0 / PAN_REACH))
                        .with_volume(Volume::Linear(now.gain))
                        .with_speed(now.speed),
                ),
                EFFECTS,
                &volumes,
            ),
            Transform::from_translation(now.at),
            DespawnOnExit(AppState::InGame),
        ));
    }
}

/// The listener's ear, if one-shots play now: in the running game, unmuted.
fn ear(
    mode: &AudioMode,
    phase: &State<InGamePhase>,
    listener: &Query<&GlobalTransform, With<SpatialListener>>,
) -> Option<Vec3> {
    let playing = *phase.get() == InGamePhase::Running && *mode == AudioMode::Audible;
    playing
        .then(|| listener.single().ok())
        .flatten()
        .map(GlobalTransform::translation)
}

/// How a bald's slam on a nut landing at `at` is heard from `ear`: meters
/// from the bald's edge and the reach its class gives it; none if the bald
/// is out of earshot.
pub(super) fn slam_heard(senses: &Senses, ear: Vec3, at: Vec3) -> Option<(f32, Reach)> {
    let bald = senses
        .field()
        .near(at, 0.0)
        .find(|hit| hit.kind == AnomalyKind::MosquitoBald)?;
    let near = senses
        .around(ear, CULL)
        .find(|near| near.hit.index == bald.index)?;
    Some((near.hit.across, Reach::Within(near.class.sound_reach())))
}

/// Plays `clip` once at `at`, as loud as an anomaly of `class` is heard
/// from `across` meters from its edge: its main voice's reach, none past it.
fn cue(
    commands: &mut Commands,
    clip: &Handle<AudioSource>,
    at: Vec3,
    (across, class): (f32, SizeClass),
    volume: f32,
) {
    let reach = Reach::Within(class.sound_reach());
    let loudness = falloff::gain(across.max(0.0), reach);
    if loudness <= 0.0 {
        return;
    }
    commands.spawn((
        AnomalyCue,
        AudioPlayer(clip.clone()),
        on_channel(
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(1.0 / PAN_REACH))
                .with_volume(Volume::Linear(volume * loudness)),
            EFFECTS,
        ),
        Transform::from_translation(at),
        DespawnOnExit(AppState::InGame),
    ));
}

/// A bolt's crack and thunder, once for its two poles; a bald's slam for
/// anything it takes but a nut, whose own slam `nuts.rs` already plays.
pub(super) fn play_discharges(
    mut commands: Commands,
    (sounds, nut_sounds): (Res<AnomalySounds>, Res<NutSounds>),
    (mode, phase): (Res<AudioMode>, Res<State<InGamePhase>>),
    (senses, listener): (Senses, Query<&GlobalTransform, With<SpatialListener>>),
    (mut discharges, mut nuts): (MessageReader<AnomalyDischarged>, MessageReader<NutLanded>),
) {
    let Some(ear) = ear(&mode, &phase, &listener) else {
        discharges.clear();
        nuts.clear();
        return;
    };
    if discharges.is_empty() {
        nuts.clear();
        return;
    }
    let nut_slams: Vec<Vec3> = nuts
        .read()
        .filter(|nut| nut.on == Landing::Bald)
        .map(|nut| nut.at)
        .collect();
    let same_bald = 2.0 * LARGEST_BALD;
    let mut struck = Vec::new();
    // The anomalies in earshot: one past the cull is silent.
    let audible: Vec<Sensed> = senses.around(ear, CULL).collect();
    for blast in discharges.read() {
        let Some(heard) = audible.iter().find(|near| near.hit.index == blast.index) else {
            continue;
        };
        let heard = (heard.hit.across, heard.class);
        match blast.kind {
            AnomalyKind::Lightning if !struck.contains(&blast.index) => {
                struck.push(blast.index);
                cue(&mut commands, &sounds.strike, blast.at, heard, 1.0);
            }
            AnomalyKind::MosquitoBald
                if !nut_slams.iter().any(|at| at.distance(blast.at) < same_bald) =>
            {
                let slam = &nut_sounds.slam;
                cue(&mut commands, slam, blast.at, heard, 1.0);
            }
            _ => {}
        }
    }
}

/// A ghost bursts into its whirl with a gust, and the birds near it fly up.
pub(super) fn play_whirls(
    mut commands: Commands,
    sounds: Res<AnomalySounds>,
    (mode, phase): (Res<AudioMode>, Res<State<InGamePhase>>),
    (senses, listener): (Senses, Query<&GlobalTransform, With<SpatialListener>>),
    places: Query<&GlobalTransform>,
    mut flush: MessageWriter<CreatureSound>,
) {
    let Some(ear) = ear(&mode, &phase, &listener) else {
        return;
    };
    for near in senses.around(ear, CULL) {
        let whirls = near.hit.kind == AnomalyKind::MerryGhost
            && near.stir == Stir::Active
            && near.was != Stir::Active;
        let Some(center) = places.get(near.hit.entity).ok().filter(|_| whirls) else {
            continue;
        };
        let at = center.translation() + Vec3::Y;
        // A big one's gust is louder, a small one's slighter.
        let volume = 0.9 * near.variety.sqrt().clamp(0.7, 1.6);
        let heard = (near.hit.across, near.class);
        cue(&mut commands, &sounds.gust, at, heard, volume);
        flush.write(CreatureSound {
            kind: CreatureKind::Sparrow,
            cue: CreatureCue::Wings,
            at: at + Vec3::Y,
        });
    }
}

/// Heat-dried grass walked since the last crackle.
#[derive(Default)]
pub(super) struct DryGrass {
    last: Option<Vec3>,
    walked: f32,
}

impl DryGrass {
    /// Whether the stalker, now at `at`, on a heat patch or not, crackles it.
    fn crackles(&mut self, at: Vec3, on_heat: bool) -> bool {
        let moved = self.last.map_or(0.0, |last| last.xz().distance(at.xz()));
        self.last = Some(at);
        // Off the patch, or moved home, the stride starts again.
        if !on_heat || moved > 1.5 {
            self.walked = 0.0;
            return false;
        }
        self.walked += moved;
        if self.walked < CRACKLE_STRIDE {
            return false;
        }
        self.walked -= CRACKLE_STRIDE;
        true
    }
}

/// The tells' small sounds: bubbles popping on a jelly as they burst, a
/// cobweb's dry crackle as it is torn (one a frame), and heat-dried grass
/// crackling under the stalker's feet. Each is heard as far as its
/// anomaly's main voice carries, from its edge.
#[allow(clippy::too_many_arguments)]
pub(super) fn play_tells(
    mut commands: Commands,
    (sounds, time): (Res<AnomalySounds>, Res<Time>),
    (mode, phase): (Res<AudioMode>, Res<State<InGamePhase>>),
    (senses, listener): (Senses, Query<&GlobalTransform, With<SpatialListener>>),
    bubbles: Query<(&Bubble, &GlobalTransform, &ChildOf)>,
    torn: Query<(&GlobalTransform, &ChildOf), Added<Torn>>,
    stalker: Query<&Transform, With<Player>>,
    mut grass: Local<DryGrass>,
) {
    let Some(ear) = ear(&mode, &phase, &listener) else {
        return;
    };
    let now = time.elapsed_secs();
    let before = now - time.delta_secs();
    let audible: Vec<Sensed> = senses.around(ear, CULL).collect();
    let heard_by = |anomaly: Entity| {
        audible
            .iter()
            .find(|near| near.hit.entity == anomaly)
            .map(|near| (near.hit.across, near.class))
    };
    for (bubble, at, parent) in &bubbles {
        if let Some(heard) = heard_by(parent.parent()).filter(|_| bubble.bursts(before, now)) {
            cue(&mut commands, &sounds.pop, at.translation(), heard, 0.5);
        }
    }
    if let Some((thread, parent)) = torn.iter().next()
        && let Some(heard) = heard_by(parent.parent())
    {
        cue(
            &mut commands,
            &sounds.tear,
            thread.translation(),
            heard,
            0.7,
        );
    }
    if let Ok(stalker) = stalker.single() {
        let at = stalker.translation;
        let on_heat = senses
            .field()
            .near(at, 0.0)
            .find(|hit| hit.kind == AnomalyKind::HeatPatch);
        let heard = on_heat.and_then(|hit| heard_by(hit.entity));
        if grass.crackles(at, on_heat.is_some())
            && let Some(heard) = heard
        {
            cue(&mut commands, &sounds.crackle, at, heard, 0.6);
        }
    }
}

/// A seamless loop of `seconds`: `sample(t, noise)`, its white noise the
/// same every pass. Every tone in it must run whole cycles in the loop; it
/// is run over the loop once first, so the filters it keeps start where
/// they end.
fn seamless(seconds: f32, seed: u64, mut sample: impl FnMut(f32, f32) -> f32) -> Arc<[u8]> {
    let count = (seconds * SAMPLE_RATE as f32) as usize;
    let mut rng = XorShift64::new(seed);
    let white: Vec<f32> = (0..count).map(|_| rng.next_f32() * 2.0 - 1.0).collect();
    let time = |i: usize| i as f32 / SAMPLE_RATE as f32;
    for (i, &noise) in white.iter().enumerate() {
        sample(time(i), noise);
    }
    let samples: Vec<f32> = white
        .iter()
        .enumerate()
        .map(|(i, &noise)| sample(time(i), noise))
        .collect();
    encode_wav(count, samples)
}

/// A one-shot of `seconds` from `sample(t, noise)`.
fn once(seconds: f32, seed: u64, mut sample: impl FnMut(f32, f32) -> f32) -> Arc<[u8]> {
    let count = (seconds * SAMPLE_RATE as f32) as usize;
    let mut rng = XorShift64::new(seed);
    let samples: Vec<f32> = (0..count)
        .map(|i| sample(i as f32 / SAMPLE_RATE as f32, rng.next_f32() * 2.0 - 1.0))
        .collect();
    encode_wav(count, samples)
}

/// A tone with its second and third harmonics.
fn reed(frequency: f32, t: f32) -> f32 {
    let phase = TAU * frequency * t;
    phase.sin() + 0.45 * (2.0 * phase).sin() + 0.2 * (3.0 * phase).sin()
}

/// A bald's tone at `t` seconds: 31 and 31.3 Hz with their harmonics, beating
/// at 0.3 Hz, and an octave pair, 62 and 62.6 Hz, as loud as the fundamental:
/// laptop speakers barely play 31 Hz, so the octave carries the hum there. Its
/// third-of-a-cycle phase keeps the peak where the fundamental alone had it.
fn bald_thrum(t: f32) -> f32 {
    let octave = |frequency: f32| (TAU * frequency * t + TAU / 3.0).sin();
    (reed(31.0, t) + reed(31.3, t)) * 0.21 + (octave(62.0) + octave(62.6)) * 0.25
}

/// Seconds in each loop: whole cycles of every tone in it.
fn hum_loop(hum: Hum) -> Arc<[u8]> {
    let (mut low, mut air, mut spark) = (0.0, 0.0, 0.0);
    match hum {
        // 31/31.3 and 62/62.6 Hz beat at 0.3 and 0.6 Hz; 10 s holds whole
        // cycles of all four.
        Hum::BaldThrum => seamless(10.0, 0xBA1D, |t, noise| {
            low += (noise - low) * 0.01;
            bald_thrum(t) + low * 0.4
        }),
        Hum::BaldHiss => seamless(4.0, 0xB415, |t, noise| {
            low += (noise - low) * 0.08;
            air += (noise - air) * 0.35;
            let swell = 0.6 + 0.4 * (TAU * 0.5 * t).sin();
            (low * 1.2 + (air - low) * 0.4) * swell * 0.6
        }),
        // Two slow stick-slip creaks, wood and gristle.
        Hum::GrinderCreak => seamless(6.0, 0x6C1E, |t, noise| {
            low += (noise - low) * 0.02;
            let creak = |start: f32, rate: f32| {
                let age = t - start;
                if !(0.0..1.2).contains(&age) {
                    return 0.0;
                }
                let pulse = (age * rate).fract() / rate;
                (TAU * 180.0 * pulse).sin() * (-pulse * 60.0).exp() * (PI * age / 1.2).sin()
            };
            (creak(0.8, 18.0) + creak(3.6, 14.0)) * 0.7 + low * 0.2
        }),
        Hum::JellyFizz => seamless(3.0, 0xF122, |_, noise| {
            low += (noise - low) * 0.4;
            if noise > 0.985 {
                spark = 1.0;
            }
            spark *= 0.993;
            (noise - low) * spark * 0.8
        }),
        // A breathy whistle with a 5 Hz vibrato.
        Hum::GhostWhistle => seamless(3.0, 0x6057, |t, noise| {
            air += (noise - air) * 0.3;
            let phase = TAU * 880.0 * t + 2.0 * (TAU * 5.0 * t).sin();
            phase.sin() * 0.35 + (noise - air) * phase.sin().abs() * 0.25
        }),
        // A 100 Hz mains buzz, odd harmonics, over a sparking hiss.
        Hum::BoltBuzz => seamless(2.0, 0xB0B2, |t, noise| {
            air += (noise - air) * 0.5;
            if noise > 0.97 {
                spark = 1.0;
            }
            spark *= 0.995;
            let buzz: f32 = [1.0, 3.0, 5.0, 7.0]
                .iter()
                .map(|k| (TAU * 100.0 * k * t).sin() / k)
                .sum();
            buzz * 0.35 + (noise - air) * (0.15 + spark * 0.5)
        }),
        Hum::HeatWhine => seamless(2.0, 0x4EA7, |t, _| {
            let wobble = 0.85 + 0.15 * (TAU * 2.0 * t).sin();
            ((TAU * 6200.0 * t).sin() * 0.18 + (TAU * 6250.0 * t).sin() * 0.05) * wobble
        }),
        // Rolled ticks, seven a second, and a breeze.
        Hum::ShimmerTick => seamless(2.0, 0x5417, |t, noise| {
            low += (noise - low) * 0.03;
            air += (noise - air) * 0.6;
            let tick = |age: f32| {
                (noise - air) * (-age * 300.0).exp()
                    + (TAU * 2400.0 * age).sin() * (-age * 200.0).exp() * 0.3
            };
            let age = (t * 7.0).fract() / 7.0;
            let roll = (age - 1.0 / 28.0).rem_euclid(1.0 / 7.0);
            let breeze = low * 1.5 * (0.7 + 0.3 * (TAU * 0.5 * t).sin());
            tick(age) * 0.8 + tick(roll) * 0.4 + breeze
        }),
        // Three flies, each a buzzing saw that wobbles in pitch and swells.
        Hum::Flies => seamless(2.0, 0xF11E, |t, _| {
            [(190.0, 3.0), (205.0, 2.5), (221.5, 3.5)]
                .iter()
                .map(|&(frequency, swell)| {
                    let phase = TAU * frequency * t + 0.8 * (TAU * 1.5 * t).sin();
                    let saw: f32 = (1..=6).map(|k| (phase * k as f32).sin() / k as f32).sum();
                    saw * (0.55 + 0.45 * (TAU * swell * t).sin()) * 0.12
                })
                .sum()
        }),
    }
}

/// A bubble bursting on the jelly: a short rising plop.
fn pop() -> Arc<[u8]> {
    once(0.12, 0x9091, |t, noise| {
        let tone = (TAU * (320.0 + 1200.0 * t) * t).sin() * (-t * 40.0).exp();
        tone * 0.6 + noise * (-t * 300.0).exp() * 0.2
    })
}

/// A ghost's whirl breaking: a gust swelling in fast and dying away.
fn gust() -> Arc<[u8]> {
    let (mut low, mut mid) = (0.0, 0.0);
    once(1.4, 0x6057_0001, |t, noise| {
        low += (noise - low) * 0.06;
        mid += (noise - mid) * 0.25;
        let envelope = (t / 0.15).min(1.0) * (-(t - 0.15).max(0.0) * 2.5).exp();
        (low * 2.4 + (mid - low) * 0.6) * envelope
    })
}

/// A bolt striking: a crack, then thunder rolling away.
fn strike() -> Arc<[u8]> {
    let mut low = 0.0;
    once(3.5, 0x57B1, |t, noise| {
        low += (noise - low) * 0.02;
        let crack = noise * (-t * 60.0).exp();
        let roll = 0.6 + 0.4 * (TAU * 7.0 * t).sin();
        let thunder = low * 3.5 * (t / 0.08).min(1.0) * (-t * 1.1).exp() * roll;
        crack + thunder
    })
}

/// Dry crackling, `seconds` long: sparks where the noise passes `threshold`,
/// thinned toward the high end by `thin`.
fn crackle(seed: u64, seconds: f32, threshold: f32, thin: f32) -> Arc<[u8]> {
    let (mut low, mut spark) = (0.0, 0.0);
    once(seconds, seed, |t, noise| {
        low += (noise - low) * thin;
        if noise > threshold {
            spark = 1.0;
        }
        spark *= 0.98;
        (noise - low) * spark * (1.0 - t / seconds) * 0.9
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::audio::assert_volumed;
    use crate::player::Player;
    use crate::world::{CreatureCue, CreatureKind, CreatureSound, Swarm, WorldClock};
    use crate::zone::senses::{Bubble, Torn};
    use crate::zone::{Anomaly, AnomalyDischarged, Cycle, Landing, NutLanded};

    #[test]
    // Each loop sounds only in its anomaly's phase and within its reach of
    // the edge (here an l one's, 15 m for the main voice); nothing sounds
    // past the cull.
    fn each_anomaly_hums_only_in_its_phase_and_reach() {
        use Stir::*;
        let at = |hum, stir, across| loudness(hum, stir, across, SizeClass::L);
        assert!(at(Hum::BaldThrum, Armed, 14.0) > 0.0 && at(Hum::BaldThrum, Armed, 16.0) == 0.0);
        assert_eq!(at(Hum::BaldThrum, Dormant, 1.0), 0.0);
        assert!(at(Hum::BaldHiss, Armed, 5.0) > 0.0 && at(Hum::BaldHiss, Armed, 7.0) == 0.0);
        assert_eq!(at(Hum::GrinderCreak, Armed, 2.0), 0.0);
        assert!(at(Hum::GrinderCreak, Fed { ago: 10.0 }, 5.0) > 0.0);
        assert_eq!(at(Hum::GrinderCreak, Fed { ago: 200.0 }, 5.0), 0.0);
        assert!(at(Hum::JellyFizz, Armed, 14.5) > 0.0 && at(Hum::JellyFizz, Armed, 15.5) == 0.0);
        let whistle = |left| at(Hum::GhostWhistle, Rising { left }, 5.0);
        assert!(0.0 < whistle(2.9) && whistle(2.9) < whistle(0.5));
        assert_eq!(at(Hum::GhostWhistle, Spent, 5.0), 0.0);
        assert_eq!(at(Hum::GhostWhistle, Active, 5.0), 0.0);
        let buzz = |left| at(Hum::BoltBuzz, Warning { left }, 5.0);
        assert!(0.0 < buzz(1.4) && buzz(1.4) < buzz(0.1));
        assert_eq!(at(Hum::BoltBuzz, Struck { ago: 3.0 }, 5.0), 0.0);
        assert!(at(Hum::HeatWhine, Armed, 14.0) > 0.0 && at(Hum::HeatWhine, Armed, 16.0) == 0.0);
        assert!(at(Hum::ShimmerTick, Active, 10.0) > 0.0);
        assert_eq!(at(Hum::ShimmerTick, Armed, 10.0), 0.0);
        for kind in [
            AnomalyKind::BurningFluff,
            AnomalyKind::Shadow,
            AnomalyKind::SilverCobweb,
        ] {
            assert!(hums(kind).is_empty(), "{kind:?}");
        }
        for hum in Hum::ALL {
            for stir in [
                Armed,
                Active,
                Fed { ago: 1.0 },
                Rising { left: 0.1 },
                Warning { left: 0.1 },
            ] {
                assert_eq!(at(hum, stir, CULL), 0.0, "{hum:?}");
            }
        }
    }

    /// A phase in which `hum` sounds.
    fn sounding(hum: Hum) -> Stir {
        match hum {
            Hum::GrinderCreak => Stir::Fed { ago: 1.0 },
            Hum::GhostWhistle => Stir::Rising { left: 1.0 },
            Hum::BoltBuzz => Stir::Warning { left: 1.0 },
            Hum::ShimmerTick => Stir::Active,
            _ => Stir::Armed,
        }
    }

    #[test]
    // A kind's main voice carries its class's reach (3 m for xs to 25 m for
    // xxl), its other voices the same share of it as before, and each is
    // silent at its own reach.
    fn every_voice_carries_its_classs_reach_and_a_kinds_voices_keep_their_ratio() {
        use AnomalyKind::*;
        for class in SizeClass::ALL {
            assert!(CULL >= class.sound_reach(), "{class:?}");
            for kind in [
                MosquitoBald,
                MeatGrinder,
                WitchsJelly,
                MerryGhost,
                Lightning,
                HeatPatch,
                CrawlingShimmer,
            ] {
                let voices = hums(kind);
                let main = voices[0];
                assert!((main.carries(class) - class.sound_reach()).abs() < 1e-4);
                for &hum in voices {
                    let ratio = hum.reach().0 / main.reach().0;
                    assert!((hum.carries(class) / main.carries(class) - ratio).abs() < 1e-4);
                    assert!(hum.carries(class) <= 25.0 + 1e-4, "{hum:?}");
                    let (inside, edge) = (hum.carries(class) - 0.01, hum.carries(class));
                    assert!(loudness(hum, sounding(hum), inside, class) > 0.0);
                    assert_eq!(loudness(hum, sounding(hum), edge, class), 0.0);
                }
            }
        }
        // A bald's hiss stays at 6/15 of its thrum, and falls under 3 m for an
        // xs bald (1.2 m).
        let (thrum, hiss) = (Hum::BaldThrum, Hum::BaldHiss);
        assert!((hiss.carries(SizeClass::Xs) - 1.2).abs() < 1e-4);
        assert!((thrum.carries(SizeClass::Xxl) - 25.0).abs() < 1e-4);
        assert!((hiss.carries(SizeClass::Xxl) - 10.0).abs() < 1e-4);
        // The flies on remains keep their own 12 m whatever the class.
        for class in SizeClass::ALL {
            assert_eq!(Hum::Flies.carries(class), 12.0);
        }
    }

    /// A listener at the origin by day, the clips built, and the voices and
    /// cues synced every frame.
    fn ear(mode: AudioMode) -> App {
        let mut app = App::new();
        app.init_resource::<Assets<AudioSource>>()
            .insert_resource(mode)
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(Time::<()>::default())
            .insert_resource(WorldClock::at(12.0))
            .add_message::<AnomalyDischarged>()
            .add_message::<NutLanded>()
            .add_message::<CreatureSound>()
            .add_systems(
                Startup,
                (load_anomaly_sounds, super::super::nuts::load_nut_sounds),
            )
            .add_systems(
                Update,
                (
                    sync_anomaly_voices,
                    play_discharges,
                    play_whirls,
                    play_tells,
                ),
            );
        app.world_mut().spawn((
            SpatialListener::default(),
            GlobalTransform::from_translation(Vec3::new(0.0, 1.7, 0.0)),
        ));
        app
    }

    fn anomaly(app: &mut App, kind: AnomalyKind, index: u16, at: Vec3, cycle: Cycle) -> Entity {
        app.world_mut()
            .spawn((
                Anomaly::new(kind, index),
                cycle,
                GlobalTransform::from_translation(at),
            ))
            .id()
    }

    /// Amplitude of the partials within 1 Hz of `around`, from one loop of
    /// `tone` (a single-bin DFT per 0.1 Hz step).
    fn partial(tone: fn(f32) -> f32, seconds: f32, around: f32) -> f32 {
        let count = (seconds * SAMPLE_RATE as f32) as usize;
        let samples: Vec<f32> = (0..count)
            .map(|i| tone(i as f32 / SAMPLE_RATE as f32))
            .collect();
        let bins = (-9..=9).map(|step| around + step as f32 * 0.1);
        bins.map(|frequency| {
            let (re, im) = samples
                .iter()
                .enumerate()
                .fold((0.0, 0.0), |(re, im), (i, s)| {
                    let phase = TAU * frequency * i as f32 / SAMPLE_RATE as f32;
                    (re + s * phase.cos(), im + s * phase.sin())
                });
            (re * re + im * im) * 4.0 / (count * count) as f32
        })
        .sum::<f32>()
        .sqrt()
    }

    // Laptop speakers barely play 31 Hz: the 62 Hz overtone carries the
    // bald's hum there, as loud as the fundamental, with no louder peaks.
    #[test]
    fn a_bald_hums_an_octave_up_as_loud_as_its_fundamental() {
        let (fundamental, octave) = (
            partial(bald_thrum, 10.0, 31.15),
            partial(bald_thrum, 10.0, 62.3),
        );
        assert!(
            octave >= fundamental,
            "62 Hz {octave} < 31 Hz {fundamental}"
        );
        let peak = (0..(10 * SAMPLE_RATE))
            .map(|i| bald_thrum(i as f32 / SAMPLE_RATE as f32).abs())
            .fold(0.0, f32::max);
        assert!(peak <= 0.79, "peak {peak}");
    }

    fn step(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(seconds));
        app.update();
    }

    fn voices(app: &mut App) -> Vec<(Entity, Hum)> {
        let world = app.world_mut();
        let mut voices: Vec<_> = world
            .query::<&AnomalyVoice>()
            .iter(world)
            .map(|voice| (voice.source, voice.hum))
            .collect();
        voices.sort_by_key(|(source, hum)| (*source, *hum as u8));
        voices
    }

    fn cues(app: &mut App) -> Vec<AssetId<AudioSource>> {
        let world = app.world_mut();
        world
            .query_filtered::<&AudioPlayer, With<AnomalyCue>>()
            .iter(world)
            .map(|player| player.0.id())
            .collect()
    }

    #[test]
    // The clips are made once at startup; every voice plays the bank's
    // handle for its loop, and none adds a clip.
    fn the_clip_bank_is_built_once_and_every_voice_reuses_it() {
        let mut app = ear(AudioMode::Audible);
        app.update();
        let clips = app.world().resource::<Assets<AudioSource>>().len();
        for (i, x) in [5.0, -6.0].into_iter().enumerate() {
            anomaly(
                &mut app,
                AnomalyKind::MosquitoBald,
                i as u16,
                Vec3::new(x, 0.0, 0.0),
                Cycle::default(),
            );
        }
        step(&mut app, 0.05);
        step(&mut app, 0.05);
        assert_eq!(app.world().resource::<Assets<AudioSource>>().len(), clips);
        let bald = app.world().resource::<AnomalySounds>().hums[Hum::BaldThrum as usize].id();
        let world = app.world_mut();
        let hums: Vec<_> = world
            .query::<(&AnomalyVoice, &AudioPlayer)>()
            .iter(world)
            .filter(|(voice, _)| voice.hum == Hum::BaldThrum)
            .map(|(_, player)| player.0.id())
            .collect();
        assert_eq!(hums, [bald, bald]);
        assert_volumed(app.world_mut());
    }

    #[test]
    // A ghost whistles while it rises and falls silent as it whirls; a far
    // anomaly is culled; pausing silences every voice and muting mutes new
    // ones; all leave with the Zone.
    fn voices_follow_the_phase_and_leave_when_paused_and_with_the_zone() {
        let mut app = ear(AudioMode::Audible);
        app.update();
        let bald = anomaly(
            &mut app,
            AnomalyKind::MosquitoBald,
            0,
            Vec3::X * 5.0,
            Cycle::default(),
        );
        let rising = Cycle {
            calm_until: 2.0,
            next_strike: 0.0,
        };
        let ghost = anomaly(&mut app, AnomalyKind::MerryGhost, 1, Vec3::Z * 5.0, rising);
        anomaly(
            &mut app,
            AnomalyKind::MosquitoBald,
            2,
            Vec3::X * 90.0,
            Cycle::default(),
        );
        anomaly(
            &mut app,
            AnomalyKind::Shadow,
            3,
            Vec3::Z * -3.0,
            Cycle::default(),
        );
        let swarm = app
            .world_mut()
            .spawn((
                Swarm::lasting(100.0),
                GlobalTransform::from_translation(Vec3::X * 3.0),
            ))
            .id();
        step(&mut app, 0.05);
        let mut heard = vec![
            (bald, Hum::BaldThrum),
            (bald, Hum::BaldHiss),
            (ghost, Hum::GhostWhistle),
            (swarm, Hum::Flies),
        ];
        heard.sort_by_key(|(source, hum)| (*source, *hum as u8));
        assert_eq!(voices(&mut app), heard);
        let world = app.world_mut();
        for (settings, leaves) in world
            .query_filtered::<(&PlaybackSettings, &DespawnOnExit<AppState>), With<AnomalyVoice>>()
            .iter(world)
        {
            assert!(!settings.muted && leaves.0 == AppState::InGame);
        }

        step(&mut app, 2.0);
        assert!(!voices(&mut app).contains(&(ghost, Hum::GhostWhistle)));

        app.insert_resource(State::new(InGamePhase::Paused));
        step(&mut app, 0.05);
        assert!(voices(&mut app).is_empty());

        app.insert_resource(State::new(InGamePhase::Running));
        app.insert_resource(AudioMode::Muted);
        step(&mut app, 0.05);
        assert!(!voices(&mut app).is_empty());
        let world = app.world_mut();
        assert!(
            world
                .query_filtered::<&PlaybackSettings, With<AnomalyVoice>>()
                .iter(world)
                .all(|settings| settings.muted)
        );
        assert_volumed(app.world_mut());
    }

    #[test]
    // A bolt's two poles crack once; a bald slams once, and not again over
    // a nut's slam; a ghost bursts into its whirl with a gust and flushes
    // the birds; muted, nothing plays.
    fn a_bolt_cracks_once_a_bald_slams_once_and_a_ghost_flushes_the_birds() {
        let mut app = ear(AudioMode::Audible);
        app.update();
        let (strike, slam) = {
            let world = app.world();
            (
                world.resource::<AnomalySounds>().strike.id(),
                world.resource::<super::super::nuts::NutSounds>().slam.id(),
            )
        };
        // The anomaly that goes off (row 4) lies by the ear: an xs one,
        // heard to 3 m past its edge.
        let discharge = |app: &mut App, kind, center: f32, at: Vec3| {
            anomaly(app, kind, 4, Vec3::X * center, Cycle::default());
            app.world_mut()
                .resource_mut::<Messages<AnomalyDischarged>>()
                .write(AnomalyDischarged { index: 4, kind, at });
        };
        discharge(&mut app, AnomalyKind::Lightning, 4.0, Vec3::X * 10.0);
        discharge(&mut app, AnomalyKind::Lightning, 4.0, Vec3::X * 14.0);
        step(&mut app, 0.05);
        assert_eq!(cues(&mut app), [strike]);

        let mut nut = ear(AudioMode::Audible);
        nut.update();
        discharge(&mut nut, AnomalyKind::MosquitoBald, 4.0, Vec3::X * 10.0);
        nut.world_mut()
            .resource_mut::<Messages<NutLanded>>()
            .write(NutLanded {
                at: Vec3::X * 10.0,
                on: Landing::Bald,
            });
        step(&mut nut, 0.05);
        assert!(cues(&mut nut).is_empty());
        let mut taken = ear(AudioMode::Audible);
        taken.update();
        discharge(&mut taken, AnomalyKind::MosquitoBald, 4.0, Vec3::X * 10.0);
        step(&mut taken, 0.05);
        assert_eq!(cues(&mut taken), [slam]);
        assert_volumed(taken.world_mut());

        let mut ghost = ear(AudioMode::Audible);
        ghost.update();
        let whirls = Cycle {
            calm_until: 0.08,
            next_strike: 0.0,
        };
        anomaly(
            &mut ghost,
            AnomalyKind::MerryGhost,
            1,
            Vec3::Z * 5.0,
            whirls,
        );
        step(&mut ghost, 0.05);
        step(&mut ghost, 0.05);
        let gust = ghost.world().resource::<AnomalySounds>().gust.id();
        assert_eq!(cues(&mut ghost), [gust]);
        assert_volumed(ghost.world_mut());
        let flushed: Vec<_> = ghost
            .world_mut()
            .resource_mut::<Messages<CreatureSound>>()
            .drain()
            .map(|sound| (sound.kind, sound.cue))
            .collect();
        assert_eq!(flushed, [(CreatureKind::Sparrow, CreatureCue::Wings)]);

        // Both xs discharges are within CULL but beyond their 3 m reach.
        for kind in [AnomalyKind::Lightning, AnomalyKind::MosquitoBald] {
            let mut far = ear(AudioMode::Audible);
            far.update();
            discharge(&mut far, kind, 10.0, Vec3::X * 10.0);
            step(&mut far, 0.05);
            assert!(cues(&mut far).is_empty(), "{kind:?}");
        }

        let mut far_ghost = ear(AudioMode::Audible);
        far_ghost.update();
        anomaly(
            &mut far_ghost,
            AnomalyKind::MerryGhost,
            1,
            Vec3::Z * 8.0,
            Cycle {
                calm_until: 0.08,
                next_strike: 0.0,
            },
        );
        step(&mut far_ghost, 0.05);
        step(&mut far_ghost, 0.05);
        assert!(cues(&mut far_ghost).is_empty(), "gust");

        let mut muted = ear(AudioMode::Muted);
        muted.update();
        discharge(&mut muted, AnomalyKind::Lightning, 4.0, Vec3::X * 10.0);
        step(&mut muted, 0.05);
        assert!(cues(&mut muted).is_empty());
    }

    #[test]
    fn a_nut_slam_is_heard_only_within_its_xs_balds_reach() {
        for (across, heard) in [(2.0, true), (10.0, false)] {
            let mut app = ear(AudioMode::Audible);
            app.add_message::<crate::zone::PouchChanged>()
                .add_systems(Update, super::super::nuts::play_nut_sounds);
            app.update();
            let at = Vec3::X * (4.5 + across);
            anomaly(&mut app, AnomalyKind::MosquitoBald, 0, at, Cycle::default());
            app.world_mut()
                .resource_mut::<Messages<NutLanded>>()
                .write(NutLanded {
                    at,
                    on: Landing::Bald,
                });
            step(&mut app, 0.05);
            let slam = app.world().resource::<NutSounds>().slam.id();
            let slams = {
                let world = app.world_mut();
                world
                    .query::<&AudioPlayer>()
                    .iter(world)
                    .filter(|player| player.0.id() == slam)
                    .count()
            };
            assert_eq!(slams, usize::from(heard), "{across} m past the edge");
            assert_volumed(app.world_mut());
        }
    }

    #[test]
    // A jelly's bubbles pop as they burst, a torn cobweb crackles once, and
    // heat-dry grass crackles under a stalker walking it, not standing.
    fn bubbles_pop_cobwebs_tear_and_scorched_grass_crackles_underfoot() {
        for (center, heard) in [(3.0, true), (8.0, false)] {
            let mut app = ear(AudioMode::Audible);
            app.update();
            let pop = app.world().resource::<AnomalySounds>().pop.id();
            let jelly = anomaly(
                &mut app,
                AnomalyKind::WitchsJelly,
                6,
                Vec3::X * center,
                Cycle::default(),
            );
            app.world_mut().spawn((
                Bubble::new(0.85),
                GlobalTransform::from_translation(Vec3::X * center),
                ChildOf(jelly),
            ));
            for _ in 0..10 {
                step(&mut app, 0.05);
            }
            assert_eq!(
                cues(&mut app),
                if heard { vec![pop] } else { vec![] },
                "pop at {center}"
            );

            let mut web = ear(AudioMode::Audible);
            web.update();
            let tear = web.world().resource::<AnomalySounds>().tear.id();
            let cobweb = anomaly(
                &mut web,
                AnomalyKind::SilverCobweb,
                7,
                Vec3::X * center,
                Cycle::default(),
            );
            web.world_mut().spawn((
                Torn,
                GlobalTransform::from_translation(Vec3::X * center),
                ChildOf(cobweb),
            ));
            step(&mut web, 0.05);
            step(&mut web, 0.05);
            assert_eq!(
                cues(&mut web),
                if heard { vec![tear] } else { vec![] },
                "tear at {center}"
            );
        }

        let crackles = |walk: f32, center: f32| {
            let mut heat = ear(AudioMode::Audible);
            heat.update();
            anomaly(
                &mut heat,
                AnomalyKind::HeatPatch,
                5,
                Vec3::X * center,
                Cycle::default(),
            );
            let stalker = heat
                .world_mut()
                .spawn((Player::default(), Transform::default()))
                .id();
            for i in 0..20 {
                heat.world_mut()
                    .get_mut::<Transform>(stalker)
                    .unwrap()
                    .translation
                    .x = center + i as f32 * walk;
                step(&mut heat, 0.05);
            }
            cues(&mut heat).len()
        };
        assert!(crackles(0.06, 0.0) >= 1);
        assert_eq!(crackles(0.0, 0.0), 0);
        // Radius 12 m, class M: 12 m past the edge exceeds its 10 m reach.
        assert_eq!(crackles(0.06, 24.0), 0);
    }
}
