//! GPU telemetry.
//!
//! NVML is the primary source because it is the only API that reports
//! utilization, VRAM, temperature, power, fan, clocks and per-process VRAM in
//! one place. When NVML cannot be loaded (no NVIDIA driver, or a container
//! without the device nodes) the collector falls back to the DRM sysfs
//! attributes `amdgpu` and `i915` expose, and when both are absent it reports
//! itself unavailable instead of pretending the GPU is idle at 0 %.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::enums::device::UsedGpuMemory;
use nvml_wrapper::struct_wrappers::device::ProcessInfo;
use nvml_wrapper::{Device, Nvml};

use super::types::{GpuMetrics, GpuProcessEntry};

/// GPU process rows kept for the popup. More does not fit and is not useful.
const MAX_PROCESSES: usize = 8;

const SYS_DRM: &str = "/sys/class/drm";

/// Collects GPU state from NVML, else from DRM sysfs.
pub struct GpuCollector {
    /// `None` when NVML is not installed or the driver is not running.
    nvml: Option<Nvml>,
    /// Resolved lazily: only used once NVML has failed to produce a device.
    drm: Option<DrmGpu>,
}

impl GpuCollector {
    /// Loads NVML once, and prepares the DRM fallback when it is missing.
    ///
    /// Initialization is allowed to fail: a machine without an NVIDIA GPU is a
    /// supported configuration, not an error path.
    pub fn new() -> Self {
        let nvml = match Nvml::init() {
            Ok(nvml) => Some(nvml),
            Err(err) => {
                tracing::debug!(%err, "NVML unavailable, falling back to DRM sysfs");
                None
            }
        };
        let drm = if nvml.is_none() {
            DrmGpu::discover()
        } else {
            None
        };

        Self { nvml, drm }
    }

    /// Fills `out` for one tick. `include_processes` is only true while a popup
    /// that lists GPU processes is open, because the per-process query is the
    /// most expensive part of the pass.
    pub fn collect(&mut self, out: &mut GpuMetrics, include_processes: bool) {
        let collected = if self.collect_nvml(out, include_processes) {
            true
        } else {
            self.collect_drm(out)
        };

        if !collected {
            mark_unavailable(out);
        }

        out.history.push(clamp_pct(out.usage_pct));
        out.mem_history.push(clamp_pct(out.mem_usage_pct));
    }

    fn collect_nvml(&self, out: &mut GpuMetrics, include_processes: bool) -> bool {
        let Some(nvml) = self.nvml.as_ref() else {
            return false;
        };
        let Ok(device) = nvml.device_by_index(0) else {
            tracing::debug!("NVML is loaded but exposes no device 0");
            return false;
        };

        out.available = true;
        out.backend = "NVML".to_string();

        if let Ok(name) = device.name() {
            out.name = name;
        }
        if let Ok(utilization) = device.utilization_rates() {
            out.usage_pct = clamp_pct(utilization.gpu as f32);
        }
        if let Ok(memory) = device.memory_info() {
            out.mem_used_bytes = memory.used;
            out.mem_total_bytes = memory.total;
            out.mem_usage_pct = percentage(memory.used, memory.total);
        }

        // An unavailable sensor is `None`, not zero: the panel renders a short
        // dim label rather than a fake reading.
        out.temp_c = device
            .temperature(TemperatureSensor::Gpu)
            .ok()
            .map(|millideg| millideg as f32);
        out.power_w = device.power_usage().ok().map(milliwatts_to_watts);
        out.power_limit_w = device
            .power_management_limit()
            .ok()
            .map(milliwatts_to_watts);
        out.fan_pct = device.fan_speed(0).ok().map(|percent| percent as f32);
        if let Ok(megahertz) = device.clock_info(Clock::Graphics) {
            out.freq_mhz = megahertz as f32;
        }
        out.mem_freq_mhz = device
            .clock_info(Clock::Memory)
            .ok()
            .map(|megahertz| megahertz as f32);

        if include_processes {
            out.processes = collect_nvml_processes(&device);
        }

        true
    }

    /// Refreshes only the per-process VRAM table of an already collected
    /// snapshot.
    ///
    /// The popup that lists GPU processes asks for this on open: the tick only
    /// queries processes while that page is on screen, so the first render
    /// would otherwise be empty. Utilization and memory are deliberately left
    /// alone — re-reading them here would push an off-cadence sample into
    /// `history`/`mem_history`, which only the tick owns.
    pub fn refresh_processes(&mut self, out: &mut GpuMetrics) {
        let device = self
            .nvml
            .as_ref()
            .and_then(|nvml| nvml.device_by_index(0).ok());
        match device {
            Some(device) => out.processes = collect_nvml_processes(&device),
            // DRM sysfs exposes no per-process VRAM, so an empty table is the
            // honest answer rather than a stale one.
            None => out.processes.clear(),
        }
    }

    fn collect_drm(&mut self, out: &mut GpuMetrics) -> bool {
        if self.drm.is_none() {
            self.drm = DrmGpu::discover();
        }
        let Some(drm) = self.drm.as_ref() else {
            return false;
        };

        let device = drm.card.join("device");
        // No busy attribute means the driver publishes no utilization, and a
        // utilization widget fed from nothing is worse than a clear "no GPU".
        let Some(busy) = read_f32(&device.join("gpu_busy_percent")) else {
            return false;
        };

        out.available = true;
        out.backend = "DRM".to_string();
        out.name = drm.display_name(&device);
        out.usage_pct = clamp_pct(busy);

        if let (Some(used), Some(total)) = (
            read_u64(&device.join("mem_info_vram_used")),
            read_u64(&device.join("mem_info_vram_total")),
        ) {
            out.mem_used_bytes = used;
            out.mem_total_bytes = total;
            out.mem_usage_pct = percentage(used, total);
        }

        if let Some(hwmon) = first_dir(&device.join("hwmon")) {
            out.temp_c = read_millis(&hwmon.join("temp1_input"));
            out.power_w = read_microwatts(&hwmon.join("power1_average"))
                .or_else(|| read_microwatts(&hwmon.join("power1_input")));
            out.fan_pct = read_fan_percentage(&hwmon);
        }

        true
    }
}

impl Default for GpuCollector {
    fn default() -> Self {
        Self::new()
    }
}

/// Neither backend produced a device: clear every derived field so a GPU that
/// disappeared mid-session cannot keep showing yesterday's numbers.
fn mark_unavailable(out: &mut GpuMetrics) {
    out.available = false;
    out.backend = "None".to_string();
    out.name.clear();
    out.usage_pct = 0.0;
    out.mem_used_bytes = 0;
    out.mem_total_bytes = 0;
    out.mem_usage_pct = 0.0;
    out.temp_c = None;
    out.power_w = None;
    out.power_limit_w = None;
    out.freq_mhz = 0.0;
    out.mem_freq_mhz = None;
    out.fan_pct = None;
    out.processes.clear();
}

/// Graphics and compute process lists overlap: a CUDA process shows up in both.
/// Merging by pid keeps it one row, and the larger VRAM figure wins because the
/// two lists report the same allocation.
fn merge_processes(graphics: Vec<ProcessInfo>, compute: Vec<ProcessInfo>) -> Vec<GpuProcessEntry> {
    let mut merged: BTreeMap<u32, GpuProcessEntry> = BTreeMap::new();

    for process in graphics.into_iter().chain(compute) {
        let vram_bytes = match process.used_gpu_memory {
            UsedGpuMemory::Used(bytes) => bytes,
            // WDDM and some virtualised drivers never report the figure.
            UsedGpuMemory::Unavailable => 0,
        };
        let entry = merged
            .entry(process.pid)
            .or_insert_with(|| GpuProcessEntry {
                pid: process.pid,
                name: process_name(process.pid),
                vram_bytes: 0,
            });
        entry.vram_bytes = entry.vram_bytes.max(vram_bytes);
    }

    let mut rows: Vec<GpuProcessEntry> = merged.into_values().collect();
    rows.sort_by(|left, right| {
        right
            .vram_bytes
            .cmp(&left.vram_bytes)
            .then_with(|| left.pid.cmp(&right.pid))
    });
    rows.truncate(MAX_PROCESSES);
    rows
}

fn collect_nvml_processes(device: &Device<'_>) -> Vec<GpuProcessEntry> {
    let graphics = device.running_graphics_processes().unwrap_or_default();
    let compute = device.running_compute_processes().unwrap_or_default();
    merge_processes(graphics, compute)
}

/// `/proc/<pid>/comm` is the kernel's own short name and needs no privileges.
fn process_name(pid: u32) -> String {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|comm| comm.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("pid {pid}"))
}

/// A DRM card with a `device` symlink, used when NVML cannot be loaded.
struct DrmGpu {
    /// `/sys/class/drm/cardN`, not `cardN-DP-1` connector entries.
    card: PathBuf,
    vendor: Vendor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Vendor {
    Amd,
    Intel,
    Other,
}

impl Vendor {
    fn label(self) -> &'static str {
        match self {
            Vendor::Amd => "AMD",
            Vendor::Intel => "Intel",
            Vendor::Other => "DRM",
        }
    }

    fn from_pci_vendor(vendor: Option<&str>) -> Self {
        match vendor {
            Some("0x1002") => Vendor::Amd,
            Some("0x8086") => Vendor::Intel,
            _ => Vendor::Other,
        }
    }
}

impl DrmGpu {
    fn discover() -> Option<Self> {
        let mut cards: Vec<PathBuf> = fs::read_dir(SYS_DRM)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(is_card_name)
            })
            .collect();
        cards.sort();

        for card in cards {
            let device = card.join("device");
            if !device.join("gpu_busy_percent").exists() {
                continue;
            }
            let vendor = Vendor::from_pci_vendor(read_trim(&device.join("vendor")).as_deref());
            return Some(Self { card, vendor });
        }

        None
    }

    fn display_name(&self, device: &Path) -> String {
        if let Some(product) = read_trim(&device.join("product_name")) {
            return product;
        }

        let driver = fs::read_to_string(device.join("uevent"))
            .ok()
            .and_then(|uevent| {
                uevent
                    .lines()
                    .find_map(|line| line.strip_prefix("DRIVER=").map(str::to_string))
            });

        match driver {
            Some(driver) => format!("{} GPU ({driver})", self.vendor.label()),
            None => format!("{} GPU", self.vendor.label()),
        }
    }
}

fn is_card_name(name: &str) -> bool {
    name.strip_prefix("card")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|digit| digit.is_ascii_digit()))
}

fn percentage(used: u64, total: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    clamp_pct((used as f64 / total as f64 * 100.0) as f32)
}

fn clamp_pct(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        0.0
    }
}

fn milliwatts_to_watts(milliwatts: u32) -> f32 {
    milliwatts as f32 / 1000.0
}

fn first_dir(path: &Path) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(path)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs.into_iter().next()
}

fn read_trim(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn read_f32(path: &Path) -> Option<f32> {
    read_trim(path)?
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

fn read_u64(path: &Path) -> Option<u64> {
    read_trim(path)?.parse::<u64>().ok()
}

fn read_millis(path: &Path) -> Option<f32> {
    read_u64(path).map(|milli| milli as f32 / 1000.0)
}

fn read_microwatts(path: &Path) -> Option<f32> {
    read_u64(path).map(|micro| micro as f32 / 1_000_000.0)
}

/// The DRM fan attribute is RPM, while `GpuMetrics::fan_pct` is a percentage:
/// convert against the driver's own maximum and stay quiet when it is missing.
fn read_fan_percentage(hwmon: &Path) -> Option<f32> {
    let rpm = read_u64(&hwmon.join("fan1_input"))? as f32;
    let max = read_u64(&hwmon.join("fan1_max"))? as f32;
    (max > 0.0).then(|| clamp_pct(rpm / max * 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, vram_bytes: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            used_gpu_memory: UsedGpuMemory::Used(vram_bytes),
            gpu_instance_id: None,
            compute_instance_id: None,
        }
    }

    #[test]
    fn percentage_scales_and_clamps() {
        // 1411 MiB of 8 GiB, the figure nvidia-smi reports for an idle 3060 Ti.
        let pct = percentage(1_411_000_000, 8_589_934_592);
        assert!((pct - 16.4).abs() < 0.2, "unexpected utilization {pct}");

        assert_eq!(percentage(0, 0), 0.0);
        assert_eq!(percentage(5, 0), 0.0);
        assert_eq!(percentage(3, 2), 100.0);
    }

    #[test]
    fn merge_processes_deduplicates_by_pid_and_keeps_the_largest_vram() {
        let merged = merge_processes(
            vec![process(7, 100), process(9, 400)],
            vec![process(7, 250), process(11, 50)],
        );

        assert_eq!(merged.len(), 3, "one row per pid: {merged:?}");
        assert_eq!(merged[0].pid, 9);
        assert_eq!(merged[0].vram_bytes, 400);
        assert_eq!(merged[1].pid, 7);
        assert_eq!(merged[1].vram_bytes, 250, "compute figure is not summed");
        assert_eq!(merged[2].pid, 11);
        assert!(!merged[1].name.is_empty());
    }

    #[test]
    fn merge_processes_caps_rows_and_sorts_by_vram_then_pid() {
        let graphics: Vec<ProcessInfo> = (0..12).map(|index| process(100 + index, 10)).collect();
        let merged = merge_processes(graphics, vec![]);

        assert_eq!(merged.len(), MAX_PROCESSES);
        assert_eq!(
            merged.iter().map(|row| row.pid).collect::<Vec<_>>(),
            vec![100, 101, 102, 103, 104, 105, 106, 107],
            "equal VRAM falls back to pid order"
        );
    }

    #[test]
    fn merge_processes_tolerates_unavailable_vram() {
        let unavailable = ProcessInfo {
            used_gpu_memory: UsedGpuMemory::Unavailable,
            ..process(21, 0)
        };
        let merged = merge_processes(vec![unavailable], vec![]);

        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].vram_bytes, 0);
    }

    #[test]
    fn process_name_falls_back_to_the_pid() {
        assert_eq!(process_name(u32::MAX), format!("pid {}", u32::MAX));

        // Own process always exists and always has a comm name.
        let own = process_name(std::process::id());
        assert!(!own.starts_with("pid "), "expected a comm name, got {own}");
    }

    #[test]
    fn card_names_exclude_connectors_and_render_nodes() {
        assert!(is_card_name("card0"));
        assert!(is_card_name("card12"));
        assert!(!is_card_name("card0-DP-1"));
        assert!(!is_card_name("renderD128"));
        assert!(!is_card_name("card"));
        assert!(!is_card_name("version"));
    }

    #[test]
    fn vendor_labels_follow_the_pci_id() {
        assert_eq!(Vendor::from_pci_vendor(Some("0x1002")), Vendor::Amd);
        assert_eq!(Vendor::from_pci_vendor(Some("0x8086")), Vendor::Intel);
        assert_eq!(Vendor::from_pci_vendor(Some("0x10de")), Vendor::Other);
        assert_eq!(Vendor::from_pci_vendor(None).label(), "DRM");
    }

    #[test]
    fn refresh_processes_leaves_the_tick_series_alone() {
        // Neither backend: the table is cleared instead of keeping rows for a GPU
        // that is no longer reporting, and no sample lands in the histories.
        let mut collector = GpuCollector {
            nvml: None,
            drm: None,
        };
        let mut out = GpuMetrics {
            processes: vec![GpuProcessEntry {
                pid: 4242,
                name: "stale".to_string(),
                vram_bytes: 1024,
            }],
            ..GpuMetrics::default()
        };

        collector.refresh_processes(&mut out);

        assert!(out.processes.is_empty());
        assert_eq!(out.history.len(), 0, "a process refresh is not a tick");
        assert_eq!(out.mem_history.len(), 0);
        assert_eq!(out.usage_pct, 0.0, "utilization stays as collected");
    }

    #[test]
    fn unavailable_gpu_is_reported_honestly_and_still_plots() {
        let mut collector = GpuCollector {
            nvml: None,
            drm: None,
        };
        let mut out = GpuMetrics {
            name: "stale".to_string(),
            usage_pct: 42.0,
            ..GpuMetrics::default()
        };

        collector.collect(&mut out, true);

        assert!(!out.available);
        assert_eq!(out.backend, "None");
        assert!(out.name.is_empty(), "stale name must not survive");
        assert_eq!(out.usage_pct, 0.0);
        assert_eq!(out.temp_c, None);
        assert_eq!(out.power_w, None);
        assert_eq!(out.fan_pct, None);
        assert!(out.processes.is_empty());
        // History stays a time series: an unavailable GPU plots a flat zero.
        assert_eq!(out.history.latest(), Some(&0.0));
        assert_eq!(out.mem_history.latest(), Some(&0.0));
    }

    /// Live smoke test: the host has a single RTX 3060 Ti behind NVML. On a
    /// machine without NVML the same call must degrade, not panic.
    #[test]
    fn nvml_smoke_test_detects_host_gpu_or_degrades() {
        let nvml = Nvml::init().ok();
        let nvml_present = nvml
            .as_ref()
            .and_then(|nvml| nvml.device_by_index(0).ok())
            .is_some();

        let mut collector = GpuCollector::new();
        let mut out = GpuMetrics::default();
        collector.collect(&mut out, true);

        if nvml_present {
            assert!(out.available, "NVML works, so the GPU must be available");
            assert_eq!(out.backend, "NVML");
            assert!(!out.name.is_empty(), "device name must resolve");
            assert!(
                out.mem_total_bytes > 0,
                "VRAM total must resolve, got {}",
                out.mem_total_bytes
            );
            assert!(out.usage_pct <= 100.0);
            assert!(out.mem_usage_pct <= 100.0);
            assert!(
                out.temp_c.is_some_and(|temp| (0.0..=120.0).contains(&temp)),
                "implausible temperature {:?}",
                out.temp_c
            );
            assert!(!out.history.is_empty());

            println!(
                "live NVML: {} | {}% util | {:.0}/{:.0} MiB | {:.0}°C | {:.1}/{:.1} W | fan {:?}% | {} / {} MHz | {} processes",
                out.name,
                out.usage_pct,
                out.mem_used_bytes as f64 / 1_048_576.0,
                out.mem_total_bytes as f64 / 1_048_576.0,
                out.temp_c.unwrap_or(f32::NAN),
                out.power_w.unwrap_or(f32::NAN),
                out.power_limit_w.unwrap_or(f32::NAN),
                out.fan_pct,
                out.freq_mhz,
                out.mem_freq_mhz.unwrap_or(f32::NAN),
                out.processes.len(),
            );
        } else {
            println!(
                "live NVML: unavailable on this host ({}), degraded cleanly",
                out.backend
            );
            assert!(out.available || out.backend == "None");
            if out.available {
                assert_eq!(out.backend, "DRM");
            }
        }
    }
}
