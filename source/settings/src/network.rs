//! Network & Internet backend (Network/Ethernet), ported from the Mica settings
//! shell: `NetworkPage.qml`, `shell/src/network.cpp`, `systemstatus.cpp`
//! (NetworkManager state) and `settings/src/ethernet.cpp` (ethtool).
//!
//! Read behavior (executed on demand, all read-only):
//!   - `nmcli -t --escape yes -f DEVICE,TYPE,STATE,CONNECTION device`
//!   - `nmcli -t -f GENERAL.HWADDR,IP4.ADDRESS,IP4.GATEWAY,IP4.DNS,IP6.ADDRESS device show <dev>`
//!   - `nmcli -t --escape yes -f NAME,TYPE connection`
//!   - `nmcli -t --escape yes -f IN-USE,SSID,SIGNAL,SECURITY device wifi list --rescan no`
//!   - `nmcli -t -f WIFI radio` (fallback for the Wi-Fi switch state)
//!   - `ip -j address show [dev <dev>]` (JSON: MTU, MAC, addresses as fallback)
//!   - `busctl get-property org.freedesktop.NetworkManager /org/freedesktop/NetworkManager
//!     org.freedesktop.NetworkManager State|WirelessEnabled|WirelessHardwareEnabled|PrimaryConnection`
//!     plus `... org.freedesktop.NetworkManager.Connection.Active Id|Type` on the active connection
//!   - `ethtool <dev>`, `ethtool -i|-k|-g|-c|--show-eee <dev>` (Ethernet details)
//!
//! Write methods exist as code only and were never executed during development:
//!   - `set_wireless_enabled`  -> `busctl set-property ... WirelessEnabled b true|false`
//!     (D-Bus/polkit, no sudo; same call as the C++ `SystemStatus::setWifiEnabled`)
//!   - `scan_wifi`             -> `nmcli ... device wifi list --rescan yes`
//!   - `connect_wifi`          -> `nmcli connection up id <ssid>` (saved profile) or
//!                                `nmcli --ask device wifi connect <ssid>` with the password
//!                                piped to stdin (never in the process arguments)
//!   - `disconnect_device`     -> `nmcli device disconnect <dev>`
//!   - `disconnect_wifi`       -> `nmcli connection down id <ssid>`
//!   - `forget_connection`     -> `nmcli connection delete id <name>`
//!   - Ethernet writes         -> `sudo -n <trusted-root-owned-path> ethtool -K/-G/-C/-s/--set-eee ...`
//!                                and `sudo -n <trusted> ip link set dev <dev> mtu <n>`
//!
//! Safety notes:
//!   - No shell is involved anywhere; every argument is passed directly to the
//!     process, so no argument injection is possible. Interface and feature
//!     names are additionally validated (`valid_interface_name`, `valid_feature_name`).
//!   - Privileged Ethernet writes resolve the target executable to a root-owned
//!     file in a root-owned, not group/other-writable directory chain
//!     (port of `privileged.h`) and run it via `sudo -n`. There is deliberately
//!     no pkexec fallback (the C++ original had one): if passwordless sudo is
//!     not configured, the write fails with an error instead of prompting.
//!   - The Wi-Fi password is piped to nmcli's stdin (`--ask`) so it does not
//!     appear in `ps`/`/proc/<pid>/cmdline`. Limitation: this relies on nmcli
//!     reading the secret from stdin when it is not a TTY (believed to work,
//!     but unverified on this machine — no Wi-Fi hardware, writes never
//!     executed). The old argv variant (`... password <pw>`) is intentionally
//!     NOT implemented. The password also transits a pipe (readable by root and
//!     same-UID processes while in flight) and NetworkManager stores the PSK in
//!     the system connection profile under /etc/NetworkManager (root-only) —
//!     both inherent to NetworkManager, same as the old app.
//!   - nmcli's stderr is localized and leaks internal key names; it is never
//!     shown raw. Connect failures are classified (`classify_connect_error`),
//!     other write failures return generic messages and log details via `log`.
//!
//! Hardening versus the C++ original: `nmcli device show` (key-value mode)
//! does not escape `:` inside values on nmcli 1.58 (MAC `74:56:...`, IPv6
//! `fe80::...` appear raw), which made the original `splitTerse` truncate MAC
//! and IPv6 addresses to their first segment. `parse_device_details` therefore
//! splits each line at the FIRST colon only and unescapes the value, which is
//! correct for both escaped and unescaped output. Tabular commands are invoked
//! with an explicit `--escape yes` and parsed with the ported `split_terse`.

#![allow(dead_code)] // Complete backend API; the UI integrates it in page waves.

use std::{
    env,
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

const NM_SERVICE: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_INTERFACE: &str = "org.freedesktop.NetworkManager";
const NM_ACTIVE_INTERFACE: &str = "org.freedesktop.NetworkManager.Connection.Active";

const TIMEOUT_FAST: Duration = Duration::from_secs(3);
const TIMEOUT_CMD: Duration = Duration::from_secs(5);
const TIMEOUT_ACTION: Duration = Duration::from_secs(30);
const TIMEOUT_SCAN: Duration = Duration::from_secs(30);
const TIMEOUT_CONNECT: Duration = Duration::from_secs(90);

// ---------------------------------------------------------------------------
// Command execution (std only, timeouts, no panics)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct CommandOutput {
    success: bool,
    code: i32,
    stdout: String,
    stderr: String,
}

fn read_pipe<R: Read>(pipe: Option<R>) -> Vec<u8> {
    let mut buffer = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut buffer);
    }
    buffer
}

fn run_inner(
    program: &str,
    args: &[&str],
    stdin_data: Option<&str>,
    timeout: Duration,
) -> Result<CommandOutput, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if stdin_data.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = command
        .spawn()
        .map_err(|error| format!("{program} konnte nicht gestartet werden: {error}"))?;

    if let Some(data) = stdin_data {
        if let Some(mut stdin) = child.stdin.take() {
            // Best effort: when the child never reads (e.g. an open network
            // needs no secret), the write fails and is ignored. The data never
            // lands in the process arguments.
            let _ = stdin.write_all(data.as_bytes());
        }
        // stdin is dropped here, giving the child EOF.
    }

    // Drain both pipes on separate threads so a chatty child can never
    // deadlock against a full pipe buffer while we poll for the exit status.
    let stdout_thread = thread::spawn({
        let pipe = child.stdout.take();
        move || read_pipe(pipe)
    });
    let stderr_thread = thread::spawn({
        let pipe = child.stderr.take();
        move || read_pipe(pipe)
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    return Err(format!(
                        "{program} hat das Zeitlimit von {} s überschritten",
                        timeout.as_secs()
                    ));
                }
                thread::sleep(Duration::from_millis(15));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(format!("{program} konnte nicht überwacht werden: {error}"));
            }
        }
    };

    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    Ok(CommandOutput {
        success: status.success(),
        code: status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

fn run(program: &str, args: &[&str], timeout: Duration) -> Result<CommandOutput, String> {
    run_inner(program, args, None, timeout)
}

fn run_with_stdin(
    program: &str,
    args: &[&str],
    stdin_data: &str,
    timeout: Duration,
) -> Result<CommandOutput, String> {
    run_inner(program, args, Some(stdin_data), timeout)
}

/// Self-contained error text: the command line plus stderr (or the exit
/// status when stderr is empty).
fn command_error(program: &str, args: &[&str], output: &CommandOutput) -> String {
    let detail = output.stderr.trim();
    if detail.is_empty() {
        format!("{program} {}: Exitstatus {}", args.join(" "), output.code)
    } else {
        format!("{program} {}: {detail}", args.join(" "))
    }
}

/// Strict capture: non-zero exit is an error (nmcli, ip, busctl).
fn capture(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let output = run(program, args, timeout)?;
    if !output.success {
        return Err(command_error(program, args, &output));
    }
    Ok(output.stdout)
}

/// ethtool capture: useful stdout even with a non-zero exit code, and a
/// silent empty result when the driver answers "not supported" — a normal
/// "this driver does not support that" answer, not an error (the C++
/// original stayed silent in both cases).
fn capture_ethtool(args: &[&str]) -> Result<String, String> {
    let output = run("ethtool", args, TIMEOUT_CMD)?;
    if output.success || !output.stdout.trim().is_empty() {
        return Ok(output.stdout);
    }
    let combined = format!("{}{}", output.stdout, output.stderr);
    if combined.contains("not supported") {
        return Ok(String::new());
    }
    Err(command_error("ethtool", args, &output))
}

fn executable_file(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path)
        .map(|meta| meta.is_file() && meta.mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Port of `QStandardPaths::findExecutable`: search PATH for an executable file.
fn find_executable(name: &str) -> Option<String> {
    if name.contains('/') {
        return executable_file(Path::new(name)).then(|| name.to_owned());
    }
    let path = env::var_os("PATH")?;
    for directory in env::split_paths(&path) {
        let candidate = directory.join(name);
        if executable_file(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Trusted executables and privileged runs (port of settings/src/privileged.h,
// sudo -n only — the pkexec fallback of the original is deliberately omitted)
// ---------------------------------------------------------------------------

/// Pure decision: a trusted executable is a root-owned regular file with any
/// execute bit set.
fn trusted_file_meta(is_file: bool, uid: u32, mode: u32) -> bool {
    is_file && uid == 0 && mode & 0o111 != 0
}

/// Pure decision: every parent directory must be root-owned and not writable
/// by group or others (WriteGroup | WriteOther = 0o022).
fn trusted_dir_meta(is_dir: bool, uid: u32, mode: u32) -> bool {
    is_dir && uid == 0 && mode & 0o022 == 0
}

fn trusted_executable(program: &str) -> Option<String> {
    use std::os::unix::fs::MetadataExt;

    fn trusted(candidate: &str) -> Option<String> {
        let path = Path::new(candidate);
        if !path.is_absolute() {
            return None;
        }
        let canonical = path.canonicalize().ok()?;
        let meta = fs::metadata(&canonical).ok()?;
        if !trusted_file_meta(meta.is_file(), meta.uid(), meta.mode()) {
            return None;
        }
        let mut directory = canonical.parent()?;
        loop {
            let meta = fs::metadata(directory).ok()?;
            if !trusted_dir_meta(meta.is_dir(), meta.uid(), meta.mode()) {
                return None;
            }
            match directory.parent() {
                Some(parent) if parent != directory => directory = parent,
                _ => break,
            }
        }
        Some(canonical.to_string_lossy().into_owned())
    }

    if program.is_empty() || program.contains('\0') {
        return None;
    }
    if program.contains('/') {
        return trusted(program);
    }
    for directory in ["/usr/bin", "/usr/sbin", "/bin", "/sbin"] {
        if let Some(found) = trusted(&format!("{directory}/{program}")) {
            return Some(found);
        }
    }
    None
}

/// Probe whether passwordless sudo works (`sudo -n true`), like the original's
/// probe. Code only — never executed during development.
pub fn sudo_passwordless_available() -> bool {
    let Some(sudo) = trusted_executable("sudo") else {
        return false;
    };
    let Some(true_program) = trusted_executable("true") else {
        return false;
    };
    run(&sudo, &["-n", &true_program], TIMEOUT_CMD)
        .map(|output| output.success)
        .unwrap_or(false)
}

fn run_privileged(args: &[String], timeout: Duration) -> Result<CommandOutput, String> {
    let Some(program) = args.first() else {
        return Err("Kein privilegiertes Programm angegeben".into());
    };
    let Some(trusted) = trusted_executable(program) else {
        return Err(format!("Kein vertrauenswürdiges Programm für {program} gefunden"));
    };
    let Some(sudo) = trusted_executable("sudo") else {
        return Err("sudo wurde nicht als vertrauenswürdiges Programm gefunden".into());
    };
    let mut full: Vec<String> = vec!["-n".into(), trusted];
    full.extend(args[1..].iter().cloned());
    let refs: Vec<&str> = full.iter().map(String::as_str).collect();
    run(&sudo, &refs, timeout)
}

fn run_privileged_checked(args: Vec<String>, failure: &str) -> Result<(), String> {
    let output = run_privileged(&args, TIMEOUT_CMD)?;
    if output.success {
        Ok(())
    } else {
        log::warn!(
            "Privilegierter Aufruf fehlgeschlagen: {} – {}",
            args.join(" "),
            output.stderr.trim()
        );
        Err(failure.to_owned())
    }
}

// ---------------------------------------------------------------------------
// nmcli terse parsing
// ---------------------------------------------------------------------------

/// Port of the C++ `splitTerse`: `:` separates fields, `\` escapes the next
/// character (`\:` and `\\` inside values). Used for tabular nmcli output,
/// which is invoked with an explicit `--escape yes`.
pub fn split_terse(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(next) => field.push(next),
                None => field.push('\\'),
            }
        } else if c == ':' {
            fields.push(std::mem::take(&mut field));
        } else {
            field.push(c);
        }
    }
    fields.push(field);
    fields
}

/// Remove terse escaping from a single value (`\:` -> `:`, `\\` -> `\`).
/// Values without escapes pass through unchanged.
pub fn unescape_terse(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(next) => out.push(next),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Port of the C++ `validTerse`: every non-empty line must have at least
/// `min_fields` terse fields. Empty output is valid (vacuous truth), matching
/// the original.
pub fn valid_terse(output: &str, min_fields: usize) -> bool {
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .all(|line| split_terse(line).len() >= min_fields)
}

// ---------------------------------------------------------------------------
// Devices
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceKind {
    #[default]
    Ethernet,
    Wifi,
}

impl DeviceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ethernet => "Ethernet",
            Self::Wifi => "WLAN",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct NetworkDevice {
    /// Interface name, e.g. "enp4s0".
    pub device: String,
    pub kind: DeviceKind,
    /// nmcli STATE, e.g. "connected", "connecting (configuring)", "unavailable".
    pub state: String,
    /// Name of the active connection profile, "" when not connected.
    pub connection: String,
    pub mac: String,
    pub ipv4: Vec<String>,
    pub gateway: String,
    pub dns: Vec<String>,
    pub ipv6: Vec<String>,
    /// From `ip -j address` (nmcli does not report the MTU); 0 when unknown.
    pub mtu: u32,
}

fn display_join(values: &[String]) -> String {
    if values.is_empty() {
        "—".into()
    } else {
        values.join(", ")
    }
}

fn display_or_dash(value: &str) -> String {
    if value.is_empty() {
        "—".into()
    } else {
        value.to_owned()
    }
}

impl NetworkDevice {
    pub fn is_connected(&self) -> bool {
        self.state.starts_with("connected") && !self.state.contains("disconnected")
    }

    /// Port of NetworkPage.qml `stateText` (German UI strings).
    pub fn state_text(&self) -> String {
        if self.is_connected() {
            return "Verbunden".into();
        }
        if self.state == "unavailable" {
            return if self.kind == DeviceKind::Ethernet {
                "Kabel abgezogen".into()
            } else {
                "Nicht verfügbar".into()
            };
        }
        if self.state.contains("connecting") {
            return "Verbindung wird hergestellt …".into();
        }
        "Getrennt".into()
    }

    /// Card title port: "Ethernet"/"WLAN", with the interface name appended
    /// when several devices of the same kind exist.
    pub fn title(&self, same_kind_count: usize) -> String {
        if same_kind_count > 1 {
            format!("{} ({})", self.kind.label(), self.device)
        } else {
            self.kind.label().to_owned()
        }
    }

    pub fn ipv4_display(&self) -> String {
        display_join(&self.ipv4)
    }

    pub fn gateway_display(&self) -> String {
        display_or_dash(&self.gateway)
    }

    pub fn dns_display(&self) -> String {
        display_join(&self.dns)
    }

    pub fn ipv6_display(&self) -> String {
        display_join(&self.ipv6)
    }

    pub fn mac_display(&self) -> String {
        display_or_dash(&self.mac)
    }

    fn apply_details(&mut self, details: DeviceDetails) {
        self.mac = details.mac;
        self.ipv4 = details.ipv4;
        self.gateway = details.gateway;
        self.dns = details.dns;
        self.ipv6 = details.ipv6;
    }

    /// Fill gaps from `ip -j address` (nmcli details win); the MTU always
    /// comes from the kernel via ip JSON.
    fn merge_ip(&mut self, ip: &IpInterface) {
        if self.mac.is_empty() {
            self.mac = ip.mac.clone();
        }
        if self.ipv4.is_empty() {
            self.ipv4 = ip.ipv4.clone();
        }
        if self.ipv6.is_empty() {
            self.ipv6 = ip.ipv6.clone();
        }
        self.mtu = ip.mtu;
    }
}

/// Second filter layer on interface names: virtual interfaces that nmcli may
/// report as "ethernet" (container veths) or that must never be offered for
/// Ethernet settings. The type filter in `parse_devices` already removes
/// bridges/loopback by nmcli TYPE; this catches the rest by name.
pub fn is_virtual_interface_name(name: &str) -> bool {
    if name.is_empty() {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    if lower == "lo" {
        return true;
    }
    const VIRTUAL_PREFIXES: &[&str] = &[
        "docker", "br", "veth", "virbr", "vnet", "tun", "tap", "kube", "cni", "flannel",
        "cali", "weave", "zt", "tailscale", "wg", "ppp", "ip6tnl", "ip6gre", "gre", "gretap",
        "sit", "erspan", "ip6erspan", "bond", "team", "dummy", "ifb", "nlmon", "vcan", "vxcan",
        "macvlan", "macvtap", "ipvlan", "hsr",
    ];
    VIRTUAL_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn sysfs_net_available() -> bool {
    Path::new("/sys/class/net").is_dir()
}

/// Runtime third filter layer: real NICs have a `/sys/class/net/<dev>/device`
/// (PCI/USB) or `/sys/class/net/<dev>/phy80211` (Wi-Fi) symlink; virtual
/// interfaces (lo, docker0, bridges, veths) have neither.
fn has_physical_device(name: &str) -> bool {
    let base = Path::new("/sys/class/net").join(name);
    base.join("device").exists() || base.join("phy80211").exists()
}

/// Parse `nmcli -t --escape yes -f DEVICE,TYPE,STATE,CONNECTION device`.
/// Only ethernet/wifi devices survive (bridges, loopback, tunnels, ... are
/// dropped by type), virtual interface names are dropped, and the list is
/// stably sorted with Ethernet first (like the C++ original).
pub fn parse_devices(output: &str) -> Vec<NetworkDevice> {
    let mut devices = Vec::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let fields = split_terse(line);
        if fields.len() < 4 {
            continue;
        }
        let kind = match fields[1].as_str() {
            "ethernet" => DeviceKind::Ethernet,
            "wifi" => DeviceKind::Wifi,
            _ => continue,
        };
        if is_virtual_interface_name(&fields[0]) {
            continue;
        }
        devices.push(NetworkDevice {
            device: fields[0].clone(),
            kind,
            state: fields[2].clone(),
            connection: fields[3].clone(),
            ..Default::default()
        });
    }
    devices.sort_by_key(|device| if device.kind == DeviceKind::Ethernet { 0 } else { 1 });
    devices
}

#[derive(Clone, Debug, Default)]
pub struct DeviceDetails {
    pub mac: String,
    pub ipv4: Vec<String>,
    pub gateway: String,
    pub dns: Vec<String>,
    pub ipv6: Vec<String>,
}

/// Parse `nmcli -t -f GENERAL.HWADDR,IP4.ADDRESS,IP4.GATEWAY,IP4.DNS,IP6.ADDRESS
/// device show <dev>`.
///
/// Hardened versus the C++ original: key-value mode does NOT escape colons in
/// values on current nmcli (MACs and IPv6 addresses contain raw colons), so
/// each line is split at the FIRST colon only (keys never contain one) and the
/// value is then unescaped — correct for escaped and unescaped output alike.
/// `IP4.ADDRESS[1]` style index suffixes are stripped from the key.
pub fn parse_device_details(output: &str) -> DeviceDetails {
    let mut details = DeviceDetails::default();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let Some((raw_key, raw_value)) = line.split_once(':') else {
            continue;
        };
        let key = raw_key.split('[').next().unwrap_or(raw_key).trim();
        let value = unescape_terse(raw_value.trim());
        match key {
            "GENERAL.HWADDR" => details.mac = value,
            "IP4.ADDRESS" => {
                let address = value.split('/').next().unwrap_or("").to_owned();
                if !address.is_empty() && !details.ipv4.contains(&address) {
                    details.ipv4.push(address);
                }
            }
            "IP4.GATEWAY" => details.gateway = value,
            "IP4.DNS" => {
                if !value.is_empty() {
                    details.dns.push(value);
                }
            }
            "IP6.ADDRESS" => {
                let address = value.split('/').next().unwrap_or("").to_owned();
                if !address.is_empty() {
                    details.ipv6.push(address);
                }
            }
            _ => {}
        }
    }
    details
}

// ---------------------------------------------------------------------------
// ip JSON
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct IpInterface {
    pub name: String,
    pub mac: String,
    pub mtu: u32,
    pub operstate: String,
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
}

/// Parse `ip -j address show [dev <dev>]` JSON. IPv4 addresses are collected
/// with scope "global" only; IPv6 with any scope except "host" (link-local
/// fe80:: is shown, like nmcli's IP6.ADDRESS).
pub fn parse_ip_address_json(json: &str) -> Result<Vec<IpInterface>, String> {
    let value: Value = serde_json::from_str(json)
        .map_err(|error| format!("ip -j address: ungültiges JSON: {error}"))?;
    let entries = value
        .as_array()
        .ok_or_else(|| "ip -j address: kein JSON-Array".to_string())?;
    let mut interfaces = Vec::new();
    for entry in entries {
        let name = entry
            .get("ifname")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if name.is_empty() {
            continue;
        }
        let mut interface = IpInterface {
            name,
            mac: entry
                .get("address")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            mtu: entry
                .get("mtu")
                .and_then(Value::as_u64)
                .and_then(|mtu| u32::try_from(mtu).ok())
                .unwrap_or(0),
            operstate: entry
                .get("operstate")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            ..Default::default()
        };
        if let Some(addresses) = entry.get("addr_info").and_then(Value::as_array) {
            for address in addresses {
                let family = address.get("family").and_then(Value::as_str).unwrap_or_default();
                let local = address.get("local").and_then(Value::as_str).unwrap_or_default();
                let scope = address.get("scope").and_then(Value::as_str).unwrap_or_default();
                if local.is_empty() {
                    continue;
                }
                match family {
                    "inet" if scope == "global" => interface.ipv4.push(local.to_owned()),
                    "inet6" if scope != "host" => interface.ipv6.push(local.to_owned()),
                    _ => {}
                }
            }
        }
        interfaces.push(interface);
    }
    Ok(interfaces)
}

// ---------------------------------------------------------------------------
// Wi-Fi networks
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct WifiNetwork {
    pub ssid: String,
    /// 0–100.
    pub signal: u32,
    pub secure: bool,
    pub active: bool,
    /// A saved connection profile with this name exists.
    pub known: bool,
}

/// Port of the QML signal icon thresholds.
pub fn signal_icon(signal: u32) -> &'static str {
    if signal > 75 {
        "network-wireless-signal-excellent"
    } else if signal > 50 {
        "network-wireless-signal-good"
    } else if signal > 25 {
        "network-wireless-signal-ok"
    } else {
        "network-wireless-signal-weak"
    }
}

impl WifiNetwork {
    pub fn signal_icon(&self) -> &'static str {
        signal_icon(self.signal)
    }

    /// Port of the QML subtitle: "Connected, secured" / "secured" / "open".
    pub fn status_text(&self) -> String {
        let security = if self.secure { "gesichert" } else { "offen" };
        if self.active {
            format!("Verbunden, {security}")
        } else {
            security.to_owned()
        }
    }
}

/// Parse `nmcli -t --escape yes -f NAME,TYPE connection`: names of saved
/// profiles whose type contains "wireless" (802-11-wireless), like the C++
/// original's `m_known`.
pub fn parse_known_connections(output: &str) -> Vec<String> {
    let mut known = Vec::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let fields = split_terse(line);
        if fields.len() >= 2 && fields[1].contains("wireless") {
            known.push(fields[0].clone());
        }
    }
    known
}

/// Parse `nmcli -t --escape yes -f IN-USE,SSID,SIGNAL,SECURITY device wifi
/// list --rescan no|yes`. Port of the C++ `readWifi`: hidden networks (empty
/// SSID) are skipped, the same SSID from several access points collapses into
/// one entry (first/strongest wins, marked active if any AP is active), and
/// the list is stably sorted active-first, then strongest signal first.
pub fn parse_wifi_scan(output: &str, known: &[String]) -> Vec<WifiNetwork> {
    let mut networks: Vec<WifiNetwork> = Vec::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let fields = split_terse(line);
        if fields.len() < 4 || fields[1].is_empty() {
            continue; // hidden networks
        }
        let active = fields[0] == "*";
        let ssid = fields[1].clone();
        if let Some(existing) = networks.iter_mut().find(|network| network.ssid == ssid) {
            if active {
                existing.active = true;
            }
            continue;
        }
        networks.push(WifiNetwork {
            ssid: ssid.clone(),
            signal: fields[2].parse::<u32>().unwrap_or(0),
            secure: !fields[3].is_empty() && fields[3] != "--",
            active,
            known: known.iter().any(|name| name == &ssid),
        });
    }
    networks.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.signal.cmp(&a.signal))
    });
    networks
}

// ---------------------------------------------------------------------------
// NetworkManager over busctl (D-Bus)
// ---------------------------------------------------------------------------

/// Parse `busctl get-property` boolean output: `b true` / `b false`.
pub fn parse_busctl_bool(output: &str) -> Result<bool, String> {
    let mut parts = output.split_whitespace();
    let ty = parts.next().ok_or_else(|| "leere busctl-Antwort".to_string())?;
    let value = parts
        .next()
        .ok_or_else(|| format!("busctl-Antwort ohne Wert: {output}"))?;
    if ty != "b" {
        return Err(format!("unerwarteter busctl-Typ {ty} (erwartet b)"));
    }
    match value {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(format!("ungültiger busctl-Bool: {value}")),
    }
}

/// Parse `busctl get-property` uint output: `u 70`.
pub fn parse_busctl_uint(output: &str) -> Result<u32, String> {
    let mut parts = output.split_whitespace();
    let ty = parts.next().ok_or_else(|| "leere busctl-Antwort".to_string())?;
    let value = parts
        .next()
        .ok_or_else(|| format!("busctl-Antwort ohne Wert: {output}"))?;
    if ty != "u" {
        return Err(format!("unerwarteter busctl-Typ {ty} (erwartet u)"));
    }
    value
        .parse::<u32>()
        .map_err(|error| format!("ungültiger busctl-UInt {value}: {error}"))
}

/// Parse `busctl get-property` string output: `s "Name"`.
pub fn parse_busctl_string(output: &str) -> Result<String, String> {
    let trimmed = output.trim();
    let (ty, rest) = trimmed
        .split_once(' ')
        .ok_or_else(|| format!("ungültige busctl-Antwort: {output}"))?;
    if ty != "s" {
        return Err(format!("unerwarteter busctl-Typ {ty} (erwartet s)"));
    }
    Ok(rest.trim().trim_matches('"').to_owned())
}

/// Parse `busctl get-property` object path output: `o "/org/..."`.
pub fn parse_busctl_object_path(output: &str) -> Result<String, String> {
    let trimmed = output.trim();
    let (ty, rest) = trimmed
        .split_once(' ')
        .ok_or_else(|| format!("ungültige busctl-Antwort: {output}"))?;
    if ty != "o" {
        return Err(format!("unerwarteter busctl-Typ {ty} (erwartet o)"));
    }
    Ok(rest.trim().trim_matches('"').to_owned())
}

fn nm_property(property: &str) -> Result<String, String> {
    capture(
        "busctl",
        &["get-property", NM_SERVICE, NM_PATH, NM_INTERFACE, property],
        TIMEOUT_CMD,
    )
}

fn nm_active_property(path: &str, property: &str) -> Result<String, String> {
    capture(
        "busctl",
        &["get-property", NM_SERVICE, path, NM_ACTIVE_INTERFACE, property],
        TIMEOUT_CMD,
    )
}

fn wifi_enabled_read(errors: &mut Vec<String>) -> bool {
    match nm_property("WirelessEnabled").and_then(|output| parse_busctl_bool(&output)) {
        Ok(enabled) => enabled,
        Err(error) => {
            // Fallback: the same property via nmcli radio.
            match capture("nmcli", &["-t", "-f", "WIFI", "radio"], TIMEOUT_FAST) {
                Ok(output) => output.trim() == "enabled",
                Err(fallback) => {
                    errors.push(format!("WLAN-Status: {error}; nmcli radio: {fallback}"));
                    false
                }
            }
        }
    }
}

fn known_wifi_connections() -> Result<Vec<String>, String> {
    let output = capture(
        "nmcli",
        &["-t", "--escape", "yes", "-f", "NAME,TYPE", "connection"],
        TIMEOUT_FAST,
    )?;
    if !valid_terse(&output, 2) {
        return Err("nmcli connection: unerwartetes Ausgabeformat".into());
    }
    Ok(parse_known_connections(&output))
}

fn wifi_networks(rescan: bool, known: &[String]) -> Result<Vec<WifiNetwork>, String> {
    let output = capture(
        "nmcli",
        &[
            "-t",
            "--escape",
            "yes",
            "-f",
            "IN-USE,SSID,SIGNAL,SECURITY",
            "device",
            "wifi",
            "list",
            "--rescan",
            if rescan { "yes" } else { "no" },
        ],
        if rescan { TIMEOUT_SCAN } else { TIMEOUT_FAST },
    )?;
    if !valid_terse(&output, 4) {
        return Err("nmcli device wifi list: unerwartetes Ausgabeformat".into());
    }
    Ok(parse_wifi_scan(&output, known))
}

// ---------------------------------------------------------------------------
// Connect error classification (port of Network::connectWifi's error handling)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct ConnectError {
    pub message: String,
    /// The UI should ask for the Wi-Fi password again.
    pub password_required: bool,
}

/// Classify nmcli's stderr without ever showing it raw (it is localized and
/// leaks internal key names). Port of the C++ original's checks, German text.
pub fn classify_connect_error(stderr: &str, saved: bool) -> ConnectError {
    let details = stderr.to_lowercase();
    let credentials = ["psk", "password", "passwd-file", "secret", "segreti", "autentic", "authentic"]
        .iter()
        .any(|needle| details.contains(needle));
    if credentials {
        return ConnectError {
            message: "Passwort erforderlich oder falsch. Bitte gib das WLAN-Passwort erneut ein."
                .into(),
            password_required: true,
        };
    }
    let timed_out = ["timed out", "timeout", "tempo scaduto"]
        .iter()
        .any(|needle| details.contains(needle));
    if timed_out {
        return ConnectError {
            message: "Zeitüberschreitung bei der Verbindung. Bitte versuche es erneut.".into(),
            password_required: false,
        };
    }
    if saved {
        // Saved profiles without usable secrets need a manual retry even if
        // NetworkManager returns an opaque error.
        return ConnectError {
            message: "Wiederverbindung nicht möglich. Gib das WLAN-Passwort erneut ein oder versuche es noch einmal."
                .into(),
            password_required: true,
        };
    }
    ConnectError {
        message: "Verbindung zu diesem Netzwerk nicht möglich. Bitte versuche es erneut.".into(),
        password_required: false,
    }
}

// ---------------------------------------------------------------------------
// NetworkState — the full read model for the Network page
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct NetworkState {
    /// nmcli was found on PATH.
    pub available: bool,
    /// NetworkManager D-Bus State property (70 = connected globally).
    pub nm_state: u32,
    /// nm_state >= 60 (NM_STATE_CONNECTED_SITE and above).
    pub network_connected: bool,
    /// Id of the primary active connection, "" when none.
    pub network_name: String,
    /// Primary connection type is 802-11-wireless.
    pub network_wireless: bool,
    /// A wifi device exists (DeviceType 2 in the C++ original).
    pub wifi_available: bool,
    pub wifi_enabled: bool,
    /// Diagnostic from the WirelessHardwareEnabled D-Bus property.
    pub wireless_hardware_enabled: bool,
    pub devices: Vec<NetworkDevice>,
    pub wifi_networks: Vec<WifiNetwork>,
    /// Names of saved wireless connection profiles.
    pub known_wifi: Vec<String>,
    pub errors: Vec<String>,
}

impl NetworkState {
    /// Full refresh: devices with details, ip JSON merge, NetworkManager state,
    /// saved profiles and the cached Wi-Fi list. All commands are read-only.
    pub fn load() -> Self {
        let mut state = Self::default();
        if find_executable("nmcli").is_none() {
            state
                .errors
                .push("nmcli wurde nicht gefunden – Netzwerkverwaltung ist nicht verfügbar".into());
            return state;
        }
        state.available = true;

        match nm_property("State").and_then(|output| parse_busctl_uint(&output)) {
            Ok(value) => {
                state.nm_state = value;
                state.network_connected = value >= 60;
            }
            Err(error) => state.errors.push(format!("NetworkManager-Status: {error}")),
        }
        state.wifi_enabled = wifi_enabled_read(&mut state.errors);
        if let Ok(enabled) = nm_property("WirelessHardwareEnabled")
            .and_then(|output| parse_busctl_bool(&output))
        {
            state.wireless_hardware_enabled = enabled;
        }
        if let Ok(path) =
            nm_property("PrimaryConnection").and_then(|output| parse_busctl_object_path(&output))
        {
            if path != "/" && !path.is_empty() {
                match nm_active_property(&path, "Id")
                    .and_then(|output| parse_busctl_string(&output))
                {
                    Ok(id) => state.network_name = id,
                    Err(error) => state.errors.push(format!("Verbindungsname: {error}")),
                }
                match nm_active_property(&path, "Type")
                    .and_then(|output| parse_busctl_string(&output))
                {
                    Ok(ty) => state.network_wireless = ty == "802-11-wireless",
                    Err(error) => state.errors.push(format!("Verbindungstyp: {error}")),
                }
            }
        }

        match capture(
            "nmcli",
            &["-t", "--escape", "yes", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"],
            TIMEOUT_FAST,
        ) {
            Ok(output) => {
                if valid_terse(&output, 4) {
                    let mut devices = parse_devices(&output);
                    if sysfs_net_available() {
                        devices.retain(|device| has_physical_device(&device.device));
                    }
                    for device in &mut devices {
                        match capture(
                            "nmcli",
                            &[
                                "-t",
                                "-f",
                                "GENERAL.HWADDR,IP4.ADDRESS,IP4.GATEWAY,IP4.DNS,IP6.ADDRESS",
                                "device",
                                "show",
                                device.device.as_str(),
                            ],
                            TIMEOUT_FAST,
                        ) {
                            Ok(details) => device.apply_details(parse_device_details(&details)),
                            Err(error) => state.errors.push(error),
                        }
                    }
                    match capture("ip", &["-j", "address", "show"], TIMEOUT_CMD)
                        .and_then(|output| parse_ip_address_json(&output))
                    {
                        Ok(interfaces) => {
                            for device in &mut devices {
                                if let Some(ip) =
                                    interfaces.iter().find(|ip| ip.name == device.device)
                                {
                                    device.merge_ip(ip);
                                }
                            }
                        }
                        Err(error) => state.errors.push(error),
                    }
                    state.devices = devices;
                } else {
                    state
                        .errors
                        .push("nmcli device: unerwartetes Ausgabeformat".into());
                }
            }
            Err(error) => state.errors.push(error),
        }
        state.wifi_available = state.devices.iter().any(|device| device.kind == DeviceKind::Wifi);

        match known_wifi_connections() {
            Ok(known) => state.known_wifi = known,
            Err(error) => state.errors.push(error),
        }
        if state.wifi_available && state.wifi_enabled {
            match wifi_networks(false, &state.known_wifi) {
                Ok(networks) => state.wifi_networks = networks,
                Err(error) => state.errors.push(error),
            }
        }
        state
    }

    /// Wi-Fi only (saved profiles + cached scan list), for contexts that must
    /// not stall on device details — the shell quick-settings case in the
    /// original. Read-only.
    pub fn load_wifi() -> Self {
        let mut state = Self::default();
        if find_executable("nmcli").is_none() {
            state
                .errors
                .push("nmcli wurde nicht gefunden – Netzwerkverwaltung ist nicht verfügbar".into());
            return state;
        }
        state.available = true;
        state.wifi_enabled = wifi_enabled_read(&mut state.errors);
        match capture(
            "nmcli",
            &["-t", "--escape", "yes", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"],
            TIMEOUT_FAST,
        ) {
            Ok(output) if valid_terse(&output, 4) => {
                state.wifi_available = parse_devices(&output)
                    .iter()
                    .any(|device| device.kind == DeviceKind::Wifi);
            }
            Ok(_) => state
                .errors
                .push("nmcli device: unerwartetes Ausgabeformat".into()),
            Err(error) => state.errors.push(error),
        }
        match known_wifi_connections() {
            Ok(known) => state.known_wifi = known,
            Err(error) => state.errors.push(error),
        }
        if state.wifi_available && state.wifi_enabled {
            match wifi_networks(false, &state.known_wifi) {
                Ok(networks) => state.wifi_networks = networks,
                Err(error) => state.errors.push(error),
            }
        }
        state
    }

    pub fn wifi_device(&self) -> Option<&NetworkDevice> {
        self.devices.iter().find(|device| device.kind == DeviceKind::Wifi)
    }

    pub fn ethernet_devices(&self) -> impl Iterator<Item = &NetworkDevice> {
        self.devices
            .iter()
            .filter(|device| device.kind == DeviceKind::Ethernet)
    }

    /// Top status line port: the network name, "Verbunden" or "Nicht verbunden".
    pub fn status_text(&self) -> String {
        if !self.network_connected {
            return "Nicht verbunden".into();
        }
        if self.network_name.is_empty() {
            "Verbunden".into()
        } else {
            self.network_name.clone()
        }
    }

    pub fn status_detail(&self) -> String {
        if self.network_connected {
            "Mit dem Internet verbunden".into()
        } else {
            "Keine Verbindung".into()
        }
    }

    /// Wi-Fi card description port: "Aus", "Nicht verbunden" or
    /// "Verbunden mit <profile>".
    pub fn wifi_status_text(&self) -> String {
        if !self.wifi_enabled {
            return "Aus".into();
        }
        match self.wifi_device() {
            Some(device) if !device.connection.is_empty() => {
                format!("Verbunden mit {}", device.connection)
            }
            _ => "Nicht verbunden".into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Ethernet details (port of settings/src/ethernet.cpp read behavior)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct EthernetLinkInfo {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug)]
pub struct EthernetFeature {
    pub name: String,
    pub label: String,
    pub enabled: bool,
    /// Always false: driver-fixed features are filtered out like in the C++
    /// original ("the driver decides these; there is nothing to set").
    pub fixed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct EthernetDetails {
    pub device: String,
    /// Speed, duplex, auto-negotiation, link, driver, bus — non-empty only.
    pub link: Vec<EthernetLinkInfo>,
    /// Top-level (non-indented) ethtool -k features, fixed ones removed.
    pub features: Vec<EthernetFeature>,
    pub ring_supported: bool,
    pub ring_rx: u32,
    pub ring_tx: u32,
    pub ring_rx_max: u32,
    pub ring_tx_max: u32,
    pub coalesce_supported: bool,
    pub coalesce_rx: u32,
    pub coalesce_tx: u32,
    pub wol_supported: bool,
    pub wol: bool,
    pub eee_supported: bool,
    pub eee: bool,
    /// From `ip -j address show dev <dev>`; 0 when unknown.
    pub mtu: u32,
    pub errors: Vec<String>,
}

/// Port of the C++ `field`: first line whose trimmed form starts with
/// "<key>:", value is the trimmed rest. None when missing or empty.
pub fn ethtool_field(text: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}:");
    text.lines().map(str::trim).find_map(|line| {
        line.strip_prefix(prefix.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    })
}

/// Port of the C++ `onOff`: "on" prefix means enabled, "[fixed]" marks
/// driver-decided features.
fn on_off(value: &str) -> (bool, bool) {
    (value.starts_with("on"), value.contains("[fixed]"))
}

/// Port of the C++ `readableName`: known acronyms are uppercased, every other
/// word gets a capital first letter — "rx-checksumming" -> "RX Checksumming",
/// "tcp-segmentation-offload" -> "TCP Segmentation Offload". (The C++ comment
/// claims "Rx checksumming", but its code uppercases the whole acronym and
/// capitalizes each word; the code is ported here.)
pub fn readable_feature_name(key: &str) -> String {
    const UPPER: &[&str] = &[
        "rx", "tx", "tcp", "udp", "ip", "ipv4", "ipv6", "vlan", "fcoe", "sctp", "gso", "gro",
        "lro", "tso", "sg", "ecn", "crc", "eee", "rxvlan",
    ];
    key.split('-')
        .filter(|word| !word.is_empty())
        .map(|word| {
            if UPPER.contains(&word) {
                word.to_ascii_uppercase()
            } else {
                let mut chars = word.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Debug, Default)]
pub struct EthtoolSettings {
    pub speed: String,
    pub duplex: String,
    pub auto_negotiation: String,
    pub link_detected: String,
    pub driver: String,
    pub bus_info: String,
    pub supports_wake_on: String,
    pub wake_on: String,
}

/// Parse plain `ethtool <dev>` output. Note: current ethtool versions print
/// driver/bus-info only in `ethtool -i`; `EthernetDetails::load` falls back
/// to that (small addition over the C++ original, which read them from the
/// plain output where older ethtool versions still printed them).
pub fn parse_ethtool_settings(text: &str) -> EthtoolSettings {
    EthtoolSettings {
        speed: ethtool_field(text, "Speed").unwrap_or_default(),
        duplex: ethtool_field(text, "Duplex").unwrap_or_default(),
        auto_negotiation: ethtool_field(text, "Auto-negotiation").unwrap_or_default(),
        link_detected: ethtool_field(text, "Link detected").unwrap_or_default(),
        driver: ethtool_field(text, "driver").unwrap_or_default(),
        bus_info: ethtool_field(text, "bus-info").unwrap_or_default(),
        supports_wake_on: ethtool_field(text, "Supports Wake-on").unwrap_or_default(),
        wake_on: ethtool_field(text, "Wake-on").unwrap_or_default(),
    }
}

/// Parse `ethtool -k <dev>`: only top-level (non-tab-indented) features;
/// the "Features for ..." header and driver-fixed ("[fixed]") entries are
/// skipped, exactly like the C++ original.
pub fn parse_ethtool_features(text: &str) -> Vec<EthernetFeature> {
    let mut features = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('\t') || !line.contains(':') {
            continue;
        }
        let Some(colon) = line.find(':') else {
            continue;
        };
        let name = line[..colon].trim();
        let value = line[colon + 1..].trim();
        let (enabled, fixed) = on_off(value);
        if name.is_empty() || name.starts_with("Features") {
            continue;
        }
        if fixed {
            continue;
        }
        features.push(EthernetFeature {
            name: name.to_owned(),
            label: readable_feature_name(name),
            enabled,
            fixed,
        });
    }
    features
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RingParams {
    pub rx: u32,
    pub tx: u32,
    pub rx_max: u32,
    pub tx_max: u32,
}

fn parse_u32_or_zero(value: Option<String>) -> u32 {
    value
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(0)
}

/// Parse `ethtool -g <dev>`: current values from the "Current hardware
/// settings:" section, maxima from the "Pre-set maximums:" section.
/// "n/a" rows parse to 0 (C++ `toInt()` behavior).
pub fn parse_ethtool_ring(text: &str) -> RingParams {
    let after_maximums = text
        .split_once("Pre-set maximums:")
        .map(|(_, rest)| rest)
        .unwrap_or("");
    let maximums = after_maximums
        .split_once("Current hardware settings:")
        .map(|(before, _)| before)
        .unwrap_or(after_maximums);
    let current = text
        .split_once("Current hardware settings:")
        .map(|(_, rest)| rest)
        .unwrap_or("");
    RingParams {
        rx: parse_u32_or_zero(ethtool_field(current, "RX")),
        tx: parse_u32_or_zero(ethtool_field(current, "TX")),
        rx_max: parse_u32_or_zero(ethtool_field(maximums, "RX")),
        tx_max: parse_u32_or_zero(ethtool_field(maximums, "TX")),
    }
}

/// Parse `ethtool -c <dev>`: None when the driver does not support coalescing
/// (empty output or a "not supported" error), else the rx/tx-usecs values
/// (0 when a row is missing, like the C++ original).
pub fn parse_ethtool_coalesce(text: &str) -> Option<(u32, u32)> {
    if text.trim().is_empty()
        || text.contains("not supported")
        || text.contains("Operation not supported")
    {
        return None;
    }
    Some((
        parse_u32_or_zero(ethtool_field(text, "rx-usecs")),
        parse_u32_or_zero(ethtool_field(text, "tx-usecs")),
    ))
}

/// Parse `ethtool --show-eee <dev>`: (supported, enabled). "EEE status:
/// enabled - inactive" counts as enabled, like the C++ `contains("enabled")`.
pub fn parse_eee(text: &str) -> (bool, bool) {
    let supported = text.contains("EEE status");
    let enabled = supported
        && ethtool_field(text, "EEE status")
            .map(|value| value.contains("enabled"))
            .unwrap_or(false);
    (supported, enabled)
}

/// ethtool answers in English; the QML original translated on/off/yes/no.
fn translate_on_off(value: &str) -> String {
    match value {
        "on" => "an".into(),
        "off" => "aus".into(),
        "yes" => "ja".into(),
        "no" => "nein".into(),
        other => other.to_owned(),
    }
}

fn push_link(link: &mut Vec<EthernetLinkInfo>, label: &str, value: &str) {
    if value.is_empty() {
        return;
    }
    link.push(EthernetLinkInfo {
        label: label.to_owned(),
        value: translate_on_off(value),
    });
}

impl EthernetDetails {
    /// Read all Ethernet details for one interface. Every command is
    /// read-only; failures land in `errors` and keep the defaults.
    pub fn load(device: &str) -> Self {
        let mut details = Self {
            device: device.to_owned(),
            ..Default::default()
        };
        if !valid_interface_name(device) {
            details
                .errors
                .push(format!("Ungültiger Schnittstellenname: {device}"));
            return details;
        }

        match capture_ethtool(&[device]) {
            Ok(text) => {
                let settings = parse_ethtool_settings(&text);
                let mut driver = settings.driver;
                let mut bus_info = settings.bus_info;
                if driver.is_empty() || bus_info.is_empty() {
                    // Modern ethtool moved these to `ethtool -i`.
                    if let Ok(info) = capture_ethtool(&["-i", device]) {
                        if driver.is_empty() {
                            driver = ethtool_field(&info, "driver").unwrap_or_default();
                        }
                        if bus_info.is_empty() {
                            bus_info = ethtool_field(&info, "bus-info").unwrap_or_default();
                        }
                    }
                }
                let mut link = Vec::new();
                push_link(&mut link, "Geschwindigkeit", &settings.speed);
                push_link(&mut link, "Duplex", &settings.duplex);
                push_link(&mut link, "Automatische Aushandlung", &settings.auto_negotiation);
                push_link(&mut link, "Verbindung", &settings.link_detected);
                push_link(&mut link, "Treiber", &driver);
                push_link(&mut link, "Bus", &bus_info);
                details.link = link;
                details.wol_supported =
                    !settings.supports_wake_on.is_empty() && settings.supports_wake_on != "d";
                details.wol = !settings.wake_on.is_empty() && settings.wake_on != "d";
            }
            Err(error) => details.errors.push(error),
        }

        match capture_ethtool(&["-k", device]) {
            Ok(text) => details.features = parse_ethtool_features(&text),
            Err(error) => details.errors.push(error),
        }

        match capture_ethtool(&["-g", device]) {
            Ok(text) => {
                let ring = parse_ethtool_ring(&text);
                details.ring_rx = ring.rx;
                details.ring_tx = ring.tx;
                details.ring_rx_max = ring.rx_max;
                details.ring_tx_max = ring.tx_max;
                // The RX/TX counts themselves tell whether there are ring
                // buffers to set (C++ original).
                details.ring_supported = ring.rx > 0 && ring.tx > 0;
            }
            Err(error) => details.errors.push(error),
        }

        match capture_ethtool(&["-c", device]) {
            Ok(text) => {
                if let Some((rx, tx)) = parse_ethtool_coalesce(&text) {
                    details.coalesce_supported = true;
                    details.coalesce_rx = rx;
                    details.coalesce_tx = tx;
                }
            }
            Err(error) => details.errors.push(error),
        }

        match capture_ethtool(&["--show-eee", device]) {
            Ok(text) => {
                let (supported, enabled) = parse_eee(&text);
                details.eee_supported = supported;
                details.eee = enabled;
            }
            Err(error) => details.errors.push(error),
        }

        match capture("ip", &["-j", "address", "show", "dev", device], TIMEOUT_CMD)
            .and_then(|output| parse_ip_address_json(&output))
        {
            Ok(interfaces) => {
                if let Some(interface) = interfaces.first() {
                    details.mtu = interface.mtu;
                }
            }
            Err(error) => details.errors.push(error),
        }
        details
    }
}

// ---------------------------------------------------------------------------
// Validation and argument building for the write API (pure, unit-tested)
// ---------------------------------------------------------------------------

/// Interface names: at most IFNAMSIZ-1 = 15 characters, ASCII alnum plus
/// `-`, `_`, `.`; no leading `-` (would be parsed as an option by ethtool/ip).
pub fn valid_interface_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 15
        && name != "."
        && name != ".."
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// ethtool feature names are lowercase words joined by dashes.
pub fn valid_feature_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn invalid_device(device: &str) -> String {
    format!("Ungültiger Schnittstellenname: {device}")
}

/// `ethtool -K <dev> <name> on|off` (offload feature).
fn feature_args(device: &str, name: &str, on: bool) -> Result<Vec<String>, String> {
    if !valid_interface_name(device) {
        return Err(invalid_device(device));
    }
    if !valid_feature_name(name) {
        return Err(format!("Ungültiger Feature-Name: {name}"));
    }
    Ok(vec![
        "ethtool".into(),
        "-K".into(),
        device.into(),
        name.into(),
        if on { "on".into() } else { "off".into() },
    ])
}

/// `ethtool -G <dev> rx <n> tx <n>`; values are clamped to at least 16 like
/// the C++ `qMax(16, ...)`.
fn ring_args(device: &str, rx: u32, tx: u32) -> Result<Vec<String>, String> {
    if !valid_interface_name(device) {
        return Err(invalid_device(device));
    }
    Ok(vec![
        "ethtool".into(),
        "-G".into(),
        device.into(),
        "rx".into(),
        rx.max(16).to_string(),
        "tx".into(),
        tx.max(16).to_string(),
    ])
}

/// `ethtool -C <dev> rx-usecs <n> tx-usecs <n>`.
fn coalesce_args(device: &str, rx_usecs: u32, tx_usecs: u32) -> Result<Vec<String>, String> {
    if !valid_interface_name(device) {
        return Err(invalid_device(device));
    }
    Ok(vec![
        "ethtool".into(),
        "-C".into(),
        device.into(),
        "rx-usecs".into(),
        rx_usecs.to_string(),
        "tx-usecs".into(),
        tx_usecs.to_string(),
    ])
}

/// `ethtool -s <dev> wol g|d`.
fn wol_args(device: &str, on: bool) -> Result<Vec<String>, String> {
    if !valid_interface_name(device) {
        return Err(invalid_device(device));
    }
    Ok(vec![
        "ethtool".into(),
        "-s".into(),
        device.into(),
        "wol".into(),
        if on { "g".into() } else { "d".into() },
    ])
}

/// `ethtool --set-eee <dev> eee on|off`.
fn eee_args(device: &str, on: bool) -> Result<Vec<String>, String> {
    if !valid_interface_name(device) {
        return Err(invalid_device(device));
    }
    Ok(vec![
        "ethtool".into(),
        "--set-eee".into(),
        device.into(),
        "eee".into(),
        if on { "on".into() } else { "off".into() },
    ])
}

/// `ip link set dev <dev> mtu <n>`; clamped to 576..=9000 like the C++
/// `qBound(576, mtu, 9000)`.
fn mtu_args(device: &str, mtu: u32) -> Result<Vec<String>, String> {
    if !valid_interface_name(device) {
        return Err(invalid_device(device));
    }
    Ok(vec![
        "ip".into(),
        "link".into(),
        "set".into(),
        "dev".into(),
        device.into(),
        "mtu".into(),
        mtu.clamp(576, 9000).to_string(),
    ])
}

// ---------------------------------------------------------------------------
// Write API — code only, never executed during development (see module doc)
// ---------------------------------------------------------------------------

/// Port of `SystemStatus::setWifiEnabled`: D-Bus Properties.Set on
/// org.freedesktop.NetworkManager WirelessEnabled via busctl. polkit decides
/// whether the active local user may do this; no sudo is involved.
/// Equivalent user-level alternative: `nmcli radio wifi on|off`.
pub fn set_wireless_enabled(on: bool) -> Result<(), String> {
    let value = if on { "true" } else { "false" };
    capture(
        "busctl",
        &[
            "set-property",
            NM_SERVICE,
            NM_PATH,
            NM_INTERFACE,
            "WirelessEnabled",
            "b",
            value,
        ],
        TIMEOUT_CMD,
    )?;
    thread::sleep(Duration::from_millis(100));
    let actual = nm_property("WirelessEnabled").and_then(|output| parse_busctl_bool(&output))?;
    if actual == on {
        Ok(())
    } else {
        Err("WLAN hat den Schaltzustand nicht übernommen".into())
    }
}

/// Trigger a hardware Wi-Fi scan and return the fresh list.
/// `nmcli ... device wifi list --rescan yes` (up to 30 s).
pub fn scan_wifi() -> Result<Vec<WifiNetwork>, String> {
    let known = known_wifi_connections()?;
    wifi_networks(true, &known)
}

/// Connect to a Wi-Fi network.
///
/// * `saved && password.is_empty()`: re-activate the saved profile
///   (`nmcli connection up id <ssid>`) — a saved connection already owns the
///   credentials; `device wifi connect` could request a new PSK without an
///   interactive secret agent or create a duplicate profile (C++ original).
/// * otherwise with a password: `nmcli --ask device wifi connect <ssid>` with
///   the password piped to stdin, so it never appears in the process
///   arguments. See the module doc for the limitations of this approach.
/// * otherwise (open network): `nmcli device wifi connect <ssid>`.
///
/// Failures are classified with `classify_connect_error`; nmcli's raw stderr
/// is never returned.
pub fn connect_wifi(ssid: &str, password: &str, saved: bool) -> Result<(), String> {
    if ssid.is_empty() {
        return Err("Leere SSID".into());
    }
    if saved && password.is_empty() {
        let output = run("nmcli", &["connection", "up", "id", ssid], TIMEOUT_CONNECT)?;
        if output.success {
            return Ok(());
        }
        log::warn!(
            "nmcli connection up id {ssid} fehlgeschlagen: {}",
            output.stderr.trim()
        );
        return Err(classify_connect_error(&output.stderr, true).message);
    }
    if password.is_empty() {
        let output = run("nmcli", &["device", "wifi", "connect", ssid], TIMEOUT_CONNECT)?;
        if output.success {
            return Ok(());
        }
        log::warn!(
            "nmcli device wifi connect {ssid} fehlgeschlagen: {}",
            output.stderr.trim()
        );
        return Err(classify_connect_error(&output.stderr, false).message);
    }
    let output = run_with_stdin(
        "nmcli",
        &["--ask", "device", "wifi", "connect", ssid],
        &format!("{password}\n"),
        TIMEOUT_CONNECT,
    )?;
    if output.success {
        Ok(())
    } else {
        log::warn!(
            "nmcli --ask device wifi connect fehlgeschlagen: {}",
            output.stderr.trim()
        );
        Err(classify_connect_error(&output.stderr, false).message)
    }
}

/// `nmcli device disconnect <dev>`.
pub fn disconnect_device(device: &str) -> Result<(), String> {
    if !valid_interface_name(device) {
        return Err(invalid_device(device));
    }
    let output = run("nmcli", &["device", "disconnect", device], TIMEOUT_ACTION)?;
    if output.success {
        Ok(())
    } else {
        log::warn!(
            "nmcli device disconnect {device} fehlgeschlagen: {}",
            output.stderr.trim()
        );
        Err("Trennen nicht möglich".into())
    }
}

/// `nmcli connection down id <ssid>` (the Wi-Fi network in use).
pub fn disconnect_wifi(ssid: &str) -> Result<(), String> {
    if ssid.is_empty() {
        return Err("Leere SSID".into());
    }
    let output = run("nmcli", &["connection", "down", "id", ssid], TIMEOUT_ACTION)?;
    if output.success {
        Ok(())
    } else {
        log::warn!(
            "nmcli connection down id {ssid} fehlgeschlagen: {}",
            output.stderr.trim()
        );
        Err("Trennen nicht möglich".into())
    }
}

/// `nmcli connection delete id <name>` — forget a saved profile.
pub fn forget_connection(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Leerer Verbindungsname".into());
    }
    let output = run("nmcli", &["connection", "delete", "id", name], TIMEOUT_ACTION)?;
    if output.success {
        Ok(())
    } else {
        log::warn!(
            "nmcli connection delete id {name} fehlgeschlagen: {}",
            output.stderr.trim()
        );
        Err("Verbindung konnte nicht gelöscht werden".into())
    }
}

/// Privileged Ethernet writes run as `sudo -n <trusted-root-owned-path> ...`
/// (see module doc). They fail with an error when passwordless sudo is not
/// configured; there is no interactive prompt and no pkexec fallback.

/// `sudo -n ethtool -K <dev> <name> on|off`.
pub fn ethernet_set_feature(device: &str, name: &str, on: bool) -> Result<(), String> {
    let args = feature_args(device, name, on)?;
    run_privileged_checked(args, "Die Einstellung konnte nicht geändert werden")
}

/// `sudo -n ethtool -G <dev> rx <n> tx <n>` (min 16 each).
pub fn ethernet_set_ring(device: &str, rx: u32, tx: u32) -> Result<(), String> {
    let args = ring_args(device, rx, tx)?;
    run_privileged_checked(args, "Die Ringpuffer konnten nicht geändert werden")
}

/// `sudo -n ethtool -C <dev> rx-usecs <n> tx-usecs <n>`.
pub fn ethernet_set_coalesce(device: &str, rx_usecs: u32, tx_usecs: u32) -> Result<(), String> {
    let args = coalesce_args(device, rx_usecs, tx_usecs)?;
    run_privileged_checked(args, "Das Interrupt-Coalescing konnte nicht geändert werden")
}

/// `sudo -n ethtool -s <dev> wol g|d`.
pub fn ethernet_set_wol(device: &str, on: bool) -> Result<(), String> {
    let args = wol_args(device, on)?;
    run_privileged_checked(args, "Wake-on-LAN konnte nicht geändert werden")
}

/// `sudo -n ethtool --set-eee <dev> eee on|off`.
pub fn ethernet_set_eee(device: &str, on: bool) -> Result<(), String> {
    let args = eee_args(device, on)?;
    run_privileged_checked(args, "Energy-Efficient Ethernet konnte nicht geändert werden")
}

/// `sudo -n ip link set dev <dev> mtu <n>` (clamped to 576..=9000).
pub fn ethernet_set_mtu(device: &str, mtu: u32) -> Result<(), String> {
    let args = mtu_args(device, mtu)?;
    run_privileged_checked(args, "Die MTU konnte nicht geändert werden")
}

// ---------------------------------------------------------------------------
// Tests — pure parsers and state formatting only; no command is executed
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // Real output captured on this machine (nmcli 1.58.1, unescaped colons in
    // key-value mode) plus escaped variants.
    const DEVICE_LIST: &str = "enp4s0:ethernet:connected:Kabelgebundene Verbindung 1\n\
         br-1051a9709006:bridge:connected (externally):br-1051a9709006\n\
         docker0:bridge:connected (externally):docker0\n\
         lo:loopback:connected (externally):lo\n";

    const DEVICE_SHOW: &str = "GENERAL.HWADDR:74:56:3C:CD:C8:3A\n\
         IP4.ADDRESS[1]:172.20.10.5/28\n\
         IP4.GATEWAY:172.20.10.4\n\
         IP4.DNS[1]:172.20.10.4\n\
         IP6.ADDRESS[1]:fe80::7656:3cff:fecd:c83a/64\n";

    const ETHTOOL_SETTINGS: &str = "Settings for enp4s0:\n\
         \tSupported ports: [ TP\t MII ]\n\
         \tSpeed: 1000Mb/s\n\
         \tDuplex: Full\n\
         \tAuto-negotiation: on\n\
         \tPort: Twisted Pair\n\
         \tLink detected: yes\n";

    const ETHTOOL_FEATURES: &str = "Features for enp4s0:\n\
         rx-checksumming: on\n\
         tx-checksumming: on\n\
         \ttx-checksum-ipv4: on\n\
         \ttx-checksum-ip-generic: off [fixed]\n\
         scatter-gather: on\n\
         tcp-segmentation-offload: on\n\
         large-receive-offload: off [fixed]\n";

    const ETHTOOL_RING: &str = "Ring parameters for enp4s0:\n\
         Pre-set maximums:\n\
         RX:\t\t\t256\n\
         RX Mini:\t\tn/a\n\
         TX:\t\t\t256\n\
         Current hardware settings:\n\
         RX:\t\t\t128\n\
         RX Mini:\t\tn/a\n\
         TX:\t\t\t64\n\
         TX push buff len:\tn/a\n";

    const ETHTOOL_EEE: &str = "EEE settings for enp4s0:\n\
         \tEEE status: enabled - inactive\n\
         \tTx LPI: 12 (us)\n";

    const IP_JSON: &str = r#"[
        {"ifindex":1,"ifname":"lo","flags":["LOOPBACK","UP"],"mtu":65536,"operstate":"UNKNOWN",
         "link_type":"loopback","address":"00:00:00:00:00:00",
         "addr_info":[{"family":"inet","local":"127.0.0.1","prefixlen":8,"scope":"host"},
                      {"family":"inet6","local":"::1","prefixlen":128,"scope":"host"}]},
        {"ifindex":2,"ifname":"enp4s0","flags":["BROADCAST","UP"],"mtu":1450,"operstate":"UP",
         "link_type":"ether","address":"74:56:3c:cd:c8:3a",
         "addr_info":[{"family":"inet","local":"172.20.10.5","prefixlen":28,"scope":"global"},
                      {"family":"inet6","local":"fe80::7656:3cff:fecd:c83a","prefixlen":64,"scope":"link"}]}
    ]"#;

    #[test]
    fn terse_split_plain_and_escaped() {
        assert_eq!(split_terse("a:b:c"), vec!["a", "b", "c"]);
        assert_eq!(split_terse("a\\:b:c"), vec!["a:b", "c"]);
        assert_eq!(split_terse("a\\\\:b"), vec!["a\\", "b"]);
        assert_eq!(split_terse("ab\\"), vec!["ab\\"]);
        assert_eq!(split_terse(""), vec![""]);
        assert_eq!(
            split_terse("enp4s0:ethernet:connected:My Net"),
            vec!["enp4s0", "ethernet", "connected", "My Net"]
        );
    }

    #[test]
    fn terse_unescape() {
        assert_eq!(unescape_terse("fe80\\:1"), "fe80:1");
        assert_eq!(unescape_terse("74:56:3C"), "74:56:3C");
        assert_eq!(unescape_terse("a\\\\b"), "a\\b");
        assert_eq!(unescape_terse("plain"), "plain");
    }

    #[test]
    fn terse_validity() {
        assert!(valid_terse("a:b:c:d\ne:f:g:h\n", 4));
        assert!(valid_terse("", 4)); // vacuous truth, like the C++ original
        assert!(!valid_terse("a:b:c\n", 4));
        assert!(valid_terse("\n\n", 2));
    }

    #[test]
    fn devices_filter_and_sort() {
        let devices = parse_devices(DEVICE_LIST);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].device, "enp4s0");
        assert_eq!(devices[0].kind, DeviceKind::Ethernet);
        assert_eq!(devices[0].state, "connected");
        assert_eq!(devices[0].connection, "Kabelgebundene Verbindung 1");

        let mixed = "wlan0:wifi:disconnected::\nenp4s0:ethernet:connected:Net\n\
                     veth0:ethernet:connected:\n\
                     wlp3s0:wifi:connected (externally):Home\\:Net\n";
        let devices = parse_devices(mixed);
        // veth0 dropped by name, ethernet sorted before wifi, escaped colon
        // in the connection name resolved.
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].kind, DeviceKind::Ethernet);
        assert_eq!(devices[1].device, "wlan0");
        assert_eq!(devices[2].connection, "Home:Net");
        assert_eq!(devices[2].state, "connected (externally)");
    }

    #[test]
    fn virtual_interface_names() {
        for name in [
            "lo", "docker0", "br-abc", "br0", "veth1", "virbr0", "tun0", "tap0", "kube-bridge",
            "cni0", "flannel.1", "cali123", "tailscale0", "wg0", "bond0", "dummy0", "macvlan0", "",
        ] {
            assert!(is_virtual_interface_name(name), "{name} should be virtual");
        }
        for name in ["eth0", "enp4s0", "eno1", "wlan0", "wlp3s0", "wlx00112233", "ib0"] {
            assert!(!is_virtual_interface_name(name), "{name} should be real");
        }
    }

    #[test]
    fn device_details_unescaped_colons() {
        // Regression test: on nmcli 1.58 key-value mode does not escape
        // colons; the MAC and IPv6 must not be truncated to their first
        // segment (the C++ splitTerse did exactly that).
        let details = parse_device_details(DEVICE_SHOW);
        assert_eq!(details.mac, "74:56:3C:CD:C8:3A");
        assert_eq!(details.ipv4, vec!["172.20.10.5"]);
        assert_eq!(details.gateway, "172.20.10.4");
        assert_eq!(details.dns, vec!["172.20.10.4"]);
        assert_eq!(details.ipv6, vec!["fe80::7656:3cff:fecd:c83a"]);
    }

    #[test]
    fn device_details_escaped_and_multi() {
        let escaped = "GENERAL.HWADDR:74\\:56\\:3C\\:CD\\:C8\\:3A\n\
             IP4.ADDRESS[1]:10.0.0.2/24\n\
             IP4.ADDRESS[2]:10.0.0.3/24\n\
             IP4.DNS[1]:1.1.1.1\n\
             IP4.DNS[2]:8.8.8.8\n\
             IP6.ADDRESS[1]:2001\\:db8\\:1/64\n";
        let details = parse_device_details(escaped);
        assert_eq!(details.mac, "74:56:3C:CD:C8:3A");
        assert_eq!(details.ipv4, vec!["10.0.0.2", "10.0.0.3"]);
        assert_eq!(details.dns, vec!["1.1.1.1", "8.8.8.8"]);
        assert_eq!(details.ipv6, vec!["2001:db8:1"]);
        assert!(details.gateway.is_empty());
    }

    #[test]
    fn ip_json_parsing() {
        let interfaces = parse_ip_address_json(IP_JSON).expect("valid JSON");
        assert_eq!(interfaces.len(), 2);
        let lo = &interfaces[0];
        assert_eq!(lo.name, "lo");
        assert!(lo.ipv4.is_empty()); // scope host is excluded
        assert!(lo.ipv6.is_empty());
        let eth = &interfaces[1];
        assert_eq!(eth.name, "enp4s0");
        assert_eq!(eth.mac, "74:56:3c:cd:c8:3a");
        assert_eq!(eth.mtu, 1450);
        assert_eq!(eth.operstate, "UP");
        assert_eq!(eth.ipv4, vec!["172.20.10.5"]);
        assert_eq!(eth.ipv6, vec!["fe80::7656:3cff:fecd:c83a"]);

        assert!(parse_ip_address_json("not json").is_err());
        assert!(parse_ip_address_json("\"just a string\"").is_err());
        assert_eq!(parse_ip_address_json("[]").expect("empty array").len(), 0);
    }

    #[test]
    fn ip_merge_fills_gaps_only() {
        let interfaces = parse_ip_address_json(IP_JSON).expect("valid JSON");
        let ip = interfaces.iter().find(|i| i.name == "enp4s0").expect("enp4s0");
        let mut device = NetworkDevice {
            device: "enp4s0".into(),
            kind: DeviceKind::Ethernet,
            mac: "AA:BB:CC:DD:EE:FF".into(),
            ..Default::default()
        };
        device.merge_ip(ip);
        assert_eq!(device.mac, "AA:BB:CC:DD:EE:FF"); // nmcli wins
        assert_eq!(device.ipv4, vec!["172.20.10.5"]); // gap filled
        assert_eq!(device.mtu, 1450); // always from ip JSON
    }

    #[test]
    fn known_connections_filter_wireless() {
        let output = "Kabelgebundene Verbindung 1:802-3-ethernet\n\
             HomeNet:802-11-wireless\n\
             docker0:bridge\n\
             VPN:wireguard\n";
        assert_eq!(parse_known_connections(output), vec!["HomeNet"]);
    }

    #[test]
    fn wifi_scan_dedup_sort_and_flags() {
        let output = "*:HomeNet:45:WPA2\n\
             :FastNet:90:WPA2 WPA3\n\
             :HomeNet:80:WPA2\n\
             :OpenNet:30:--\n\
             ::70:WPA2\n\
             :FastNet:60:WPA2\n";
        let known = vec!["HomeNet".to_string()];
        let networks = parse_wifi_scan(output, &known);
        // Hidden SSID (empty) skipped; duplicate SSIDs collapsed (first =
        // strongest kept, active flag merged); active first, then signal desc.
        assert_eq!(networks.len(), 3);
        assert_eq!(networks[0].ssid, "HomeNet");
        assert!(networks[0].active);
        assert!(networks[0].known);
        assert!(networks[0].secure);
        assert_eq!(networks[0].signal, 45); // first occurrence kept
        assert_eq!(networks[1].ssid, "FastNet");
        assert_eq!(networks[1].signal, 90);
        assert!(!networks[1].active);
        assert!(!networks[1].known);
        assert_eq!(networks[2].ssid, "OpenNet");
        assert!(!networks[2].secure);
    }

    #[test]
    fn wifi_status_text_and_icons() {
        let network = WifiNetwork {
            ssid: "Net".into(),
            signal: 80,
            secure: true,
            active: true,
            known: true,
        };
        assert_eq!(network.status_text(), "Verbunden, gesichert");
        assert_eq!(network.signal_icon(), "network-wireless-signal-excellent");
        assert_eq!(signal_icon(75), "network-wireless-signal-good");
        assert_eq!(signal_icon(51), "network-wireless-signal-good");
        assert_eq!(signal_icon(50), "network-wireless-signal-ok");
        assert_eq!(signal_icon(26), "network-wireless-signal-ok");
        assert_eq!(signal_icon(25), "network-wireless-signal-weak");
        let open = WifiNetwork {
            ssid: "Net".into(),
            signal: 10,
            secure: false,
            active: false,
            known: false,
        };
        assert_eq!(open.status_text(), "offen");
    }

    #[test]
    fn busctl_parsers() {
        assert!(parse_busctl_bool("b true").expect("bool"));
        assert!(!parse_busctl_bool("b false").expect("bool"));
        assert!(parse_busctl_bool("u 70").is_err());
        assert!(parse_busctl_bool("b maybe").is_err());
        assert_eq!(parse_busctl_uint("u 70").expect("uint"), 70);
        assert!(parse_busctl_uint("b true").is_err());
        assert!(parse_busctl_uint("u abc").is_err());
        assert_eq!(
            parse_busctl_string("s \"Kabelgebundene Verbindung 1\"").expect("string"),
            "Kabelgebundene Verbindung 1"
        );
        assert!(parse_busctl_string("u 70").is_err());
        assert_eq!(
            parse_busctl_object_path("o \"/org/freedesktop/NetworkManager/ActiveConnection/34\"")
                .expect("path"),
            "/org/freedesktop/NetworkManager/ActiveConnection/34"
        );
        assert!(parse_busctl_object_path("s \"x\"").is_err());
    }

    #[test]
    fn connect_error_classification() {
        let error = classify_connect_error("Error: Secrets were required for the connection", false);
        assert!(error.password_required);
        assert!(error.message.contains("Passwort"));

        let error = classify_connect_error("Error: Connection timeout expired", false);
        assert!(!error.password_required);
        assert!(error.message.contains("Zeitüberschreitung"));

        // Opaque error on a saved profile still asks for the password.
        let error = classify_connect_error("Error: Activation failed", true);
        assert!(error.password_required);

        let error = classify_connect_error("Error: Activation failed", false);
        assert!(!error.password_required);
        assert!(error.message.contains("nicht möglich"));

        // Localized (Italian) variants, like the C++ original checked.
        assert!(classify_connect_error("segreti richiesti", false).password_required);
        assert!(
            classify_connect_error("tempo scaduto", false)
                .message
                .contains("Zeitüberschreitung")
        );
    }

    #[test]
    fn device_state_texts() {
        let device = |kind: DeviceKind, state: &str| NetworkDevice {
            device: "x".into(),
            kind,
            state: state.into(),
            ..Default::default()
        };
        assert_eq!(device(DeviceKind::Ethernet, "connected").state_text(), "Verbunden");
        assert_eq!(
            device(DeviceKind::Ethernet, "connected (externally)").state_text(),
            "Verbunden"
        );
        assert_eq!(device(DeviceKind::Ethernet, "disconnected").state_text(), "Getrennt");
        assert_eq!(
            device(DeviceKind::Ethernet, "unavailable").state_text(),
            "Kabel abgezogen"
        );
        assert_eq!(
            device(DeviceKind::Wifi, "unavailable").state_text(),
            "Nicht verfügbar"
        );
        assert_eq!(
            device(DeviceKind::Wifi, "connecting (configuring)").state_text(),
            "Verbindung wird hergestellt …"
        );
    }

    #[test]
    fn device_display_formatting() {
        let mut device = NetworkDevice {
            device: "enp4s0".into(),
            kind: DeviceKind::Ethernet,
            ..Default::default()
        };
        assert_eq!(device.ipv4_display(), "—");
        assert_eq!(device.gateway_display(), "—");
        assert_eq!(device.title(1), "Ethernet");
        assert_eq!(device.title(2), "Ethernet (enp4s0)");
        device.ipv4 = vec!["10.0.0.2".into(), "10.0.0.3".into()];
        device.dns = vec!["1.1.1.1".into()];
        assert_eq!(device.ipv4_display(), "10.0.0.2, 10.0.0.3");
        assert_eq!(device.dns_display(), "1.1.1.1");
        let wifi = NetworkDevice {
            device: "wlan0".into(),
            kind: DeviceKind::Wifi,
            ..Default::default()
        };
        assert_eq!(wifi.title(1), "WLAN");
    }

    #[test]
    fn network_state_status_texts() {
        let mut state = NetworkState::default();
        assert_eq!(state.status_text(), "Nicht verbunden");
        assert_eq!(state.status_detail(), "Keine Verbindung");
        assert_eq!(state.wifi_status_text(), "Aus");
        state.network_connected = true;
        state.network_name = "HomeNet".into();
        state.wifi_enabled = true;
        assert_eq!(state.status_text(), "HomeNet");
        assert_eq!(state.status_detail(), "Mit dem Internet verbunden");
        assert_eq!(state.wifi_status_text(), "Nicht verbunden");
        state.devices.push(NetworkDevice {
            device: "wlan0".into(),
            kind: DeviceKind::Wifi,
            connection: "HomeNet".into(),
            ..Default::default()
        });
        assert_eq!(state.wifi_status_text(), "Verbunden mit HomeNet");
        assert!(state.wifi_device().is_some());
        assert_eq!(state.ethernet_devices().count(), 0);
    }

    #[test]
    fn ethtool_field_extraction() {
        assert_eq!(
            ethtool_field(ETHTOOL_SETTINGS, "Speed").as_deref(),
            Some("1000Mb/s")
        );
        assert_eq!(
            ethtool_field(ETHTOOL_SETTINGS, "Link detected").as_deref(),
            Some("yes")
        );
        assert_eq!(ethtool_field(ETHTOOL_SETTINGS, "driver"), None);
        // Tab-indented lines are found after trimming.
        assert_eq!(
            ethtool_field(ETHTOOL_EEE, "EEE status").as_deref(),
            Some("enabled - inactive")
        );
        // "Wake-on" must not match the "Supports Wake-on:" line.
        let wol = "Settings for x:\n\tSupports Wake-on: pumbg\n\tWake-on: d\n";
        assert_eq!(ethtool_field(wol, "Wake-on").as_deref(), Some("d"));
        assert_eq!(
            ethtool_field(wol, "Supports Wake-on").as_deref(),
            Some("pumbg")
        );
        // Empty values count as missing.
        assert_eq!(ethtool_field("Speed:\n", "Speed"), None);
    }

    #[test]
    fn ethtool_settings_parsing() {
        let settings = parse_ethtool_settings(ETHTOOL_SETTINGS);
        assert_eq!(settings.speed, "1000Mb/s");
        assert_eq!(settings.duplex, "Full");
        assert_eq!(settings.auto_negotiation, "on");
        assert_eq!(settings.link_detected, "yes");
        assert!(settings.driver.is_empty());
        assert!(settings.wake_on.is_empty());
    }

    #[test]
    fn ethtool_features_top_level_only() {
        let features = parse_ethtool_features(ETHTOOL_FEATURES);
        // Header skipped, indented sub-features skipped, [fixed] skipped.
        let names: Vec<&str> = features.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "rx-checksumming",
                "tx-checksumming",
                "scatter-gather",
                "tcp-segmentation-offload"
            ]
        );
        assert!(features.iter().all(|f| !f.fixed));
        assert!(features.iter().all(|f| f.enabled));
        assert_eq!(features[0].label, "RX Checksumming");
        assert_eq!(features[3].label, "TCP Segmentation Offload");

        let mixed = parse_ethtool_features("Features for x:\nrx-checksumming: off\n");
        assert_eq!(mixed.len(), 1);
        assert!(!mixed[0].enabled);
    }

    #[test]
    fn readable_feature_names() {
        assert_eq!(readable_feature_name("rx-checksumming"), "RX Checksumming");
        assert_eq!(
            readable_feature_name("tcp-segmentation-offload"),
            "TCP Segmentation Offload"
        );
        assert_eq!(
            readable_feature_name("tx-tcp-segmentation"),
            "TX TCP Segmentation"
        );
        assert_eq!(
            readable_feature_name("large-receive-offload"),
            "Large Receive Offload"
        );
        assert_eq!(readable_feature_name("eee"), "EEE");
    }

    #[test]
    fn ethtool_ring_parsing() {
        let ring = parse_ethtool_ring(ETHTOOL_RING);
        assert_eq!(ring.rx, 128);
        assert_eq!(ring.tx, 64);
        assert_eq!(ring.rx_max, 256);
        assert_eq!(ring.tx_max, 256);
        // "n/a" rows and missing sections parse to 0.
        let empty = parse_ethtool_ring("Ring parameters for x:\n");
        assert_eq!(empty.rx, 0);
        assert_eq!(empty.rx_max, 0);
    }

    #[test]
    fn ethtool_coalesce_parsing() {
        assert_eq!(
            parse_ethtool_coalesce("netlink error: Operation not supported\n"),
            None
        );
        assert_eq!(parse_ethtool_coalesce(""), None);
        let text = "Coalesce parameters for x:\n\trx-usecs: 10\n\ttx-usecs: 20\n";
        assert_eq!(parse_ethtool_coalesce(text), Some((10, 20)));
        // Missing rows parse to 0 like the C++ toInt().
        let partial = parse_ethtool_coalesce("Coalesce parameters for x:\n\trx-usecs: 5\n");
        assert_eq!(partial, Some((5, 0)));
    }

    #[test]
    fn eee_parsing() {
        assert_eq!(parse_eee(ETHTOOL_EEE), (true, true));
        assert_eq!(
            parse_eee("EEE settings for x:\n\tEEE status: disabled\n"),
            (true, false)
        );
        assert_eq!(parse_eee(""), (false, false));
    }

    #[test]
    fn on_off_detection() {
        assert_eq!(on_off("on"), (true, false));
        assert_eq!(on_off("off"), (false, false));
        assert_eq!(on_off("off [fixed]"), (false, true));
        assert_eq!(on_off("on [fixed]"), (true, true));
    }

    #[test]
    fn name_validation() {
        assert!(valid_interface_name("enp4s0"));
        assert!(valid_interface_name("wlan0"));
        assert!(valid_interface_name("eth0.100"));
        assert!(!valid_interface_name(""));
        assert!(!valid_interface_name("-rf"));
        assert!(!valid_interface_name("a b"));
        assert!(!valid_interface_name("name;rm -rf"));
        assert!(!valid_interface_name("averyverylonginterfacename"));
        assert!(!valid_interface_name(".."));

        assert!(valid_feature_name("rx-checksumming"));
        assert!(valid_feature_name("tx-tcp6-segmentation"));
        assert!(!valid_feature_name(""));
        assert!(!valid_feature_name("RX"));
        assert!(!valid_feature_name("rx check"));
        assert!(!valid_feature_name("rx;rm"));
    }

    #[test]
    fn trusted_meta_decisions() {
        assert!(trusted_file_meta(true, 0, 0o755));
        assert!(!trusted_file_meta(true, 1000, 0o755)); // not root-owned
        assert!(!trusted_file_meta(true, 0, 0o644)); // not executable
        assert!(!trusted_file_meta(false, 0, 0o755)); // not a file
        assert!(trusted_dir_meta(true, 0, 0o755));
        assert!(!trusted_dir_meta(true, 0, 0o775)); // group-writable
        assert!(!trusted_dir_meta(true, 0, 0o757)); // other-writable
        assert!(!trusted_dir_meta(true, 1000, 0o755)); // not root-owned
        assert!(!trusted_dir_meta(false, 0, 0o755));
    }

    #[test]
    fn write_argument_building() {
        assert_eq!(
            feature_args("enp4s0", "rx-checksumming", true).expect("args"),
            vec!["ethtool", "-K", "enp4s0", "rx-checksumming", "on"]
        );
        assert_eq!(
            feature_args("enp4s0", "rx-checksumming", false).expect("args"),
            vec!["ethtool", "-K", "enp4s0", "rx-checksumming", "off"]
        );
        assert!(feature_args("bad name", "rx-checksumming", true).is_err());
        assert!(feature_args("enp4s0", "Bad;Name", true).is_err());

        // Ring values clamped to at least 16 (C++ qMax(16, ...)).
        assert_eq!(
            ring_args("enp4s0", 4, 0).expect("args"),
            vec!["ethtool", "-G", "enp4s0", "rx", "16", "tx", "16"]
        );
        assert_eq!(
            ring_args("enp4s0", 512, 256).expect("args"),
            vec!["ethtool", "-G", "enp4s0", "rx", "512", "tx", "256"]
        );

        assert_eq!(
            coalesce_args("enp4s0", 10, 20).expect("args"),
            vec!["ethtool", "-C", "enp4s0", "rx-usecs", "10", "tx-usecs", "20"]
        );
        assert_eq!(
            wol_args("enp4s0", true).expect("args"),
            vec!["ethtool", "-s", "enp4s0", "wol", "g"]
        );
        assert_eq!(
            wol_args("enp4s0", false).expect("args"),
            vec!["ethtool", "-s", "enp4s0", "wol", "d"]
        );
        assert_eq!(
            eee_args("enp4s0", true).expect("args"),
            vec!["ethtool", "--set-eee", "enp4s0", "eee", "on"]
        );

        // MTU clamped to 576..=9000 (C++ qBound(576, mtu, 9000)).
        assert_eq!(
            mtu_args("enp4s0", 1500).expect("args"),
            vec!["ip", "link", "set", "dev", "enp4s0", "mtu", "1500"]
        );
        assert_eq!(
            mtu_args("enp4s0", 100).expect("args"),
            vec!["ip", "link", "set", "dev", "enp4s0", "mtu", "576"]
        );
        assert_eq!(
            mtu_args("enp4s0", 20000).expect("args"),
            vec!["ip", "link", "set", "dev", "enp4s0", "mtu", "9000"]
        );
        assert!(mtu_args("-bad", 1500).is_err());
    }

    #[test]
    fn translate_ethtool_values() {
        assert_eq!(translate_on_off("on"), "an");
        assert_eq!(translate_on_off("off"), "aus");
        assert_eq!(translate_on_off("yes"), "ja");
        assert_eq!(translate_on_off("no"), "nein");
        assert_eq!(translate_on_off("1000Mb/s"), "1000Mb/s");
    }
}
