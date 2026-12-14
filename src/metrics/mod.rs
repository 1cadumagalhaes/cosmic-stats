//! Metric collectors and the per-tick orchestrator that drives them.
//!
//! Each submodule owns one source (`/proc/stat`, `/proc/meminfo`, NVML, hwmon,
//! `/sys/class/net`, …) and is deliberately ignorant of the others.
//! [`SystemCollector`] is the only place that knows the schedule: which source
//! is collected every tick, which one is throttled, and which one only runs
//! while a popup is open.

pub mod types;

pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod memory;
pub mod network;
pub mod processes;
pub mod sensors;

use std::time::{Duration, Instant};

use crate::config::{Config, ModuleKind};
use crate::message::PopupView;

use types::MetricsSnapshot;

/// `/proc/self/mountinfo` is re-read on the first tick and then this rarely:
/// mounts change when a user plugs in a disk, not once a second.
const MOUNTS_REFRESH_INTERVAL: Duration = Duration::from_secs(10);

/// hwmon scan period when no popup is watching the temperature module. Reading
/// every `hwmon` attribute costs far more than a `/proc` read, and silicon
/// temperature moves slowly.
const SENSORS_REFRESH_INTERVAL: Duration = Duration::from_secs(3);

/// Rows the disk I/O popup asks for. The full process list is already the most
/// expensive scan available; the I/O table is a footnote under the chart.
const DISK_IO_PROCESS_LIMIT: usize = 6;

/// A popup refresh re-scans processes only once the previous scan is this old:
/// clicking through the tabs must not pay for a `/proc` walk per click.
const PROCESS_SCAN_INTERVAL: Duration = Duration::from_millis(250);

/// Owns every collector and decides what a tick actually reads.
///
/// The schedule exists so an idle applet is close to free: nothing scans
/// processes or the hwmon tree while the panel is all the user sees.
pub struct SystemCollector {
    cpu: cpu::CpuCollector,
    memory: memory::MemoryCollector,
    gpu: gpu::GpuCollector,
    disk: disk::DiskCollector,
    network: network::NetworkCollector,
    sensors: sensors::SensorsCollector,
    processes: processes::ProcessCollector,
    /// Ticks completed so far.
    tick_count: u64,
    last_mounts_refresh: Option<Instant>,
    last_sensors_refresh: Option<Instant>,
}

impl SystemCollector {
    /// Builds every collector. GPU initialization is allowed to fail: a machine
    /// without NVML or DRM is a supported configuration.
    pub fn new() -> Self {
        Self {
            cpu: cpu::CpuCollector::new(),
            memory: memory::MemoryCollector::new(),
            gpu: gpu::GpuCollector::new(),
            disk: disk::DiskCollector::new(),
            network: network::NetworkCollector::new(),
            sensors: sensors::SensorsCollector::new(),
            processes: processes::ProcessCollector::new(),
            tick_count: 0,
            last_mounts_refresh: None,
            last_sensors_refresh: None,
        }
    }

    /// Runs one collection pass into `snapshot`.
    ///
    /// `popup_open` and `active_view` are the whole lazy-loading policy: with
    /// the popup closed there is no process scanning and no per-process GPU
    /// query at all.
    pub fn collect_tick(
        &mut self,
        snapshot: &mut MetricsSnapshot,
        config: &Config,
        popup_open: bool,
        active_view: Option<PopupView>,
    ) {
        self.tick_count = self.tick_count.saturating_add(1);
        self.collect(snapshot, config, popup_open, active_view);
    }

    /// Fills in the on-demand data of a popup the user just opened or switched
    /// to, without running a tick.
    ///
    /// A tick would be wrong here. Its delta-based sources divide by the
    /// interval since the previous tick, so a refresh landing on top of the last
    /// tick falls below their minimum sample window and drops that sample, while
    /// one landing outside the cadence pushes an off-cadence sample into every
    /// history. Only the data that exists *because* a popup is open is
    /// refreshed: the process tables, the per-process VRAM list, the disk I/O
    /// rows, and — when a cold snapshot has none — the mount table and the hwmon
    /// readings.
    pub fn refresh_popup_data(
        &mut self,
        snapshot: &mut MetricsSnapshot,
        config: &Config,
        view: PopupView,
    ) {
        let now = Instant::now();

        match view {
            PopupView::Module(ModuleKind::Cpu | ModuleKind::Ram) => {
                if self.process_scan_due(snapshot, now) {
                    snapshot.processes = self.processes.collect(
                        snapshot.memory.total_bytes,
                        config.popup_top_processes_count,
                    );
                    snapshot.last_process_scan = Some(now);
                }
            }
            PopupView::Module(ModuleKind::Gpu) => self.gpu.refresh_processes(&mut snapshot.gpu),
            PopupView::Module(ModuleKind::Disk) => {
                if snapshot.disk.mounts.is_empty() {
                    self.disk
                        .refresh_mounts(&mut snapshot.disk, config.selected_disk_device.as_deref());
                    self.last_mounts_refresh = Some(now);
                }
                let (rows, restricted) = self.processes.collect_disk_io(disk_io_limit(config));
                snapshot.disk.io_processes = rows;
                snapshot.disk.io_processes_restricted = restricted;
            }
            PopupView::Module(ModuleKind::Sensors) => {
                // hwmon is the expensive source of the two, so an already
                // populated list is left to the tick cadence.
                if snapshot.sensors.readings.is_empty() {
                    self.sensors.collect(&mut snapshot.sensors, &snapshot.gpu);
                    self.last_sensors_refresh = Some(now);
                }
            }
            PopupView::Module(ModuleKind::Network) | PopupView::Settings => {}
        }
    }

    /// Resolves the network module to `selected_iface` immediately, so a choice
    /// made in the popup is visible before the next tick.
    pub fn select_network_interface(
        &mut self,
        snapshot: &mut MetricsSnapshot,
        selected_iface: Option<&str>,
    ) {
        self.network
            .apply_selection(&mut snapshot.network, selected_iface);
    }

    /// Zeroes the session traffic counters of the network module.
    pub fn reset_network_session(&mut self, snapshot: &mut MetricsSnapshot) {
        self.network.reset_session(&mut snapshot.network);
    }

    fn collect(
        &mut self,
        snapshot: &mut MetricsSnapshot,
        config: &Config,
        popup_open: bool,
        active_view: Option<PopupView>,
    ) {
        let now = Instant::now();

        // Cheap, always needed: the panel shows these on every style.
        self.cpu
            .collect(&mut snapshot.cpu, &mut snapshot.uptime_secs);
        self.memory.collect(&mut snapshot.memory);
        self.network.collect(
            &mut snapshot.network,
            config.selected_network_iface.as_deref(),
        );

        let refresh_mounts = self.mounts_due(now);
        self.disk.collect(
            &mut snapshot.disk,
            config.selected_disk_device.as_deref(),
            refresh_mounts,
        );
        if refresh_mounts {
            self.last_mounts_refresh = Some(now);
        }

        // Per-process VRAM is the expensive half of the GPU pass, so it only
        // runs while the module that shows it is on screen.
        let include_gpu_processes =
            popup_open && active_view == Some(PopupView::Module(ModuleKind::Gpu));
        self.gpu.collect(&mut snapshot.gpu, include_gpu_processes);

        if self.sensors_due(now, config, popup_open, active_view) {
            self.sensors.collect(&mut snapshot.sensors, &snapshot.gpu);
            self.last_sensors_refresh = Some(now);
        }

        if !popup_open {
            return;
        }

        match active_view {
            Some(PopupView::Module(ModuleKind::Cpu | ModuleKind::Ram)) => {
                // One scan feeds both tabs: `ProcessCollector::collect` returns
                // the union of the top-by-CPU and top-by-RAM rows.
                snapshot.processes = self.processes.collect(
                    snapshot.memory.total_bytes,
                    config.popup_top_processes_count,
                );
                snapshot.last_process_scan = Some(now);
            }
            Some(PopupView::Module(ModuleKind::Disk)) => {
                let (rows, restricted) = self.processes.collect_disk_io(disk_io_limit(config));
                snapshot.disk.io_processes = rows;
                snapshot.disk.io_processes_restricted = restricted;
            }
            _ => {}
        }
    }

    fn process_scan_due(&self, snapshot: &MetricsSnapshot, now: Instant) -> bool {
        snapshot
            .last_process_scan
            .is_none_or(|last| now.duration_since(last) >= PROCESS_SCAN_INTERVAL)
    }

    fn mounts_due(&self, now: Instant) -> bool {
        self.last_mounts_refresh
            .is_none_or(|last| now.duration_since(last) >= MOUNTS_REFRESH_INTERVAL)
    }

    fn sensors_due(
        &self,
        now: Instant,
        config: &Config,
        popup_open: bool,
        active_view: Option<PopupView>,
    ) -> bool {
        self.last_sensors_refresh
            .is_none_or(|last| now.duration_since(last) >= SENSORS_REFRESH_INTERVAL)
            // An enabled Sensors module needs the panel value every tick, and
            // an open Sensors popup needs the full reading list.
            || config.settings_for(ModuleKind::Sensors).enabled
            || (popup_open && active_view == Some(PopupView::Module(ModuleKind::Sensors)))
    }
}

impl Default for SystemCollector {
    fn default() -> Self {
        Self::new()
    }
}

/// Rows the disk I/O table asks for, never more than [`DISK_IO_PROCESS_LIMIT`].
fn disk_io_limit(config: &Config) -> usize {
    config.popup_top_processes_count.min(DISK_IO_PROCESS_LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two ticks, so every delta-based source has an interval to measure.
    fn tick_twice(popup_open: bool, view: PopupView) -> (SystemCollector, MetricsSnapshot) {
        let config = Config::default();
        let mut collector = SystemCollector::new();
        let mut snapshot = MetricsSnapshot::default();

        for _ in 0..2 {
            collector.collect_tick(&mut snapshot, &config, popup_open, Some(view));
        }

        (collector, snapshot)
    }

    #[test]
    fn two_ticks_populate_every_source_without_processes_while_closed() {
        let (collector, snapshot) = tick_twice(false, PopupView::Module(ModuleKind::Cpu));

        assert_eq!(collector.tick_count, 2);

        // CPU: the model is absolute, the per-core bars are sized on the
        // baseline pass, and the second pass yields a real interval.
        assert!(!snapshot.cpu.model.is_empty(), "cpu model comes from /proc");
        assert!(
            !snapshot.cpu.per_core_pct.is_empty(),
            "one bar per logical core"
        );
        assert!((0.0..=100.0).contains(&snapshot.cpu.usage_pct));
        assert_eq!(snapshot.cpu.history.len(), 1, "second tick pushes a sample");
        assert!(snapshot.uptime_secs > 0);

        // RAM and swap.
        assert!(snapshot.memory.total_bytes > 0);
        assert!(snapshot.memory.used_bytes <= snapshot.memory.total_bytes);
        assert!((0.0..=100.0).contains(&snapshot.memory.usage_pct));
        assert_eq!(snapshot.memory.history.len(), 2, "one sample per tick");

        // Disk: mount table read on the first tick, usage resolved from statvfs.
        assert!(!snapshot.disk.mounts.is_empty(), "/proc/self/mountinfo");
        assert!((0.0..=100.0).contains(&snapshot.disk.usage_pct));

        // Network: only the counter deltas need a second tick.
        assert!(!snapshot.network.interfaces.is_empty(), "/sys/class/net");

        // Sensors ran on the first tick; a host without hwmon is legitimate, so
        // the schedule rather than the reading count is what gets asserted.
        assert!(collector.last_sensors_refresh.is_some());
        assert!(collector.last_mounts_refresh.is_some());

        // Popup closed: zero background process scanning.
        assert!(snapshot.processes.is_empty());
        assert_eq!(snapshot.last_process_scan, None);
        assert!(snapshot.disk.io_processes.is_empty());
    }

    #[test]
    fn process_scan_is_lazy_and_follows_the_open_tab() {
        let config = Config::default();
        let mut collector = SystemCollector::new();
        let mut snapshot = MetricsSnapshot::default();
        assert_eq!(snapshot.last_process_scan, None);

        // RAM tab: one scan feeds the CPU and RAM tables.
        collector.collect_tick(
            &mut snapshot,
            &config,
            true,
            Some(PopupView::Module(ModuleKind::Ram)),
        );
        assert!(snapshot.last_process_scan.is_some());
        assert!(
            !snapshot.processes.is_empty(),
            "an open RAM popup must list processes"
        );
        assert!(snapshot.processes.len() <= 2 * config.popup_top_processes_count);

        // Disk tab: I/O rows instead, capped at the module's own limit. The rows
        // themselves depend on /proc/[pid]/io being readable.
        collector.refresh_popup_data(&mut snapshot, &config, PopupView::Module(ModuleKind::Disk));
        assert!(snapshot.disk.io_processes.len() <= DISK_IO_PROCESS_LIMIT);

        // Settings tab: neither table is refreshed, and nothing panics.
        collector.refresh_popup_data(&mut snapshot, &config, PopupView::Settings);
    }

    #[test]
    fn the_disk_io_table_is_capped_below_the_full_process_list() {
        let generous = Config {
            popup_top_processes_count: 100,
            ..Config::default()
        };
        assert_eq!(disk_io_limit(&generous), DISK_IO_PROCESS_LIMIT);

        let modest = Config {
            popup_top_processes_count: 3,
            ..Config::default()
        };
        assert_eq!(disk_io_limit(&modest), 3);

        let disabled = Config {
            popup_top_processes_count: 0,
            ..Config::default()
        };
        assert_eq!(disk_io_limit(&disabled), 0);
    }

    #[test]
    fn reset_network_session_zeroes_the_counters() {
        let config = Config::default();
        let mut collector = SystemCollector::new();
        let mut snapshot = MetricsSnapshot::default();
        collector.collect_tick(&mut snapshot, &config, false, None);

        snapshot.network.session_rx_bytes = 4_096;
        snapshot.network.session_tx_bytes = 1_024;
        snapshot.network.peak_rx_bps = 100.0;
        snapshot.network.peak_tx_bps = 50.0;

        collector.reset_network_session(&mut snapshot);

        assert_eq!(snapshot.network.session_rx_bytes, 0);
        assert_eq!(snapshot.network.session_tx_bytes, 0);
        assert_eq!(snapshot.network.peak_rx_bps, 0.0);
        assert_eq!(snapshot.network.peak_tx_bps, 0.0);
    }

    #[test]
    fn mounts_are_throttled_to_ten_seconds() {
        let config = Config::default();
        let mut collector = SystemCollector::new();
        let mut snapshot = MetricsSnapshot::default();

        let start = Instant::now();
        assert!(
            collector.mounts_due(start),
            "first tick always reads mounts"
        );

        collector.collect_tick(&mut snapshot, &config, false, None);
        let after = collector.last_mounts_refresh.expect("mounts were read");

        assert!(!collector.mounts_due(after + Duration::from_secs(9)));
        assert!(collector.mounts_due(after + MOUNTS_REFRESH_INTERVAL));
    }

    #[test]
    fn sensors_are_due_on_first_tick_every_three_seconds_and_for_their_module() {
        let mut config = Config::default();
        config
            .modules
            .get_mut(&ModuleKind::Sensors)
            .expect("default config carries every module")
            .enabled = false;

        let mut collector = SystemCollector::new();
        let start = Instant::now();
        assert!(
            collector.sensors_due(start, &config, false, None),
            "first tick always scans hwmon"
        );

        collector.last_sensors_refresh = Some(start);
        assert!(!collector.sensors_due(start, &config, false, None));
        assert!(collector.sensors_due(start + SENSORS_REFRESH_INTERVAL, &config, false, None));

        // An open Sensors popup and an enabled Sensors module both bypass the
        // throttle: the panel value cannot be three seconds stale.
        assert!(collector.sensors_due(
            start,
            &config,
            true,
            Some(PopupView::Module(ModuleKind::Sensors))
        ));
        assert!(!collector.sensors_due(
            start,
            &config,
            true,
            Some(PopupView::Module(ModuleKind::Cpu))
        ));

        config
            .modules
            .get_mut(&ModuleKind::Sensors)
            .expect("default config carries every module")
            .enabled = true;
        assert!(collector.sensors_due(start, &config, false, None));
    }

    #[test]
    fn refresh_popup_data_never_runs_a_tick() {
        let config = Config::default();
        let mut collector = SystemCollector::new();
        let mut snapshot = MetricsSnapshot::default();

        // One tick, so every delta-based series has its baseline.
        collector.collect_tick(&mut snapshot, &config, false, None);
        let ticks = collector.tick_count;
        let series = (
            snapshot.cpu.history.len(),
            snapshot.memory.history.len(),
            snapshot.disk.read_history.len(),
            snapshot.network.rx_history.len(),
        );

        for view in [
            PopupView::Module(ModuleKind::Cpu),
            PopupView::Module(ModuleKind::Gpu),
            PopupView::Module(ModuleKind::Disk),
            PopupView::Module(ModuleKind::Sensors),
            PopupView::Module(ModuleKind::Network),
            PopupView::Settings,
        ] {
            collector.refresh_popup_data(&mut snapshot, &config, view);
        }

        // Opening a popup must not invent a tick: no off-cadence sample in any
        // history, and no tick counted.
        assert_eq!(collector.tick_count, ticks, "a refresh is not a tick");
        assert_eq!(
            (
                snapshot.cpu.history.len(),
                snapshot.memory.history.len(),
                snapshot.disk.read_history.len(),
                snapshot.network.rx_history.len(),
            ),
            series,
            "refreshing a popup pushed a sample into a tick series"
        );
    }

    #[test]
    fn refresh_popup_data_fills_an_empty_mount_table_but_keeps_a_loaded_one() {
        let config = Config::default();
        let mut collector = SystemCollector::new();
        let mut snapshot = MetricsSnapshot::default();

        // A cold snapshot with no tick yet: the disk page still needs mounts.
        assert!(snapshot.disk.mounts.is_empty());
        collector.refresh_popup_data(&mut snapshot, &config, PopupView::Module(ModuleKind::Disk));
        assert!(
            !snapshot.disk.mounts.is_empty(),
            "the disk page must not render an empty mount table"
        );
        let read_at = collector.last_mounts_refresh.expect("mounts were read");

        // A warm one is left to the tick cadence instead of re-read per click.
        collector.refresh_popup_data(&mut snapshot, &config, PopupView::Module(ModuleKind::Disk));
        assert_eq!(collector.last_mounts_refresh, Some(read_at));
    }

    #[test]
    fn process_scans_are_throttled_across_popup_switches() {
        let config = Config::default();
        let mut collector = SystemCollector::new();
        let mut snapshot = MetricsSnapshot::default();

        collector.refresh_popup_data(&mut snapshot, &config, PopupView::Module(ModuleKind::Cpu));
        let first_scan = snapshot.last_process_scan.expect("the first scan runs");

        // Two clicks landing inside `PROCESS_SCAN_INTERVAL` reuse the scan.
        collector.refresh_popup_data(&mut snapshot, &config, PopupView::Module(ModuleKind::Ram));
        assert_eq!(snapshot.last_process_scan, Some(first_scan));

        // An older scan is refreshed.
        snapshot.last_process_scan = Some(first_scan - PROCESS_SCAN_INTERVAL);
        collector.refresh_popup_data(&mut snapshot, &config, PopupView::Module(ModuleKind::Ram));
        assert!(snapshot.last_process_scan.expect("scan timestamp") > first_scan);
    }

    #[test]
    fn select_network_interface_resolves_before_the_next_tick() {
        let config = Config::default();
        let mut collector = SystemCollector::new();
        let mut snapshot = MetricsSnapshot::default();
        collector.collect_tick(&mut snapshot, &config, false, None);

        let target = match snapshot
            .network
            .interfaces
            .iter()
            .find(|iface| Some(iface.name.as_str()) != snapshot.network.selected.as_deref())
        {
            Some(iface) => iface.name.clone(),
            None => {
                println!("fewer than two interfaces on this host");
                return;
            }
        };
        snapshot.network.rx_history.push(1.0);

        collector.select_network_interface(&mut snapshot, Some(&target));
        assert_eq!(snapshot.network.selected.as_deref(), Some(target.as_str()));
        assert!(snapshot.network.rx_history.is_empty(), "a switch resets it");

        // A pin that does not exist resolves to nothing, not to a guess.
        collector.select_network_interface(&mut snapshot, Some("nosuchif0"));
        assert_eq!(snapshot.network.selected, None);
    }
}
