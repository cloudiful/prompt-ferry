use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Clone, Serialize, serde::Deserialize, ToSchema)]
pub struct NodeMachine {
    pub hostname: Option<String>,
    pub os: Option<String>,
    pub os_version: Option<String>,
}

impl std::fmt::Debug for NodeMachine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NodeMachine [redacted]")
    }
}

#[derive(Clone, Serialize, serde::Deserialize, ToSchema)]
pub struct NodeStatusResponse {
    pub snapshot_at: Option<chrono::DateTime<chrono::Utc>>,
    pub machine: Option<NodeMachine>,
    pub node_id: Uuid,
    pub group_id: Uuid,
    pub has_database: bool,
    pub runtime_version: String,
    pub protocol_version: String,
    pub peers: Vec<NodePeerSummary>,
    pub disconnected_peers: Vec<NodePeerSummary>,
}

#[derive(Clone, Serialize, serde::Deserialize, ToSchema)]
pub struct NodePeerSummary {
    pub machine: Option<NodeMachine>,
    pub node_id: Uuid,
    pub has_database: bool,
    pub runtime_version: String,
    pub protocol_version: String,
    pub connected_at: Option<chrono::DateTime<chrono::Utc>>,
    pub health: NodePeerHealth,
}

#[derive(Clone, Default, Serialize, serde::Deserialize, ToSchema)]
pub struct NodePeerHealth {
    pub transport: Option<String>,
    pub configured_transport: Option<crate::config::PeerTransport>,
    pub frames_in: u64,
    pub frames_out: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub last_received_age_ms: Option<u64>,
    pub rtt_ms: Option<u64>,
    pub send_queue_used: Option<u64>,
    pub connected_duration_ms: u64,
    pub disconnect_count: u64,
    pub last_disconnected_at: Option<chrono::DateTime<chrono::Utc>>,
    pub reconnect_gap_ms: Option<u64>,
    pub indirect_origins: Vec<NodePeerOrigin>,
    pub reported_links: Vec<NodeReportedLink>,
}

#[derive(Clone, Serialize, serde::Deserialize, ToSchema)]
pub struct NodeReportedLink {
    pub node_id: Uuid,
    pub machine: Option<NodeMachine>,
    pub reported_at: chrono::DateTime<chrono::Utc>,
    pub current: bool,
    pub sample: NodeLinkSample,
}

#[derive(Clone, Serialize, serde::Deserialize, ToSchema)]
pub struct NodeLinkSample {
    pub runtime_version: Option<String>,
    pub transport: Option<String>,
    pub configured_transport: Option<crate::config::PeerTransport>,
    pub frames_in: u64,
    pub frames_out: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub last_received_age_ms: Option<u64>,
    pub rtt_ms: Option<u64>,
    pub send_queue_used: Option<u64>,
    pub connected_duration_ms: u64,
}

#[derive(Clone, Serialize, serde::Deserialize, ToSchema)]
pub struct NodePeerOrigin {
    pub machine: Option<NodeMachine>,
    pub node_id: Uuid,
    pub last_seen_at: chrono::DateTime<chrono::Utc>,
}
