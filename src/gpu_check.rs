//! Refuses to run on the wrong GPU (native only).
//!
//! On a hybrid laptop whose NVIDIA driver fails (say, kernel module and
//! userspace of different versions after an update), Vulkan lists only the
//! Intel iGPU and wgpu picks it without a word: the game then crawls at about
//! 1 frame per second. The rule is deliberately simple:
//!
//! - a CPU rasterizer (llvmpipe) bails;
//! - a non-discrete adapter bails when the machine has an NVIDIA display
//!   device (read from sysfs, whatever the driver) that the adapter is not;
//! - a non-discrete adapter alone runs with a warning (the Modest tier);
//! - a discrete adapter runs.
//!
//! `--allow-slow-gpu` (or `ROADSIDE_ALLOW_SLOW_GPU=1`) turns a bail into a
//! warning. A bail prints the message, shows it on the desktop and exits with
//! an error code.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use wgpu::DeviceType;

use crate::launch::LaunchOptions;
use crate::ui::text::{
    GPU_BAIL_CPU, GPU_BAIL_TITLE, GPU_BAIL_UNUSABLE_NVIDIA, GPU_WARN_INTEGRATED,
};

const NVIDIA: u32 = 0x10de;
const SYSFS_PCI: &str = "/sys/bus/pci/devices";

/// The adapter wgpu chose, without Bevy or wgpu types.
#[derive(Clone, Debug, PartialEq)]
pub struct Adapter {
    pub name: String,
    pub vendor: u32,
    /// The PCI device id, 0 where the backend does not report it.
    pub device: u32,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Discrete,
    Integrated,
    Cpu,
    Other,
}

/// A display-class PCI device the machine has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PciGpu {
    pub vendor: u32,
    pub device: u32,
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Run,
    RunWarn(String),
    Bail(String),
}

impl PciGpu {
    fn label(&self) -> String {
        let vendor = if self.vendor == NVIDIA {
            "NVIDIA GPU, "
        } else {
            ""
        };
        format!("{vendor}PCI {:04x}:{:04x}", self.vendor, self.device)
    }

    fn is_adapter(&self, adapter: &Adapter) -> bool {
        self.vendor == adapter.vendor && (adapter.device == 0 || self.device == adapter.device)
    }
}

pub fn verdict(adapter: &Adapter, machine: &[PciGpu], allow_slow: bool) -> Verdict {
    let chosen = adapter.name.as_str();
    let bail = match adapter.kind {
        Kind::Discrete => return Verdict::Run,
        Kind::Cpu => Some(GPU_BAIL_CPU.replace("{chosen}", chosen)),
        Kind::Integrated | Kind::Other => machine
            .iter()
            .find(|gpu| gpu.vendor == NVIDIA && !gpu.is_adapter(adapter))
            .map(|gpu| {
                GPU_BAIL_UNUSABLE_NVIDIA
                    .replace("{chosen}", chosen)
                    .replace("{installed}", &gpu.label())
            }),
    };
    match bail {
        Some(message) if allow_slow => Verdict::RunWarn(message),
        Some(message) => Verdict::Bail(message),
        None => Verdict::RunWarn(GPU_WARN_INTEGRATED.replace("{chosen}", chosen)),
    }
}

/// The display-class (PCI class `0x03....`) devices under `root`, whatever
/// their driver; unreadable entries are skipped. Empty where there is no sysfs.
pub fn machine_gpus(root: &Path) -> Vec<PciGpu> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut gpus: Vec<PciGpu> = entries
        .flatten()
        .filter_map(|entry| {
            let dir = entry.path();
            let class = read_hex(&dir.join("class"))?;
            (class >> 16 == 0x03).then_some(())?;
            Some(PciGpu {
                vendor: read_hex(&dir.join("vendor"))?,
                device: read_hex(&dir.join("device"))?,
            })
        })
        .collect();
    gpus.sort_by_key(|gpu| (gpu.vendor, gpu.device));
    gpus
}

fn read_hex(path: &Path) -> Option<u32> {
    let text = fs::read_to_string(path).ok()?;
    u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
}

impl From<&RenderAdapterInfo> for Adapter {
    fn from(info: &RenderAdapterInfo) -> Self {
        Self {
            name: info.name.clone(),
            vendor: info.vendor,
            device: info.device,
            kind: match info.device_type {
                DeviceType::DiscreteGpu => Kind::Discrete,
                DeviceType::IntegratedGpu => Kind::Integrated,
                DeviceType::Cpu => Kind::Cpu,
                _ => Kind::Other,
            },
        }
    }
}

pub struct GpuCheckPlugin;

impl Plugin for GpuCheckPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, check_gpu);
    }
}

/// Logs the GPU chosen and the machine's display devices, then judges them.
fn check_gpu(
    info: Option<Res<RenderAdapterInfo>>,
    launch: Res<LaunchOptions>,
    mut exits: MessageWriter<AppExit>,
) {
    let Some(info) = info else { return };
    let adapter = Adapter::from(&*info);
    let machine = machine_gpus(Path::new(SYSFS_PCI));
    let devices: Vec<String> = machine.iter().map(PciGpu::label).collect();
    info!(
        "GPU: using {} ({:?}); the machine's display devices: {}",
        adapter.name,
        info.device_type,
        devices.join(", ")
    );
    let allow_slow = launch.allow_slow_gpu
        || std::env::var("ROADSIDE_ALLOW_SLOW_GPU").is_ok_and(|value| value == "1");
    match verdict(&adapter, &machine, allow_slow) {
        Verdict::Run => {}
        Verdict::RunWarn(message) => warn!("GPU: {message}"),
        Verdict::Bail(message) => {
            error!("GPU: {message}");
            eprintln!("{GPU_BAIL_TITLE}: {message}");
            show_on_desktop(&message);
            exits.write(AppExit::error());
        }
    }
}

/// The desktop dialog programs to try in order, each with its arguments.
fn dialog_commands(message: &str) -> [(&'static str, Vec<String>); 3] {
    let title = GPU_BAIL_TITLE.to_string();
    [
        (
            "zenity",
            vec![
                "--error".into(),
                "--title".into(),
                title.clone(),
                format!("--text={message}"),
            ],
        ),
        // kdialog's `--error` takes the text that follows it, so `--title` goes first.
        (
            "kdialog",
            vec![
                "--title".into(),
                title.clone(),
                "--error".into(),
                message.into(),
            ],
        ),
        (
            "notify-send",
            vec!["-u".into(), "critical".into(), title, message.into()],
        ),
    ]
}

/// Best effort: a game started from a launcher has no terminal to read. The
/// first dialog program that starts is left running (the game quits at once),
/// so a modal dialog never holds the process or freezes the blank window.
fn show_on_desktop(message: &str) {
    for (program, args) in dialog_commands(message) {
        let started = Command::new(program)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if started.is_ok() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(name: &str, vendor: u32, device: u32, kind: Kind) -> Adapter {
        Adapter {
            name: name.into(),
            vendor,
            device,
            kind,
        }
    }
    fn intel() -> Adapter {
        adapter(
            "Intel(R) UHD Graphics 630",
            0x8086,
            0x3e9b,
            Kind::Integrated,
        )
    }
    fn nvidia() -> Adapter {
        adapter("NVIDIA GeForce RTX 2060", NVIDIA, 0x1f12, Kind::Discrete)
    }
    fn llvmpipe() -> Adapter {
        adapter("llvmpipe", 0x10005, 0, Kind::Cpu)
    }
    const INTEL_PCI: PciGpu = PciGpu {
        vendor: 0x8086,
        device: 0x3e9b,
    };
    const NVIDIA_PCI: PciGpu = PciGpu {
        vendor: NVIDIA,
        device: 0x1f12,
    };

    fn is_bail(verdict: &Verdict) -> bool {
        matches!(verdict, Verdict::Bail(_))
    }

    #[test]
    fn a_discrete_adapter_runs() {
        assert_eq!(
            verdict(&nvidia(), &[INTEL_PCI, NVIDIA_PCI], false),
            Verdict::Run
        );
    }

    #[test]
    fn an_integrated_adapter_with_an_unusable_nvidia_bails_naming_both() {
        let Verdict::Bail(message) = verdict(&intel(), &[INTEL_PCI, NVIDIA_PCI], false) else {
            panic!("should bail");
        };
        assert!(message.contains("Intel(R) UHD Graphics 630"), "{message}");
        assert!(message.contains("NVIDIA GPU, PCI 10de:1f12"), "{message}");
        assert!(
            message.contains("nvidia-smi") && message.contains("reboot"),
            "{message}"
        );
    }

    #[test]
    fn a_cpu_rasterizer_bails() {
        assert!(is_bail(&verdict(&llvmpipe(), &[], false)));
        assert!(is_bail(&verdict(&llvmpipe(), &[INTEL_PCI], false)));
    }

    #[test]
    fn an_integrated_adapter_alone_runs_with_a_warning() {
        assert!(matches!(
            verdict(&intel(), &[INTEL_PCI], false),
            Verdict::RunWarn(_)
        ));
        assert!(matches!(verdict(&intel(), &[], false), Verdict::RunWarn(_)));
    }

    #[test]
    fn the_override_runs_every_bail() {
        for (adapter, machine) in [
            (intel(), vec![INTEL_PCI, NVIDIA_PCI]),
            (llvmpipe(), vec![]),
            (llvmpipe(), vec![NVIDIA_PCI]),
        ] {
            assert!(matches!(
                verdict(&adapter, &machine, true),
                Verdict::RunWarn(_)
            ));
        }
    }

    #[test]
    fn an_nvidia_device_matching_the_adapter_does_not_bail() {
        let weak_nvidia = adapter("NVIDIA MX150", NVIDIA, 0x1d10, Kind::Integrated);
        let machine = [PciGpu {
            vendor: NVIDIA,
            device: 0x1d10,
        }];
        assert!(!is_bail(&verdict(&weak_nvidia, &machine, false)));
        // An adapter that does not report its PCI id matches by vendor.
        let unknown_id = adapter("NVIDIA", NVIDIA, 0, Kind::Other);
        assert!(!is_bail(&verdict(&unknown_id, &machine, false)));
    }

    #[test]
    fn sysfs_parses_to_exactly_the_display_devices() {
        let root = std::env::temp_dir().join(format!("rp-sysfs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let device = |name: &str, class: &str, vendor: &str, id: &str| {
            let dir = root.join(name);
            fs::create_dir_all(&dir).expect("temp dir");
            fs::write(dir.join("class"), format!("{class}\n")).expect("class");
            fs::write(dir.join("vendor"), format!("{vendor}\n")).expect("vendor");
            fs::write(dir.join("device"), format!("{id}\n")).expect("device");
        };
        device("0000:00:02.0", "0x030000", "0x8086", "0x3e9b");
        device("0000:01:00.0", "0x030200", "0x10de", "0x1f12");
        device("0000:01:00.1", "0x040300", "0x10de", "0x10f9"); // audio function
        device("0000:00:01.0", "0x060400", "0x8086", "0x1901"); // bridge
        // Unreadable: a display class without vendor or device files.
        let broken = root.join("0000:02:00.0");
        fs::create_dir_all(&broken).expect("temp dir");
        fs::write(broken.join("class"), "0x030000\n").expect("class");
        // A stray file, not a device directory.
        fs::write(root.join("stray"), "x").expect("stray");

        // Sorted by vendor id.
        assert_eq!(machine_gpus(&root), vec![NVIDIA_PCI, INTEL_PCI]);
        let _ = fs::remove_dir_all(&root);
        assert!(machine_gpus(&root).is_empty());
    }

    #[test]
    fn each_dialog_program_gets_the_message_where_it_reads_it() {
        let dialogs = dialog_commands("boom");
        let args = |program: &str| {
            dialogs
                .iter()
                .find(|(name, _)| *name == program)
                .map(|(_, args)| args.clone())
                .unwrap_or_default()
        };
        assert_eq!(
            args("zenity").last().map(String::as_str),
            Some("--text=boom")
        );
        // `--error` takes the text after it, so a leading `--title` would be swallowed.
        assert_eq!(
            args("kdialog"),
            ["--title", GPU_BAIL_TITLE, "--error", "boom"]
        );
        assert_eq!(args("notify-send").last().map(String::as_str), Some("boom"));
    }
}
