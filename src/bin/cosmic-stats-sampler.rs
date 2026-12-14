//! Thin streaming sampler for the Omarchy/Quickshell plugin.
//!
//! Reuses the COSMIC applet collectors and formatters and speaks the
//! newline-delimited JSON protocol frozen in `omarchy/CONTRACT.md`: snapshots
//! on stdout, diagnostics on stderr, commands on stdin.

use std::io::{self, BufRead, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cosmic_stats::config::{Config, DiskMiniMetric, ModuleKind};
use cosmic_stats::message::PopupView;
use cosmic_stats::metrics::SystemCollector;
use cosmic_stats::metrics::types::MetricsSnapshot;
use cosmic_stats::sampler_json::snapshot_json;
use serde_json::Value;

const MIN_INTERVAL_SECS: u64 = 1;
const MAX_INTERVAL_SECS: u64 = 10;
const MIN_TOP_PROCESSES: usize = 1;
const MAX_TOP_PROCESSES: usize = 20;

#[derive(Debug, Default, PartialEq)]
struct SetPatch {
    interval_secs: Option<u64>,
    top_processes: Option<usize>,
    /// Outer `Some` means the key was present; inner `None` clears the pin.
    network_iface: Option<Option<String>>,
    disk_device: Option<Option<String>>,
    sensors_enabled: Option<bool>,
    disk_mini_metric: Option<DiskMiniMetric>,
}

#[derive(Debug, PartialEq)]
enum Command {
    Set(SetPatch),
    Popup(Option<PopupView>),
    Refresh,
    ResetNetwork,
    Ignore,
}

fn parse_popup_view(view: &str) -> Option<PopupView> {
    match view {
        "cpu" => Some(PopupView::Module(ModuleKind::Cpu)),
        "ram" => Some(PopupView::Module(ModuleKind::Ram)),
        "gpu" => Some(PopupView::Module(ModuleKind::Gpu)),
        "disk" => Some(PopupView::Module(ModuleKind::Disk)),
        "network" => Some(PopupView::Module(ModuleKind::Network)),
        "sensors" => Some(PopupView::Module(ModuleKind::Sensors)),
        "settings" => Some(PopupView::Settings),
        _ => None,
    }
}

fn parse_optional_string(value: &Value) -> Option<Option<String>> {
    match value {
        Value::Null => Some(None),
        Value::String(text) => Some(if text.is_empty() {
            None
        } else {
            Some(text.clone())
        }),
        _ => None,
    }
}

fn parse_set_patch(object: &serde_json::Map<String, Value>) -> SetPatch {
    let mut patch = SetPatch::default();

    if let Some(secs) = object.get("intervalSecs").and_then(Value::as_u64) {
        patch.interval_secs = Some(secs.clamp(MIN_INTERVAL_SECS, MAX_INTERVAL_SECS));
    }
    if let Some(count) = object.get("topProcesses").and_then(Value::as_u64) {
        patch.top_processes = Some((count as usize).clamp(MIN_TOP_PROCESSES, MAX_TOP_PROCESSES));
    }
    if let Some(value) = object.get("networkIface") {
        patch.network_iface = parse_optional_string(value);
    }
    if let Some(value) = object.get("diskDevice") {
        patch.disk_device = parse_optional_string(value);
    }
    if let Some(enabled) = object.get("sensorsEnabled").and_then(Value::as_bool) {
        patch.sensors_enabled = Some(enabled);
    }
    if let Some(metric) = object.get("diskMiniMetric").and_then(Value::as_str) {
        patch.disk_mini_metric = match metric {
            "Usage" | "UsagePercent" => Some(DiskMiniMetric::UsagePercent),
            "Throughput" => Some(DiskMiniMetric::Throughput),
            _ => None,
        };
    }

    patch
}

fn parse_command(line: &str) -> Command {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Command::Ignore;
    }
    let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
        return Command::Ignore;
    };
    let Some(object) = value.as_object() else {
        return Command::Ignore;
    };
    let Some(cmd) = object.get("cmd").and_then(Value::as_str) else {
        return Command::Ignore;
    };

    match cmd {
        "set" => Command::Set(parse_set_patch(object)),
        "popup" => match object.get("view") {
            None | Some(Value::Null) => Command::Popup(None),
            Some(Value::String(view)) => match parse_popup_view(view) {
                Some(view) => Command::Popup(Some(view)),
                None => Command::Ignore,
            },
            _ => Command::Ignore,
        },
        "refresh" => Command::Refresh,
        "reset-network" => Command::ResetNetwork,
        _ => Command::Ignore,
    }
}

fn apply_set(config: &mut Config, patch: &SetPatch) {
    if let Some(secs) = patch.interval_secs {
        config.update_interval_secs = secs.clamp(MIN_INTERVAL_SECS, MAX_INTERVAL_SECS);
    }
    if let Some(count) = patch.top_processes {
        config.popup_top_processes_count = count.clamp(MIN_TOP_PROCESSES, MAX_TOP_PROCESSES);
    }
    if let Some(iface) = &patch.network_iface {
        config.selected_network_iface = iface.clone();
    }
    if let Some(device) = &patch.disk_device {
        config.selected_disk_device = device.clone();
    }
    if let Some(enabled) = patch.sensors_enabled
        && let Some(settings) = config.modules.get_mut(&ModuleKind::Sensors)
    {
        settings.enabled = enabled;
    }
    if let Some(metric) = patch.disk_mini_metric
        && let Some(settings) = config.modules.get_mut(&ModuleKind::Disk)
    {
        settings.disk_mini_metric = metric;
    }
    config.normalize();
}

fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

fn write_snapshot(
    snapshot: &MetricsSnapshot,
    config: &Config,
    active_view: Option<PopupView>,
    seq: u64,
) -> io::Result<()> {
    let document = snapshot_json(snapshot, config, active_view, seq, unix_millis());
    let line = serde_json::to_string(&document).map_err(io::Error::other)?;
    let stdout = io::stdout();
    let mut handle = stdout.lock();
    writeln!(handle, "{line}")?;
    handle.flush()
}

fn emit_snapshot(
    snapshot: &MetricsSnapshot,
    config: &Config,
    active_view: Option<PopupView>,
    seq: u64,
) -> Result<(), i32> {
    match write_snapshot(snapshot, config, active_view, seq) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Err(0),
        Err(err) => {
            eprintln!("cosmic-stats-sampler: failed to write snapshot: {err}");
            Err(1)
        }
    }
}

fn run() -> i32 {
    let mut config = Config::default();
    let mut collector = SystemCollector::new();
    let mut snapshot = MetricsSnapshot::default();
    let mut popup_open = false;
    let mut active_view: Option<PopupView> = None;
    let mut seq: u64 = 0;

    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(line) => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    // First snapshot promptly: the CPU baseline is the first tick, so the
    // second tick yields real deltas.
    collector.collect_tick(&mut snapshot, &config, popup_open, active_view);
    let mut last_tick = Instant::now();
    seq += 1;
    if let Err(code) = emit_snapshot(&snapshot, &config, active_view, seq) {
        return code;
    }

    let mut next_tick =
        last_tick + Duration::from_secs(config.update_interval_secs.max(MIN_INTERVAL_SECS));

    loop {
        let now = Instant::now();
        let timeout = next_tick.saturating_duration_since(now);

        match rx.recv_timeout(timeout) {
            Ok(line) => match parse_command(&line) {
                Command::Set(patch) => {
                    apply_set(&mut config, &patch);
                    next_tick = last_tick
                        + Duration::from_secs(config.update_interval_secs.max(MIN_INTERVAL_SECS));
                }
                Command::Popup(Some(view)) => {
                    popup_open = true;
                    active_view = Some(view);
                    collector.refresh_popup_data(&mut snapshot, &config, view);
                    seq += 1;
                    if let Err(code) = emit_snapshot(&snapshot, &config, active_view, seq) {
                        return code;
                    }
                }
                Command::Popup(None) => {
                    popup_open = false;
                    active_view = None;
                }
                Command::Refresh => {
                    if let Some(view) = active_view {
                        collector.refresh_popup_data(&mut snapshot, &config, view);
                    }
                    seq += 1;
                    if let Err(code) = emit_snapshot(&snapshot, &config, active_view, seq) {
                        return code;
                    }
                }
                Command::ResetNetwork => {
                    collector.reset_network_session(&mut snapshot);
                    seq += 1;
                    if let Err(code) = emit_snapshot(&snapshot, &config, active_view, seq) {
                        return code;
                    }
                }
                Command::Ignore => {}
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let tick_started = Instant::now();
                collector.collect_tick(&mut snapshot, &config, popup_open, active_view);
                last_tick = tick_started;
                seq += 1;
                if let Err(code) = emit_snapshot(&snapshot, &config, active_view, seq) {
                    return code;
                }
                next_tick = last_tick
                    + Duration::from_secs(config.update_interval_secs.max(MIN_INTERVAL_SECS));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return 0,
        }
    }
}

fn main() {
    std::process::exit(run());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_set_command_and_clamps_ranges() {
        let cmd = parse_command(
            r#"{"cmd":"set","intervalSecs":99,"topProcesses":0,"networkIface":"","diskDevice":"nvme0n1","sensorsEnabled":true,"diskMiniMetric":"Throughput","unknown":1}"#,
        );
        let Command::Set(patch) = cmd else {
            panic!("expected set, got {cmd:?}");
        };
        assert_eq!(patch.interval_secs, Some(10));
        assert_eq!(patch.top_processes, Some(1));
        assert_eq!(patch.network_iface, Some(None));
        assert_eq!(patch.disk_device, Some(Some("nvme0n1".into())));
        assert_eq!(patch.sensors_enabled, Some(true));
        assert_eq!(patch.disk_mini_metric, Some(DiskMiniMetric::Throughput));

        let mut config = Config::default();
        apply_set(&mut config, &patch);
        assert_eq!(config.update_interval_secs, 10);
        assert_eq!(config.popup_top_processes_count, 1);
        assert_eq!(config.selected_network_iface, None);
        assert_eq!(config.selected_disk_device.as_deref(), Some("nvme0n1"));
        assert!(config.settings_for(ModuleKind::Sensors).enabled);
        assert_eq!(
            config.settings_for(ModuleKind::Disk).disk_mini_metric,
            DiskMiniMetric::Throughput
        );
    }

    #[test]
    fn parses_popup_views_and_ignores_unknown_inputs() {
        let Command::Popup(Some(view)) = parse_command(r#"{"cmd":"popup","view":"cpu"}"#) else {
            panic!("cpu popup");
        };
        assert_eq!(view, PopupView::Module(ModuleKind::Cpu));

        let Command::Popup(Some(view)) = parse_command(r#"{"cmd":"popup","view":"settings"}"#)
        else {
            panic!("settings popup");
        };
        assert_eq!(view, PopupView::Settings);

        assert_eq!(
            parse_command(r#"{"cmd":"popup","view":null}"#),
            Command::Popup(None)
        );
        assert_eq!(parse_command(r#"{"cmd":"popup"}"#), Command::Popup(None));
        assert_eq!(
            parse_command(r#"{"cmd":"popup","view":"bogus"}"#),
            Command::Ignore
        );
        assert_eq!(parse_command(r#"{"cmd":"refresh"}"#), Command::Refresh);
        assert_eq!(
            parse_command(r#"{"cmd":"reset-network"}"#),
            Command::ResetNetwork
        );
        assert_eq!(parse_command(r#"{"cmd":"nope"}"#), Command::Ignore);
        assert_eq!(parse_command("not json"), Command::Ignore);
        assert_eq!(parse_command(""), Command::Ignore);
    }

    #[test]
    fn set_with_partial_fields_leaves_other_config_untouched() {
        let mut config = Config {
            update_interval_secs: 5,
            popup_top_processes_count: 12,
            selected_network_iface: Some("eth0".into()),
            ..Config::default()
        };

        let Command::Set(patch) =
            parse_command(r#"{"cmd":"set","diskMiniMetric":"Usage","networkIface":null}"#)
        else {
            panic!("set");
        };
        apply_set(&mut config, &patch);

        assert_eq!(config.update_interval_secs, 5);
        assert_eq!(config.popup_top_processes_count, 12);
        assert_eq!(config.selected_network_iface, None);
        assert_eq!(
            config.settings_for(ModuleKind::Disk).disk_mini_metric,
            DiskMiniMetric::UsagePercent
        );
    }
}
