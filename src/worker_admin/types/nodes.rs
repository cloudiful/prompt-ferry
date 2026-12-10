use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::node_registry::Member;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeSummary {
    pub node_id: String,
    pub version: String,
    pub incarnation: Uuid,
    pub started_at: DateTime<Utc>,
    pub last_heartbeat_at: DateTime<Utc>,
    pub stopped_at: Option<DateTime<Utc>>,
    pub status: String,
    pub config_applied_revision: Option<i64>,
    pub config_restart_required: bool,
}

impl TryFrom<Member> for NodeSummary {
    type Error = anyhow::Error;

    fn try_from(record: Member) -> Result<Self, Self::Error> {
        Ok(Self {
            node_id: record.identity,
            version: record.version,
            incarnation: record.incarnation,
            started_at: DateTime::from_timestamp_millis(record.started_at)
                .ok_or_else(|| anyhow::anyhow!("invalid registry admission time"))?,
            last_heartbeat_at: DateTime::from_timestamp_millis(record.last_heartbeat_at)
                .ok_or_else(|| anyhow::anyhow!("invalid registry heartbeat time"))?,
            stopped_at: None,
            status: "online".to_owned(),
            config_applied_revision: Some(record.revision.parse()?),
            config_restart_required: false,
        })
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeCoordinationState {
    pub mode: String,
    pub shared_valkey_configured: bool,
    pub degraded: bool,
    pub degraded_reason: Option<String>,
    pub live_node_count: i64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeListResponse {
    pub nodes: Vec<NodeSummary>,
    pub total: i64,
    pub first: i64,
    pub rows: i64,
    pub online_count: i64,
    pub coordination: NodeCoordinationState,
}
