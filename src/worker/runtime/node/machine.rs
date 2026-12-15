use crate::worker_admin_types::NodeMachine;
use serde::Deserialize;

fn clean(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 128 || value.chars().any(|c| c.is_control() || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')) {
        return None;
    }
    Some(value.to_owned())
}

fn hostname(value: &str) -> Option<String> {
    clean(value).filter(|s| {
        s.parse::<std::net::IpAddr>().is_err()
            && s.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
    })
}

pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<NodeMachine>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    let field = |key: &str| value.get(key).and_then(|v| v.as_str());
    let machine = NodeMachine {
        hostname: field("hostname").and_then(hostname),
        os: field("os").and_then(clean),
        os_version: field("os_version").and_then(clean),
    };
    Ok(
        (machine.hostname.is_some() || machine.os.is_some() || machine.os_version.is_some())
            .then_some(machine),
    )
}

pub(super) async fn discover() -> Option<NodeMachine> {
    tokio::task::spawn_blocking(|| {
        let (hostname, os_version) = platform();
        NodeMachine {
            hostname,
            os: clean(std::env::consts::OS),
            os_version,
        }
    })
    .await
    .ok()
}

#[cfg(target_os = "linux")]
fn pretty_name(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| clean(line.strip_prefix("PRETTY_NAME=")?.trim_matches(['"', '\''])))
}

#[cfg(target_os = "linux")]
fn platform() -> (Option<String>, Option<String>) {
    use std::fs::read_to_string;
    let name = ["/proc/sys/kernel/hostname", "/etc/hostname"]
        .into_iter()
        .find_map(|path| hostname(&read_to_string(path).ok()?))
        .or_else(|| hostname(&std::env::var("HOSTNAME").ok()?));
    let version = read_to_string("/etc/os-release")
        .ok()
        .and_then(|s| pretty_name(&s))
        .or_else(|| clean(&read_to_string("/proc/sys/kernel/osrelease").ok()?));
    (name, version)
}

#[cfg(target_os = "macos")]
fn platform() -> (Option<String>, Option<String>) {
    let run = |path: &str, args: &[&str]| {
        let output = std::process::Command::new(path).args(args).output().ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8(output.stdout).ok())
            .flatten()
    };
    (
        run("/bin/hostname", &[]).as_deref().and_then(hostname),
        run("/usr/bin/sw_vers", &["-productVersion"])
            .as_deref()
            .and_then(clean),
    )
}

#[cfg(target_os = "windows")]
fn platform() -> (Option<String>, Option<String>) {
    (
        std::env::var("COMPUTERNAME")
            .ok()
            .as_deref()
            .and_then(hostname),
        std::env::var("OS_VERSION").ok().as_deref().and_then(clean),
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn platform() -> (Option<String>, Option<String>) {
    (None, None)
}
