use super::{ReplayCache, ReplayCacheBackend};
use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Destination {
    pub endpoint: Uuid,
    pub base: String,
    pub key: Option<Uuid>,
    pub fingerprint: String,
    pub model: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Binding {
    pub destination: Destination,
    pub expires_at: i64,
}

pub(crate) fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

impl ReplayCache {
    pub(crate) async fn bind_file(&self, key: &str, binding: Binding) -> Result<()> {
        let current = now();
        ensure!(binding.expires_at > current, "expired file");
        match &self.backend {
            ReplayCacheBackend::Redis(db) => {
                let result: Option<String> = redis::cmd("SET")
                    .arg(key)
                    .arg(serde_json::to_string(&binding)?)
                    .arg("EXAT")
                    .arg(binding.expires_at)
                    .arg("NX")
                    .query_async(&mut db.manager.clone())
                    .await?;
                ensure!(result.is_some(), "file already bound");
            }
            ReplayCacheBackend::Local(local) => {
                let mut files = local.files.lock().await;
                files.retain(|_, b| b.expires_at > current);
                ensure!(
                    files.len() < local.max_session_entries && !files.contains_key(key),
                    "file store unavailable"
                );
                files.insert(key.to_owned(), binding);
            }
            ReplayCacheBackend::Disabled => bail!("file store unavailable"),
        }
        Ok(())
    }

    pub(crate) async fn file_binding(&self, key: &str) -> Result<Binding> {
        let binding: Option<Binding> = match &self.backend {
            ReplayCacheBackend::Redis(db) => {
                let value: Option<String> = redis::cmd("GET")
                    .arg(key)
                    .query_async(&mut db.manager.clone())
                    .await?;
                value.map(|s| serde_json::from_str(&s)).transpose()?
            }
            ReplayCacheBackend::Local(local) => local.files.lock().await.get(key).cloned(),
            ReplayCacheBackend::Disabled => None,
        };
        binding
            .filter(|b| b.expires_at > now())
            .ok_or_else(|| anyhow::anyhow!("file unavailable"))
    }

    pub(crate) async fn forget_file(&self, key: &str) -> Result<()> {
        match &self.backend {
            ReplayCacheBackend::Redis(db) => {
                redis::cmd("DEL")
                    .arg(key)
                    .query_async::<usize>(&mut db.manager.clone())
                    .await?;
            }
            ReplayCacheBackend::Local(local) => {
                local.files.lock().await.remove(key);
            }
            ReplayCacheBackend::Disabled => bail!("file store unavailable"),
        }
        Ok(())
    }
}
