//! Popup dashboard and settings views (`356 px` wide, `exelban/stats`-inspired).
//!
//! All charts, donuts, segmented bars, and micro-icons are pure geometric SVGs
//! with explicit dimensions; every label and value is native
//! `cosmic::widget::text`.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::LazyLock;

use cosmic::iced::alignment::{Horizontal, Vertical};
use cosmic::iced::widget::{button, container, scrollable, space, stack};
use cosmic::iced::{Background, Border, Color, Font, Length, Padding};
use cosmic::theme::Container as ContainerClass;
use cosmic::theme::iced::Button as IcedButtonClass;
use cosmic::widget::{self, Column, Row, text};
use cosmic::{Element, Theme};

use crate::config::{ColorMode, Config, DiskMiniMetric, ModuleKind, WidgetStyle};
use crate::format::{
    format_bytes_iec, format_freq_mhz, format_pct, format_pct_1dp, format_power_w, format_rate_si,
    format_rpm, format_temp, format_uptime, truncate_name,
};
use crate::message::{Message, PopupView};
use crate::metrics::types::{DiskMount, MetricsSnapshot, PhysicalDisk, SensorKind, SensorReading};
use crate::ui::svg_charts::{
    arrow_icon_svg, bar_chart_svg, donut_chart_svg, dual_rate_chart_svg, line_chart_svg,
    segmented_bar_svg,
};
use crate::ui::theme::UiPalette;

const POPUP_WIDTH: f32 = 356.0;
/// Width that fits inside [`POPUP_WIDTH`] after the page padding (10 px each
/// side) and the card padding (10 px each side), with a couple of px of slack.
const CARD_INNER_WIDTH: f32 = 312.0;
const DONUT_SIZE: f32 = 76.0;

/// Smallest outer popup height worth showing; the window grows past its
/// content up to the output's available height.
pub const POPUP_MIN_HEIGHT: f32 = 200.0;
/// Height budget used before the compositor reports the output's logical size.
const POPUP_FALLBACK_MAX_HEIGHT: f32 = 800.0;
/// libcosmic's `Context::popup_container` caps its autosize container at 1000
/// logical px, so the popup window cannot show more than this anyway.
const POPUP_WINDOW_MAX_HEIGHT: f32 = 1000.0;
/// Space outside the scrollable body: the tab header (`10 + 4` padding and a
/// 22 px row), the 6 px column gap, the 1 px popup border and a little slack.
const POPUP_CHROME_HEIGHT: f32 = 56.0;
/// The panel bar's own padding (cosmic-panel defaults to 4 px on each side).
const PANEL_BAR_PADDING: f32 = 8.0;
/// Gap between the panel and the popup (libcosmic offsets popups by 4 px) plus
/// slack for rounded corners and shadows.
const POPUP_OUTER_MARGIN: f32 = 12.0;
/// Smallest scrollable body viewport that still shows a useful slice of content.
const POPUP_MIN_BODY_HEIGHT: f32 = POPUP_MIN_HEIGHT - POPUP_CHROME_HEIGHT;

/// Height split for a popup opened on an output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopupHeightBudget {
    /// Outer window height cap (also handed to the Wayland positioner).
    pub max_window_height: f32,
    /// Scrollable body height cap, leaving room for the popup chrome.
    pub max_body_height: f32,
}

/// Height the panel bar and popup margin leave unavailable to a popup on the
/// applet's output. A vertical (left/right) panel consumes width, not height,
/// so only the outer margin is reserved on that axis.
#[must_use]
pub fn panel_reserve_height(
    is_horizontal: bool,
    applet_icon_size: f32,
    applet_padding: f32,
) -> f32 {
    let clamp_nonnegative = |value: f32| {
        if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        }
    };
    let icon = clamp_nonnegative(applet_icon_size);
    let padding = clamp_nonnegative(applet_padding);
    let panel = if is_horizontal {
        icon + 2.0 * padding + PANEL_BAR_PADDING
    } else {
        0.0
    };
    panel + POPUP_OUTER_MARGIN
}

/// Derives the popup body and window height caps from the output's logical
/// height (when known) minus the panel reserve, so the body only scrolls when
/// its content genuinely exceeds what the output can show.
#[must_use]
pub fn popup_height_budget(
    output_logical_height: Option<f32>,
    panel_reserve: f32,
) -> PopupHeightBudget {
    let max_window_height = match output_logical_height {
        Some(height) if height.is_finite() && height > 0.0 => {
            let reserve = if panel_reserve.is_finite() {
                panel_reserve.max(0.0)
            } else {
                0.0
            };
            (height - reserve).clamp(POPUP_MIN_HEIGHT, POPUP_WINDOW_MAX_HEIGHT)
        }
        _ => POPUP_FALLBACK_MAX_HEIGHT,
    };
    let max_body_height = (max_window_height - POPUP_CHROME_HEIGHT).max(POPUP_MIN_BODY_HEIGHT);
    PopupHeightBudget {
        max_window_height,
        max_body_height,
    }
}

/// Logical height of a Wayland output from the primitives exposed by
/// `OutputInfo`: the compositor-provided logical size when present, otherwise
/// the current mode's physical height scaled down by the output scale factor.
#[must_use]
pub fn output_logical_height(
    logical_size: Option<(i32, i32)>,
    current_mode_physical: Option<(i32, i32)>,
    scale_factor: i32,
) -> Option<f32> {
    if let Some((width, height)) = logical_size
        && width > 0
        && height > 0
    {
        return Some(height as f32);
    }
    let (_, height) = current_mode_physical?;
    if height <= 0 {
        return None;
    }
    let scale = if scale_factor > 0 {
        scale_factor as f32
    } else {
        1.0
    };
    let logical = height as f32 / scale;
    (logical.is_finite() && logical > 0.0).then_some(logical)
}

/// Whether an output event belongs to the output this applet's panel is on.
/// `COSMIC_PANEL_OUTPUT` is set by cosmic-panel when spawning the applet; when
/// it is unknown (manual launch, other shells) any output is accepted.
#[must_use]
pub fn output_matches_applet(output_name: Option<&str>, applet_output: &str) -> bool {
    applet_output.is_empty() || output_name == Some(applet_output)
}

/// Id of the popup's scrollable, so switching tab can snap it back to the top.
pub fn popup_scroll_id() -> cosmic::widget::Id {
    static ID: LazyLock<cosmic::widget::Id> =
        LazyLock::new(|| cosmic::widget::Id::new("cosmic-stats-popup-scroll"));
    ID.clone()
}

/// Local UI state owned by the applet and passed into [`view_popup`].
#[derive(Debug, Clone, Default)]
pub struct PopupUiState {
    pub expanded_sensors: BTreeSet<String>,
}

/// Render the popup window content for the active module tab or settings page.
#[must_use]
pub fn view_popup<'a>(
    snapshot: &'a MetricsSnapshot,
    config: &'a Config,
    ui_state: &'a PopupUiState,
    active_view: PopupView,
    has_system_monitor: bool,
    max_body_height: f32,
    theme: &Theme,
) -> Element<'a, Message> {
    let palette = UiPalette::from_theme(theme, config.color_mode, config.high_load_accent);

    let header = view_header(config, active_view, &palette);
    let body = match active_view {
        PopupView::Module(ModuleKind::Cpu) => view_cpu(snapshot, config, &palette),
        PopupView::Module(ModuleKind::Ram) => view_ram(snapshot, config, &palette),
        PopupView::Module(ModuleKind::Gpu) => view_gpu(snapshot, &palette),
        PopupView::Module(ModuleKind::Disk) => view_disk(snapshot, config, &palette),
        PopupView::Module(ModuleKind::Network) => view_network(snapshot, config, &palette),
        PopupView::Module(ModuleKind::Sensors) => view_sensors(snapshot, ui_state, &palette),
        PopupView::Settings => view_settings(config, has_system_monitor, &palette),
    };

    let scrolled = container(
        scrollable(
            container(body)
                .width(Length::Fill)
                .padding(Padding::from([2, 10, 10, 10])),
        )
        .id(popup_scroll_id())
        .width(Length::Fill),
    )
    .max_height(max_body_height)
    .width(Length::Fill);

    container(Column::new().spacing(6).push(header).push(scrolled))
        .width(Length::Fixed(POPUP_WIDTH))
        .into()
}

fn view_header<'a>(
    config: &'a Config,
    active_view: PopupView,
    palette: &UiPalette,
) -> Element<'a, Message> {
    const TABS: [(ModuleKind, &str); 6] = [
        (ModuleKind::Cpu, "CPU"),
        (ModuleKind::Ram, "RAM"),
        (ModuleKind::Gpu, "GPU"),
        (ModuleKind::Disk, "Disk"),
        (ModuleKind::Network, "Net"),
        (ModuleKind::Sensors, "Sens"),
    ];

    let mut tabs_row = Row::new().spacing(3).align_y(Vertical::Center);
    for (module, label) in TABS {
        let is_selected = active_view == PopupView::Module(module);
        let is_enabled = config.settings_for(module).enabled;
        let text_color = if is_selected || is_enabled {
            palette.fg
        } else {
            palette.fg_muted
        };
        let accent = palette.popup_primary_color(module, 50.0);

        tabs_row = tabs_row.push(pill_button(
            text(label).size(11.0).class(text_color),
            Message::SelectPopupView(PopupView::Module(module)),
            palette,
            is_selected,
            Some(accent),
            Padding::from([4, 7]),
        ));
    }

    let settings_active = active_view == PopupView::Settings;
    let gear_color = if settings_active {
        palette.accent
    } else {
        palette.fg_muted
    };
    let gear_btn = pill_button(
        svg_widget(gear_icon_svg(14.0, gear_color), 14.0, 14.0),
        Message::SelectPopupView(PopupView::Settings),
        palette,
        settings_active,
        Some(palette.accent),
        Padding::from([4, 6]),
    );

    container(
        Row::new()
            .width(Length::Fill)
            .align_y(Vertical::Center)
            .push(tabs_row)
            .push(space::horizontal())
            .push(gear_btn),
    )
    .padding(Padding::from([10, 10, 4, 10]))
    .into()
}

fn view_cpu<'a>(
    snapshot: &'a MetricsSnapshot,
    config: &'a Config,
    palette: &UiPalette,
) -> Element<'a, Message> {
    let cpu = &snapshot.cpu;
    let primary = palette.popup_primary_color(ModuleKind::Cpu, cpu.usage_pct);
    let sys_color = palette.popup_secondary_color(ModuleKind::Cpu);

    // 1. Dashboard card
    let donut = donut_with_center(
        cpu.usage_pct,
        primary,
        palette.track_bg,
        Some((cpu.system_pct, sys_color)),
        format_pct(cpu.usage_pct),
        "CPU",
        palette,
    );

    let temp_str = cpu
        .temp_c
        .map(format_temp)
        .unwrap_or_else(|| "--".to_string());
    let model_caption = if cpu.model.is_empty() {
        "Processor".to_string()
    } else {
        truncate_name(&cpu.model, 32)
    };

    let right_col = Column::new()
        .spacing(4)
        .width(Length::Fill)
        .push(text(model_caption).size(10.5).class(palette.fg_muted))
        .push(kv_row("Temp", temp_str, palette))
        .push(kv_row("Clock", format_freq_mhz(cpu.freq_mhz), palette))
        .push(kv_row(
            "Uptime",
            format_uptime(snapshot.uptime_secs),
            palette,
        ));

    let dashboard = card(
        Row::new()
            .spacing(12)
            .align_y(Vertical::Center)
            .push(donut)
            .push(right_col),
        palette,
    );

    // 2. History + Per-core bars card
    let hist = cpu.history.as_vec();
    let sys_hist = cpu.system_history.as_vec();
    let line_svg = line_chart_svg(
        &hist,
        100.0,
        CARD_INNER_WIDTH,
        68.0,
        primary,
        0.22,
        Some(palette.card_border),
        Some((&sys_hist, sys_color)),
    );

    let mut history_col = Column::new()
        .spacing(6)
        .push(
            Row::new()
                .width(Length::Fill)
                .align_y(Vertical::Center)
                .push(section_title("History", palette))
                .push(space::horizontal())
                .push(legend_dot("User", primary, palette))
                .push(space::horizontal().width(8))
                .push(legend_dot("Sys", sys_color, palette)),
        )
        .push(svg_widget(line_svg, CARD_INNER_WIDTH, 68.0));

    if !cpu.per_core_pct.is_empty() {
        let bars_svg = bar_chart_svg(
            &cpu.per_core_pct,
            CARD_INNER_WIDTH,
            46.0,
            primary,
            palette.track_bg,
            Some(palette.card_border),
        );
        history_col = history_col
            .push(
                text(format!("Cores ({})", cpu.per_core_pct.len()))
                    .size(10.5)
                    .class(palette.fg_muted),
            )
            .push(svg_widget(bars_svg, CARD_INNER_WIDTH, 46.0));
    }
    let history_card = card(history_col, palette);

    // 3. Details + Load average card
    let load_chips = Row::new()
        .spacing(6)
        .width(Length::Fill)
        .push(load_chip("1m", cpu.load_avg[0], palette))
        .push(load_chip("5m", cpu.load_avg[1], palette))
        .push(load_chip("15m", cpu.load_avg[2], palette));

    let details_card = card(
        Column::new()
            .spacing(5)
            .push(section_title("Breakdown", palette))
            .push(kv_dot_row(
                "User",
                format_pct_1dp(cpu.user_pct),
                primary,
                palette,
            ))
            .push(kv_dot_row(
                "System",
                format_pct_1dp(cpu.system_pct),
                sys_color,
                palette,
            ))
            .push(kv_dot_row(
                "IO Wait",
                format_pct_1dp(cpu.iowait_pct),
                palette.warn_color(),
                palette,
            ))
            .push(kv_dot_row(
                "Idle",
                format_pct_1dp(cpu.idle_pct),
                palette.fg_muted,
                palette,
            ))
            .push(text("Load Average").size(10.5).class(palette.fg_muted))
            .push(load_chips),
        palette,
    );

    // 4. Top Processes card
    let mut procs: Vec<_> = snapshot.processes.iter().collect();
    procs.sort_by(|a, b| b.cpu_pct.total_cmp(&a.cpu_pct));
    let limit = config.popup_top_processes_count.max(1);

    let mut proc_col = Column::new()
        .spacing(4)
        .push(section_title("Top Processes", palette));
    if procs.is_empty() {
        proc_col = proc_col.push(muted_empty("No process samples yet", palette));
    } else {
        for proc_entry in procs.into_iter().take(limit) {
            proc_col = proc_col.push(kv_row_owned(
                truncate_name(&proc_entry.name, 26),
                format_pct_1dp(proc_entry.cpu_pct),
                palette,
            ));
        }
    }
    let proc_card = card(proc_col, palette);

    Column::new()
        .spacing(8)
        .push(dashboard)
        .push(history_card)
        .push(details_card)
        .push(proc_card)
        .into()
}

fn view_ram<'a>(
    snapshot: &'a MetricsSnapshot,
    config: &'a Config,
    palette: &UiPalette,
) -> Element<'a, Message> {
    let mem = &snapshot.memory;
    let primary = palette.popup_primary_color(ModuleKind::Ram, mem.usage_pct);
    let cache_color = palette.warn_color();
    let swap_color = palette.popup_secondary_color(ModuleKind::Ram);

    let total_f = mem.total_bytes.max(1) as f32;
    let app_pct = ((mem.app_bytes as f32 / total_f) * 100.0).clamp(0.0, 100.0);
    let cached_pct = ((mem.cached_bytes as f32 / total_f) * 100.0).clamp(0.0, 100.0);

    // 1. Dashboard card
    let donut = donut_with_center(
        mem.usage_pct,
        primary,
        palette.track_bg,
        Some((cached_pct.min(mem.usage_pct), cache_color)),
        format_pct(mem.usage_pct),
        "RAM",
        palette,
    );

    let swap_str = if mem.swap_total_bytes == 0 {
        "Disabled".to_string()
    } else {
        format!(
            "{} / {}",
            format_bytes_iec(mem.swap_used_bytes),
            format_bytes_iec(mem.swap_total_bytes)
        )
    };

    let mut right_col = Column::new()
        .spacing(4)
        .width(Length::Fill)
        .push(kv_row(
            "Used",
            format!(
                "{} / {}",
                format_bytes_iec(mem.used_bytes),
                format_bytes_iec(mem.total_bytes)
            ),
            palette,
        ))
        .push(kv_row("Swap", swap_str, palette));

    if let Some(psi) = mem.pressure_some_avg10 {
        right_col = right_col.push(kv_row("Pressure", format!("{psi:.1}% avg10"), palette));
    }

    let dashboard = card(
        Row::new()
            .spacing(12)
            .align_y(Vertical::Center)
            .push(donut)
            .push(right_col),
        palette,
    );

    // 2. History card
    let hist = mem.history.as_vec();
    let swap_hist = mem.swap_history.as_vec();
    let line_svg = line_chart_svg(
        &hist,
        100.0,
        CARD_INNER_WIDTH,
        68.0,
        primary,
        0.22,
        Some(palette.card_border),
        Some((&swap_hist, swap_color)),
    );
    let history_card = card(
        Column::new()
            .spacing(6)
            .push(
                Row::new()
                    .width(Length::Fill)
                    .align_y(Vertical::Center)
                    .push(section_title("History", palette))
                    .push(space::horizontal())
                    .push(legend_dot("RAM", primary, palette))
                    .push(space::horizontal().width(8))
                    .push(legend_dot("Swap", swap_color, palette)),
            )
            .push(svg_widget(line_svg, CARD_INNER_WIDTH, 68.0)),
        palette,
    );

    // 3. Details card
    let seg_svg = segmented_bar_svg(
        &[(app_pct, primary), (cached_pct, cache_color)],
        CARD_INNER_WIDTH,
        10.0,
        palette.track_bg,
    );

    let mut details_col = Column::new()
        .spacing(5)
        .push(section_title("Memory Breakdown", palette))
        .push(svg_widget(seg_svg, CARD_INNER_WIDTH, 10.0))
        .push(kv_row("Used", format_bytes_iec(mem.used_bytes), palette))
        .push(kv_dot_row(
            "App",
            format_bytes_iec(mem.app_bytes),
            primary,
            palette,
        ))
        .push(kv_dot_row(
            "Cache",
            format_bytes_iec(mem.cached_bytes),
            cache_color,
            palette,
        ))
        .push(kv_row(
            "Available",
            format_bytes_iec(mem.available_bytes),
            palette,
        ))
        .push(kv_dot_row(
            "Swap",
            if mem.swap_total_bytes == 0 {
                "Disabled".to_string()
            } else {
                format!(
                    "{} / {}",
                    format_bytes_iec(mem.swap_used_bytes),
                    format_bytes_iec(mem.swap_total_bytes)
                )
            },
            swap_color,
            palette,
        ));

    if let Some(zram) = mem.zram_used_bytes {
        details_col = details_col.push(kv_row("zram", format_bytes_iec(zram), palette));
    }
    let details_card = card(details_col, palette);

    // 4. Top Processes by RSS
    let mut procs: Vec<_> = snapshot.processes.iter().collect();
    procs.sort_by_key(|a| std::cmp::Reverse(a.mem_bytes));
    let limit = config.popup_top_processes_count.max(1);

    let mut proc_col = Column::new()
        .spacing(4)
        .push(section_title("Top Processes", palette));
    if procs.is_empty() {
        proc_col = proc_col.push(muted_empty("No process samples yet", palette));
    } else {
        for proc_entry in procs.into_iter().take(limit) {
            proc_col = proc_col.push(kv_row_owned(
                truncate_name(&proc_entry.name, 24),
                format_bytes_iec(proc_entry.mem_bytes),
                palette,
            ));
        }
    }
    let proc_card = card(proc_col, palette);

    Column::new()
        .spacing(8)
        .push(dashboard)
        .push(history_card)
        .push(details_card)
        .push(proc_card)
        .into()
}

fn view_gpu<'a>(snapshot: &'a MetricsSnapshot, palette: &UiPalette) -> Element<'a, Message> {
    let gpu = &snapshot.gpu;
    if !gpu.available {
        return card(
            Column::new()
                .spacing(6)
                .push(section_title("No Supported GPU Detected", palette))
                .push(
                    text("No NVIDIA (NVML) or AMD DRM GPU telemetry device was found on this system.")
                        .size(11.5)
                        .class(palette.fg_muted),
                ),
            palette,
        );
    }

    let primary = palette.popup_primary_color(ModuleKind::Gpu, gpu.usage_pct);
    let vram_color = palette.popup_secondary_color(ModuleKind::Gpu);

    // 1. Dashboard card
    let donut = donut_with_center(
        gpu.usage_pct,
        primary,
        palette.track_bg,
        None,
        format_pct(gpu.usage_pct),
        "GPU",
        palette,
    );

    let gpu_title = if gpu.name.is_empty() {
        "GPU".to_string()
    } else {
        truncate_name(&gpu.name, 22)
    };
    let backend_badge = if gpu.backend.is_empty() {
        "GPU"
    } else {
        gpu.backend.as_str()
    };

    let right_col = Column::new()
        .spacing(4)
        .width(Length::Fill)
        .push(
            Row::new()
                .width(Length::Fill)
                .align_y(Vertical::Center)
                .push(text(gpu_title).size(11.0).class(palette.fg))
                .push(space::horizontal())
                .push(badge(backend_badge, primary, palette)),
        )
        .push(kv_row(
            "VRAM",
            format!(
                "{} / {}",
                format_bytes_iec(gpu.mem_used_bytes),
                format_bytes_iec(gpu.mem_total_bytes)
            ),
            palette,
        ))
        .push(kv_row(
            "Temp",
            gpu.temp_c.map(format_temp).unwrap_or_else(|| "--".into()),
            palette,
        ))
        .push(kv_row(
            "Power",
            gpu.power_w
                .map(format_power_w)
                .unwrap_or_else(|| "--".into()),
            palette,
        ));

    let dashboard = card(
        Row::new()
            .spacing(12)
            .align_y(Vertical::Center)
            .push(donut)
            .push(right_col),
        palette,
    );

    // 2. History card
    let util_hist = gpu.history.as_vec();
    let vram_hist = gpu.mem_history.as_vec();
    let util_svg = line_chart_svg(
        &util_hist,
        100.0,
        CARD_INNER_WIDTH,
        64.0,
        primary,
        0.22,
        Some(palette.card_border),
        None,
    );
    let vram_svg = line_chart_svg(
        &vram_hist,
        100.0,
        CARD_INNER_WIDTH,
        44.0,
        vram_color,
        0.20,
        Some(palette.card_border),
        None,
    );

    let history_card = card(
        Column::new()
            .spacing(5)
            .push(section_title("GPU Utilization", palette))
            .push(svg_widget(util_svg, CARD_INNER_WIDTH, 64.0))
            .push(text("VRAM Utilization").size(10.5).class(palette.fg_muted))
            .push(svg_widget(vram_svg, CARD_INNER_WIDTH, 44.0)),
        palette,
    );

    // 3. Details card
    let vram_bar = segmented_bar_svg(
        &[(gpu.mem_usage_pct, vram_color)],
        CARD_INNER_WIDTH,
        10.0,
        palette.track_bg,
    );
    let power_detail = match (gpu.power_w, gpu.power_limit_w) {
        (Some(w), Some(limit)) => format!("{} / {}", format_power_w(w), format_power_w(limit)),
        (Some(w), None) => format_power_w(w),
        _ => "--".to_string(),
    };

    let mut details_col = Column::new()
        .spacing(5)
        .push(section_title("Details", palette))
        .push(svg_widget(vram_bar, CARD_INNER_WIDTH, 10.0))
        .push(kv_row(
            "Utilization",
            format_pct_1dp(gpu.usage_pct),
            palette,
        ))
        .push(kv_row(
            "VRAM",
            format!(
                "{} ({})",
                format_bytes_iec(gpu.mem_used_bytes),
                format_pct_1dp(gpu.mem_usage_pct)
            ),
            palette,
        ))
        .push(kv_row(
            "Temperature",
            gpu.temp_c.map(format_temp).unwrap_or_else(|| "--".into()),
            palette,
        ))
        .push(kv_row("Power", power_detail, palette))
        .push(kv_row(
            "Fan",
            gpu.fan_pct.map(format_pct).unwrap_or_else(|| "--".into()),
            palette,
        ))
        .push(kv_row("Core Clock", format_freq_mhz(gpu.freq_mhz), palette));

    if let Some(mem_mhz) = gpu.mem_freq_mhz {
        details_col = details_col.push(kv_row("Mem Clock", format_freq_mhz(mem_mhz), palette));
    }
    let details_card = card(details_col, palette);

    // 4. GPU Processes card
    let mut proc_col = Column::new()
        .spacing(4)
        .push(section_title("Top GPU Processes", palette));
    if gpu.processes.is_empty() {
        proc_col = proc_col.push(muted_empty("No active GPU processes", palette));
    } else {
        for proc_entry in gpu.processes.iter().take(8) {
            proc_col = proc_col.push(kv_row_owned(
                truncate_name(&proc_entry.name, 24),
                format_bytes_iec(proc_entry.vram_bytes),
                palette,
            ));
        }
    }
    let proc_card = card(proc_col, palette);

    Column::new()
        .spacing(8)
        .push(dashboard)
        .push(history_card)
        .push(details_card)
        .push(proc_card)
        .into()
}

fn view_disk<'a>(
    snapshot: &'a MetricsSnapshot,
    config: &'a Config,
    palette: &UiPalette,
) -> Element<'a, Message> {
    let disk = &snapshot.disk;
    let primary = palette.popup_primary_color(ModuleKind::Disk, disk.usage_pct);
    let write_color = palette.popup_secondary_color(ModuleKind::Disk);
    let read_color = palette.popup_primary_color(ModuleKind::Cpu, 30.0);

    // 1. Dashboard card
    let donut = donut_with_center(
        disk.usage_pct,
        primary,
        palette.track_bg,
        None,
        format_pct(disk.usage_pct),
        "DISK",
        palette,
    );

    let right_col = Column::new()
        .spacing(4)
        .width(Length::Fill)
        .push(kv_dot_row(
            "Read/s",
            format_rate_si(disk.read_bps),
            read_color,
            palette,
        ))
        .push(kv_dot_row(
            "Write/s",
            format_rate_si(disk.write_bps),
            write_color,
            palette,
        ))
        .push(kv_row(
            "Total Read",
            format_bytes_iec(disk.total_read_bytes),
            palette,
        ))
        .push(kv_row(
            "Total Written",
            format_bytes_iec(disk.total_write_bytes),
            palette,
        ));

    let dashboard = card(
        Row::new()
            .spacing(12)
            .align_y(Vertical::Center)
            .push(donut)
            .push(right_col),
        palette,
    );

    // 2. Mirrored I/O History card
    let reads = disk.read_history.as_vec();
    let writes = disk.write_history.as_vec();
    let io_svg = dual_rate_chart_svg(
        &reads,
        &writes,
        CARD_INNER_WIDTH,
        68.0,
        read_color,
        write_color,
        Some(palette.card_border),
    );
    let history_card = card(
        Column::new()
            .spacing(6)
            .push(
                Row::new()
                    .width(Length::Fill)
                    .align_y(Vertical::Center)
                    .push(section_title("Throughput", palette))
                    .push(space::horizontal())
                    .push(legend_dot("Read", read_color, palette))
                    .push(space::horizontal().width(8))
                    .push(legend_dot("Write", write_color, palette)),
            )
            .push(svg_widget(io_svg, CARD_INNER_WIDTH, 68.0)),
        palette,
    );

    // 3. Mounts & Physical Drives
    let mut storage_col = Column::new()
        .spacing(8)
        .push(section_title("Filesystems", palette));

    if disk.mounts.is_empty() {
        storage_col = storage_col.push(muted_empty("No mounted filesystems detected", palette));
    } else {
        for mount in &disk.mounts {
            storage_col = storage_col.push(view_disk_mount(mount, primary, palette));
        }
    }

    if !disk.devices.is_empty() {
        storage_col = storage_col.push(section_title("Physical Drives", palette));
        for dev in &disk.devices {
            storage_col = storage_col.push(view_physical_disk(dev, palette));
        }
    }
    let storage_card = card(storage_col, palette);

    // 4. Top Disk I/O Processes
    let limit = config.popup_top_processes_count.max(1);
    let mut io_procs: Vec<_> = disk.io_processes.iter().collect();
    io_procs.sort_by(|a, b| (b.read_bps + b.write_bps).total_cmp(&(a.read_bps + a.write_bps)));

    let mut proc_col = Column::new()
        .spacing(4)
        .push(section_title("Disk I/O Processes", palette));
    if io_procs.is_empty() {
        proc_col = proc_col.push(muted_empty("No active disk I/O processes", palette));
    } else {
        for p in io_procs.into_iter().take(limit) {
            proc_col = proc_col.push(kv_row_owned(
                truncate_name(&p.name, 18),
                format!(
                    "R {} · W {}",
                    format_rate_si(p.read_bps),
                    format_rate_si(p.write_bps)
                ),
                palette,
            ));
        }
    }
    if disk.io_processes_restricted {
        proc_col = proc_col.push(
            text("Note: /proc/[pid]/io is restricted for other users' processes.")
                .size(10.0)
                .class(palette.fg_muted),
        );
    }
    let proc_card = card(proc_col, palette);

    Column::new()
        .spacing(8)
        .push(dashboard)
        .push(history_card)
        .push(storage_card)
        .push(proc_card)
        .into()
}

fn view_disk_mount<'a>(
    mount: &'a DiskMount,
    color: Color,
    palette: &UiPalette,
) -> Element<'a, Message> {
    let seg_svg = segmented_bar_svg(
        &[(mount.usage_pct, color)],
        CARD_INNER_WIDTH,
        8.0,
        palette.track_bg,
    );
    Column::new()
        .spacing(3)
        .push(
            Row::new()
                .width(Length::Fill)
                .align_y(Vertical::Center)
                .push(
                    text(truncate_name(&mount.mount_point, 24))
                        .size(11.5)
                        .class(palette.fg),
                )
                .push(space::horizontal())
                .push(badge(&mount.fs_type, palette.fg_muted, palette)),
        )
        .push(svg_widget(seg_svg, CARD_INNER_WIDTH, 8.0))
        .push(
            Row::new()
                .width(Length::Fill)
                .push(
                    text(format!(
                        "{} / {} ({} free)",
                        format_bytes_iec(mount.used_bytes),
                        format_bytes_iec(mount.total_bytes),
                        format_bytes_iec(mount.available_bytes),
                    ))
                    .size(10.5)
                    .font(Font::MONOSPACE)
                    .class(palette.fg_muted),
                )
                .push(space::horizontal())
                .push(
                    text(format_pct(mount.usage_pct))
                        .size(10.5)
                        .font(Font::MONOSPACE)
                        .class(palette.fg),
                ),
        )
        .into()
}

fn view_physical_disk<'a>(dev: &'a PhysicalDisk, palette: &UiPalette) -> Element<'a, Message> {
    let title = if dev.model.is_empty() {
        dev.name.clone()
    } else {
        format!("{} ({})", truncate_name(&dev.model, 22), dev.name)
    };
    let temp = dev
        .temp_c
        .map(format_temp)
        .unwrap_or_else(|| "--".to_string());

    // Two lines, each with one job: what the drive is on top, how busy it is
    // below. A single row of model + rates overflowed the card at any realistic
    // NVMe model name.
    Column::new()
        .spacing(2)
        .width(Length::Fill)
        .push(
            Row::new()
                .width(Length::Fill)
                .align_y(Vertical::Center)
                .push(text(title).size(11.0).width(Length::Fill).class(palette.fg))
                .push(badge_owned(temp, palette.fg_muted, palette)),
        )
        .push(
            text(format!(
                "R {}  ·  W {}",
                format_rate_si(dev.read_bps),
                format_rate_si(dev.write_bps)
            ))
            .size(10.0)
            .font(Font::MONOSPACE)
            .class(palette.fg_muted),
        )
        .into()
}

fn view_network<'a>(
    snapshot: &'a MetricsSnapshot,
    config: &'a Config,
    palette: &UiPalette,
) -> Element<'a, Message> {
    let net = &snapshot.network;
    let down_color = palette.popup_primary_color(ModuleKind::Network, 40.0);
    let up_color = palette.popup_secondary_color(ModuleKind::Network);

    let active_iface = net
        .selected
        .as_deref()
        .and_then(|name| net.interfaces.iter().find(|i| i.name == name))
        .or_else(|| net.interfaces.first());

    let status_badge_label = match active_iface {
        Some(iface) if iface.is_up => format!("{} · UP", iface.name),
        Some(iface) => format!("{} · DOWN", iface.name),
        None => "No interface".to_string(),
    };
    let status_color = match active_iface {
        Some(iface) if iface.is_up => palette.ok_color(),
        _ => palette.fg_muted,
    };

    // 1. Dashboard card
    let down_block = Column::new()
        .spacing(2)
        .width(Length::FillPortion(1))
        .push(
            Row::new()
                .spacing(4)
                .align_y(Vertical::Center)
                .push(svg_widget(
                    arrow_icon_svg(false, 11.0, down_color),
                    11.0,
                    11.0,
                ))
                .push(text("Download").size(10.5).class(palette.fg_muted)),
        )
        .push(
            text(format_rate_si(net.rx_bps))
                .size(16.0)
                .font(Font::MONOSPACE)
                .class(down_color),
        )
        .push(
            text(format!("Peak {}", format_rate_si(net.peak_rx_bps)))
                .size(10.0)
                .font(Font::MONOSPACE)
                .class(palette.fg_muted),
        );

    let up_block = Column::new()
        .spacing(2)
        .width(Length::FillPortion(1))
        .push(
            Row::new()
                .spacing(4)
                .align_y(Vertical::Center)
                .push(svg_widget(arrow_icon_svg(true, 11.0, up_color), 11.0, 11.0))
                .push(text("Upload").size(10.5).class(palette.fg_muted)),
        )
        .push(
            text(format_rate_si(net.tx_bps))
                .size(16.0)
                .font(Font::MONOSPACE)
                .class(up_color),
        )
        .push(
            text(format!("Peak {}", format_rate_si(net.peak_tx_bps)))
                .size(10.0)
                .font(Font::MONOSPACE)
                .class(palette.fg_muted),
        );

    let dashboard = card(
        Column::new()
            .spacing(8)
            .push(
                Row::new()
                    .width(Length::Fill)
                    .align_y(Vertical::Center)
                    .push(section_title("Throughput", palette))
                    .push(space::horizontal())
                    .push(badge_owned(status_badge_label, status_color, palette)),
            )
            .push(Row::new().spacing(10).push(down_block).push(up_block)),
        palette,
    );

    // 2. Mirrored History card
    let tx_hist = net.tx_history.as_vec();
    let rx_hist = net.rx_history.as_vec();
    let chart_svg = dual_rate_chart_svg(
        &tx_hist,
        &rx_hist,
        CARD_INNER_WIDTH,
        72.0,
        up_color,
        down_color,
        Some(palette.card_border),
    );
    let history_card = card(
        Column::new()
            .spacing(6)
            .push(
                Row::new()
                    .width(Length::Fill)
                    .align_y(Vertical::Center)
                    .push(section_title("History", palette))
                    .push(space::horizontal())
                    .push(legend_dot("Up", up_color, palette))
                    .push(space::horizontal().width(8))
                    .push(legend_dot("Down", down_color, palette)),
            )
            .push(svg_widget(chart_svg, CARD_INNER_WIDTH, 72.0)),
        palette,
    );

    // 3. Session + Interface Details + Interface Selector
    let reset_btn = pill_button(
        text("Reset").size(10.5).class(palette.fg),
        Message::ResetNetworkSession,
        palette,
        false,
        None,
        Padding::from([3, 8]),
    );

    let mut details_col = Column::new()
        .spacing(5)
        .push(
            Row::new()
                .width(Length::Fill)
                .align_y(Vertical::Center)
                .push(section_title("Session", palette))
                .push(space::horizontal())
                .push(reset_btn),
        )
        .push(kv_dot_row(
            "Session Down",
            format_bytes_iec(net.session_rx_bytes),
            down_color,
            palette,
        ))
        .push(kv_dot_row(
            "Session Up",
            format_bytes_iec(net.session_tx_bytes),
            up_color,
            palette,
        ));

    if let Some(iface) = active_iface {
        details_col = details_col
            .push(section_title("Interface Details", palette))
            .push(kv_row(
                "MAC",
                iface.mac.clone().unwrap_or_else(|| "--".into()),
                palette,
            ))
            .push(kv_row(
                "Link Speed",
                iface
                    .speed_mbps
                    .map(|s| format!("{s} Mbps"))
                    .unwrap_or_else(|| "--".into()),
                palette,
            ))
            .push(kv_row(
                "IPv4",
                iface.ipv4.clone().unwrap_or_else(|| "--".into()),
                palette,
            ))
            .push(kv_row(
                "IPv6",
                iface
                    .ipv6
                    .as_deref()
                    .map(|s| truncate_name(s, 26))
                    .unwrap_or_else(|| "--".into()),
                palette,
            ));
    }

    if !net.interfaces.is_empty() {
        let mut iface_pills = Row::new().spacing(4);
        let auto_selected = config.selected_network_iface.is_none();
        iface_pills = iface_pills.push(pill_button(
            text("Auto").size(10.5).class(palette.fg),
            Message::SelectNetworkInterface(None),
            palette,
            auto_selected,
            Some(down_color),
            Padding::from([3, 8]),
        ));

        for iface in &net.interfaces {
            let selected = config.selected_network_iface.as_deref() == Some(iface.name.as_str());
            iface_pills = iface_pills.push(pill_button(
                text(&iface.name).size(10.5).class(palette.fg),
                Message::SelectNetworkInterface(Some(iface.name.clone())),
                palette,
                selected,
                Some(down_color),
                Padding::from([3, 8]),
            ));
        }

        details_col = details_col
            .push(section_title("Interface", palette))
            .push(iface_pills.wrap());
    }

    let details_card = card(details_col, palette);

    Column::new()
        .spacing(8)
        .push(dashboard)
        .push(history_card)
        .push(details_card)
        .into()
}

fn view_sensors<'a>(
    snapshot: &'a MetricsSnapshot,
    ui_state: &'a PopupUiState,
    palette: &UiPalette,
) -> Element<'a, Message> {
    let readings = &snapshot.sensors.readings;
    if readings.is_empty() {
        return card(
            Column::new()
                .spacing(6)
                .push(section_title("Sensors", palette))
                .push(muted_empty("No hardware sensors discovered", palette)),
            palette,
        );
    }

    let temps: Vec<&SensorReading> = readings
        .iter()
        .filter(|r| {
            matches!(
                r.kind,
                SensorKind::CpuTemp | SensorKind::GpuTemp | SensorKind::DiskTemp
            )
        })
        .collect();
    let fans: Vec<&SensorReading> = readings
        .iter()
        .filter(|r| r.kind == SensorKind::Fan)
        .collect();
    let power: Vec<&SensorReading> = readings
        .iter()
        .filter(|r| r.kind == SensorKind::Power)
        .collect();
    let voltage: Vec<&SensorReading> = readings
        .iter()
        .filter(|r| r.kind == SensorKind::Voltage)
        .collect();
    let other: Vec<&SensorReading> = readings
        .iter()
        .filter(|r| matches!(r.kind, SensorKind::Battery | SensorKind::Other))
        .collect();

    let mut col = Column::new().spacing(8);
    if !temps.is_empty() {
        col = col.push(sensor_group_card(
            "Temperatures",
            &temps,
            ui_state,
            palette.popup_primary_color(ModuleKind::Sensors, 60.0),
            100.0,
            palette,
        ));
    }
    if !fans.is_empty() {
        col = col.push(sensor_group_card(
            "Fans",
            &fans,
            ui_state,
            palette.popup_primary_color(ModuleKind::Gpu, 50.0),
            // Tachometers: GPU fans report a percentage and override this per
            // row, see `sensor_chart_floor`.
            4000.0,
            palette,
        ));
    }
    if !power.is_empty() {
        col = col.push(sensor_group_card(
            "Power",
            &power,
            ui_state,
            palette.popup_primary_color(ModuleKind::Disk, 50.0),
            250.0,
            palette,
        ));
    }
    if !voltage.is_empty() {
        col = col.push(sensor_group_card(
            "Voltage",
            &voltage,
            ui_state,
            palette.popup_primary_color(ModuleKind::Ram, 50.0),
            15.0,
            palette,
        ));
    }
    if !other.is_empty() {
        col = col.push(sensor_group_card(
            "Other", &other, ui_state, palette.fg, 100.0, palette,
        ));
    }

    col.into()
}

fn sensor_group_card<'a>(
    title: &'static str,
    readings: &[&'a SensorReading],
    ui_state: &'a PopupUiState,
    accent: Color,
    default_max: f32,
    palette: &UiPalette,
) -> Element<'a, Message> {
    let mut col = Column::new().spacing(4).push(section_title(title, palette));
    for reading in readings {
        let expanded = ui_state.expanded_sensors.contains(&reading.id);
        let label = if reading.group.is_empty() {
            reading.label.clone()
        } else {
            format!("{}: {}", reading.group, reading.label)
        };
        let value = sensor_value_text(reading);

        let row_btn = button(
            Row::new()
                .width(Length::Fill)
                .align_y(Vertical::Center)
                .push(text(truncate_name(&label, 24)).size(11.5).class(palette.fg))
                .push(space::horizontal())
                .push(
                    text(value)
                        .size(11.5)
                        .font(Font::MONOSPACE)
                        .class(if expanded { accent } else { palette.fg }),
                )
                .push(space::horizontal().width(6))
                .push(svg_widget(
                    chevron_icon_svg(expanded, 10.0, palette.fg_muted),
                    10.0,
                    10.0,
                )),
        )
        .on_press(Message::ToggleSensorExpand(reading.id.clone()))
        .padding(Padding::from([4, 6]))
        .width(Length::Fill)
        .class(hover_row_class(palette, expanded));

        col = col.push(row_btn);

        if expanded {
            let hist = reading.history.as_vec();
            let chart_max = hist
                .iter()
                .copied()
                .filter(|v| v.is_finite())
                .fold(sensor_chart_floor(reading, default_max), f32::max)
                .max(1.0);
            let svg_markup = line_chart_svg(
                &hist,
                chart_max,
                CARD_INNER_WIDTH,
                48.0,
                accent,
                0.22,
                Some(palette.card_border),
                None,
            );
            col = col.push(
                container(svg_widget(svg_markup, CARD_INNER_WIDTH, 48.0))
                    .padding(Padding::from([2, 0, 4, 0])),
            );
        }
    }
    card(col, palette)
}

/// NVML and DRM report fan speed as a percentage of the maximum; hwmon reports
/// a tachometer reading in RPM. Both arrive as [`SensorKind::Fan`], so the unit
/// has to follow the reading's id.
fn fan_is_percentage(reading: &SensorReading) -> bool {
    reading.id.starts_with("nvml:") || reading.id.starts_with("drm:")
}

/// Text of one reading, with the unit its source actually reports.
fn sensor_value_text(reading: &SensorReading) -> String {
    if reading.kind == SensorKind::Fan && fan_is_percentage(reading) {
        return format_pct(reading.value);
    }
    format_sensor_value(reading.kind, reading.value)
}

/// Scale floor of one reading's expanded chart.
fn sensor_chart_floor(reading: &SensorReading, group_default: f32) -> f32 {
    if reading.kind == SensorKind::Fan && fan_is_percentage(reading) {
        100.0
    } else {
        group_default
    }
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

fn view_settings<'a>(
    config: &'a Config,
    has_system_monitor: bool,
    palette: &UiPalette,
) -> Element<'a, Message> {
    // 1. General Card
    let mut interval_pills = Row::new().spacing(4);
    for secs in [1_u64, 2, 3, 5] {
        let selected = config.update_interval_secs == secs;
        interval_pills = interval_pills.push(pill_button(
            text(format!("{secs}s"))
                .size(11.0)
                .font(Font::MONOSPACE)
                .class(palette.fg),
            Message::SetUpdateInterval(secs),
            palette,
            selected,
            Some(palette.accent),
            Padding::from([4, 9]),
        ));
    }

    let mut color_pills = Row::new().spacing(4);
    for mode in [
        ColorMode::Monochrome,
        ColorMode::Utilization,
        ColorMode::Colored,
    ] {
        let selected = config.color_mode == mode;
        color_pills = color_pills.push(pill_button(
            text(mode.label()).size(11.0).class(palette.fg),
            Message::SetColorMode(mode),
            palette,
            selected,
            Some(palette.accent),
            Padding::from([4, 8]),
        ));
    }

    let general_card = card(
        Column::new()
            .spacing(8)
            .push(section_title("General", palette))
            .push(
                Row::new()
                    .width(Length::Fill)
                    .align_y(Vertical::Center)
                    .push(text("Update interval").size(11.5).class(palette.fg))
                    .push(space::horizontal())
                    .push(interval_pills),
            )
            .push(
                Column::new()
                    .spacing(4)
                    .push(text("Color mode").size(11.5).class(palette.fg))
                    .push(color_pills),
            )
            .push(
                Row::new()
                    .width(Length::Fill)
                    .align_y(Vertical::Center)
                    .push(
                        Column::new()
                            .spacing(1)
                            .push(text("High-load accent").size(11.5).class(palette.fg))
                            .push(
                                text("Warn color above 85% in monochrome")
                                    .size(10.0)
                                    .class(palette.fg_muted),
                            ),
                    )
                    .push(space::horizontal())
                    .push(
                        widget::toggler(config.high_load_accent)
                            .size(18.0)
                            .on_toggle(Message::SetHighLoadAccent),
                    ),
            ),
        palette,
    );

    // 2. Modules list
    let mut modules_col = Column::new()
        .spacing(6)
        .push(section_title("Panel Modules", palette));

    let total_modules = config.module_order.len();
    for (idx, &module) in config.module_order.iter().enumerate() {
        let settings = config.settings_for(module);
        let accent = palette.popup_primary_color(module, 50.0);

        let up_btn = reorder_button(
            true,
            if idx > 0 {
                Some(Message::MoveModuleUp(module))
            } else {
                None
            },
            palette,
        );
        let down_btn = reorder_button(
            false,
            if idx + 1 < total_modules {
                Some(Message::MoveModuleDown(module))
            } else {
                None
            },
            palette,
        );

        let header_row = Row::new()
            .width(Length::Fill)
            .align_y(Vertical::Center)
            .spacing(6)
            .push(
                widget::toggler(settings.enabled)
                    .size(17.0)
                    .on_toggle(move |enabled| Message::ToggleModule(module, enabled)),
            )
            .push(text(module.display_name()).size(12.0).class(palette.fg))
            .push(space::horizontal())
            .push(up_btn)
            .push(down_btn);

        let mut mod_col = Column::new().spacing(6).push(header_row);

        if settings.enabled {
            let mut style_pills = Row::new().spacing(4);
            for &style in WidgetStyle::supported_for(module) {
                let selected = settings.widget_style == style;
                style_pills = style_pills.push(pill_button(
                    text(style.label()).size(10.5).class(palette.fg),
                    Message::SetWidgetStyle(module, style),
                    palette,
                    selected,
                    Some(accent),
                    Padding::from([3, 7]),
                ));
            }
            mod_col = mod_col.push(style_pills.wrap());

            mod_col = mod_col.push(
                Row::new()
                    .width(Length::Fill)
                    .align_y(Vertical::Center)
                    .push(text("Show label").size(11.0).class(palette.fg_muted))
                    .push(space::horizontal())
                    .push(
                        widget::toggler(settings.show_label)
                            .size(16.0)
                            .on_toggle(move |show| Message::SetShowLabel(module, show)),
                    ),
            );

            if module == ModuleKind::Cpu && settings.widget_style == WidgetStyle::BarChart {
                mod_col = mod_col.push(
                    Row::new()
                        .width(Length::Fill)
                        .align_y(Vertical::Center)
                        .push(text("Per-core bars").size(11.0).class(palette.fg_muted))
                        .push(space::horizontal())
                        .push(
                            widget::toggler(settings.per_core_bars)
                                .size(16.0)
                                .on_toggle(Message::SetPerCoreBars),
                        ),
                );
            }

            if module == ModuleKind::Disk && settings.widget_style == WidgetStyle::Mini {
                let metric_pills = Row::new()
                    .spacing(4)
                    .push(pill_button(
                        text(DiskMiniMetric::UsagePercent.label())
                            .size(10.5)
                            .class(palette.fg),
                        Message::SetDiskMiniMetric(DiskMiniMetric::UsagePercent),
                        palette,
                        settings.disk_mini_metric == DiskMiniMetric::UsagePercent,
                        Some(accent),
                        Padding::from([3, 7]),
                    ))
                    .push(pill_button(
                        text(DiskMiniMetric::Throughput.label())
                            .size(10.5)
                            .class(palette.fg),
                        Message::SetDiskMiniMetric(DiskMiniMetric::Throughput),
                        palette,
                        settings.disk_mini_metric == DiskMiniMetric::Throughput,
                        Some(accent),
                        Padding::from([3, 7]),
                    ));

                mod_col = mod_col.push(
                    Row::new()
                        .width(Length::Fill)
                        .align_y(Vertical::Center)
                        .push(text("Mini metric").size(11.0).class(palette.fg_muted))
                        .push(space::horizontal())
                        .push(metric_pills),
                );
            }
        }

        modules_col = modules_col.push(card(mod_col, palette));
    }

    // 3. Footer button, or a caption when no monitor is installed: a button
    // that cannot do anything is worse than saying so.
    let footer: Element<'a, Message> = if has_system_monitor {
        button(
            container(text("Open System Monitor").size(12.0).class(palette.fg))
                .width(Length::Fill)
                .align_x(Horizontal::Center),
        )
        .on_press(Message::OpenSystemMonitor)
        .padding(Padding::from([7, 12]))
        .width(Length::Fill)
        .class(hover_row_class(palette, true))
        .into()
    } else {
        container(
            text("No system monitor detected")
                .size(11.0)
                .class(palette.fg_muted),
        )
        .width(Length::Fill)
        .align_x(Horizontal::Center)
        .padding(Padding::from([7, 12]))
        .into()
    };

    Column::new()
        .spacing(8)
        .push(general_card)
        .push(modules_col)
        .push(footer)
        .into()
}

// ---------------------------------------------------------------------------
// Shared visual primitives
// ---------------------------------------------------------------------------

fn card<'a>(content: impl Into<Element<'a, Message>>, palette: &UiPalette) -> Element<'a, Message> {
    let palette = *palette;
    let bg = palette.card_bg;
    let border = palette.card_border;
    container(content)
        .width(Length::Fill)
        .padding(10)
        .class(ContainerClass::Custom(Box::new(move |_theme| {
            container::Style {
                background: Some(Background::Color(bg)),
                border: Border {
                    radius: palette.card_radius,
                    width: 1.0,
                    color: border,
                },
                ..container::Style::default()
            }
        })))
        .into()
}

fn donut_with_center<'a>(
    pct: f32,
    primary: Color,
    track: Color,
    secondary: Option<(f32, Color)>,
    center_value: String,
    center_label: &'static str,
    palette: &UiPalette,
) -> Element<'a, Message> {
    let ring = svg_widget(
        donut_chart_svg(pct, DONUT_SIZE, 8.0, primary, track, secondary),
        DONUT_SIZE,
        DONUT_SIZE,
    );
    let overlay = container(
        Column::new()
            .spacing(1)
            .align_x(Horizontal::Center)
            .push(
                text(center_value)
                    .size(15.0)
                    .font(Font::MONOSPACE)
                    .class(palette.fg),
            )
            .push(text(center_label).size(9.0).class(palette.fg_muted)),
    )
    .width(Length::Fixed(DONUT_SIZE))
    .height(Length::Fixed(DONUT_SIZE))
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center);

    stack![ring, overlay].into()
}

fn section_title<'a>(title: &'static str, palette: &UiPalette) -> Element<'a, Message> {
    text(title)
        .size(11.5)
        .font(cosmic::font::semibold())
        .class(palette.fg)
        .into()
}

fn muted_empty<'a>(msg: &'static str, palette: &UiPalette) -> Element<'a, Message> {
    text(msg).size(11.0).class(palette.fg_muted).into()
}

fn kv_row<'a>(label: &'static str, value: String, palette: &UiPalette) -> Element<'a, Message> {
    Row::new()
        .width(Length::Fill)
        .align_y(Vertical::Center)
        .push(text(label).size(11.0).class(palette.fg_muted))
        .push(space::horizontal())
        .push(
            text(value)
                .size(11.0)
                .font(Font::MONOSPACE)
                .class(palette.fg),
        )
        .into()
}

fn kv_row_owned<'a>(label: String, value: String, palette: &UiPalette) -> Element<'a, Message> {
    Row::new()
        .width(Length::Fill)
        .align_y(Vertical::Center)
        .push(text(label).size(11.0).class(palette.fg))
        .push(space::horizontal())
        .push(
            text(value)
                .size(11.0)
                .font(Font::MONOSPACE)
                .class(palette.fg_muted),
        )
        .into()
}

fn kv_dot_row<'a>(
    label: &'static str,
    value: String,
    dot_color: Color,
    palette: &UiPalette,
) -> Element<'a, Message> {
    Row::new()
        .width(Length::Fill)
        .align_y(Vertical::Center)
        .spacing(6)
        .push(svg_widget(dot_svg(7.0, dot_color), 7.0, 7.0))
        .push(text(label).size(11.0).class(palette.fg_muted))
        .push(space::horizontal())
        .push(
            text(value)
                .size(11.0)
                .font(Font::MONOSPACE)
                .class(palette.fg),
        )
        .into()
}

fn legend_dot<'a>(label: &'static str, color: Color, palette: &UiPalette) -> Element<'a, Message> {
    Row::new()
        .spacing(4)
        .align_y(Vertical::Center)
        .push(svg_widget(dot_svg(6.5, color), 6.5, 6.5))
        .push(text(label).size(10.0).class(palette.fg_muted))
        .into()
}

fn load_chip<'a>(label: &'static str, value: f32, palette: &UiPalette) -> Element<'a, Message> {
    let palette = *palette;
    let val = if value.is_finite() { value } else { 0.0 };
    let bg = palette.track_bg;
    container(
        Column::new()
            .spacing(1)
            .align_x(Horizontal::Center)
            .push(text(label).size(9.5).class(palette.fg_muted))
            .push(
                text(format!("{val:.2}"))
                    .size(11.5)
                    .font(Font::MONOSPACE)
                    .class(palette.fg),
            ),
    )
    .width(Length::FillPortion(1))
    .padding(Padding::from([5, 4]))
    .align_x(Horizontal::Center)
    .class(ContainerClass::Custom(Box::new(move |_theme| {
        container::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                radius: palette.tile_radius,
                ..Border::default()
            },
            ..container::Style::default()
        }
    })))
    .into()
}

fn badge<'a>(label: &'a str, color: Color, palette: &UiPalette) -> Element<'a, Message> {
    badge_owned(label.to_string(), color, palette)
}

fn badge_owned<'a>(label: String, color: Color, palette: &UiPalette) -> Element<'a, Message> {
    let palette = *palette;
    let bg = Color { a: 0.14, ..color };
    let border = Color { a: 0.28, ..color };
    let text_color = if color == palette.fg_muted {
        palette.fg_muted
    } else {
        color
    };
    container(
        text(label)
            .size(9.5)
            .font(Font::MONOSPACE)
            .class(text_color),
    )
    .padding(Padding::from([2, 6]))
    .class(ContainerClass::Custom(Box::new(move |_theme| {
        container::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                radius: palette.badge_radius,
                width: 1.0,
                color: border,
            },
            ..container::Style::default()
        }
    })))
    .into()
}

fn pill_button<'a>(
    content: impl Into<Element<'a, Message>>,
    on_press: Message,
    palette: &UiPalette,
    selected: bool,
    accent: Option<Color>,
    padding: Padding,
) -> Element<'a, Message> {
    let palette = *palette;
    let fg = palette.fg;
    let tint = accent.unwrap_or(palette.accent);
    let selected_bg = Color { a: 0.20, ..tint };
    let selected_border = Color { a: 0.45, ..tint };
    let idle_bg = palette.track_bg;
    let hover_bg = if palette.is_dark {
        Color::from_rgba(1.0, 1.0, 1.0, 0.16)
    } else {
        Color::from_rgba(0.0, 0.0, 0.0, 0.12)
    };

    button(content)
        .on_press(on_press)
        .padding(padding)
        .class(IcedButtonClass::Custom(Box::new(move |_theme, status| {
            let background = match status {
                button::Status::Pressed | button::Status::Hovered => {
                    Some(Background::Color(if selected {
                        Color { a: 0.28, ..tint }
                    } else {
                        hover_bg
                    }))
                }
                _ => Some(Background::Color(if selected {
                    selected_bg
                } else {
                    idle_bg
                })),
            };
            button::Style {
                background,
                text_color: fg,
                border: Border {
                    radius: palette.pill_radius,
                    width: if selected { 1.0 } else { 0.0 },
                    color: if selected {
                        selected_border
                    } else {
                        Color::TRANSPARENT
                    },
                },
                ..button::Style::default()
            }
        })))
        .into()
}

fn reorder_button<'a>(
    up: bool,
    on_press: Option<Message>,
    palette: &UiPalette,
) -> Element<'a, Message> {
    let icon_color = if on_press.is_some() {
        palette.fg
    } else {
        palette.fg_subtle
    };
    let mut btn = button(svg_widget(arrow_icon_svg(up, 10.0, icon_color), 10.0, 10.0))
        .padding(Padding::from([4, 5]))
        .class(hover_row_class(palette, false));

    if let Some(msg) = on_press {
        btn = btn.on_press(msg);
    }
    btn.into()
}

fn hover_row_class(palette: &UiPalette, tinted: bool) -> IcedButtonClass {
    let palette = *palette;
    let fg = palette.fg;
    let base_bg = if tinted {
        palette.track_bg
    } else {
        Color::TRANSPARENT
    };
    let hover_bg = if palette.is_dark {
        Color::from_rgba(1.0, 1.0, 1.0, 0.10)
    } else {
        Color::from_rgba(0.0, 0.0, 0.0, 0.08)
    };
    let border_col = palette.card_border;

    IcedButtonClass::Custom(Box::new(move |_theme, status| {
        let background = match status {
            button::Status::Hovered | button::Status::Pressed => Some(Background::Color(hover_bg)),
            _ if base_bg.a > 0.0 => Some(Background::Color(base_bg)),
            _ => None,
        };
        button::Style {
            background,
            text_color: fg,
            border: Border {
                radius: palette.nav_radius,
                width: if tinted { 1.0 } else { 0.0 },
                color: if tinted {
                    border_col
                } else {
                    Color::TRANSPARENT
                },
            },
            ..button::Style::default()
        }
    }))
}

fn dot_svg(size: f32, color: Color) -> String {
    let r = size * 0.5;
    let hex = UiPalette::color_to_hex(color);
    let op = color.a.clamp(0.0, 1.0);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size:.1} {size:.1}" width="{size:.1}" height="{size:.1}"><circle cx="{r:.2}" cy="{r:.2}" r="{r:.2}" fill="{hex}" fill-opacity="{op:.3}"/></svg>"#
    )
}

fn gear_icon_svg(size: f32, color: Color) -> String {
    let hex = UiPalette::color_to_hex(color);
    let op = color.a.clamp(0.0, 1.0);
    let c = size * 0.5;
    let r_outer = size * 0.32;
    let r_inner = size * 0.13;
    let sw = (size * 0.12).clamp(1.2, 2.0);
    let mut teeth = String::new();
    for i in 0..8 {
        let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
        let x1 = c + (r_outer * 0.85) * angle.cos();
        let y1 = c + (r_outer * 0.85) * angle.sin();
        let x2 = c + (size * 0.44) * angle.cos();
        let y2 = c + (size * 0.44) * angle.sin();
        let _ = write!(
            teeth,
            r#"<line x1="{x1:.2}" y1="{y1:.2}" x2="{x2:.2}" y2="{y2:.2}" stroke="{hex}" stroke-opacity="{op:.3}" stroke-width="{sw:.2}" stroke-linecap="round"/>"#
        );
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size:.1} {size:.1}" width="{size:.1}" height="{size:.1}">{teeth}<circle cx="{c:.2}" cy="{c:.2}" r="{r_outer:.2}" fill="none" stroke="{hex}" stroke-opacity="{op:.3}" stroke-width="{sw:.2}"/><circle cx="{c:.2}" cy="{c:.2}" r="{r_inner:.2}" fill="{hex}" fill-opacity="{op:.3}"/></svg>"#
    )
}

fn chevron_icon_svg(expanded: bool, size: f32, color: Color) -> String {
    let hex = UiPalette::color_to_hex(color);
    let op = color.a.clamp(0.0, 1.0);
    let sw = (size * 0.14).clamp(1.1, 1.8);
    let path = if expanded {
        format!(
            "M {:.2},{:.2} L {:.2},{:.2} L {:.2},{:.2}",
            size * 0.22,
            size * 0.36,
            size * 0.50,
            size * 0.66,
            size * 0.78,
            size * 0.36
        )
    } else {
        format!(
            "M {:.2},{:.2} L {:.2},{:.2} L {:.2},{:.2}",
            size * 0.36,
            size * 0.22,
            size * 0.66,
            size * 0.50,
            size * 0.36,
            size * 0.78
        )
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size:.1} {size:.1}" width="{size:.1}" height="{size:.1}"><path d="{path}" fill="none" stroke="{hex}" stroke-opacity="{op:.3}" stroke-width="{sw:.2}" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    )
}

fn svg_widget<'a>(markup: String, width: f32, height: f32) -> Element<'a, Message> {
    widget::svg(widget::svg::Handle::from_memory(markup.into_bytes()))
        .width(Length::Fixed(width))
        .height(Length::Fixed(height))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::types::{
        DiskProcessEntry, GpuProcessEntry, NetworkInterface, ProcessEntry,
    };

    #[test]
    fn popup_renders_all_views_with_populated_and_empty_snapshots() {
        let theme = Theme::dark();
        let config = Config::default();
        let empty = MetricsSnapshot::default();
        let mut ui_state = PopupUiState::default();

        let max_body_height = popup_height_budget(None, 0.0).max_body_height;

        // Empty snapshot across every tab and settings.
        for &m in ModuleKind::all() {
            let _ = view_popup(
                &empty,
                &config,
                &ui_state,
                PopupView::Module(m),
                false,
                max_body_height,
                &theme,
            );
        }
        let _ = view_popup(
            &empty,
            &config,
            &ui_state,
            PopupView::Settings,
            false,
            max_body_height,
            &theme,
        );

        // Populated snapshot including GPU, mounts, network, processes, expanded sensor.
        let mut pop = MetricsSnapshot {
            uptime_secs: 90_120,
            ..MetricsSnapshot::default()
        };
        pop.cpu.model = "AMD Ryzen 7 7800X3D".into();
        pop.cpu.usage_pct = 42.3;
        pop.cpu.system_pct = 9.1;
        pop.cpu.user_pct = 31.2;
        pop.cpu.per_core_pct = vec![12.0, 48.0, 88.0, 22.0];
        pop.cpu.history.push(42.3);
        pop.cpu.system_history.push(9.1);
        pop.memory.total_bytes = 32 * 1024 * 1024 * 1024;
        pop.memory.used_bytes = 14 * 1024 * 1024 * 1024;
        pop.memory.app_bytes = 10 * 1024 * 1024 * 1024;
        pop.memory.cached_bytes = 4 * 1024 * 1024 * 1024;
        pop.memory.usage_pct = 43.7;
        pop.memory.pressure_some_avg10 = Some(0.4);
        pop.gpu.available = true;
        pop.gpu.name = "NVIDIA RTX 4070".into();
        pop.gpu.backend = "NVML".into();
        pop.gpu.usage_pct = 64.0;
        pop.gpu.mem_total_bytes = 12 * 1024 * 1024 * 1024;
        pop.gpu.mem_used_bytes = 3 * 1024 * 1024 * 1024;
        pop.gpu.mem_usage_pct = 25.0;
        pop.gpu.processes.push(GpuProcessEntry {
            pid: 123,
            name: "blender".into(),
            vram_bytes: 1024 * 1024 * 512,
        });
        pop.disk.mounts.push(DiskMount {
            device: "nvme0n1p2".into(),
            mount_point: "/".into(),
            fs_type: "ext4".into(),
            total_bytes: 500_000_000_000,
            used_bytes: 250_000_000_000,
            available_bytes: 250_000_000_000,
            usage_pct: 50.0,
        });
        pop.disk.io_processes_restricted = true;
        pop.disk.io_processes.push(DiskProcessEntry {
            pid: 456,
            name: "cargo".into(),
            read_bps: 12_000_000.0,
            write_bps: 4_000_000.0,
        });
        // A physical drive row is two lines: a long model name plus one drive
        // without a temperature sensor, which renders `--`.
        pop.disk.devices.push(PhysicalDisk {
            name: "nvme0n1".into(),
            model: "Samsung SSD 990 PRO 2TB".into(),
            total_bytes: 2_000_409_264,
            temp_c: Some(38.0),
            read_bps: 12_000_000.0,
            write_bps: 4_000_000.0,
            ..PhysicalDisk::default()
        });
        pop.disk.devices.push(PhysicalDisk {
            name: "nvme1n1".into(),
            model: "WD_BLACK SN850X 2000GB".into(),
            total_bytes: 2_000_409_264,
            ..PhysicalDisk::default()
        });
        pop.network.selected = Some("enp42s0".into());
        pop.network.interfaces.push(NetworkInterface {
            name: "enp42s0".into(),
            is_physical: true,
            is_up: true,
            speed_mbps: Some(1000),
            ipv4: Some("192.168.1.42".into()),
            ..NetworkInterface::default()
        });
        pop.processes.push(ProcessEntry {
            pid: 1,
            name: "rust-analyzer".into(),
            cpu_pct: 18.4,
            mem_bytes: 900 * 1024 * 1024,
            mem_pct: 2.8,
        });
        pop.sensors.readings.push(SensorReading {
            id: "k10temp:Tctl".into(),
            group: "k10temp".into(),
            kind: SensorKind::CpuTemp,
            label: "Tctl".into(),
            value: 54.0,
            ..SensorReading::default()
        });
        pop.sensors.readings.push(SensorReading {
            id: "nvml:gpu0:fan".into(),
            group: "NVIDIA RTX 4070".into(),
            kind: SensorKind::Fan,
            label: "Fan".into(),
            value: 30.0,
            history: {
                let mut history = crate::metrics::types::RingBuffer::new(8);
                history.push(28.0);
                history.push(30.0);
                history
            },
        });
        ui_state.expanded_sensors.insert("k10temp:Tctl".into());
        ui_state.expanded_sensors.insert("nvml:gpu0:fan".into());

        let light = Theme::light();
        for &m in ModuleKind::all() {
            let _ = view_popup(
                &pop,
                &config,
                &ui_state,
                PopupView::Module(m),
                true,
                max_body_height,
                &light,
            );
        }
        let _ = view_popup(
            &pop,
            &config,
            &ui_state,
            PopupView::Settings,
            true,
            max_body_height,
            &light,
        );
    }

    #[test]
    fn popup_budget_uses_the_output_height_below_the_libcosmic_ceiling() {
        // A 768 px-tall output with a 60 px panel reserve leaves 708 px for
        // the popup window, and the body gets the rest after the chrome.
        let budget = popup_height_budget(Some(768.0), 60.0);
        assert_eq!(budget.max_window_height, 708.0);
        assert_eq!(budget.max_body_height, 652.0);

        // It scales with larger outputs, up to libcosmic's popup_container
        // autosize ceiling of 1000 px.
        let tall = popup_height_budget(Some(1440.0), 60.0);
        assert_eq!(tall.max_window_height, POPUP_WINDOW_MAX_HEIGHT);
        assert_eq!(tall.max_body_height, 1000.0 - POPUP_CHROME_HEIGHT);
        assert!(tall.max_body_height > 520.0);

        // Unknown output heights keep the previous 800 px fallback, whose body
        // is still larger than the old 520 px hard cap.
        let unknown = popup_height_budget(None, 60.0);
        assert_eq!(unknown.max_window_height, 800.0);
        assert!(unknown.max_body_height > 520.0);

        // Degenerate outputs fall back instead of collapsing the scrollable.
        for height in [Some(0.0), Some(-10.0), Some(f32::NAN), Some(f32::INFINITY)] {
            assert_eq!(
                popup_height_budget(height, 60.0).max_window_height,
                POPUP_FALLBACK_MAX_HEIGHT
            );
        }
        let tiny = popup_height_budget(Some(200.0), 60.0);
        assert_eq!(tiny.max_window_height, POPUP_MIN_HEIGHT);
        assert_eq!(tiny.max_body_height, POPUP_MIN_BODY_HEIGHT);
    }

    #[test]
    fn panel_reserve_only_subtracts_a_bar_on_horizontal_panels() {
        // Horizontal panel: icon 20 + two 10 px paddings + 8 px panel padding
        // + 12 px popup margin.
        assert_eq!(panel_reserve_height(true, 20.0, 10.0), 60.0);
        // Vertical panel consumes width, only the popup margin remains.
        assert_eq!(panel_reserve_height(false, 20.0, 10.0), 12.0);
        // Non-finite geometry never produces a NaN reserve.
        assert!(panel_reserve_height(true, f32::NAN, f32::NAN).is_finite());
    }

    #[test]
    fn output_logical_height_prefers_logical_size_and_falls_back_to_mode() {
        assert_eq!(
            output_logical_height(Some((1920, 1080)), Some((2560, 1440)), 2),
            Some(1080.0)
        );
        // Older compositors may omit xdg_output: scale the current mode.
        assert_eq!(
            output_logical_height(None, Some((3840, 2160)), 2),
            Some(1080.0)
        );
        assert_eq!(
            output_logical_height(None, Some((1920, 1080)), 0),
            Some(1080.0)
        );
        // Invalid data yields no height rather than a zero budget.
        assert_eq!(output_logical_height(None, None, 1), None);
        assert_eq!(output_logical_height(Some((0, 0)), Some((0, 0)), 1), None);
    }

    #[test]
    fn output_matching_uses_the_panel_output_name_when_known() {
        assert!(output_matches_applet(Some("DP-1"), "DP-1"));
        assert!(!output_matches_applet(Some("HDMI-A-1"), "DP-1"));
        assert!(!output_matches_applet(None, "DP-1"));
        // Without COSMIC_PANEL_OUTPUT accept the first output we learn about.
        assert!(output_matches_applet(Some("DP-1"), ""));
        assert!(output_matches_applet(None, ""));
    }

    #[test]
    fn gpu_fan_percentage_is_not_rendered_as_rpm() {
        let nvml_fan = SensorReading {
            id: "nvml:gpu0:fan".into(),
            group: "NVIDIA GeForce RTX 3060 Ti".into(),
            kind: SensorKind::Fan,
            label: "Fan".into(),
            value: 30.0,
            ..SensorReading::default()
        };

        // NVML reports a percentage: "30%", never "30 RPM".
        assert_eq!(sensor_value_text(&nvml_fan), "30%");
        assert!(fan_is_percentage(&nvml_fan));
        assert_eq!(sensor_chart_floor(&nvml_fan, 4000.0), 100.0);

        // The DRM fallback reports a percentage too.
        let drm_fan = SensorReading {
            id: "drm:card0:fan".into(),
            kind: SensorKind::Fan,
            value: 55.0,
            ..SensorReading::default()
        };
        assert_eq!(sensor_value_text(&drm_fan), "55%");

        // A hwmon tachometer keeps both its unit and its scale.
        let hwmon_fan = SensorReading {
            id: "it8728:fan1".into(),
            group: "it8728".into(),
            kind: SensorKind::Fan,
            label: "fan1".into(),
            value: 1200.0,
            ..SensorReading::default()
        };
        assert_eq!(sensor_value_text(&hwmon_fan), "1200 RPM");
        assert!(!fan_is_percentage(&hwmon_fan));
        assert_eq!(sensor_chart_floor(&hwmon_fan, 4000.0), 4000.0);

        // Every other kind is unaffected by the fan split.
        let temp = SensorReading {
            id: "k10temp:Tctl".into(),
            kind: SensorKind::CpuTemp,
            value: 54.4,
            ..SensorReading::default()
        };
        assert!(sensor_value_text(&temp).contains('°'));
    }
}
