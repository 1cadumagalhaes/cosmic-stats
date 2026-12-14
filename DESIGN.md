# Cosmic Stats — design reference

A single COSMIC panel applet that renders six switchable modules. One process,
one popup, one config file. No per-module applets, no daemons, no root.

Status: **Phase 1** — frozen contracts (`config`, `format`, `message`, `metrics`)
plus a compiling applet stub. Collectors are Phase 2, widgets Phase 3.

## 1. Shape of the applet

```
panel (horizontal row)
└── applet window
    └── modules in Config::module_order, disabled ones skipped
        ├── CPU      Mini | Line | Bar | MiniChart
        ├── RAM      Mini | Line | Bar | MiniChart
        ├── GPU      Mini | Line | Bar | MiniChart
        ├── SSD      Mini(*usage|throughput*) | I/O two-row | Line | Bar | MiniChart
        ├── NET      I/O two-row | Mini | Line | MiniChart
        └── TMP      Mini | Line
```

Each module owns a clickable region. Left click opens its popup page; the
popup has a module page and a Settings page (`PopupView`). Only one popup
window exists at a time (`TogglePopup` switches pages, `PopupClosed` clears
the id). Everything that mutates state arrives as `Message` — no closures, no
`&mut`, so messages survive the surface hop into the popup window.

Defaults come from `Config::default()` / `ModuleSettings::for_module()`:
CPU, RAM, GPU and SSD enabled in **Mini**; Network in its natural two-row
shape but **disabled**; Sensors **disabled**; `color_mode = Monochrome`;
`update_interval_secs = 1`; `high_load_accent = true`; eight top processes.
`Config::normalize()` is the single repair point — it backfills all six
modules, dedupes order, clamps the tick to `1..=10` and demotes a widget style
the module cannot render.

Config lives at `$XDG_CONFIG_HOME/cosmic-stats/config.toml` (fallback
`~/.config/...`), written atomically: temp file, `sync_all`, rename. A
missing or corrupt file falls back to defaults and the applet still starts.

## 2. Widget geometry

The panel gives an applet a single-line height; a module must fit it.

| Style | Geometry | Shows |
| --- | --- | --- |
| `Mini` | icon + up to 4 glyphs, ~12 px padding | whole-percent value |
| `MiniChart` | icon + label + 60×16 sparkline | value plus recent shape |
| `LineChart` | icon + label + 84×16 line | 180-sample series |
| `BarChart` | icon + label + N×3 px vertical bars | per-core (CPU) or per-mount |
| `IoTwoRow` | icon + two stacked 10 px rows (`↓`/`↑`) | down over up, compact rates |

Rules:

- Labels are `ModuleKind::short_label()` (`CPU`, `RAM`, `GPU`, `SSD`, `NET`,
  `TMP`), dropped first when space is tight; `show_label = false` removes them
  entirely.
- Charts read `RingBuffer::last_n()` — never the whole series — and scale to
  their own max so a 3 % idle line still draws a shape.
- `per_core_bars` switches the CPU `BarChart` between one aggregate bar and
  one bar per logical core.
- Missing data (no NVML, no swap, sensors off) renders a dim short label, not
  zeros, so "unavailable" never looks like "0 %".

## 3. Telemetry sources (Linux)

| Module | Source | Notes |
| --- | --- | --- |
| CPU | `/proc/stat` delta, `/proc/cpuinfo`, `/sys/devices/system/cpu/cpu*/cpufreq/scaling_cur_freq` | `user`+`nice` = user, `system`+`irq`+`softirq` = system |
| RAM | `/proc/meminfo` (`MemTotal`, `MemAvailable`, `Cached`, `SReclaimable`, `Swap*`) | used = total − available |
| GPU | NVML via `nvml-wrapper` | utilization, VRAM, temp, power, fan, clock; `available = false` when init fails |
| Disk | `statvfs(2)` per mount, `/proc/diskstats` deltas, `/sys/block/*/device/{model,temperature}` | rates from monotonic deltas |
| Network | `/sys/class/net/*/statistics/{rx,tx}_bytes`, `/proc/net/route` for the default route | `is_up` from `operstate` |
| Sensors | `/sys/class/hwmon/hwmon*/{temp,fan,power,in}*_{input,label}` | °C is millidegrees, RPM raw |
| Processes | `/proc/<pid>/{stat,status}` | see below |
| Uptime | `/proc/uptime` | rendered by `format_uptime` |

Collection is synchronous and cheap; the applet runs it on the tokio executor
one tick at a time, never overlapping (a tick that finds a collection still
running is dropped, not queued).

## 4. Lazy process scanning

Scanning every PID costs ~2–10 ms and gets worse with process count, so it is
deliberately not on the tick:

- Only when a popup page showing processes is open, and at most once every
  2 s (`MetricsSnapshot::last_process_scan` throttles it).
- Read `/proc/<pid>/stat` for `utime`/`stime` and keep the previous sample to
  compute a per-process delta; `/proc/<pid>/status` for `VmRSS` and the name.
- Sort by CPU desc, take `popup_top_processes_count` (default 8), then by RSS.
- Skipped entirely when the popup is closed; the previous list stays on screen
  rather than flashing empty.

## 5. Anti-jitter rules

Numbers must not shift width or unit while you watch them — that is the whole
reason `format.rs` exists, and every value crosses it.

- **One unit per magnitude band**, fixed decimals inside the band
  (`840 KB/s` → `1.2 MB/s` → `412 MB/s` → `1.4 GB/s`). Compact variants
  (`840K`, `1.2M`) mirror the same thresholds so both rows change together.
- **Whole percents** in the panel (`14%`); one decimal only inside the popup
  where a person is reading, not glancing.
- **Binary capacity** (`KiB`/`MiB`/`GiB`) because RAM and disks are advertised
  that way; **decimal rates** because network and PCIe are. Never mix.
- **Clamped inputs**: NaN, infinity and negative values render as zero, so a
  collector glitch can never print `NaN%` or `-3 GiB`.
- **Fixed-width substitutes**: `0 KB/s` below 1 KB/s instead of `840 B/s`,
  `0K` in compact mode, `2d 4h 15m` dropping seconds.
- Same unit and same decimal count across samples means no horizontal reflow,
  so the panel does not resize and neighbouring applets do not shuffle.

## 6. Module ordering and settings surface

`module_order` is a `Vec<ModuleKind>` normalised to exactly the six variants;
`move_module(m, ±1)` is the only mutator and clamps at both ends.
`enabled_modules()` returns the render list in that order and appends any
module missing from the stored order, so a hand-edited file can never hide a
module silently.

The Settings page exposes: update interval (1–10 s), color mode, high-load
accent, per-module enable/style/show-label, per-core bars, disk mini metric,
network interface override, session traffic reset, process count. There is no
separate preferences window — settings are a popup page, consistent with other
COSMIC applets.

## 7. Repo layout

```
src/main.rs        applet entry, Application impl, tick subscription (Phase 2)
src/config.rs      APP_ID, ModuleKind, WidgetStyle, ColorMode, Config + tests
src/format.rs      every user-visible number + tests
src/message.rs     Message / PopupView
src/metrics/       RingBuffer, HISTORY_CAP, metric structs (types.rs)
resources/         .desktop entry and icons for io.github.cadu.CosmicStats
```

`HISTORY_CAP = 180` = three minutes at a 1 s tick: enough to fill a chart
without holding data long enough to matter.

## 8. Deliberate non-goals

No daemon or systemd unit (the applet is the process), no root-only sensors
(no `lm-sensors` exec, hwmon files only), no per-module panel applets, no
database or history on disk, no remote telemetry. Popup graphs are session
memory and start empty.
