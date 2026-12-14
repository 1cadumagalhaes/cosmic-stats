//! Semantic color palette and theme helpers for `cosmic-stats`.
//!
//! Panel widgets obey the user's [`ColorMode`] (monochrome panel integration,
//! utilization ramp, or per-module semantic hues), while popup views share
//! cohesive card surfaces and subtle borders derived from the active
//! [`cosmic::Theme`].

use cosmic::Theme;
use cosmic::iced::Color;

use crate::config::{ColorMode, ModuleKind};

/// Resolved UI palette for the current COSMIC theme and user color settings.
#[derive(Debug, Clone, Copy)]
pub struct UiPalette {
    pub is_dark: bool,
    pub color_mode: ColorMode,
    pub high_load_accent: bool,
    pub fg: Color,
    pub fg_muted: Color,
    pub fg_subtle: Color,
    pub card_bg: Color,
    pub card_border: Color,
    pub track_bg: Color,
    pub accent: Color,
}

impl UiPalette {
    /// Resolve palette colors from the active COSMIC theme and user settings.
    #[must_use]
    pub fn from_theme(theme: &Theme, color_mode: ColorMode, high_load_accent: bool) -> Self {
        let cosmic = theme.cosmic();
        let is_dark = cosmic.is_dark;
        let fg: Color = cosmic.on_bg_color().into();
        let accent: Color = cosmic.accent_color().into();

        let fg_muted = Color {
            a: (fg.a * 0.62).clamp(0.0, 1.0),
            ..fg
        };
        let fg_subtle = Color {
            a: (fg.a * 0.30).clamp(0.0, 1.0),
            ..fg
        };

        let (card_bg, card_border, track_bg) = if is_dark {
            (
                Color::from_rgba(1.0, 1.0, 1.0, 0.05),
                Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                Color::from_rgba(1.0, 1.0, 1.0, 0.12),
            )
        } else {
            (
                Color::from_rgba(0.0, 0.0, 0.0, 0.04),
                Color::from_rgba(0.0, 0.0, 0.0, 0.08),
                Color::from_rgba(0.0, 0.0, 0.0, 0.12),
            )
        };

        Self {
            is_dark,
            color_mode,
            high_load_accent,
            fg,
            fg_muted,
            fg_subtle,
            card_bg,
            card_border,
            track_bg,
            accent,
        }
    }

    /// Accent color for a module given its current utilization percentage.
    #[must_use]
    pub fn module_color(&self, module: ModuleKind, pct: f32) -> Color {
        let pct = if pct.is_finite() {
            pct.clamp(0.0, 100.0)
        } else {
            0.0
        };

        match self.color_mode {
            ColorMode::Monochrome => {
                if self.high_load_accent && pct >= 95.0 {
                    hex(0xEF, 0x44, 0x44)
                } else if self.high_load_accent && pct >= 85.0 {
                    hex(0xF5, 0x9E, 0x0B)
                } else {
                    self.fg
                }
            }
            ColorMode::Utilization => {
                if pct >= 80.0 {
                    hex(0xEF, 0x44, 0x44)
                } else if pct >= 60.0 {
                    hex(0xF5, 0x9E, 0x0B)
                } else {
                    hex(0x3B, 0x82, 0xF6)
                }
            }
            ColorMode::Colored => semantic_module_color(module),
        }
    }

    /// Secondary series color (System CPU, Upload, Disk Write, VRAM, etc.).
    #[must_use]
    pub fn secondary_series_color(&self, module: ModuleKind) -> Color {
        if self.color_mode == ColorMode::Monochrome {
            return self.fg_muted;
        }
        semantic_secondary_color(module)
    }

    /// Primary color used inside popup dashboards/charts so details remain
    /// visually distinct even when the panel bar itself is monochrome.
    #[must_use]
    pub fn popup_primary_color(&self, module: ModuleKind, pct: f32) -> Color {
        match self.color_mode {
            ColorMode::Utilization => self.module_color(module, pct),
            ColorMode::Colored | ColorMode::Monochrome => semantic_module_color(module),
        }
    }

    /// Secondary color used inside popup dashboards/charts.
    #[must_use]
    pub fn popup_secondary_color(&self, module: ModuleKind) -> Color {
        semantic_secondary_color(module)
    }

    /// Positive/healthy accent (download, active, normal).
    #[must_use]
    pub fn ok_color(&self) -> Color {
        hex(0x22, 0xC5, 0x5E)
    }

    /// Warning accent.
    #[must_use]
    pub fn warn_color(&self) -> Color {
        hex(0xF5, 0x9E, 0x0B)
    }

    /// Critical/high-load accent.
    #[must_use]
    #[allow(dead_code, reason = "palette slot reserved for the high-load ramp")]
    pub fn danger_color(&self) -> Color {
        hex(0xEF, 0x44, 0x44)
    }

    /// Format a [`Color`] as `#RRGGBB`.
    #[must_use]
    pub fn color_to_hex(c: Color) -> String {
        let r = channel_u8(c.r);
        let g = channel_u8(c.g);
        let b = channel_u8(c.b);
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    /// Format a [`Color`] as `rgba(R,G,B,A)`.
    #[must_use]
    #[allow(
        dead_code,
        reason = "counterpart of `color_to_hex`, exercised by the tests"
    )]
    pub fn color_to_rgba(c: Color, alpha_override: Option<f32>) -> String {
        let r = channel_u8(c.r);
        let g = channel_u8(c.g);
        let b = channel_u8(c.b);
        let raw_a = alpha_override.unwrap_or(c.a);
        let a = if raw_a.is_finite() {
            raw_a.clamp(0.0, 1.0)
        } else {
            1.0
        };
        format!("rgba({r},{g},{b},{a:.3})")
    }
}

#[inline]
const fn hex(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

#[inline]
fn channel_u8(v: f32) -> u8 {
    let clamped = if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (clamped * 255.0).round() as u8
}

#[inline]
fn semantic_module_color(module: ModuleKind) -> Color {
    match module {
        ModuleKind::Cpu => hex(0x38, 0xBD, 0xF8),     // #38BDF8 sky
        ModuleKind::Ram => hex(0xA7, 0x8B, 0xFA),     // #A78BFA violet
        ModuleKind::Gpu => hex(0x34, 0xD3, 0x99),     // #34D399 emerald
        ModuleKind::Disk => hex(0xF5, 0x9E, 0x0B),    // #F59E0B amber
        ModuleKind::Network => hex(0x60, 0xA5, 0xFA), // #60A5FA blue
        ModuleKind::Sensors => hex(0xFB, 0x71, 0x85), // #FB7185 rose
    }
}

#[inline]
fn semantic_secondary_color(module: ModuleKind) -> Color {
    match module {
        ModuleKind::Cpu | ModuleKind::Gpu | ModuleKind::Sensors => hex(0xF8, 0x71, 0x71), // #F87171
        ModuleKind::Ram | ModuleKind::Disk | ModuleKind::Network => hex(0xFB, 0x92, 0x3C), // #FB923C
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_monochrome_uses_fg_unless_high_load_accent() {
        let theme = Theme::dark();
        let palette = UiPalette::from_theme(&theme, ColorMode::Monochrome, true);
        assert!(palette.is_dark);

        assert_eq!(palette.module_color(ModuleKind::Cpu, 42.0), palette.fg);
        assert_ne!(palette.module_color(ModuleKind::Cpu, 90.0), palette.fg);
        assert_eq!(
            palette.secondary_series_color(ModuleKind::Cpu),
            palette.fg_muted
        );

        let no_accent = UiPalette::from_theme(&theme, ColorMode::Monochrome, false);
        assert_eq!(no_accent.module_color(ModuleKind::Cpu, 99.0), no_accent.fg);
    }

    #[test]
    fn palette_utilization_and_colored_modes_produce_expected_hex() {
        let theme = Theme::light();
        let util = UiPalette::from_theme(&theme, ColorMode::Utilization, true);
        assert!(!util.is_dark);
        assert_eq!(
            UiPalette::color_to_hex(util.module_color(ModuleKind::Cpu, 20.0)),
            "#3B82F6"
        );
        assert_eq!(
            UiPalette::color_to_hex(util.module_color(ModuleKind::Cpu, 65.0)),
            "#F59E0B"
        );
        assert_eq!(
            UiPalette::color_to_hex(util.module_color(ModuleKind::Cpu, 85.0)),
            "#EF4444"
        );

        let colored = UiPalette::from_theme(&theme, ColorMode::Colored, false);
        assert_eq!(
            UiPalette::color_to_hex(colored.module_color(ModuleKind::Cpu, 10.0)),
            "#38BDF8"
        );
        assert_eq!(
            UiPalette::color_to_hex(colored.module_color(ModuleKind::Ram, 10.0)),
            "#A78BFA"
        );
        assert_eq!(
            UiPalette::color_to_hex(colored.module_color(ModuleKind::Gpu, 10.0)),
            "#34D399"
        );
        assert_eq!(
            UiPalette::color_to_hex(colored.module_color(ModuleKind::Disk, 10.0)),
            "#F59E0B"
        );
        assert_eq!(
            UiPalette::color_to_hex(colored.module_color(ModuleKind::Network, 10.0)),
            "#60A5FA"
        );
        assert_eq!(
            UiPalette::color_to_hex(colored.module_color(ModuleKind::Sensors, 10.0)),
            "#FB7185"
        );
    }

    #[test]
    fn color_formatting_handles_non_finite_inputs() {
        let c = Color::from_rgba(1.0, 0.5, 0.0, 0.25);
        assert_eq!(UiPalette::color_to_hex(c), "#FF8000");
        assert_eq!(
            UiPalette::color_to_rgba(c, Some(0.5)),
            "rgba(255,128,0,0.500)"
        );
        let weird = Color {
            r: f32::NAN,
            g: 0.0,
            b: 0.0,
            a: f32::INFINITY,
        };
        assert_eq!(UiPalette::color_to_rgba(weird, None), "rgba(0,0,0,1.000)");
    }
}
