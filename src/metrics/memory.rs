//! RAM, swap and zram collector.
//!
//! The one number this module must not get wrong is *used*. `MemTotal -
//! MemFree` is wrong twice over: it counts page cache and reclaimable slab as
//! used, and on a zram system it counts compressed swap twice. `MemAvailable`
//! (Linux 3.14+) is the kernel's own estimate of memory a new workload could
//! claim without swapping, so `used = total - available` is what `DESIGN.md` § 3
//! and every `free -m`-literate user expects. Cache is reported separately as
//! `cached_bytes` so the popup can break the number down without lying about the
//! total.
//!
//! All memory amounts in `/proc/meminfo` are in kB and are converted to bytes
//! here, once, so no consumer has to remember the unit.

use std::fs;

use super::types::MemoryMetrics;

const PROC_MEMINFO: &str = "/proc/meminfo";
const PROC_PRESSURE_MEMORY: &str = "/proc/pressure/memory";
/// zram's memory stats. Absent when the module is not loaded (no zram swap).
const ZRAM_MM_STAT: &str = "/sys/block/zram0/mm_stat";

/// The `/proc/meminfo` fields this applet reads, already in bytes. Missing keys
/// stay zero, which is why a sample without `MemTotal` is treated as unparseable
/// rather than as "zero RAM".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemInfo {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub available_bytes: u64,
    pub buffers_bytes: u64,
    pub cached_bytes: u64,
    pub sreclaimable_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_free_bytes: u64,
}

/// Parses `/proc/meminfo`, converting every `kB` value to bytes.
pub fn parse_meminfo(contents: &str) -> MemInfo {
    let mut info = MemInfo::default();

    for line in contents.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(kilobytes) = rest
            .split_whitespace()
            .next()
            .and_then(|value| value.parse::<u64>().ok())
        else {
            continue;
        };
        let bytes = kilobytes.saturating_mul(1024);
        match key {
            "MemTotal" => info.total_bytes = bytes,
            "MemFree" => info.free_bytes = bytes,
            "MemAvailable" => info.available_bytes = bytes,
            "Buffers" => info.buffers_bytes = bytes,
            "Cached" => info.cached_bytes = bytes,
            "SReclaimable" => info.sreclaimable_bytes = bytes,
            "SwapTotal" => info.swap_total_bytes = bytes,
            "SwapFree" => info.swap_free_bytes = bytes,
            _ => {}
        }
    }

    info
}

/// Parses `some avg10=<percent>` out of `/proc/pressure/memory`.
///
/// The file carries a `some` line (at least one task stalled) and a `full` line
/// (every task stalled); the module shows the former because it is the one that
/// stays non-zero under partial stalls. Returns `None` when PSI is disabled.
pub fn parse_psi_some_avg10(contents: &str) -> Option<f32> {
    let some = contents
        .lines()
        .find(|line| line.split_whitespace().next() == Some("some"))?;
    let raw = some
        .split_whitespace()
        .find_map(|field| field.strip_prefix("avg10="))?;
    let value = raw.parse::<f32>().ok()?;
    value.is_finite().then(|| clamp_pct(value as f64) as f32)
}

/// Parses `/sys/block/zram0/mm_stat`, returning `orig_data_size`: the
/// *uncompressed* bytes the zram device currently holds.
///
/// That is the number that means something to a person reading a memory panel —
/// it matches what the swapped pages would occupy in RAM, and it matches
/// `/sys/block/zram0/disksize` accounting. The second field
/// (`compr_data_size`) is the compressed footprint on the backing store; it is
/// smaller by the compression ratio and is deliberately not what this returns.
/// The remaining fields (`mem_used`, `mem_limit`, ...) are allocator detail.
pub fn parse_zram_mm_stat(contents: &str) -> Option<u64> {
    contents.split_whitespace().next()?.parse::<u64>().ok()
}

/// RAM and swap collector.
#[derive(Debug, Clone, Default)]
pub struct MemoryCollector {
    /// Last sample that parsed. A tick whose `/proc/meminfo` read fails replays
    /// it instead of blanking the panel with zeros.
    last: Option<MemInfo>,
}

impl MemoryCollector {
    pub fn new() -> Self {
        Self { last: None }
    }

    /// One collection pass.
    pub fn collect(&mut self, out: &mut MemoryMetrics) {
        let sample = fs::read_to_string(PROC_MEMINFO)
            .ok()
            .map(|contents| parse_meminfo(&contents))
            .filter(|info| info.total_bytes > 0)
            .or(self.last);

        let Some(sample) = sample else {
            return;
        };
        self.last = Some(sample);
        apply(&sample, out);

        out.zram_used_bytes = fs::read_to_string(ZRAM_MM_STAT)
            .ok()
            .and_then(|text| parse_zram_mm_stat(&text));
        out.pressure_some_avg10 = fs::read_to_string(PROC_PRESSURE_MEMORY)
            .ok()
            .and_then(|text| parse_psi_some_avg10(&text));
    }
}

/// Fills every byte field and both histories from one `/proc/meminfo` sample.
///
/// Returns `false` (and touches nothing) when the sample has no `MemTotal`, which
/// is the only way parsing can fail badly enough to be worth reporting.
fn apply(info: &MemInfo, out: &mut MemoryMetrics) -> bool {
    if info.total_bytes == 0 {
        return false;
    }

    // `MemAvailable` is the kernel's reclaim-aware estimate; clamping it to
    // `MemTotal` keeps a synthetic or partially read sample from going negative.
    let available = info.available_bytes.min(info.total_bytes);
    let used = info.total_bytes.saturating_sub(available);
    let cached = info
        .buffers_bytes
        .saturating_add(info.cached_bytes)
        .saturating_add(info.sreclaimable_bytes);
    // Application memory: what is neither free nor reclaimable cache. Subtract
    // from `free` (not `available`) because `available` already reserves
    // reclaimable cache for future use.
    let app = info
        .total_bytes
        .saturating_sub(info.free_bytes)
        .saturating_sub(cached);
    let swap_used = info.swap_total_bytes.saturating_sub(info.swap_free_bytes);

    let usage_pct = pct(used, info.total_bytes);
    let swap_pct = pct(swap_used, info.swap_total_bytes);

    out.total_bytes = info.total_bytes;
    out.used_bytes = used;
    out.available_bytes = available;
    out.app_bytes = app;
    out.cached_bytes = cached;
    out.swap_total_bytes = info.swap_total_bytes;
    out.swap_used_bytes = swap_used;
    out.usage_pct = usage_pct;
    out.swap_pct = swap_pct;
    out.history.push(usage_pct);
    out.swap_history.push(swap_pct);
    true
}

/// `value` as a share of `total`, clamped to `0..=100`; zero when `total` is
/// zero, which is how a swap-less machine reports `swap_pct`.
fn pct(value: u64, total: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    clamp_pct(value as f64 / total as f64 * 100.0) as f32
}

fn clamp_pct(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped like a real `/proc/meminfo` with a few unrelated keys between the
    /// ones the collector reads.
    const MEMINFO: &str = "\
MemTotal:       32777084 kB
MemFree:         2080996 kB
MemAvailable:   17997132 kB
Buffers:              24 kB
Cached:         15783556 kB
SwapCached:        26748 kB
Active:         11382600 kB
Inactive:       14456036 kB
SwapTotal:      32776188 kB
SwapFree:       26969768 kB
SReclaimable:     973524 kB
SUnreclaim:       271320 kB
";

    const PSI: &str = "\
some avg10=0.00 avg60=0.00 avg300=0.25 total=112155033
full avg10=0.00 avg60=0.00 avg300=0.20 total=107409946
";

    fn kib(kilobytes: u64) -> u64 {
        kilobytes * 1024
    }

    fn approx(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.01,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn parse_meminfo_converts_kilobytes_to_bytes() {
        let info = parse_meminfo(MEMINFO);

        assert_eq!(info.total_bytes, kib(32_777_084));
        assert_eq!(info.free_bytes, kib(2_080_996));
        assert_eq!(info.available_bytes, kib(17_997_132));
        assert_eq!(info.buffers_bytes, kib(24));
        assert_eq!(info.cached_bytes, kib(15_783_556));
        assert_eq!(info.sreclaimable_bytes, kib(973_524));
        assert_eq!(info.swap_total_bytes, kib(32_776_188));
        assert_eq!(info.swap_free_bytes, kib(26_969_768));
    }

    #[test]
    fn parse_meminfo_ignores_unrelated_keys_and_bad_lines() {
        let info = parse_meminfo(
            "MemTotal:       1000 kB\n\
             HugePages_Total:       0\n\
             garbage without a colon\n\
             MemFree:      not-a-number kB\n\
             Dirties:              4 kB\n",
        );
        assert_eq!(info.total_bytes, kib(1000));
        assert_eq!(info.free_bytes, 0);
    }

    #[test]
    fn used_is_total_minus_available_never_minus_free() {
        let mut out = MemoryMetrics::default();
        assert!(apply(&parse_meminfo(MEMINFO), &mut out));

        assert_eq!(out.used_bytes, kib(32_777_084 - 17_997_132));
        assert_ne!(
            out.used_bytes,
            kib(32_777_084 - 2_080_996),
            "used must not be MemTotal - MemFree"
        );
        assert_eq!(out.available_bytes, kib(17_997_132));
        approx(out.usage_pct, 100.0 * 14_779_952.0 / 32_777_084.0);
    }

    #[test]
    fn cache_folds_buffers_cached_and_reclaimable_slab() {
        let mut out = MemoryMetrics::default();
        assert!(apply(&parse_meminfo(MEMINFO), &mut out));

        assert_eq!(out.cached_bytes, kib(24 + 15_783_556 + 973_524));
        // App memory = total - free - cache, i.e. what neither free nor
        // reclaimable. It must be smaller than `used`, which also holds
        // unreserved cache.
        assert_eq!(
            out.app_bytes,
            kib(32_777_084 - 2_080_996 - (24 + 15_783_556 + 973_524))
        );
        assert!(out.app_bytes < out.used_bytes);
    }

    #[test]
    fn swap_usage_is_derived_from_swap_total_and_free() {
        let mut out = MemoryMetrics::default();
        assert!(apply(&parse_meminfo(MEMINFO), &mut out));

        assert_eq!(out.swap_total_bytes, kib(32_776_188));
        assert_eq!(out.swap_used_bytes, kib(32_776_188 - 26_969_768));
        approx(out.swap_pct, 100.0 * 5_806_420.0 / 32_776_188.0);
        assert_eq!(out.swap_history.latest(), Some(&out.swap_pct));
    }

    #[test]
    fn swap_disabled_reports_zero_percent_not_nan() {
        let mut out = MemoryMetrics::default();
        let info = parse_meminfo("MemTotal:  1000 kB\nMemAvailable:  500 kB\n");
        assert!(apply(&info, &mut out));

        assert_eq!(out.swap_total_bytes, 0);
        assert_eq!(out.swap_used_bytes, 0);
        assert_eq!(out.swap_pct, 0.0);
        assert_eq!(out.swap_history.latest(), Some(&0.0));
    }

    #[test]
    fn available_above_total_is_clamped_instead_of_underflowing() {
        let mut out = MemoryMetrics::default();
        let info = parse_meminfo("MemTotal: 1000 kB\nMemAvailable: 2000 kB\n");
        assert!(apply(&info, &mut out));

        assert_eq!(out.available_bytes, kib(1000));
        assert_eq!(out.used_bytes, 0);
        assert_eq!(out.usage_pct, 0.0);
        // `app_bytes` is derived from `free` and cache only, so with both zero
        // the whole (clamped) total is application memory.
        assert_eq!(out.app_bytes, kib(1000));
    }

    #[test]
    fn apply_refuses_a_sample_without_mem_total() {
        let mut out = MemoryMetrics::default();
        let info = parse_meminfo("MemFree: 10 kB\nMemAvailable: 10 kB\n");

        assert!(!apply(&info, &mut out));
        assert_eq!(out.total_bytes, 0);
        assert!(out.history.is_empty());
    }

    #[test]
    fn every_pass_appends_exactly_one_sample_per_history() {
        let info = parse_meminfo(MEMINFO);
        let mut out = MemoryMetrics::default();

        assert!(apply(&info, &mut out));
        assert!(apply(&info, &mut out));

        assert_eq!(out.history.len(), 2);
        assert_eq!(out.swap_history.len(), 2);
        assert_eq!(out.history.latest(), Some(&out.usage_pct));
        assert!(out.history.as_vec().iter().all(|value| value.is_finite()));
    }

    #[test]
    fn parse_psi_some_avg10_reads_the_some_line_only() {
        assert_eq!(parse_psi_some_avg10(PSI), Some(0.0));
        assert_eq!(
            parse_psi_some_avg10("some avg10=12.34 avg60=1.00 avg300=0.25 total=7\n"),
            Some(12.34)
        );
        // `full` alone is not the reading the panel shows.
        assert_eq!(
            parse_psi_some_avg10("full avg10=9.00 avg60=0.00 avg300=0.00 total=1\n"),
            None
        );
        assert_eq!(parse_psi_some_avg10(""), None);
        assert_eq!(parse_psi_some_avg10("some avg10=NaN total=1\n"), None);
        assert_eq!(parse_psi_some_avg10("some total=1\n"), None);
    }

    #[test]
    fn parse_zram_mm_stat_returns_the_uncompressed_size() {
        // Real shape: orig_data_size compr_data_size mem_used mem_limit ...
        assert_eq!(
            parse_zram_mm_stat("2310873088 866761721 886317056 0 1260392448 42206 226415 93398\n"),
            Some(2_310_873_088)
        );
        assert_eq!(parse_zram_mm_stat("0 0 0 0\n"), Some(0));
        assert_eq!(parse_zram_mm_stat(""), None);
        assert_eq!(parse_zram_mm_stat("junk 12\n"), None);
    }

    #[test]
    fn memory_collector_runs_on_this_host() {
        let mut collector = MemoryCollector::new();
        let mut out = MemoryMetrics::default();

        collector.collect(&mut out);

        assert!(out.total_bytes > 0, "expected readable /proc/meminfo");
        assert!(out.used_bytes <= out.total_bytes);
        assert!(out.available_bytes <= out.total_bytes);
        assert!(out.app_bytes <= out.used_bytes);
        assert!((0.0..=100.0).contains(&out.usage_pct));
        assert!((0.0..=100.0).contains(&out.swap_pct));
        assert_eq!(out.history.len(), 1);
        if let Some(zram) = out.zram_used_bytes {
            assert!(zram <= out.swap_total_bytes, "zram holds at most all swap");
        }
        if let Some(pressure) = out.pressure_some_avg10 {
            assert!((0.0..=100.0).contains(&pressure));
        }

        collector.collect(&mut out);
        assert_eq!(out.history.len(), 2);
    }
}
