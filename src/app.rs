//! The panel applet: state, tick loop, popup lifecycle and settings writes.
//!
//! All rendering lives in [`crate::ui`]; all sampling lives in
//! [`crate::metrics`]. This module is the only place that owns both, and the
//! only place that persists settings.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use cosmic::app::{Core, Task};
use cosmic::iced::widget::scrollable::{RelativeOffset, snap_to};
use cosmic::iced::window;
use cosmic::iced::{Limits, Subscription};
use cosmic::{Application, Element};

use crate::config::{APP_ID, Config, ModuleKind, ModuleSettings};
use crate::message::{Message, PopupView};
use crate::metrics::SystemCollector;
use crate::metrics::types::MetricsSnapshot;
use crate::ui::panel;
use crate::ui::popup::{self, PopupUiState, popup_scroll_id};

/// Popup width leaves room for the 356 px card row plus the container border.
/// The height band is derived from the output's logical height in
/// [`popup_height_budget_for_applet`].
const POPUP_MIN_WIDTH: f32 = 356.0;
const POPUP_MAX_WIDTH: f32 = 380.0;

/// Logical height of the output this applet's panel is on, learned from
/// Wayland output events (`OutputInfo::logical_size`). Zero means unknown.
static OBSERVED_OUTPUT_HEIGHT_BITS: AtomicU32 = AtomicU32::new(0);

/// Monitors we can hand the "full picture" button to, most capable first.
const SYSTEM_MONITORS: &[&str] = &[
    "cosmic-ext-system-monitor",
    "missioncenter",
    "resources",
    "gnome-system-monitor",
    "plasma-systemmonitor",
];

pub struct CosmicStatsApp {
    core: Core,
    config: Config,
    collector: SystemCollector,
    snapshot: MetricsSnapshot,
    /// The popup window, when one is open on the panel.
    popup: Option<window::Id>,
    active_view: PopupView,
    popup_ui: PopupUiState,
    /// Whether a GUI system monitor is installed, resolved once from `PATH`:
    /// the Settings footer offers a button only when there is something to run.
    has_system_monitor: bool,
}

impl Application for CosmicStatsApp {
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = ();
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _flags: Self::Flags) -> (Self, Task<Self::Message>) {
        let config = Config::load();
        let mut collector = SystemCollector::new();
        let mut snapshot = MetricsSnapshot::default();
        let active_view = PopupView::Module(ModuleKind::Cpu);

        // Collect before the first frame: an applet that starts with zeroed
        // RAM, disk and uptime reads looks broken until the first tick.
        collector.collect_tick(&mut snapshot, &config, false, Some(active_view));

        let app = Self {
            core,
            config,
            collector,
            snapshot,
            popup: None,
            active_view,
            popup_ui: PopupUiState::default(),
            has_system_monitor: SYSTEM_MONITORS
                .iter()
                .any(|binary| find_on_path(binary).is_some()),
        };

        (app, Task::none())
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        // Reading `update_interval_secs` here is what makes the Settings slider
        // work: iced rebuilds the subscription when the returned duration
        // changes.
        let tick = cosmic::iced::time::every(Duration::from_secs(self.config.update_interval_secs))
            .map(|_| Message::Tick);
        // libcosmic's iced backend does not implement `current_monitor` on
        // Wayland, so `window::monitor_size` always returns `None`. Wayland
        // output events still reach the application and carry the output's
        // logical size, which is what the popup budget is derived from.
        let outputs = cosmic::iced::event::listen_with(observe_output_event);
        Subscription::batch([tick, outputs])
    }

    fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
        match message {
            Message::Tick => {
                self.collector.collect_tick(
                    &mut self.snapshot,
                    &self.config,
                    self.popup.is_some(),
                    Some(self.active_view),
                );
                self.prune_expanded_sensors();
            }

            Message::TogglePopup(module) => {
                let view = PopupView::Module(module);
                match self.popup {
                    // Same module again: close.
                    Some(id) if self.active_view == view => {
                        self.popup = None;
                        return destroy_popup(id);
                    }
                    // Another module: switch the open popup in place.
                    Some(_) => {
                        self.active_view = view;
                        self.collector
                            .refresh_popup_data(&mut self.snapshot, &self.config, view);
                        return scroll_to_top();
                    }
                    None => return self.open_popup(view),
                }
            }

            Message::SelectPopupView(view) => {
                self.active_view = view;
                if self.popup.is_some() {
                    self.collector
                        .refresh_popup_data(&mut self.snapshot, &self.config, view);
                    // A new page starts at its own top, not where the previous
                    // one was scrolled to.
                    return scroll_to_top();
                } else {
                    // The header tabs are unreachable with no popup open; this is
                    // the entry point the fallback button used to take.
                    return self.open_popup(view);
                }
            }

            Message::ToggleSettingsPopup => {
                let is_open = self.popup.is_some() && self.active_view == PopupView::Settings;
                match (self.popup, is_open) {
                    (Some(id), true) => {
                        self.popup = None;
                        return destroy_popup(id);
                    }
                    (Some(_), false) => {
                        self.active_view = PopupView::Settings;
                        self.collector.refresh_popup_data(
                            &mut self.snapshot,
                            &self.config,
                            PopupView::Settings,
                        );
                        return scroll_to_top();
                    }
                    (None, _) => return self.open_popup(PopupView::Settings),
                }
            }

            Message::PopupClosed(id) => {
                if self.popup == Some(id) {
                    self.popup = None;
                }
            }

            Message::ToggleModule(module, enabled) => {
                self.module_settings(module).enabled = enabled;
                self.persist();
            }
            Message::MoveModuleUp(module) => {
                self.config.move_module(module, -1);
                self.persist();
            }
            Message::MoveModuleDown(module) => {
                self.config.move_module(module, 1);
                self.persist();
            }
            Message::SetWidgetStyle(module, style) => {
                self.module_settings(module).widget_style = style;
                self.persist();
            }
            Message::SetShowLabel(module, show_label) => {
                self.module_settings(module).show_label = show_label;
                self.persist();
            }
            Message::SetPerCoreBars(per_core_bars) => {
                // Only the CPU bar chart exposes this toggle.
                self.module_settings(ModuleKind::Cpu).per_core_bars = per_core_bars;
                self.persist();
            }
            Message::SetDiskMiniMetric(metric) => {
                self.module_settings(ModuleKind::Disk).disk_mini_metric = metric;
                self.persist();
            }
            Message::SetColorMode(color_mode) => {
                self.config.color_mode = color_mode;
                self.persist();
            }
            Message::SetHighLoadAccent(enabled) => {
                self.config.high_load_accent = enabled;
                self.persist();
            }
            Message::SetUpdateInterval(secs) => {
                // `persist` normalizes, which clamps the interval to 1..=10.
                self.config.update_interval_secs = secs;
                self.persist();
            }
            Message::SelectNetworkInterface(iface) => {
                self.config.selected_network_iface = iface;
                // Resolve the choice straight away: waiting for the next tick
                // would keep the previous link's rows on screen for up to one
                // update interval.
                self.collector.select_network_interface(
                    &mut self.snapshot,
                    self.config.selected_network_iface.as_deref(),
                );
                self.persist();
            }

            Message::ResetNetworkSession => {
                self.collector.reset_network_session(&mut self.snapshot);
            }

            Message::ToggleSensorExpand(id) => {
                if !self.popup_ui.expanded_sensors.remove(&id) {
                    self.popup_ui.expanded_sensors.insert(id);
                }
            }

            Message::OpenSystemMonitor => launch_system_monitor(),
        }

        Task::none()
    }

    fn view(&self) -> Element<'_, Self::Message> {
        let theme = cosmic::theme::active();
        let content = panel::view_panel(
            &self.snapshot,
            &self.config,
            &theme,
            self.popup.map(|_| self.active_view),
            self.core.applet.is_horizontal(),
            self.core.applet.suggested_size(false),
        );

        self.core.applet.autosize_window(content).into()
    }

    fn view_window(&self, _id: window::Id) -> Element<'_, Self::Message> {
        let theme = cosmic::theme::active();
        let budget = popup_height_budget_for_applet(self);
        let content = popup::view_popup(
            &self.snapshot,
            &self.config,
            &self.popup_ui,
            self.active_view,
            self.has_system_monitor,
            budget.max_body_height,
            &theme,
        );

        self.core.applet.popup_container(content).into()
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Self::Message> {
        Some(Message::PopupClosed(id))
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}

impl CosmicStatsApp {
    /// Stored settings for `module`, creating the first-run entry when a
    /// hand-edited config left it out.
    fn module_settings(&mut self, module: ModuleKind) -> &mut ModuleSettings {
        self.config
            .modules
            .entry(module)
            .or_insert_with(|| ModuleSettings::for_module(module))
    }

    /// Forgets expanded sensor rows of sensors that are no longer reporting, so
    /// a re-plugged device does not silently inherit the old expanded state.
    fn prune_expanded_sensors(&mut self) {
        if self.popup_ui.expanded_sensors.is_empty() {
            return;
        }
        let alive = &self.snapshot.sensors.readings;
        if alive.is_empty() {
            // A host without hwmon must not accumulate state.
            self.popup_ui.expanded_sensors.clear();
            return;
        }
        self.popup_ui
            .expanded_sensors
            .retain(|id| alive.iter().any(|reading| &reading.id == id));
    }

    /// Normalizes, then writes the config; a failed write is not worth losing
    /// the running applet over.
    fn persist(&mut self) {
        self.config.normalize();
        if let Err(err) = self.config.save() {
            tracing::warn!(
                path = %Config::config_path().display(),
                %err,
                "could not save settings"
            );
        }
    }

    /// Opens the popup on `view`, refreshing its data first so the window never
    /// renders the previous page's numbers.
    fn open_popup(&mut self, view: PopupView) -> Task<Message> {
        let id = window::Id::unique();
        self.popup = Some(id);
        self.active_view = view;
        self.collector
            .refresh_popup_data(&mut self.snapshot, &self.config, view);

        let action = cosmic::surface::action::app_popup::<Self>(
            |_app| cosmic::surface::action::LiveSettings::default(),
            move |app: &mut Self| {
                let id = app.popup.unwrap_or(id);
                let parent = app.core.main_window_id().unwrap_or(window::Id::NONE);
                let mut settings = app
                    .core
                    .applet
                    .get_popup_settings(parent, id, None, None, None);
                let budget = popup_height_budget_for_applet(app);
                settings.positioner.size_limits = Limits::NONE
                    .min_width(POPUP_MIN_WIDTH)
                    .max_width(POPUP_MAX_WIDTH)
                    .min_height(popup::POPUP_MIN_HEIGHT)
                    .max_height(budget.max_window_height);
                settings
            },
            // No explicit view: the window renders through `view_window`, so it
            // always sees the current snapshot.
            None,
        );

        cosmic::task::message(cosmic::Action::Surface(action))
    }
}

/// Popup height budget for the output the applet's panel is on, combining the
/// observed output height with the space the panel bar itself occupies.
fn popup_height_budget_for_applet(app: &CosmicStatsApp) -> popup::PopupHeightBudget {
    let applet = &app.core.applet;
    let reserve = popup::panel_reserve_height(
        applet.is_horizontal(),
        f32::from(applet.suggested_size(true).1),
        f32::from(applet.suggested_padding(true).1),
    );
    popup::popup_height_budget(observed_output_height(), reserve)
}

/// Logical height of the applet's output when the compositor has reported it.
fn observed_output_height() -> Option<f32> {
    let bits = OBSERVED_OUTPUT_HEIGHT_BITS.load(Ordering::Relaxed);
    if bits == 0 {
        return None;
    }
    let height = f32::from_bits(bits);
    (height.is_finite() && height > 0.0).then_some(height)
}

/// Records a newer output height, returning whether it changed the budget.
fn record_output_height(height: f32) -> bool {
    if !height.is_finite() || height <= 0.0 {
        return false;
    }
    let bits = height.to_bits();
    OBSERVED_OUTPUT_HEIGHT_BITS.swap(bits, Ordering::Relaxed) != bits
}

/// Watches Wayland output events for the applet's panel output. A changed
/// logical height wakes the applet with a tick so the popup re-lays out with
/// the new budget.
fn observe_output_event(
    event: cosmic::iced::Event,
    _status: cosmic::iced::event::Status,
    _window: window::Id,
) -> Option<Message> {
    use cosmic::iced::event::{PlatformSpecific, wayland};

    let cosmic::iced::Event::PlatformSpecific(PlatformSpecific::Wayland(wayland::Event::Output(
        output_event,
        _,
    ))) = event
    else {
        return None;
    };

    let info = match output_event {
        wayland::OutputEvent::Created(Some(info)) | wayland::OutputEvent::InfoUpdate(info) => info,
        wayland::OutputEvent::Created(None) | wayland::OutputEvent::Removed => return None,
    };

    let applet_output = std::env::var("COSMIC_PANEL_OUTPUT").unwrap_or_default();
    if !popup::output_matches_applet(info.name.as_deref(), &applet_output) {
        return None;
    }

    let current_mode = info
        .modes
        .iter()
        .find(|mode| mode.current)
        .map(|mode| mode.dimensions);
    let height = popup::output_logical_height(info.logical_size, current_mode, info.scale_factor)?;

    record_output_height(height).then_some(Message::Tick)
}

fn destroy_popup(id: window::Id) -> Task<Message> {
    cosmic::task::message(cosmic::Action::Surface(
        cosmic::surface::action::destroy_popup::<Message>(id),
    ))
}

/// Scrolls the popup back to its first row, so the new page starts at the top.
fn scroll_to_top() -> Task<Message> {
    snap_to(popup_scroll_id(), RelativeOffset::START.into())
}

/// Launches the first installed system monitor, detached from the applet.
fn launch_system_monitor() {
    for binary in SYSTEM_MONITORS {
        let Some(path) = find_on_path(binary) else {
            continue;
        };

        match Command::new(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(mut child) => {
                // The applet is long-lived: reap the child so it never lingers
                // as a zombie in the panel's process tree.
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return;
            }
            Err(err) => {
                tracing::warn!(%err, binary = %path.display(), "could not launch system monitor");
            }
        }
    }

    tracing::warn!(
        candidates = SYSTEM_MONITORS.len(),
        "no system monitor could be launched"
    );
}

fn find_on_path(binary: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(binary))
        .find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_app() -> CosmicStatsApp {
        let (app, _task) = CosmicStatsApp::init(Core::default(), ());
        app
    }

    #[test]
    fn init_collects_before_the_first_frame() {
        let app = new_app();

        // The panel must never render zeros for sources that have absolute
        // values: RAM, uptime and the CPU model are readable on any tick.
        assert!(app.snapshot.memory.total_bytes > 0);
        assert!(app.snapshot.memory.used_bytes <= app.snapshot.memory.total_bytes);
        assert!(app.snapshot.uptime_secs > 0);
        assert!(!app.snapshot.cpu.model.is_empty());
        assert!(!app.snapshot.disk.mounts.is_empty());

        // A closed popup means no background process scanning.
        assert!(app.snapshot.processes.is_empty());
        assert_eq!(app.snapshot.last_process_scan, None);

        assert_eq!(app.popup, None);
        assert_eq!(app.active_view, PopupView::Module(ModuleKind::Cpu));
    }

    #[test]
    fn both_surfaces_build_without_a_display() {
        // Element construction is pure widget-tree building: it must not need a
        // renderer or a display, or the first frame of every panel would panic.
        let idle = new_app();
        {
            let _panel = idle.view();
        }

        // Opening a tab collects for it, then both surfaces render again with a
        // popup on screen.
        let mut open = new_app();
        let _open = open.update(Message::TogglePopup(ModuleKind::Disk));
        let _panel = open.view();
        let _popup = open.view_window(window::Id::unique());
    }

    #[test]
    fn popup_toggles_between_modules_and_closes_on_the_same_one() {
        let mut app = new_app();

        // Opening the RAM page scans processes immediately instead of waiting
        // for the next tick.
        let _open = app.update(Message::TogglePopup(ModuleKind::Ram));
        assert!(app.popup.is_some());
        assert_eq!(app.active_view, PopupView::Module(ModuleKind::Ram));
        assert!(app.snapshot.last_process_scan.is_some());

        // A different module switches the page of the popup already on screen.
        let first = app.popup;
        let _switch = app.update(Message::TogglePopup(ModuleKind::Gpu));
        assert_eq!(app.popup, first);
        assert_eq!(app.active_view, PopupView::Module(ModuleKind::Gpu));

        // The same module a second time closes it.
        let _close = app.update(Message::TogglePopup(ModuleKind::Gpu));
        assert_eq!(app.popup, None);

        // The header tabs of the popup, and the fallback "STATS" button of a
        // panel with every module disabled, both arrive as `SelectPopupView`.
        let _reopen = app.update(Message::SelectPopupView(PopupView::Settings));
        assert!(app.popup.is_some());
        assert_eq!(app.active_view, PopupView::Settings);

        // Closing from the compositor only clears the matching id.
        let id = app.popup.expect("popup is open");
        let _ignored = app.update(Message::PopupClosed(window::Id::unique()));
        assert_eq!(app.popup, Some(id));
        let _closed = app.update(Message::PopupClosed(id));
        assert_eq!(app.popup, None);
    }

    #[test]
    fn sensor_rows_expand_and_collapse() {
        let mut app = new_app();
        let id = "k10temp:Tctl".to_string();

        let _expand = app.update(Message::ToggleSensorExpand(id.clone()));
        assert!(app.popup_ui.expanded_sensors.contains(&id));

        let _collapse = app.update(Message::ToggleSensorExpand(id.clone()));
        assert!(!app.popup_ui.expanded_sensors.contains(&id));
    }

    #[test]
    fn expanded_sensor_rows_are_pruned_when_the_sensor_is_gone() {
        let mut app = new_app();
        let live = app
            .snapshot
            .sensors
            .readings
            .first()
            .map(|reading| reading.id.clone());

        app.popup_ui
            .expanded_sensors
            .insert("nvme:nvme9:temp1".to_string());
        if let Some(live) = &live {
            app.popup_ui.expanded_sensors.insert(live.clone());
        }

        let _tick = app.update(Message::Tick);

        assert!(
            !app.popup_ui.expanded_sensors.contains("nvme:nvme9:temp1"),
            "an unplugged sensor must not keep an expanded row"
        );
        if let Some(live) = live {
            assert!(
                app.popup_ui.expanded_sensors.contains(&live),
                "a sensor that is still reporting keeps its expanded row"
            );
        }
    }

    #[test]
    fn the_fallback_button_toggles_the_settings_page() {
        let mut app = new_app();

        // The `"STATS"` button opens settings.
        let _open = app.update(Message::ToggleSettingsPopup);
        assert!(app.popup.is_some());
        assert_eq!(app.active_view, PopupView::Settings);

        // Pressing it again closes: with every module disabled there is no other
        // way back out of the popup.
        let _close = app.update(Message::ToggleSettingsPopup);
        assert_eq!(app.popup, None);

        // From a module page it switches the page of the window already open.
        let _module = app.update(Message::TogglePopup(ModuleKind::Cpu));
        let first = app.popup;
        let _settings = app.update(Message::ToggleSettingsPopup);
        assert_eq!(app.popup, first);
        assert_eq!(app.active_view, PopupView::Settings);
    }
}
