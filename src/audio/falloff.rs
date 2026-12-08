//! The one distance law of the game's positional sounds: the nearer the
//! source, the louder, and silent at its class's reach.
//!
//! The listener is the audio `Ears` (the camera's `ViewFocus`, on the
//! stalker's side of the view), so loudness follows the listener-to-source
//! distance, never the camera's height: the shoulder view and the zoom hear the
//! same sound at the same distance alike.

use bevy::audio::{SpatialListener, SpatialScale};
use bevy::prelude::*;

/// How far a class of sound carries, in meters from its source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Reach {
    /// A creature's step.
    Footstep,
    /// A creature's body landing or striking the ground.
    Impact,
    /// Wings, or a bird or beast landing.
    Wings,
    /// A Mutt's whine.
    Whine,
    /// A creature's call.
    Voice,
    /// A yelp.
    Yelp,
    /// A growl, an alarm, a strike.
    Growl,
    /// A bird's call.
    BirdCall,
    /// A nut's clink or plop.
    Clink,
    /// A Perimeter gun's fire.
    Gun,
    /// A machine's blast.
    Blast,
    /// A helicopter's rotor.
    Rotor,
    /// A sound with a reach of its own: an anomaly's voice, by meters from its
    /// edge (`SizeClass::sound_reach`).
    Within(f32),
}

impl Reach {
    /// Meters from the source where the sound is gone.
    pub(super) fn metres(self) -> f32 {
        match self {
            Self::Footstep => 38.0,
            Self::Impact => 40.0,
            Self::Clink => 45.0,
            Self::Wings => 51.0,
            Self::Whine => 62.0,
            Self::Voice => 76.0,
            Self::Yelp => 96.0,
            Self::Growl => 108.0,
            Self::BirdCall => 155.0,
            Self::Rotor => 400.0,
            Self::Gun => 650.0,
            Self::Blast => 900.0,
            Self::Within(metres) => metres.max(1.0),
        }
    }

    /// Meters inside which the sound is at full strength, the law's floor
    /// (never under 1 m).
    pub(super) fn floor(self) -> f32 {
        (self.metres() / FLOOR_SHARE).max(1.0)
    }
}

/// A reach's floor is this share of it.
const FLOOR_SHARE: f32 = 8.0;
/// The cut-off takes the last 30% of the reach.
const CUT_SHARE: f32 = 0.3;

/// Loudness (0 to 1) of a sound of class `reach` heard from `distance`
/// meters: inverse distance beyond the class's floor, eased smoothly to 0 at
/// the reach, so it falls monotonely and never ends in a cliff.
pub(super) fn gain(distance: f32, reach: Reach) -> f32 {
    let (floor, end) = (reach.floor(), reach.metres());
    if distance >= end {
        return 0.0;
    }
    let inverse = floor / distance.max(floor);
    let t = ((distance / end - (1.0 - CUT_SHARE)) / CUT_SHARE).clamp(0.0, 1.0);
    inverse * (1.0 - t * t * (3.0 - 2.0 * t))
}

/// The spatial scale that leaves the loudness to [`gain`]: the engine's own
/// 1/d^2 attenuation (rodio's panner) stays at full strength within the
/// reach, so it only pans.
pub(super) fn engine_scale(reach: Reach) -> SpatialScale {
    SpatialScale::new(1.0 / reach.metres())
}

/// Meters between the ears of the game's listener.
const EAR_GAP: f32 = 0.85;

/// The game's one listener, which hears a sound on its +X (the screen's right)
/// louder on the right. The template's `ears` swaps the ear offsets for that:
/// rodio 0.22 gives the louder channel to the ear farther from the source
/// (`rodio_pans_toward_the_far_ear`).
pub(crate) fn listener() -> SpatialListener {
    gt_sound::ears(EAR_GAP)
}

/// How far `at` lies from the ears: along the ground plus the height
/// difference. The camera's own height is not a part of it.
pub(super) fn distance(ears: Vec3, at: Vec3) -> f32 {
    ears.xz().distance(at.xz()).hypot(ears.y - at.y)
}

#[cfg(test)]
mod tests {
    use std::num::NonZero;

    use super::*;
    use crate::zone::footprint::SizeClass;

    const CLASSES: [Reach; 13] = [
        Reach::Footstep,
        Reach::Impact,
        Reach::Wings,
        Reach::Whine,
        Reach::Voice,
        Reach::Yelp,
        Reach::Growl,
        Reach::BirdCall,
        Reach::Clink,
        Reach::Gun,
        Reach::Blast,
        Reach::Rotor,
        Reach::Within(15.0),
    ];

    #[test]
    fn every_class_is_full_at_one_meter_and_gone_at_its_reach() {
        for reach in CLASSES {
            assert_eq!(gain(1.0, reach), 1.0, "{reach:?} at 1 m");
            assert_eq!(gain(reach.metres(), reach), 0.0, "{reach:?} at its reach");
            assert_eq!(gain(reach.metres() * 3.0, reach), 0.0, "{reach:?} past it");
            let middle = gain(reach.metres() * 0.5, reach);
            assert!(
                (0.05..0.5).contains(&middle),
                "{reach:?} at half its reach is {middle}"
            );
        }
    }

    #[test]
    fn loudness_falls_strictly_beyond_the_floor_and_never_rises() {
        for reach in CLASSES {
            let end = reach.metres();
            let mut last = gain(0.0, reach);
            for step in 1..=400 {
                let now = gain(end * step as f32 / 400.0, reach);
                assert!(now <= last, "{reach:?} rises at step {step}");
                if end * step as f32 / 400.0 > reach.floor() && now > 0.0 {
                    assert!(now < last, "{reach:?} does not fall at step {step}");
                }
                last = now;
            }
        }
    }

    #[test]
    fn the_cut_off_is_smooth_not_a_cliff() {
        for reach in CLASSES {
            let end = reach.metres();
            assert!(gain(end - 0.01 * end, reach) < 0.01, "{reach:?}");
        }
    }

    #[test]
    fn an_anomalys_main_voice_carries_3_m_for_xs_to_25_m_for_xxl() {
        assert_eq!(SizeClass::Xs.sound_reach(), 3.0);
        assert_eq!(SizeClass::Xxl.sound_reach(), 25.0);
        let reaches = SizeClass::ALL.map(SizeClass::sound_reach);
        assert!(
            reaches.windows(2).all(|pair| pair[0] < pair[1]),
            "{reaches:?}"
        );
        // Through the one law: silent at the reach, heard just inside it.
        for class in SizeClass::ALL {
            let reach = Reach::Within(class.sound_reach());
            assert!(gain(class.sound_reach() - 0.1, reach) > 0.0, "{class:?}");
            assert_eq!(gain(class.sound_reach(), reach), 0.0, "{class:?}");
        }
    }

    #[test]
    fn a_guns_reach_is_far_longer_than_a_footsteps() {
        assert!(gain(100.0, Reach::Gun) > 0.3);
        assert_eq!(gain(100.0, Reach::Footstep), 0.0);
    }

    /// The (left, right) gain rodio 0.22's panner, `rodio::source::Spatial`,
    /// gives a sound at `at` heard by `listener` posed at `pose`, fed as
    /// bevy_audio 0.20 feeds it: each ear is the listener's offset through its
    /// `GlobalTransform`, everything times the sound's `SpatialScale`.
    fn channel_gains(
        listener: &SpatialListener,
        pose: Transform,
        at: Vec3,
        scale: SpatialScale,
    ) -> (f32, f32) {
        let pose = GlobalTransform::from(pose);
        let scaled = |point: Vec3| (point * scale.0).to_array();
        let one = rodio::buffer::SamplesBuffer::new(
            NonZero::<u16>::MIN,
            NonZero::new(48_000).expect("a non-zero rate"),
            vec![1.0; 2],
        );
        let mut panned = rodio::source::Spatial::new(
            one,
            scaled(at),
            scaled(pose.transform_point(listener.left_ear_offset)),
            scaled(pose.transform_point(listener.right_ear_offset)),
        );
        let left = panned.next().expect("a left sample");
        let right = panned.next().expect("a right sample");
        (left, right)
    }

    #[test]
    fn a_sound_right_of_the_view_is_louder_on_the_right() {
        let focus = Vec3::new(840.0, 1.6, -108.0);
        for (yaw, pitch) in [(0.7, 0.98), (-2.4, 0.3), (3.0, 1.4)] {
            // The camera as `OrbitCamera::offset` and `follow_player` place it,
            // the ears at its focus facing as it does.
            let orbit = Quat::from_euler(EulerRot::YXZ, yaw, -pitch, 0.0);
            let camera = Transform::from_translation(focus + orbit * Vec3::Z * 40.0)
                .looking_at(focus, Vec3::Y);
            let ears = Transform::from_translation(focus).with_rotation(camera.rotation);
            let side = camera.right() * 10.0;
            for reach in CLASSES {
                let heard = |at: Vec3| channel_gains(&listener(), ears, at, engine_scale(reach));
                let (left, right) = heard(focus + side);
                assert!(
                    right > 1.5 * left,
                    "{reach:?} yaw {yaw}: a sound right of the view is L {left} R {right}"
                );
                let (left, right) = heard(focus - side);
                assert!(
                    left > 1.5 * right,
                    "{reach:?} yaw {yaw}: a sound left of the view is L {left} R {right}"
                );
                let (left, right) = heard(focus + camera.forward() * 10.0);
                assert!(
                    (left - right).abs() < 1e-3,
                    "{reach:?} yaw {yaw}: a sound ahead is L {left} R {right}"
                );
            }
        }
    }

    /// Why `listener` has its ears swapped.
    #[test]
    fn rodio_pans_toward_the_far_ear() {
        let stock = SpatialListener::new(EAR_GAP);
        let (left, right) = channel_gains(
            &stock,
            Transform::IDENTITY,
            Vec3::X * 10.0,
            engine_scale(Reach::Footstep),
        );
        assert!(
            left > 1.5 * right,
            "rodio no longer swaps the channels (L {left} R {right} for a source on the right \
             ear's side): make `gt_sound::ears` (rust-game-template) return \
             `SpatialListener::new(gap)`, bump the rev and delete this test"
        );
    }

    #[test]
    fn distance_is_the_ears_to_the_source_whatever_the_camera_height() {
        // The ears sit at the focus; a camera shoulder-high or at the zoom's
        // height gives them the same pose, so the same source is as loud.
        let ears = Vec3::new(10.0, 1.7, 20.0);
        let source = Vec3::new(40.0, 1.7, 60.0);
        assert!((distance(ears, source) - 50.0).abs() < 1e-4);
        let near = gain(distance(ears, source), Reach::Gun);
        let again = gain(distance(ears, source), Reach::Gun);
        assert_eq!(near, again);
        // A height difference counts as distance.
        assert!(distance(ears, source + Vec3::Y * 12.0) > 50.0);
    }
}
