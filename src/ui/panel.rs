//! Top/side COSMIC panel widget rendering for enabled `cosmic-stats` modules.
//!
//! All numeric readouts use fixed-width containers with [`Font::MONOSPACE`] so
//! digits never cause horizontal panel jitter as values cross 1/2/3 digits.
//! Every chart/arrow uses pure geometric SVGs with explicit fixed dimensions.

use cosmic::iced::alignment::{Horizontal, Vertical};
use cosmic::iced::widget::{button, container};
use cosmic::iced::{Background, Border, Color, Font, Length, Padding};
use cosmic::theme::iced::Button as IcedButtonClass;
use cosmic::widget::{self, Column, Row, text};
use cosmic::{Element, Theme};

use crate::config::{Config, DiskMiniMetric, ModuleKind, ModuleSettings, WidgetStyle};
use crate::format::{format_pct, format_rate_compact, format_temp};
use crate::message::{Message, PopupView};
use crate::metrics::types::{MetricsSnapshot, SensorKind, SensorsMetrics};
use crate::ui::svg_charts::{arrow_icon_svg, bar_chart_svg, dual_rate_chart_svg, line_chart_svg};
use crate::ui::theme::UiPalette;

const PANEL_CHART_SAMPLES: usize = 60;
/// Horizontal padding [`panel_button`] adds on each side.
const PANEL_BUTTON_PADDING_X: f32 = 5.0;
/// Below this cross-axis width there is no room for a micro-label beside the
/// widget, so a narrow vertical dock shows the value or chart alone.
const MIN_LABEL_WIDTH: f32 = 40.0;

/// The space the panel actually gives the applet.
#[derive(Clone, Copy)]
struct PanelGeometry {
    /// Height inside the panel, which is the widget's height budget.
    height: f32,
    /// Width inside the panel; `None` on a horizontal panel, where the applet
    /// grows horizontally and only the height is fixed.
    width: Option<f32>,
}

impl PanelGeometry {
    fn new(is_horizontal: bool, suggested_size: (u16, u16)) -> Self {
        Self {
            height: (suggested_size.1 as f32).clamp(22.0, 56.0),
            width: (!is_horizontal).then(|| (suggested_size.0 as f32).max(16.0)),
        }
    }

    /// Room inside a panel button, after its horizontal padding.
    fn inner_width(self) -> Option<f32> {
        self.width
            .map(|width| (width - 2.0 * PANEL_BUTTON_PADDING_X).max(12.0))
    }

    /// The label is what goes first when the dock is too narrow for both.
    fn fits_label(self) -> bool {
        self.width.is_none_or(|width| width >= MIN_LABEL_WIDTH)
    }

    /// Shrinks a fixed widget width to what the panel can hold.
    fn fit(self, width: f32) -> f32 {
        match self.inner_width() {
            Some(inner) => width.min(inner),
            None => width,
        }
    }
}

/// Render the applet button bar inside the COSMIC panel or dock.
#[must_use]
pub fn view_panel<'a>(
    snapshot: &'a MetricsSnapshot,
    config: &'a Config,
    theme: &Theme,
    active_popup: Option<PopupView>,
    is_horizontal: bool,
    suggested_size: (u16, u16),
) -> Element<'a, Message> {
    let palette = UiPalette::from_theme(theme, config.color_mode, config.high_load_accent);
    let enabled = config.enabled_modules();

    if enabled.is_empty() {
        let is_open = active_popup == Some(PopupView::Settings);
        let pill = panel_button(
            container(
                text("STATS")
                    .size(10.5)
                    .font(Font::MONOSPACE)
                    .class(palette.fg),
            )
            .padding([2, 6])
            .align_y(Vertical::Center),
            // The button both opens and closes settings: with every module
            // disabled it is the only way back out of the popup.
            Message::ToggleSettingsPopup,
            palette,
            is_open,
        );
        return container(pill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .into();
    }

    let geometry = PanelGeometry::new(is_horizontal, suggested_size);
    let items: Vec<Element<'a, Message>> = enabled
        .into_iter()
        .map(|module| {
            let settings = config.settings_for(module);
            let is_active = active_popup == Some(PopupView::Module(module));
            let inner = render_module(snapshot, module, settings, &palette, geometry);
            panel_button(inner, Message::TogglePopup(module), palette, is_active)
        })
        .collect();

    if is_horizontal {
        let mut r = Row::new().spacing(2).align_y(Vertical::Center);
        for item in items {
            r = r.push(item);
        }
        container(r)
            .align_y(Vertical::Center)
            .padding([0, 2])
            .into()
    } else {
        let mut c = Column::new().spacing(2).align_x(Horizontal::Center);
        for item in items {
            c = c.push(item);
        }
        container(c)
            .align_x(Horizontal::Center)
            .padding([2, 0])
            .into()
    }
}

fn panel_button<'a>(
    content: impl Into<Element<'a, Message>>,
    on_press: Message,
    palette: UiPalette,
    is_active: bool,
) -> Element<'a, Message> {
    let fg = palette.fg;
    let active_bg = if palette.is_dark {
        Color::from_rgba(1.0, 1.0, 1.0, 0.14)
    } else {
        Color::from_rgba(0.0, 0.0, 0.0, 0.10)
    };
    let hover_bg = if palette.is_dark {
        Color::from_rgba(1.0, 1.0, 1.0, 0.09)
    } else {
        Color::from_rgba(0.0, 0.0, 0.0, 0.06)
    };
    let pressed_bg = if palette.is_dark {
        Color::from_rgba(1.0, 1.0, 1.0, 0.18)
    } else {
        Color::from_rgba(0.0, 0.0, 0.0, 0.13)
    };
    let active_border = Color {
        a: 0.22,
        ..palette.accent
    };

    button(content)
        .on_press(on_press)
        .padding(Padding::from([2, 5]))
        .class(IcedButtonClass::Custom(Box::new(move |_theme, status| {
            let background = match status {
                button::Status::Pressed => Some(Background::Color(pressed_bg)),
                button::Status::Hovered => Some(Background::Color(hover_bg)),
                button::Status::Active if is_active => Some(Background::Color(active_bg)),
                _ => None,
            };
            button::Style {
                background,
                text_color: fg,
                border: Border {
                    radius: palette.nav_radius,
                    width: if is_active { 1.0 } else { 0.0 },
                    color: if is_active {
                        active_border
                    } else {
                        Color::TRANSPARENT
                    },
                },
                ..button::Style::default()
            }
        })))
        .into()
}

fn render_module<'a>(
    snapshot: &'a MetricsSnapshot,
    module: ModuleKind,
    settings: ModuleSettings,
    palette: &UiPalette,
    geometry: PanelGeometry,
) -> Element<'a, Message> {
    let supported = WidgetStyle::supported_for(module);
    let style = if supported.contains(&settings.widget_style) {
        settings.widget_style
    } else {
        supported[0]
    };

    match style {
        WidgetStyle::Mini => render_mini(snapshot, module, settings, palette, geometry),
        WidgetStyle::LineChart => render_line_chart(snapshot, module, settings, palette, geometry),
        WidgetStyle::BarChart => render_bar_chart(snapshot, module, settings, palette, geometry),
        WidgetStyle::IoTwoRow => render_io_two_row(snapshot, module, settings, palette, geometry),
        WidgetStyle::MiniChart => render_mini_chart(snapshot, module, settings, palette, geometry),
    }
}

fn module_pct(snapshot: &MetricsSnapshot, module: ModuleKind) -> f32 {
    match module {
        ModuleKind::Cpu => snapshot.cpu.usage_pct,
        ModuleKind::Ram => snapshot.memory.usage_pct,
        ModuleKind::Gpu => {
            if snapshot.gpu.available {
                snapshot.gpu.usage_pct
            } else {
                0.0
            }
        }
        ModuleKind::Disk => snapshot.disk.usage_pct,
        ModuleKind::Network => {
            let rate = snapshot.network.rx_bps + snapshot.network.tx_bps;
            if rate >= 100_000_000.0 {
                90.0
            } else if rate >= 10_000_000.0 {
                65.0
            } else {
                25.0
            }
        }
        ModuleKind::Sensors => snapshot.sensors.max_temp_c.unwrap_or(0.0),
    }
}

fn mini_value_and_width(
    snapshot: &MetricsSnapshot,
    module: ModuleKind,
    settings: ModuleSettings,
    palette: &UiPalette,
) -> (String, f32, Color) {
    let pct = module_pct(snapshot, module);
    let accent = palette.module_color(module, pct);

    match module {
        ModuleKind::Cpu => (format_pct(snapshot.cpu.usage_pct), 36.0, accent),
        ModuleKind::Ram => (format_pct(snapshot.memory.usage_pct), 36.0, accent),
        ModuleKind::Gpu => {
            if snapshot.gpu.available {
                (format_pct(snapshot.gpu.usage_pct), 36.0, accent)
            } else {
                ("N/A".to_string(), 34.0, palette.fg_muted)
            }
        }
        ModuleKind::Disk => match settings.disk_mini_metric {
            DiskMiniMetric::UsagePercent => (format_pct(snapshot.disk.usage_pct), 36.0, accent),
            DiskMiniMetric::Throughput => {
                let total = snapshot.disk.read_bps + snapshot.disk.write_bps;
                let color = if total < 1024.0 {
                    palette.fg_muted
                } else {
                    accent
                };
                (format_rate_compact(total), 44.0, color)
            }
        },
        ModuleKind::Network => {
            let total = snapshot.network.rx_bps + snapshot.network.tx_bps;
            let color = if total < 1024.0 {
                palette.fg_muted
            } else {
                accent
            };
            (format_rate_compact(total), 44.0, color)
        }
        ModuleKind::Sensors => match snapshot.sensors.max_temp_c {
            Some(temp) => (format_temp(temp), 42.0, accent),
            None => ("--".to_string(), 34.0, palette.fg_muted),
        },
    }
}

fn micro_label<'a>(label: &'static str, palette: &UiPalette) -> Element<'a, Message> {
    text(label)
        .size(8.5)
        .line_height(cosmic::iced::widget::text::LineHeight::Relative(1.0))
        .class(palette.fg_muted)
        .into()
}

fn render_mini<'a>(
    snapshot: &'a MetricsSnapshot,
    module: ModuleKind,
    settings: ModuleSettings,
    palette: &UiPalette,
    geometry: PanelGeometry,
) -> Element<'a, Message> {
    let (value_str, min_w, value_color) = mini_value_and_width(snapshot, module, settings, palette);
    let min_w = geometry.fit(min_w);
    let panel_h = geometry.height;
    let show_label = settings.show_label && geometry.fits_label();
    let value_size = if show_label {
        if panel_h < 28.0 { 11.0 } else { 12.0 }
    } else if panel_h < 28.0 {
        12.0
    } else {
        13.0
    };

    let value_text = container(
        text(value_str)
            .size(value_size)
            .line_height(cosmic::iced::widget::text::LineHeight::Relative(1.0))
            .font(Font::MONOSPACE)
            .class(value_color)
            .align_x(Horizontal::Center),
    )
    .width(Length::Fixed(min_w))
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center);

    if show_label {
        Column::new()
            .spacing(1)
            .align_x(Horizontal::Center)
            .push(micro_label(module.short_label(), palette))
            .push(value_text)
            .into()
    } else {
        container(value_text)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center)
            .into()
    }
}

fn render_line_chart<'a>(
    snapshot: &'a MetricsSnapshot,
    module: ModuleKind,
    settings: ModuleSettings,
    palette: &UiPalette,
    geometry: PanelGeometry,
) -> Element<'a, Message> {
    if module == ModuleKind::Gpu && !snapshot.gpu.available {
        return render_mini(snapshot, module, settings, palette, geometry);
    }

    let chart_h = (geometry.height * 0.56).clamp(15.0, 24.0);
    let chart_w = geometry.fit((chart_h * 1.85).clamp(32.0, 44.0));
    let svg_el = build_module_sparkline(snapshot, module, palette, chart_w, chart_h);

    if settings.show_label && geometry.fits_label() {
        Row::new()
            .spacing(3)
            .align_y(Vertical::Center)
            .push(micro_label(module.short_label(), palette))
            .push(svg_el)
            .into()
    } else {
        svg_el
    }
}

fn render_mini_chart<'a>(
    snapshot: &'a MetricsSnapshot,
    module: ModuleKind,
    settings: ModuleSettings,
    palette: &UiPalette,
    geometry: PanelGeometry,
) -> Element<'a, Message> {
    let mini = render_mini(snapshot, module, settings, palette, geometry);
    if module == ModuleKind::Gpu && !snapshot.gpu.available {
        return mini;
    }

    let chart_h = (geometry.height * 0.52).clamp(14.0, 22.0);
    // At most 45 % of the button, so the value beside it still has room in a
    // narrow vertical dock.
    let chart_w = match geometry.inner_width() {
        Some(inner) => (inner * 0.45).max(12.0),
        None => 30.0,
    };
    let chart = build_module_sparkline(snapshot, module, palette, chart_w, chart_h);

    Row::new()
        .spacing(4)
        .align_y(Vertical::Center)
        .push(mini)
        .push(chart)
        .into()
}

fn render_bar_chart<'a>(
    snapshot: &'a MetricsSnapshot,
    module: ModuleKind,
    settings: ModuleSettings,
    palette: &UiPalette,
    geometry: PanelGeometry,
) -> Element<'a, Message> {
    if module == ModuleKind::Gpu && !snapshot.gpu.available {
        return render_mini(snapshot, module, settings, palette, geometry);
    }

    let chart_h = (geometry.height * 0.56).clamp(15.0, 24.0);
    let pct = module_pct(snapshot, module);
    let fill = palette.module_color(module, pct);
    let border = Some(palette.fg_subtle);
    let per_core = module == ModuleKind::Cpu && settings.per_core_bars;

    let (bars, width): (Vec<f32>, f32) = if per_core {
        // Sized from the core count rather than the sample count, so the chart
        // has its final width on the first tick, before any interval exists.
        let cores = snapshot.cpu.per_core_pct.len();
        let width = (cores.max(1) as f32 * 3.5).clamp(24.0, 52.0);
        (snapshot.cpu.per_core_pct.clone(), width)
    } else {
        (vec![pct], 12.0)
    };
    let width = geometry.fit(width);

    let svg_markup = bar_chart_svg(&bars, width, chart_h, fill, palette.track_bg, border);
    let chart = svg_widget(svg_markup, width, chart_h);

    if settings.show_label && geometry.fits_label() {
        Row::new()
            .spacing(3)
            .align_y(Vertical::Center)
            .push(micro_label(module.short_label(), palette))
            .push(chart)
            .into()
    } else {
        chart
    }
}

fn render_io_two_row<'a>(
    snapshot: &'a MetricsSnapshot,
    module: ModuleKind,
    settings: ModuleSettings,
    palette: &UiPalette,
    geometry: PanelGeometry,
) -> Element<'a, Message> {
    let panel_h = geometry.height;
    let value_w = io_value_width(geometry);
    let font_size = if panel_h < 28.0 { 9.0 } else { 9.5 };
    let primary = palette.module_color(module, module_pct(snapshot, module));
    let secondary = palette.secondary_series_color(module);

    let (top_row, bottom_row): (Element<'a, Message>, Element<'a, Message>) = match module {
        ModuleKind::Network => {
            let rx = snapshot.network.rx_bps;
            let tx = snapshot.network.tx_bps;
            let rx_color = if rx < 1024.0 {
                palette.fg_muted
            } else {
                primary
            };
            let tx_color = if tx < 1024.0 {
                palette.fg_muted
            } else {
                secondary
            };
            // Download on top, upload below: the direction the eye reads and
            // what `DESIGN.md` specifies.
            (
                io_line_with_arrow(false, format_rate_compact(rx), font_size, rx_color, value_w),
                io_line_with_arrow(true, format_rate_compact(tx), font_size, tx_color, value_w),
            )
        }
        ModuleKind::Disk => {
            let read = snapshot.disk.read_bps;
            let write = snapshot.disk.write_bps;
            let read_color = if read < 1024.0 {
                palette.fg_muted
            } else {
                primary
            };
            let write_color = if write < 1024.0 {
                palette.fg_muted
            } else {
                secondary
            };
            (
                io_line_with_tag(
                    "R",
                    format_rate_compact(read),
                    font_size,
                    read_color,
                    palette.fg_muted,
                    value_w,
                ),
                io_line_with_tag(
                    "W",
                    format_rate_compact(write),
                    font_size,
                    write_color,
                    palette.fg_muted,
                    value_w,
                ),
            )
        }
        _ => return render_mini(snapshot, module, settings, palette, geometry),
    };

    let stack_rows = Column::new()
        .spacing(1)
        .align_x(Horizontal::Right)
        .push(top_row)
        .push(bottom_row);

    if settings.show_label && geometry.fits_label() {
        Row::new()
            .spacing(3)
            .align_y(Vertical::Center)
            .push(micro_label(module.short_label(), palette))
            .push(stack_rows)
            .into()
    } else {
        stack_rows.into()
    }
}

/// Width of the value column of a two-row I/O widget.
fn io_value_width(geometry: PanelGeometry) -> f32 {
    match geometry.inner_width() {
        // The arrow or tag takes ~11 px of the button before the number starts.
        Some(inner) => (inner - 11.0).clamp(18.0, 40.0),
        None => 40.0,
    }
}

fn io_line_with_arrow<'a>(
    up: bool,
    rate: String,
    font_size: f32,
    color: Color,
    value_width: f32,
) -> Element<'a, Message> {
    let arrow = svg_widget(arrow_icon_svg(up, 8.5, color), 8.5, 8.5);
    let val = container(
        text(rate)
            .size(font_size)
            .line_height(cosmic::iced::widget::text::LineHeight::Relative(1.0))
            .font(Font::MONOSPACE)
            .class(color)
            .align_x(Horizontal::Right),
    )
    .width(Length::Fixed(value_width))
    .align_x(Horizontal::Right);

    Row::new()
        .spacing(2)
        .align_y(Vertical::Center)
        .push(arrow)
        .push(val)
        .into()
}

fn io_line_with_tag<'a>(
    tag: &'static str,
    rate: String,
    font_size: f32,
    value_color: Color,
    tag_color: Color,
    value_width: f32,
) -> Element<'a, Message> {
    let tag_el = container(
        text(tag)
            .size(8.0)
            .line_height(cosmic::iced::widget::text::LineHeight::Relative(1.0))
            .font(Font::MONOSPACE)
            .class(tag_color)
            .align_x(Horizontal::Center),
    )
    .width(Length::Fixed(9.0))
    .align_x(Horizontal::Center);

    let val = container(
        text(rate)
            .size(font_size)
            .line_height(cosmic::iced::widget::text::LineHeight::Relative(1.0))
            .font(Font::MONOSPACE)
            .class(value_color)
            .align_x(Horizontal::Right),
    )
    .width(Length::Fixed(value_width))
    .align_x(Horizontal::Right);

    Row::new()
        .spacing(2)
        .align_y(Vertical::Center)
        .push(tag_el)
        .push(val)
        .into()
}

fn build_module_sparkline<'a>(
    snapshot: &MetricsSnapshot,
    module: ModuleKind,
    palette: &UiPalette,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    let pct = module_pct(snapshot, module);
    let primary = palette.module_color(module, pct);
    let secondary = palette.secondary_series_color(module);
    let border = Some(palette.fg_subtle);

    let markup = match module {
        ModuleKind::Cpu => {
            let vals = snapshot.cpu.history.last_n(PANEL_CHART_SAMPLES);
            let sys = snapshot.cpu.system_history.last_n(PANEL_CHART_SAMPLES);
            line_chart_svg(
                &vals,
                100.0,
                width,
                height,
                primary,
                0.22,
                border,
                Some((&sys, secondary)),
            )
        }
        ModuleKind::Ram => {
            let vals = snapshot.memory.history.last_n(PANEL_CHART_SAMPLES);
            let swap = snapshot.memory.swap_history.last_n(PANEL_CHART_SAMPLES);
            line_chart_svg(
                &vals,
                100.0,
                width,
                height,
                primary,
                0.22,
                border,
                Some((&swap, secondary)),
            )
        }
        ModuleKind::Gpu => {
            let vals = snapshot.gpu.history.last_n(PANEL_CHART_SAMPLES);
            line_chart_svg(&vals, 100.0, width, height, primary, 0.22, border, None)
        }
        ModuleKind::Disk => {
            let reads = snapshot.disk.read_history.last_n(PANEL_CHART_SAMPLES);
            let writes = snapshot.disk.write_history.last_n(PANEL_CHART_SAMPLES);
            dual_rate_chart_svg(&reads, &writes, width, height, primary, secondary, border)
        }
        ModuleKind::Network => {
            let tx = snapshot.network.tx_history.last_n(PANEL_CHART_SAMPLES);
            let rx = snapshot.network.rx_history.last_n(PANEL_CHART_SAMPLES);
            dual_rate_chart_svg(&tx, &rx, width, height, secondary, primary, border)
        }
        ModuleKind::Sensors => {
            let vals = hottest_sensor_history(&snapshot.sensors, PANEL_CHART_SAMPLES);
            line_chart_svg(&vals, 100.0, width, height, primary, 0.22, border, None)
        }
    };

    svg_widget(markup, width, height)
}

fn hottest_sensor_history(sensors: &SensorsMetrics, n: usize) -> Vec<f32> {
    sensors
        .readings
        .iter()
        .filter(|r| {
            matches!(
                r.kind,
                SensorKind::CpuTemp | SensorKind::GpuTemp | SensorKind::DiskTemp
            )
        })
        .max_by(|a, b| a.value.total_cmp(&b.value))
        .map(|r| r.history.last_n(n))
        .unwrap_or_default()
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
    use crate::config::ColorMode;
    use crate::metrics::types::{SensorReading, SensorsMetrics};

    #[test]
    fn panel_renders_all_styles_and_empty_fallback() {
        let mut snapshot = MetricsSnapshot::default();
        snapshot.cpu.usage_pct = 37.5;
        snapshot.cpu.per_core_pct = vec![20.0, 55.0, 10.0, 80.0];
        snapshot.cpu.history.push(35.0);
        snapshot.cpu.system_history.push(8.0);
        snapshot.gpu.available = false;
        snapshot.sensors = SensorsMetrics {
            readings: vec![SensorReading {
                id: "k10temp:Tctl".into(),
                group: "k10temp".into(),
                kind: SensorKind::CpuTemp,
                label: "Tctl".into(),
                value: 52.0,
                ..SensorReading::default()
            }],
            max_temp_c: Some(52.0),
            ..SensorsMetrics::default()
        };

        let theme = Theme::dark();
        let mut config = Config::default();

        // Exercise every supported widget style across all modules.
        for &module in ModuleKind::all() {
            for &style in WidgetStyle::supported_for(module) {
                if let Some(s) = config.modules.get_mut(&module) {
                    s.enabled = true;
                    s.widget_style = style;
                }
                let _ = view_panel(
                    &snapshot,
                    &config,
                    &theme,
                    Some(PopupView::Module(module)),
                    true,
                    (32, 32),
                );
            }
        }

        // Vertical panel + light theme + colored mode, plus a dock too narrow for
        // labels.
        config.color_mode = ColorMode::Colored;
        let light = Theme::light();
        let _ = view_panel(&snapshot, &config, &light, None, false, (48, 28));
        let _ = view_panel(&snapshot, &config, &light, None, false, (24, 24));

        // All modules disabled -> "STATS" fallback button.
        for m in ModuleKind::all() {
            if let Some(s) = config.modules.get_mut(m) {
                s.enabled = false;
            }
        }
        let _ = view_panel(&snapshot, &config, &theme, None, true, (32, 32));
        let _ = view_panel(
            &snapshot,
            &config,
            &theme,
            Some(PopupView::Settings),
            false,
            (32, 32),
        );
    }

    #[test]
    fn geometry_shrinks_widgets_and_drops_labels_on_a_narrow_dock() {
        // Horizontal: only the height is fixed, so nothing is clamped.
        let horizontal = PanelGeometry::new(true, (128, 32));
        assert_eq!(horizontal.width, None);
        assert!(horizontal.fits_label());
        assert_eq!(horizontal.fit(52.0), 52.0);

        // A normal vertical dock has room for the label.
        let dock = PanelGeometry::new(false, (56, 32));
        assert!(dock.fits_label());
        assert_eq!(dock.inner_width(), Some(46.0));
        assert_eq!(dock.fit(52.0), 46.0, "the chart is clamped to the dock");

        // Under 40 px across there is no room for a micro-label beside the chart.
        let narrow = PanelGeometry::new(false, (32, 24));
        assert!(!narrow.fits_label());
        assert_eq!(narrow.fit(52.0), 22.0);
        assert_eq!(io_value_width(narrow), 18.0);
    }
}
