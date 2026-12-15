use super::{Duration, OPERATION_TIMEOUT, Ownership, Uuid};
use crate::{
    relay_secrets::RelaySecretManager,
    worker_admin_state::AdminState,
    worker_admin_types::{NodeStatusResponse, NodeSummary},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};

const DOMAIN: &str = "pfy:node-topology:v1";
const TTL: i64 = 25;
const LIMIT: usize = 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Report {
    domain: String,
    revision: i64,
    identity: String,
    incarnation: Uuid,
    status: NodeStatusResponse,
}

fn seal(manager: &RelaySecretManager, report: &Report) -> Option<Vec<u8>> {
    let mut buffer = vec![0; LIMIT];
    let mut remaining = buffer.as_mut_slice();
    serde_json::to_writer(&mut remaining, report).ok()?;
    let used = LIMIT - remaining.len();
    let envelope = manager
        .encrypt(std::str::from_utf8(&buffer[..used]).ok()?)
        .ok()?;
    let bytes = serde_json::to_vec(&envelope).ok()?;
    (bytes.len() <= LIMIT).then_some(bytes)
}

fn open(
    manager: &RelaySecretManager,
    bytes: &[u8],
    member: &NodeSummary,
    revision: i64,
) -> Option<NodeStatusResponse> {
    if bytes.len() > LIMIT {
        return None;
    }
    let plaintext = manager.decrypt(&serde_json::from_slice(bytes).ok()?).ok()?;
    let report: Report = serde_json::from_str(&plaintext).ok()?;
    let mut status = report.status;
    let now = Utc::now();
    let age = now - status.snapshot_at?;
    if report.domain != DOMAIN
        || report.revision != revision
        || member.config_applied_revision != Some(revision)
        || report.identity != member.node_id
        || report.incarnation != member.incarnation
        || report.identity != format!("node-{}", status.node_id)
        || status.group_id != status.node_id
        || !status.has_database
        || status.runtime_version != member.version
        || age < chrono::Duration::zero()
        || age >= chrono::Duration::seconds(TTL)
    {
        return None;
    }
    for peer in &mut status.peers {
        for link in &mut peer.health.reported_links {
            let age = now - link.reported_at;
            link.current &=
                age >= chrono::Duration::seconds(-5) && age < chrono::Duration::seconds(35);
        }
    }
    for peer in &mut status.disconnected_peers {
        for link in &mut peer.health.reported_links {
            link.current = false;
        }
    }
    Some(status)
}

async fn connection(state: &AdminState) -> Option<redis::aio::MultiplexedConnection> {
    redis::Client::open(state.shared_valkey.url()?)
        .ok()?
        .get_multiplexed_async_connection()
        .await
        .ok()
}

pub(crate) async fn publish(state: &AdminState, owner: &Ownership) {
    let Some(manager) = &state.relay_secret_manager else {
        return;
    };
    let mut ticks = tokio::time::interval(Duration::from_secs(10));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        let Some(status) = state.local_node_status() else {
            return;
        };
        let report = Report {
            domain: DOMAIN.into(),
            revision: state.node_registry.revision(),
            identity: owner.identity.clone(),
            incarnation: owner.incarnation,
            status,
        };
        let Some(bytes) = seal(manager, &report) else {
            continue;
        };
        let _ = tokio::time::timeout(OPERATION_TIMEOUT, async {
            let mut conn = connection(state).await?;
            redis::cmd("SET")
                .arg(format!("{DOMAIN}:{}", owner.incarnation))
                .arg(bytes)
                .arg("EX")
                .arg(TTL)
                .query_async::<()>(&mut conn)
                .await
                .ok()
        })
        .await;
    }
}

pub(crate) async fn read(state: &AdminState, incarnation: Uuid) -> Option<NodeStatusResponse> {
    let revision = state.node_registry.revision();
    let desired = crate::db::desired_shared_valkey_revision(&state.pool)
        .await
        .ok()??;
    if desired != revision {
        return None;
    }
    let mut conn = connection(state).await?;
    let bytes = redis::cmd("GETRANGE")
        .arg(format!("{DOMAIN}:{incarnation}"))
        .arg(0)
        .arg(LIMIT)
        .query_async::<Vec<u8>>(&mut conn)
        .await
        .ok()?;
    if bytes.is_empty() || bytes.len() > LIMIT {
        return None;
    }
    let snapshot = state.node_registry.snapshot().await.ok()?;
    let mut matches = snapshot
        .into_iter()
        .filter(|m| m.incarnation == incarnation);
    let member = NodeSummary::try_from(matches.next()?).ok()?;
    if matches.next().is_some() {
        return None;
    }
    open(
        state.relay_secret_manager.as_ref()?,
        &bytes,
        &member,
        revision,
    )
}
