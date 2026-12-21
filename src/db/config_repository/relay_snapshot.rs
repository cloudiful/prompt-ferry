//! Snapshot publication glue for the unified configuration repository.
//!
//! The worker pushes a bounded runtime snapshot (client routes plus the relay
//! IP whitelist) to every connected relay bridge. Relay connection targets are
//! local worker configuration, so no relay management row participates here.

use anyhow::Result;

use super::ConfigRepository;
use crate::bridge::protocol::{ClientRoute, NodeRoutingPolicy, RelayIpPolicy};

impl super::ConfigRepository {
    /// Look up the relay IP whitelist setting.
    pub async fn get_relay_ip_policy(&self) -> Result<RelayIpPolicy> {
        {
            crate::db::get_json_setting::<RelayIpPolicy>(self.pool(), "relay_ip_whitelist")
                .await
                .map(|policy| policy.unwrap_or_default())
        }
    }
}

/// Snapshot payload returned by the unified snapshot publisher.
#[derive(Debug, Clone)]
pub struct UnifiedSnapshot {
    pub version: i64,
    pub keys: Vec<ClientRoute>,
    pub relay_ip_policy: RelayIpPolicy,
    pub node_routing_policies: Vec<NodeRoutingPolicy>,
}

pub async fn build_unified_snapshot(
    repo: &super::ConfigRepository,
    version: i64,
) -> Result<UnifiedSnapshot> {
    let keys = build_snapshot_keys(repo).await?;
    let relay_ip_policy = repo.get_relay_ip_policy().await?;
    let node_routing_policies = crate::db::list_node_routing_policies(repo.pool()).await?;
    Ok(UnifiedSnapshot {
        version,
        keys,
        relay_ip_policy,
        node_routing_policies,
    })
}

/// Stable fingerprint of the published snapshot content.
///
/// Two workers that read the same configuration produce the same fingerprint,
/// so a refresh can tell whether the content it just read was already
/// published.
pub fn snapshot_fingerprint(snapshot: &UnifiedSnapshot) -> Result<u64> {
    content_fingerprint(&(
        &snapshot.keys,
        &snapshot.relay_ip_policy,
        &snapshot.node_routing_policies,
    ))
}

/// Whether the built content differs from the content that was published
/// last.
///
/// An unchanged content is not published again; a changed content always is.
pub fn should_publish(last_published: Option<u64>, current: u64) -> bool {
    last_published != Some(current)
}

/// Stable fingerprint of a serializable value.
pub fn content_fingerprint<T: serde::Serialize>(value: &T) -> Result<u64> {
    let encoded = serde_json::to_string(value)?;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in encoded.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Ok(hash)
}

pub async fn build_snapshot_keys(repo: &super::ConfigRepository) -> Result<Vec<ClientRoute>> {
    build_snapshot_keys_postgres(repo).await
}

async fn build_snapshot_keys_postgres(pg: &ConfigRepository) -> Result<Vec<ClientRoute>> {
    let keys = crate::db::snapshot_keys(pg.pool()).await?;
    Ok(keys
        .into_iter()
        .map(|key| ClientRoute {
            key_hash: key.key_hash,
            key_prefix: key.key_prefix,
            user_id: key.user_id,
            route_id: key.route_id.to_string(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{UnifiedSnapshot, content_fingerprint, should_publish, snapshot_fingerprint};

    #[test]
    fn an_unchanged_content_is_not_published_again_and_a_changed_one_is() {
        assert!(!should_publish(Some(7), 7));
        assert!(should_publish(Some(7), 8));
        assert!(should_publish(None, 7));
    }

    #[test]
    fn the_fingerprint_only_depends_on_the_content() {
        let snapshot = UnifiedSnapshot {
            version: 3,
            keys: Vec::new(),
            relay_ip_policy: Default::default(),
            node_routing_policies: Vec::new(),
        };
        assert_eq!(
            snapshot_fingerprint(&snapshot).expect("fingerprint"),
            content_fingerprint(&(
                &snapshot.keys,
                &snapshot.relay_ip_policy,
                &snapshot.node_routing_policies
            ))
            .expect("fingerprint")
        );
    }
}
