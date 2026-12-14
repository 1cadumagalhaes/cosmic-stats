# Cosmic Stats for Omarchy

An Omarchy bar plugin that brings the [cosmic-stats](../) look and layout to
Quickshell: monochrome tabular bar readouts (with optional utilization ramps or
semantic colors), history charts and per-module popup dashboards plus in-panel
settings.

Quickshell widgets must be QML, while cosmic-stats collects and formats
everything in Rust. The plugin therefore uses a thin QML front-end and a
long-lived Rust helper binary:

```
omarchy/                       QML front-end (manifest entry point + panel)
  BarWidget.qml                manifest entry point: readouts + panel lifecycle
  Panel.qml                    KeyboardPanel shell (tabs + ScrollView)
  Service.qml                  singleton: sampler Process, snapshot, commands
  Model.js                     config helpers, style lists, colors (no telemetry)
  charts/                      Canvas primitives (Donut, LineChart, DualRateChart, BarChart, SegmentedBar)
  components/                  Card, KvRow, PillButton, Toggle, Tabs, Badge, LoadChip, BarModule
  panels/                      CPU, RAM, GPU, Disk, Network, Sensors, Settings pages
cosmic-stats-sampler (Rust)    built from this repo; emits newline-delimited JSON snapshots
```

All telemetry parsing, history buffering and number/unit formatting happen in
the Rust sampler (which reuses `src/metrics`, `src/config`, `src/format` and the
existing `ui` formatting rules). The QML front only parses snapshot JSON,
forwards settings/commands, and lays out the preformatted strings and history
arrays. See [`CONTRACT.md`](./CONTRACT.md) for the exact protocol.

## Features / parity

- **Bar readouts** for CPU, RAM, GPU, Disk and Network in `moduleOrder`:
  `Mini`, `MiniChart`, `LineChart`, `BarChart` and `IoTwoRow` styles with the
  per-module supported style lists from `manifest.json`; global `showLabel`,
  per-core CPU `BarChart` (`perCoreBars`), Disk `Mini` metric switch
  (`Usage`/`Throughput`), `colorMode` (`Monochrome`/`Utilization`/`Colored`),
  `highLoadAccent` thresholds (85% amber, 95% red), and muted unavailable /
  idle states. Vertical bars use a compact fit-to-width stacked value layout.
- **Popup panel** opened from any readout (left click toggles the matching tab;
  Escape closes; Tab/Shift+Tab cycles tabs):
  - **CPU**: usage donut (system subset overlay), model/temp/clock/uptime,
    history with User/Sys legend, per-core bar strip, breakdown with dots,
    load-average chips, top processes by CPU.
  - **RAM**: usage donut (cache subset overlay), used/swap/pressure, history
    with Swap overlay, memory breakdown segmented bar and rows (app/cache/
    available/swap/zram/pressure), top processes by RSS.
  - **GPU**: unavailable card; otherwise usage donut, name/backend badge, VRAM/
    temp/power, utilization and VRAM history charts, details with VRAM
    segmented bar, fan/clock/memory clock when present, top GPU processes.
  - **Disk**: usage donut with read/write rates and session totals, mirrored
    read/write throughput history, filesystems (mount point, fs badge, device,
    usage bar, used/total/free), physical disks (model/name, temp, total, rates,
    mini history) and disk I/O processes.
  - **Network**: throughput card with download/upload big values, peaks and
    interface UP/DOWN badge, mirrored Up/Down history, session totals with
    Reset, active interface details, Auto/interface selector pills and a
    clickable interface list (up/down, physical/virtual, IPv4/IPv6, MAC, speed,
    rx/tx).
  - **Sensors**: Temperatures/Fans/Power/Voltage/Other grouped cards; clicking
    a row expands its history chart (chart scale floor per group plus NVML/DRM
    fan percentage handling). Expanded ids are kept in QML state across tab
    switches.
  - **Settings**: update interval, color mode, high-load accent, show labels,
    per-core bars, Disk Mini metric, popup top-process rows, module enable
    checkboxes and up/down order reordering, per-module style pills, network
    interface selector, disk device/mount selector, reset network session, and
    sampler status/build instructions.
- **Resilience**: one sampler process per Quickshell instance (QML singleton)
  shared by all bar instances and the panel. Missing/non-executable binary shows
  muted `--`/`N/A` in the bar, a build/install card in the panel, and retries
  with exponential backoff (capped at 30 s), never a tight crash loop. No QML
  telemetry polling timers; snapshots arrive from the sampler process.
- **Persistence**: settings are written optimistically and persisted through
  `bar.shell.pluginRegistry.setBarWidget`, falling back to
  `bar.shell.updateEntryInline` (same pattern as the reference third-party
  plugins), with pending-write pruning.

## Build the sampler

Requires the Rust toolchain (and the same system libraries the cosmic-stats app
uses, e.g. NVML for NVIDIA GPU telemetry).

```sh
cd /path/to/cosmic-stats
cargo build --release --bin cosmic-stats-sampler
mkdir -p omarchy/bin
cp target/release/cosmic-stats-sampler omarchy/bin/
```

Resolution order at runtime:

1. `<plugin dir>/omarchy/bin/cosmic-stats-sampler`
2. `~/.local/bin/cosmic-stats-sampler`
3. `cosmic-stats-sampler` on `PATH`

`omarchy/bin/` is local build output and is not committed.

## Local installation

The plugin manifest (`manifest.json`) lives at the repository root and points
at `omarchy/BarWidget.qml`. Install the checkout as a plugin directory:

```sh
mkdir -p ~/.config/omarchy/plugins
mkdir -p ~/.config/omarchy/plugins/1cadumagalhaes.cosmic-stats
cp manifest.json ~/.config/omarchy/plugins/1cadumagalhaes.cosmic-stats/
cp -r omarchy ~/.config/omarchy/plugins/1cadumagalhaes.cosmic-stats/
```

(Prefer copying over symlinking the whole checkout: Omarchy's validator rejects
symlinks inside a plugin folder.)

Validate and enable it with Omarchy's plugin tooling, e.g.:

```sh
omarchy plugin validate ~/.config/omarchy/plugins/1cadumagalhaes.cosmic-stats
# From the Omarchy source checkout, validate this repo directly:
# (cd /path/to/omarchy && bash bin/omarchy-plugin-validate /path/to/cosmic-stats)
```

Then add **Cosmic Stats** from the bar widget picker / shell configuration.
Because `manifest.json` sits at the repository root, the published repository
can also be installed directly:

```sh
omarchy plugin add https://github.com/1cadumagalhaes/cosmic-stats.git --enable
```

## Settings reference

All keys are stored in the widget's inline entry in
`~/.config/omarchy/shell.json` (defaults from `manifest.json`):

| Key | Default | Effect |
|---|---|---|
| `moduleOrder` | `cpu,ram,gpu,disk,network,sensors` | Bar/tab order (all six modules); missing modules appended canonically |
| `enabled` | `cpu,ram,gpu,disk` | Modules shown in bar and popup tabs |
| `cpuStyle` / `ramStyle` / `gpuStyle` | `Mini` | `Mini`, `MiniChart`, `LineChart`, `BarChart` |
| `diskStyle` | `Mini` | `Mini`, `IoTwoRow`, `MiniChart`, `LineChart`, `BarChart` |
| `networkStyle` | `IoTwoRow` | `IoTwoRow`, `Mini`, `MiniChart`, `LineChart` |
| `sensorsStyle` | `Mini` | `Mini`, `LineChart` |
| `showLabel` | `true` | Short module label above values |
| `perCoreBars` | `true` | CPU `BarChart` draws one bar per logical core |
| `diskMiniMetric` | `Usage` | Disk `Mini` shows usage or throughput |
| `colorMode` | `Monochrome` | `Monochrome`, `Utilization`, `Colored` |
| `highLoadAccent` | `true` | 85% amber / 95% red accent in monochrome |
| `updateIntervalSecs` | `1` | Sampler tick interval (1..10 s) |
| `selectedNetworkIface` | `""` | Empty follows default route; otherwise pinned interface |
| `selectedDiskDevice` | `""` | Empty follows `/` and sums disks; otherwise pinned disk or mount |
| `popupTopProcesses` | `8` | Rows in popup process tables (1..20) |

Presentation-only settings stay in QML; sampler-related settings are pushed via
`{"cmd":"set", ...}` whenever settings change and on process start.

## Known limitations / contract gaps

- **Disk `IoTwoRow` uses SI rates**: `bar.disk` exposes `throughput` (compact)
  but not per-direction compact read/write strings. The bar falls back to the
  preformatted `disk.text.read`/`disk.text.write` (`0 KB/s`) for the two rows
  so no formatting happens in JS.
- **NVML/DRM fan text**: fan readings whose id starts with `nvml:` or `drm:` are
  percentages; the Rust sampler formats them with `format_pct` (matching
  `popup.rs::sensor_value_text`) and the expanded chart scales to 100.
- **GPU process table cap**: matches `popup.rs` (top 8 by VRAM); the
  `popupTopProcesses` setting governs CPU/RAM/disk I/O tables.
- **Pop-up options**: the manifest exposes global `showLabel`/`perCoreBars`/
  `diskMiniMetric`; per-module variants from the standalone app are not in the
  manifest schema.
- **Vertical bar layout** falls back to compact fit-to-width text/glyph rows
  rather than charts to stay within a 28 px-wide vertical dock; `IoTwoRow`
  renders two stacked compact rate lines.
- **No standalone app launch button**: the popup is the widget's own panel;
  there is no "Open System Monitor" action because cosmic-stats is not bundled
  with the plugin.

## Runtime verification status

This repository machine has no Omarchy/Quickshell runtime installed, so the
plugin was verified statically here: Omarchy's plugin validator passed, `jq`
sanity checks on `manifest.json` passed, QML files pass the available
`qmllint` parser (which does not resolve `qs.Commons`/`qs.Ui`/`Quickshell`
imports in this environment), and grep checks confirm no `/proc` or `/sys`
parsing or number formatting in QML/JS. Interactive behaviour (process spawn,
settings persistence, chart rendering, keyboard handling) remains unverified at
runtime until installed in Omarchy.
