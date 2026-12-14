//! Disk telemetry: physical devices from sysfs and `/proc/diskstats`, mounted
//! filesystems from `/proc/self/mountinfo` and `statvfs(2)`.
//!
//! Two different questions are answered here, so they stay separate: capacity
//! per mounted filesystem ("how full is /"), and throughput per block device
//! ("how busy is the NVMe"). Btrfs makes the first question the hard one — one
//! partition is mounted a dozen times as separate subvolumes, all sharing a
//! superblock — so mounts are deduplicated by `(source, st_dev)`.

use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use super::types::{DiskMetrics, DiskMount, PhysicalDisk};

/// Every sector counter in `diskstats` counts 512-byte units, whatever the
/// device's physical or logical block size is.
const SECTOR_BYTES: u64 = 512;
/// Above any consumer link (PCIe 5.0 x4 tops out near 16 GB/s); anything larger
/// is a counter glitch and would flatten the chart.
const MAX_RATE_BPS: f64 = 20e9;
/// Shorter than this and the tick is a double-fire, not a sample: dividing by
/// it would invent a spike.
const MIN_SAMPLE_SECS: f64 = 0.01;

const SYS_BLOCK: &str = "/sys/block";
const SYS_HWMON: &str = "/sys/class/hwmon";
const PROC_DISKSTATS: &str = "/proc/diskstats";
const PROC_MOUNTINFO: &str = "/proc/self/mountinfo";

/// Names that are never a disk you can point at: loop devices, RAM/zram disks,
/// device-mapper, optical drives, MD arrays, network block devices, floppies.
const VIRTUAL_PREFIXES: &[&str] = &["loop", "ram", "zram", "dm-", "sr", "md", "nbd", "fd"];

/// Filesystems that describe the kernel rather than storage. `cgroup*` and
/// `fuse.*` are covered by prefix in [`is_real_filesystem`].
const PSEUDO_FILESYSTEMS: &[&str] = &[
    "tmpfs",
    "devtmpfs",
    "devpts",
    "proc",
    "sysfs",
    "overlay",
    "squashfs",
    "autofs",
    "tracefs",
    "debugfs",
    "efivarfs",
    "ramfs",
    "hugetlbfs",
    "mqueue",
    "pstore",
    "securityfs",
    "bpf",
    "configfs",
    "rpc_pipefs",
    "nsfs",
    "fusectl",
    "selinuxfs",
    "binfmt_misc",
];

/// Filesystems whose `statvfs(2)` reaches another machine or a FUSE daemon. A
/// stalled SSHFS mount would hang the call for as long as the network says, on
/// the UI thread, so these never reach [`statvfs`].
const REMOTE_FILESYSTEMS: &[&str] = &[
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "fuse.sshfs",
    "9p",
    "davfs",
    "glusterfs",
    "ceph",
];

/// Collects disk capacity and throughput across ticks.
pub struct DiskCollector {
    last_tick: Option<Instant>,
    /// Sector counters from the previous tick, per whole block device.
    counters: HashMap<String, DiskCounters>,
    /// Deduplicated mount table, reused until it is refreshed.
    mounts: Vec<MountCandidate>,
    mounts_loaded: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct DiskCounters {
    read_sectors: u64,
    write_sectors: u64,
}

/// One entry of the mount table, before capacity is read from `statvfs`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MountCandidate {
    /// Kernel source, e.g. `/dev/nvme0n1p2`.
    source: String,
    mount_point: String,
    fs_type: String,
    /// `major:minor` of the mounted superblock, which is what `statvfs` would
    /// report as `st_dev`. Two mounts of one filesystem share it.
    st_dev: String,
}

impl DiskCollector {
    pub fn new() -> Self {
        Self {
            last_tick: None,
            counters: HashMap::new(),
            mounts: Vec::new(),
            mounts_loaded: false,
        }
    }

    /// Fills `out` for one tick.
    ///
    /// `selected_device` pins aggregation to one block device (by kernel name or
    /// mount point); otherwise throughput is summed across all physical disks.
    /// `refresh_mounts` re-reads the mount table, which the caller does on the
    /// first tick and every few seconds after that.
    pub fn collect(
        &mut self,
        out: &mut DiskMetrics,
        selected_device: Option<&str>,
        refresh_mounts: bool,
    ) {
        if refresh_mounts || !self.mounts_loaded {
            self.mounts = read_mounts();
            self.mounts_loaded = true;
        }

        self.apply_mounts(out, selected_device);

        let elapsed = self.elapsed_secs();
        out.devices = self.collect_devices(elapsed);
        let selected_disk = selected_device.and_then(|selector| {
            out.devices
                .iter()
                .find(|disk| device_matches(disk, selector))
        });

        let (read_bps, write_bps, total_read, total_write) = match selected_disk {
            Some(disk) => (
                disk.read_bps,
                disk.write_bps,
                disk.total_read_bytes,
                disk.total_write_bytes,
            ),
            None => (
                out.devices.iter().map(|disk| disk.read_bps).sum(),
                out.devices.iter().map(|disk| disk.write_bps).sum(),
                out.devices.iter().map(|disk| disk.total_read_bytes).sum(),
                out.devices.iter().map(|disk| disk.total_write_bytes).sum(),
            ),
        };
        out.read_bps = finite(read_bps);
        out.write_bps = finite(write_bps);
        out.total_read_bytes = total_read;
        out.total_write_bytes = total_write;

        out.usage_history.push(clamp_pct(out.usage_pct));
        out.read_history.push(out.read_bps);
        out.write_history.push(out.write_bps);
    }

    /// Re-reads the mount table and its capacities without running a tick.
    ///
    /// The popup's disk page needs the mounts even on a cold snapshot, but the
    /// throughput it plots belongs to the tick: this must not push a sample into
    /// `read_history`/`write_history`.
    pub fn refresh_mounts(&mut self, out: &mut DiskMetrics, selected_device: Option<&str>) {
        self.mounts = read_mounts();
        self.mounts_loaded = true;
        self.apply_mounts(out, selected_device);
    }

    /// Resolves the deduplicated mount table into rows with their capacities.
    fn apply_mounts(&self, out: &mut DiskMetrics, selected_device: Option<&str>) {
        out.mounts = self.mounts.iter().filter_map(mount_usage).collect();
        out.usage_pct =
            select_mount(&out.mounts, selected_device).map_or(0.0, |mount| mount.usage_pct);
    }

    /// Seconds since the previous tick, `None` on the first one or when two
    /// ticks land on top of each other.
    fn elapsed_secs(&mut self) -> Option<f64> {
        let now = Instant::now();
        let elapsed = self
            .last_tick
            .map(|last| now.duration_since(last).as_secs_f64());
        self.last_tick = Some(now);
        elapsed.filter(|secs| *secs > MIN_SAMPLE_SECS)
    }

    fn collect_devices(&mut self, elapsed: Option<f64>) -> Vec<PhysicalDisk> {
        let diskstats = read_diskstats();
        let temperatures = device_temperatures();
        let infos = physical_block_devices();

        let mut devices = Vec::with_capacity(infos.len());
        let mut observed = HashMap::with_capacity(infos.len());

        for info in infos.into_iter() {
            let current = diskstats.get(&info.name).copied().unwrap_or_default();
            let (read_bps, write_bps) = match (self.counters.get(&info.name).copied(), elapsed) {
                (Some(previous), Some(secs)) => (
                    sector_rate(previous.read_sectors, current.read_sectors, secs),
                    sector_rate(previous.write_sectors, current.write_sectors, secs),
                ),
                _ => (0.0, 0.0),
            };
            observed.insert(info.name.clone(), current);

            let mut disk = PhysicalDisk {
                model: info.model,
                total_bytes: info.total_bytes,
                temp_c: device_temperature(&info.name, &temperatures),
                read_bps,
                write_bps,
                total_read_bytes: current.read_sectors.saturating_mul(SECTOR_BYTES),
                total_write_bytes: current.write_sectors.saturating_mul(SECTOR_BYTES),
                name: info.name,
                ..PhysicalDisk::default()
            };
            disk.read_history.push(read_bps);
            disk.write_history.push(write_bps);
            devices.push(disk);
        }

        // Drop counters for devices that went away, so an unplugged disk cannot
        // produce a delta against counters from an hour ago.
        self.counters = observed;
        devices
    }
}

impl Default for DiskCollector {
    fn default() -> Self {
        Self::new()
    }
}

struct BlockDeviceInfo {
    name: String,
    model: String,
    total_bytes: u64,
}

/// Whole physical block devices, smallest name first.
fn physical_block_devices() -> Vec<BlockDeviceInfo> {
    let Ok(entries) = fs::read_dir(SYS_BLOCK) else {
        return Vec::new();
    };

    let mut devices = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let sectors = read_u64(&path.join("size")).unwrap_or(0);
        if !device_is_eligible(&name, sectors) {
            continue;
        }

        devices.push(BlockDeviceInfo {
            model: read_trim(&path.join("device/model")).unwrap_or_else(|| name.clone()),
            total_bytes: sectors.saturating_mul(SECTOR_BYTES),
            name,
        });
    }

    devices.sort_by(|left, right| left.name.cmp(&right.name));
    devices
}

/// A device is worth showing only when its name is a real disk and it has
/// sectors: an empty SD-card reader still shows up as `sda` with a size of 0.
fn device_is_eligible(name: &str, sectors: u64) -> bool {
    !name.is_empty()
        && sectors > 0
        && !VIRTUAL_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

fn read_diskstats() -> HashMap<String, DiskCounters> {
    match fs::read_to_string(PROC_DISKSTATS) {
        Ok(contents) => parse_diskstats(&contents),
        Err(err) => {
            tracing::debug!(%err, "could not read /proc/diskstats");
            HashMap::new()
        }
    }
}

/// `/proc/diskstats` columns, 0-based: `[2]` device, `[5]` sectors read,
/// `[9]` sectors written. Partitions are included and simply never looked up.
fn parse_diskstats(contents: &str) -> HashMap<String, DiskCounters> {
    let mut counters = HashMap::new();

    for line in contents.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 10 {
            continue;
        }
        let (Ok(read_sectors), Ok(write_sectors)) =
            (fields[5].parse::<u64>(), fields[9].parse::<u64>())
        else {
            continue;
        };
        counters.insert(
            fields[2].to_string(),
            DiskCounters {
                read_sectors,
                write_sectors,
            },
        );
    }

    counters
}

/// Bytes per second from two sector counters. A counter that went backwards
/// (reset, hot-plug, 32-bit wrap) is zero, not a multi-terabyte spike.
fn sector_rate(previous_sectors: u64, current_sectors: u64, secs: f64) -> f64 {
    if secs <= MIN_SAMPLE_SECS {
        return 0.0;
    }
    let bytes = current_sectors.saturating_sub(previous_sectors) as f64 * SECTOR_BYTES as f64;
    finite(bytes / secs).min(MAX_RATE_BPS)
}

/// `(controller basename, degrees Celsius)` for every hwmon that reports storage
/// temperature: NVMe controllers and SATA drives behind `drivetemp`.
fn device_temperatures() -> Vec<(String, f32)> {
    let mut temperatures = Vec::new();

    for dir in hwmon_dirs() {
        let name = read_trim(&dir.join("name")).unwrap_or_default();
        if name != "nvme" && name != "drivetemp" {
            continue;
        }
        let Some(controller) = device_basename(&dir.join("device")) else {
            continue;
        };
        let Some(temp) = read_millis(&dir.join("temp1_input")) else {
            continue;
        };
        temperatures.push((controller, temp));
    }

    temperatures.sort_by(|left, right| left.0.cmp(&right.0));
    temperatures
}

/// Matches `/sys/block/<dev>/device` against the hwmon's controller, which is
/// the same symlink target (`nvme0`, `0:0:0:0`) on both sides.
///
/// There is deliberately no positional fallback: borrowing the temperature of
/// whichever hwmon happens to sort at the same index reports another drive's
/// numbers for a device that exposes no sensor at all.
fn device_temperature(block: &str, temperatures: &[(String, f32)]) -> Option<f32> {
    let controller = device_basename(&Path::new(SYS_BLOCK).join(block).join("device"))?;
    temperatures
        .iter()
        .find(|(candidate, _)| *candidate == controller)
        .map(|(_, temp)| *temp)
}

fn hwmon_dirs() -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(SYS_HWMON) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("hwmon"))
        })
        .collect();
    dirs.sort();
    dirs
}

/// Canonical basename of a sysfs symlink, e.g. `nvme0` or `0000:00:18.3`.
fn device_basename(path: &Path) -> Option<String> {
    fs::canonicalize(path)
        .ok()?
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
}

fn read_mounts() -> Vec<MountCandidate> {
    match fs::read_to_string(PROC_MOUNTINFO) {
        Ok(contents) => dedupe_mounts(parse_mountinfo(&contents)),
        Err(err) => {
            tracing::debug!(%err, "could not read /proc/self/mountinfo");
            Vec::new()
        }
    }
}

/// Parses `/proc/self/mountinfo`:
/// `<id> <parent> <major:minor> <root> <mount point> <options> [optional...] - <fstype> <source> <super options>`.
fn parse_mountinfo(contents: &str) -> Vec<MountCandidate> {
    let mut candidates = Vec::new();

    for line in contents.lines() {
        let Some((head, tail)) = line.split_once(" - ") else {
            continue;
        };
        let head: Vec<&str> = head.split_whitespace().collect();
        let tail: Vec<&str> = tail.split_whitespace().collect();
        if head.len() < 5 || tail.len() < 2 {
            continue;
        }

        let fs_type = tail[0];
        if !is_real_filesystem(fs_type) {
            continue;
        }

        candidates.push(MountCandidate {
            source: unescape_field(tail[1]),
            mount_point: unescape_field(head[4]),
            fs_type: fs_type.to_string(),
            st_dev: head[2].to_string(),
        });
    }

    candidates
}

/// Filesystems whose numbers describe the kernel, not storage. A FUSE mount of
/// a real filesystem (ntfs-3g, rclone) is kept; only the desktop portals,
/// `fusectl` and anything whose capacity lives on another machine are not.
fn is_real_filesystem(fs_type: &str) -> bool {
    !PSEUDO_FILESYSTEMS.contains(&fs_type)
        && !REMOTE_FILESYSTEMS.contains(&fs_type)
        && !fs_type.starts_with("cgroup")
        && !fs_type.starts_with("fuse.portal")
        && fs_type != "fuse.gvfsd-fuse"
}

/// One row per filesystem: a Btrfs pool mounted at `/`, `/home`, `/var/log` and
/// ten more subvolumes shares one source and one `st_dev`, so it collapses to
/// the mount point closest to the root.
fn dedupe_mounts(candidates: Vec<MountCandidate>) -> Vec<MountCandidate> {
    let mut best: HashMap<(String, String), MountCandidate> = HashMap::new();

    for candidate in candidates {
        let key = (candidate.source.clone(), candidate.st_dev.clone());
        match best.get(&key) {
            Some(existing) if !is_preferred_mount(&candidate, existing) => {}
            _ => {
                best.insert(key, candidate);
            }
        }
    }

    let mut mounts: Vec<MountCandidate> = best.into_values().collect();
    mounts.sort_by(|left, right| {
        mount_rank(&left.mount_point)
            .cmp(&mount_rank(&right.mount_point))
            .then_with(|| left.mount_point.cmp(&right.mount_point))
    });
    mounts
}

/// `"/"` first, then the shortest mount point, so a Btrfs pool is represented by
/// its top-level subvolume instead of one row per subvolume.
fn mount_rank(mount_point: &str) -> (bool, usize) {
    (mount_point != "/", mount_point.len())
}

fn is_preferred_mount(candidate: &MountCandidate, existing: &MountCandidate) -> bool {
    (
        mount_rank(&candidate.mount_point),
        candidate.mount_point.as_str(),
    ) < (
        mount_rank(&existing.mount_point),
        existing.mount_point.as_str(),
    )
}

/// `mountinfo` escapes space, tab, newline and backslash as exactly three
/// octal digits; anything shorter is not an escape and is left verbatim.
fn unescape_field(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    let mut chars = field.chars().peekable();

    while let Some(character) = chars.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        let digits: String = chars.by_ref().take(3).collect();
        let is_escape =
            digits.len() == 3 && digits.chars().all(|digit| ('0'..='7').contains(&digit));
        let decoded = is_escape
            .then(|| u8::from_str_radix(&digits, 8).ok().map(char::from))
            .flatten();

        match decoded {
            Some(decoded) => out.push(decoded),
            None => {
                out.push('\\');
                out.push_str(&digits);
            }
        }
    }

    out
}

fn mount_usage(candidate: &MountCandidate) -> Option<DiskMount> {
    let (total_bytes, used_bytes, available_bytes) = statvfs(&candidate.mount_point)?;
    if total_bytes == 0 {
        return None;
    }

    Some(DiskMount {
        device: candidate.source.trim_start_matches("/dev/").to_string(),
        mount_point: candidate.mount_point.clone(),
        fs_type: candidate.fs_type.clone(),
        total_bytes,
        used_bytes,
        available_bytes,
        usage_pct: clamp_pct((used_bytes as f64 / total_bytes as f64 * 100.0) as f32),
    })
}

/// `(total, used, available)` in bytes. `used` is `total - free`, so reserved
/// blocks count as used exactly like `df` reports them.
fn statvfs(path: &str) -> Option<(u64, u64, u64)> {
    let path = CString::new(path).ok()?;
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stats) } != 0 {
        return None;
    }

    let block = if stats.f_frsize > 0 {
        stats.f_frsize
    } else {
        stats.f_bsize
    };
    let total = stats.f_blocks.saturating_mul(block);
    let free = stats.f_bfree.saturating_mul(block);
    let available = stats.f_bavail.saturating_mul(block);
    Some((total, total.saturating_sub(free), available))
}

/// The mount the panel reports on: the selected device's mount when one is
/// pinned, otherwise `/`.
fn select_mount<'a>(mounts: &'a [DiskMount], selected: Option<&str>) -> Option<&'a DiskMount> {
    if let Some(selected) = selected {
        let wanted = selected.trim_end_matches('/');
        let wanted = if wanted.is_empty() { "/" } else { wanted };

        if let Some(found) = mounts
            .iter()
            .find(|mount| mount.mount_point.trim_end_matches('/') == wanted)
        {
            return Some(found);
        }

        let wanted_device = selected.trim_start_matches("/dev/");
        if let Some(found) = mounts.iter().find(|mount| {
            let device = mount.device.trim_start_matches("/dev/");
            device == wanted_device || device.starts_with(wanted_device)
        }) {
            return Some(found);
        }
    }

    mounts
        .iter()
        .find(|mount| mount.mount_point == "/")
        .or_else(|| mounts.first())
}

/// `selected_device` may be a whole-disk name (`nvme0n1`) or a partition or
/// mount source (`nvme0n1p2`); both resolve to the disk they belong to.
fn device_matches(disk: &PhysicalDisk, selector: &str) -> bool {
    let selector = selector.trim_start_matches("/dev/").trim_matches('/');
    !selector.is_empty() && (disk.name == selector || selector.starts_with(disk.name.as_str()))
}

fn clamp_pct(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        0.0
    }
}

fn finite(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn read_trim(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn read_u64(path: &Path) -> Option<u64> {
    read_trim(path)?.parse::<u64>().ok()
}

fn read_millis(path: &Path) -> Option<f32> {
    read_u64(path).map(|milli| milli as f32 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mount(source: &str, mount_point: &str, fs_type: &str, st_dev: &str) -> MountCandidate {
        MountCandidate {
            source: source.to_string(),
            mount_point: mount_point.to_string(),
            fs_type: fs_type.to_string(),
            st_dev: st_dev.to_string(),
        }
    }

    fn mountinfo(candidates: &[MountCandidate]) -> String {
        candidates
            .iter()
            .enumerate()
            .map(|(index, candidate)| {
                format!(
                    "{} 1 {} / {} rw,noatime - {} {} rw\n",
                    index + 40,
                    candidate.st_dev,
                    candidate.mount_point,
                    candidate.fs_type,
                    candidate.source
                )
            })
            .collect()
    }

    #[test]
    fn parses_diskstats_sector_columns() {
        let contents = "\
 259       0 nvme0n1 921430334 114 910872002 1400000 270015600 90201 162709880 970000 0 900000 2100000 0 0 0 0
 259       1 nvme0n1p1 26018 0 10 20 7744 0 0 30 0 40 50 0 0 0 0
   1       0 ram0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
 252       0 zram0 6024960 0 19155240 90000 1000000 0 500000 20000 0 0 0 0 0 0 0
";

        let counters = parse_diskstats(contents);

        assert_eq!(
            counters.get("nvme0n1"),
            Some(&DiskCounters {
                read_sectors: 910_872_002,
                write_sectors: 162_709_880,
            }),
            "columns 5 and 9 are the sector counters"
        );
        assert_eq!(counters["nvme0n1p1"].read_sectors, 10);
        assert_eq!(counters["ram0"].read_sectors, 0);
        assert_eq!(counters["zram0"].read_sectors, 19_155_240);
        assert_eq!(counters.len(), 4);
    }

    #[test]
    fn diskstats_skips_truncated_and_garbage_lines() {
        let contents = "\
  259 nvme0n1 1 2 3
garbage
  259       0 nvme1n1 1 2 3 4 5 6 7 8
";
        let counters = parse_diskstats(contents);

        assert_eq!(counters.len(), 1, "only the complete line survives");
        assert_eq!(
            counters["nvme1n1"],
            DiskCounters {
                read_sectors: 3,
                write_sectors: 7,
            }
        );
    }

    #[test]
    fn physical_device_filter_drops_virtual_disks_and_empty_readers() {
        // Names that are never a disk you can point at.
        for name in [
            "loop0", "ram0", "zram0", "dm-0", "sr0", "md127", "nbd3", "fd0",
        ] {
            assert!(
                !device_is_eligible(name, 4096),
                "{name} must not be listed as a physical disk"
            );
        }

        // The host's two NVMe drives are real and non-empty.
        assert!(device_is_eligible("nvme0n1", 2_000_409_264));
        assert!(device_is_eligible("nvme1n1", 1_953_525_168));

        // `sda`/`sdb` are empty card readers: zero sectors means no media.
        assert!(!device_is_eligible("sda", 0));
        assert!(!device_is_eligible("sdb", 0));
    }

    #[test]
    fn btrfs_subvolumes_collapse_to_one_mount_row() {
        let contents = mountinfo(&[
            mount("/dev/nvme0n1p2", "/home", "btrfs", "0:35"),
            mount("/dev/nvme0n1p2", "/var/log", "btrfs", "0:35"),
            mount("/dev/nvme0n1p2", "/", "btrfs", "0:35"),
            mount("/dev/nvme0n1p2", "/home/cadu/Projects", "btrfs", "0:35"),
            mount("/dev/nvme1n1p2", "/home/cadu/Archive", "btrfs", "0:36"),
            mount("/dev/nvme0n1p1", "/boot/efi", "vfat", "0:33"),
            mount("tmpfs", "/run", "tmpfs", "0:41"),
            mount("proc", "/proc", "proc", "0:39"),
            mount("portal", "/run/user/1000/doc", "fuse.portal", "0:52"),
        ]);

        let mounts = dedupe_mounts(parse_mountinfo(&contents));
        let points: Vec<&str> = mounts.iter().map(|m| m.mount_point.as_str()).collect();

        assert_eq!(
            points,
            vec!["/", "/boot/efi", "/home/cadu/Archive"],
            "one row per filesystem, root first"
        );
        assert_eq!(mounts[0].fs_type, "btrfs");
        assert_eq!(mounts[1].source, "/dev/nvme0n1p1");
    }

    #[test]
    fn bind_mounts_dedupe_by_st_dev_and_shortest_path() {
        let contents = mountinfo(&[
            mount("/dev/nvme0n1p2", "/home/cadu/Projects", "btrfs", "0:35"),
            mount("/dev/nvme0n1p2", "/", "btrfs", "0:35"),
            // Same filesystem reached a second time through a different source.
            mount("/dev/disk/by-uuid/1234", "/mnt/b", "btrfs", "0:35"),
        ]);

        let mounts = dedupe_mounts(parse_mountinfo(&contents));

        assert_eq!(mounts.len(), 2, "different sources, same st_dev both kept");
        assert_eq!(mounts[0].mount_point, "/");
        assert_eq!(mounts[1].mount_point, "/mnt/b", "shortest wins over /home");
    }

    #[test]
    fn pseudo_filesystems_are_not_disks() {
        for fs_type in [
            "tmpfs",
            "devtmpfs",
            "proc",
            "sysfs",
            "cgroup2",
            "cgroup",
            "overlay",
            "squashfs",
            "fuse.portal",
            "autofs",
            "tracefs",
            "debugfs",
            "efivarfs",
            "ramfs",
            "hugetlbfs",
            "mqueue",
            "pstore",
            "securityfs",
            "bpf",
            "configfs",
            "rpc_pipefs",
            "nsfs",
        ] {
            assert!(!is_real_filesystem(fs_type), "{fs_type} must be skipped");
        }

        for fs_type in ["btrfs", "ext4", "xfs", "vfat", "f2fs", "ntfs3", "fuse.ntfs"] {
            assert!(is_real_filesystem(fs_type), "{fs_type} must be kept");
        }
    }

    #[test]
    fn remote_filesystems_are_not_probed_with_statvfs() {
        // A stalled SSHFS or NFS mount would block `statvfs(2)` on the UI thread
        // for as long as the peer takes to answer.
        for fs_type in [
            "nfs",
            "nfs4",
            "cifs",
            "smb3",
            "fuse.sshfs",
            "9p",
            "davfs",
            "glusterfs",
            "ceph",
        ] {
            assert!(!is_real_filesystem(fs_type), "{fs_type} must be skipped");
        }
    }

    #[test]
    fn a_sensorless_disk_never_borrows_another_drives_temperature() {
        let temperatures = [("nvme0".to_string(), 41.5), ("nvme1".to_string(), 38.0)];

        // A block device whose `/sys/block/<dev>/device` cannot be resolved has
        // no sensor of its own, whatever the hwmon list looks like.
        assert_eq!(
            device_temperature("sdz", &temperatures),
            None,
            "no positional fallback: that would show nvme0's temperature"
        );
        assert_eq!(device_temperature("sdz", &[]), None);
    }

    #[test]
    fn mountinfo_unescapes_octal_fields() {
        assert_eq!(
            unescape_field("/media/Card\\040Reader"),
            "/media/Card Reader"
        );
        assert_eq!(unescape_field("/mnt/tab\\011name"), "/mnt/tab\tname");
        assert_eq!(unescape_field("/plain"), "/plain");
        // A truncated escape is left exactly as it came in.
        assert_eq!(unescape_field("/odd\\04"), "/odd\\04");
    }

    #[test]
    fn sector_rate_clamps_wraps_and_spikes() {
        // 1 GiB in one second.
        let rate = sector_rate(0, 2 * 1024 * 1024, 1.0);
        assert!((rate - 1_073_741_824.0).abs() < 1.0, "got {rate}");

        // Counter reset: never negative, never a spike.
        assert_eq!(sector_rate(1_000, 10, 1.0), 0.0);
        // A wild delta is capped instead of flattening the chart.
        assert_eq!(sector_rate(0, u64::MAX, 1.0), MAX_RATE_BPS);
        // Too-short window is dropped rather than multiplied.
        assert_eq!(sector_rate(0, 1024, 0.001), 0.0);
    }

    #[test]
    fn selected_mount_prefers_root_then_the_pin() {
        let mounts = vec![
            DiskMount {
                mount_point: "/".to_string(),
                device: "nvme0n1p2".to_string(),
                usage_pct: 61.0,
                ..DiskMount::default()
            },
            DiskMount {
                mount_point: "/boot/efi".to_string(),
                device: "nvme0n1p1".to_string(),
                usage_pct: 4.0,
                ..DiskMount::default()
            },
            DiskMount {
                mount_point: "/home/cadu/Archive".to_string(),
                device: "nvme1n1p2".to_string(),
                usage_pct: 71.0,
                ..DiskMount::default()
            },
        ];

        assert_eq!(
            select_mount(&mounts, None).map(|m| m.mount_point.as_str()),
            Some("/")
        );
        assert_eq!(
            select_mount(&mounts, Some("/boot/efi")).map(|m| m.usage_pct),
            Some(4.0)
        );
        assert_eq!(
            select_mount(&mounts, Some("nvme1n1p2")).map(|m| m.mount_point.as_str()),
            Some("/home/cadu/Archive"),
            "a pinned partition resolves through its mount"
        );
        assert_eq!(
            select_mount(&mounts, Some("sdz9")).map(|m| m.mount_point.as_str()),
            Some("/"),
            "an unknown pin falls back to the root mount"
        );
    }

    #[test]
    fn device_selector_matches_disk_partition_or_path() {
        let disk = PhysicalDisk {
            name: "nvme0n1".to_string(),
            ..PhysicalDisk::default()
        };

        assert!(device_matches(&disk, "nvme0n1"));
        assert!(device_matches(&disk, "nvme0n1p2"));
        assert!(device_matches(&disk, "/dev/nvme0n1"));
        assert!(!device_matches(&disk, "nvme1n1"));
        assert!(!device_matches(&disk, ""));
    }

    /// Live smoke test against this host: two NVMe drives, two empty card
    /// readers, one zram disk and a Btrfs root.
    #[test]
    fn live_collection_reports_host_disks() {
        let mut collector = DiskCollector::new();
        let mut out = DiskMetrics::default();
        collector.collect(&mut out, None, true);

        assert!(!out.mounts.is_empty(), "the host has mounted filesystems");
        assert!(
            out.mounts.iter().any(|mount| mount.mount_point == "/"),
            "root mount must be listed"
        );
        for mount in &out.mounts {
            assert!(mount.total_bytes > 0, "{mount:?} has no capacity");
            assert!((0.0..=100.0).contains(&mount.usage_pct));
        }
        let mount_points: Vec<&str> = out.mounts.iter().map(|m| m.mount_point.as_str()).collect();
        let mut deduped = mount_points.clone();
        deduped.dedup();
        assert_eq!(mount_points, deduped, "no duplicate mount rows");

        let names: Vec<&str> = out.devices.iter().map(|disk| disk.name.as_str()).collect();
        assert!(
            names.iter().all(|name| !name.starts_with("zram")
                && !name.starts_with("loop")
                && !name.starts_with("dm-")),
            "virtual disks leaked into {names:?}"
        );

        // Every device that survived carries a model and a size.
        for disk in &out.devices {
            assert!(disk.total_bytes > 0, "{disk:?} has no size");
            assert!(!disk.model.is_empty(), "{disk:?} has no model");
        }

        println!(
            "live disks: {:?} | mounts: {:?} | root {:.1}% | read {:.0} B/s write {:.0} B/s",
            out.devices
                .iter()
                .map(|disk| format!(
                    "{} [{}] {:.0} GiB {}°C",
                    disk.name,
                    disk.model,
                    disk.total_bytes as f64 / 1_073_741_824.0,
                    disk.temp_c.unwrap_or(f32::NAN)
                ))
                .collect::<Vec<_>>(),
            out.mounts
                .iter()
                .map(|mount| format!("{} {}%", mount.mount_point, mount.usage_pct))
                .collect::<Vec<_>>(),
            out.usage_pct,
            out.read_bps,
            out.write_bps,
        );

        if Path::new("/sys/block/nvme0n1").exists() {
            assert!(
                names.contains(&"nvme0n1"),
                "host NVMe must be listed, got {names:?}"
            );
            assert!(
                out.devices
                    .iter()
                    .any(|disk| disk.name.starts_with("nvme") && disk.temp_c.is_some()),
                "at least one NVMe must report hwmon temperature"
            );
        }
    }
}
