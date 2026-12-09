//! Entry curtain: keeps a loading screen over the freshly spawned Zone until the
//! renderer has compiled its shader pipelines, the plants around the stalker
//! have spawned and the UHD scans are on the GPU (the pinned trees, and any
//! prefill in flight), so the world appears complete instead of popping in.

use bevy::prelude::*;
use gt_gpu::{PipelineBacklog, PipelineBacklogPlugin, WarmUp, WarmUpRules};

use crate::assets::gpu_scans::GpuScans;
use crate::states::AppState;
use crate::world::PlantsGrowing;

use super::text;

/// `settle_s`: how long the pipeline queue and plant spawning must stay idle
/// before the curtain lifts. `max_s`: never hold the player longer than this,
/// even if pipelines keep arriving.
const WARM_UP: WarmUpRules = WarmUpRules {
    settle_s: 0.4,
    max_s: 12.0,
};

pub(super) struct CurtainPlugin;

/// The loading screen, up while this exists.
#[derive(Component, Default)]
pub(crate) struct EntryCurtain {
    warm_up: WarmUp,
}

impl Plugin for CurtainPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PipelineBacklogPlugin)
            .add_systems(OnEnter(AppState::InGame), spawn_curtain)
            .add_systems(Update, lift_curtain.run_if(in_state(AppState::InGame)));
    }
}

fn spawn_curtain(mut commands: Commands) {
    commands
        .spawn((
            EntryCurtain::default(),
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: Val::VMin(4.0),
                ..default()
            },
            BackgroundColor(Color::srgb(0.035, 0.04, 0.047)),
            GlobalZIndex(i32::MAX),
            DespawnOnExit(AppState::InGame),
        ))
        .with_children(|curtain| {
            curtain.spawn((
                Text::new(text::SPLASH_TITLE),
                TextFont {
                    font_size: FontSize::VMin(7.5),
                    ..default()
                },
                TextColor(Color::srgb(0.96, 0.92, 0.81)),
            ));
            curtain.spawn((
                Text::new(text::ENTERING_ZONE),
                TextFont {
                    font_size: FontSize::VMin(3.2),
                    ..default()
                },
                TextColor(Color::srgb(0.85, 0.84, 0.80)),
            ));
        });
}

fn lift_curtain(
    mut commands: Commands,
    time: Res<Time<Real>>,
    backlog: Res<PipelineBacklog>,
    plants: Res<PlantsGrowing>,
    mut scans: ResMut<GpuScans>,
    curtain: Option<Single<(Entity, &mut EntryCurtain)>>,
) {
    let Some(curtain) = curtain else {
        return;
    };
    let (entity, mut curtain) = curtain.into_inner();
    // `settled` is false while any scan loads or uploads, a pinned tree's or a
    // prefill's, and while a pinned one is not yet on the GPU: the curtain
    // holds until prefill has no more room to fill, but `WARM_UP.max_s` caps
    // the wait, and a tree shows its crown until its scan is resident.
    let busy = backlog.pending() > 0 || plants.0 || !scans.settled();
    if curtain.warm_up.step(time.delta_secs(), busy, WARM_UP) {
        commands.entity(entity).despawn();
        // The world's own uploads have landed: scans may use the whole budget.
        scans.entered();
        info!("Entered the Zone");
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;

    use super::*;

    /// An app that has just entered the Zone, with its pipeline backlog.
    fn entered_app() -> (App, PipelineBacklog) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CurtainPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .init_resource::<PlantsGrowing>()
            .init_resource::<GpuScans>()
            .init_state::<AppState>();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InGame);
        let backlog = app.world().resource::<gt_gpu::PipelineBacklog>().clone();
        (app, backlog)
    }

    fn curtains(app: &mut App) -> usize {
        app.world_mut()
            .query::<&EntryCurtain>()
            .iter(app.world())
            .count()
    }

    #[test]
    fn curtain_waits_for_compiling_pipelines_then_lifts() {
        let (mut app, backlog) = entered_app();
        backlog.publish(3);

        for _ in 0..10 {
            app.update();
        }
        assert_eq!(curtains(&mut app), 1, "pipelines are still compiling");

        backlog.publish(0);
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(
            curtains(&mut app),
            0,
            "the curtain lifts once compiling settles"
        );
    }

    #[test]
    fn curtain_waits_for_plants_to_spawn_then_lifts() {
        let (mut app, _) = entered_app();
        app.world_mut().resource_mut::<PlantsGrowing>().0 = true;

        for _ in 0..10 {
            app.update();
        }
        assert_eq!(curtains(&mut app), 1, "plants are still spawning");

        app.world_mut().resource_mut::<PlantsGrowing>().0 = false;
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(
            curtains(&mut app),
            0,
            "the curtain lifts once plants settle"
        );
    }

    #[test]
    fn curtain_waits_for_pinned_scans_then_lifts() {
        const TREE: &str = "models/trees/uhd/tree.glb";
        let (mut app, _) = entered_app();
        app.world_mut().resource_mut::<GpuScans>().pin(TREE);

        for _ in 0..10 {
            app.update();
        }
        assert_eq!(curtains(&mut app), 1, "a pinned scan is not on the GPU");

        app.world_mut()
            .resource_mut::<GpuScans>()
            .insert_resident(TREE, Handle::default());
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(
            curtains(&mut app),
            0,
            "the curtain lifts once the scan is resident"
        );
    }

    #[test]
    fn lifting_the_curtain_lets_wanted_scans_fill_the_whole_budget() {
        const PLANT: &str = "models/plants/uhd/plant.glb";
        let (mut app, _) = entered_app();
        app.insert_resource(GpuScans::entering(100 << 20));
        app.world_mut()
            .resource_mut::<GpuScans>()
            .estimate(PLANT, 50 << 20);
        let plan = |app: &mut App| {
            let mut scans = app.world_mut().resource_mut::<GpuScans>();
            scans.want(PLANT, 0.0);
            scans.plan(0.0).load
        };
        assert!(
            plan(&mut app).is_empty(),
            "behind the curtain it leaves headroom"
        );

        for _ in 0..6 {
            app.update();
        }
        assert_eq!(curtains(&mut app), 0);
        assert_eq!(plan(&mut app), [PLANT]);
    }

    #[test]
    fn the_curtain_waits_with_roadsides_numbers() {
        assert_eq!(
            WARM_UP,
            WarmUpRules {
                settle_s: 0.4,
                max_s: 12.0
            }
        );
    }

    #[test]
    fn curtain_lifts_after_the_cap_though_a_pinned_scan_is_still_loading() {
        let (mut app, _) = entered_app();
        app.world_mut()
            .resource_mut::<GpuScans>()
            .pin("models/trees/uhd/tree.glb");

        for _ in 0..(WARM_UP.max_s * 10.0) as usize + 2 {
            app.update();
        }
        assert_eq!(curtains(&mut app), 0, "the cap lifts it");
    }
}
