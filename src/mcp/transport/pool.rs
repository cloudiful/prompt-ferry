use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use chrono::{DateTime, Utc};
use rmcp::{RoleClient, model::ClientConfig, service::RunningService};
use sha2::{Digest, Sha256};
use tokio::{sync::OnceCell, time::Instant};
use uuid::Uuid;

use super::{profile, token_selection::SelectedToken};
use crate::db::McpServer;

const MAX_SESSIONS: usize = 256;
const IDLE_TIMEOUT: Duration = Duration::from_secs(600);
type Client = RunningService<RoleClient, ClientConfig>;
type Slot = OnceCell<Result<Client, Arc<anyhow::Error>>>;

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct Key {
    server: Uuid,
    revision: DateTime<Utc>,
    identity: [u8; 32],
}

impl Key {
    fn new(
        server: &McpServer,
        scope: [u8; 32],
        token: &SelectedToken,
        conversation: Option<&str>,
    ) -> anyhow::Result<Self> {
        let identity = Sha256::digest(serde_json::to_vec(&(
            scope,
            conversation,
            server.owner_user_id,
            server.effective_auth_mode(),
            &server.url,
            &server.proxy_url,
            &server.http_headers_json,
            &server.basic_username,
            &server.basic_password,
            token.index,
            &token.value,
        ))?)
        .into();
        Ok(Self {
            server: server.server_id,
            revision: server.updated_at,
            identity,
        })
    }
}

struct Entry {
    slot: Arc<Slot>,
    idle_since: Instant,
}

impl Entry {
    fn expired(&self) -> bool {
        Arc::strong_count(&self.slot) == 1 && self.idle_since.elapsed() >= IDLE_TIMEOUT
    }

    fn closed(&self) -> bool {
        match self.slot.get() {
            Some(Ok(client)) => client.is_closed() || client.peer().is_transport_closed(),
            Some(Err(_)) => true,
            None => false,
        }
    }
}

#[derive(Default)]
struct State {
    entries: HashMap<Key, Entry>,
    reaping: bool,
}

#[derive(Clone, Default)]
pub(in crate::mcp) struct SessionPool(Arc<Mutex<State>>);

impl SessionPool {
    pub(super) fn acquire(
        &self,
        server: &McpServer,
        scope: [u8; 32],
        token: &SelectedToken,
        conversation: Option<&str>,
    ) -> anyhow::Result<Option<Lease>> {
        let key = Key::new(server, scope, token, conversation)?;
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !state.reaping {
            state.reaping = true;
            let pool = Arc::downgrade(&self.0);
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    let Some(pool) = pool.upgrade() else { return };
                    let mut state = pool.lock().unwrap_or_else(|e| e.into_inner());
                    state
                        .entries
                        .retain(|_, entry| !entry.expired() && !entry.closed());
                    if state.entries.is_empty() {
                        state.reaping = false;
                        return;
                    }
                }
            });
        }
        let entries = &mut state.entries;
        if !entries
            .get(&key)
            .is_some_and(|entry| !entry.expired() && !entry.closed())
        {
            entries.retain(|k, entry| {
                (k.server != key.server || k.revision >= key.revision)
                    && !entry.expired()
                    && !entry.closed()
            });
        }
        if !entries.contains_key(&key) && entries.len() >= MAX_SESSIONS {
            let oldest = entries
                .iter()
                .filter(|(_, e)| Arc::strong_count(&e.slot) == 1)
                .min_by_key(|(_, e)| e.idle_since)
                .map(|(key, _)| *key);
            let Some(oldest) = oldest else {
                return Ok(None);
            };
            entries.remove(&oldest);
        }
        let entry = entries.entry(key).or_insert_with(|| Entry {
            slot: Arc::new(OnceCell::new()),
            idle_since: Instant::now(),
        });
        Ok(Some(Lease {
            pool: self.clone(),
            key,
            slot: entry.slot.clone(),
            discard: false,
        }))
    }
}

pub(super) struct Lease {
    pool: SessionPool,
    key: Key,
    slot: Arc<Slot>,
    discard: bool,
}

impl Lease {
    pub(super) async fn client<F: Future<Output = anyhow::Result<Client>>>(
        &mut self,
        connect: impl FnOnce() -> F,
    ) -> anyhow::Result<&Client> {
        let mut reused = true;
        profile::waiting();
        let result = self
            .slot
            .get_or_init(|| async {
                reused = false;
                profile::connecting();
                Box::pin(connect()).await.map_err(Arc::new)
            })
            .await;
        let client = result
            .as_ref()
            .map_err(|err| anyhow::Error::msg(err.clone()))?;
        profile::session(reused);
        self.discard = true;
        Ok(client)
    }

    pub(super) fn finish(&mut self, result: &anyhow::Result<serde_json::Value>) {
        self.discard = result.as_ref().is_err_and(|e| {
            !matches!(
                e.downcast_ref::<rmcp::service::ServiceError>(),
                Some(rmcp::service::ServiceError::McpError(_))
            )
        });
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut state = self.pool.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = state.entries.get_mut(&self.key)
            && Arc::ptr_eq(&entry.slot, &self.slot)
        {
            if self.discard
                || entry.closed()
                || (!self.slot.initialized() && Arc::strong_count(&self.slot) == 2)
            {
                state.entries.remove(&self.key);
            } else {
                entry.idle_since = Instant::now();
            }
        }
    }
}
