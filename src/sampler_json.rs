//! JSON snapshot mapping for `cosmic-stats-sampler` (Omarchy plugin contract v1).
//!
//! Every field is derived from an existing [`MetricsSnapshot`] and formatted
//! through [`crate::format`] so the QML front never formats a number itself.
//! Non-finite floats collapse to zero (or `null` for optional telemetry) and
//! every contract key is always present.

use serde_json::{Value, json};

use crate::config::{Config, DiskMiniMetric, ModuleKind};
use crate::format::{
    format_bytes_iec, format_freq_mhz, format_pct, format_pct_1dp, format_power_w,
    format_rate_compact, format_rate_si, format_rpm, format_temp, format_uptime, truncate_name,
};
use crate::message::PopupView;
use crate::metrics::types::{
    CpuMetrics, DiskMetrics, GpuMetrics, MemoryMetrics, MetricsSnapshot, NetworkMetrics,
    ProcessEntry, RingBuffer, SensorKind, SensorReading, SensorsMetrics,
};

fn finite_f32(value: f32) -> f64 {
    if value.is_finite() { value as f64 } else { 0.0 }
}

fn finite_f64(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

fn finite_opt_f32(value: Option<f32>) -> Option<f32> {
    value.filter(|v| v.is_finite())
}

fn opt_f32(value: Option<f32>) -> Value {
    match finite_opt_f32(value) {
        Some(v) => json!(v as f64),
        None => Value::Null,
    }
}

fn opt_temp_text(value: Option<f32>) -> String {
    finite_opt_f32(value)
        .map(format_temp)
        .unwrap_or_else(|| "--".to_string())
}

fn history_f32(buffer: &RingBuffer<f32>) -> Vec<f64> {
    buffer.iter().map(|v| finite_f32(*v)).collect()
}

fn history_f64(buffer: &RingBuffer<f64>) -> Vec<f64> {
    buffer.iter().map(|v| finite_f64(*v)).collect()
}

fn load_text(value: f32) -> String {
    let value = if value.is_finite() { value } else { 0.0 };
    format!("{value:.2}")
}

fn sensor_kind_str(kind: SensorKind) -> &'static str {
    match kind {
        SensorKind::CpuTemp => "CpuTemp",
        SensorKind::GpuTemp => "GpuTemp",
        SensorKind::DiskTemp => "DiskTemp",
        SensorKind::Fan => "Fan",
        SensorKind::Power => "Power",
        SensorKind::Voltage => "Voltage",
        SensorKind::Battery => "Battery",
        SensorKind::Other => "Other",
    }
}

/// NVML and DRM report fan speed as a percentage; hwmon reports RPM.
fn fan_is_percentage(reading: &SensorReading) -> bool {
    reading.id.starts_with("nvml:") || reading.id.starts_with("drm:")
}

fn format_sensor_value(kind: SensorKind, value: f32) -> String {
    match kind {
        SensorKind::CpuTemp | SensorKind::GpuTemp | SensorKind::DiskTemp => format_temp(value),
        SensorKind::Fan => format_rpm(value),
        SensorKind::Power => format_power_w(value),
        SensorKind::Voltage => {
            let v = if value.is_finite() { value } else { 0.0 };
            format!("{v:.2} V")
        }
        SensorKind::Battery => format_pct(value),
        SensorKind::Other => {
            let v = if value.is_finite() { value } else { 0.0 };
            format!("{v:.1}")
        }
    }
}

fn sensor_value_text(reading: &SensorReading) -> String {
    if reading.kind == SensorKind::Fan && fan_is_percentage(reading) {
        return format_pct(reading.value);
    }
    format_sensor_value(reading.kind, reading.value)
}

fn link_speed_text(speed_mbps: Option<u32>) -> String {
    match speed_mbps {
        Some(speed) if speed >= 1000 => format!("{:.1} Gb/s", speed as f64 / 1000.0),
        Some(speed) => format!("{speed} Mb/s"),
        None => "--".to_string(),
    }
}

fn link_speed_compact_text(speed_mbps: Option<u32>) -> String {
    match speed_mbps {
        Some(speed) => format!("{speed} Mb/s"),
        None => "--".to_string(),
    }
}

fn power_of_limit_text(power_w: Option<f32>, power_limit_w: Option<f32>) -> String {
    match (finite_opt_f32(power_w), finite_opt_f32(power_limit_w)) {
        (Some(w), Some(limit)) => format!("{} / {}", format_power_w(w), format_power_w(limit)),
        (Some(w), None) => format_power_w(w),
        _ => "--".to_string(),
    }
}

fn cpu_json(cpu: &CpuMetrics) -> Value {
    let load = cpu.load_avg;
    json!({
        "model": cpu.model,
        "usagePct": finite_f32(cpu.usage_pct),
        "userPct": finite_f32(cpu.user_pct),
        "systemPct": finite_f32(cpu.system_pct),
        "iowaitPct": finite_f32(cpu.iowait_pct),
        "idlePct": finite_f32(cpu.idle_pct),
        "perCorePct": cpu.per_core_pct.iter().map(|v| finite_f32(*v)).collect::<Vec<_>>(),
        "freqMhz": finite_f32(cpu.freq_mhz),
        "tempC": opt_f32(cpu.temp_c),
        "loadAvg": [finite_f32(load[0]), finite_f32(load[1]), finite_f32(load[2])],
        "history": history_f32(&cpu.history),
        "systemHistory": history_f32(&cpu.system_history),
        "text": {
            "usage": format_pct(cpu.usage_pct),
            "user": format_pct_1dp(cpu.user_pct),
            "system": format_pct_1dp(cpu.system_pct),
            "iowait": format_pct_1dp(cpu.iowait_pct),
            "idle": format_pct_1dp(cpu.idle_pct),
            "temp": opt_temp_text(cpu.temp_c),
            "freq": format_freq_mhz(cpu.freq_mhz),
            "load1": load_text(load[0]),
            "load5": load_text(load[1]),
            "load15": load_text(load[2]),
            "modelShort": truncate_name(&cpu.model, 32),
        }
    })
}

fn memory_json(mem: &MemoryMetrics) -> Value {
    let pressure_text = finite_opt_f32(mem.pressure_some_avg10)
        .map(|v| format!("{v:.1}"))
        .unwrap_or_else(|| "--".to_string());
    let zram_text = mem
        .zram_used_bytes
        .map(format_bytes_iec)
        .unwrap_or_else(|| "--".to_string());

    json!({
        "totalBytes": mem.total_bytes,
        "usedBytes": mem.used_bytes,
        "availableBytes": mem.available_bytes,
        "appBytes": mem.app_bytes,
        "cachedBytes": mem.cached_bytes,
        "swapTotalBytes": mem.swap_total_bytes,
        "swapUsedBytes": mem.swap_used_bytes,
        "zramUsedBytes": mem.zram_used_bytes,
        "pressureSomeAvg10": opt_f32(mem.pressure_some_avg10),
        "usagePct": finite_f32(mem.usage_pct),
        "swapPct": finite_f32(mem.swap_pct),
        "history": history_f32(&mem.history),
        "swapHistory": history_f32(&mem.swap_history),
        "text": {
            "usage": format_pct(mem.usage_pct),
            "used": format_bytes_iec(mem.used_bytes),
            "total": format_bytes_iec(mem.total_bytes),
            "usedOfTotal": format!(
                "{} / {}",
                format_bytes_iec(mem.used_bytes),
                format_bytes_iec(mem.total_bytes)
            ),
            "app": format_bytes_iec(mem.app_bytes),
            "cached": format_bytes_iec(mem.cached_bytes),
            "available": format_bytes_iec(mem.available_bytes),
            "swapUsed": format_bytes_iec(mem.swap_used_bytes),
            "swapTotal": format_bytes_iec(mem.swap_total_bytes),
            "swapUsedOfTotal": format!(
                "{} / {}",
                format_bytes_iec(mem.swap_used_bytes),
                format_bytes_iec(mem.swap_total_bytes)
            ),
            "swapUsage": format_pct(mem.swap_pct),
            "pressure": pressure_text,
            "zram": zram_text,
        }
    })
}

fn gpu_json(gpu: &GpuMetrics, show_processes: bool) -> Value {
    let processes: Vec<Value> = if show_processes {
        gpu.processes
            .iter()
            .map(|proc_entry| {
                json!({
                    "pid": proc_entry.pid,
                    "name": proc_entry.name,
                    "vramBytes": proc_entry.vram_bytes,
                    "text": { "vram": format_bytes_iec(proc_entry.vram_bytes) }
                })
            })
            .collect()
    } else {
        Vec::new()
    };

    json!({
        "available": gpu.available,
        "name": gpu.name,
        "backend": gpu.backend,
        "usagePct": finite_f32(gpu.usage_pct),
        "memUsedBytes": gpu.mem_used_bytes,
        "memTotalBytes": gpu.mem_total_bytes,
        "memUsagePct": finite_f32(gpu.mem_usage_pct),
        "tempC": opt_f32(gpu.temp_c),
        "powerW": opt_f32(gpu.power_w),
        "powerLimitW": opt_f32(gpu.power_limit_w),
        "freqMhz": finite_f32(gpu.freq_mhz),
        "memFreqMhz": opt_f32(gpu.mem_freq_mhz),
        "fanPct": opt_f32(gpu.fan_pct),
        "history": history_f32(&gpu.history),
        "memHistory": history_f32(&gpu.mem_history),
        "processes": processes,
        "text": {
            "usage": format_pct(gpu.usage_pct),
            "usage1dp": format_pct_1dp(gpu.usage_pct),
            "nameShort": truncate_name(&gpu.name, 22),
            "memUsed": format_bytes_iec(gpu.mem_used_bytes),
            "memTotal": format_bytes_iec(gpu.mem_total_bytes),
            "memUsedOfTotal": format!(
                "{} / {}",
                format_bytes_iec(gpu.mem_used_bytes),
                format_bytes_iec(gpu.mem_total_bytes)
            ),
            "memUsage": format_pct_1dp(gpu.mem_usage_pct),
            "memUsageParen": format!(
                "{} ({})",
                format_bytes_iec(gpu.mem_used_bytes),
                format_pct_1dp(gpu.mem_usage_pct)
            ),
            "temp": opt_temp_text(gpu.temp_c),
            "power": finite_opt_f32(gpu.power_w)
                .map(format_power_w)
                .unwrap_or_else(|| "--".to_string()),
            "powerOfLimit": power_of_limit_text(gpu.power_w, gpu.power_limit_w),
            "fan": finite_opt_f32(gpu.fan_pct)
                .map(format_pct)
                .unwrap_or_else(|| "--".to_string()),
            "freq": format_freq_mhz(gpu.freq_mhz),
            "memFreq": finite_opt_f32(gpu.mem_freq_mhz)
                .map(format_freq_mhz)
                .unwrap_or_default(),
        }
    })
}

fn disk_json(disk: &DiskMetrics, show_io_processes: bool) -> Value {
    let mounts: Vec<Value> = disk
        .mounts
        .iter()
        .map(|mount| {
            json!({
                "device": mount.device,
                "mountPoint": mount.mount_point,
                "fsType": mount.fs_type,
                "totalBytes": mount.total_bytes,
                "usedBytes": mount.used_bytes,
                "availableBytes": mount.available_bytes,
                "usagePct": finite_f32(mount.usage_pct),
                "text": {
                    "usage": format_pct(mount.usage_pct),
                    "used": format_bytes_iec(mount.used_bytes),
                    "total": format_bytes_iec(mount.total_bytes),
                    "available": format_bytes_iec(mount.available_bytes),
                    "usedOfTotal": format!(
                        "{} / {}",
                        format_bytes_iec(mount.used_bytes),
                        format_bytes_iec(mount.total_bytes)
                    ),
                }
            })
        })
        .collect();

    let devices: Vec<Value> = disk
        .devices
        .iter()
        .map(|device| {
            json!({
                "name": device.name,
                "model": device.model,
                "totalBytes": device.total_bytes,
                "tempC": opt_f32(device.temp_c),
                "readBps": finite_f64(device.read_bps),
                "writeBps": finite_f64(device.write_bps),
                "totalReadBytes": device.total_read_bytes,
                "totalWriteBytes": device.total_write_bytes,
                "readHistory": history_f64(&device.read_history),
                "writeHistory": history_f64(&device.write_history),
                "text": {
                    "read": format_rate_si(device.read_bps),
                    "write": format_rate_si(device.write_bps),
                    "temp": opt_temp_text(device.temp_c),
                    "total": format_bytes_iec(device.total_bytes),
                }
            })
        })
        .collect();

    let io_processes: Vec<Value> = if show_io_processes {
        disk.io_processes
            .iter()
            .map(|proc_entry| {
                json!({
                    "pid": proc_entry.pid,
                    "name": proc_entry.name,
                    "readBps": finite_f64(proc_entry.read_bps),
                    "writeBps": finite_f64(proc_entry.write_bps),
                    "text": {
                        "read": format_rate_si(proc_entry.read_bps),
                        "write": format_rate_si(proc_entry.write_bps),
                    }
                })
            })
            .collect()
    } else {
        Vec::new()
    };

    json!({
        "mounts": mounts,
        "devices": devices,
        "usagePct": finite_f32(disk.usage_pct),
        "readBps": finite_f64(disk.read_bps),
        "writeBps": finite_f64(disk.write_bps),
        "totalReadBytes": disk.total_read_bytes,
        "totalWriteBytes": disk.total_write_bytes,
        "usageHistory": history_f32(&disk.usage_history),
        "readHistory": history_f64(&disk.read_history),
        "writeHistory": history_f64(&disk.write_history),
        "ioProcesses": io_processes,
        "ioProcessesRestricted": disk.io_processes_restricted,
        "text": {
            "usage": format_pct(disk.usage_pct),
            "read": format_rate_si(disk.read_bps),
            "write": format_rate_si(disk.write_bps),
            "totalRead": format_bytes_iec(disk.total_read_bytes),
            "totalWrite": format_bytes_iec(disk.total_write_bytes),
        }
    })
}

fn network_json(network: &NetworkMetrics) -> Value {
    let interfaces: Vec<Value> = network
        .interfaces
        .iter()
        .map(|iface| {
            json!({
                "name": iface.name,
                "isPhysical": iface.is_physical,
                "isUp": iface.is_up,
                "rxBps": finite_f64(iface.rx_bps),
                "txBps": finite_f64(iface.tx_bps),
                "mac": iface.mac,
                "speedMbps": iface.speed_mbps,
                "ipv4": iface.ipv4,
                "ipv6": iface.ipv6,
                "text": {
                    "rx": format_rate_si(iface.rx_bps),
                    "tx": format_rate_si(iface.tx_bps),
                    "speed": link_speed_text(iface.speed_mbps),
                    "speedCompact": link_speed_compact_text(iface.speed_mbps),
                }
            })
        })
        .collect();

    json!({
        "selected": network.selected,
        "interfaces": interfaces,
        "rxBps": finite_f64(network.rx_bps),
        "txBps": finite_f64(network.tx_bps),
        "peakRxBps": finite_f64(network.peak_rx_bps),
        "peakTxBps": finite_f64(network.peak_tx_bps),
        "sessionRxBytes": network.session_rx_bytes,
        "sessionTxBytes": network.session_tx_bytes,
        "rxHistory": history_f64(&network.rx_history),
        "txHistory": history_f64(&network.tx_history),
        "text": {
            "rx": format_rate_si(network.rx_bps),
            "tx": format_rate_si(network.tx_bps),
            "peakRx": format!("Peak {}", format_rate_si(network.peak_rx_bps)),
            "peakTx": format!("Peak {}", format_rate_si(network.peak_tx_bps)),
            "sessionRx": format_bytes_iec(network.session_rx_bytes),
            "sessionTx": format_bytes_iec(network.session_tx_bytes),
        }
    })
}

fn sensors_json(sensors: &SensorsMetrics) -> Value {
    let readings: Vec<Value> = sensors
        .readings
        .iter()
        .map(|reading| {
            let label = if reading.group.is_empty() {
                reading.label.clone()
            } else {
                format!("{}: {}", reading.group, reading.label)
            };
            json!({
                "id": reading.id,
                "group": reading.group,
                "kind": sensor_kind_str(reading.kind),
                "label": reading.label,
                "value": finite_f32(reading.value),
                "history": history_f32(&reading.history),
                "text": {
                    "value": sensor_value_text(reading),
                    "title": truncate_name(&label, 24),
                }
            })
        })
        .collect();

    json!({
        "maxTempC": opt_f32(sensors.max_temp_c),
        "cpuTempC": opt_f32(sensors.cpu_temp_c),
        "gpuTempC": opt_f32(sensors.gpu_temp_c),
        "maxFanRpm": opt_f32(sensors.max_fan_rpm),
        "readings": readings,
        "text": {
            "maxTemp": opt_temp_text(sensors.max_temp_c),
            "cpuTemp": opt_temp_text(sensors.cpu_temp_c),
            "gpuTemp": opt_temp_text(sensors.gpu_temp_c),
            "maxFan": finite_opt_f32(sensors.max_fan_rpm)
                .map(format_rpm)
                .unwrap_or_else(|| "--".to_string()),
        }
    })
}

fn processes_json(processes: &[ProcessEntry], include: bool) -> Vec<Value> {
    if !include {
        return Vec::new();
    }
    processes
        .iter()
        .map(|proc_entry| {
            json!({
                "pid": proc_entry.pid,
                "name": proc_entry.name,
                "cpuPct": finite_f32(proc_entry.cpu_pct),
                "memBytes": proc_entry.mem_bytes,
                "memPct": finite_f32(proc_entry.mem_pct),
                "text": {
                    "cpu": format_pct_1dp(proc_entry.cpu_pct),
                    "mem": format_bytes_iec(proc_entry.mem_bytes),
                    "name": truncate_name(&proc_entry.name, 26),
                }
            })
        })
        .collect()
}

fn bar_json(snapshot: &MetricsSnapshot, config: &Config) -> Value {
    let disk_total_rate =
        finite_f64(finite_f64(snapshot.disk.read_bps) + finite_f64(snapshot.disk.write_bps));
    let disk_usage_pct = finite_f32(snapshot.disk.usage_pct);
    let disk_value = match config.settings_for(ModuleKind::Disk).disk_mini_metric {
        DiskMiniMetric::UsagePercent => format_pct(snapshot.disk.usage_pct),
        DiskMiniMetric::Throughput => format_rate_compact(disk_total_rate),
    };

    let net_total_rate =
        finite_f64(finite_f64(snapshot.network.rx_bps) + finite_f64(snapshot.network.tx_bps));
    let net_percent = if net_total_rate >= 100_000_000.0 {
        90.0
    } else if net_total_rate >= 10_000_000.0 {
        65.0
    } else {
        25.0
    };

    let gpu_available = snapshot.gpu.available;
    let sensors_max_temp = finite_opt_f32(snapshot.sensors.max_temp_c);

    json!({
        "cpu": {
            "value": format_pct(snapshot.cpu.usage_pct),
            "percent": finite_f32(snapshot.cpu.usage_pct),
        },
        "ram": {
            "value": format_pct(snapshot.memory.usage_pct),
            "percent": finite_f32(snapshot.memory.usage_pct),
        },
        "gpu": {
            "value": if gpu_available {
                format_pct(snapshot.gpu.usage_pct)
            } else {
                "N/A".to_string()
            },
            "percent": if gpu_available {
                finite_f32(snapshot.gpu.usage_pct)
            } else {
                0.0
            },
            "available": gpu_available,
        },
        "disk": {
            "value": disk_value,
            "usage": format_pct(snapshot.disk.usage_pct),
            "throughput": format_rate_compact(disk_total_rate),
            "percent": disk_usage_pct,
            "throughputPercent": disk_usage_pct,
            "throughputMuted": disk_total_rate < 1024.0,
        },
        "network": {
            "value": format_rate_compact(net_total_rate),
            "rx": format_rate_compact(snapshot.network.rx_bps),
            "tx": format_rate_compact(snapshot.network.tx_bps),
            "percent": net_percent,
            "muted": net_total_rate < 1024.0,
        },
        "sensors": {
            "value": sensors_max_temp
                .map(format_temp)
                .unwrap_or_else(|| "--".to_string()),
            "percent": finite_f32(snapshot.sensors.max_temp_c.unwrap_or(0.0)),
            "available": sensors_max_temp.is_some(),
        }
    })
}

/// Maps one collector snapshot to the contract JSON document.
///
/// `active_view` gates the lazy popup tables: `processes` is only included for
/// the CPU/RAM popup, `gpu.processes` only for the GPU popup, and
/// `disk.ioProcesses` only for the disk popup.
pub fn snapshot_json(
    snapshot: &MetricsSnapshot,
    config: &Config,
    active_view: Option<PopupView>,
    seq: u64,
    ts_millis: u64,
) -> Value {
    let show_processes = matches!(
        active_view,
        Some(PopupView::Module(ModuleKind::Cpu | ModuleKind::Ram))
    );
    let show_gpu_processes = active_view == Some(PopupView::Module(ModuleKind::Gpu));
    let show_disk_io = active_view == Some(PopupView::Module(ModuleKind::Disk));

    json!({
        "seq": seq,
        "ts": ts_millis,
        "uptimeSecs": snapshot.uptime_secs,
        "text": { "uptime": format_uptime(snapshot.uptime_secs) },
        "cpu": cpu_json(&snapshot.cpu),
        "memory": memory_json(&snapshot.memory),
        "gpu": gpu_json(&snapshot.gpu, show_gpu_processes),
        "disk": disk_json(&snapshot.disk, show_disk_io),
        "network": network_json(&snapshot.network),
        "sensors": sensors_json(&snapshot.sensors),
        "processes": processes_json(&snapshot.processes, show_processes),
        "bar": bar_json(snapshot, config),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::types::{
        DiskMount, DiskProcessEntry, GpuProcessEntry, NetworkInterface, PhysicalDisk,
    };

    fn populated_snapshot() -> MetricsSnapshot {
        let mut snapshot = MetricsSnapshot {
            uptime_secs: 123_456,
            ..MetricsSnapshot::default()
        };

        snapshot.cpu.model = "AMD Ryzen 7 5800X 8-Core Processor".into();
        snapshot.cpu.usage_pct = 14.2;
        snapshot.cpu.user_pct = 9.1;
        snapshot.cpu.system_pct = 3.0;
        snapshot.cpu.iowait_pct = 0.4;
        snapshot.cpu.idle_pct = 81.6;
        snapshot.cpu.per_core_pct = vec![12.3, 4.0];
        snapshot.cpu.freq_mhz = 3850.0;
        snapshot.cpu.temp_c = Some(48.0);
        snapshot.cpu.load_avg = [1.2, 0.9, 0.8];
        snapshot.cpu.history.push(12.0);
        snapshot.cpu.history.push(14.2);
        snapshot.cpu.system_history.push(2.0);
        snapshot.cpu.system_history.push(3.0);

        snapshot.memory.total_bytes = 16 * 1024 * 1024 * 1024;
        snapshot.memory.used_bytes = 6 * 1024 * 1024 * 1024 + 700 * 1024 * 1024;
        snapshot.memory.available_bytes = 8 * 1024 * 1024 * 1024;
        snapshot.memory.app_bytes = 5 * 1024 * 1024 * 1024;
        snapshot.memory.cached_bytes = 1024 * 1024 * 1024 + 100 * 1024 * 1024;
        snapshot.memory.swap_total_bytes = 8 * 1024 * 1024 * 1024;
        snapshot.memory.swap_used_bytes = 0;
        snapshot.memory.zram_used_bytes = None;
        snapshot.memory.pressure_some_avg10 = None;
        snapshot.memory.usage_pct = 42.0;
        snapshot.memory.swap_pct = 0.0;
        snapshot.memory.history.push(42.0);
        snapshot.memory.swap_history.push(0.0);

        snapshot.gpu.available = true;
        snapshot.gpu.name = "NVIDIA GeForce RTX 3060 Ti".into();
        snapshot.gpu.backend = "NVML".into();
        snapshot.gpu.usage_pct = 3.0;
        snapshot.gpu.mem_used_bytes = 512 * 1024 * 1024;
        snapshot.gpu.mem_total_bytes = 8 * 1024 * 1024 * 1024;
        snapshot.gpu.mem_usage_pct = 4.0;
        snapshot.gpu.temp_c = Some(41.0);
        snapshot.gpu.power_w = Some(25.0);
        snapshot.gpu.power_limit_w = Some(200.0);
        snapshot.gpu.freq_mhz = 0.0;
        snapshot.gpu.mem_freq_mhz = None;
        snapshot.gpu.fan_pct = Some(30.0);
        snapshot.gpu.history.push(1.0);
        snapshot.gpu.history.push(3.0);
        snapshot.gpu.mem_history.push(3.0);
        snapshot.gpu.mem_history.push(4.0);
        snapshot.gpu.processes.push(GpuProcessEntry {
            pid: 123,
            name: "firefox".into(),
            vram_bytes: 512 * 1024 * 1024,
        });

        snapshot.disk.mounts.push(DiskMount {
            device: "nvme0n1p2".into(),
            mount_point: "/".into(),
            fs_type: "ext4".into(),
            total_bytes: 1024 * 1024 * 1024 * 1024,
            used_bytes: 680 * 1024 * 1024 * 1024,
            available_bytes: 320 * 1024 * 1024 * 1024,
            usage_pct: 68.0,
        });
        snapshot.disk.devices.push(PhysicalDisk {
            name: "nvme0n1".into(),
            model: "Samsung SSD 980 PRO".into(),
            total_bytes: 1024 * 1024 * 1024 * 1024,
            temp_c: Some(39.0),
            read_bps: 0.0,
            write_bps: 0.0,
            read_history: RingBuffer::default(),
            write_history: RingBuffer::default(),
            ..PhysicalDisk::default()
        });
        snapshot.disk.usage_pct = 68.0;
        snapshot.disk.io_processes.push(DiskProcessEntry {
            pid: 1,
            name: "x".into(),
            read_bps: 0.0,
            write_bps: 0.0,
        });

        snapshot.network.selected = Some("eth0".into());
        snapshot.network.interfaces.push(NetworkInterface {
            name: "eth0".into(),
            is_physical: true,
            is_up: true,
            rx_bps: 0.0,
            tx_bps: 0.0,
            mac: Some("aa:bb:cc:dd:ee:ff".into()),
            speed_mbps: Some(1000),
            ipv4: Some("192.168.1.10".into()),
            ipv6: None,
            ..NetworkInterface::default()
        });

        snapshot.sensors.max_temp_c = Some(48.0);
        snapshot.sensors.cpu_temp_c = Some(48.0);
        snapshot.sensors.gpu_temp_c = Some(41.0);
        snapshot.sensors.max_fan_rpm = Some(900.0);
        let mut history = RingBuffer::new(120);
        history.push(47.0);
        history.push(48.0);
        snapshot.sensors.readings.push(SensorReading {
            id: "k10temp:Tctl".into(),
            group: "k10temp".into(),
            kind: SensorKind::CpuTemp,
            label: "Tctl".into(),
            value: 48.0,
            history,
        });

        snapshot.processes.push(ProcessEntry {
            pid: 1234,
            name: "firefox".into(),
            cpu_pct: 12.0,
            mem_bytes: 512 * 1024 * 1024,
            mem_pct: 3.0,
        });

        snapshot
    }

    fn string(value: &Value, pointer: &str) -> String {
        value
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("missing string at {pointer}"))
            .to_string()
    }

    #[test]
    fn contract_keys_are_present_with_camel_case_names() {
        let snapshot = populated_snapshot();
        let config = Config::default();
        let json = snapshot_json(
            &snapshot,
            &config,
            Some(PopupView::Module(ModuleKind::Cpu)),
            12,
            1_765_770_000_123,
        );

        assert_eq!(json["seq"], 12);
        assert_eq!(json["ts"], 1_765_770_000_123u64);
        assert_eq!(json["uptimeSecs"], 123_456);
        assert_eq!(string(&json, "/text/uptime"), "1d 10h 17m");

        // CPU.
        assert_eq!(
            string(&json, "/cpu/model"),
            "AMD Ryzen 7 5800X 8-Core Processor"
        );
        assert_eq!(json["cpu"]["usagePct"], 14.199999809265137_f64);
        assert_eq!(json["cpu"]["tempC"], 48.0);
        assert_eq!(json["cpu"]["perCorePct"].as_array().unwrap().len(), 2);
        let load1 = json["cpu"]["loadAvg"][0].as_f64().unwrap();
        assert!((load1 - 1.2).abs() < 1e-5, "unexpected load1 {load1}");
        assert_eq!(string(&json, "/cpu/text/usage"), "14%");
        assert_eq!(string(&json, "/cpu/text/user"), "9.1%");
        assert_eq!(string(&json, "/cpu/text/system"), "3.0%");
        assert_eq!(string(&json, "/cpu/text/iowait"), "0.4%");
        assert_eq!(string(&json, "/cpu/text/idle"), "81.6%");
        assert_eq!(string(&json, "/cpu/text/temp"), "48°C");
        assert_eq!(string(&json, "/cpu/text/freq"), "3.85 GHz");
        assert_eq!(string(&json, "/cpu/text/load1"), "1.20");
        assert_eq!(string(&json, "/cpu/text/load5"), "0.90");
        assert_eq!(string(&json, "/cpu/text/load15"), "0.80");
        assert_eq!(
            string(&json, "/cpu/text/modelShort"),
            "AMD Ryzen 7 5800X 8-Core Proces…"
        );

        // Memory.
        assert_eq!(json["memory"]["zramUsedBytes"], Value::Null);
        assert_eq!(json["memory"]["pressureSomeAvg10"], Value::Null);
        assert_eq!(string(&json, "/memory/text/usage"), "42%");
        assert_eq!(string(&json, "/memory/text/total"), "16 GiB");
        assert_eq!(
            string(&json, "/memory/text/usedOfTotal"),
            "6.7 GiB / 16 GiB"
        );
        assert_eq!(string(&json, "/memory/text/pressure"), "--");
        assert_eq!(string(&json, "/memory/text/zram"), "--");
        assert_eq!(string(&json, "/memory/text/swapUsedOfTotal"), "0 B / 8 GiB");

        // GPU.
        assert_eq!(json["gpu"]["available"], true);
        assert_eq!(string(&json, "/gpu/text/usage"), "3%");
        assert_eq!(string(&json, "/gpu/text/usage1dp"), "3.0%");
        assert_eq!(string(&json, "/gpu/text/memUsedOfTotal"), "512 MiB / 8 GiB");
        assert_eq!(string(&json, "/gpu/text/memUsage"), "4.0%");
        assert_eq!(string(&json, "/gpu/text/memUsageParen"), "512 MiB (4.0%)");
        assert_eq!(string(&json, "/gpu/text/temp"), "41°C");
        assert_eq!(string(&json, "/gpu/text/power"), "25.0 W");
        assert_eq!(string(&json, "/gpu/text/powerOfLimit"), "25.0 W / 200.0 W");
        assert_eq!(string(&json, "/gpu/text/fan"), "30%");
        assert_eq!(string(&json, "/gpu/text/freq"), "0 MHz");
        assert_eq!(string(&json, "/gpu/text/memFreq"), "");
        assert_eq!(json["gpu"]["memFreqMhz"], Value::Null);

        // Disk.
        assert_eq!(
            string(&json, "/disk/mounts/0/text/usedOfTotal"),
            "680 GiB / 1 TiB"
        );
        assert_eq!(string(&json, "/disk/devices/0/text/total"), "1 TiB");
        assert_eq!(string(&json, "/disk/text/read"), "0 KB/s");
        assert_eq!(string(&json, "/disk/text/totalRead"), "0 B");

        // Network.
        assert_eq!(json["network"]["selected"], "eth0");
        assert_eq!(json["network"]["interfaces"][0]["ipv6"], Value::Null);
        assert_eq!(
            string(&json, "/network/interfaces/0/text/speed"),
            "1.0 Gb/s"
        );
        assert_eq!(
            string(&json, "/network/interfaces/0/text/speedCompact"),
            "1000 Mb/s"
        );
        assert_eq!(string(&json, "/network/text/peakRx"), "Peak 0 KB/s");

        // Sensors.
        assert_eq!(string(&json, "/sensors/readings/0/kind"), "CpuTemp");
        assert_eq!(string(&json, "/sensors/readings/0/text/value"), "48°C");
        assert_eq!(
            string(&json, "/sensors/readings/0/text/title"),
            "k10temp: Tctl"
        );
        assert_eq!(string(&json, "/sensors/text/maxFan"), "900 RPM");

        // Processes (active view CPU).
        assert_eq!(json["processes"].as_array().unwrap().len(), 1);
        assert_eq!(string(&json, "/processes/0/text/cpu"), "12.0%");
        assert_eq!(string(&json, "/processes/0/text/mem"), "512 MiB");
        assert_eq!(string(&json, "/processes/0/text/name"), "firefox");

        // Bar.
        assert_eq!(string(&json, "/bar/cpu/value"), "14%");
        assert_eq!(string(&json, "/bar/ram/value"), "42%");
        assert_eq!(string(&json, "/bar/gpu/value"), "3%");
        assert_eq!(json["bar"]["gpu"]["available"], true);
        assert_eq!(string(&json, "/bar/disk/value"), "68%");
        assert_eq!(string(&json, "/bar/disk/usage"), "68%");
        assert_eq!(string(&json, "/bar/disk/throughput"), "0K");
        assert_eq!(json["bar"]["disk"]["throughputMuted"], true);
        assert_eq!(string(&json, "/bar/network/value"), "0K");
        assert_eq!(json["bar"]["network"]["percent"], 25.0);
        assert_eq!(json["bar"]["network"]["muted"], true);
        assert_eq!(string(&json, "/bar/sensors/value"), "48°C");
        assert_eq!(json["bar"]["sensors"]["percent"], 48.0);
        assert_eq!(json["bar"]["sensors"]["available"], true);
    }

    #[test]
    fn popup_gating_hides_lazy_process_tables() {
        let snapshot = populated_snapshot();
        let config = Config::default();

        let gpu_view = snapshot_json(
            &snapshot,
            &config,
            Some(PopupView::Module(ModuleKind::Gpu)),
            1,
            0,
        );
        assert!(gpu_view["processes"].as_array().unwrap().is_empty());
        assert_eq!(gpu_view["gpu"]["processes"].as_array().unwrap().len(), 1);
        assert_eq!(string(&gpu_view, "/gpu/processes/0/text/vram"), "512 MiB");
        assert!(
            gpu_view["disk"]["ioProcesses"]
                .as_array()
                .unwrap()
                .is_empty()
        );

        let disk_view = snapshot_json(
            &snapshot,
            &config,
            Some(PopupView::Module(ModuleKind::Disk)),
            1,
            0,
        );
        assert!(disk_view["processes"].as_array().unwrap().is_empty());
        assert!(disk_view["gpu"]["processes"].as_array().unwrap().is_empty());
        assert_eq!(
            disk_view["disk"]["ioProcesses"].as_array().unwrap().len(),
            1
        );

        let closed = snapshot_json(&snapshot, &config, None, 1, 0);
        assert!(closed["processes"].as_array().unwrap().is_empty());
        assert!(closed["gpu"]["processes"].as_array().unwrap().is_empty());
        assert!(closed["disk"]["ioProcesses"].as_array().unwrap().is_empty());
    }

    #[test]
    fn missing_telemetry_maps_to_null_and_muted_bar_values() {
        let snapshot = MetricsSnapshot::default();
        let config = Config::default();
        let json = snapshot_json(&snapshot, &config, None, 1, 0);

        assert_eq!(json["cpu"]["tempC"], Value::Null);
        assert_eq!(string(&json, "/cpu/text/temp"), "--");
        assert_eq!(json["gpu"]["available"], false);
        assert_eq!(string(&json, "/bar/gpu/value"), "N/A");
        assert_eq!(json["bar"]["gpu"]["percent"], 0.0);
        assert_eq!(string(&json, "/bar/sensors/value"), "--");
        assert_eq!(json["bar"]["sensors"]["available"], false);
        assert_eq!(string(&json, "/bar/disk/throughput"), "0K");
        assert_eq!(json["network"]["selected"], Value::Null);
    }

    #[test]
    fn non_finite_numbers_never_serialize_as_nan_or_infinity() {
        let mut snapshot = populated_snapshot();
        snapshot.cpu.usage_pct = f32::NAN;
        snapshot.cpu.temp_c = Some(f32::INFINITY);
        snapshot.gpu.mem_usage_pct = f32::NEG_INFINITY;
        snapshot.disk.read_bps = f64::NAN;
        snapshot.network.rx_bps = f64::INFINITY;
        snapshot.sensors.readings[0].value = f32::NAN;

        let json = snapshot_json(&snapshot, &Config::default(), None, 1, 0);
        let text = serde_json::to_string(&json).expect("finite JSON");
        assert!(!text.contains("NaN"));
        assert!(!text.contains("inf"));
        assert_eq!(json["cpu"]["usagePct"], 0.0);
        assert_eq!(json["cpu"]["tempC"], Value::Null);
        assert_eq!(json["gpu"]["memUsagePct"], 0.0);
        assert_eq!(json["disk"]["readBps"], 0.0);
        assert_eq!(json["network"]["rxBps"], 0.0);
        assert_eq!(string(&json, "/bar/cpu/value"), "0%");
    }

    #[test]
    fn disk_mini_metric_and_sensor_fan_units_follow_popup_conventions() {
        let mut snapshot = populated_snapshot();
        snapshot.disk.read_bps = 1_200_000.0;
        snapshot.disk.write_bps = 0.0;
        snapshot.network.rx_bps = 12_000_000.0;
        snapshot.network.tx_bps = 0.0;
        snapshot.sensors.readings.push(SensorReading {
            id: "nvml:gpu0:fan".into(),
            group: "GPU".into(),
            kind: SensorKind::Fan,
            label: "Fan".into(),
            value: 30.0,
            ..SensorReading::default()
        });
        snapshot.sensors.readings.push(SensorReading {
            id: "it8728:fan1".into(),
            group: "it8728".into(),
            kind: SensorKind::Fan,
            label: "fan1".into(),
            value: 1200.0,
            ..SensorReading::default()
        });
        snapshot.sensors.readings.push(SensorReading {
            id: "sensor:volt".into(),
            kind: SensorKind::Voltage,
            label: "in0".into(),
            value: 1.234,
            ..SensorReading::default()
        });

        let mut config = Config::default();
        config
            .modules
            .get_mut(&ModuleKind::Disk)
            .unwrap()
            .disk_mini_metric = DiskMiniMetric::Throughput;

        let json = snapshot_json(
            &snapshot,
            &config,
            Some(PopupView::Module(ModuleKind::Sensors)),
            3,
            42,
        );

        assert_eq!(string(&json, "/bar/disk/value"), "1.2M");
        assert_eq!(string(&json, "/bar/disk/usage"), "68%");
        assert_eq!(string(&json, "/bar/disk/throughput"), "1.2M");
        assert_eq!(json["bar"]["disk"]["throughputPercent"], 68.0);
        assert_eq!(json["bar"]["disk"]["throughputMuted"], false);
        assert_eq!(string(&json, "/bar/network/value"), "12.0M");
        assert_eq!(json["bar"]["network"]["percent"], 65.0);
        assert_eq!(json["bar"]["network"]["muted"], false);

        assert_eq!(string(&json, "/sensors/readings/1/text/value"), "30%");
        assert_eq!(string(&json, "/sensors/readings/2/text/value"), "1200 RPM");
        assert_eq!(string(&json, "/sensors/readings/3/text/value"), "1.23 V");
    }
}
