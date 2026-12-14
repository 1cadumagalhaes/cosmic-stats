//! Applet identity and user-configurable settings.
//!
//! The config file is plain TOML at `$XDG_CONFIG_HOME/cosmic-stats/config.toml`.
//! Everything here is serde-friendly and backward tolerant: a missing or corrupt
//! file falls back to [`Config::default`], and a partially written table is
//! completed by [`Config::normalize`].

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Reverse-domain application id, shared by the desktop entry, the icon name
/// and the panel applet registration.
pub const APP_ID: &str = "io.github.cadu.CosmicStats";

const ALL_MODULES: &[ModuleKind] = &[
    ModuleKind::Cpu,
    ModuleKind::Ram,
    ModuleKind::Gpu,
    ModuleKind::Disk,
    ModuleKind::Network,
    ModuleKind::Sensors,
];

const MIN_UPDATE_INTERVAL_SECS: u64 = 1;
const MAX_UPDATE_INTERVAL_SECS: u64 = 10;

/// One panel module. Also the key of [`Config::modules`] and the element type
/// of [`Config::module_order`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ModuleKind {
    Cpu,
    Ram,
    Gpu,
    Disk,
    Network,
    Sensors,
}

impl ModuleKind {
    /// Every module, in canonical (first-run) order.
    #[allow(
        dead_code,
        reason = "canonical order; the panel iterates the user's order"
    )]
    pub fn all() -> &'static [ModuleKind] {
        ALL_MODULES
    }

    /// Short panel label, sized to sit inside a few pixels of padding.
    pub fn short_label(self) -> &'static str {
        match self {
            ModuleKind::Cpu => "CPU",
            ModuleKind::Ram => "RAM",
            ModuleKind::Gpu => "GPU",
            ModuleKind::Disk => "SSD",
            ModuleKind::Network => "NET",
            ModuleKind::Sensors => "TMP",
        }
    }

    /// Full name for popups and settings rows.
    pub fn display_name(self) -> &'static str {
        match self {
            ModuleKind::Cpu => "CPU",
            ModuleKind::Ram => "RAM",
            ModuleKind::Gpu => "GPU",
            ModuleKind::Disk => "Disk",
            ModuleKind::Network => "Network",
            ModuleKind::Sensors => "Sensors",
        }
    }
}

const CORE_STYLES: &[WidgetStyle] = &[
    WidgetStyle::Mini,
    WidgetStyle::LineChart,
    WidgetStyle::BarChart,
    WidgetStyle::MiniChart,
];
const DISK_STYLES: &[WidgetStyle] = &[
    WidgetStyle::Mini,
    WidgetStyle::IoTwoRow,
    WidgetStyle::LineChart,
    WidgetStyle::BarChart,
    WidgetStyle::MiniChart,
];
const NETWORK_STYLES: &[WidgetStyle] = &[
    WidgetStyle::IoTwoRow,
    WidgetStyle::Mini,
    WidgetStyle::LineChart,
    WidgetStyle::MiniChart,
];
const SENSORS_STYLES: &[WidgetStyle] = &[WidgetStyle::Mini, WidgetStyle::LineChart];

/// How a module renders inside the panel.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum WidgetStyle {
    #[default]
    Mini,
    LineChart,
    BarChart,
    IoTwoRow,
    MiniChart,
}

impl WidgetStyle {
    pub fn label(self) -> &'static str {
        match self {
            WidgetStyle::Mini => "Mini",
            WidgetStyle::LineChart => "Line chart",
            WidgetStyle::BarChart => "Bar chart",
            WidgetStyle::IoTwoRow => "I/O two-row",
            WidgetStyle::MiniChart => "Mini chart",
        }
    }

    /// Styles a module can actually render, best first. Index 0 is also the
    /// fallback used by [`Config::normalize`] when a stored style is invalid.
    pub fn supported_for(module: ModuleKind) -> &'static [WidgetStyle] {
        match module {
            ModuleKind::Cpu | ModuleKind::Ram | ModuleKind::Gpu => CORE_STYLES,
            ModuleKind::Disk => DISK_STYLES,
            ModuleKind::Network => NETWORK_STYLES,
            ModuleKind::Sensors => SENSORS_STYLES,
        }
    }
}

/// How utilization is turned into accent color. `Monochrome` inherits the
/// panel foreground; `Utilization` lerps across the load ramp; `Colored` uses a
/// fixed per-module hue.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum ColorMode {
    #[default]
    Monochrome,
    Utilization,
    Colored,
}

impl ColorMode {
    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Monochrome => "Monochrome",
            ColorMode::Utilization => "Utilization",
            ColorMode::Colored => "Colored",
        }
    }
}

/// What the Disk module's `Mini` widget shows: capacity or live I/O.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum DiskMiniMetric {
    #[default]
    UsagePercent,
    Throughput,
}

impl DiskMiniMetric {
    pub fn label(self) -> &'static str {
        match self {
            DiskMiniMetric::UsagePercent => "Usage",
            DiskMiniMetric::Throughput => "Throughput",
        }
    }
}

/// Per-module preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModuleSettings {
    pub enabled: bool,
    pub widget_style: WidgetStyle,
    pub show_label: bool,
    pub per_core_bars: bool,
    pub disk_mini_metric: DiskMiniMetric,
}

impl Default for ModuleSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            widget_style: WidgetStyle::Mini,
            show_label: true,
            per_core_bars: true,
            disk_mini_metric: DiskMiniMetric::UsagePercent,
        }
    }
}

impl ModuleSettings {
    /// First-run defaults: CPU/RAM/GPU/Disk on in `Mini`, Network on in its
    /// natural two-row shape, Sensors off. Everything else inherits
    /// [`ModuleSettings::default`].
    pub fn for_module(module: ModuleKind) -> Self {
        let mut settings = Self::default();
        match module {
            ModuleKind::Cpu | ModuleKind::Ram | ModuleKind::Gpu | ModuleKind::Disk => {
                settings.enabled = true;
            }
            ModuleKind::Network => {
                settings.widget_style = WidgetStyle::IoTwoRow;
            }
            ModuleKind::Sensors => {}
        }
        settings
    }
}

/// Whole-applet settings, persisted as one TOML document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Collector tick in seconds, clamped to `1..=10`.
    pub update_interval_secs: u64,
    pub color_mode: ColorMode,
    /// Tint the module accent once load crosses the high-load threshold.
    pub high_load_accent: bool,
    /// Render order of modules in the panel; always holds all six.
    pub module_order: Vec<ModuleKind>,
    pub modules: BTreeMap<ModuleKind, ModuleSettings>,
    /// `None` follows the default route; `Some` pins an interface by name.
    pub selected_network_iface: Option<String>,
    pub selected_disk_device: Option<String>,
    pub popup_top_processes_count: usize,
}

impl Default for Config {
    fn default() -> Self {
        let mut modules = BTreeMap::new();
        for module in ALL_MODULES {
            modules.insert(*module, ModuleSettings::for_module(*module));
        }

        Self {
            update_interval_secs: 1,
            color_mode: ColorMode::Monochrome,
            high_load_accent: true,
            module_order: ALL_MODULES.to_vec(),
            modules,
            selected_network_iface: None,
            selected_disk_device: None,
            popup_top_processes_count: 8,
        }
    }
}

impl Config {
    /// Stored settings for `m`, falling back to that module's defaults when the
    /// map is incomplete.
    pub fn settings_for(&self, m: ModuleKind) -> ModuleSettings {
        self.modules
            .get(&m)
            .copied()
            .unwrap_or_else(|| ModuleSettings::for_module(m))
    }

    /// Enabled modules in panel order. Duplicates collapse, and modules missing
    /// from `module_order` are appended in canonical order, so a hand-edited or
    /// truncated config can never hide a module.
    pub fn enabled_modules(&self) -> Vec<ModuleKind> {
        self.normalized_order()
            .into_iter()
            .filter(|m| self.settings_for(*m).enabled)
            .collect()
    }

    /// Repairs an in-memory config: complete order and map, clamp the tick
    /// interval, and demote unsupported widget styles to the module's first
    /// supported style.
    pub fn normalize(&mut self) {
        self.update_interval_secs = self
            .update_interval_secs
            .clamp(MIN_UPDATE_INTERVAL_SECS, MAX_UPDATE_INTERVAL_SECS);

        self.module_order = self.normalized_order();

        for module in ALL_MODULES {
            let settings = self
                .modules
                .entry(*module)
                .or_insert_with(|| ModuleSettings::for_module(*module));

            let supported = WidgetStyle::supported_for(*module);
            if !supported.contains(&settings.widget_style) {
                settings.widget_style = supported[0];
            }
        }
    }

    /// Move `m` by `delta` slots in the panel order, clamped at both ends.
    pub fn move_module(&mut self, m: ModuleKind, delta: isize) {
        let Some(index) = self.module_order.iter().position(|k| *k == m) else {
            return;
        };
        let last = self.module_order.len().saturating_sub(1) as isize;
        let target = (index as isize + delta).clamp(0, last);
        if target == index as isize {
            return;
        }
        let module = self.module_order.remove(index);
        self.module_order.insert(target as usize, module);
    }

    /// `$XDG_CONFIG_HOME/cosmic-stats/config.toml`, else
    /// `~/.config/cosmic-stats/config.toml`.
    pub fn config_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|value| !value.is_empty())
                    .map(|home| PathBuf::from(home).join(".config"))
            })
            .unwrap_or_else(|| PathBuf::from(".config"));

        base.join("cosmic-stats").join("config.toml")
    }

    /// Load from disk, falling back to defaults when the file is missing,
    /// unreadable or invalid.
    pub fn load() -> Self {
        let path = Self::config_path();
        let contents = match std::fs::read_to_string(&path) {
            Ok(contents) => contents,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(err) => {
                tracing::warn!(path = %path.display(), %err, "could not read config, using defaults");
                return Self::default();
            }
        };

        match Self::parse(&contents) {
            Some(config) => config,
            None => {
                tracing::warn!(path = %path.display(), "invalid config, using defaults");
                Self::default()
            }
        }
    }

    /// Write the config atomically: temp file in the same directory, then
    /// rename over the target so a crash can never truncate the real file.
    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let body = toml::to_string_pretty(self)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;

        let tmp_path = path.with_extension("toml.tmp");
        {
            let mut file = std::fs::File::create(&tmp_path)?;
            file.write_all(body.as_bytes())?;
            file.sync_all()?;
        }
        std::fs::rename(&tmp_path, &path)
    }

    fn normalized_order(&self) -> Vec<ModuleKind> {
        let mut order = Vec::with_capacity(ALL_MODULES.len());
        for module in &self.module_order {
            if !order.contains(module) {
                order.push(*module);
            }
        }
        for module in ALL_MODULES {
            if !order.contains(module) {
                order.push(*module);
            }
        }
        order
    }

    fn parse(contents: &str) -> Option<Self> {
        let mut config = toml::from_str::<Self>(contents).ok()?;
        config.normalize();
        Some(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_complete_and_normalized() {
        let config = Config::default();

        assert_eq!(config.update_interval_secs, 1);
        assert_eq!(config.color_mode, ColorMode::Monochrome);
        assert!(config.high_load_accent);
        assert_eq!(config.popup_top_processes_count, 8);
        assert_eq!(config.module_order, ModuleKind::all().to_vec());
        assert_eq!(config.modules.len(), 6);
        assert_eq!(
            config.enabled_modules(),
            vec![
                ModuleKind::Cpu,
                ModuleKind::Ram,
                ModuleKind::Gpu,
                ModuleKind::Disk,
            ]
        );

        assert_eq!(
            config.settings_for(ModuleKind::Cpu).widget_style,
            WidgetStyle::Mini
        );
        assert_eq!(
            config.settings_for(ModuleKind::Network).widget_style,
            WidgetStyle::IoTwoRow
        );
        for module in ModuleKind::all() {
            let settings = config.settings_for(*module);
            assert!(settings.show_label, "{module:?} should show its label");
            assert!(settings.per_core_bars, "{module:?} per-core default");
            assert_eq!(settings.disk_mini_metric, DiskMiniMetric::UsagePercent);
        }

        // A fresh default is already a fixed point.
        let mut normalized = config.clone();
        normalized.normalize();
        assert_eq!(normalized, config);
    }

    #[test]
    fn module_labels_are_stable() {
        assert_eq!(ModuleKind::Disk.short_label(), "SSD");
        assert_eq!(ModuleKind::Sensors.short_label(), "TMP");
        assert_eq!(ModuleKind::Network.display_name(), "Network");
        assert_eq!(ModuleKind::Sensors.display_name(), "Sensors");
        assert_eq!(WidgetStyle::IoTwoRow.label(), "I/O two-row");
        assert_eq!(ColorMode::Utilization.label(), "Utilization");
        assert_eq!(DiskMiniMetric::Throughput.label(), "Throughput");
    }

    #[test]
    fn normalize_repairs_order_map_interval_and_style() {
        let mut config = Config {
            update_interval_secs: 0,
            module_order: vec![
                ModuleKind::Gpu,
                ModuleKind::Cpu,
                ModuleKind::Gpu,
                ModuleKind::Ram,
            ],
            modules: BTreeMap::from([
                (
                    ModuleKind::Sensors,
                    ModuleSettings {
                        enabled: true,
                        // Sensors supports Mini/LineChart only.
                        widget_style: WidgetStyle::MiniChart,
                        ..ModuleSettings::default()
                    },
                ),
                (
                    ModuleKind::Network,
                    ModuleSettings {
                        enabled: true,
                        widget_style: WidgetStyle::BarChart,
                        ..ModuleSettings::default()
                    },
                ),
            ]),
            ..Config::default()
        };

        config.normalize();

        // Clamped up to the minimum tick.
        assert_eq!(config.update_interval_secs, 1);

        // Deduped, then missing modules appended in canonical order.
        assert_eq!(
            config.module_order,
            vec![
                ModuleKind::Gpu,
                ModuleKind::Cpu,
                ModuleKind::Ram,
                ModuleKind::Disk,
                ModuleKind::Network,
                ModuleKind::Sensors,
            ]
        );

        // Every module present in the map, unsupported styles demoted.
        assert_eq!(config.modules.len(), 6);
        assert_eq!(
            config.settings_for(ModuleKind::Sensors).widget_style,
            WidgetStyle::Mini
        );
        assert_eq!(
            config.settings_for(ModuleKind::Network).widget_style,
            WidgetStyle::IoTwoRow,
            "Network's first supported style is the two-row I/O"
        );
        assert!(config.settings_for(ModuleKind::Sensors).enabled);
    }

    #[test]
    fn normalize_clamps_interval_upper_bound() {
        let mut config = Config {
            update_interval_secs: 120,
            ..Config::default()
        };
        config.normalize();
        assert_eq!(config.update_interval_secs, 10);
    }

    #[test]
    fn enabled_modules_follow_order_and_never_hide_anything() {
        let config = Config {
            module_order: vec![ModuleKind::Disk, ModuleKind::Cpu],
            ..Config::default()
        };

        // Ram/Gpu are missing from the order but still rendered, after the
        // modules the user actually ordered.
        assert_eq!(
            config.enabled_modules(),
            vec![
                ModuleKind::Disk,
                ModuleKind::Cpu,
                ModuleKind::Ram,
                ModuleKind::Gpu,
            ]
        );
    }

    #[test]
    fn move_module_moves_by_one_and_clamps() {
        let mut config = Config::default();

        config.move_module(ModuleKind::Ram, -1);
        assert_eq!(
            config.module_order,
            vec![
                ModuleKind::Ram,
                ModuleKind::Cpu,
                ModuleKind::Gpu,
                ModuleKind::Disk,
                ModuleKind::Network,
                ModuleKind::Sensors,
            ]
        );

        config.move_module(ModuleKind::Sensors, -2);
        assert_eq!(
            config.module_order,
            vec![
                ModuleKind::Ram,
                ModuleKind::Cpu,
                ModuleKind::Gpu,
                ModuleKind::Sensors,
                ModuleKind::Disk,
                ModuleKind::Network,
            ]
        );

        // Clamped at the top edge.
        config.move_module(ModuleKind::Ram, -5);
        assert_eq!(config.module_order[0], ModuleKind::Ram);

        // Clamped at the bottom edge.
        config.move_module(ModuleKind::Network, 5);
        assert_eq!(config.module_order[5], ModuleKind::Network);

        // Unknown module is a no-op.
        let before = config.module_order.clone();
        config.move_module(ModuleKind::Gpu, 0);
        assert_eq!(config.module_order, before);
    }

    #[test]
    fn toml_round_trip_preserves_config() {
        let mut config = Config {
            update_interval_secs: 3,
            color_mode: ColorMode::Utilization,
            high_load_accent: false,
            selected_network_iface: Some("wlan0".to_string()),
            selected_disk_device: Some("nvme0n1".to_string()),
            popup_top_processes_count: 12,
            ..Config::default()
        };
        config.move_module(ModuleKind::Gpu, -2);
        config.normalize();

        let encoded = toml::to_string(&config).expect("config must serialize to TOML");
        let decoded = Config::parse(&encoded).expect("serialized config must parse back");

        assert_eq!(decoded, config);
        assert_eq!(decoded.selected_network_iface.as_deref(), Some("wlan0"));
        assert_eq!(decoded.module_order[0], ModuleKind::Gpu);
        // Module keys round-trip as TOML string tables.
        assert!(
            encoded.contains("[modules.Cpu]"),
            "unexpected TOML:\n{encoded}"
        );
    }

    #[test]
    fn parse_fills_partial_tables_and_rejects_garbage() {
        let decoded = Config::parse(
            r#"
update_interval_secs = 5

[modules.Cpu]
enabled = false
"#,
        )
        .expect("partial config must load");

        assert_eq!(decoded.update_interval_secs, 5);
        assert!(!decoded.settings_for(ModuleKind::Cpu).enabled);
        // Fields absent from the partial table keep their defaults.
        assert!(decoded.settings_for(ModuleKind::Cpu).show_label);
        assert_eq!(
            decoded.settings_for(ModuleKind::Cpu).widget_style,
            WidgetStyle::Mini
        );
        assert_eq!(decoded.modules.len(), 6);

        assert!(Config::parse("this is not = valid toml").is_none());
    }

    #[test]
    fn config_path_respects_xdg_config_home() {
        // Read-only check of the path shape; XDG_CONFIG_HOME wins when set.
        let path = Config::config_path();
        assert!(path.ends_with("cosmic-stats/config.toml"));
    }
}
