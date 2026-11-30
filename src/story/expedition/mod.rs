//! Chapter 4: the last walk, to the Golden Sphere with Arthur. Red meets
//! Arthur at the Borscht's door at night and walks the Chapter 4 track
//! through the breach, the suburbs, over the embankment, along the marsh
//! and over the ridge to the quarry. The walk moves through `Leg`s on how far
//! Red has come (`legs.rs`, a pure rule); each leg sets the night's hour and
//! holds the clock, and while it is under way (`Expedition::UnderWay`) the
//! vehicles and the rescue helicopter stay out of it.

mod legs;

pub(crate) use legs::{Leg, Walk};

use bevy::prelude::*;

use crate::player::Player;
use crate::save::SaveRestored;
use crate::states::{CutScene, Expedition, InGamePhase};
use crate::world::WorldClock;

use super::{Chapter, Finished};
use legs::{WalkFacts, hour, next_leg};

pub(crate) struct ExpeditionPlugin;

/// A leg has begun (once per leg change, never for a restored save).
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct LegBegan(pub Leg);

/// Seconds a leg's cut scene has to start before the leg counts it over.
const SCENE_START: f32 = 1.0;

impl Plugin for ExpeditionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Walk>()
            .add_message::<LegBegan>()
            .add_systems(
                Update,
                (end_on_restore, advance_walk, enter_leg)
                    .chain()
                    .run_if(in_state(InGamePhase::Running)),
            );
    }
}

/// Moves the walk on to its next leg when Red has earned it.
fn advance_walk(
    time: Res<Time>,
    (chapter, finished): (Res<Chapter>, Res<Finished>),
    scene: Res<State<CutScene>>,
    mut walk: ResMut<Walk>,
    stalkers: Query<&Transform, With<Player>>,
) {
    let Ok(red) = stalkers.single() else {
        return;
    };
    let now = time.elapsed_secs();
    let seconds = now - walk.since;
    let facts = WalkFacts {
        red: red.translation.xz(),
        arthur: None,
        chapter_one_done: chapter.done() || finished.0.contains(&1),
        scene_over: seconds > SCENE_START && *scene.get() == CutScene::Off,
        seconds,
    };
    if let Some(leg) = next_leg(walk.leg, &facts) {
        walk.leg = leg;
        walk.since = now;
    }
}

/// Acts once on a leg's start: tells the story, sets the night's hour and
/// holds it there, and puts the walk under way or ends it.
fn enter_leg(
    mut walk: ResMut<Walk>,
    mut clock: ResMut<WorldClock>,
    mut finished: ResMut<Finished>,
    mut next: ResMut<NextState<Expedition>>,
    mut began: MessageWriter<LegBegan>,
) {
    if walk.entered == Some(walk.leg) {
        return;
    }
    let leg = walk.leg;
    walk.entered = Some(leg);
    began.write(LegBegan(leg));
    if let Some(hour) = hour(leg) {
        clock.skip_to(hour);
        clock.hold();
    }
    match leg {
        Leg::Staging => next.set(Expedition::UnderWay),
        Leg::Done => {
            finished.0.insert(4);
            clock.release(0.0);
            next.set(Expedition::Off);
        }
        _ => {}
    }
}

/// A load in place ends a walk under way; the save says where it stands.
fn end_on_restore(
    mut restored: MessageReader<SaveRestored>,
    mut next: ResMut<NextState<Expedition>>,
) {
    if restored.read().count() > 0 {
        next.set(Expedition::Off);
    }
}
