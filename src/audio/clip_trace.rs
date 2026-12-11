//! Golden trace of Roadside's synthesized clips and of the wind's gust
//! scheduler, recorded on today's code before the `gt_synth` swap and compared
//! line for line after it.
//!
//! [`clip_rows`] runs every loader once into a bare asset store and writes a
//! row per clip: its loader, its place among that loader's clips, its length
//! in bytes and an FNV-1a hash of its bytes. [`gust_rows`] drives four
//! scheduler runs at 60 frames a second and writes a row per event. Each clip
//! is a pure function of its seed, so one flipped bit in one sample shows.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_synth swap" --nocapture --ignored record_clip_trace
//! grep -h '^TRACE clip ' <job log> | cut -d' ' -f3- > tests/fixtures/clip_trace.csv
//! ```
//!
//! and compares it with `pwq test clip_trace_matches_the_fixture`. Rows added
//! after the first recording (the menu's two clips) are appended at the
//! fixture's end, never recorded over the old ones. The
//! comparison is of strings, exact by design: the crate must give the same
//! bytes and the same events, to the last bit. Only the [`adapter`] module is
//! ported.
//!
//! Re-recorded once on purpose (`audio-prime`, 2026-12-10), when the one-shots
//! took `gt_synth`'s 512-sample lead (`primed`): the 124 one-shot rows grew by
//! exactly 1 024 bytes and changed their hash; the loops (`engine`, the three
//! ambience stems, `rotor`, the nine hums) and every gust event stayed
//! byte-identical.

use std::collections::HashSet;
use std::f32::consts::PI;
use std::path::Path;

use bevy::asset::AssetId;
use bevy::audio::AudioSource;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use gt_playtest::golden::{assert_lines_match, fnv1a, print_recording, read_fixture};
use gt_settings::MenuSounds;

use super::{AudioMode, anomalies, blasts, creatures, guns, load_sounds, nuts, play_ready_signal};
use super::{menu, rotors, wind};

/// Everything the `gt_synth` swap rewrites: the gust scheduler.
mod adapter {
    // Roadside's own scheduler before the swap; `gt_synth`'s since.
    pub(super) use gt_synth::{GustScheduler, Gusted};
}

/// The seconds one scheduler step blows.
const DT: f32 = 1.0 / 60.0;

/// One loader, run as a system in the bare world.
type Loader = fn(&mut World);

/// Every loader that makes clips, in the order the rows list them.
fn loaders() -> [(&'static str, Loader); 9] {
    [
        ("ready", |world| {
            world
                .run_system_once(play_ready_signal)
                .expect("ready loader runs")
        }),
        ("sounds", |world| {
            world
                .run_system_once(load_sounds)
                .expect("sounds loader runs")
        }),
        ("creatures", |world| {
            world
                .run_system_once(creatures::load_creature_sounds)
                .expect("creatures loader runs")
        }),
        ("guns", |world| {
            world
                .run_system_once(guns::load_gun_sounds)
                .expect("guns loader runs")
        }),
        ("rotor", |world| {
            world
                .run_system_once(rotors::load_rotor_sound)
                .expect("rotor loader runs")
        }),
        ("blast", |world| {
            world
                .run_system_once(blasts::load_blast_sound)
                .expect("blast loader runs")
        }),
        ("nuts", |world| {
            world
                .run_system_once(nuts::load_nut_sounds)
                .expect("nuts loader runs")
        }),
        ("anomalies", |world| {
            world
                .run_system_once(anomalies::load_anomaly_sounds)
                .expect("anomalies loader runs")
        }),
        ("wind", |world| {
            world
                .run_system_once(wind::load_wind_sounds)
                .expect("wind loader runs")
        }),
    ]
}

/// A row per clip: `clip,<loader>,<k>,<bytes>,<hash>`, `k` counting from 0
/// within the loader, in the store's order.
fn clip_rows() -> Vec<String> {
    let mut world = World::new();
    world.init_resource::<Assets<AudioSource>>();
    world.init_resource::<AudioMode>();
    let mut seen: HashSet<AssetId<AudioSource>> = HashSet::new();
    let mut rows = Vec::new();
    for (name, load) in loaders() {
        load(&mut world);
        let bank = world.resource::<Assets<AudioSource>>();
        let fresh: Vec<_> = bank.iter().filter(|(id, _)| seen.insert(*id)).collect();
        for (k, (_, clip)) in fresh.into_iter().enumerate() {
            let bytes: &[u8] = &clip.bytes;
            rows.push(format!(
                "clip,{name},{k},{},{:016x}",
                bytes.len(),
                fnv1a(bytes)
            ));
        }
    }
    rows
}

/// The menu's two clips, appended after the gust rows so that every row of the
/// first recording stays where it was: `clip,menu,<k>,<bytes>,<hash>`, the tick
/// as 0 and the confirm as 1. They are read off the `MenuSounds` the loader
/// registers, not off the store's order.
fn menu_rows() -> Vec<String> {
    let mut world = World::new();
    world.init_resource::<Assets<AudioSource>>();
    world
        .run_system_once(menu::load_menu_sounds)
        .expect("menu loader runs");
    let sounds = world.resource::<MenuSounds>().clone();
    let bank = world.resource::<Assets<AudioSource>>();
    let confirm = sounds.confirm.expect("the game registers a confirm clip");
    [sounds.tick, confirm]
        .iter()
        .enumerate()
        .map(|(k, handle)| {
            let bytes: &[u8] = &bank.get(handle).expect("the clip is registered").bytes;
            format!("clip,menu,{k},{},{:016x}", bytes.len(), fnv1a(bytes))
        })
        .collect()
}

/// Every row in the fixture's order: the first recording's clips and gusts,
/// then what was appended since.
fn all_rows() -> Vec<String> {
    clip_rows()
        .into_iter()
        .chain(gust_rows())
        .chain(menu_rows())
        .collect()
}

/// A row per event of one scheduler run: `gust,<run>,<frame>,<family>,<variant>,<volume>`.
fn gust_run(run: &str, gusts: impl IntoIterator<Item = (f32, bool)>) -> Vec<String> {
    let mut scheduler = adapter::GustScheduler::default();
    let mut rows = Vec::new();
    for (frame, (gust, exposed)) in gusts.into_iter().enumerate() {
        let events = scheduler.advance(gust, DT, exposed);
        rows.extend(events.iter().map(|event| gust_row(run, frame, event)));
    }
    rows
}

fn gust_row(run: &str, frame: usize, event: &adapter::Gusted) -> String {
    format!(
        "gust,{run},{frame},{:?},{},{}",
        event.family, event.variant, event.volume
    )
}

/// The four scheduler runs: a steady full gust, a rising one, one with the
/// stalker under cover, and six swells with a calm between each.
fn gust_rows() -> Vec<String> {
    let steady = gust_run("steady", (0..1_800).map(|_| (1.0, true)));
    let rising = gust_run(
        "rising",
        (0..1_200)
            .map(|_| (0.3, true))
            .chain((0..1_200).map(|_| (0.7, true))),
    );
    let seated = gust_run("seated", (0..1_200).map(|_| (1.0, false)));
    let swells = gust_run(
        "swells",
        (0..6).flat_map(|_| {
            (0..540)
                .map(|f| ((PI * f as f32 / 540.0).sin().powi(2), true))
                .chain((0..60).map(|_| (0.0, true)))
        }),
    );
    [steady, rising, seated, swells].concat()
}

/// Prints the rows, each marked for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_clip_trace() {
    print_recording("clip", all_rows());
}

/// Today's clips and gusts against the committed recording, line for line.
#[test]
fn clip_trace_matches_the_fixture() {
    let replayed = all_rows();
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/clip_trace.csv"
    ));
    let recorded = read_fixture(
        path,
        "pwq test --single \"golden baseline before the gt_synth swap\" --nocapture \
         --ignored record_clip_trace",
    );
    assert_lines_match("clip_trace.csv", &recorded, &replayed);
}
