//! Pure geometric SVG chart and micro-icon generators.
//!
//! `resvg` (used by `iced`'s SVG widget) does not reliably resolve system font
//! families, so **no `<text>` elements are ever emitted here**. Every numeric
//! readout is rendered via native `cosmic::widget::text` in `panel.rs` / `popup.rs`.

use std::f32::consts::PI;
use std::fmt::Write as _;

use cosmic::iced::Color;

use crate::ui::theme::UiPalette;

#[inline]
fn sanitize_dim(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        fallback
    }
}

#[inline]
fn sanitize_f32(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

#[inline]
fn sanitize_f64(v: f64) -> f64 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

#[inline]
fn sanitize_alpha(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        fallback
    }
}

#[inline]
fn alpha_str(c: Color) -> String {
    format!("{:.3}", sanitize_alpha(c.a, 1.0))
}

/// Opacity that was computed from a color (a fill alpha times the color's own
/// alpha, say) rather than read off one. A `NaN` here would emit an attribute
/// every SVG parser rejects, so it becomes invisible instead.
#[inline]
fn opacity_str(value: f32) -> String {
    format!("{:.3}", sanitize_alpha(value, 0.0))
}

fn svg_open(width: f32, height: f32) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.2} {height:.2}" width="{width:.2}" height="{height:.2}">"#
    )
}

fn push_frame(out: &mut String, width: f32, height: f32, border: Option<Color>) {
    if let Some(bc) = border {
        let hex = UiPalette::color_to_hex(bc);
        let op = alpha_str(bc);
        let rw = (width - 1.0).max(0.5);
        let rh = (height - 1.0).max(0.5);
        let _ = write!(
            out,
            r#"<rect x="0.50" y="0.50" width="{rw:.2}" height="{rh:.2}" rx="2.00" ry="2.00" fill="none" stroke="{hex}" stroke-opacity="{op}" stroke-width="1.00"/>"#
        );
    }
}

#[derive(Clone, Copy)]
struct PlotRect {
    x0: f32,
    y0: f32,
    iw: f32,
    ih: f32,
}

fn append_area_and_line(
    out: &mut String,
    values: &[f32],
    max_val: f32,
    rect: PlotRect,
    stroke: Color,
    fill_alpha: f32,
    stroke_width: f32,
) {
    if values.is_empty() {
        return;
    }

    let PlotRect { x0, y0, iw, ih } = rect;
    let y_bottom = y0 + ih;
    let pts: Vec<(f32, f32)> = if values.len() == 1 {
        let norm = (sanitize_f32(values[0]) / max_val).clamp(0.0, 1.0);
        let y = y_bottom - norm * ih;
        vec![(x0, y), (x0 + iw, y)]
    } else {
        let denom = (values.len() - 1) as f32;
        values
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let x = x0 + (i as f32 / denom) * iw;
                let norm = (sanitize_f32(v) / max_val).clamp(0.0, 1.0);
                let y = y_bottom - norm * ih;
                (x, y)
            })
            .collect()
    };

    let hex = UiPalette::color_to_hex(stroke);
    let fill_opacity = sanitize_alpha(fill_alpha * stroke.a, 0.0);

    if fill_opacity > 0.001 {
        let fill_op = opacity_str(fill_opacity);
        let mut area_d = String::new();
        let _ = write!(area_d, "M {x0:.2},{y_bottom:.2}");
        for &(x, y) in &pts {
            let _ = write!(area_d, " L {x:.2},{y:.2}");
        }
        let last_x = pts.last().map(|p| p.0).unwrap_or(x0 + iw);
        let _ = write!(area_d, " L {last_x:.2},{y_bottom:.2} Z");
        let _ = write!(
            out,
            r#"<path d="{area_d}" fill="{hex}" fill-opacity="{fill_op}"/>"#
        );
    }

    let mut line_d = String::new();
    for (i, &(x, y)) in pts.iter().enumerate() {
        if i == 0 {
            let _ = write!(line_d, "M {x:.2},{y:.2}");
        } else {
            let _ = write!(line_d, " L {x:.2},{y:.2}");
        }
    }
    let stroke_op = alpha_str(stroke);
    let _ = write!(
        out,
        r#"<path d="{line_d}" fill="none" stroke="{hex}" stroke-opacity="{stroke_op}" stroke-width="{stroke_width:.2}" stroke-linecap="round" stroke-linejoin="round"/>"#
    );
}

/// Generate a crisp line + area SVG chart (`exelban/stats` `LineChart.swift` style).
///
/// `values` is oldest-to-newest. Optional `secondary` overlays a second series
/// (e.g. System CPU inside Total CPU, or Swap inside RAM) on the same scale.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn line_chart_svg(
    values: &[f32],
    max_val: f32,
    width: f32,
    height: f32,
    stroke: Color,
    fill_alpha: f32,
    border: Option<Color>,
    secondary: Option<(&[f32], Color)>,
) -> String {
    let w = sanitize_dim(width, 34.0);
    let h = sanitize_dim(height, 18.0);
    let max_val = if max_val.is_finite() && max_val > 0.0 {
        max_val
    } else {
        100.0
    };

    let rect = if border.is_some() {
        PlotRect {
            x0: 1.5,
            y0: 1.5,
            iw: (w - 3.0).max(1.0),
            ih: (h - 3.0).max(1.0),
        }
    } else {
        PlotRect {
            x0: 0.5,
            y0: 1.0,
            iw: (w - 1.0).max(1.0),
            ih: (h - 2.0).max(1.0),
        }
    };

    let mut out = svg_open(w, h);
    append_area_and_line(&mut out, values, max_val, rect, stroke, fill_alpha, 1.35);

    if let Some((sec_vals, sec_color)) = secondary {
        append_area_and_line(
            &mut out,
            sec_vals,
            max_val,
            rect,
            sec_color,
            (fill_alpha * 0.65).clamp(0.0, 1.0),
            1.15,
        );
    }

    push_frame(&mut out, w, h, border);
    out.push_str("</svg>");
    out
}

/// Mirrored upload/download or read/write rate chart (`NetworkChart.swift` style).
///
/// `top_values` grows upward from the horizontal midline; `bottom_values` grows
/// downward from the midline. Auto-scales cleanly with a 1024 B/s floor.
#[must_use]
pub fn dual_rate_chart_svg(
    top_values: &[f64],
    bottom_values: &[f64],
    width: f32,
    height: f32,
    top_color: Color,
    bottom_color: Color,
    border: Option<Color>,
) -> String {
    let w = sanitize_dim(width, 40.0);
    let h = sanitize_dim(height, 20.0);

    let peak = top_values
        .iter()
        .chain(bottom_values.iter())
        .map(|&v| sanitize_f64(v))
        .fold(1024.0_f64, f64::max);

    let (x0, y0, iw, ih) = if border.is_some() {
        (1.5, 1.5, (w - 3.0).max(1.0), (h - 3.0).max(2.0))
    } else {
        (0.5, 1.0, (w - 1.0).max(1.0), (h - 2.0).max(2.0))
    };

    let cy = y0 + ih * 0.5;
    let half_h = (ih * 0.5 - 0.5).max(0.5);

    let mut out = svg_open(w, h);

    // Subtle center baseline.
    let mid_color = border.unwrap_or(top_color);
    let mid_hex = UiPalette::color_to_hex(mid_color);
    let _ = write!(
        out,
        r#"<line x1="{x0:.2}" y1="{cy:.2}" x2="{x1:.2}" y2="{cy:.2}" stroke="{mid_hex}" stroke-opacity="0.22" stroke-width="0.75"/>"#,
        x1 = x0 + iw
    );

    let span = MirroredSpan {
        x0,
        iw,
        cy,
        half_h,
        upward: true,
    };
    append_mirrored_half(&mut out, top_values, peak, span, top_color);
    append_mirrored_half(
        &mut out,
        bottom_values,
        peak,
        MirroredSpan {
            upward: false,
            ..span
        },
        bottom_color,
    );

    push_frame(&mut out, w, h, border);
    out.push_str("</svg>");
    out
}

#[derive(Clone, Copy)]
struct MirroredSpan {
    x0: f32,
    iw: f32,
    cy: f32,
    half_h: f32,
    upward: bool,
}

fn append_mirrored_half(
    out: &mut String,
    values: &[f64],
    peak: f64,
    span: MirroredSpan,
    color: Color,
) {
    if values.is_empty() {
        return;
    }

    let MirroredSpan {
        x0,
        iw,
        cy,
        half_h,
        upward,
    } = span;

    let pts: Vec<(f32, f32)> = if values.len() == 1 {
        let norm = (sanitize_f64(values[0]) / peak).clamp(0.0, 1.0) as f32;
        let y = if upward {
            cy - norm * half_h
        } else {
            cy + norm * half_h
        };
        vec![(x0, y), (x0 + iw, y)]
    } else {
        let denom = (values.len() - 1) as f32;
        values
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let x = x0 + (i as f32 / denom) * iw;
                let norm = (sanitize_f64(v) / peak).clamp(0.0, 1.0) as f32;
                let y = if upward {
                    cy - norm * half_h
                } else {
                    cy + norm * half_h
                };
                (x, y)
            })
            .collect()
    };

    let hex = UiPalette::color_to_hex(color);
    let fill_op = opacity_str(color.a * 0.24);
    let stroke_op = alpha_str(color);

    let mut area_d = String::new();
    let _ = write!(area_d, "M {x0:.2},{cy:.2}");
    for &(x, y) in &pts {
        let _ = write!(area_d, " L {x:.2},{y:.2}");
    }
    let last_x = pts.last().map(|p| p.0).unwrap_or(x0 + iw);
    let _ = write!(area_d, " L {last_x:.2},{cy:.2} Z");
    let _ = write!(
        out,
        r#"<path d="{area_d}" fill="{hex}" fill-opacity="{fill_op}"/>"#
    );

    let mut line_d = String::new();
    for (i, &(x, y)) in pts.iter().enumerate() {
        if i == 0 {
            let _ = write!(line_d, "M {x:.2},{y:.2}");
        } else {
            let _ = write!(line_d, " L {x:.2},{y:.2}");
        }
    }
    let _ = write!(
        out,
        r#"<path d="{line_d}" fill="none" stroke="{hex}" stroke-opacity="{stroke_op}" stroke-width="1.20" stroke-linecap="round" stroke-linejoin="round"/>"#
    );
}

/// Vertical bar chart (`BarChart.swift` + popup per-core columns).
///
/// Expects percentages in `0.0..=100.0`.
#[must_use]
pub fn bar_chart_svg(
    bars: &[f32],
    width: f32,
    height: f32,
    fill: Color,
    track: Color,
    border: Option<Color>,
) -> String {
    let w = sanitize_dim(width, 28.0);
    let h = sanitize_dim(height, 18.0);

    let (x0, y0, iw, ih) = if border.is_some() {
        (1.5, 1.5, (w - 3.0).max(1.0), (h - 3.0).max(1.0))
    } else {
        (0.5, 0.5, (w - 1.0).max(1.0), (h - 1.0).max(1.0))
    };

    let mut out = svg_open(w, h);
    let track_hex = UiPalette::color_to_hex(track);
    let track_op = alpha_str(track);
    let fill_hex = UiPalette::color_to_hex(fill);
    let fill_op = alpha_str(fill);

    if bars.is_empty() {
        let r = (iw.min(3.0) * 0.5).max(0.5);
        let _ = write!(
            out,
            r#"<rect x="{x0:.2}" y="{y0:.2}" width="{iw:.2}" height="{ih:.2}" rx="{r:.2}" ry="{r:.2}" fill="{track_hex}" fill-opacity="{track_op}"/>"#
        );
    } else {
        let n = bars.len();
        let slot = iw / n as f32;
        // 64 cores in a 40 px chart leave less than a gap per core: keeping the
        // gap would make every bar wider than its slot and smear the neighbours
        // together, so below 2.5 px per slot the slot itself is the bar.
        let bar_w = if slot < 2.5 {
            slot.max(0.5)
        } else {
            let gap = if n <= 1 {
                0.0
            } else if n <= 8 {
                1.4
            } else {
                0.8
            };
            let total_gaps = gap * (n.saturating_sub(1) as f32);
            ((iw - total_gaps) / n as f32).max(1.0)
        };
        let step = if n > 1 {
            (iw - bar_w) / (n - 1) as f32
        } else {
            0.0
        };
        let r = (bar_w * 0.25).clamp(0.4, 2.0);

        for (i, &pct) in bars.iter().enumerate() {
            let bx = x0 + i as f32 * step;
            let _ = write!(
                out,
                r#"<rect x="{bx:.2}" y="{y0:.2}" width="{bar_w:.2}" height="{ih:.2}" rx="{r:.2}" ry="{r:.2}" fill="{track_hex}" fill-opacity="{track_op}"/>"#
            );

            let clamped = sanitize_f32(pct).min(100.0);
            if clamped > 0.1 {
                let bh = ((clamped / 100.0) * ih).max(1.2).min(ih);
                let by = y0 + (ih - bh);
                let br = r.min(bh * 0.5);
                let _ = write!(
                    out,
                    r#"<rect x="{bx:.2}" y="{by:.2}" width="{bar_w:.2}" height="{bh:.2}" rx="{br:.2}" ry="{br:.2}" fill="{fill_hex}" fill-opacity="{fill_op}"/>"#
                );
            }
        }
    }

    push_frame(&mut out, w, h, border);
    out.push_str("</svg>");
    out
}

/// Classic popup dashboard donut ring starting at 12 o'clock (`-90°`).
///
/// `pct` is `0.0..=100.0`. Optional `secondary` overlays a subset percentage
/// (e.g. System CPU inside Total CPU, or Cache inside Used RAM).
#[must_use]
pub fn donut_chart_svg(
    pct: f32,
    size: f32,
    stroke_width: f32,
    primary: Color,
    track: Color,
    secondary: Option<(f32, Color)>,
) -> String {
    let s = sanitize_dim(size, 76.0);
    // `clamp` panics when its upper bound is below its lower one, which a size
    // under ~2.2 px would produce.
    let sw = sanitize_dim(stroke_width, 8.0).clamp(1.0, (s * 0.45).max(1.0));
    let cx = s * 0.5;
    let cy = s * 0.5;
    let r = ((s - sw) * 0.5).max(1.0);
    let circumference = 2.0 * PI * r;

    let mut out = svg_open(s, s);

    // Track ring
    let track_hex = UiPalette::color_to_hex(track);
    let track_op = alpha_str(track);
    let _ = write!(
        out,
        r#"<circle cx="{cx:.2}" cy="{cy:.2}" r="{r:.2}" fill="none" stroke="{track_hex}" stroke-opacity="{track_op}" stroke-width="{sw:.2}"/>"#
    );

    let clamped_pct = sanitize_f32(pct).min(100.0);
    if clamped_pct > 0.05 {
        let dash = (clamped_pct / 100.0) * circumference;
        let rem = (circumference - dash).max(0.0);
        let p_hex = UiPalette::color_to_hex(primary);
        let p_op = alpha_str(primary);
        let _ = write!(
            out,
            r#"<circle cx="{cx:.2}" cy="{cy:.2}" r="{r:.2}" fill="none" stroke="{p_hex}" stroke-opacity="{p_op}" stroke-width="{sw:.2}" stroke-linecap="round" stroke-dasharray="{dash:.2} {rem:.2}" transform="rotate(-90 {cx:.2} {cy:.2})"/>"#
        );
    }

    if let Some((sec_pct, sec_color)) = secondary {
        let clamped_sec = sanitize_f32(sec_pct).min(clamped_pct);
        if clamped_sec > 0.05 {
            let dash = (clamped_sec / 100.0) * circumference;
            let rem = (circumference - dash).max(0.0);
            let s_hex = UiPalette::color_to_hex(sec_color);
            let s_op = alpha_str(sec_color);
            let _ = write!(
                out,
                r#"<circle cx="{cx:.2}" cy="{cy:.2}" r="{r:.2}" fill="none" stroke="{s_hex}" stroke-opacity="{s_op}" stroke-width="{sw:.2}" stroke-linecap="round" stroke-dasharray="{dash:.2} {rem:.2}" transform="rotate(-90 {cx:.2} {cy:.2})"/>"#
            );
        }
    }

    out.push_str("</svg>");
    out
}

/// Horizontal rounded breakdown bar (RAM App/Cache, VRAM Used, Disk Used/Free).
///
/// Segment values are percentages (`0.0..=100.0`), clamped so total never
/// exceeds `100%`.
#[must_use]
pub fn segmented_bar_svg(
    segments: &[(f32, Color)],
    width: f32,
    height: f32,
    track: Color,
) -> String {
    let w = sanitize_dim(width, 280.0);
    let h = sanitize_dim(height, 8.0);
    let r = (h * 0.5).clamp(1.0, 6.0);

    let mut out = svg_open(w, h);
    let track_hex = UiPalette::color_to_hex(track);
    let track_op = alpha_str(track);

    let _ = write!(
        out,
        r#"<defs><clipPath id="seg-clip"><rect x="0.00" y="0.00" width="{w:.2}" height="{h:.2}" rx="{r:.2}" ry="{r:.2}"/></clipPath></defs>"#
    );
    let _ = write!(
        out,
        r#"<rect x="0.00" y="0.00" width="{w:.2}" height="{h:.2}" rx="{r:.2}" ry="{r:.2}" fill="{track_hex}" fill-opacity="{track_op}"/>"#
    );

    out.push_str(r#"<g clip-path="url(#seg-clip)">"#);
    let mut cur_x = 0.0_f32;
    for &(seg_pct, color) in segments {
        if cur_x >= w {
            break;
        }
        let pct = sanitize_f32(seg_pct).min(100.0);
        if pct <= 0.05 {
            continue;
        }
        let seg_w = ((pct / 100.0) * w).min(w - cur_x).max(0.0);
        if seg_w <= 0.05 {
            continue;
        }
        let hex = UiPalette::color_to_hex(color);
        let op = alpha_str(color);
        let _ = write!(
            out,
            r#"<rect x="{cur_x:.2}" y="0.00" width="{seg_w:.2}" height="{h:.2}" fill="{hex}" fill-opacity="{op}"/>"#
        );
        cur_x += seg_w;
    }
    out.push_str("</g></svg>");
    out
}

/// Tiny crisp up/down geometric arrow icon for compact two-row I/O rows.
#[must_use]
pub fn arrow_icon_svg(up: bool, size: f32, color: Color) -> String {
    let s = sanitize_dim(size, 9.0);
    let hex = UiPalette::color_to_hex(color);
    let op = alpha_str(color);
    let cx = s * 0.5;
    let sw = (s * 0.16).clamp(1.0, 2.0);
    let top_y = s * 0.18;
    let bot_y = s * 0.82;
    let wing_dx = s * 0.28;
    let head_dy = s * 0.28;

    let mut out = svg_open(s, s);
    if up {
        let head_y = top_y + head_dy;
        let lx = cx - wing_dx;
        let rx = cx + wing_dx;
        let _ = write!(
            out,
            r#"<path d="M {cx:.2},{bot_y:.2} L {cx:.2},{top_y:.2} M {lx:.2},{head_y:.2} L {cx:.2},{top_y:.2} L {rx:.2},{head_y:.2}" fill="none" stroke="{hex}" stroke-opacity="{op}" stroke-width="{sw:.2}" stroke-linecap="round" stroke-linejoin="round"/>"#
        );
    } else {
        let head_y = bot_y - head_dy;
        let lx = cx - wing_dx;
        let rx = cx + wing_dx;
        let _ = write!(
            out,
            r#"<path d="M {cx:.2},{top_y:.2} L {cx:.2},{bot_y:.2} M {lx:.2},{head_y:.2} L {cx:.2},{bot_y:.2} L {rx:.2},{head_y:.2}" fill="none" stroke="{hex}" stroke-opacity="{op}" stroke-width="{sw:.2}" stroke-linecap="round" stroke-linejoin="round"/>"#
        );
    }
    out.push_str("</svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_valid_svg(svg: &str) {
        assert!(svg.starts_with("<svg "), "missing <svg opening: {svg}");
        assert!(svg.ends_with("</svg>"), "missing </svg> closing: {svg}");
        assert!(
            !svg.contains("<text"),
            "SVG must never contain <text> elements: {svg}"
        );
        assert!(
            !svg.contains("NaN") && !svg.contains("inf"),
            "SVG contains non-finite coordinates: {svg}"
        );
    }

    #[test]
    fn line_chart_handles_edge_cases_and_secondary() {
        let c1 = Color::from_rgb(0.2, 0.7, 1.0);
        let c2 = Color::from_rgb(1.0, 0.4, 0.4);
        let border = Color::from_rgba(1.0, 1.0, 1.0, 0.3);

        assert_valid_svg(&line_chart_svg(
            &[],
            100.0,
            34.0,
            18.0,
            c1,
            0.2,
            Some(border),
            None,
        ));
        assert_valid_svg(&line_chart_svg(
            &[42.0],
            100.0,
            34.0,
            18.0,
            c1,
            0.2,
            None,
            None,
        ));
        assert_valid_svg(&line_chart_svg(
            &[f32::NAN, -10.0, 50.0, 145.0, f32::INFINITY],
            0.0,
            0.0,
            -5.0,
            c1,
            0.25,
            Some(border),
            Some((&[5.0, 12.0, 20.0], c2)),
        ));
    }

    #[test]
    fn dual_rate_chart_handles_empty_single_zero_and_non_finite() {
        let top = Color::from_rgb(0.95, 0.3, 0.3);
        let bot = Color::from_rgb(0.3, 0.7, 1.0);

        assert_valid_svg(&dual_rate_chart_svg(&[], &[], 40.0, 20.0, top, bot, None));
        assert_valid_svg(&dual_rate_chart_svg(
            &[0.0],
            &[512.0],
            40.0,
            20.0,
            top,
            bot,
            Some(top),
        ));
        assert_valid_svg(&dual_rate_chart_svg(
            &[f64::NAN, -50.0, 2_000_000.0, f64::INFINITY],
            &[0.0, 5_000_000.0, 120_000.0],
            280.0,
            72.0,
            top,
            bot,
            None,
        ));
    }

    #[test]
    fn bar_chart_handles_empty_single_and_many_cores() {
        let fill = Color::from_rgb(0.2, 0.8, 0.5);
        let track = Color::from_rgba(1.0, 1.0, 1.0, 0.12);

        assert_valid_svg(&bar_chart_svg(&[], 24.0, 18.0, fill, track, None));
        assert_valid_svg(&bar_chart_svg(
            &[55.0],
            12.0,
            18.0,
            fill,
            track,
            Some(track),
        ));
        let cores = vec![
            0.0,
            12.5,
            130.0,
            f32::NAN,
            77.0,
            99.9,
            5.0,
            44.0,
            100.0,
            0.0,
            20.0,
            60.0,
        ];
        assert_valid_svg(&bar_chart_svg(&cores, 44.0, 18.0, fill, track, Some(track)));
    }

    /// `(x, width)` of every bar rect in the markup, the frame excluded.
    fn bar_rects(svg: &str) -> Vec<(f32, f32)> {
        let mut rects = Vec::new();
        for chunk in svg.split("<rect ").skip(1) {
            if chunk.contains("fill=\"none\"") {
                continue;
            }
            if let (Some(x), Some(w)) = (attribute(chunk, "x"), attribute(chunk, "width")) {
                rects.push((x, w));
            }
        }
        rects
    }

    fn attribute(chunk: &str, name: &str) -> Option<f32> {
        chunk
            .split_once(&format!("{name}=\""))?
            .1
            .split_once('"')?
            .0
            .parse()
            .ok()
    }

    #[test]
    fn dense_bar_charts_never_overlap() {
        let fill = Color::from_rgb(0.2, 0.8, 0.5);
        let track = Color::from_rgba(1.0, 1.0, 1.0, 0.12);
        let cores: Vec<f32> = (0..64).map(|core| (core * 7 % 100) as f32).collect();

        let svg = bar_chart_svg(&cores, 40.0, 18.0, fill, track, Some(track));
        assert_valid_svg(&svg);

        // Sort and collapse the track/fill pair each bar emits.
        let mut rects = bar_rects(&svg);
        rects.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        rects.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
        assert!(rects.len() >= cores.len(), "got {} rects", rects.len());

        for pair in rects.windows(2) {
            let (x, w) = pair[0];
            let next_x = pair[1].0;
            assert!(
                next_x >= x + w - 0.02,
                "bars overlap at 64 cores: {x:.2}+{w:.2} > {next_x:.2}"
            );
        }
        let (last_x, last_w) = rects[cores.len() - 1];
        assert!(last_x + last_w <= 40.0, "the last bar left the chart");
    }

    #[test]
    fn tiny_donuts_do_not_panic_and_non_finite_opacity_stays_valid() {
        let primary = Color::from_rgb(0.22, 0.74, 0.97);
        let track = Color::from_rgba(1.0, 1.0, 1.0, 0.12);

        // `clamp(1.0, size * 0.45)` used to panic for any size below ~2.2 px.
        for size in [0.0, 1.0, 2.0, 2.2, 4.0] {
            assert_valid_svg(&donut_chart_svg(50.0, size, 8.0, primary, track, None));
        }

        // A NaN alpha must not reach an attribute: the area is simply not drawn.
        let nan = Color {
            a: f32::NAN,
            ..primary
        };
        let line = line_chart_svg(
            &[1.0, 2.0, 3.0],
            10.0,
            40.0,
            18.0,
            nan,
            0.2,
            None,
            Some((&[1.0, 2.0], nan)),
        );
        assert_valid_svg(&line);
        assert!(
            !line.contains("fill-opacity=\"0.000\""),
            "a NaN alpha drew an invisible area instead of none"
        );
    }

    #[test]
    fn donut_and_segmented_and_arrow_are_valid() {
        let primary = Color::from_rgb(0.22, 0.74, 0.97);
        let secondary = Color::from_rgb(0.97, 0.44, 0.44);
        let track = Color::from_rgba(1.0, 1.0, 1.0, 0.12);

        assert_valid_svg(&donut_chart_svg(0.0, 76.0, 8.0, primary, track, None));
        assert_valid_svg(&donut_chart_svg(
            135.0,
            76.0,
            8.0,
            primary,
            track,
            Some((25.0, secondary)),
        ));
        assert_valid_svg(&donut_chart_svg(
            f32::NAN,
            76.0,
            8.0,
            primary,
            track,
            Some((f32::INFINITY, secondary)),
        ));

        assert_valid_svg(&segmented_bar_svg(&[], 260.0, 8.0, track));
        assert_valid_svg(&segmented_bar_svg(
            &[(40.0, primary), (80.0, secondary), (f32::NAN, primary)],
            260.0,
            10.0,
            track,
        ));

        assert_valid_svg(&arrow_icon_svg(true, 9.0, primary));
        assert_valid_svg(&arrow_icon_svg(false, 9.0, secondary));
    }
}
