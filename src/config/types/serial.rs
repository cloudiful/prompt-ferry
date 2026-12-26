use serde::{Deserialize, Serialize};

use super::{NodeConfigError, NodeTlsMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SerialPeerRole {
    Dial,
    Accept,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SerialPeerConfig {
    pub device: String,
    #[serde(default = "default_baud")]
    pub baud: u32,
    pub role: SerialPeerRole,
}

fn default_baud() -> u32 {
    115_200
}

const DISABLED: &str = "PROMPT_FERRY__SERIAL_PEERS requires the serial-peers Cargo feature";

#[cfg(not(feature = "serial-peers"))]
pub(super) fn reject_disabled<'de, D: serde::Deserializer<'de>>(
    _: D,
) -> Result<Vec<SerialPeerConfig>, D::Error> {
    Err(serde::de::Error::custom(DISABLED))
}

pub(super) fn validate(
    peers: &[SerialPeerConfig],
    tls: NodeTlsMode,
) -> Result<(), NodeConfigError> {
    use NodeConfigError::InvalidSerialPeers;

    if peers.is_empty() {
        return Ok(());
    }
    if !cfg!(feature = "serial-peers") {
        return Err(InvalidSerialPeers(DISABLED));
    }
    if tls == NodeTlsMode::Mtls {
        return Err(InvalidSerialPeers("serial peers do not support mutual TLS"));
    }
    if peers.len() > 16 {
        return Err(InvalidSerialPeers("at most 16 serial peers are allowed"));
    }
    let mut devices = std::collections::HashSet::new();
    for peer in peers {
        if !valid_device(&peer.device) {
            return Err(InvalidSerialPeers("invalid serial peer device name"));
        }
        if !devices.insert(&peer.device) {
            return Err(InvalidSerialPeers("duplicate serial peer device"));
        }
        if !(1_200..=4_000_000).contains(&peer.baud) {
            return Err(InvalidSerialPeers(
                "serial peer baud must be between 1200 and 4000000",
            ));
        }
    }
    Ok(())
}

fn valid_device(device: &str) -> bool {
    if cfg!(windows) {
        return device.strip_prefix("COM").is_some_and(|port| {
            !port.starts_with('0')
                && port.bytes().all(|b| b.is_ascii_digit())
                && port.parse::<u16>().is_ok()
        });
    }
    let Some(name) = device.strip_prefix("/dev/") else {
        return false;
    };
    if let Some(suffix) = ["serial/by-id/", "serial/by-path/", "tty.", "cu."]
        .into_iter()
        .find_map(|prefix| name.strip_prefix(prefix))
    {
        return !suffix.is_empty()
            && suffix.len() <= 255
            && !suffix.starts_with('.')
            && suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b));
    }
    [
        "ttyUSB", "ttyACM", "ttyS", "ttyAMA", "ttyTHS", "ttyXRUSB", "rfcomm",
    ]
    .into_iter()
    .any(|prefix| {
        name.strip_prefix(prefix).is_some_and(|index| {
            !index.is_empty() && index.len() <= 5 && index.bytes().all(|b| b.is_ascii_digit())
        })
    })
}
