//! Fixed-width text formatters.
//!
//! Every value the applet draws goes through one of these so the panel never
//! jitters: same unit, same decimal count, same digit count as the number
//! crosses a boundary. Units follow `exelban/stats`: binary for capacity,
//! decimal (SI) for network/disk rates.

/// Non-finite and negative samples collapse to zero rather than producing
/// `NaN%` or a negative byte count.
fn clamp_f32(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn clamp_f64(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// Percentages are bounded on both ends: a collector can overshoot, a display
/// cannot.
fn clamp_pct(value: f32) -> f32 {
    clamp_f32(value).min(100.0)
}

/// Round half away from zero at `places` decimals.
///
/// `format!("{:.1}")` rounds half to even, so `14.25` renders as `14.2` and
/// `14.5` as `14`. The panel needs the arithmetic answer (`15%`), and the same
/// answer in every locale, so rounding happens here instead of in the format
/// string.
fn round_to(value: f64, places: i32) -> f64 {
    let factor = 10f64.powi(places);
    (value * factor).round() / factor
}

/// One decimal place, with a trailing `.0` removed: `13.4` stays `13.4`,
/// `512.0` becomes `512`.
fn one_decimal(value: f64) -> String {
    let formatted = format!("{:.1}", round_to(value, 1));
    match formatted.strip_suffix(".0") {
        Some(trimmed) => trimmed.to_string(),
        None => formatted,
    }
}

/// Utilization as a whole percent, e.g. `"14%"`.
pub fn format_pct(pct: f32) -> String {
    format!("{}%", clamp_pct(pct).round() as i64)
}

/// Utilization with one decimal, for popup rows where a percent of a percent
/// matters, e.g. `"14.2%"`.
pub fn format_pct_1dp(pct: f32) -> String {
    let rounded = round_to(clamp_pct(pct) as f64, 1);
    format!("{rounded:.1}%")
}

/// Binary capacity with an explicit unit, e.g. `"0 B"`, `"512 KiB"`,
/// `"1.5 GiB"`, `"31.3 GiB"`.
pub fn format_bytes_iec(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];

    if bytes < 1024 {
        return format!("{bytes} B");
    }

    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }

    format!("{} {}", one_decimal(value), UNITS[unit])
}

/// Binary capacity without a space or `iB`, for narrow panel labels, e.g.
/// `"13.4G"`, `"512M"`, `"64K"`.
#[allow(
    dead_code,
    reason = "compact capacity formatter, kept with the rest of the format contract"
)]
pub fn format_bytes_compact(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["K", "M", "G", "T", "P"];

    if bytes < 1024 {
        return "0K".to_string();
    }

    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }

    format!("{}{}", one_decimal(value), UNITS[unit])
}

/// Decimal transfer rate with units, e.g. `"0 KB/s"`, `"840 KB/s"`,
/// `"1.2 MB/s"`, `"412 MB/s"`, `"1.4 GB/s"`.
pub fn format_rate_si(bytes_per_sec: f64) -> String {
    let rate = clamp_f64(bytes_per_sec);
    if rate < 1_000.0 {
        "0 KB/s".to_string()
    } else if rate < 1_000_000.0 {
        format!("{} KB/s", (rate / 1_000.0).round() as i64)
    } else if rate < 100_000_000.0 {
        format!("{:.1} MB/s", round_to(rate / 1_000_000.0, 1))
    } else if rate < 1_000_000_000.0 {
        format!("{} MB/s", (rate / 1_000_000.0).round() as i64)
    } else {
        format!("{:.1} GB/s", round_to(rate / 1_000_000_000.0, 1))
    }
}

/// Decimal transfer rate without units, for the two-row I/O widget, e.g.
/// `"0K"`, `"840K"`, `"1.2M"`, `"412M"`, `"1.4G"`.
pub fn format_rate_compact(bytes_per_sec: f64) -> String {
    let rate = clamp_f64(bytes_per_sec);
    if rate < 1_000.0 {
        "0K".to_string()
    } else if rate < 1_000_000.0 {
        format!("{}K", (rate / 1_000.0).round() as i64)
    } else if rate < 100_000_000.0 {
        format!("{:.1}M", round_to(rate / 1_000_000.0, 1))
    } else if rate < 1_000_000_000.0 {
        format!("{}M", (rate / 1_000_000.0).round() as i64)
    } else {
        format!("{:.1}G", round_to(rate / 1_000_000_000.0, 1))
    }
}

/// Celsius as a whole degree, e.g. `"48°C"`. Sign is preserved, so a cold room
/// sensor reads `"-5°C"` instead of being clamped to zero.
pub fn format_temp(c: f32) -> String {
    let celsius = if c.is_finite() { c } else { 0.0 };
    // `-0.4f32.round()` is `-0.0`; print a plain zero instead of `-0°C`.
    let rounded = celsius.round();
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    format!("{rounded:.0}°C")
}

/// Clock frequency: GHz with two decimals above 1000 MHz, otherwise whole
/// MHz, e.g. `"3.85 GHz"` or `"850 MHz"`.
pub fn format_freq_mhz(mhz: f32) -> String {
    let mhz = clamp_f32(mhz);
    if mhz >= 1000.0 {
        format!("{:.2} GHz", round_to((mhz / 1000.0) as f64, 2))
    } else {
        format!("{} MHz", mhz.round() as i64)
    }
}

/// Uptime at minute resolution, dropping empty leading units:
/// `"2d 4h 15m"`, `"4h 15m"`, `"15m"`.
pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let minutes = (secs % 3_600) / 60;

    if days > 0 {
        format!("{days}d {hours}h {minutes}m")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

/// Package power with one decimal, e.g. `"34.3 W"`.
pub fn format_power_w(watts: f32) -> String {
    format!("{:.1} W", round_to(clamp_f32(watts) as f64, 1))
}

/// Fan speed as a whole number, e.g. `"1420 RPM"`.
pub fn format_rpm(rpm: f32) -> String {
    format!("{} RPM", clamp_f32(rpm).round() as i64)
}

/// Truncate to `max_chars` characters (not bytes) with a trailing ellipsis, so
/// accented device and process names never split a code point.
pub fn truncate_name(name: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if name.chars().count() <= max_chars {
        return name.to_string();
    }

    let mut truncated: String = name.chars().take(max_chars - 1).collect();
    truncated.push('…');
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    const GIB: u64 = 1024 * MIB;

    #[test]
    fn percent_is_whole_and_clamped() {
        assert_eq!(format_pct(0.0), "0%");
        assert_eq!(format_pct(14.0), "14%");
        assert_eq!(format_pct(14.4), "14%");
        assert_eq!(format_pct(14.5), "15%");
        assert_eq!(format_pct(99.6), "100%");
        assert_eq!(format_pct(100.0), "100%");
        assert_eq!(format_pct(137.0), "100%");
        assert_eq!(format_pct(-4.0), "0%");
        assert_eq!(format_pct(f32::NAN), "0%");
        assert_eq!(format_pct(f32::INFINITY), "0%");
    }

    #[test]
    fn percent_one_decimal_is_clamped() {
        assert_eq!(format_pct_1dp(14.24), "14.2%");
        assert_eq!(format_pct_1dp(0.04), "0.0%");
        assert_eq!(format_pct_1dp(100.0), "100.0%");
        assert_eq!(format_pct_1dp(120.0), "100.0%");
        assert_eq!(format_pct_1dp(-1.0), "0.0%");
        assert_eq!(format_pct_1dp(f32::NAN), "0.0%");
    }

    #[test]
    fn bytes_iec_uses_binary_units() {
        assert_eq!(format_bytes_iec(0), "0 B");
        assert_eq!(format_bytes_iec(512), "512 B");
        assert_eq!(format_bytes_iec(1023), "1023 B");
        assert_eq!(format_bytes_iec(KIB), "1 KiB");
        assert_eq!(format_bytes_iec(KIB + 512), "1.5 KiB");
        assert_eq!(format_bytes_iec(512 * KIB), "512 KiB");
        assert_eq!(format_bytes_iec(GIB + GIB / 2), "1.5 GiB");
        assert_eq!(format_bytes_iec(31 * GIB + GIB / 3), "31.3 GiB");
        assert_eq!(format_bytes_iec(1024 * GIB), "1 TiB");
    }

    #[test]
    fn bytes_compact_drops_units_and_spaces() {
        assert_eq!(format_bytes_compact(0), "0K");
        assert_eq!(format_bytes_compact(1023), "0K");
        assert_eq!(format_bytes_compact(KIB), "1K");
        assert_eq!(format_bytes_compact(64 * KIB), "64K");
        assert_eq!(format_bytes_compact(512 * MIB), "512M");
        assert_eq!(format_bytes_compact(13 * GIB + GIB * 2 / 5), "13.4G");
        assert_eq!(format_bytes_compact(3 * 1024 * GIB), "3T");
    }

    #[test]
    fn rate_si_switches_units_at_boundaries() {
        assert_eq!(format_rate_si(0.0), "0 KB/s");
        assert_eq!(format_rate_si(999.0), "0 KB/s");
        assert_eq!(format_rate_si(1_000.0), "1 KB/s");
        assert_eq!(format_rate_si(840_000.0), "840 KB/s");
        assert_eq!(format_rate_si(999_999.0), "1000 KB/s");
        assert_eq!(format_rate_si(1_000_000.0), "1.0 MB/s");
        assert_eq!(format_rate_si(1_200_000.0), "1.2 MB/s");
        assert_eq!(format_rate_si(99_999_999.0), "100.0 MB/s");
        assert_eq!(format_rate_si(100_000_000.0), "100 MB/s");
        assert_eq!(format_rate_si(412_000_000.0), "412 MB/s");
        assert_eq!(format_rate_si(1_400_000_000.0), "1.4 GB/s");
        assert_eq!(format_rate_si(-5.0), "0 KB/s");
        assert_eq!(format_rate_si(f64::NAN), "0 KB/s");
    }

    #[test]
    fn rate_compact_mirrors_si_thresholds() {
        assert_eq!(format_rate_compact(0.0), "0K");
        assert_eq!(format_rate_compact(999.0), "0K");
        assert_eq!(format_rate_compact(840_000.0), "840K");
        assert_eq!(format_rate_compact(1_200_000.0), "1.2M");
        assert_eq!(format_rate_compact(412_000_000.0), "412M");
        assert_eq!(format_rate_compact(1_400_000_000.0), "1.4G");
        assert_eq!(format_rate_compact(-5.0), "0K");
        assert_eq!(format_rate_compact(f64::INFINITY), "0K");
    }

    #[test]
    fn temperature_keeps_sign_and_rounds() {
        assert_eq!(format_temp(48.0), "48°C");
        assert_eq!(format_temp(48.4), "48°C");
        assert_eq!(format_temp(48.6), "49°C");
        assert_eq!(format_temp(0.0), "0°C");
        assert_eq!(format_temp(-5.0), "-5°C");
        assert_eq!(format_temp(-0.4), "0°C");
        assert_eq!(format_temp(f32::NAN), "0°C");
    }

    #[test]
    fn frequency_uses_ghz_above_one_thousand_mhz() {
        assert_eq!(format_freq_mhz(850.0), "850 MHz");
        assert_eq!(format_freq_mhz(999.0), "999 MHz");
        assert_eq!(format_freq_mhz(1000.0), "1.00 GHz");
        assert_eq!(format_freq_mhz(3850.0), "3.85 GHz");
        assert_eq!(format_freq_mhz(0.0), "0 MHz");
        assert_eq!(format_freq_mhz(-100.0), "0 MHz");
        assert_eq!(format_freq_mhz(f32::NAN), "0 MHz");
    }

    #[test]
    fn uptime_drops_empty_leading_units() {
        assert_eq!(format_uptime(0), "0m");
        assert_eq!(format_uptime(59), "0m");
        assert_eq!(format_uptime(60), "1m");
        assert_eq!(format_uptime(15 * 60 + 59), "15m");
        assert_eq!(format_uptime(3_600), "1h 0m");
        assert_eq!(format_uptime(4 * 3_600 + 15 * 60), "4h 15m");
        assert_eq!(format_uptime(86_400), "1d 0h 0m");
        assert_eq!(
            format_uptime(2 * 86_400 + 4 * 3_600 + 15 * 60 + 42),
            "2d 4h 15m"
        );
    }

    #[test]
    fn power_and_rpm_are_clamped() {
        assert_eq!(format_power_w(34.32), "34.3 W");
        assert_eq!(format_power_w(0.0), "0.0 W");
        assert_eq!(format_power_w(-2.0), "0.0 W");
        assert_eq!(format_power_w(f32::NAN), "0.0 W");

        assert_eq!(format_rpm(1420.0), "1420 RPM");
        assert_eq!(format_rpm(1420.6), "1421 RPM");
        assert_eq!(format_rpm(0.0), "0 RPM");
        assert_eq!(format_rpm(-10.0), "0 RPM");
        assert_eq!(format_rpm(f32::NAN), "0 RPM");
    }

    #[test]
    fn truncate_name_is_utf8_safe() {
        assert_eq!(truncate_name("amd-pstate", 20), "amd-pstate");
        assert_eq!(truncate_name("amd-pstate", 10), "amd-pstate");
        assert_eq!(truncate_name("amd-pstate", 10), "amd-pstate");
        assert_eq!(truncate_name("amd-pstate", 9), "amd-psta…");
        assert_eq!(truncate_name("amd-pstate", 4), "amd…");
        assert_eq!(truncate_name("bernardo", 4), "ber…");
        assert_eq!(truncate_name("processo", 1), "…");
        assert_eq!(truncate_name("processo", 0), "");

        // Multi-byte code points: count characters, not bytes.
        assert_eq!(truncate_name("coração", 6), "coraç…");
        assert_eq!(truncate_name("日本語の名前", 3), "日本…");
        assert_eq!(truncate_name("日本語", 3), "日本語");
        assert_eq!(truncate_name("", 5), "");
    }
}
