//! Quiet standing time belongs to the animator. These poses never request
//! gameplay movement, change posture, or reserve the controls.
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Gesture {
    Nose,
    Squat,
    Scratch,
}

impl Gesture {
    fn duration(self) -> f32 {
        match self {
            Self::Nose => 2.0,
            Self::Scratch => 2.6,
            Self::Squat => 2.4,
        }
    }
}

pub(super) const SQUAT_BLEND: Duration = Duration::from_millis(650);
const SEQUENCE: [Gesture; 4] = [
    Gesture::Nose,
    Gesture::Squat,
    Gesture::Scratch,
    Gesture::Squat,
];
const QUIET_SECONDS: [f32; 4] = [8.0, 10.0, 13.0, 15.0];

#[derive(Default)]
pub(super) struct IdleVariation {
    next: usize,
    quiet: f32,
    pub(super) cancel_squat: bool,
    active: Option<(Gesture, f32)>,
}

impl IdleVariation {
    pub(super) fn advance(&mut self, eligible: bool, dt: f32) {
        if !eligible {
            // A culled graph or physical owner may defer pose selection.
            // Keep the cancellation until the animator can release its clip.
            self.cancel_squat |= self.squatting();
            self.quiet = 0.0;
            self.active = None;
        } else if let Some((gesture, age)) = self.active {
            self.active = (age + dt < gesture.duration()).then_some((gesture, age + dt));
        } else {
            self.quiet += dt;
            if self.quiet >= QUIET_SECONDS[self.next] {
                self.active = Some((SEQUENCE[self.next], 0.0));
                self.quiet = 0.0;
                self.next = (self.next + 1) % SEQUENCE.len();
            }
        }
    }

    pub(super) fn hand_target(&self) -> Option<(Gesture, f32, f32)> {
        let (gesture @ (Gesture::Nose | Gesture::Scratch), age) = self.active? else {
            return None;
        };
        let progress = age / gesture.duration();
        let reach = (age.min(gesture.duration() - age) / 0.60).clamp(0.0, 1.0);
        Some((gesture, reach * reach * (3.0 - 2.0 * reach), progress))
    }

    pub(super) fn squatting(&self) -> bool {
        matches!(self.active, Some((Gesture::Squat, _)))
    }

    pub(super) fn squat_lowered(&self) -> bool {
        self.active.is_some_and(|(gesture, age)| {
            gesture == Gesture::Squat && age < gesture.duration() - SQUAT_BLEND.as_secs_f32()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_standing_alternates_hand_gestures_and_warmups_with_time_between() {
        let mut idle = IdleVariation::default();
        for (i, gesture) in SEQUENCE.into_iter().enumerate() {
            idle.advance(true, QUIET_SECONDS[i] - 0.25);
            assert!(idle.active.is_none());
            idle.advance(true, 0.25);
            assert_eq!(idle.active, Some((gesture, 0.0)));
            idle.advance(true, 0.75);
            if gesture == Gesture::Squat {
                assert!(idle.squat_lowered());
                idle.advance(true, 1.25);
                assert!(!idle.squat_lowered());
            } else {
                assert_eq!(idle.hand_target().unwrap().1, 1.0);
            }
            idle.advance(true, gesture.duration());
            assert!(idle.active.is_none());
        }
    }

    #[test]
    fn interruption_immediately_releases_every_pose_and_restarts_quiet_time() {
        let mut idle = IdleVariation::default();
        for _ in SEQUENCE {
            idle.advance(true, 16.0);
            idle.advance(true, 0.9);
            assert!(idle.active.is_some());
            idle.advance(false, 0.0);
            assert!(idle.hand_target().is_none() && !idle.squatting());
            idle.advance(true, 7.9);
            assert!(idle.active.is_none());
        }
    }
}
