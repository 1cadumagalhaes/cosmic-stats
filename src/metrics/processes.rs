//! Process scan: per-PID CPU share, resident memory and disk I/O.
//!
//! This module is deliberately *not* part of the tick. A full scan costs a few
//! milliseconds (two small file reads per PID) and gets worse the more processes
//! a machine runs, so the caller invokes it only while a popup page that shows
//! processes is open, and at most once every couple of seconds. Nothing here
//! reads `/proc` on a background thread.
//!
//! Two things a naive implementation gets wrong, handled here:
//!
//! - `/proc/[pid]/stat`'s `comm` field is raw text between the first `(` and the
//!   **last** `)`. The kernel does not escape it, so `(Web Content)` and even
//!   `(foo (bar))` occur; splitting on the first `)` truncates the name and
//!   shifts every numeric field.
//! - CPU time is a cumulative counter, so a per-process percentage only exists
//!   as a delta between two scans. The first scan has no baseline: instead of
//!   reporting 0 % for every process, it reports the lifetime average, the same
//!   convention `ps` uses for its first `%CPU` sample.
//!
//! Baselines are pruned to the PIDs seen in the current scan, so the maps cannot
//! grow without bound on a machine that starts and stops processes.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::time::Instant;

use super::cpu::parse_uptime;
use super::types::{DiskProcessEntry, ProcessEntry};

const PROC_ROOT: &str = "/proc";
const PROC_UPTIME: &str = "/proc/uptime";

/// Shorter than this and two scans landed on top of each other (a double click,
/// a popup switch): dividing a couple of ticks of CPU time by five milliseconds
/// reports a whole core at 100 %, so the interval is dropped instead.
const MIN_SAMPLE_SECS: f64 = 0.05;

/// One `/proc/[pid]/stat` sample, reduced to the fields this module uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PidStat {
    pub pid: u32,
    /// Raw `comm` between the first `(` and the last `)`, spaces and parentheses
    /// included.
    pub comm: String,
    /// User-mode CPU time, in `CLK_TCK` ticks.
    pub utime: u64,
    /// Kernel-mode CPU time, in ticks.
    pub stime: u64,
    /// Time since boot at which the process started, in ticks.
    pub starttime: u64,
    /// Resident pages, from `rss` (stat field 24). Zero for kernel threads.
    pub rss_pages: u64,
}

/// The `/proc/[pid]/io` counters this module needs, in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PidIo {
    pub read_bytes: u64,
    pub write_bytes: u64,
}

/// Baseline for the next CPU delta of one PID.
#[derive(Debug, Clone, Copy)]
struct CpuBaseline {
    ticks: u64,
    at: Instant,
}

/// Baseline for the next I/O rate of one PID.
#[derive(Debug, Clone, Copy)]
struct IoBaseline {
    read_bytes: u64,
    write_bytes: u64,
    at: Instant,
}

/// Parses one `/proc/[pid]/stat` line.
///
/// `comm` is located by the last `)` in the line, because process names may
/// contain spaces and parentheses. Everything after the closing parenthesis is
/// whitespace-separated numerics whose index is `kernel field - 3`.
pub fn parse_pid_stat(line: &str) -> Option<PidStat> {
    let open = line.find('(')?;
    let close = line.rfind(')')?;
    if close <= open {
        return None;
    }

    let pid = line[..open].trim().parse::<u32>().ok()?;
    let comm = line[open + 1..close].to_string();
    let tail: Vec<&str> = line[close + 1..].split_whitespace().collect();
    // `state` is index 0, and `rss` (field 24) is the last one read: index 21.
    if tail.len() < 22 {
        return None;
    }

    Some(PidStat {
        pid,
        comm,
        utime: tail[11].parse::<u64>().ok()?,
        stime: tail[12].parse::<u64>().ok()?,
        starttime: tail[19].parse::<u64>().ok()?,
        // `rss` is read as `signed` and clamped: an out-of-tree kernel patch that
        // reports a negative resident count should not abort the whole scan.
        rss_pages: tail[21].parse::<i64>().ok().unwrap_or(0).max(0) as u64,
    })
}

/// Parses `/proc/[pid]/statm` into resident pages (its second field).
pub fn parse_pid_statm(contents: &str) -> Option<u64> {
    let mut fields = contents.split_whitespace();
    fields.next()?; // total program size, in pages
    fields.next()?.parse::<u64>().ok()
}

/// Parses `read_bytes` and `write_bytes` out of `/proc/[pid]/io`.
///
/// Returns `None` when either counter is absent: the file has always carried
/// both, so a partial read means the format changed, not that a process moved
/// zero bytes.
pub fn parse_pid_io(contents: &str) -> Option<PidIo> {
    let mut read_bytes = None;
    let mut write_bytes = None;

    for line in contents.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let Ok(bytes) = value.trim().parse::<u64>() else {
            continue;
        };
        match key {
            "read_bytes" => read_bytes = Some(bytes),
            "write_bytes" => write_bytes = Some(bytes),
            _ => {}
        }
    }

    Some(PidIo {
        read_bytes: read_bytes?,
        write_bytes: write_bytes?,
    })
}

/// Process scanner holding the previous samples its deltas need.
///
/// The kernel sizes (`CLK_TCK`, a page, online CPUs) are read once in
/// [`ProcessCollector::new`]: they do not change while the applet runs.
#[derive(Debug, Clone)]
pub struct ProcessCollector {
    /// Ticks per second, from `sysconf(_SC_CLK_TCK)`.
    clk_tck: u64,
    /// Bytes per page, from `sysconf(_SC_PAGESIZE)`.
    page_size: u64,
    /// Online logical CPUs, the denominator of "share of total CPU".
    num_cpus: f64,
    cpu_baselines: HashMap<u32, CpuBaseline>,
    io_baselines: HashMap<u32, IoBaseline>,
    /// Last `comm` per PID, so the I/O pass does not re-read `stat` per process.
    names: HashMap<u32, String>,
}

impl ProcessCollector {
    pub fn new() -> Self {
        Self {
            clk_tck: sysconf(libc::_SC_CLK_TCK),
            page_size: sysconf(libc::_SC_PAGESIZE),
            num_cpus: sysconf(libc::_SC_NPROCESSORS_ONLN) as f64,
            cpu_baselines: HashMap::new(),
            io_baselines: HashMap::new(),
            names: HashMap::new(),
        }
    }

    /// Scans every PID for CPU share and resident memory and returns the
    /// processes worth showing.
    ///
    /// The return value is the **union** of the top `limit` by CPU and the top
    /// `limit` by resident memory, deduplicated by PID and sorted by CPU
    /// descending, so one scan feeds both the CPU view and the RAM view of the
    /// popup: at most `2 * limit` rows. `total_mem_bytes` is
    /// [`MemoryMetrics::total_bytes`](super::types::MemoryMetrics::total_bytes),
    /// used for `mem_pct`.
    pub fn collect(&mut self, total_mem_bytes: u64, limit: usize) -> Vec<ProcessEntry> {
        if limit == 0 {
            return Vec::new();
        }
        let Ok(directory) = fs::read_dir(PROC_ROOT) else {
            return Vec::new();
        };

        // One timestamp for the whole scan, so every process shares the same
        // elapsed interval and the percentages are comparable.
        let now = Instant::now();
        let uptime_secs = fs::read_to_string(PROC_UPTIME)
            .ok()
            .and_then(|text| parse_uptime(&text))
            .unwrap_or(0);
        let mut entries = Vec::new();

        for entry in directory.flatten() {
            let Some(pid) = pid_from_file_name(&entry) else {
                continue;
            };
            let Ok(stat_text) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
                continue;
            };
            let Some(stat) = parse_pid_stat(&stat_text) else {
                continue;
            };

            // `statm` is the documented resident figure; `stat`'s rss is the
            // fallback for the rare PID whose statm is already gone.
            let resident_pages = fs::read_to_string(format!("/proc/{pid}/statm"))
                .ok()
                .and_then(|text| parse_pid_statm(&text))
                .unwrap_or(stat.rss_pages);
            let mem_bytes = resident_pages.saturating_mul(self.page_size);

            let ticks = stat.utime.saturating_add(stat.stime);
            let cpu_pct = match self
                .cpu_baselines
                .insert(pid, CpuBaseline { ticks, at: now })
            {
                Some(previous) => share_between(ticks, previous, now, self.clk_tck, self.num_cpus),
                None => share_since_start(
                    ticks,
                    stat.starttime,
                    uptime_secs,
                    self.clk_tck,
                    self.num_cpus,
                ),
            };

            let name = if stat.comm.is_empty() {
                format!("[{pid}]")
            } else {
                stat.comm.clone()
            };
            self.names.insert(pid, name.clone());
            entries.push(ProcessEntry {
                pid,
                name,
                cpu_pct,
                mem_bytes,
                mem_pct: share_of_total_bytes(mem_bytes, total_mem_bytes),
            });
        }

        // Prune PIDs that no longer exist, so neither map leaks.
        let alive: HashSet<u32> = entries.iter().map(|entry| entry.pid).collect();
        self.cpu_baselines.retain(|pid, _| alive.contains(pid));
        self.names.retain(|pid, _| alive.contains(pid));

        select_top(entries, limit)
    }

    /// Scans `/proc/[pid]/io` for read/write throughput per process.
    ///
    /// Returns the busiest `limit` PIDs by `read_bps + write_bps` plus a flag
    /// telling the UI whether the *current user may not see everything*: reading
    /// another user's `/proc/[pid]/io` needs `CAP_SYS_PTRACE` or matching
    /// credentials, so on a normal desktop the flag is true and the panel says so
    /// instead of silently showing a partial list as if it were complete.
    ///
    /// Processes with no traffic in the interval are dropped, unless nothing
    /// moved at all (a first scan has no baseline yet, an idle machine genuinely
    /// has none): then the list falls back to cumulative bytes, which is more
    /// useful than an empty box.
    pub fn collect_disk_io(&mut self, limit: usize) -> (Vec<DiskProcessEntry>, bool) {
        if limit == 0 {
            return (Vec::new(), false);
        }
        let Ok(directory) = fs::read_dir(PROC_ROOT) else {
            return (Vec::new(), false);
        };

        let now = Instant::now();
        let mut restricted = false;
        let mut rows: Vec<(DiskProcessEntry, u64)> = Vec::new();
        let mut alive = HashSet::new();

        for entry in directory.flatten() {
            let Some(pid) = pid_from_file_name(&entry) else {
                continue;
            };
            let text = match fs::read_to_string(format!("/proc/{pid}/io")) {
                Ok(text) => text,
                Err(error) => {
                    // The PID vanished between the listing and the read; any
                    // other error is the kernel refusing us, which is exactly the
                    // condition the flag reports.
                    if error.kind() != ErrorKind::NotFound {
                        restricted = true;
                    }
                    continue;
                }
            };
            let Some(io) = parse_pid_io(&text) else {
                continue;
            };

            let (read_bps, write_bps) = match self.io_baselines.insert(
                pid,
                IoBaseline {
                    read_bytes: io.read_bytes,
                    write_bytes: io.write_bytes,
                    at: now,
                },
            ) {
                Some(previous) => (
                    rate_bps(io.read_bytes, previous.read_bytes, previous.at, now),
                    rate_bps(io.write_bytes, previous.write_bytes, previous.at, now),
                ),
                None => (0.0, 0.0),
            };
            let name = self
                .names
                .get(&pid)
                .cloned()
                .unwrap_or_else(|| read_comm(pid));
            let total_bytes = io.read_bytes.saturating_add(io.write_bytes);

            rows.push((
                DiskProcessEntry {
                    pid,
                    name,
                    read_bps,
                    write_bps,
                },
                total_bytes,
            ));
            alive.insert(pid);
        }

        self.io_baselines.retain(|pid, _| alive.contains(pid));

        let any_traffic = rows
            .iter()
            .any(|(row, _)| row.read_bps > 0.0 || row.write_bps > 0.0);
        if any_traffic {
            rows.retain(|(row, _)| row.read_bps > 0.0 || row.write_bps > 0.0);
            rows.sort_by(|(left, _), (right, _)| {
                (right.read_bps + right.write_bps)
                    .total_cmp(&(left.read_bps + left.write_bps))
                    .then_with(|| left.pid.cmp(&right.pid))
            });
        } else {
            rows.sort_by(|(left, left_bytes), (right, right_bytes)| {
                right_bytes
                    .cmp(left_bytes)
                    .then_with(|| left.pid.cmp(&right.pid))
            });
        }
        rows.truncate(limit);

        (rows.into_iter().map(|(row, _)| row).collect(), restricted)
    }
}

impl Default for ProcessCollector {
    fn default() -> Self {
        Self::new()
    }
}

/// Top `limit` by CPU plus top `limit` by RAM, deduplicated and sorted by CPU.
///
/// The popup shows a CPU list and a RAM list over the same scan, and one scan is
/// expensive enough that it should serve both: taking only the CPU leaders would
/// leave the RAM view missing the process that holds the most memory.
fn select_top(entries: Vec<ProcessEntry>, limit: usize) -> Vec<ProcessEntry> {
    if limit == 0 || entries.is_empty() {
        return Vec::new();
    }
    if entries.len() <= limit {
        let mut all = entries;
        all.sort_by(compare_by_cpu);
        return all;
    }

    let mut by_cpu: Vec<usize> = (0..entries.len()).collect();
    by_cpu.sort_by(|&left, &right| compare_by_cpu(&entries[left], &entries[right]));
    let mut by_mem: Vec<usize> = (0..entries.len()).collect();
    by_mem.sort_by(|&left, &right| compare_by_mem(&entries[left], &entries[right]));

    let mut chosen = HashSet::new();
    chosen.extend(by_cpu.into_iter().take(limit));
    chosen.extend(by_mem.into_iter().take(limit));

    let mut selected: Vec<ProcessEntry> = chosen
        .into_iter()
        .map(|index| entries[index].clone())
        .collect();
    selected.sort_by(compare_by_cpu);
    selected
}

fn compare_by_cpu(left: &ProcessEntry, right: &ProcessEntry) -> std::cmp::Ordering {
    right
        .cpu_pct
        .total_cmp(&left.cpu_pct)
        .then_with(|| right.mem_bytes.cmp(&left.mem_bytes))
        .then_with(|| left.pid.cmp(&right.pid))
}

fn compare_by_mem(left: &ProcessEntry, right: &ProcessEntry) -> std::cmp::Ordering {
    right
        .mem_bytes
        .cmp(&left.mem_bytes)
        .then_with(|| right.cpu_pct.total_cmp(&left.cpu_pct))
        .then_with(|| left.pid.cmp(&right.pid))
}

/// CPU share between two samples, `0..=100` of total capacity.
fn share_between(
    ticks: u64,
    previous: CpuBaseline,
    now: Instant,
    clk_tck: u64,
    num_cpus: f64,
) -> f32 {
    let elapsed_secs = now.saturating_duration_since(previous.at).as_secs_f64();
    if elapsed_secs < MIN_SAMPLE_SECS {
        return 0.0;
    }
    capacity_share(
        ticks.saturating_sub(previous.ticks),
        elapsed_secs,
        clk_tck,
        num_cpus,
    )
}

/// CPU share averaged over the process lifetime, for a PID with no baseline.
fn share_since_start(
    ticks: u64,
    starttime: u64,
    uptime_secs: u64,
    clk_tck: u64,
    num_cpus: f64,
) -> f32 {
    let uptime_ticks = uptime_secs.saturating_mul(clk_tck);
    let elapsed_ticks = uptime_ticks.saturating_sub(starttime);
    if elapsed_ticks == 0 {
        // The process started within this tick, or `/proc/uptime` was unreadable.
        return 0.0;
    }
    capacity_share(
        ticks,
        elapsed_ticks as f64 / clk_tck as f64,
        clk_tck,
        num_cpus,
    )
}

/// `delta_ticks` as a share of everything the machine could have run in
/// `elapsed_secs`. One thread saturating one core on a 12-core box reads
/// `100 / 12`, which is what `ProcessEntry::cpu_pct` documents.
fn capacity_share(delta_ticks: u64, elapsed_secs: f64, clk_tck: u64, num_cpus: f64) -> f32 {
    let capacity = elapsed_secs * clk_tck as f64 * num_cpus;
    if capacity <= 0.0 {
        return 0.0;
    }
    clamp_pct(delta_ticks as f64 / capacity * 100.0)
}

/// Bytes per second between two counter samples of one PID.
fn rate_bps(current: u64, previous: u64, previous_at: Instant, now: Instant) -> f64 {
    let elapsed_secs = now.saturating_duration_since(previous_at).as_secs_f64();
    if elapsed_secs < MIN_SAMPLE_SECS {
        return 0.0;
    }
    current.saturating_sub(previous) as f64 / elapsed_secs
}

/// `bytes` as a share of `total`, clamped to `0..=100`.
fn share_of_total_bytes(bytes: u64, total: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    clamp_pct(bytes as f64 / total as f64 * 100.0)
}

fn clamp_pct(value: f64) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 100.0) as f32
    } else {
        0.0
    }
}

/// `/proc/[pid]/comm`, the fallback name for a PID the CPU pass has not seen yet.
fn read_comm(pid: u32) -> String {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .map(|comm| comm.trim().to_string())
        .ok()
        .filter(|comm| !comm.is_empty())
        .unwrap_or_else(|| format!("[{pid}]"))
}

fn pid_from_file_name(entry: &fs::DirEntry) -> Option<u32> {
    let name = entry.file_name();
    name.to_str().and_then(|name| name.parse::<u32>().ok())
}

/// Wraps `sysconf` with the floor every caller needs: a negative or absent value
/// becomes 1, never 0, so it cannot be used as a divisor or a multiplier that
/// erases a reading.
fn sysconf(name: libc::c_int) -> u64 {
    let value = unsafe { libc::sysconf(name) };
    if value > 0 { value as u64 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const CLK_TCK: u64 = 100;
    const NUM_CPUS: f64 = 12.0;

    /// Builds a `/proc/[pid]/stat` line with the kernel's real field order.
    fn stat_line(pid: u32, comm: &str, utime: u64, stime: u64, starttime: u64, rss: i64) -> String {
        // After `comm`: state ppid pgrp session tty_nr tpgid flags minflt
        // cminflt majflt cmajflt utime stime cutime cstime priority nice
        // num_threads itrealvalue starttime vsize rss ...
        format!(
            "{pid} ({comm}) S 1 {pid} {pid} 0 -1 4194560 2507 0 12 0 {utime} {stime} 0 0 20 0 1 0 \
             {starttime} 133456789 {rss} 0 0 0 0"
        )
    }

    fn entry(pid: u32, cpu_pct: f32, mem_bytes: u64) -> ProcessEntry {
        ProcessEntry {
            pid,
            name: format!("proc-{pid}"),
            cpu_pct,
            mem_bytes,
            mem_pct: 0.0,
        }
    }

    fn approx(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.01,
            "expected {expected}, got {actual}"
        );
    }

    fn proc_pid_count() -> usize {
        fs::read_dir(PROC_ROOT)
            .map(|directory| {
                directory
                    .flatten()
                    .filter(|entry| pid_from_file_name(entry).is_some())
                    .count()
            })
            .unwrap_or(0)
    }

    #[test]
    fn parse_pid_stat_reads_cpu_counters_starttime_and_rss() {
        let stat = parse_pid_stat(&stat_line(4242, "bash", 1024, 512, 987_654, 512))
            .expect("fixture parses");

        assert_eq!(
            stat,
            PidStat {
                pid: 4242,
                comm: "bash".to_string(),
                utime: 1024,
                stime: 512,
                starttime: 987_654,
                rss_pages: 512,
            }
        );
    }

    #[test]
    fn parse_pid_stat_keeps_names_with_spaces_and_parentheses() {
        for comm in ["Web Content", "foo (bar)", "(x)", "a)b", "  spaced  "] {
            let line = stat_line(77, comm, 10, 20, 30, 40);
            let stat = parse_pid_stat(&line).expect("fixture parses");
            assert_eq!(stat.pid, 77, "comm {comm:?}");
            assert_eq!(stat.comm, comm, "comm {comm:?}");
            // The numeric fields still line up behind a name with parentheses.
            assert_eq!(stat.utime, 10, "comm {comm:?}");
            assert_eq!(stat.stime, 20, "comm {comm:?}");
            assert_eq!(stat.starttime, 30, "comm {comm:?}");
            assert_eq!(stat.rss_pages, 40, "comm {comm:?}");
        }
    }

    #[test]
    fn parse_pid_stat_rejects_lines_it_cannot_trust() {
        assert_eq!(parse_pid_stat(""), None);
        assert_eq!(parse_pid_stat("no parentheses here"), None);
        assert_eq!(parse_pid_stat("12 (x) R 1 2 3"), None, "truncated tail");
        assert_eq!(parse_pid_stat("(no-pid) S 1 2 3"), None);
        assert_eq!(parse_pid_stat("12 (x S 1 2 3"), None, "no closing paren");
        let mut bad = stat_line(9, "x", 1, 1, 1, 1);
        bad = bad.replacen(" 1 1 0 0 20", " x 1 0 0 20", 1);
        assert_eq!(parse_pid_stat(&bad), None, "non-numeric utime");
    }

    #[test]
    fn parse_pid_stat_clamps_a_negative_rss() {
        let stat = parse_pid_stat(&stat_line(9, "kthreadd", 1, 2, 3, -1)).expect("fixture parses");
        assert_eq!(stat.rss_pages, 0);
    }

    #[test]
    fn parse_pid_statm_reads_resident_pages() {
        assert_eq!(parse_pid_statm("12345 678 90 1 0 100 0\n"), Some(678));
        assert_eq!(parse_pid_statm("12345"), None);
        assert_eq!(parse_pid_statm(""), None);
        assert_eq!(parse_pid_statm("abc def"), None);
    }

    #[test]
    fn parse_pid_io_reads_byte_counters() {
        let contents = "\
rchar: 5882
wchar: 0
syscr: 8
syscw: 0
read_bytes: 4096
write_bytes: 8192
cancelled_write_bytes: 0
";
        assert_eq!(
            parse_pid_io(contents),
            Some(PidIo {
                read_bytes: 4096,
                write_bytes: 8192,
            })
        );
    }

    #[test]
    fn parse_pid_io_requires_both_byte_counters() {
        assert_eq!(parse_pid_io("rchar: 1\nread_bytes: 4096\n"), None);
        assert_eq!(parse_pid_io("read_bytes: x\nwrite_bytes: 1\n"), None);
        assert_eq!(parse_pid_io(""), None);
    }

    #[test]
    fn capacity_share_normalizes_to_the_whole_machine() {
        // A thread saturating one core is 100 % of a one-core machine ...
        approx(capacity_share(100, 1.0, CLK_TCK, 1.0), 100.0);
        // ... and 1/12 of a twelve-core one.
        approx(capacity_share(100, 1.0, CLK_TCK, NUM_CPUS), 100.0 / 12.0);
        approx(capacity_share(50, 1.0, CLK_TCK, 1.0), 50.0);
        // Half the wall clock, same ticks: twice the share.
        approx(capacity_share(100, 0.5, CLK_TCK, 1.0), 100.0);
    }

    #[test]
    fn capacity_share_guards_zero_intervals_and_clamps() {
        assert_eq!(capacity_share(100, 0.0, CLK_TCK, NUM_CPUS), 0.0);
        assert_eq!(capacity_share(0, 1.0, CLK_TCK, NUM_CPUS), 0.0);
        let saturated = capacity_share(u64::MAX, 0.001, CLK_TCK, 1.0);
        assert_eq!(saturated, 100.0);
        assert!(saturated.is_finite());
    }

    #[test]
    fn share_since_start_averages_over_the_process_lifetime() {
        // Busy for 500 s of a 1000 s uptime on 12 CPUs.
        approx(
            share_since_start(50_000, 0, 1000, CLK_TCK, NUM_CPUS),
            (100.0 * 500.0 / (1000.0 * NUM_CPUS)) as f32,
        );
        // Started this tick: nothing to average yet.
        assert_eq!(
            share_since_start(10, 1000 * CLK_TCK, 1000, CLK_TCK, NUM_CPUS),
            0.0
        );
        // Unreadable uptime is not a division by zero.
        assert_eq!(share_since_start(10, 0, 0, CLK_TCK, NUM_CPUS), 0.0);
    }

    #[test]
    fn share_between_uses_the_elapsed_wall_clock() {
        let now = Instant::now();
        let previous = CpuBaseline {
            ticks: 1_000,
            at: now - Duration::from_secs(2),
        };
        // 200 ticks over 2 s on 12 CPUs at 100 Hz.
        approx(
            share_between(1_200, previous, now, CLK_TCK, NUM_CPUS),
            (100.0 * 200.0 / (2.0 * 100.0 * NUM_CPUS)) as f32,
        );
        // A counter that went backwards (exec resets the accounting) is not
        // allowed to produce a negative share.
        assert_eq!(share_between(0, previous, now, CLK_TCK, NUM_CPUS), 0.0);
    }

    #[test]
    fn sub_fifty_millisecond_windows_are_dropped_not_spiked() {
        let now = Instant::now();
        let recent = Duration::from_millis(10);

        // Two scans in the same click would otherwise report a saturated core.
        approx(
            share_between(
                1_200,
                CpuBaseline {
                    ticks: 1_000,
                    at: now - recent,
                },
                now,
                CLK_TCK,
                1.0,
            ),
            0.0,
        );
        assert_eq!(rate_bps(4_096, 0, now - recent, now), 0.0);

        // At the floor itself a real interval is still measured: 100 ticks over
        // 50 ms on one core is exactly one core saturated.
        let floor = Duration::from_secs_f64(MIN_SAMPLE_SECS);
        approx(
            share_between(
                1_005,
                CpuBaseline {
                    ticks: 1_000,
                    at: now - floor,
                },
                now,
                CLK_TCK,
                1.0,
            ),
            100.0,
        );
    }

    #[test]
    fn rate_bps_divides_the_delta_by_elapsed_time() {
        let now = Instant::now();
        assert!((rate_bps(4_096, 0, now - Duration::from_secs(2), now) - 2_048.0).abs() < 0.001);
        assert_eq!(rate_bps(100, 200, now - Duration::from_secs(1), now), 0.0);
        assert_eq!(rate_bps(100, 0, now, now), 0.0);
    }

    #[test]
    fn select_top_returns_the_union_of_the_cpu_and_memory_leaders() {
        let entries = vec![
            entry(1, 90.0, 10),
            entry(2, 80.0, 20),
            entry(3, 10.0, 900),
            entry(4, 5.0, 800),
            entry(5, 1.0, 1),
        ];

        let selected = select_top(entries, 2);
        let pids: Vec<u32> = selected.iter().map(|entry| entry.pid).collect();

        // Top 2 by CPU (1, 2) plus top 2 by RAM (3, 4), sorted by CPU desc.
        assert_eq!(pids, vec![1, 2, 3, 4]);
    }

    #[test]
    fn select_top_deduplicates_a_process_that_leads_both_lists() {
        let entries = vec![entry(1, 99.0, 900), entry(2, 50.0, 800), entry(3, 1.0, 1)];
        let selected = select_top(entries, 2);
        assert_eq!(
            selected.iter().map(|entry| entry.pid).collect::<Vec<_>>(),
            vec![1, 2]
        );
    }

    #[test]
    fn select_top_keeps_everything_under_the_limit_and_nothing_at_zero() {
        let entries = vec![entry(2, 1.0, 1), entry(1, 2.0, 2)];
        let selected = select_top(entries.clone(), 8);
        assert_eq!(
            selected.iter().map(|entry| entry.pid).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert!(select_top(entries, 0).is_empty());
        assert!(select_top(Vec::new(), 4).is_empty());
    }

    #[test]
    fn share_of_total_bytes_clamps_and_guards_zero() {
        assert_eq!(share_of_total_bytes(0, 0), 0.0);
        approx(share_of_total_bytes(512, 1024), 50.0);
        assert_eq!(share_of_total_bytes(2048, 1024), 100.0);
    }

    #[test]
    fn sysconf_never_returns_zero() {
        assert!(sysconf(libc::_SC_PAGESIZE) >= 1);
        assert!(sysconf(libc::_SC_CLK_TCK) >= 1);
        assert!(sysconf(libc::_SC_NPROCESSORS_ONLN) >= 1);
    }

    #[test]
    fn process_collector_runs_on_this_host_and_prunes_dead_pids() {
        let mut collector = ProcessCollector::new();
        assert!(
            collector.page_size >= 4096,
            "page size {}",
            collector.page_size
        );
        assert!(collector.clk_tck >= 1);
        assert!(
            collector.num_cpus >= 1.0,
            "online CPUs {}",
            collector.num_cpus
        );

        let total_mem = 32 * 1024 * 1024 * 1024u64;
        let first = collector.collect(total_mem, 8);
        assert!(first.len() <= 16, "union is at most 2 * limit");
        assert!(!first.is_empty(), "expected readable /proc/[pid]/stat");
        assert!(
            first
                .iter()
                .all(|entry| entry.pid > 0 && (0.0..=100.0).contains(&entry.cpu_pct))
        );
        assert!(
            first
                .iter()
                .all(|entry| (0.0..=100.0).contains(&entry.mem_pct))
        );
        assert!(first.iter().all(|entry| !entry.name.is_empty()));

        // A PID that cannot be alive must not survive the next scan's pruning.
        collector.cpu_baselines.insert(
            999_999,
            CpuBaseline {
                ticks: 0,
                at: Instant::now(),
            },
        );
        std::thread::sleep(Duration::from_millis(60));
        let second = collector.collect(total_mem, 8);

        assert!(second.len() <= 16);
        assert!(!collector.cpu_baselines.contains_key(&999_999));
        // Both maps track exactly the PIDs of the last scan, so neither can grow
        // past the number of live processes.
        assert_eq!(collector.cpu_baselines.len(), collector.names.len());
    }

    #[test]
    fn disk_io_scan_runs_on_this_host() {
        let mut collector = ProcessCollector::new();

        let (first, restricted) = collector.collect_disk_io(4);
        assert!(first.len() <= 4);
        // On a desktop most other users' `/proc/[pid]/io` is unreadable, so the
        // flag is normally true; only its consistency is asserted here.
        assert!(restricted || first.len() <= 4);

        collector.io_baselines.insert(
            999_999,
            IoBaseline {
                read_bytes: 0,
                write_bytes: 0,
                at: Instant::now(),
            },
        );
        std::thread::sleep(Duration::from_millis(60));
        let (second, _) = collector.collect_disk_io(4);

        assert!(second.len() <= 4);
        assert!(
            second
                .iter()
                .all(|row| row.read_bps.is_finite() && row.read_bps >= 0.0)
        );
        assert!(
            second
                .iter()
                .all(|row| row.write_bps.is_finite() && row.write_bps >= 0.0)
        );
        assert!(second.iter().all(|row| row.pid > 0 && !row.name.is_empty()));
        assert!(!collector.io_baselines.contains_key(&999_999));
        assert!(collector.io_baselines.len() <= proc_pid_count() + 1);
    }
}
