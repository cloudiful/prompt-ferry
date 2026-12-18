use crate::relay_secrets::{EncryptedSecretEnvelope, RelaySecretManager};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use totp_rs::{Builder, Secret, Totp};

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Factor {
    Enabled {
        binding: EncryptedSecretEnvelope,
        step: u64,
        codes: Vec<String>,
    },
    Pending {
        pending: EncryptedSecretEnvelope,
        session: String,
        expires: i64,
    },
}

pub fn seal(
    manager: &RelaySecretManager,
    id: i64,
    login: &str,
    secret: &str,
) -> Result<EncryptedSecretEnvelope> {
    manager.encrypt(&serde_json::to_string(&(
        "user-totp-v1",
        id,
        login,
        secret,
    ))?)
}

pub fn open(
    manager: &RelaySecretManager,
    id: i64,
    login: &str,
    envelope: &EncryptedSecretEnvelope,
) -> Result<Totp> {
    let (purpose, owner, name, secret): (String, i64, String, String) =
        serde_json::from_str(&manager.decrypt(envelope)?)?;
    ensure!(
        purpose == "user-totp-v1" && owner == id && name == login,
        "invalid factor binding"
    );
    generator(id, Secret::try_from_base32(secret)?)
}

pub fn generator(id: i64, secret: Secret) -> Result<Totp> {
    Ok(Builder::new()
        .with_secret(secret)
        .with_digits(6)
        .with_skew(1)
        .with_step_duration(30)
        .with_issuer(Some("Prompt Ferry"))
        .with_account_name(format!("user-{id}"))
        .build()?)
}

pub fn parse(value: Option<&serde_json::Value>) -> Result<Option<Factor>> {
    Ok(value.cloned().map(serde_json::from_value).transpose()?)
}
