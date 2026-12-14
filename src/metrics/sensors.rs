//! Sensor readings unified from hwmon and the GPU backend.
//!
//! Every reading gets an id built from the hwmon's own name plus the canonical
//! device basename, never the `hwmonN` enumeration index: that index is assigned
//! in probe order and can change between boots, which would attach yesterday's
//! history to a different sensor. GPU telemetry from NVML is merged in under
//! `nvml:` ids so the temperature popup lists the CPU, the GPU, the NVMe drives
//! and the motherboard in one place.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::types::{GpuMetrics, RingBuffer, SensorKind, SensorReading, SensorsMetrics};

/// Samples kept per sensor. Shorter than the panel window because a sensor popup
/// is read, not watched.
const SENSOR_HISTORY_CAP: usize = 120;

const SYS_HWMON: &str = "/sys/class/hwmon";
/// Ids starting with this come from NVML, not from a hwmon attribute.
const NVML_ID_PREFIX: &str = "nvml:";

/// Collects hwmon attributes and GPU telemetry, keeping history per sensor id.
#[derive(Debug, Default)]
pub struct SensorsCollector {
    history: HashMap<String, RingBuffer<f32>>,
}

impl SensorsCollector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fills `out` for one tick, merging `gpu` when it is available.
    pub fn collect(&mut self, out: &mut SensorsMetrics, gpu: &GpuMetrics) {
        let mut findings = scan_hwmon();
        findings.extend(gpu_findings(gpu));

        // The hottest temperature is taken before flattening, so an `acpitz`
        // zone classified as `Other` still counts as a temperature.
        let max_temp_c = max_value(
            findings
                .iter()
                .filter(|finding| finding.is_temperature)
                .map(|finding| finding.reading.value),
        );

        let mut readings: Vec<SensorReading> = findings
            .into_iter()
            .map(|finding| finding.reading)
            .collect();
        self.record_history(&mut readings);
        sort_readings(&mut readings);

        out.max_temp_c = max_temp_c;
        out.cpu_temp_c = max_of_kind(&readings, SensorKind::CpuTemp);
        out.gpu_temp_c = max_of_kind(&readings, SensorKind::GpuTemp);
        out.max_fan_rpm = max_hwmon_fan(&readings);
        out.readings = readings;
    }

    /// Append this tick's value to each sensor's history, keeping the buffer a
    /// sensor already owns so the popup's line does not restart every second.
    ///
    /// Ids missing from this scan are dropped: hwmon devices are hot-pluggable
    /// (a USB dock, a detached NVMe enclosure), and a map that only ever grows
    /// would hold a buffer per sensor that ever existed.
    fn record_history(&mut self, readings: &mut [SensorReading]) {
        let alive: HashSet<&str> = readings.iter().map(|reading| reading.id.as_str()).collect();
        self.history.retain(|id, _| alive.contains(id.as_str()));

        for reading in readings.iter_mut() {
            let history = self
                .history
                .entry(reading.id.clone())
                .or_insert_with(|| RingBuffer::new(SENSOR_HISTORY_CAP));
            history.push(reading.value);
            reading.history = history.clone();
        }
    }
}

/// A reading plus whether it measures temperature, which `SensorKind` alone
/// cannot say for `Other` (an `acpitz` zone is still a temperature).
struct Finding {
    reading: SensorReading,
    is_temperature: bool,
}

/// What a hwmon attribute channel measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Measure {
    Temperature,
    Fan,
    PowerAverage,
    PowerInput,
    Voltage,
}

/// One attribute channel of a hwmon device, e.g. `temp1` or `power2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Channel {
    /// `temp`, `fan`, `power` or `in`.
    stem: &'static str,
    index: u32,
    measure: Measure,
}

impl Channel {
    /// Sysfs base name without the suffix, e.g. `temp1`.
    fn base(self) -> String {
        format!("{}{}", self.stem, self.index)
    }

    fn kind(self, hwmon_name: &str) -> SensorKind {
        match self.measure {
            Measure::Temperature => temperature_kind(hwmon_name),
            Measure::Fan => SensorKind::Fan,
            Measure::PowerAverage | Measure::PowerInput => SensorKind::Power,
            Measure::Voltage => SensorKind::Voltage,
        }
    }

    /// Scale the raw sysfs integer into the unit `kind` implies.
    fn value(self, raw: f64) -> f32 {
        let scaled = match self.measure {
            // millidegrees Celsius
            Measure::Temperature => raw / 1000.0,
            // revolutions per minute, already whole
            Measure::Fan => raw,
            // microwatts
            Measure::PowerAverage | Measure::PowerInput => raw / 1_000_000.0,
            // millivolts
            Measure::Voltage => raw / 1000.0,
        };
        finite_f32(scaled)
    }
}

fn parse_channel(file_name: &str) -> Option<Channel> {
    let (base, suffix) = file_name.rsplit_once('_')?;
    let digit_start = base.find(|character: char| character.is_ascii_digit())?;
    let (stem, index) = base.split_at(digit_start);
    let index: u32 = index.parse().ok()?;

    let (stem, measure) = match (stem, suffix) {
        ("temp", "input") => ("temp", Measure::Temperature),
        ("fan", "input") => ("fan", Measure::Fan),
        ("power", "average") => ("power", Measure::PowerAverage),
        ("power", "input") => ("power", Measure::PowerInput),
        ("in", "input") => ("in", Measure::Voltage),
        _ => return None,
    };

    Some(Channel {
        stem,
        index,
        measure,
    })
}

/// Which hardware a temperature belongs to, by the hwmon driver name.
fn temperature_kind(hwmon_name: &str) -> SensorKind {
    match hwmon_name {
        "k10temp" | "coretemp" | "zenpower" => SensorKind::CpuTemp,
        "nvme" | "drivetemp" => SensorKind::DiskTemp,
        "amdgpu" | "nouveau" => SensorKind::GpuTemp,
        _ => SensorKind::Other,
    }
}

fn scan_hwmon() -> Vec<Finding> {
    let mut findings = Vec::new();

    for dir in hwmon_dirs() {
        let Some(hwmon_name) = read_trim(&dir.join("name")) else {
            continue;
        };
        let device = stable_device(&dir);

        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
            .collect();
        names.sort();

        for name in &names {
            let Some(channel) = parse_channel(name) else {
                continue;
            };
            // `power*_input` is the instantaneous draw, `power*_average` the
            // smoothed one: prefer the average and never show both.
            if channel.measure == Measure::PowerInput
                && names.contains(&format!("power{}_average", channel.index))
            {
                continue;
            }

            let Some(raw) = read_f64(&dir.join(name)) else {
                continue;
            };
            let base = channel.base();
            let label =
                read_trim(&dir.join(format!("{base}_label"))).unwrap_or_else(|| base.clone());

            findings.push(Finding {
                is_temperature: channel.measure == Measure::Temperature,
                reading: SensorReading {
                    id: sensor_id(&hwmon_name, device.as_deref(), &base),
                    group: group_label(&hwmon_name, device.as_deref()),
                    kind: channel.kind(&hwmon_name),
                    label,
                    value: channel.value(raw),
                    history: RingBuffer::default(),
                },
            });
        }
    }

    findings
}

/// Reboot-stable id: `hwmon_name:device:attribute`, e.g. `k10temp:0000:00:18.3:Tctl`
/// or `nvme:nvme0:temp1`.
fn sensor_id(hwmon_name: &str, device: Option<&str>, attribute: &str) -> String {
    match device {
        Some(device) if !device.is_empty() => format!("{hwmon_name}:{device}:{attribute}"),
        _ => format!("{hwmon_name}:{attribute}"),
    }
}

/// Human group label for the popup row.
fn group_label(hwmon_name: &str, device: Option<&str>) -> String {
    if hwmon_name == "nvme" || hwmon_name == "drivetemp" {
        return device.unwrap_or(hwmon_name).to_string();
    }
    hwmon_name.to_string()
}

/// Canonical basename of a hwmon's device, e.g. `nvme0` or `0000:00:18.3`.
///
/// This is what keeps the id stable: `hwmon2` is an enumeration order that can
/// change between boots, the PCI address or controller name does not.
fn stable_device(dir: &Path) -> Option<String> {
    fs::canonicalize(dir.join("device"))
        .ok()?
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
}

/// NVML telemetry as readings, so one popup lists CPU and GPU together.
fn gpu_findings(gpu: &GpuMetrics) -> Vec<Finding> {
    // `available == false` means every other field is stale.
    if !gpu.available {
        return Vec::new();
    }

    let group = if gpu.name.is_empty() {
        "GPU".to_string()
    } else {
        gpu.name.clone()
    };

    let mut findings = Vec::new();
    if let Some(temp_c) = gpu.temp_c {
        findings.push(Finding {
            is_temperature: true,
            reading: gpu_reading(
                "nvml:gpu0:temp",
                &group,
                SensorKind::GpuTemp,
                "Temp",
                temp_c,
            ),
        });
    }
    if let Some(power_w) = gpu.power_w {
        findings.push(Finding {
            is_temperature: false,
            reading: gpu_reading(
                "nvml:gpu0:power",
                &group,
                SensorKind::Power,
                "Power",
                power_w,
            ),
        });
    }
    if let Some(fan_pct) = gpu.fan_pct {
        findings.push(Finding {
            is_temperature: false,
            reading: gpu_reading("nvml:gpu0:fan", &group, SensorKind::Fan, "Fan", fan_pct),
        });
    }

    findings
}

fn gpu_reading(id: &str, group: &str, kind: SensorKind, label: &str, value: f32) -> SensorReading {
    SensorReading {
        id: id.to_string(),
        group: group.to_string(),
        kind,
        label: label.to_string(),
        value: finite_f32(value as f64),
        history: RingBuffer::default(),
    }
}

/// Deterministic order: kind, then group, then label, then id as a tiebreaker so
/// two identically labelled attributes cannot swap places between ticks.
fn sort_readings(readings: &mut [SensorReading]) {
    readings.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| left.group.cmp(&right.group))
            .then_with(|| left.label.cmp(&right.label))
            .then_with(|| left.id.cmp(&right.id))
    });
}

/// Hottest reading of one kind, if any.
fn max_of_kind(readings: &[SensorReading], kind: SensorKind) -> Option<f32> {
    max_value(
        readings
            .iter()
            .filter(|reading| reading.kind == kind)
            .map(|reading| reading.value),
    )
}

/// Fastest fan on the board. NVML reports fan speed as a percentage, so only
/// hwmon RPM enters this maximum.
fn max_hwmon_fan(readings: &[SensorReading]) -> Option<f32> {
    max_value(
        readings
            .iter()
            .filter(|reading| {
                reading.kind == SensorKind::Fan && !reading.id.starts_with(NVML_ID_PREFIX)
            })
            .map(|reading| reading.value),
    )
}

fn max_value(values: impl Iterator<Item = f32>) -> Option<f32> {
    values.reduce(f32::max)
}

fn hwmon_dirs() -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(SYS_HWMON) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("hwmon"))
        })
        .collect();
    dirs.sort();
    dirs
}

fn finite_f32(value: f64) -> f32 {
    if value.is_finite() {
        value.max(0.0) as f32
    } else {
        0.0
    }
}

fn read_trim(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn read_f64(path: &Path) -> Option<f64> {
    read_trim(path)?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(id: &str, group: &str, kind: SensorKind, label: &str, value: f32) -> SensorReading {
        SensorReading {
            id: id.to_string(),
            group: group.to_string(),
            kind,
            label: label.to_string(),
            value,
            ..SensorReading::default()
        }
    }

    #[test]
    fn temperature_kind_follows_the_driver() {
        assert_eq!(temperature_kind("k10temp"), SensorKind::CpuTemp);
        assert_eq!(temperature_kind("coretemp"), SensorKind::CpuTemp);
        assert_eq!(temperature_kind("zenpower"), SensorKind::CpuTemp);
        assert_eq!(temperature_kind("nvme"), SensorKind::DiskTemp);
        assert_eq!(temperature_kind("drivetemp"), SensorKind::DiskTemp);
        assert_eq!(temperature_kind("amdgpu"), SensorKind::GpuTemp);
        assert_eq!(temperature_kind("nouveau"), SensorKind::GpuTemp);
        assert_eq!(temperature_kind("acpitz"), SensorKind::Other);
        assert_eq!(temperature_kind("it8728"), SensorKind::Other);
    }

    #[test]
    fn parses_every_supported_attribute_suffix() {
        assert_eq!(
            parse_channel("temp1_input"),
            Some(Channel {
                stem: "temp",
                index: 1,
                measure: Measure::Temperature
            })
        );
        assert_eq!(
            parse_channel("fan3_input"),
            Some(Channel {
                stem: "fan",
                index: 3,
                measure: Measure::Fan
            })
        );
        assert_eq!(
            parse_channel("power2_average"),
            Some(Channel {
                stem: "power",
                index: 2,
                measure: Measure::PowerAverage
            })
        );
        assert_eq!(
            parse_channel("power2_input"),
            Some(Channel {
                stem: "power",
                index: 2,
                measure: Measure::PowerInput
            })
        );
        assert_eq!(
            parse_channel("in0_input"),
            Some(Channel {
                stem: "in",
                index: 0,
                measure: Measure::Voltage
            })
        );

        // Labels, maxima and unsupported channels are not readings.
        for name in [
            "temp1_label",
            "temp1_crit",
            "fan1_max",
            "power1_label",
            "curr1_input",
            "energy1_input",
            "name",
            "uevent",
        ] {
            assert_eq!(parse_channel(name), None, "{name} must be ignored");
        }
        assert_eq!(parse_channel("temp_input"), None, "index is required");
    }

    #[test]
    fn scales_raw_values_into_the_unit_of_the_kind() {
        let temp = parse_channel("temp1_input").unwrap();
        assert!((temp.value(66875.0) - 66.875).abs() < 1e-3, "millidegrees");
        assert_eq!(temp.kind("k10temp"), SensorKind::CpuTemp);

        let fan = parse_channel("fan1_input").unwrap();
        assert_eq!(fan.value(1800.0), 1800.0, "RPM is not scaled");
        assert_eq!(fan.kind("k10temp"), SensorKind::Fan);

        let power = parse_channel("power1_average").unwrap();
        assert!(
            (power.value(16_390_000.0) - 16.39).abs() < 1e-3,
            "microwatts"
        );
        assert_eq!(power.kind("amdgpu"), SensorKind::Power);

        let voltage = parse_channel("in0_input").unwrap();
        assert!((voltage.value(1200.0) - 1.2).abs() < 1e-6, "millivolts");
        assert_eq!(voltage.kind("it8728"), SensorKind::Voltage);

        // A glitch can never render NaN or a negative reading.
        assert_eq!(temp.value(f64::NAN), 0.0);
        assert_eq!(temp.value(-5.0), 0.0);
    }

    #[test]
    fn ids_and_groups_are_reboot_stable() {
        assert_eq!(
            sensor_id("k10temp", Some("0000:00:18.3"), "temp1"),
            "k10temp:0000:00:18.3:temp1"
        );
        assert_eq!(
            sensor_id("nvme", Some("nvme0"), "temp1"),
            "nvme:nvme0:temp1"
        );
        assert_eq!(sensor_id("acpitz", None, "temp1"), "acpitz:temp1");
        assert_eq!(sensor_id("acpitz", Some(""), "temp1"), "acpitz:temp1");

        assert_eq!(group_label("k10temp", Some("0000:00:18.3")), "k10temp");
        assert_eq!(group_label("nvme", Some("nvme0")), "nvme0");
        assert_eq!(group_label("nvme", None), "nvme");
        assert_eq!(group_label("acpitz", None), "acpitz");
    }

    #[test]
    fn gpu_readings_merge_under_nvml_ids() {
        let gpu = GpuMetrics {
            available: true,
            name: "NVIDIA GeForce RTX 3060 Ti".to_string(),
            temp_c: Some(42.0),
            power_w: Some(16.4),
            fan_pct: Some(30.0),
            ..GpuMetrics::default()
        };

        let findings = gpu_findings(&gpu);
        let ids: Vec<&str> = findings
            .iter()
            .map(|finding| finding.reading.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec!["nvml:gpu0:temp", "nvml:gpu0:power", "nvml:gpu0:fan"]
        );
        assert_eq!(
            findings[0].reading.group, "NVIDIA GeForce RTX 3060 Ti",
            "GPU readings group under the card name"
        );
        assert_eq!(findings[0].reading.kind, SensorKind::GpuTemp);
        assert_eq!(findings[1].reading.kind, SensorKind::Power);
        assert_eq!(findings[1].reading.value, 16.4);
        assert_eq!(findings[2].reading.kind, SensorKind::Fan);
        assert!(findings[0].is_temperature);
        assert!(!findings[2].is_temperature, "a fan is not a temperature");
    }

    #[test]
    fn unavailable_gpu_contributes_nothing() {
        let gpu = GpuMetrics {
            name: "stale".to_string(),
            temp_c: Some(99.0),
            ..GpuMetrics::default()
        };
        assert!(gpu_findings(&gpu).is_empty());

        // And a nameless GPU still gets a usable group label.
        let nameless = GpuMetrics {
            available: true,
            temp_c: Some(40.0),
            ..GpuMetrics::default()
        };
        assert_eq!(gpu_findings(&nameless)[0].reading.group, "GPU");
    }

    #[test]
    fn history_is_preserved_per_sensor_id_across_ticks() {
        let mut collector = SensorsCollector::new();

        let mut first = vec![reading(
            "k10temp:pci:temp1",
            "k10temp",
            SensorKind::CpuTemp,
            "Tctl",
            40.0,
        )];
        collector.record_history(&mut first);
        assert_eq!(first[0].history.as_vec(), vec![40.0]);

        let mut second = vec![
            reading(
                "k10temp:pci:temp1",
                "k10temp",
                SensorKind::CpuTemp,
                "Tctl",
                45.0,
            ),
            // A sensor that appeared after the first tick starts its own line.
            reading(
                "nvme:nvme0:temp1",
                "nvme0",
                SensorKind::DiskTemp,
                "Composite",
                38.0,
            ),
        ];
        collector.record_history(&mut second);

        assert_eq!(second[0].history.as_vec(), vec![40.0, 45.0]);
        assert_eq!(second[1].history.as_vec(), vec![38.0]);
        assert_eq!(collector.history.len(), 2);
    }

    #[test]
    fn history_of_a_disappeared_sensor_is_pruned() {
        let mut collector = SensorsCollector::new();

        let mut first = vec![
            reading(
                "k10temp:pci:temp1",
                "k10temp",
                SensorKind::CpuTemp,
                "Tctl",
                40.0,
            ),
            reading(
                "nvme:nvme1:temp1",
                "nvme1",
                SensorKind::DiskTemp,
                "Composite",
                38.0,
            ),
        ];
        collector.record_history(&mut first);
        assert_eq!(collector.history.len(), 2);

        // An unplugged drive stops reporting: its buffer must go with it, or the
        // map grows by one entry per device that was ever seen.
        let mut second = vec![reading(
            "k10temp:pci:temp1",
            "k10temp",
            SensorKind::CpuTemp,
            "Tctl",
            41.0,
        )];
        collector.record_history(&mut second);

        assert_eq!(collector.history.len(), 1);
        assert!(!collector.history.contains_key("nvme:nvme1:temp1"));
        assert_eq!(second[0].history.as_vec(), vec![40.0, 41.0]);
    }

    #[test]
    fn history_window_is_capped_per_sensor() {
        let mut collector = SensorsCollector::new();
        for value in 0..(SENSOR_HISTORY_CAP + 20) {
            let mut readings = vec![reading(
                "nvme:nvme0:temp1",
                "nvme0",
                SensorKind::DiskTemp,
                "Composite",
                value as f32,
            )];
            collector.record_history(&mut readings);
        }

        let buffer = &collector.history["nvme:nvme0:temp1"];
        assert_eq!(buffer.len(), SENSOR_HISTORY_CAP);
        assert_eq!(buffer.latest(), Some(&((SENSOR_HISTORY_CAP + 19) as f32)));
    }

    #[test]
    fn readings_sort_by_kind_group_label() {
        let mut readings = vec![
            reading("b", "nvme0", SensorKind::DiskTemp, "Composite", 38.0),
            reading("a", "k10temp", SensorKind::CpuTemp, "Tctl", 66.0),
            reading("c", "k10temp", SensorKind::CpuTemp, "Tccd1", 68.0),
            reading("d", "nvme0", SensorKind::Power, "Power", 4.0),
        ];

        sort_readings(&mut readings);

        let order: Vec<&str> = readings.iter().map(|reading| reading.id.as_str()).collect();
        assert_eq!(
            order,
            vec!["c", "a", "b", "d"],
            "kind, then group, then label: Tccd1 sorts before Tctl"
        );
    }

    #[test]
    fn totals_pick_the_hottest_temp_and_the_fastest_hwmon_fan() {
        let mut readings = vec![
            reading(
                "k10temp:pci:Tctl",
                "k10temp",
                SensorKind::CpuTemp,
                "Tctl",
                66.0,
            ),
            reading(
                "nvme:nvme0:temp1",
                "nvme0",
                SensorKind::DiskTemp,
                "Composite",
                41.0,
            ),
            reading("it8728:fan1", "it8728", SensorKind::Fan, "fan1", 1200.0),
            reading("it8728:fan2", "it8728", SensorKind::Fan, "fan2", 900.0),
            // NVML's fan is a percentage and must not win the RPM maximum.
            reading("nvml:gpu0:fan", "RTX 3060 Ti", SensorKind::Fan, "Fan", 30.0),
            reading(
                "nvml:gpu0:temp",
                "RTX 3060 Ti",
                SensorKind::GpuTemp,
                "Temp",
                42.0,
            ),
        ];
        sort_readings(&mut readings);

        assert_eq!(max_of_kind(&readings, SensorKind::CpuTemp), Some(66.0));
        assert_eq!(max_of_kind(&readings, SensorKind::GpuTemp), Some(42.0));
        assert_eq!(max_of_kind(&readings, SensorKind::DiskTemp), Some(41.0));
        assert_eq!(max_of_kind(&readings, SensorKind::Voltage), None);
        assert_eq!(max_hwmon_fan(&readings), Some(1200.0));
    }

    /// Live smoke test: this host exposes `k10temp` (CPU), two `nvme` controllers
    /// and no fans at all, so the fan maximum must stay unknown rather than zero.
    #[test]
    fn live_hwmon_scan_reports_host_sensors() {
        let mut collector = SensorsCollector::new();
        let mut out = SensorsMetrics::default();
        let gpu = GpuMetrics {
            available: true,
            name: "NVIDIA GeForce RTX 3060 Ti".to_string(),
            temp_c: Some(42.0),
            power_w: Some(16.4),
            fan_pct: Some(30.0),
            ..GpuMetrics::default()
        };
        collector.collect(&mut out, &gpu);

        if hwmon_dirs().is_empty() {
            println!("live sensors: no hwmon on this host");
            return;
        }

        assert!(
            !out.readings.is_empty(),
            "hwmon exists but nothing was read"
        );

        let ids: Vec<&str> = out
            .readings
            .iter()
            .map(|reading| reading.id.as_str())
            .collect();
        assert!(
            !ids.iter().any(|id| id.contains("hwmon")),
            "ids must not use the hwmon index: {ids:?}"
        );
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(ids.len(), unique.len(), "duplicate sensor ids: {ids:?}");

        for reading in &out.readings {
            assert!(!reading.label.is_empty(), "{reading:?} has no label");
            assert!(reading.value.is_finite() && reading.value >= 0.0);
            if matches!(
                reading.kind,
                SensorKind::CpuTemp | SensorKind::GpuTemp | SensorKind::DiskTemp
            ) {
                assert!(
                    reading.value < 150.0,
                    "{reading:?} is not a plausible temperature"
                );
            }
        }

        assert_eq!(
            out.max_temp_c.map(|temp| temp >= 0.0),
            Some(true),
            "the hottest reading covers CPU, GPU and disks"
        );
        assert!(out.gpu_temp_c.is_some(), "NVML telemetry must be merged in");
        let expected_max_fan = out
            .readings
            .iter()
            .filter(|reading| {
                reading.kind == SensorKind::Fan && !reading.id.starts_with(NVML_ID_PREFIX)
            })
            .map(|reading| reading.value)
            .reduce(f32::max);
        assert_eq!(
            out.max_fan_rpm, expected_max_fan,
            "max_fan_rpm must come strictly from hwmon RPM readings, never GPU fan %"
        );

        println!(
            "live sensors: {} readings | cpu {:?}°C gpu {:?}°C max {:?}°C fan {:?} | {}",
            out.readings.len(),
            out.cpu_temp_c,
            out.gpu_temp_c,
            out.max_temp_c,
            out.max_fan_rpm,
            out.readings
                .iter()
                .map(|reading| format!(
                    "{}:{} {}={:.1}",
                    reading.group, reading.label, reading.kind as u8, reading.value
                ))
                .collect::<Vec<_>>()
                .join(", ")
        );

        let driver_names: Vec<String> = hwmon_dirs()
            .into_iter()
            .filter_map(|dir| read_trim(&dir.join("name")))
            .collect();
        if driver_names
            .iter()
            .any(|driver| matches!(driver.as_str(), "k10temp" | "coretemp" | "zenpower"))
        {
            assert!(
                out.readings
                    .iter()
                    .any(|reading| reading.kind == SensorKind::CpuTemp),
                "CPU hwmon driver must classify as a CPU temperature: {:?}",
                out.readings
                    .iter()
                    .map(|reading| (&reading.group, &reading.label))
                    .collect::<Vec<_>>()
            );
        }
        if driver_names.iter().any(|driver| driver == "nvme") {
            assert!(
                out.readings
                    .iter()
                    .any(|reading| reading.kind == SensorKind::DiskTemp),
                "nvme hwmon must classify as a disk temperature"
            );
        }
    }
}
