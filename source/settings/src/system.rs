use std::{
    env,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    process::Command,
    time::Duration,
};

use serde_json::Value;

#[derive(Clone, Debug)]
pub struct SystemInfo {
    pub bluetooth: bool,
    pub sink_volume: f32,
    pub sink_muted: bool,
    pub source_volume: f32,
    pub source_muted: bool,
    pub has_touchpad: bool,
    pub dnd: bool,
    pub power_profile: String,
    pub power_profiles: Vec<String>,
    pub display: String,
    pub network: String,
    pub account_name: String,
    pub device_specs: Vec<(String, String)>,
    pub system_specs: Vec<(String, String)>,
    pub errors: Vec<String>,
}

impl Default for SystemInfo {
    fn default() -> Self {
        Self {
            bluetooth: false,
            sink_volume: 0.0,
            sink_muted: false,
            source_volume: 0.0,
            source_muted: false,
            has_touchpad: false,
            dnd: false,
            power_profile: String::new(),
            power_profiles: Vec::new(),
            display: String::new(),
            network: String::new(),
            account_name: String::new(),
            device_specs: Vec::new(),
            system_specs: Vec::new(),
            errors: Vec::new(),
        }
    }
}

fn capture(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("{program} konnte nicht gestartet werden: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{program} {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn read_text(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{path} konnte nicht gelesen werden: {error}"))
}

fn read_trimmed(path: &str) -> Result<String, String> {
    read_text(path).map(|text| text.trim().to_owned())
}

fn unavailable(result: Result<String, String>) -> String {
    result
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "nicht verfügbar".into())
}

fn login_name() -> Result<String, String> {
    let login = capture("whoami", &[]).or_else(|_| capture("id", &["-un"]))?;
    // The old app prefers the account's real name (the first GECOS field)
    // and falls back to the login name when that field is empty.
    if let Ok(passwd) = read_text("/etc/passwd") {
        for line in passwd.lines() {
            let fields: Vec<&str> = line.split(':').collect();
            if fields.len() >= 5 && fields[0] == login {
                let real_name = fields[4].split(',').next().unwrap_or("").trim();
                if !real_name.is_empty() {
                    return Ok(real_name.to_owned());
                }
                break;
            }
        }
    }
    Ok(login)
}

fn processor_name() -> Result<String, String> {
    let text = read_text("/proc/cpuinfo")?;
    let name = text
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            (key.trim() == "model name").then(|| value.trim().to_owned())
        })
        .unwrap_or_else(|| "Unbekannt".into());
    let threads = text
        .lines()
        .filter(|line| {
            line.split_once(':')
                .map(|(key, _)| key.trim() == "processor")
                .unwrap_or(false)
        })
        .count();
    Ok(if threads > 0 {
        format!("{name} ({threads} Threads)")
    } else {
        name
    })
}

fn memory_size() -> Result<String, String> {
    let text = read_text("/proc/meminfo")?;
    let kb = text
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key.trim() != "MemTotal" {
                return None;
            }
            value.split_whitespace().next()?.parse::<f64>().ok()
        })
        .ok_or_else(|| "MemTotal fehlt in /proc/meminfo".to_string())?;
    Ok(format!("{:.1} GB", kb / 1024.0 / 1024.0))
}

fn graphics_names() -> Result<String, String> {
    let text = capture("lspci", &[])?;
    let rows: Vec<String> = text
        .lines()
        .filter(|line| {
            line.contains("VGA compatible")
                || line.contains("3D controller")
                || line.contains("Display controller")
        })
        .map(|line| {
            line.split_once(": ")
                .map(|(_, value)| value)
                .unwrap_or(line)
                .trim()
                .to_owned()
        })
        .collect();
    if rows.is_empty() {
        Err("Keine Grafikkarte in lspci gefunden".into())
    } else {
        Ok(rows.join("\n"))
    }
}

fn os_name() -> Result<String, String> {
    let text = read_text("/etc/os-release")?;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("PRETTY_NAME=") {
            let value = value.trim().trim_matches(|c: char| c == '"' || c == '\'');
            if !value.is_empty() {
                return Ok(value.to_owned());
            }
        }
    }
    Err("PRETTY_NAME fehlt in /etc/os-release".into())
}

fn model_name() -> Result<String, String> {
    let vendor = read_trimmed("/sys/class/dmi/id/product_vendor")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| read_trimmed("/sys/class/dmi/id/sys_vendor").ok())
        .unwrap_or_default();
    let product = read_trimmed("/sys/class/dmi/id/product_name").unwrap_or_default();
    let model = format!("{vendor} {product}").trim().to_owned();
    if model.is_empty() {
        Err("DMI-Modell ist nicht verfügbar".into())
    } else {
        Ok(model)
    }
}

fn device_specs() -> Vec<(String, String)> {
    vec![
        ("Gerätename".into(), unavailable(capture("hostname", &[]))),
        ("Prozessor".into(), unavailable(processor_name())),
        ("Installierter RAM".into(), unavailable(memory_size())),
        ("Grafikkarte".into(), unavailable(graphics_names())),
        ("Typ".into(), unavailable(model_name())),
        ("Geräte-ID".into(), unavailable(read_trimmed("/etc/machine-id"))),
        (
            "Systemtyp".into(),
            unavailable(capture("uname", &["-m"]).map(|architecture| {
                format!("{}-Bit-Betriebssystem, {architecture}", usize::BITS)
            })),
        ),
    ]
}

fn installed_on() -> Result<String, String> {
    let seconds = capture("stat", &["-c", "%W", "/"])?;
    let seconds = seconds
        .trim()
        .parse::<i64>()
        .map_err(|error| format!("Installationszeit ist ungültig: {error}"))?;
    if seconds <= 0 {
        return Err("Das Dateisystem meldet keine Installationszeit".into());
    }
    capture(
        "date",
        &["-d", &format!("@{seconds}"), "+%d.%m.%Y %H:%M"],
    )
    .map(|value| value.trim().to_owned())
}

fn system_specs() -> Vec<(String, String)> {
    let mut rows = vec![
        ("Betriebssystem".into(), unavailable(os_name())),
        ("Desktop".into(), "Mica Desktop".into()),
        (
            "Kernel".into(),
            unavailable(capture("uname", &["-r"]).map(|version| format!("Linux {version}"))),
        ),
    ];
    if let Ok(installed) = installed_on() {
        rows.push(("Installiert am".into(), installed));
    }
    rows
}

fn compositor_socket() -> Result<UnixStream, String> {
    let runtime = env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/1000".into());
    let display = env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".into());
    let path = format!("{runtime}/mica-{display}.sock");
    let stream = UnixStream::connect(&path)
        .map_err(|error| format!("Compositor-Socket {path} ist nicht erreichbar: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|error| format!("Socket-Timeout konnte nicht gesetzt werden: {error}"))?;
    Ok(stream)
}

fn compositor_query(command: &str) -> Result<Value, String> {
    let mut stream = compositor_socket()?;
    stream
        .write_all(command.as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .map_err(|error| format!("Compositor-Befehl konnte nicht gesendet werden: {error}"))?;
    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .map_err(|error| format!("Compositor-Antwort konnte nicht gelesen werden: {error}"))?;
    serde_json::from_str(line.trim()).map_err(|error| format!("Ungültige Compositor-Antwort: {error}"))
}


fn bluetooth_powered() -> Result<bool, String> {
    let text = capture("bluetoothctl", &["show"])?;
    text.lines()
        .find_map(|line| line.trim().strip_prefix("Powered:"))
        .map(|value| value.trim() == "yes")
        .ok_or_else(|| "Bluetooth-Status fehlt in bluetoothctl show".into())
}

fn volume(target: &str) -> Result<(f32, bool), String> {
    let text = capture("wpctl", &["get-volume", target])?;
    let value = text
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| format!("Lautstärke fehlt in: {text}"))?
        .parse::<f32>()
        .map_err(|error| format!("Lautstärke ist ungültig: {error}"))?;
    Ok((value, text.contains("[MUTED]")))
}

fn config_flag(path: &str, key: &str) -> Result<bool, String> {
    // mica-shell.conf is optional. A missing file or key means the compositor's
    // default (off), not a page-wide error; permission and syntax errors remain
    // visible so a real configuration problem is not silently hidden.
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("{path} konnte nicht gelesen werden: {error}")),
    };
    let prefix = format!("{key}=");
    Ok(text
        .lines()
        .find_map(|line| line.trim().strip_prefix(prefix.as_str()))
        .map(|value| value.trim() == "yes" || value.trim() == "true")
        .unwrap_or(false))
}

fn shell_config_path() -> Result<String, String> {
    if let Ok(config_home) = env::var("XDG_CONFIG_HOME") {
        if !config_home.is_empty() {
            return Ok(format!("{config_home}/Mica/mica-shell.conf"));
        }
    }
    let home = env::var("HOME").map_err(|_| "HOME ist nicht gesetzt".to_string())?;
    Ok(format!("{home}/.config/Mica/mica-shell.conf"))
}

fn touchpad_present() -> Result<bool, String> {
    let state = compositor_query("accessibility")?;
    state
        .get("touchpad")
        .and_then(Value::as_bool)
        .ok_or_else(|| "touchpad fehlt in der Compositor-Antwort".into())
}

fn display_state() -> Result<String, String> {
    let state = compositor_query("state")?;
    let outputs = state
        .get("outputs")
        .and_then(Value::as_array)
        .ok_or_else(|| "outputs fehlt in der Compositor-Antwort".to_string())?;
    let mut lines = Vec::new();
    for output in outputs {
        let name = output.get("name").and_then(Value::as_str).unwrap_or("Unbekannt");
        let width = output.get("w").and_then(Value::as_u64).unwrap_or(0);
        let height = output.get("h").and_then(Value::as_u64).unwrap_or(0);
        let refresh = output.get("refreshMhz").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0;
        let powered = output.get("powered").and_then(Value::as_bool).unwrap_or(false);
        lines.push(format!("{name}: {width}×{height}, {refresh:.2} Hz, {}", if powered { "ein" } else { "aus" }));
    }
    Ok(lines.join("\n"))
}

fn power_profile() -> Result<String, String> {
    let text = capture(
        "busctl",
        &[
            "get-property",
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
            "org.freedesktop.UPower.PowerProfiles",
            "ActiveProfile",
        ],
    )?;
    text.split('"')
        .nth(1)
        .map(str::to_owned)
        .ok_or_else(|| format!("ActiveProfile ist ungültig: {text}"))
}

fn power_profiles() -> Result<Vec<String>, String> {
    let text = capture(
        "busctl",
        &[
            "get-property",
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
            "org.freedesktop.UPower.PowerProfiles",
            "Profiles",
        ],
    )?;
    // UPower returns aa{sv}: every profile is a dictionary with a "Profile" value
    // plus driver metadata. Only values immediately following that key are profiles.
    const KEY: &str = "\"Profile\" s \"";
    let mut rest = text.as_str();
    let mut profiles = Vec::new();
    while let Some(start) = rest.find(KEY) {
        rest = &rest[start + KEY.len()..];
        let Some(end) = rest.find('"') else {
            break;
        };
        let profile = &rest[..end];
        if !profile.is_empty() && !profiles.iter().any(|existing| existing == profile) {
            profiles.push(profile.to_owned());
        }
        rest = &rest[end + 1..];
    }
    if profiles.is_empty() {
        Err(format!("Profiles ist ungültig: {text}"))
    } else {
        Ok(profiles)
    }
}

impl SystemInfo {
    pub fn load() -> Self {
        let mut info = Self::default();
        macro_rules! load {
            ($field:ident, $call:expr) => {
                match $call {
                    Ok(value) => info.$field = value,
                    Err(error) => info.errors.push(error),
                }
            };
        }
        load!(bluetooth, bluetooth_powered());
        load!(sink_volume, volume("@DEFAULT_AUDIO_SINK@").map(|(volume, _)| volume));
        load!(sink_muted, volume("@DEFAULT_AUDIO_SINK@").map(|(_, muted)| muted));
        load!(source_volume, volume("@DEFAULT_AUDIO_SOURCE@").map(|(volume, _)| volume));
        load!(source_muted, volume("@DEFAULT_AUDIO_SOURCE@").map(|(_, muted)| muted));
        load!(has_touchpad, touchpad_present());
        load!(dnd, shell_config_path().and_then(|path| config_flag(&path, "doNotDisturb")));
        load!(power_profile, power_profile());
        load!(power_profiles, power_profiles());
        load!(display, display_state());
        load!(network, capture("ip", &["-brief", "address"]));
        load!(account_name, login_name());
        info.device_specs = device_specs();
        info.system_specs = system_specs();
        info
    }

    pub fn set_sink_volume(value: f32) -> Result<(), String> {
        let value = value.clamp(0.0, 1.0);
        capture("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{value:.2}")])?;
        let (actual, _) = volume("@DEFAULT_AUDIO_SINK@")?;
        if (actual - value).abs() < 0.03 {
            Ok(())
        } else {
            Err(format!("Lautstärke wurde nicht übernommen ({actual:.2} statt {value:.2})"))
        }
    }

    pub fn set_source_volume(value: f32) -> Result<(), String> {
        let value = value.clamp(0.0, 1.0);
        capture("wpctl", &["set-volume", "@DEFAULT_AUDIO_SOURCE@", &format!("{value:.2}")])?;
        let (actual, _) = volume("@DEFAULT_AUDIO_SOURCE@")?;
        if (actual - value).abs() < 0.03 {
            Ok(())
        } else {
            Err(format!("Mikrofonlautstärke wurde nicht übernommen ({actual:.2} statt {value:.2})"))
        }
    }

    pub fn set_sink_muted(muted: bool) -> Result<(), String> {
        capture("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", if muted { "1" } else { "0" }])?;
        let (_, actual) = volume("@DEFAULT_AUDIO_SINK@")?;
        if actual == muted {
            Ok(())
        } else {
            Err("Stummschaltung der Ausgabe wurde nicht übernommen".into())
        }
    }

    pub fn set_source_muted(muted: bool) -> Result<(), String> {
        capture("wpctl", &["set-mute", "@DEFAULT_AUDIO_SOURCE@", if muted { "1" } else { "0" }])?;
        let (_, actual) = volume("@DEFAULT_AUDIO_SOURCE@")?;
        if actual == muted {
            Ok(())
        } else {
            Err("Stummschaltung des Mikrofons wurde nicht übernommen".into())
        }
    }

    pub fn set_power_profile(profile: &str) -> Result<(), String> {
        capture(
            "busctl",
            &[
                "set-property",
                "org.freedesktop.UPower.PowerProfiles",
                "/org/freedesktop/UPower/PowerProfiles",
                "org.freedesktop.UPower.PowerProfiles",
                "ActiveProfile",
                "s",
                profile,
            ],
        )?;
        let actual = power_profile()?;
        if actual == profile {
            Ok(())
        } else {
            Err(format!("Energieprofil wurde nicht übernommen ({actual} statt {profile})"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::config_flag;
    use std::{fs, path::PathBuf};

    fn temp_config(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("mica-settings-gpui-{}-{name}", std::process::id()))
    }

    #[test]
    fn optional_shell_flags_default_to_off() {
        let path = temp_config("optional.conf");
        let _ = fs::remove_file(&path);
        assert_eq!(config_flag(path.to_str().unwrap(), "doNotDisturb"), Ok(false));
        fs::write(&path, "other=yes\n").unwrap();
        assert_eq!(config_flag(path.to_str().unwrap(), "doNotDisturb"), Ok(false));
        fs::write(&path, "doNotDisturb=yes\n").unwrap();
        assert_eq!(config_flag(path.to_str().unwrap(), "doNotDisturb"), Ok(true));
        fs::write(&path, "doNotDisturb=no\n").unwrap();
        assert_eq!(config_flag(path.to_str().unwrap(), "doNotDisturb"), Ok(false));
        let _ = fs::remove_file(path);
    }
}
