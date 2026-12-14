//! Network telemetry.
//!
//! Rates come from the `/proc/net/dev` counters (one cheap read per tick), link
//! state and addresses from sysfs and `getifaddrs(3)`. The interface the panel
//! reports on is the default route's, unless the user pinned one in the config.

use std::collections::HashMap;
use std::ffi::CStr;
use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::time::Instant;

use super::types::{NetworkInterface, NetworkMetrics, RingBuffer};

/// 100 GbE in bytes per second: above this a delta is a counter glitch, and
/// plotting it would flatten every real sample around it.
const MAX_RATE_BPS: f64 = 12.5e9;
/// Shorter than this and the tick is a double-fire, not a sample.
const MIN_SAMPLE_SECS: f64 = 0.01;

const SYS_NET: &str = "/sys/class/net";
const PROC_NET_DEV: &str = "/proc/net/dev";
const PROC_NET_ROUTE: &str = "/proc/net/route";

/// Bridges, container plumbing and tunnels that belong in `docker ps`, not in
/// the panel. They are still listed when the user pins one explicitly.
const NOISE_PREFIXES: &[&str] = &["veth", "docker", "br-", "virbr"];

/// Collects per-interface rates and the aggregate for the selected interface.
pub struct NetworkCollector {
    last_tick: Option<Instant>,
    /// Byte counters from the previous tick, per interface.
    counters: HashMap<String, Counters>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Counters {
    rx_bytes: u64,
    tx_bytes: u64,
}

/// Link state for one interface, read from sysfs and `getifaddrs`.
struct LinkInfo {
    is_physical: bool,
    is_up: bool,
    mac: Option<String>,
    speed_mbps: Option<u32>,
    ipv4: Option<String>,
    ipv6: Option<String>,
}

#[derive(Debug, Default)]
struct Addresses {
    ipv4: Option<String>,
    /// Preferred, i.e. not link-local.
    ipv6: Option<String>,
    ipv6_link_local: Option<String>,
}

impl NetworkCollector {
    pub fn new() -> Self {
        Self {
            last_tick: None,
            counters: HashMap::new(),
        }
    }

    /// Fills `out` for one tick. `selected_iface` pins an interface by name;
    /// `None` follows the default route.
    pub fn collect(&mut self, out: &mut NetworkMetrics, selected_iface: Option<&str>) {
        let elapsed = self.elapsed_secs();
        let addresses = local_addresses();

        let mut interfaces = Vec::new();
        let mut counts = HashMap::new();
        let mut deltas: HashMap<String, (u64, u64)> = HashMap::new();

        for (name, current) in read_net_dev() {
            let (rx_bps, tx_bps, delta_rx, delta_tx) =
                match (self.counters.get(&name).copied(), elapsed) {
                    (Some(previous), Some(secs)) => (
                        counter_rate(previous.rx_bytes, current.rx_bytes, secs),
                        counter_rate(previous.tx_bytes, current.tx_bytes, secs),
                        current.rx_bytes.saturating_sub(previous.rx_bytes),
                        current.tx_bytes.saturating_sub(previous.tx_bytes),
                    ),
                    // No baseline yet: the first tick shows rates of zero rather
                    // than the traffic of an entire uptime.
                    _ => (0.0, 0.0, 0, 0),
                };
            counts.insert(name.clone(), current);
            deltas.insert(name.clone(), (delta_rx, delta_tx));

            // A pinned interface stays visible even when it looks like plumbing,
            // because the user asked for it by name.
            if is_noise(&name) && selected_iface != Some(name.as_str()) {
                continue;
            }

            let link = link_info(&name, addresses.get(&name));
            interfaces.push(NetworkInterface {
                name,
                is_physical: link.is_physical,
                rx_bps,
                tx_bps,
                total_rx_bytes: current.rx_bytes,
                total_tx_bytes: current.tx_bytes,
                is_up: link.is_up,
                mac: link.mac,
                speed_mbps: link.speed_mbps,
                ipv4: link.ipv4,
                ipv6: link.ipv6,
            });
        }

        self.counters = counts;

        // Physical links first so the popup's list starts with the cable.
        interfaces.sort_by(|left, right| {
            (!left.is_physical, left.name.as_str()).cmp(&(!right.is_physical, right.name.as_str()))
        });
        out.interfaces = interfaces;

        apply_selection(
            out,
            selected_iface,
            default_route_for(selected_iface).as_deref(),
        );

        if let Some((delta_rx, delta_tx)) = out
            .selected
            .as_deref()
            .and_then(|selected| deltas.get(selected))
        {
            out.session_rx_bytes = out.session_rx_bytes.saturating_add(*delta_rx);
            out.session_tx_bytes = out.session_tx_bytes.saturating_add(*delta_tx);
        }

        out.peak_rx_bps = out.peak_rx_bps.max(out.rx_bps);
        out.peak_tx_bps = out.peak_tx_bps.max(out.tx_bps);
        out.rx_history.push(finite(out.rx_bps));
        out.tx_history.push(finite(out.tx_bps));
    }

    /// Resolves `out.selected` to `selected_iface` (or the default route) from
    /// the interface list already collected, without waiting for the next tick.
    ///
    /// Picking an interface in the popup used to show the previous link's rows
    /// until the next tick, up to `Config::update_interval_secs` later.
    pub fn apply_selection(&mut self, out: &mut NetworkMetrics, selected_iface: Option<&str>) {
        apply_selection(
            out,
            selected_iface,
            default_route_for(selected_iface).as_deref(),
        );
    }

    /// Zero the session totals and peaks, as `Message::ResetNetworkSession`
    /// asks; the current rates keep flowing on the next tick.
    pub fn reset_session(&mut self, out: &mut NetworkMetrics) {
        out.session_rx_bytes = 0;
        out.session_tx_bytes = 0;
        out.peak_rx_bps = 0.0;
        out.peak_tx_bps = 0.0;
    }

    fn elapsed_secs(&mut self) -> Option<f64> {
        let now = Instant::now();
        let elapsed = self
            .last_tick
            .map(|last| now.duration_since(last).as_secs_f64());
        self.last_tick = Some(now);
        elapsed.filter(|secs| *secs > MIN_SAMPLE_SECS)
    }
}

impl Default for NetworkCollector {
    fn default() -> Self {
        Self::new()
    }
}

/// True for interfaces the panel hides unless the user pins them.
fn is_noise(name: &str) -> bool {
    name == "lo" || NOISE_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// The default route only matters when the user has not pinned an interface.
fn default_route_for(selected_iface: Option<&str>) -> Option<String> {
    selected_iface.is_none().then(read_default_route).flatten()
}

/// Resolves and installs the interface the module reports on.
///
/// A change of interface invalidates everything measured on the old one: its
/// history would plot the new link's rates next to the old link's samples, and
/// its session totals would silently add two links' traffic together.
fn apply_selection(out: &mut NetworkMetrics, requested: Option<&str>, default_route: Option<&str>) {
    let next = resolve_selection(requested, default_route, &out.interfaces);
    if out.selected != next {
        clear_interface_totals(out);
    }
    out.selected = next;
    install_selected_rates(out);
}

/// Drops the series and totals that belonged to the previously selected link.
fn clear_interface_totals(out: &mut NetworkMetrics) {
    out.rx_history = RingBuffer::default();
    out.tx_history = RingBuffer::default();
    out.peak_rx_bps = 0.0;
    out.peak_tx_bps = 0.0;
    out.session_rx_bytes = 0;
    out.session_tx_bytes = 0;
}

/// Copies the newly selected interface's rates onto the aggregate fields, so the
/// panel stops showing the previous link's numbers the moment the choice lands.
fn install_selected_rates(out: &mut NetworkMetrics) {
    let interface = out
        .selected
        .as_deref()
        .and_then(|name| out.interfaces.iter().find(|iface| iface.name == name));

    match interface {
        Some(interface) => {
            out.rx_bps = interface.rx_bps;
            out.tx_bps = interface.tx_bps;
        }
        None => {
            out.rx_bps = 0.0;
            out.tx_bps = 0.0;
        }
    }
}

/// `/proc/net/dev`: `name: rx_bytes ... (8 rx fields) ... tx_bytes ...`.
fn read_net_dev() -> Vec<(String, Counters)> {
    match fs::read_to_string(PROC_NET_DEV) {
        Ok(contents) => parse_net_dev(&contents),
        Err(err) => {
            tracing::debug!(%err, "could not read /proc/net/dev");
            Vec::new()
        }
    }
}

fn parse_net_dev(contents: &str) -> Vec<(String, Counters)> {
    let mut counters = Vec::new();

    for line in contents.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }

        let fields: Vec<&str> = rest.split_whitespace().collect();
        if fields.len() < 9 {
            continue;
        }
        let (Ok(rx_bytes), Ok(tx_bytes)) = (fields[0].parse::<u64>(), fields[8].parse::<u64>())
        else {
            continue;
        };

        counters.push((name.to_string(), Counters { rx_bytes, tx_bytes }));
    }

    // Sorted so the interface list and its tests do not depend on kernel order.
    counters.sort_by(|left, right| left.0.cmp(&right.0));
    counters
}

fn read_default_route() -> Option<String> {
    let contents = fs::read_to_string(PROC_NET_ROUTE).ok()?;
    parse_default_route(&contents)
}

/// `/proc/net/route`: `<iface> <destination> <gateway> <flags> ...`. The default
/// route is the one with destination `00000000`; when several exist (a VPN next
/// to the LAN) the one that also sets the gateway flag wins.
fn parse_default_route(contents: &str) -> Option<String> {
    let mut fallback = None;

    for line in contents.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 4 || fields[1] != "00000000" {
            continue;
        }

        let flags = u32::from_str_radix(fields[3], 16).unwrap_or(0);
        const RTF_GATEWAY: u32 = 0x0002;
        if flags & RTF_GATEWAY != 0 {
            return Some(fields[0].to_string());
        }
        fallback.get_or_insert_with(|| fields[0].to_string());
    }

    fallback
}

/// Which interface the panel reports on.
fn resolve_selection(
    requested: Option<&str>,
    default_route: Option<&str>,
    interfaces: &[NetworkInterface],
) -> Option<String> {
    if let Some(requested) = requested {
        // A pin that no longer exists resolves to nothing: the panel shows
        // "unavailable" instead of silently following another interface.
        return interfaces
            .iter()
            .any(|interface| interface.name == requested)
            .then(|| requested.to_string());
    }

    if let Some(default_route) = default_route
        && let Some(found) = interfaces
            .iter()
            .find(|interface| interface.name == default_route)
    {
        return Some(found.name.clone());
    }

    interfaces
        .iter()
        .find(|interface| interface.is_physical && interface.is_up)
        .or_else(|| interfaces.iter().find(|interface| interface.is_up))
        .or_else(|| interfaces.first())
        .map(|interface| interface.name.clone())
}

fn link_info(name: &str, addresses: Option<&Addresses>) -> LinkInfo {
    let root = Path::new(SYS_NET).join(name);

    LinkInfo {
        is_physical: root.join("device").exists(),
        is_up: read_trim(&root.join("operstate")).as_deref() == Some("up"),
        mac: read_trim(&root.join("address"))
            .filter(|mac| !mac.is_empty() && mac != "00:00:00:00:00:00"),
        speed_mbps: read_trim(&root.join("speed"))
            .and_then(|speed| speed.parse::<i64>().ok())
            .filter(|speed| *speed > 0)
            .and_then(|speed| u32::try_from(speed).ok()),
        ipv4: addresses.and_then(|addresses| addresses.ipv4.clone()),
        ipv6: addresses.and_then(|addresses| {
            addresses
                .ipv6
                .clone()
                .or_else(|| addresses.ipv6_link_local.clone())
        }),
    }
}

/// Bytes per second from two byte counters. A counter that moved backwards
/// (reset, interface recreated) yields zero, and an absurd delta is capped.
fn counter_rate(previous: u64, current: u64, secs: f64) -> f64 {
    if secs <= MIN_SAMPLE_SECS {
        return 0.0;
    }
    finite(current.saturating_sub(previous) as f64 / secs).min(MAX_RATE_BPS)
}

/// Owns the `getifaddrs(3)` list so the matching `freeifaddrs(3)` runs on every
/// exit path, including an early return out of the walk.
struct IfAddrs(*mut libc::ifaddrs);

impl IfAddrs {
    fn load() -> Option<Self> {
        let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
        if unsafe { libc::getifaddrs(&mut head) } != 0 || head.is_null() {
            tracing::debug!("getifaddrs returned no addresses");
            return None;
        }
        Some(Self(head))
    }

    fn head(&self) -> *mut libc::ifaddrs {
        self.0
    }
}

impl Drop for IfAddrs {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { libc::freeifaddrs(self.0) };
        }
    }
}

/// Local addresses per interface, one IPv4 and the best IPv6.
fn local_addresses() -> HashMap<String, Addresses> {
    let mut addresses: HashMap<String, Addresses> = HashMap::new();
    let Some(table) = IfAddrs::load() else {
        return addresses;
    };

    let mut cursor = table.head();
    while !cursor.is_null() {
        let entry = unsafe { &*cursor };
        cursor = entry.ifa_next;

        if entry.ifa_addr.is_null() || entry.ifa_name.is_null() {
            continue;
        }
        let Ok(name) = unsafe { CStr::from_ptr(entry.ifa_name) }.to_str() else {
            continue;
        };
        let slot = addresses.entry(name.to_string()).or_default();

        match unsafe { address_family(entry.ifa_addr) } {
            libc::AF_INET => {
                if slot.ipv4.is_none() {
                    slot.ipv4 = unsafe { address_text(entry.ifa_addr) };
                }
            }
            libc::AF_INET6 => {
                let Some(text) = (unsafe { address_text(entry.ifa_addr) }) else {
                    continue;
                };
                if text == "::1" {
                    continue;
                }
                if unsafe { is_ipv6_link_local(entry.ifa_addr) } {
                    slot.ipv6_link_local.get_or_insert(text);
                } else {
                    slot.ipv6.get_or_insert(text);
                }
            }
            _ => {}
        }
    }

    addresses
}

/// Address family of a `sockaddr`.
///
/// The family is read unaligned too: `ifa_addr` is only promised to be a
/// readable `sockaddr`, and `&(*address).sa_family` would assume its two bytes
/// are aligned.
///
/// # Safety
///
/// `address` must point at a readable `sockaddr` for the whole call.
unsafe fn address_family(address: *const libc::sockaddr) -> i32 {
    (unsafe { std::ptr::read_unaligned(address.cast::<libc::sa_family_t>()) }) as i32
}

/// Address of one `ifaddrs(3)` entry as text. `sockaddr` stores the address in
/// network byte order already, so `std` can render it without `inet_ntop`.
///
/// The concrete `sockaddr` variants are only aligned for their own family, which
/// a `sockaddr_storage`-sized allocation does not promise, so every field is read
/// unaligned rather than by reference.
///
/// # Safety
///
/// `address` must point at a readable `sockaddr` — `ifa_addr` of a live
/// `ifaddrs(3)` list — for the whole call.
unsafe fn address_text(address: *const libc::sockaddr) -> Option<String> {
    match unsafe { address_family(address) } {
        libc::AF_INET => {
            let sin = unsafe { std::ptr::read_unaligned(address.cast::<libc::sockaddr_in>()) };
            Some(Ipv4Addr::from(sin.sin_addr.s_addr.to_ne_bytes()).to_string())
        }
        libc::AF_INET6 => {
            let sin6 = unsafe { std::ptr::read_unaligned(address.cast::<libc::sockaddr_in6>()) };
            Some(Ipv6Addr::from(sin6.sin6_addr.s6_addr).to_string())
        }
        _ => None,
    }
}

/// `fe80::/10`: real but not routable, so only used when no global address
/// exists.
///
/// # Safety
///
/// Same contract as [`address_text`]: `address` must point at a readable
/// `sockaddr` for the whole call.
unsafe fn is_ipv6_link_local(address: *const libc::sockaddr) -> bool {
    // A non-IPv6 entry has no `sin6_addr` to read: interpreting its bytes as one
    // would report a link-local IPv6 for whatever the family really is.
    if unsafe { address_family(address) } != libc::AF_INET6 {
        return false;
    }

    let sin6 = unsafe { std::ptr::read_unaligned(address.cast::<libc::sockaddr_in6>()) };
    let bytes = sin6.sin6_addr.s6_addr;
    bytes[0] == 0xfe && (bytes[1] & 0xc0) == 0x80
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

#[cfg(test)]
mod tests {
    use super::*;

    fn interface(name: &str, is_physical: bool, is_up: bool) -> NetworkInterface {
        NetworkInterface {
            name: name.to_string(),
            is_physical,
            is_up,
            ..NetworkInterface::default()
        }
    }

    /// Shape of a real `/proc/net/dev` on a COSMIC desktop with Docker and a
    /// USB ethernet dongle.
    const NET_DEV: &str = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 1912029839 1311327    0    0    0     0          0         0 1912029839 1311327    0    0    0     0       0          0
enp42s0: 24431290413 37111632    0    0    0     0          0     72818 45257778256 17508531    0    0    0     0       0          0
enp45s0f3u2u4u2:       0       0    0    0    0     0          0         0        0       0    0    2    0     0       0          0
docker0: 1915629    4945    0    0    0     0          0         0 18126963   22318    0    4    0     0       0          0
";

    #[test]
    fn parses_net_dev_receive_and_transmit_bytes() {
        let counters = parse_net_dev(NET_DEV);

        assert_eq!(counters.len(), 4, "headers are not interfaces");
        assert_eq!(
            counters[1],
            (
                "enp42s0".to_string(),
                Counters {
                    rx_bytes: 24_431_290_413,
                    tx_bytes: 45_257_778_256,
                }
            ),
            "column 0 is rx, column 8 is tx"
        );
        // Interface names are sorted, so `lo` is no longer first.
        assert_eq!(counters[0].0, "docker0");
        assert_eq!(counters[2].1.rx_bytes, 0);
    }

    #[test]
    fn net_dev_skips_truncated_lines() {
        let contents = "\
enp42s0: 100 1 0 0
enp43s0: 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16
";
        let counters = parse_net_dev(contents);

        assert_eq!(counters.len(), 1);
        assert_eq!(counters[0].0, "enp43s0");
        assert_eq!(counters[0].1.tx_bytes, 9);
    }

    /// Shape of a real `/proc/net/route` with a default route plus the Docker
    /// bridge networks.
    const NET_ROUTE: &str = "\
Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT
enp42s0\t00000000\t0173A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0
docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0
br-062f0a93edb6\t000012AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0
enp42s0\t0073A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0
";

    #[test]
    fn parses_the_default_route_only() {
        assert_eq!(parse_default_route(NET_ROUTE).as_deref(), Some("enp42s0"));
        assert_eq!(parse_default_route("Iface\tDestination\n"), None);
    }

    #[test]
    fn default_route_prefers_the_gateway_flag() {
        // A VPN default route (no gateway flag) must not outrank the LAN's.
        let contents = "\
Iface\tDestination\tGateway\tFlags
tun0\t00000000\t00000000\t0001
wlan0\t00000000\t0101A8C0\t0003
";
        assert_eq!(parse_default_route(contents).as_deref(), Some("wlan0"));
        // With no gateway flag anywhere the first default route is still useful.
        let contents = "\
Iface\tDestination\tGateway\tFlags
tun0\t00000000\t00000000\t0001
";
        assert_eq!(parse_default_route(contents).as_deref(), Some("tun0"));
    }

    #[test]
    fn virtual_interfaces_are_filtered_out_of_the_list() {
        for name in [
            "lo",
            "docker0",
            "br-04a339215de3",
            "br-062f0a93edb6",
            "veth181db38",
            "virbr0",
        ] {
            assert!(is_noise(name), "{name} must not reach the panel");
        }

        for name in ["enp42s0", "enp45s0f3u2u4u2", "wlan0", "tailscale0"] {
            assert!(!is_noise(name), "{name} is a real interface");
        }
    }

    #[test]
    fn auto_selection_prefers_route_then_physical_then_up() {
        let interfaces = [
            interface("tailscale0", false, false),
            interface("docker0", false, true),
            interface("enp42s0", true, true),
            interface("wlan0", true, false),
        ];

        assert_eq!(
            resolve_selection(None, Some("enp42s0"), &interfaces).as_deref(),
            Some("enp42s0")
        );
        // No usable default route: the physical link wins over a bridge.
        assert_eq!(
            resolve_selection(None, Some("wwan0"), &interfaces).as_deref(),
            Some("enp42s0")
        );
        // Down physical links are skipped.
        let down = [
            interface("docker0", false, true),
            interface("wlan0", true, false),
        ];
        assert_eq!(
            resolve_selection(None, None, &down).as_deref(),
            Some("docker0")
        );
        // Pinned by the user, missing from the host: unavailable, not a guess.
        assert_eq!(resolve_selection(Some("wwan0"), None, &interfaces), None);
        // Pinned and present, plumbing included.
        assert_eq!(
            resolve_selection(
                Some("br-0a1b"),
                None,
                &[
                    interface("enp42s0", true, true),
                    interface("br-0a1b", false, true),
                ]
            )
            .as_deref(),
            Some("br-0a1b")
        );
        assert_eq!(resolve_selection(None, None, &[]), None);
    }

    #[test]
    fn counter_rate_clamps_resets_and_spikes() {
        assert_eq!(counter_rate(0, 1_000_000, 1.0), 1_000_000.0);
        assert_eq!(
            counter_rate(1_000_000, 500, 1.0),
            0.0,
            "reset is not negative"
        );
        assert_eq!(counter_rate(0, u64::MAX, 0.5), MAX_RATE_BPS);
        assert_eq!(counter_rate(0, 1000, 0.001), 0.0, "double tick is dropped");
    }

    #[test]
    fn reset_session_clears_totals_and_peaks_only() {
        let mut collector = NetworkCollector::new();
        let mut out = NetworkMetrics {
            selected: Some("enp42s0".to_string()),
            session_rx_bytes: 12_345,
            session_tx_bytes: 6_789,
            peak_rx_bps: 9.0,
            peak_tx_bps: 4.0,
            rx_bps: 1.5,
            tx_bps: 0.5,
            ..NetworkMetrics::default()
        };

        collector.reset_session(&mut out);

        assert_eq!(out.session_rx_bytes, 0);
        assert_eq!(out.session_tx_bytes, 0);
        assert_eq!(out.peak_rx_bps, 0.0);
        assert_eq!(out.peak_tx_bps, 0.0);
        assert_eq!(out.rx_bps, 1.5, "the live rate keeps flowing");
        assert_eq!(out.selected.as_deref(), Some("enp42s0"));
    }

    #[test]
    fn switching_interface_resets_the_series_and_installs_the_new_rates() {
        let mut collector = NetworkCollector::new();
        let mut out = NetworkMetrics {
            interfaces: vec![
                NetworkInterface {
                    name: "enp42s0".to_string(),
                    rx_bps: 1_000.0,
                    tx_bps: 500.0,
                    is_physical: true,
                    is_up: true,
                    ..NetworkInterface::default()
                },
                NetworkInterface {
                    name: "wlp3s0".to_string(),
                    rx_bps: 40.0,
                    tx_bps: 20.0,
                    is_physical: true,
                    is_up: true,
                    ..NetworkInterface::default()
                },
            ],
            selected: Some("enp42s0".to_string()),
            rx_bps: 1_000.0,
            tx_bps: 500.0,
            peak_rx_bps: 9_000.0,
            peak_tx_bps: 8_000.0,
            session_rx_bytes: 1_234,
            session_tx_bytes: 567,
            ..NetworkMetrics::default()
        };
        out.rx_history.push(1_000.0);
        out.tx_history.push(500.0);

        collector.apply_selection(&mut out, Some("wlp3s0"));

        assert_eq!(out.selected.as_deref(), Some("wlp3s0"));
        assert_eq!(out.rx_bps, 40.0, "the new link's rate is in effect already");
        assert_eq!(out.tx_bps, 20.0);
        assert!(out.rx_history.is_empty(), "the old link's samples are gone");
        assert!(out.tx_history.is_empty());
        assert_eq!(out.peak_rx_bps, 0.0);
        assert_eq!(out.peak_tx_bps, 0.0);
        assert_eq!(out.session_rx_bytes, 0);
        assert_eq!(out.session_tx_bytes, 0);
    }

    #[test]
    fn reselecting_the_same_interface_keeps_its_history_and_totals() {
        let mut collector = NetworkCollector::new();
        let mut out = NetworkMetrics {
            interfaces: vec![interface("enp42s0", true, true)],
            selected: Some("enp42s0".to_string()),
            peak_rx_bps: 9_000.0,
            session_rx_bytes: 1_234,
            ..NetworkMetrics::default()
        };
        out.rx_history.push(1_000.0);

        collector.apply_selection(&mut out, Some("enp42s0"));

        assert_eq!(out.rx_history.len(), 1, "no switch, no reset");
        assert_eq!(out.peak_rx_bps, 9_000.0);
        assert_eq!(out.session_rx_bytes, 1_234);
    }

    #[test]
    fn a_pin_that_is_not_present_stops_reporting_another_links_rates() {
        let mut collector = NetworkCollector::new();
        let mut out = NetworkMetrics {
            interfaces: vec![interface("enp42s0", true, true)],
            selected: Some("enp42s0".to_string()),
            rx_bps: 1_000.0,
            tx_bps: 500.0,
            ..NetworkMetrics::default()
        };

        collector.apply_selection(&mut out, Some("nosuchif0"));

        assert_eq!(
            out.selected, None,
            "an unknown pin is unavailable, not a guess"
        );
        assert_eq!(out.rx_bps, 0.0);
        assert_eq!(out.tx_bps, 0.0);
    }

    #[test]
    fn address_helpers_tolerate_unaligned_and_mixed_sockaddrs() {
        let v4 = libc::sockaddr_in {
            sin_family: libc::AF_INET as libc::sa_family_t,
            sin_port: 0,
            sin_addr: libc::in_addr {
                s_addr: u32::from_ne_bytes([192, 168, 1, 10]),
            },
            sin_zero: [0; 8],
        };
        let v6 = libc::sockaddr_in6 {
            sin6_family: libc::AF_INET6 as libc::sa_family_t,
            sin6_port: 0,
            sin6_flowinfo: 0,
            sin6_addr: libc::in6_addr {
                s6_addr: [0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
            },
            sin6_scope_id: 0,
        };

        // Offset 1 leaves every field misaligned, which `ifa_addr` is allowed to
        // be: the reads must go through `read_unaligned`.
        let mut buffer = [0u8; 64];
        let v4_ptr = unsafe { buffer.as_mut_ptr().add(1).cast::<libc::sockaddr_in>() };
        unsafe { std::ptr::write_unaligned(v4_ptr, v4) };
        let v4_addr = v4_ptr.cast::<libc::sockaddr>();
        assert_eq!(
            unsafe { address_text(v4_addr) }.as_deref(),
            Some("192.168.1.10")
        );
        assert!(
            !unsafe { is_ipv6_link_local(v4_addr) },
            "an AF_INET entry has no IPv6 address to interpret"
        );

        let mut buffer = [0u8; 64];
        let v6_ptr = unsafe { buffer.as_mut_ptr().add(1).cast::<libc::sockaddr_in6>() };
        unsafe { std::ptr::write_unaligned(v6_ptr, v6) };
        let v6_addr = v6_ptr.cast::<libc::sockaddr>();
        assert_eq!(unsafe { address_text(v6_addr) }.as_deref(), Some("fe80::1"));
        assert!(unsafe { is_ipv6_link_local(v6_addr) });
    }

    /// Live smoke test: this host's cable is `enp42s0`, and every container
    /// bridge must stay out of the interface list.
    #[test]
    fn live_collection_selects_host_interface() {
        let mut collector = NetworkCollector::new();
        let mut out = NetworkMetrics::default();
        collector.collect(&mut out, None);

        if out.interfaces.is_empty() {
            // A container or a host with only loopback has nothing to show, and
            // that must be reported rather than asserted away.
            println!(
                "live network: no visible interface, selected {:?}",
                out.selected
            );
            assert_eq!(out.selected, None);
            return;
        }

        let names: Vec<&str> = out
            .interfaces
            .iter()
            .map(|interface| interface.name.as_str())
            .collect();
        assert!(
            names.iter().all(|name| !is_noise(name)),
            "virtual interfaces leaked into {names:?}"
        );

        let selected = out.selected.clone().expect("an interface must be selected");
        assert!(names.contains(&selected.as_str()));
        assert!(out.rx_bps >= 0.0 && out.tx_bps >= 0.0);
        assert!(out.peak_rx_bps >= out.rx_bps);

        let physical: Vec<&str> = out
            .interfaces
            .iter()
            .filter(|interface| interface.is_physical)
            .map(|interface| interface.name.as_str())
            .collect();

        println!(
            "live network: selected {selected} | physical {physical:?} | visible {names:?} | rx {:.0} B/s tx {:.0} B/s",
            out.rx_bps, out.tx_bps
        );

        if Path::new("/sys/class/net/enp42s0").exists() {
            assert_eq!(selected, "enp42s0", "the default route is the cable");
            let cable = out
                .interfaces
                .iter()
                .find(|interface| interface.name == "enp42s0")
                .expect("enp42s0 must be listed");
            assert!(cable.is_physical);
            assert!(cable.is_up);
            assert_eq!(cable.speed_mbps, Some(1000));
            assert!(cable.mac.as_deref().is_some_and(|mac| mac.contains(':')));
            assert!(cable.ipv4.is_some(), "cable has a global IPv4");
        }
    }

    #[test]
    fn addresses_never_leak_the_getifaddrs_list() {
        // `local_addresses` owns the list through `IfAddrs`; two calls back to
        // back would abort on a double free if the guard were wrong.
        let first = local_addresses();
        let second = local_addresses();
        assert_eq!(first.len(), second.len());
    }
}
