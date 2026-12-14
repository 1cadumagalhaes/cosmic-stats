//! Metric payload types.
//!
//! Phase 1 freezes the shape only: every struct is `Debug + Clone + Default`,
//! and every time series is a [`RingBuffer`] with the same capacity, so Phase 2
//! collectors only have to fill fields and Phase 3 widgets only have to read
//! them.

use std::collections::VecDeque;
use std::time::Instant;

/// Samples retained per series. At the default 1 s tick this is three minutes
/// of history, enough to fill a 100 px line chart without aliasing.
pub const HISTORY_CAP: usize = 180;

/// Fixed-capacity history that drops the oldest sample on overflow.
#[derive(Debug, Clone)]
pub struct RingBuffer<T> {
    samples: VecDeque<T>,
    capacity: usize,
}

#[allow(
    dead_code,
    reason = "complete container contract; the applet reads samples through `last_n`/`as_vec`"
)]
impl<T> RingBuffer<T> {
    /// A buffer holding at most `capacity` samples; zero is treated as one.
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            samples: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    /// Append a sample, evicting the oldest once full.
    pub fn push(&mut self, value: T) {
        if self.samples.len() == self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back(value);
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Most recently pushed sample.
    pub fn latest(&self) -> Option<&T> {
        self.samples.back()
    }

    /// Oldest to newest.
    pub fn iter(&self) -> std::collections::vec_deque::Iter<'_, T> {
        self.samples.iter()
    }

    /// The newest `n` samples, oldest first.
    pub fn last_n(&self, n: usize) -> Vec<T>
    where
        T: Clone,
    {
        let skip = self.samples.len().saturating_sub(n);
        self.samples.iter().skip(skip).cloned().collect()
    }

    /// The whole series, oldest first.
    pub fn as_vec(&self) -> Vec<T>
    where
        T: Clone,
    {
        self.samples.iter().cloned().collect()
    }
}

impl<T> Default for RingBuffer<T> {
    fn default() -> Self {
        Self::new(HISTORY_CAP)
    }
}

/// One row of the popup process list.
#[derive(Debug, Clone, Default)]
pub struct ProcessEntry {
    pub pid: u32,
    pub name: String,
    /// Share of total CPU time, 0..=100.
    pub cpu_pct: f32,
    /// Resident memory in bytes.
    pub mem_bytes: u64,
    /// Share of total RAM, 0..=100.
    ///
    /// The RAM table renders bytes, not the share, but the scanner computes it
    /// so a percentage column never needs a second pass.
    #[allow(
        dead_code,
        reason = "computed by the scanner, no column renders it yet"
    )]
    pub mem_pct: f32,
}

/// One GPU process row (VRAM usage via NVML).
#[derive(Debug, Clone, Default)]
pub struct GpuProcessEntry {
    pub pid: u32,
    pub name: String,
    pub vram_bytes: u64,
}

/// One disk I/O process row (from `/proc/[pid]/io` when readable).
#[derive(Debug, Clone, Default)]
pub struct DiskProcessEntry {
    pub pid: u32,
    pub name: String,
    pub read_bps: f64,
    pub write_bps: f64,
}

/// CPU package and per-core state.
#[derive(Debug, Clone, Default)]
pub struct CpuMetrics {
    pub model: String,
    /// Aggregate utilization, 0..=100.
    pub usage_pct: f32,
    /// Per-logical-core utilization, 0..=100.
    pub per_core_pct: Vec<f32>,
    pub freq_mhz: f32,
    pub temp_c: Option<f32>,
    /// 1, 5 and 15 minute load averages.
    pub load_avg: [f32; 3],
    pub user_pct: f32,
    pub system_pct: f32,
    pub iowait_pct: f32,
    pub idle_pct: f32,
    pub history: RingBuffer<f32>,
    pub system_history: RingBuffer<f32>,
}

/// RAM and swap state.
#[derive(Debug, Clone, Default)]
pub struct MemoryMetrics {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    /// Active non-reclaimable application/kernel usage.
    pub app_bytes: u64,
    /// Buffers + page cache + SReclaimable, reported separately so "used" stays honest.
    pub cached_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub zram_used_bytes: Option<u64>,
    /// Linux PSI `some avg10` memory pressure percentage, when available.
    pub pressure_some_avg10: Option<f32>,
    /// 0..=100.
    pub usage_pct: f32,
    /// 0..=100, zero when swap is disabled.
    pub swap_pct: f32,
    pub history: RingBuffer<f32>,
    pub swap_history: RingBuffer<f32>,
}

/// GPU state. `available` is false when NVML/DRM is missing or has no device, in
/// which case the module shows an explanatory mini label instead of zeros.
#[derive(Debug, Clone, Default)]
pub struct GpuMetrics {
    pub name: String,
    pub backend: String,
    pub available: bool,
    /// 0..=100.
    pub usage_pct: f32,
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    /// 0..=100.
    pub mem_usage_pct: f32,
    pub temp_c: Option<f32>,
    pub power_w: Option<f32>,
    pub power_limit_w: Option<f32>,
    pub freq_mhz: f32,
    pub mem_freq_mhz: Option<f32>,
    /// 0..=100.
    pub fan_pct: Option<f32>,
    pub history: RingBuffer<f32>,
    pub mem_history: RingBuffer<f32>,
    pub processes: Vec<GpuProcessEntry>,
}

/// A mounted filesystem row.
#[derive(Debug, Clone, Default)]
pub struct DiskMount {
    /// Kernel device name, e.g. `nvme0n1p2`.
    pub device: String,
    pub mount_point: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    /// 0..=100.
    pub usage_pct: f32,
}

/// A physical block device (SSD/HDD), independent of its mounts.
#[derive(Debug, Clone, Default)]
pub struct PhysicalDisk {
    /// Kernel name, e.g. `nvme0n1`.
    pub name: String,
    pub model: String,
    /// Capacity of the whole device, independent of what is mounted on it.
    #[allow(
        dead_code,
        reason = "capacity of the pinned device; the panel shows mount usage"
    )]
    pub total_bytes: u64,
    pub temp_c: Option<f32>,
    pub read_bps: f64,
    pub write_bps: f64,
    pub total_read_bytes: u64,
    pub total_write_bytes: u64,
    pub read_history: RingBuffer<f64>,
    pub write_history: RingBuffer<f64>,
}

/// Disk usage plus aggregated I/O for the selected device.
#[derive(Debug, Clone, Default)]
pub struct DiskMetrics {
    pub mounts: Vec<DiskMount>,
    pub devices: Vec<PhysicalDisk>,
    /// Usage of the selected mount/device, 0..=100.
    pub usage_pct: f32,
    pub read_bps: f64,
    pub write_bps: f64,
    pub total_read_bytes: u64,
    pub total_write_bytes: u64,
    pub usage_history: RingBuffer<f32>,
    pub read_history: RingBuffer<f64>,
    pub write_history: RingBuffer<f64>,
    pub io_processes: Vec<DiskProcessEntry>,
    pub io_processes_restricted: bool,
}

/// One network interface seen in `/sys/class/net`.
#[derive(Debug, Clone, Default)]
pub struct NetworkInterface {
    pub name: String,
    pub is_physical: bool,
    pub rx_bps: f64,
    pub tx_bps: f64,
    /// Counters since boot, used to derive rates.
    #[allow(
        dead_code,
        reason = "raw counters kept for rate derivation and per-interface totals"
    )]
    pub total_rx_bytes: u64,
    #[allow(
        dead_code,
        reason = "raw counters kept for rate derivation and per-interface totals"
    )]
    pub total_tx_bytes: u64,
    pub is_up: bool,
    pub mac: Option<String>,
    pub speed_mbps: Option<u32>,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
}

/// Aggregate traffic for the resolved interface.
#[derive(Debug, Clone, Default)]
pub struct NetworkMetrics {
    pub interfaces: Vec<NetworkInterface>,
    /// Interface the panel is currently showing; resolved from
    /// `Config::selected_network_iface` or the default route.
    pub selected: Option<String>,
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub peak_rx_bps: f64,
    pub peak_tx_bps: f64,
    /// Traffic accumulated since the applet started, cleared by
    /// `Message::ResetNetworkSession`.
    pub session_rx_bytes: u64,
    pub session_tx_bytes: u64,
    pub rx_history: RingBuffer<f64>,
    pub tx_history: RingBuffer<f64>,
}

/// What a sensor reading measures, used to pick the formatter and unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum SensorKind {
    CpuTemp,
    GpuTemp,
    DiskTemp,
    Fan,
    Power,
    Voltage,
    /// Laptop battery level, matched by the popup's formatter.
    #[allow(dead_code, reason = "no host classifies a battery reading yet")]
    Battery,
    #[default]
    Other,
}

/// A single hwmon/NVML-derived reading.
#[derive(Debug, Clone, Default)]
pub struct SensorReading {
    /// Stable identifier across reboots (e.g. `k10temp:Tctl` or `nvml:gpu0:temp`).
    pub id: String,
    /// Hardware group label (e.g. `k10temp`, `RTX 3060 Ti`, `nvme0`).
    pub group: String,
    pub kind: SensorKind,
    /// Human label from the hwmon attribute, e.g. `Tctl` or `fan1`.
    pub label: String,
    /// Raw value in the unit implied by `kind`: °C, RPM, W, V, %.
    pub value: f32,
    pub history: RingBuffer<f32>,
}

/// Expanded sensor list for the temperature module.
#[derive(Debug, Clone, Default)]
pub struct SensorsMetrics {
    pub readings: Vec<SensorReading>,
    /// Hottest reading across all sources, if any.
    pub max_temp_c: Option<f32>,
    pub cpu_temp_c: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    pub max_fan_rpm: Option<f32>,
}

/// One collection pass. Phase 2 fills this; Phase 3 renders it.
#[derive(Debug, Clone, Default)]
pub struct MetricsSnapshot {
    pub cpu: CpuMetrics,
    pub memory: MemoryMetrics,
    pub gpu: GpuMetrics,
    pub disk: DiskMetrics,
    pub network: NetworkMetrics,
    pub sensors: SensorsMetrics,
    /// Top processes, refreshed lazily rather than every tick.
    pub processes: Vec<ProcessEntry>,
    pub uptime_secs: u64,
    /// When `processes` was last refreshed, so the scanner can throttle itself.
    pub last_process_scan: Option<Instant>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_evicts_oldest_at_capacity() {
        let mut buffer = RingBuffer::new(3);
        assert!(buffer.is_empty());
        assert_eq!(buffer.latest(), None);

        buffer.push(1.0);
        buffer.push(2.0);
        assert_eq!(buffer.len(), 2);
        assert_eq!(buffer.latest(), Some(&2.0));

        buffer.push(3.0);
        buffer.push(4.0);
        assert_eq!(buffer.len(), 3);
        assert_eq!(buffer.as_vec(), vec![2.0, 3.0, 4.0]);
        assert_eq!(buffer.latest(), Some(&4.0));
    }

    #[test]
    fn ring_buffer_capacity_never_drops_below_one() {
        let mut buffer = RingBuffer::new(0);
        buffer.push(7);
        buffer.push(8);
        assert_eq!(buffer.len(), 1);
        assert_eq!(buffer.as_vec(), vec![8]);
    }

    #[test]
    fn ring_buffer_last_n_and_iteration_are_oldest_first() {
        let mut buffer = RingBuffer::new(HISTORY_CAP);
        for value in 0..5 {
            buffer.push(value as f64);
        }

        assert_eq!(
            buffer.iter().copied().collect::<Vec<_>>(),
            vec![0.0, 1.0, 2.0, 3.0, 4.0]
        );
        assert_eq!(buffer.last_n(2), vec![3.0, 4.0]);
        assert_eq!(buffer.last_n(0), Vec::<f64>::new());
        assert_eq!(buffer.last_n(99), buffer.as_vec());
    }

    #[test]
    fn ring_buffer_default_keeps_full_history_window() {
        let mut buffer = RingBuffer::<f32>::default();
        for value in 0..(HISTORY_CAP + 10) {
            buffer.push(value as f32);
        }
        assert_eq!(buffer.len(), HISTORY_CAP);
        assert_eq!(buffer.latest(), Some(&((HISTORY_CAP + 9) as f32)));
    }

    #[test]
    fn snapshot_default_is_zeroed_with_history_buffers() {
        let snapshot = MetricsSnapshot::default();

        assert_eq!(snapshot.uptime_secs, 0);
        assert!(!snapshot.gpu.available);
        assert!(snapshot.processes.is_empty());
        assert_eq!(snapshot.last_process_scan, None);

        // Every default series already has the standard capacity.
        assert_eq!(snapshot.cpu.history.len(), 0);
        assert_eq!(snapshot.memory.history.len(), 0);
        assert_eq!(snapshot.disk.usage_history.len(), 0);
        assert_eq!(snapshot.network.rx_history.len(), 0);

        let mut cpu = snapshot.cpu.clone();
        for value in 0..(HISTORY_CAP + 1) {
            cpu.history.push(value as f32);
        }
        assert_eq!(cpu.history.len(), HISTORY_CAP);
    }

    #[test]
    fn metric_structs_are_cloneable_and_pushable() {
        let mut network = NetworkMetrics {
            selected: Some("wlan0".to_string()),
            ..NetworkMetrics::default()
        };
        network.rx_history.push(1_500_000.0);
        network.tx_history.push(240_000.0);

        let clone = network.clone();
        assert_eq!(clone.selected.as_deref(), Some("wlan0"));
        assert_eq!(clone.rx_history.latest(), Some(&1_500_000.0));
        assert_eq!(clone.tx_history.latest(), Some(&240_000.0));

        let readings = SensorsMetrics {
            readings: vec![SensorReading {
                kind: SensorKind::CpuTemp,
                label: "Tctl".to_string(),
                value: 48.0,
                ..SensorReading::default()
            }],
            ..SensorsMetrics::default()
        };
        assert_eq!(readings.readings.len(), 1);
        assert_eq!(readings.readings[0].kind, SensorKind::CpuTemp);
        assert_eq!(SensorKind::default(), SensorKind::Other);
        assert_eq!(ProcessEntry::default().pid, 0);
    }
}
