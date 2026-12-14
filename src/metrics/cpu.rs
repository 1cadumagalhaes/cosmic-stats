//! CPU collector.
//!
//! `/proc/stat` reports tick counters accumulated since boot, so every
//! utilization number here is a *delta* between two samples: the first pass can
//! only record a baseline and report zero, and from the second pass on the
//! percentages are real. Everything else (`/proc/cpuinfo`, `/proc/loadavg`,
//! `/proc/uptime`, cpufreq, hwmon) is an absolute reading and is refreshed on
//! every pass, the first one included.
//!
//! Grouping follows `DESIGN.md` § 3: `user` folds in `nice`, `system` folds in
//! `irq` and `softirq`, and `steal` counts as busy because the vCPU did run.
//! `guest`/`guest_nice` are ignored: the kernel already accounts them inside
//! `user`/`nice`, so adding them would double-count.
//!
//! Writes are skipped when a source is unreadable; nothing here panics on a
//! missing file, a short line or a zero-length interval.

use std::fs;
use std::path::Path;

use super::types::CpuMetrics;

const PROC_STAT: &str = "/proc/stat";
const PROC_CPUINFO: &str = "/proc/cpuinfo";
const PROC_LOADAVG: &str = "/proc/loadavg";
const PROC_UPTIME: &str = "/proc/uptime";
/// One directory per logical core, each with an optional `cpufreq` policy.
const CPU_SYSFS_ROOT: &str = "/sys/devices/system/cpu";
const HWMON_ROOT: &str = "/sys/class/hwmon";

/// Raw tick counters from one `cpu` (aggregate) or `cpuN` (per-core) line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuTicks {
    /// Normal processes, in `USER_HZ` ticks.
    pub user: u64,
    /// Niced processes, in ticks.
    pub nice: u64,
    /// Kernel time, in ticks.
    pub system: u64,
    /// Time with nothing to run, in ticks.
    pub idle: u64,
    /// Idle time while a block device request was outstanding.
    pub iowait: u64,
    /// Hard IRQ time.
    pub irq: u64,
    /// Soft IRQ time.
    pub softirq: u64,
    /// Time stolen by the hypervisor.
    pub steal: u64,
}

impl CpuTicks {
    /// Idle in the accounting sense: also counts time the CPU sat available
    /// while waiting on I/O.
    fn idle_total(&self) -> u64 {
        self.idle.saturating_add(self.iowait)
    }

    /// Busy in the accounting sense. `steal` is included: the CPU was not ours,
    /// but it was not idle either.
    fn busy(&self) -> u64 {
        self.user
            .saturating_add(self.nice)
            .saturating_add(self.system)
            .saturating_add(self.irq)
            .saturating_add(self.softirq)
            .saturating_add(self.steal)
    }

    /// All accounted ticks, used as the denominator of every percentage.
    fn total(&self) -> u64 {
        self.idle_total().saturating_add(self.busy())
    }

    /// `user` + `nice`, the "user" band of the module's breakdown.
    fn user_group(&self) -> u64 {
        self.user.saturating_add(self.nice)
    }

    /// `system` + `irq` + `softirq`, the "system" band of the breakdown.
    fn system_group(&self) -> u64 {
        self.system
            .saturating_add(self.irq)
            .saturating_add(self.softirq)
    }
}

/// One `/proc/stat` sample: the aggregate `cpu` line plus every `cpuN` line, in
/// kernel order (`cpu0` first).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcStat {
    pub total: CpuTicks,
    pub cores: Vec<CpuTicks>,
}

/// Utilization split of one interval, each field `0..=100`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CpuShare {
    pub usage_pct: f32,
    pub user_pct: f32,
    pub system_pct: f32,
    pub iowait_pct: f32,
    pub idle_pct: f32,
}

impl CpuShare {
    /// Utilization between two counter samples. Identical samples yield zeros
    /// rather than a division by a zero-tick interval.
    fn between(previous: &CpuTicks, current: &CpuTicks) -> Self {
        let delta_total = current.total().saturating_sub(previous.total());
        if delta_total == 0 {
            return Self::default();
        }
        let delta_idle = current.idle_total().saturating_sub(previous.idle_total());
        Self {
            usage_pct: pct(delta_total.saturating_sub(delta_idle), delta_total),
            user_pct: pct(
                current.user_group().saturating_sub(previous.user_group()),
                delta_total,
            ),
            system_pct: pct(
                current
                    .system_group()
                    .saturating_sub(previous.system_group()),
                delta_total,
            ),
            iowait_pct: pct(current.iowait.saturating_sub(previous.iowait), delta_total),
            idle_pct: pct(current.idle.saturating_sub(previous.idle), delta_total),
        }
    }

    /// Utilization averaged over the whole uptime. Used for a core that just
    /// appeared (CPU hotplug), where no previous tick count exists, so its first
    /// reported value is a since-boot average instead of a fake zero.
    fn since_boot(current: &CpuTicks) -> Self {
        Self::between(&CpuTicks::default(), current)
    }
}

/// A CPU package temperature candidate scraped from hwmon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HwmonReading {
    /// `name` of the hwmon device, e.g. `k10temp`.
    pub driver: String,
    /// `tempN_label` when the driver provides one, else empty.
    pub label: String,
    /// Raw `tempN_input`, in millidegrees Celsius.
    pub milli_c: i64,
}

/// Candidate drivers in preference order, with the label that reports the whole
/// package. `k10temp` covers AMD CPUs (`Tctl` is the control temperature the
/// SVI telemetry targets), `coretemp` covers Intel's `Package id 0`, `zenpower`
/// is the out-of-tree AMD driver, and `amdgpu` is the last resort on APUs whose
/// only die sensor is exposed by the graphics driver.
const TEMP_PREFERENCES: &[(&str, &[&str])] = &[
    ("k10temp", &["Tctl", "Tccd1"]),
    ("coretemp", &["Package id 0"]),
    ("zenpower", &["Tdie", "Tctl"]),
    ("amdgpu", &["edge"]),
];

/// Picks the package temperature from every `tempN_input` read under
/// `/sys/class/hwmon`. Drivers outside [`TEMP_PREFERENCES`] (an NVMe drive, for
/// instance) are never mistaken for the CPU.
pub fn pick_cpu_temp(readings: &[HwmonReading]) -> Option<f32> {
    for (driver, labels) in TEMP_PREFERENCES {
        for label in *labels {
            if let Some(reading) = readings
                .iter()
                .find(|candidate| candidate.driver == *driver && candidate.label == *label)
            {
                return Some(milli_to_celsius(reading.milli_c));
            }
        }
        // No preferred label, but the right driver is present: take its warmest
        // sensor rather than reporting nothing.
        let hottest = readings
            .iter()
            .filter(|candidate| candidate.driver == *driver)
            .max_by_key(|candidate| candidate.milli_c);
        if let Some(reading) = hottest {
            return Some(milli_to_celsius(reading.milli_c));
        }
    }
    None
}

fn milli_to_celsius(milli_c: i64) -> f32 {
    (milli_c as f64 / 1000.0) as f32
}

/// Parses the aggregate `cpu` line and every `cpuN` line of `/proc/stat`.
///
/// Returns `None` when the aggregate line is missing or unparseable: without it
/// there is no number worth showing. Other lines in the file (`intr`, `ctxt`,
/// `btime`, ...) are skipped.
pub fn parse_proc_stat(contents: &str) -> Option<ProcStat> {
    let mut total = None;
    let mut cores = Vec::new();

    for line in contents.lines() {
        let mut fields = line.split_whitespace();
        let Some(key) = fields.next() else { continue };
        let Some(index) = key.strip_prefix("cpu") else {
            continue;
        };

        if index.is_empty() {
            total = Some(parse_ticks(fields)?);
        } else if index.chars().all(|character| character.is_ascii_digit()) {
            cores.push(parse_ticks(fields)?);
        }
    }

    Some(ProcStat {
        total: total?,
        cores,
    })
}

/// Reads up to the eight counters this module accounts for. Kernels older than
/// 2.6.11 stop at `idle`, so a short line is accepted and the tail stays zero.
fn parse_ticks<'a>(mut fields: impl Iterator<Item = &'a str>) -> Option<CpuTicks> {
    let mut ticks = CpuTicks::default();
    let mut seen = 0;
    while seen < 8 {
        let Some(field) = fields.next() else { break };
        let value = field.parse::<u64>().ok()?;
        match seen {
            0 => ticks.user = value,
            1 => ticks.nice = value,
            2 => ticks.system = value,
            3 => ticks.idle = value,
            4 => ticks.iowait = value,
            5 => ticks.irq = value,
            6 => ticks.softirq = value,
            _ => ticks.steal = value,
        }
        seen += 1;
    }
    // `user nice system idle` is the shortest line the kernel has ever emitted.
    (seen >= 4).then_some(ticks)
}

/// Parses the first three fields of `/proc/loadavg` (1, 5 and 15 minute
/// averages). Trailing fields are the runqueue and last PID, which this applet
/// does not show.
pub fn parse_loadavg(contents: &str) -> Option<[f32; 3]> {
    let mut fields = contents.split_whitespace();
    let mut averages = [0.0f32; 3];
    for average in &mut averages {
        *average = finite_or_zero(fields.next()?.parse::<f32>().ok()?);
    }
    Some(averages)
}

/// Parses the first field of `/proc/uptime` (seconds since boot, with two
/// decimals) into whole seconds.
pub fn parse_uptime(contents: &str) -> Option<u64> {
    let seconds = contents.split_whitespace().next()?.parse::<f64>().ok()?;
    (seconds.is_finite() && seconds >= 0.0).then_some(seconds as u64)
}

/// CPU package and per-core state collector.
///
/// Holds the previous `/proc/stat` sample and the model string; all output goes
/// through the `out` argument so the collector itself stays cheap to keep.
#[derive(Debug, Clone, Default)]
pub struct CpuCollector {
    /// `model name` from `/proc/cpuinfo`, read once because it never changes.
    model: String,
    /// Tick counters of the previous pass, absent until the second pass.
    previous: Option<ProcStat>,
}

impl CpuCollector {
    pub fn new() -> Self {
        Self {
            model: read_cpu_model(),
            previous: None,
        }
    }

    /// One collection pass. `uptime_secs` is set from `/proc/uptime` and left
    /// untouched if that file cannot be read.
    pub fn collect(&mut self, out: &mut CpuMetrics, uptime_secs: &mut u64) {
        out.model.clone_from(&self.model);

        // Absolute sources first: they are valid even on the baseline pass.
        out.freq_mhz = read_freq_mhz();
        out.temp_c = pick_cpu_temp(&read_hwmon_readings(Path::new(HWMON_ROOT)));
        if let Some(load) = read_text(PROC_LOADAVG).and_then(|text| parse_loadavg(&text)) {
            out.load_avg = load;
        }
        if let Some(seconds) = read_text(PROC_UPTIME).and_then(|text| parse_uptime(&text)) {
            *uptime_secs = seconds;
        }

        let Some(current) = read_text(PROC_STAT).and_then(|text| parse_proc_stat(&text)) else {
            return;
        };
        apply_stat(out, self.previous.as_ref(), &current);
        self.previous = Some(current);
    }
}

/// Fills the tick-derived fields of `out`. Returns `true` when a real interval
/// was measured and therefore appended to the histories; the first pass only
/// records the baseline, so nothing is pushed and the charts do not start with
/// a fabricated zero.
fn apply_stat(out: &mut CpuMetrics, previous: Option<&ProcStat>, current: &ProcStat) -> bool {
    let Some(previous) = previous else {
        // Baseline pass: the counters are absolute, the deltas are not yet.
        out.usage_pct = 0.0;
        out.user_pct = 0.0;
        out.system_pct = 0.0;
        out.iowait_pct = 0.0;
        out.idle_pct = 0.0;
        // The bars are sized for the real core count even before the first
        // interval, so the widget never has to grow on tick 2.
        out.per_core_pct = vec![0.0; current.cores.len()];
        return false;
    };

    out.per_core_pct = current
        .cores
        .iter()
        .enumerate()
        .map(|(index, ticks)| match previous.cores.get(index) {
            Some(previous_core) => CpuShare::between(previous_core, ticks).usage_pct,
            // A core that just appeared (hotplug) has no previous counters,
            // so its first value is a since-boot average, not a fake zero.
            None => CpuShare::since_boot(ticks).usage_pct,
        })
        .collect();

    let share = CpuShare::between(&previous.total, &current.total);
    out.usage_pct = share.usage_pct;
    out.user_pct = share.user_pct;
    out.system_pct = share.system_pct;
    out.iowait_pct = share.iowait_pct;
    out.idle_pct = share.idle_pct;
    out.history.push(share.usage_pct);
    out.system_history.push(share.system_pct);
    true
}

/// `model name` from `/proc/cpuinfo`, e.g. `AMD Ryzen 5 5600 6-Core Processor`.
fn read_cpu_model() -> String {
    read_text(PROC_CPUINFO)
        .and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("model name"))
                .and_then(|rest| rest.split_once(':'))
                .map(|(_, model)| model.trim().to_string())
        })
        .unwrap_or_default()
}

/// Mean `scaling_cur_freq` across every core that exposes one, in MHz. Zero when
/// cpufreq is unavailable (common inside containers).
fn read_freq_mhz() -> f32 {
    let Ok(entries) = fs::read_dir(CPU_SYSFS_ROOT) else {
        return 0.0;
    };

    let mut sum_khz = 0u64;
    let mut count = 0u64;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let Some(index) = name.strip_prefix("cpu") else {
            continue;
        };
        if index.is_empty() || !index.chars().all(|character| character.is_ascii_digit()) {
            continue;
        }
        let Ok(text) = fs::read_to_string(entry.path().join("cpufreq/scaling_cur_freq")) else {
            continue;
        };
        let Ok(khz) = text.trim().parse::<u64>() else {
            continue;
        };
        sum_khz = sum_khz.saturating_add(khz);
        count += 1;
    }

    if count == 0 {
        0.0
    } else {
        (sum_khz as f64 / count as f64 / 1000.0) as f32
    }
}

/// Every `tempN_input` under `/sys/class/hwmon`, tagged with its driver and
/// label. Label files are optional; a driver may expose inputs without labels.
fn read_hwmon_readings(root: &Path) -> Vec<HwmonReading> {
    let Ok(devices) = fs::read_dir(root) else {
        return Vec::new();
    };

    let mut readings = Vec::new();
    for device in devices.flatten() {
        let directory = device.path();
        let driver = fs::read_to_string(directory.join("name"))
            .map(|name| name.trim().to_string())
            .unwrap_or_default();
        if driver.is_empty() {
            continue;
        }
        let Ok(files) = fs::read_dir(&directory) else {
            continue;
        };
        for file in files.flatten() {
            let file_name = file.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            let Some(stem) = name.strip_suffix("_input") else {
                continue;
            };
            if !stem.starts_with("temp") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(file.path()) else {
                continue;
            };
            let Ok(milli_c) = raw.trim().parse::<i64>() else {
                continue;
            };
            let label = fs::read_to_string(directory.join(format!("{stem}_label")))
                .map(|label| label.trim().to_string())
                .unwrap_or_default();
            readings.push(HwmonReading {
                driver: driver.clone(),
                label,
                milli_c,
            });
        }
    }
    readings
}

fn read_text(path: &str) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// `value` as a share of `total`, clamped to `0..=100` so a counter reset can
/// never render as a negative or infinite percentage.
fn pct(value: u64, total: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    clamp_pct(value as f64 / total as f64 * 100.0) as f32
}

fn clamp_pct(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        0.0
    }
}

fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Four cores, aggregate equal to the sum of the cores, shaped like a real
    /// `/proc/stat` down to the trailing `guest`/`guest_nice` zeros.
    const STAT: &str = "\
cpu  4782 128 2314 90000 512 64 32 8 0 0
cpu0 1200 32 640 22000 256 16 8 4 0 0
cpu1 1180 32 700 22000 0 16 8 4 0 0
cpu2 1202 32 500 23000 256 16 8 0 0 0
cpu3 1200 32 474 23000 0 16 8 0 0 0
intr 1234567 0 0 0 0 0 0 0 0 0 0
ctxt 987654
btime 1700000000
processes 4321
procs_running 2
procs_blocked 0
softirq 1234 1 2 3 4 5
";

    /// 100 ms later: +10 busy and +90 idle aggregate, cores 0 and 2 fully busy.
    const STAT_LATER: &str = "\
cpu  4792 128 2324 90090 512 64 32 8 0 0
cpu0 1205 32 645 22020 256 16 8 4 0 0
cpu1 1180 32 700 22025 0 16 8 4 0 0
cpu2 1207 32 505 23020 256 16 8 0 0 0
cpu3 1200 32 474 23025 0 16 8 0 0 0
";

    fn approx(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.01,
            "expected {expected}, got {actual}"
        );
    }

    fn reading(driver: &str, label: &str, milli_c: i64) -> HwmonReading {
        HwmonReading {
            driver: driver.to_string(),
            label: label.to_string(),
            milli_c,
        }
    }

    #[test]
    fn parse_proc_stat_reads_aggregate_and_every_core() {
        let sample = parse_proc_stat(STAT).expect("fixture parses");

        assert_eq!(
            sample.total,
            CpuTicks {
                user: 4782,
                nice: 128,
                system: 2314,
                idle: 90000,
                iowait: 512,
                irq: 64,
                softirq: 32,
                steal: 8,
            }
        );
        assert_eq!(sample.cores.len(), 4);
        assert_eq!(sample.cores[2].idle, 23000);
    }

    #[test]
    fn parse_proc_stat_skips_non_cpu_lines() {
        let sample = parse_proc_stat(STAT).expect("fixture parses");
        // `intr`, `ctxt`, `btime`, `processes`, `procs_*` and `softirq` are not
        // cores: only the four `cpuN` lines survive.
        assert_eq!(sample.cores.len(), 4);
    }

    #[test]
    fn parse_proc_stat_requires_the_aggregate_line() {
        let only_cores = "cpu0 1 2 3 4 5 6 7 8\ncpu1 1 2 3 4 5 6 7 8\n";
        assert_eq!(parse_proc_stat(only_cores), None);
        assert_eq!(parse_proc_stat(""), None);
        assert_eq!(parse_proc_stat("cpu  1 2 x 4\n"), None);
    }

    #[test]
    fn parse_proc_stat_accepts_old_short_lines() {
        // Pre-2.6.11 kernels stop after `idle`.
        let sample = parse_proc_stat("cpu  10 0 20 70\ncpu0 5 0 10 35\n").expect("parse");
        assert_eq!(sample.total.iowait, 0);
        assert_eq!(sample.total.steal, 0);
        assert_eq!(sample.cores.len(), 1);
    }

    #[test]
    fn parse_proc_stat_rejects_a_line_shorter_than_four_counters() {
        assert_eq!(parse_proc_stat("cpu  1 2 3\n"), None);
        assert_eq!(parse_proc_stat("cpu\n"), None);
    }

    #[test]
    fn share_between_splits_the_interval_into_exclusive_bands() {
        let previous = parse_proc_stat(STAT).expect("fixture parses");
        let current = parse_proc_stat(STAT_LATER).expect("fixture parses");

        let share = CpuShare::between(&previous.total, &current.total);
        // +10 user/nice, +10 system, +90 idle = 110 ticks.
        approx(share.usage_pct, 100.0 * 20.0 / 110.0);
        approx(share.user_pct, 100.0 * 10.0 / 110.0);
        approx(share.system_pct, 100.0 * 10.0 / 110.0);
        approx(share.idle_pct, 100.0 * 90.0 / 110.0);
        approx(share.iowait_pct, 0.0);
        // user + system is the busy share, and idle completes it.
        approx(
            share.usage_pct - share.idle_pct,
            100.0 - 2.0 * 100.0 * 90.0 / 110.0,
        );
        approx(share.user_pct + share.system_pct, share.usage_pct);
        approx(share.usage_pct + share.idle_pct, 100.0);
    }

    #[test]
    fn share_between_identical_samples_is_zero_not_nan() {
        let previous = parse_proc_stat(STAT).expect("fixture parses");
        let share = CpuShare::between(&previous.total, &previous.total);
        assert_eq!(share, CpuShare::default());
        assert!(share.usage_pct.is_finite());
    }

    #[test]
    fn share_between_survives_a_counter_reset() {
        // A core that hot-unplugged and came back reports smaller counters.
        let previous = CpuTicks {
            user: 9000,
            idle: 9000,
            ..CpuTicks::default()
        };
        let current = CpuTicks {
            user: 10,
            idle: 20,
            ..CpuTicks::default()
        };
        let share = CpuShare::between(&previous, &current);
        // Both deltas saturate to zero, so the interval looks empty, not broken.
        assert_eq!(share.usage_pct, 0.0);
        assert_eq!(share.idle_pct, 0.0);
    }

    #[test]
    fn apply_stat_reports_zero_and_keeps_history_empty_on_the_baseline_pass() {
        let current = parse_proc_stat(STAT).expect("fixture parses");
        let mut out = CpuMetrics::default();

        assert!(!apply_stat(&mut out, None, &current));

        assert_eq!(out.usage_pct, 0.0);
        assert_eq!(out.system_pct, 0.0);
        assert_eq!(out.iowait_pct, 0.0);
        assert_eq!(out.idle_pct, 0.0);
        // The bars are sized for the real core count even before the first delta.
        assert_eq!(out.per_core_pct, vec![0.0; 4]);
        assert!(out.history.is_empty());
        assert!(out.system_history.is_empty());
    }

    #[test]
    fn apply_stat_emits_real_deltas_and_appends_history_from_the_second_pass() {
        let previous = parse_proc_stat(STAT).expect("fixture parses");
        let current = parse_proc_stat(STAT_LATER).expect("fixture parses");
        let mut out = CpuMetrics::default();

        assert!(apply_stat(&mut out, Some(&previous), &current));

        approx(out.usage_pct, 100.0 * 20.0 / 110.0);
        approx(out.user_pct, 100.0 * 10.0 / 110.0);
        approx(out.system_pct, 100.0 * 10.0 / 110.0);
        approx(out.idle_pct, 100.0 * 90.0 / 110.0);
        assert_eq!(out.history.latest(), Some(&out.usage_pct));
        assert_eq!(out.system_history.latest(), Some(&out.system_pct));
        assert_eq!(out.history.len(), 1);
    }

    #[test]
    fn apply_stat_reports_per_core_deltas() {
        let previous = parse_proc_stat(STAT).expect("fixture parses");
        let current = parse_proc_stat(STAT_LATER).expect("fixture parses");
        let mut out = CpuMetrics::default();
        assert!(apply_stat(&mut out, Some(&previous), &current));

        assert_eq!(out.per_core_pct.len(), 4);
        approx(out.per_core_pct[0], 100.0 * 10.0 / 30.0);
        approx(out.per_core_pct[1], 0.0);
        approx(out.per_core_pct[2], 100.0 * 10.0 / 30.0);
        approx(out.per_core_pct[3], 0.0);
        assert!(
            out.per_core_pct
                .iter()
                .all(|value| (0.0..=100.0).contains(value))
        );
    }

    #[test]
    fn apply_stat_falls_back_to_since_boot_for_a_new_core() {
        // Only core 0 is known from before, with exactly the counters it still
        // has (no interval). Cores 1..3 are new and report their since-boot
        // average instead of a fake zero.
        let previous = parse_proc_stat(
            "cpu 4782 128 2314 90000 512 64 32 8 0 0\n\
             cpu0 1205 32 645 22020 256 16 8 4 0 0\n",
        )
        .expect("fixture parses");
        let current = parse_proc_stat(STAT_LATER).expect("fixture parses");
        let mut out = CpuMetrics::default();
        assert!(apply_stat(&mut out, Some(&previous), &current));

        assert_eq!(out.per_core_pct.len(), 4);
        approx(out.per_core_pct[0], 0.0);
        // cpu1 since boot: user 1180 + nice 32 + system 700 + irq 16 +
        // softirq 8 + steal 4 busy over 22025 idle.
        approx(
            out.per_core_pct[1],
            100.0 * (1180.0 + 32.0 + 700.0 + 16.0 + 8.0 + 4.0)
                / (1180.0 + 32.0 + 700.0 + 16.0 + 8.0 + 4.0 + 22025.0),
        );
    }

    #[test]
    fn parse_loadavg_reads_the_three_averages() {
        assert_eq!(
            parse_loadavg("4.54 6.29 5.78 5/4138 3796437\n"),
            Some([4.54, 6.29, 5.78])
        );
        assert_eq!(
            parse_loadavg("0.00 0.01 0.05 1/1 1"),
            Some([0.0, 0.01, 0.05])
        );
        assert_eq!(parse_loadavg("1.0 2.0"), None);
        assert_eq!(parse_loadavg("nope 2.0 3.0"), None);
        assert_eq!(parse_loadavg(""), None);
    }

    #[test]
    fn parse_uptime_truncates_the_fraction() {
        assert_eq!(parse_uptime("141541.83 1460118.46\n"), Some(141_541));
        assert_eq!(parse_uptime("0.00 0.00"), Some(0));
        assert_eq!(parse_uptime("1e3 9"), Some(1000));
        assert_eq!(parse_uptime("nan 9"), None);
        assert_eq!(parse_uptime("-4 9"), None);
        assert_eq!(parse_uptime(""), None);
    }

    #[test]
    fn pick_cpu_temp_prefers_the_package_sensor_of_the_amd_driver() {
        let readings = vec![
            reading("nvme", "Composite", 38_000),
            reading("k10temp", "Tccd1", 64_250),
            reading("k10temp", "Tctl", 65_000),
            reading("coretemp", "Package id 0", 71_000),
        ];
        assert_eq!(pick_cpu_temp(&readings), Some(65.0));
    }

    #[test]
    fn pick_cpu_temp_uses_coretemp_package_when_that_is_all_there_is() {
        let readings = vec![
            reading("coretemp", "Core 0", 60_000),
            reading("coretemp", "Package id 0", 62_500),
        ];
        assert_eq!(pick_cpu_temp(&readings), Some(62.5));
    }

    #[test]
    fn pick_cpu_temp_falls_back_to_the_hottest_sensor_of_a_known_driver() {
        let readings = vec![
            reading("k10temp", "", 48_000),
            reading("k10temp", "", 51_500),
        ];
        assert_eq!(pick_cpu_temp(&readings), Some(51.5));
    }

    #[test]
    fn pick_cpu_temp_uses_amdgpu_last_and_never_an_unrelated_driver() {
        assert_eq!(
            pick_cpu_temp(&[reading("amdgpu", "edge", 44_000)]),
            Some(44.0)
        );
        assert_eq!(pick_cpu_temp(&[reading("nvme", "Composite", 38_000)]), None);
        assert_eq!(pick_cpu_temp(&[]), None);
    }

    #[test]
    fn pct_clamps_and_never_divides_by_zero() {
        assert_eq!(pct(0, 0), 0.0);
        approx(pct(1, 4), 25.0);
        assert_eq!(pct(9, 4), 100.0);
        assert_eq!(pct(0, 4), 0.0);
        assert!(pct(u64::MAX, 1).is_finite());
    }

    #[test]
    fn cpu_collector_runs_on_this_host() {
        let mut collector = CpuCollector::new();
        let mut out = CpuMetrics::default();
        let mut uptime = 0u64;

        collector.collect(&mut out, &mut uptime);

        assert!(
            !out.model.is_empty(),
            "expected a /proc/cpuinfo model name on Linux"
        );
        assert!(!out.per_core_pct.is_empty(), "expected at least one core");
        assert!(uptime > 0, "expected /proc/uptime to be readable");
        assert!(out.load_avg.iter().all(|value| value.is_finite()));
        assert!(out.freq_mhz.is_finite() && out.freq_mhz >= 0.0);
        if let Some(temp) = out.temp_c {
            assert!((0.0..=150.0).contains(&temp), "implausible temp {temp}");
        }
        assert!(out.history.is_empty(), "baseline pass must not push");

        std::thread::sleep(Duration::from_millis(120));
        collector.collect(&mut out, &mut uptime);

        assert!(out.usage_pct.is_finite());
        assert!((0.0..=100.0).contains(&out.usage_pct));
        assert!((0.0..=100.0).contains(&out.iowait_pct));
        assert_eq!(out.history.len(), 1, "delta pass appends one sample");
        assert_eq!(out.history.latest(), Some(&out.usage_pct));
        assert_eq!(out.system_history.latest(), Some(&out.system_pct));
        assert!(
            out.per_core_pct
                .iter()
                .all(|value| value.is_finite() && (0.0..=100.0).contains(value))
        );
    }
}
