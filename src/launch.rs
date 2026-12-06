//! Command-line launch options, parsed once in `main` and shared as a resource.
//!
//! `--new` starts a new game and `--continue` loads the newest save, both
//! without the splash's load list; `--vram <GB>` caps the GPU memory the
//! game may use; `--gpu-tier modest|strong|exceptional|ultra` forces the GPU level
//! effects scale to and pins the GPU governor, for testing; `--target-fps <N>`
//! sets the frame rate the governor keeps GPU time within; `--trace-frames
//! <FILE>` writes one CSV row per frame for hitch hunts (`frame_trace`);
//! `--dump-colliders <FILE>` sweeps the world, writes every collider to a CSV
//! and quits (`collider_dump`); `--allow-slow-gpu` runs on a weak GPU where a
//! stronger one is installed (`gpu_check`).
//! Unknown arguments are ignored.

use std::path::PathBuf;

use bevy::prelude::*;

use crate::assets::gpu_scans::TierLevel;

/// GB of GPU memory the game assumes where the driver cannot report it and
/// `--vram` is not given.
pub const DEFAULT_VRAM_GB: f32 = 6.0;

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct LaunchOptions {
    /// Explicitly enter the separate, persistence-free experiment.
    pub experimental_ragdoll: bool,
    /// Report the native local collision mirror counters once per second.
    pub trace_avatar_proxies: bool,
    /// `--new`: start afresh without the load list.
    pub new: bool,
    /// `--continue`: load the newest save without the load list.
    pub continue_game: bool,
    /// `--vram`: the most GPU memory in GB the game may use; `None` takes what
    /// the driver reports.
    pub vram_gb: Option<f32>,
    /// `--gpu-tier`: the GPU level to assume, whatever the card.
    pub gpu_tier: Option<TierLevel>,
    /// `--trace-frames`: the CSV file to log every in-game frame to.
    pub trace_frames: Option<PathBuf>,
    /// `--dump-colliders`: the CSV to write every collider to, before quitting.
    pub dump_colliders: Option<PathBuf>,
    /// `--target-fps`: the frame rate the GPU governor keeps the GPU's time
    /// within, instead of the display's refresh rate.
    pub target_fps: Option<f32>,
    /// `--allow-slow-gpu`: run on a CPU or integrated GPU although a faster
    /// NVIDIA card is installed (`gpu_check`).
    pub allow_slow_gpu: bool,
}

impl LaunchOptions {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Self {
        let mut options = Self::default();
        let mut args = args.into_iter().peekable();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--experimental-ragdoll" => options.experimental_ragdoll = true,
                "--trace-avatar-proxies" => options.trace_avatar_proxies = true,
                "--allow-slow-gpu" => options.allow_slow_gpu = true,
                "--new" => options.new = true,
                "--continue" => options.continue_game = true,
                "--vram" => {
                    // A following flag is not the value: leave it for the next turn.
                    let value = args.next_if(|next| !next.starts_with("--"));
                    options.vram_gb = vram_gb(value.as_deref());
                }
                "--gpu-tier" => {
                    let value = args.next_if(|next| !next.starts_with("--"));
                    options.gpu_tier = value.as_deref().and_then(TierLevel::parse);
                    if options.gpu_tier.is_none() {
                        warn!("--gpu-tier needs modest, strong, exceptional or ultra; ignoring it");
                    }
                }
                "--trace-frames" => {
                    let value = args.next_if(|next| !next.starts_with("--"));
                    options.trace_frames = value.map(PathBuf::from);
                    if options.trace_frames.is_none() {
                        warn!("--trace-frames needs a file to write; ignoring it");
                    }
                }
                "--target-fps" => {
                    let value = args.next_if(|next| !next.starts_with("--"));
                    options.target_fps = target_fps(value.as_deref());
                }
                "--dump-colliders" => {
                    let value = args.next_if(|next| !next.starts_with("--"));
                    options.dump_colliders = value.map(PathBuf::from);
                    if options.dump_colliders.is_none() {
                        warn!("--dump-colliders needs a file to write; ignoring it");
                    }
                }
                _ => {}
            }
        }
        options
    }

    /// Whether the player's progress is read and written: not by a dump run,
    /// which starts afresh and quits on its own.
    pub fn keeps_progress(&self) -> bool {
        self.dump_colliders.is_none() && !self.experimental_ragdoll
    }

    /// Whether the splash enters the Zone at once instead of offering the
    /// load list.
    pub fn skips_menu(&self) -> bool {
        self.new || self.continue_game || self.dump_colliders.is_some()
    }

    pub fn from_env() -> Self {
        Self::parse(std::env::args().skip(1))
    }
}

/// A positive, finite number of GB; anything else warns and gives `None`.
fn vram_gb(value: Option<&str>) -> Option<f32> {
    let parsed = value
        .and_then(|value| value.parse::<f32>().ok())
        .filter(|gb| gb.is_finite() && *gb > 0.0);
    if parsed.is_none() {
        match value {
            Some(value) => warn!("--vram needs a positive number of GB, not {value}; ignoring it"),
            None => warn!("--vram needs a positive number of GB after it; ignoring it"),
        }
    }
    parsed
}

/// A positive, finite frame rate; anything else warns and gives `None`.
fn target_fps(value: Option<&str>) -> Option<f32> {
    let parsed = value
        .and_then(|value| value.parse::<f32>().ok())
        .filter(|fps| fps.is_finite() && *fps > 0.0);
    if parsed.is_none() {
        warn!("--target-fps needs a positive frame rate; ignoring it");
    }
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> LaunchOptions {
        LaunchOptions::parse(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn avatar_lifecycle_experiment_is_explicit_and_persistence_free() {
        assert!(!parse(&[]).experimental_ragdoll);
        assert!(parse(&[]).keeps_progress());
        let opts = parse(&["--experimental-ragdoll", "--continue"]);
        assert!(opts.experimental_ragdoll);
        assert!(!opts.keeps_progress());
    }

    #[test]
    fn continue_parses() {
        let options = parse(&["--continue"]);
        assert!(options.continue_game && !options.new);
        assert!(options.skips_menu());
        assert!(parse(&["--new"]).skips_menu());
        assert!(parse(&["--dump-colliders", "out.csv"]).skips_menu());
        assert!(!parse(&["--vram", "8"]).skips_menu());
    }

    #[test]
    fn defaults_are_a_saved_run_without_a_vram_cap() {
        assert_eq!(
            parse(&[]),
            LaunchOptions {
                experimental_ragdoll: false,
                trace_avatar_proxies: false,
                new: false,
                continue_game: false,
                vram_gb: None,
                gpu_tier: None,
                trace_frames: None,
                dump_colliders: None,
                target_fps: None,
                allow_slow_gpu: false,
            }
        );
    }

    #[test]
    fn flags_parse_in_any_order() {
        assert_eq!(
            parse(&["--vram", "12", "--new"]),
            LaunchOptions {
                experimental_ragdoll: false,
                trace_avatar_proxies: false,
                new: true,
                continue_game: false,
                vram_gb: Some(12.0),
                gpu_tier: None,
                trace_frames: None,
                dump_colliders: None,
                target_fps: None,
                allow_slow_gpu: false,
            }
        );
        assert_eq!(
            parse(&["--new", "--vram", "7.5"]),
            LaunchOptions {
                experimental_ragdoll: false,
                trace_avatar_proxies: false,
                new: true,
                continue_game: false,
                vram_gb: Some(7.5),
                gpu_tier: None,
                trace_frames: None,
                dump_colliders: None,
                target_fps: None,
                allow_slow_gpu: false,
            }
        );
    }

    #[test]
    fn a_bad_vram_value_is_ignored() {
        for args in [
            &["--vram", "abc"][..],
            &["--vram"],
            &["--vram", "-3"],
            &["--vram", "0"],
            &["--vram", "NaN"],
        ] {
            assert_eq!(parse(args).vram_gb, None, "{args:?}");
        }
    }

    #[test]
    fn a_flag_after_vram_is_not_its_value() {
        assert_eq!(
            parse(&["--vram", "--new"]),
            LaunchOptions {
                experimental_ragdoll: false,
                trace_avatar_proxies: false,
                new: true,
                continue_game: false,
                vram_gb: None,
                gpu_tier: None,
                trace_frames: None,
                dump_colliders: None,
                target_fps: None,
                allow_slow_gpu: false,
            }
        );
    }

    #[test]
    fn allow_slow_gpu_is_a_plain_flag() {
        assert!(!parse(&[]).allow_slow_gpu);
        assert!(parse(&["--allow-slow-gpu", "--new"]).allow_slow_gpu);
    }

    #[test]
    fn unknown_arguments_are_ignored() {
        assert_eq!(parse(&["--bogus", "12", "-x"]), LaunchOptions::default());
    }

    #[test]
    fn a_gpu_tier_can_be_forced() {
        assert_eq!(
            parse(&["--gpu-tier", "exceptional"]).gpu_tier,
            Some(TierLevel::Exceptional)
        );
        assert_eq!(
            parse(&["--gpu-tier", "ultra"]).gpu_tier,
            Some(TierLevel::Ultra)
        );
        assert_eq!(parse(&["--gpu-tier", "huge", "--new"]).gpu_tier, None);
        assert!(parse(&["--gpu-tier", "huge", "--new"]).new);
    }

    #[test]
    fn frames_trace_to_the_named_file() {
        assert_eq!(
            parse(&["--trace-frames", "frames.csv"]).trace_frames,
            Some(PathBuf::from("frames.csv"))
        );
        let missing = parse(&["--trace-frames", "--new"]);
        assert_eq!(missing.trace_frames, None);
        assert!(missing.new);
    }

    #[test]
    fn a_target_frame_rate_parses_and_a_bad_one_is_ignored() {
        assert_eq!(parse(&["--target-fps", "30"]).target_fps, Some(30.0));
        for args in [
            &["--target-fps", "fast"][..],
            &["--target-fps"],
            &["--target-fps", "0"],
            &["--target-fps", "inf"],
        ] {
            assert_eq!(parse(args).target_fps, None, "{args:?}");
        }
        let missing = parse(&["--target-fps", "--new"]);
        assert!(missing.new && missing.target_fps.is_none());
    }

    #[test]
    fn a_collider_dump_leaves_the_save_alone() {
        assert!(parse(&[]).keeps_progress());
        let dump = parse(&["--dump-colliders", "colliders.csv"]);
        assert_eq!(dump.dump_colliders, Some(PathBuf::from("colliders.csv")));
        assert!(!dump.keeps_progress());
        assert!(parse(&["--dump-colliders"]).keeps_progress());
    }
}
