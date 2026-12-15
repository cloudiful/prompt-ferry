use super::{Hello, PeerLinkContext, auth, forwarding::EnvelopeSender};
use crate::relay_secrets::RelaySecretManager;
use crate::worker_admin_state::PeerMetrics;
use crate::worker_admin_types::{NodeLinkSample, NodeMachine, NodePeerHealth, NodeReportedLink};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) const PREFIX: &[u8] = b"\xffpf64-advisory-v1\0";
const LIMIT: usize = 16 * 1024;

pub(super) struct Edge {
    configured_transport: crate::config::PeerTransport,
    pub(super) metrics: Arc<PeerMetrics>,
    machine: Option<NodeMachine>,
    version: Option<String>,
}

fn version_ok(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 64
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-+_".contains(&c))
}

impl Edge {
    pub(super) fn new(hello: &Hello) -> Self {
        Self {
            configured_transport: hello.transport,
            metrics: Arc::new(PeerMetrics::new(Vec::new())),
            machine: hello.machine.clone(),
            version: version_ok(&hello.runtime_version).then(|| hello.runtime_version.clone()),
        }
    }
    fn sample(&self, transport: Option<&'static str>) -> NodeLinkSample {
        let mut h = NodePeerHealth::default();
        self.metrics.measure(&mut h);
        NodeLinkSample {
            runtime_version: self.version.clone(),
            transport: transport.map(str::to_owned),
            configured_transport: Some(self.configured_transport),
            frames_in: h.frames_in,
            frames_out: h.frames_out,
            bytes_in: h.bytes_in,
            bytes_out: h.bytes_out,
            last_received_age_ms: h.last_received_age_ms,
            rtt_ms: h.rtt_ms,
            send_queue_used: h.send_queue_used,
            connected_duration_ms: h.connected_duration_ms,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Neighbor {
    id: Uuid,
    #[serde(deserialize_with = "super::super::machine::deserialize")]
    machine: Option<NodeMachine>,
}

#[derive(Serialize, Deserialize)]
struct Observations {
    at: DateTime<Utc>,
    links: Vec<(Uuid, NodeLinkSample)>,
}

#[derive(Serialize, Deserialize)]
enum Report {
    #[serde(rename = "pf64-peer-advisory-v1")]
    Snapshot {
        session: String,
        sequence: u64,
        neighbors: Vec<Neighbor>,
        #[serde(skip_serializing_if = "Option::is_none")]
        observations: Option<Observations>,
    },
}

pub(crate) struct Sender {
    context: Arc<PeerLinkContext>,
    session: String,
    sequence: u64,
    sent: Vec<u64>,
    last: Option<Instant>,
}

impl Sender {
    pub(super) fn new(context: Arc<PeerLinkContext>, session: String) -> Self {
        Self {
            context,
            session,
            sequence: 0,
            sent: Vec::new(),
            last: None,
        }
    }

    pub(super) fn tick(&mut self, tx: &EnvelopeSender) {
        if !tx.advisory_ready() {
            return;
        }
        let Ok(links) = self.context.links.try_lock() else {
            return;
        };
        let mut live: Vec<_> = links
            .iter()
            .filter_map(|(id, slot)| {
                let edge = slot.neighbor.as_ref()?;
                slot.token.is_live().then_some((
                    slot.generation,
                    id.as_uuid(),
                    edge,
                    &slot.transport,
                ))
            })
            .collect();
        live.sort_unstable_by_key(|v| std::cmp::Reverse(v.0));
        live.truncate(16);
        let generations: Vec<_> = live.iter().map(|v| v.0).collect();
        if generations == self.sent
            && (live.is_empty()
                || self
                    .last
                    .is_some_and(|last| last.elapsed() < Duration::from_secs(10)))
        {
            return;
        }
        let mut observations = Observations {
            at: Utc::now(),
            links: Vec::new(),
        };
        let mut neighbors = Vec::new();
        for (_, id, edge, transport) in live {
            observations.links.push((
                id,
                edge.sample(transport.as_ref().and_then(|t| t.snapshot())),
            ));
            if edge.machine.is_some() {
                neighbors.push(Neighbor {
                    id,
                    machine: edge.machine.clone(),
                });
            }
        }
        drop(links);
        let Some(sequence) = self.sequence.checked_add(1) else {
            return;
        };
        let mut report = Report::Snapshot {
            session: self.session.clone(),
            sequence,
            neighbors,
            observations: Some(observations),
        };
        let encoded = loop {
            if let Ok(encoded) = auth::seal(&self.context.identity.manager, &report)
                && PREFIX.len() + encoded.len() <= LIMIT
            {
                break encoded;
            }
            let Report::Snapshot { neighbors, .. } = &mut report;
            if neighbors.pop().is_none() {
                return;
            }
        };
        if tx
            .try_send_bytes([PREFIX, encoded.as_bytes()].concat())
            .is_ok()
        {
            self.sequence = sequence;
            self.sent = generations;
            self.last = Some(Instant::now());
        }
    }
}

pub(crate) struct Receiver {
    manager: RelaySecretManager,
    session: String,
    sequence: u64,
    excluded: [Uuid; 2],
}

impl Receiver {
    pub(super) fn new(
        manager: RelaySecretManager,
        session: String,
        local: Uuid,
        reporter: Uuid,
    ) -> Self {
        Self {
            manager,
            session,
            sequence: 0,
            excluded: [local, reporter],
        }
    }

    pub(super) fn receive(&mut self, frame: &[u8], metrics: &PeerMetrics) -> Option<()> {
        if frame.len() > LIMIT {
            return None;
        }
        let encoded = std::str::from_utf8(frame.strip_prefix(PREFIX)?).ok()?;
        let (
            Report::Snapshot {
                session,
                sequence,
                neighbors,
                observations,
            },
            _,
        ) = auth::open(&self.manager, encoded).ok()?;
        if session != self.session || sequence <= self.sequence || neighbors.len() > 16 {
            return None;
        }
        let mut labels = HashMap::new();
        for neighbor in neighbors {
            if self.excluded.contains(&neighbor.id)
                || labels.insert(neighbor.id, neighbor.machine?).is_some()
            {
                return None;
            }
        }
        let mut links = Vec::new();
        let mut ttl = Duration::ZERO;
        if let Some(obs) = observations {
            let age = Utc::now().signed_duration_since(obs.at);
            if obs.links.len() > 16 || age < chrono::Duration::seconds(-5) {
                return None;
            }
            ttl = Duration::from_secs(35).checked_sub(age.to_std().unwrap_or_default())?;
            let mut ids = HashSet::new();
            for (node_id, mut sample) in obs.links {
                if self.excluded.contains(&node_id) || !ids.insert(node_id) {
                    return None;
                }
                sample.runtime_version = sample.runtime_version.filter(|v| version_ok(v));
                sample.transport = sample.transport.filter(|v| {
                    matches!(v.as_str(), "websocket" | "http_polling" | "reconnecting")
                });
                links.push(NodeReportedLink {
                    node_id,
                    machine: labels.get(&node_id).cloned(),
                    reported_at: obs.at,
                    current: true,
                    sample,
                });
            }
            if labels.keys().any(|id| !ids.contains(id)) {
                return None;
            }
        }
        metrics.replace_report(labels, links, ttl);
        self.sequence = sequence;
        Some(())
    }
}
