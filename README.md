# Cosmic Stats

A modular system monitor applet for the [COSMIC desktop](https://system76.com/cosmic), inspired by [Stats for macOS](https://github.com/exelban/stats).

Designed for clean, at-a-glance readability in the COSMIC panel with zero horizontal jitter, paired with rich module popups for live history charts, hardware details, and top processes.

## Features

- **Single modular applet:** Runs as one lightweight process in `cosmic-panel`. Enable, disable, reorder, and customize every module directly inside the applet's settings view.
- **6 telemetry modules** (CPU, RAM, GPU, and Disk enabled by default; Network and Sensors toggleable with one click):
  - **CPU:** Total/user/system/iowait breakdown, per-core utilization bars, 180-sample history, frequency, package temperature (`k10temp` / `coretemp` / `zenpower`), 1/5/15m load averages, uptime, and top CPU processes.
  - **RAM:** Honest `MemAvailable`-based usage (never inflating page cache as used memory), App/Cache/Available breakdown, swap & `zram0` metrics, Linux PSI memory pressure, and top memory processes.
  - **GPU:** Direct runtime NVML (`libnvidia-ml.so.1`) telemetry for NVIDIA GPUs (utilization, VRAM, temperature, power draw & limit, fan %, SM/memory clocks, active GPU processes) with AMD/Intel DRM sysfs fallback.
  - **Disk:** Mirrored read/write throughput, mounted filesystem capacity (deduplicated across Btrfs subvolumes; excludes `zram`, 0-byte card readers, and remote NFS/SSHFS mounts), NVMe temperatures, and top disk I/O processes.
  - **Network:** Auto-detects the default-route physical interface (hiding loopback, `docker*`, `br-*`, and `veth*` by default), mirrored upload/download history, resettable session totals, IP/MAC/link speed, and live interface switching.
  - **Sensors:** Unified `hwmon` + GPU sensor list with reboot-stable IDs and expandable inline history charts per sensor.
- **5 panel widget styles** (configurable per module):
  - `Mini` (default — micro-label over fixed-width tabular value)
  - `Line chart`
  - `Bar chart` (including per-core CPU bars)
  - `I/O two-row` (stacked `↓`/`↑` or `R`/`W` rates)
  - `Mini chart` (numeric value + sparkline)
- **3 color modes:** `Monochrome` (default, follows COSMIC light/dark theme with optional `>= 85%` load highlight), `Utilization`, and `Colored`.
- **Low idle overhead:** Per-PID `/proc` and GPU process scans run lazily only while the popup is open.

## Requirements

- Linux running the COSMIC desktop (`cosmic-panel` 1.12+)
- Rust toolchain (`rustc` >= 1.93, edition 2024)
- Standard Wayland / `libxkbcommon` / `pkg-config` development headers
- Optional: NVIDIA proprietary driver (`libnvidia-ml.so.1`) for full NVML GPU metrics

## Build & Install (User-Local)

```bash
git clone https://github.com/1cadumagalhaes/cosmic-stats.git
cd cosmic-stats
make install-local
```

This builds the stripped release binary and installs:
- `~/.local/bin/cosmic-stats-applet`
- `~/.local/share/applications/io.github.cadu.CosmicStats.desktop`
- `~/.local/share/icons/hicolor/{scalable,symbolic}/apps/io.github.cadu.CosmicStats*.svg`

Ensure `~/.local/bin` is in your graphical session's `PATH`, then add the applet via:

**COSMIC Settings → Desktop → Panel → Configure panel applets → Add applet → Cosmic Stats**

### Uninstall

```bash
make uninstall-local
```

## Development & Testing

```bash
make test           # Run the full unit & integration test suite
make clippy         # Run clippy with -D warnings
make fmt            # Format code with rustfmt
make run-panel-sim  # Launch standalone with simulated COSMIC panel env vars
```

Configuration is stored atomically in `~/.config/cosmic-stats/config.toml` (respecting `$XDG_CONFIG_HOME`). See [`DESIGN.md`](DESIGN.md) for architecture and widget geometry notes.

## License

MIT — see [`LICENSE`](LICENSE).
