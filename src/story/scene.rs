//! Chapter 1's props: the canisters in the Garage's bay under the silver
//! cobweb, the full empty three steps from them (on the floor, then carried
//! between Red and Kirill, then lashed on the galosh's deck), and the crawling
//! shimmer that the story sends across the marked road ahead of the galosh.

use bevy::prelude::*;

use super::{Chapter, ChapterGalosh, SHIMMER_MARKER, Stage, StoryRoot};
use crate::assets::{self, ARTIFACT_PREVIEWS, CANISTERS};
use crate::player::{DECK, Player};
use crate::zone::{Anomaly, AnomalyKind, Drift, garage, markers};

/// The full empty's model is true to the novel: its discs 46 cm apart.
const FULL_EMPTY_MODEL: usize = 11;
const CANISTER_SCALE: f32 = 1.6;
/// Half the canister pile's width, and a little: where the web begins.
pub(super) const CANISTER_REACH: f32 = 1.0;
/// Carried at the hands' height.
const CARRY_HEIGHT: f32 = 0.85;
/// How far past the road it is clear of it.
pub(super) const SHIMMER_CLEARANCE: f32 = 25.0;

#[derive(Component)]
pub(super) struct FullEmpty;

/// When the shimmer is clear of the road, in elapsed seconds, once it is sent.
#[derive(Resource, Default)]
pub(super) struct ShimmerCrossing(pub Option<f32>);

pub(super) fn spawn_scene(
    mut commands: Commands,
    server: Res<AssetServer>,
    roots: Query<Entity, With<StoryRoot>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let canisters = garage::canisters();
    commands.spawn((
        Transform::from_translation(canisters + Vec3::Y * 0.317 * CANISTER_SCALE)
            .with_rotation(Quat::from_rotation_y(garage::yaw()))
            .with_scale(Vec3::splat(CANISTER_SCALE)),
        WorldAssetRoot(assets::load_vehicle_scene(&server, CANISTERS)),
        ChildOf(root),
    ));
    commands.spawn((
        FullEmpty,
        Transform::from_translation(garage::full_empty()),
        WorldAssetRoot(
            server.load(GltfAssetLabel::Scene(0).from_asset(ARTIFACT_PREVIEWS[FULL_EMPTY_MODEL])),
        ),
        ChildOf(root),
    ));
}

/// Where the full empty is in each stage: on the Garage floor, carried
/// between Red and Kirill, on the galosh's deck, or delivered.
pub(super) fn carry_full_empty(
    chapter: Res<Chapter>,
    stalkers: Query<&Transform, (With<Player>, Without<FullEmpty>)>,
    kirill: Query<&Transform, (With<super::crew::Kirill>, Without<FullEmpty>)>,
    galoshes: Query<&Transform, (With<ChapterGalosh>, Without<FullEmpty>)>,
    mut empties: Query<(&mut Transform, &mut Visibility), With<FullEmpty>>,
) {
    let Ok((mut pose, mut shown)) = empties.single_mut() else {
        return;
    };
    let carried = match (stalkers.single(), kirill.single()) {
        (Ok(red), Ok(kirill)) => red.translation.midpoint(kirill.translation),
        _ => garage::full_empty(),
    };
    let at = match chapter.stage {
        Stage::Carry => Some(carried + Vec3::Y * CARRY_HEIGHT),
        Stage::Return => galoshes
            .single()
            .ok()
            .map(|galosh| galosh.transform_point(Vec3::new(0.0, DECK, -0.6))),
        Stage::Done => None,
        _ => Some(garage::full_empty()),
    };
    shown.set_if_neq(if at.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if let Some(at) = at {
        pose.translation = at;
    }
}

/// Sends the shimmer across the road just past the marker where the galosh
/// stops, so that it has to wait, as Red's did: from where it drifts, once
/// over the road, to as far beyond, where it stays.
pub(super) fn cross_shimmer(
    time: Res<Time>,
    chapter: Res<Chapter>,
    mut crossing: ResMut<ShimmerCrossing>,
    mut shimmers: Query<(&Anomaly, &mut Drift)>,
) {
    match chapter.stage {
        Stage::Shimmer if crossing.0.is_none() => {}
        Stage::Shimmer => return,
        _ => {
            crossing.0 = None;
            return;
        }
    }
    let road = markers::marker(SHIMMER_MARKER + 1).0;
    let now = time.elapsed_secs();
    let Some(mut drift) = shimmers
        .iter_mut()
        .filter(|(anomaly, _)| anomaly.kind == AnomalyKind::CrawlingShimmer)
        .min_by(|(_, a), (_, b)| {
            a.at(now)
                .distance(road)
                .total_cmp(&b.at(now).distance(road))
        })
        .map(|(_, drift)| drift)
    else {
        return;
    };
    *drift = Drift::crossing(drift.at(now), road, now);
    crossing.0 = Some(drift.past(SHIMMER_CLEARANCE));
}
