//! Arthur's sacrifice at the quarry's rim: the grinder's authored death.
//! Spared and bolting in the rim's scene, he steps into the ramp grinder; a
//! scripted cue ([`Sacrifice`]) starts his grinder death there, on screen,
//! reports the grinder's discharge and hands his outcome to the remains once,
//! whether the scene plays out or is skipped. It writes no `Died`: there is
//! no death splash and no retry, and the walk goes on past the spent grinder.

use bevy::prelude::*;

use super::{Arthur, Leg, Walk, WalkScene};
use crate::player::{
    Cause, DeathClock, DeathMotion, DeathOutcome, Dying, Respawn, Unreported, Who, begin_dying,
    dying, outcome,
};
use crate::zone::chapter_four::ramp_grinder;
use crate::zone::{Anomaly, AnomalyDischarged, AnomalyKind, Cycle, GRINDER_REST, Spared};

/// The scripted cue: the ramp grinder has `victim` (Arthur). It carries
/// the grinder's placement row and the motion his body plays.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct Sacrifice {
    pub victim: Entity,
    pub index: u16,
    pub motion: DeathMotion,
}

/// Arthur bolting for the grinder, spared on the way and not yet taken.
type Bolting = (With<Arthur>, With<Spared>, Without<Dying>);
/// Arthur as the scene ends: where he is, whether the grinder has him, and
/// his outcome if it is still held.
type Handover<'a> = (&'a Transform, Has<Dying>, Option<&'a Unreported>);

/// The ramp grinder across the way down, known by its place.
pub(super) fn is_ramp_grinder(anomaly: &Anomaly, place: &Transform) -> bool {
    anomaly.kind == AnomalyKind::MeatGrinder
        && place.translation.xz().distance(ramp_grinder()) < 1.0
}

/// How the ramp grinder's death of Arthur is put down.
fn ramp_cause(index: u16) -> Cause {
    Cause::Anomaly {
        kind: AnomalyKind::MeatGrinder,
        index,
    }
}

/// Cues the sacrifice once Arthur, spared and bolting, is inside the ramp
/// grinder's reach.
pub(super) fn reach_grinder(
    walk: Res<Walk>,
    arthurs: Query<(Entity, &Transform), Bolting>,
    grinders: Query<(&Anomaly, &Transform), Without<Arthur>>,
    mut cues: MessageWriter<Sacrifice>,
) {
    if walk.leg != Leg::Rim {
        return;
    }
    let Some((grinder, place)) = grinders.iter().find(|(a, p)| is_ramp_grinder(a, p)) else {
        return;
    };
    for (victim, pose) in &arthurs {
        if pose.translation.xz().distance(place.translation.xz()) < grinder.radius {
            cues.write(Sacrifice {
                victim,
                index: grinder.index,
                motion: DeathMotion::Grinder,
            });
        }
    }
}

/// Starts the cued death, reports the grinder going off and lays it to
/// rest; the outcome waits for the motion's beat (`report_deaths`).
pub(super) fn take_sacrifice(
    mut commands: Commands,
    (time, clock): (Res<Time>, Res<DeathClock>),
    mut cues: MessageReader<Sacrifice>,
    mut discharges: MessageWriter<AnomalyDischarged>,
    arthurs: Query<&Transform, With<Arthur>>,
    mut grinders: Query<(&Anomaly, &mut Cycle)>,
) {
    for cue in cues.read() {
        let Ok(pose) = arthurs.get(cue.victim) else {
            continue;
        };
        let at = pose.translation;
        let death = (Who::Arthur, ramp_cause(cue.index), at);
        begin_dying(
            &mut commands,
            (cue.victim, pose),
            cue.motion,
            death,
            clock.0,
        );
        discharges.write(AnomalyDischarged {
            index: cue.index,
            kind: AnomalyKind::MeatGrinder,
            at,
        });
        for (_, mut cycle) in grinders.iter_mut().filter(|(a, _)| a.index == cue.index) {
            cycle.calm_until = time.elapsed_secs() + GRINDER_REST;
        }
    }
}

/// As the rim's scene ends, or is skipped, and before `close_walk_scene`
/// takes Arthur away: hands his outcome on now if it is still held, or, if
/// he never reached the grinder, has the grinder take him at once (its
/// discharge and his outcome, at its centre). Once either way. A respawn
/// that cuts the scene (Red died, or a save was loaded) undoes the walk to
/// before it, so then nothing is handed on.
pub(super) fn end_sacrifice(
    scene: Option<Res<WalkScene>>,
    clock: Res<DeathClock>,
    mut respawns: MessageReader<Respawn>,
    (mut outcomes, mut discharges): (
        MessageWriter<DeathOutcome>,
        MessageWriter<AnomalyDischarged>,
    ),
    arthurs: Query<Handover, With<Arthur>>,
    grinders: Query<(&Anomaly, &Transform), Without<Arthur>>,
) {
    let cut_short = respawns.read().count() > 0;
    if cut_short || scene.as_deref() != Some(&WalkScene(Leg::Rim)) {
        return;
    }
    let Some((grinder, place)) = grinders.iter().find(|(a, p)| is_ramp_grinder(a, p)) else {
        return;
    };
    for (pose, dying_now, held) in &arthurs {
        if let Some(held) = held {
            outcomes.write(held.0);
        } else if !dying_now {
            let at = place.translation;
            let body = Transform {
                translation: at,
                ..*pose
            };
            let wrung = dying(DeathMotion::Grinder, &body, clock.0);
            outcomes.write(outcome(Who::Arthur, ramp_cause(grinder.index), at, &wrung));
            discharges.write(AnomalyDischarged {
                index: grinder.index,
                kind: AnomalyKind::MeatGrinder,
                at,
            });
        }
    }
}
