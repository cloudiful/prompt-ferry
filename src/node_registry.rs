use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use redis::aio::ConnectionManager;
use serde::Deserialize;
use uuid::Uuid;

pub(crate) mod topology;

pub const LEASE: Duration = Duration::from_secs(45);
pub const HEARTBEAT: Duration = Duration::from_secs(15);
pub const QUARANTINE: Duration = Duration::from_secs(LEASE.as_secs() + 5);
pub const OPERATION_TIMEOUT: Duration = Duration::from_secs(5);
const KEY: &str = "pfy:node-registry";
const SCRIPT: &str = include_str!("node_registry/registry.lua");

#[derive(Clone)]
pub struct NodeRegistry {
    manager: ConnectionManager,
    revision: i64,
}

#[derive(Clone, Debug)]
pub struct Ownership {
    pub identity: String,
    pub incarnation: Uuid,
    generation: String,
    boot: String,
    pub operation_started: Instant,
    pub granted: Duration,
}

#[derive(Debug)]
pub enum Admission {
    Granted(Ownership),
    Warming(Duration),
    Collision,
    Fenced,
}

#[derive(Debug, Deserialize)]
pub struct Member {
    pub identity: String,
    pub incarnation: Uuid,
    pub version: String,
    pub revision: String,
    pub started_at: i64,
    pub last_heartbeat_at: i64,
    pub deadline: i64,
}

impl NodeRegistry {
    pub async fn connect(url: &str, revision: Option<i64>) -> Result<Self> {
        let revision = revision
            .filter(|value| *value > 0)
            .ok_or_else(|| anyhow!("shared Valkey requires a supported configuration revision"))?;
        if url.trim().is_empty() {
            bail!("shared Valkey is required for database nodes");
        }
        let manager = tokio::time::timeout(OPERATION_TIMEOUT, async {
            let client = redis::Client::open(url)
                .map_err(|_| anyhow!("invalid shared Valkey connection configuration"))?;
            ConnectionManager::new(client)
                .await
                .map_err(|_| anyhow!("node registry Valkey connection failed"))
        })
        .await
        .map_err(|_| anyhow!("node registry Valkey connection timed out"))??;
        let registry = Self { manager, revision };
        registry.invoke("list", "", Uuid::nil(), None).await?;
        Ok(registry)
    }

    pub fn revision(&self) -> i64 {
        self.revision
    }

    async fn invoke(
        &self,
        operation: &str,
        identity: &str,
        incarnation: Uuid,
        owner: Option<&Ownership>,
    ) -> Result<Vec<String>> {
        let mut manager = self.manager.clone();
        tokio::time::timeout(OPERATION_TIMEOUT, async {
            redis::Script::new(SCRIPT)
                .key(KEY)
                .arg(operation)
                .arg(self.revision.to_string())
                .arg(Uuid::new_v4().to_string())
                .arg(identity)
                .arg(incarnation.to_string())
                .arg(env!("CARGO_PKG_VERSION"))
                .arg(owner.map(|value| value.generation.as_str()).unwrap_or(""))
                .arg(owner.map(|value| value.boot.as_str()).unwrap_or(""))
                .arg(LEASE.as_millis() as u64)
                .arg(QUARANTINE.as_millis() as u64)
                .invoke_async::<Vec<String>>(&mut manager)
                .await
                .map_err(|_| {
                    anyhow!(
                        "node registry Valkey operation failed (connection, script, state or ACL)"
                    )
                })
        })
        .await
        .map_err(|_| anyhow!("node registry Valkey operation timed out"))?
    }

    pub async fn admit(&self, identity: &str, incarnation: Uuid) -> Result<Admission> {
        let operation_started = Instant::now();
        let result = self.invoke("admit", identity, incarnation, None).await?;
        match result.first().map(String::as_str) {
            Some("granted") if result.len() == 5 => {
                let granted = Duration::from_millis(result[4].parse()?);
                if granted != LEASE || operation_started.elapsed() >= granted {
                    bail!("node registry admission expired before receipt");
                }
                Ok(Admission::Granted(Ownership {
                    identity: identity.to_owned(),
                    incarnation,
                    generation: result[1].clone(),
                    boot: result[2].clone(),
                    operation_started,
                    granted,
                }))
            }
            Some("warming") if result.len() == 2 => Ok(Admission::Warming(Duration::from_millis(
                result[1].parse()?,
            ))),
            Some("collision") => Ok(Admission::Collision),
            Some("fenced") => Ok(Admission::Fenced),
            _ => Err(anyhow!("node registry admission unavailable")),
        }
    }

    pub async fn renew(&self, owner: &Ownership) -> Result<bool> {
        let result = self
            .invoke("renew", &owner.identity, owner.incarnation, Some(owner))
            .await?;
        match result.first().map(String::as_str) {
            Some("granted")
                if result.len() == 5
                    && result[1] == owner.generation
                    && result[2] == owner.boot
                    && result[4] == LEASE.as_millis().to_string() =>
            {
                Ok(true)
            }
            Some("fenced" | "unavailable" | "warming") => Ok(false),
            _ => Err(anyhow!("invalid node registry renewal response")),
        }
    }

    pub async fn release(&self, owner: &Ownership) -> Result<bool> {
        let result = self
            .invoke("release", &owner.identity, owner.incarnation, Some(owner))
            .await?;
        match result.first().map(String::as_str) {
            Some("released") => Ok(true),
            Some("fenced" | "unavailable" | "warming") => Ok(false),
            _ => Err(anyhow!("invalid node registry release response")),
        }
    }

    pub async fn snapshot(&self) -> Result<Vec<Member>> {
        let result = self.invoke("list", "", Uuid::nil(), None).await?;
        if result.first().map(String::as_str) != Some("snapshot") {
            bail!("node registry snapshot unavailable");
        }
        let mut members = result[1..]
            .iter()
            .map(|value| serde_json::from_str::<Member>(value))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| anyhow!("invalid node registry snapshot"))?;
        members.sort_by(|a, b| a.identity.cmp(&b.identity));
        Ok(members)
    }
}
