//! Every interaction the applet can receive.
//!
//! Mutations that only touch settings are mapped onto [`crate::config::Config`]
//! in `update`; nothing here carries a payload a widget could not produce
//! (no `&mut`, no closures), so messages stay cloneable across surfaces.

use cosmic::iced::window;

use crate::config::{ColorMode, DiskMiniMetric, ModuleKind, WidgetStyle};

/// Which page a popup window is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupView {
    Module(ModuleKind),
    Settings,
}

#[derive(Debug, Clone)]
pub enum Message {
    /// Collector tick, driven by the subscription at
    /// `Config::update_interval_secs`.
    Tick,
    /// Open or close the popup for one module. Two clicks on the same module
    /// toggle it closed; a different module switches the page.
    TogglePopup(ModuleKind),
    /// Switch the popup to another page in place.
    SelectPopupView(PopupView),
    /// Open the settings page, or close it when it is already the open page.
    ///
    /// The `"STATS"` button of a panel with every module disabled has no module
    /// to toggle, so it needs its own way back out.
    ToggleSettingsPopup,
    /// A popup window was closed by the compositor.
    PopupClosed(window::Id),
    ToggleModule(ModuleKind, bool),
    MoveModuleUp(ModuleKind),
    MoveModuleDown(ModuleKind),
    SetWidgetStyle(ModuleKind, WidgetStyle),
    SetShowLabel(ModuleKind, bool),
    SetPerCoreBars(bool),
    SetDiskMiniMetric(DiskMiniMetric),
    SetColorMode(ColorMode),
    SetHighLoadAccent(bool),
    SetUpdateInterval(u64),
    /// `None` restores automatic interface selection.
    SelectNetworkInterface(Option<String>),
    /// Zero the session up/down counters.
    ResetNetworkSession,
    /// Expand or collapse one sensor row in the temperature module.
    ToggleSensorExpand(String),
    /// Launch the COSMIC system monitor for the full picture.
    OpenSystemMonitor,
}
