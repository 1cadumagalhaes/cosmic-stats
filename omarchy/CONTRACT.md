# Omarchy plugin ↔ Rust sampler contract (v1)

The Omarchy plugin is a thin QML front (Quickshell cannot host Rust widgets; the
manifest entry point must be QML). All telemetry, parsing, history and display
formatting lives in a Rust helper binary, `cosmic-stats-sampler`, built from this
repo so it reuses `src/metrics`, `src/config` and `src/format` unchanged in
behaviour. No telemetry parsing or number formatting is duplicated in JS.

## Process

- Launched by the QML widget: `cosmic-stats-sampler` (resolved from
  `omarchy/bin/cosmic-stats-sampler`, then `~/.local/bin/`, then `PATH`).
- Stdout: newline-delimited JSON snapshots, one per tick, flushed.
- Stderr: diagnostics only.
- Stdin: newline-delimited JSON commands. EOF on stdin exits cleanly.

### Commands (stdin, any subset of fields per line)

```json
{"cmd":"set","intervalSecs":1,"topProcesses":8,"networkIface":"","diskDevice":"","sensorsEnabled":false,"diskMiniMetric":"Usage"}
{"cmd":"popup","view":"cpu"}            // view: cpu|ram|gpu|disk|network|sensors|settings
{"cmd":"popup","view":null}             // close popup
{"cmd":"refresh"}                       // refresh on-demand popup data, emit snapshot
{"cmd":"reset-network"}                 // reset session counters, emit snapshot
```

- `set` updates the sampler config for subsequent ticks (no tick emitted).
- `popup` with a non-null view sets `popup_open=true` / `active_view`, calls
  `SystemCollector::refresh_popup_data` and emits a snapshot immediately (no
  tick, so delta-driven history is not polluted).
- Unknown commands are ignored. Unknown fields are ignored.

### Snapshot JSON (one line, camelCase, finite numbers, `null` for missing)

```jsonc
{
  "seq": 12,
  "ts": 1765770000123,          // unix millis
  "uptimeSecs": 123456,
  "text": { "uptime": "1d 10h 17m" },
  "cpu": {
    "model": "AMD Ryzen 7 5800X 8-Core Processor",
    "usagePct": 14.2, "userPct": 9.1, "systemPct": 3.0, "iowaitPct": 0.4, "idlePct": 81.6,
    "perCorePct": [12.3, 4.0],
    "freqMhz": 3850.0,
    "tempC": 48.0,               // null if unavailable
    "loadAvg": [1.2, 0.9, 0.8],
    "history": [12.0, 14.2],     // usage %, oldest first
    "systemHistory": [2.0, 3.0],
    "text": {
      "usage": "14%", "user": "9.1%", "system": "3.0%", "iowait": "0.4%", "idle": "81.6%",
      "temp": "48°C", "freq": "3.85 GHz",
      "load1": "1.20", "load5": "0.90", "load15": "0.80",
      "modelShort": "AMD Ryzen 7 5800X 8-Core Processor"   // truncate_name(.., 32)
    }
  },
  "memory": {
    "totalBytes": 0, "usedBytes": 0, "availableBytes": 0, "appBytes": 0, "cachedBytes": 0,
    "swapTotalBytes": 0, "swapUsedBytes": 0,
    "zramUsedBytes": null,             // null if no zram
    "pressureSomeAvg10": null,         // null if /proc/pressure/memory missing
    "usagePct": 42.0, "swapPct": 0.0,
    "history": [42.0], "swapHistory": [0.0],
    "text": {
      "usage": "42%", "used": "6.7 GiB", "total": "16.0 GiB",
      "usedOfTotal": "6.7 GiB / 16.0 GiB",
      "app": "5.2 GiB", "cached": "1.1 GiB", "available": "8.4 GiB",
      "swapUsed": "0 B", "swapTotal": "8.0 GiB", "swapUsedOfTotal": "0 B / 8.0 GiB",
      "swapUsage": "0%",
      "pressure": "--",                  // format!("{:.1}", avg10) or "--"
      "zram": "--"                       // format_bytes_iec(zram) or "--"
    }
  },
  "gpu": {
    "available": true, "name": "NVIDIA GeForce RTX 3060 Ti", "backend": "NVML",
    "usagePct": 3.0, "memUsedBytes": 0, "memTotalBytes": 0, "memUsagePct": 4.0,
    "tempC": 41.0, "powerW": 25.0, "powerLimitW": 200.0,
    "freqMhz": 0.0, "memFreqMhz": null, "fanPct": 30.0,
    "history": [1.0, 3.0], "memHistory": [3.0, 4.0],
    "processes": [ { "pid": 123, "name": "firefox", "vramBytes": 0, "text": { "vram": "512.0 MiB" } } ],
    "text": {
      "usage": "3%", "usage1dp": "3.0%", "nameShort": "NVIDIA GeForce RTX 306…",
      "memUsed": "512.0 MiB", "memTotal": "8.0 GiB", "memUsedOfTotal": "512.0 MiB / 8.0 GiB",
      "memUsage": "4.0%", "memUsageParen": "512.0 MiB (4.0%)",
      "temp": "41°C", "power": "25.0 W", "powerOfLimit": "25.0 W / 200.0 W",
      "fan": "30%", "freq": "0 MHz", "memFreq": ""    // empty when null
    }
  },
  "disk": {
    "mounts": [{
      "device": "nvme0n1p2", "mountPoint": "/", "fsType": "ext4",
      "totalBytes": 0, "usedBytes": 0, "availableBytes": 0, "usagePct": 68.0,
      "text": { "usage": "68%", "used": "680.0 GiB", "total": "1.0 TiB",
                "available": "320.0 GiB", "usedOfTotal": "680.0 GiB / 1.0 TiB" }
    }],
    "devices": [{
      "name": "nvme0n1", "model": "Samsung SSD 980 PRO", "totalBytes": 0, "tempC": 39.0,
      "readBps": 0.0, "writeBps": 0.0, "totalReadBytes": 0, "totalWriteBytes": 0,
      "readHistory": [], "writeHistory": [],
      "text": { "read": "0 KB/s", "write": "0 KB/s", "temp": "39°C", "total": "1.0 TiB" }
    }],
    "usagePct": 68.0, "readBps": 0.0, "writeBps": 0.0,
    "totalReadBytes": 0, "totalWriteBytes": 0,
    "usageHistory": [], "readHistory": [], "writeHistory": [],
    "ioProcesses": [ { "pid": 1, "name": "x", "readBps": 0.0, "writeBps": 0.0,
                       "text": { "read": "0 KB/s", "write": "0 KB/s" } } ],
    "ioProcessesRestricted": false,
    "text": { "usage": "68%", "read": "0 KB/s", "write": "0 KB/s",
              "totalRead": "0 B", "totalWrite": "0 B" }
  },
  "network": {
    "selected": "eth0",
    "interfaces": [{
      "name": "eth0", "isPhysical": true, "isUp": true,
      "rxBps": 0.0, "txBps": 0.0, "mac": "aa:bb:cc:dd:ee:ff",
      "speedMbps": 1000, "ipv4": "192.168.1.10", "ipv6": null,
      "text": { "rx": "0 KB/s", "tx": "0 KB/s", "speed": "1.0 Gb/s",
                "speedCompact": "1000 Mb/s" }
    }],
    "rxBps": 0.0, "txBps": 0.0, "peakRxBps": 0.0, "peakTxBps": 0.0,
    "sessionRxBytes": 0, "sessionTxBytes": 0,
    "rxHistory": [], "txHistory": [],
    "text": { "rx": "0 KB/s", "tx": "0 KB/s",
              "peakRx": "Peak 0 KB/s", "peakTx": "Peak 0 KB/s",
              "sessionRx": "0 B", "sessionTx": "0 B" }
  },
  "sensors": {
    "maxTempC": 48.0, "cpuTempC": 48.0, "gpuTempC": 41.0, "maxFanRpm": 900.0,
    "readings": [{
      "id": "k10temp:Tctl", "group": "k10temp", "kind": "CpuTemp",
      "label": "Tctl", "value": 48.0, "history": [47.0, 48.0],
      "text": { "value": "48°C", "title": "k10temp: Tctl" }
    }],
    "text": { "maxTemp": "48°C", "cpuTemp": "48°C", "gpuTemp": "41°C", "maxFan": "900 RPM" }
  },
  "processes": [{
    "pid": 1234, "name": "firefox", "cpuPct": 12.0, "memBytes": 0, "memPct": 3.0,
    "text": { "cpu": "12.0%", "mem": "512.0 MiB", "name": "firefox" }
  }],
  // Pre-formatted bar readouts derived from the same formatting rules as
  // `ui/panel.rs`, so the QML belt needs no number formatting.
  "bar": {
    "cpu":     { "value": "14%", "percent": 14.2 },
    "ram":     { "value": "42%", "percent": 42.0 },
    "gpu":     { "value": "3%", "percent": 3.0, "available": true },
    "disk":    { "value": "68%", "usage": "68%", "throughput": "1.2M",
                 "percent": 68.0, "throughputPercent": 68.0, "throughputMuted": false },
    "network": { "value": "0K", "rx": "0K", "tx": "0K",
                 "percent": 25.0, "muted": true },
    "sensors": { "value": "48°C", "percent": 48.0, "available": true }
  }
}
```

Notes:

- `bar.gpu.available` false → `value: "N/A"`; color is fixed muted even in
  colored/utilization modes (see panel.rs `mini_value_and_width`).
- `bar.sensors.available` false → `value: "--"`.
- Sensor `kind` values: `CpuTemp`, `GpuTemp`, `DiskTemp`, `Fan`, `Power`,
  `Voltage`, `Battery`, `Other`. `text.value` uses the popup's
  `sensor_value_text`: temps `format_temp`, tachometer fans `format_rpm`, NVML/DRM
  fans (`nvml:` / `drm:` ids) `format_pct`, power `format_power_w`, voltage
  formatted to 2 decimals + `" V"`, battery `format_pct`, other formatted to
  1 decimal.
- `bar.sensors.percent` = max temp (°C) or 0; `bar.network.percent` follows
  `module_pct` (≥100 MB/s → 90, ≥10 MB/s → 65, else 25);
  `bar.disk.throughput` uses `format_rate_compact(read+write)` and
  `throughputMuted` is true when total < 1024 B/s; `bar.network.muted` true when
  rx+tx < 1024 B/s.
- `processes` is empty unless the popup's active view is `cpu` or `ram`.
  `gpu.processes` is populated while the GPU popup is active.
  `disk.ioProcesses` is populated while the disk popup is active.
- History arrays are oldest-first and capped by the existing collectors
  (`HISTORY_CAP` = 180; sensor history 120).

## Settings mapping (manifest.json ↔ sampler config)

QML resolves shell.json settings using `manifest.json` defaults and sends them
with `set`:

| shell.json key       | sampler field       | notes |
|----------------------|---------------------|-------|
| `updateIntervalSecs` | `intervalSecs`      | 1..10, default 1 |
| `popupTopProcesses`  | `topProcesses`      | 1..20, default 8 |
| `selectedNetworkIface` | `networkIface`    | empty = follow default route |
| `selectedDiskDevice` | `diskDevice`        | empty = `/` + all disks |
| `enabled` contains `sensors` | `sensorsEnabled` | affects hwmon poll cadence |
| `diskMiniMetric`     | `diskMiniMetric`    | `Usage` or `Throughput` |

All other settings are presentation-only and live in QML (`moduleOrder`,
`enabled`, per-module `*Style`, `showLabel`, `perCoreBars`, `colorMode`,
`highLoadAccent`).

## Lifecycle ownership

A single long-lived sampler process is owned by the bar widget stack (one per
shell is enough; QML can keep it as a singleton or in the bar widget and share
via `PluginService`). Inputs and timers live in the sampler process, not QML,
so an idle plugin runs no QML timers; the process only ticks while alive.
